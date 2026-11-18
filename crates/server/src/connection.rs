//! WebSocket handshake, validation, rate limiting, lobby handling, and room forwarding.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::extract::ws::{CloseFrame, Message, WebSocket};
use futures_util::{SinkExt, StreamExt};
use protocol::{
    ClientMessage, CodecId, ErrorCode, JoinRequest, JsonCodec, LobbyRequest, PlayerId, ServerCodec,
    ServerMessage, Vec2,
};
use tokio::sync::mpsc;

use crate::config::ServerConfig;
use crate::lobby::{LobbyEvent, LobbyFailure, LobbyManager, LobbyMembership, LobbyPlayer};
use crate::manager::{JoinFailure, RoomManager, RoomSession};
use crate::metrics::Metrics;
use crate::room::{Outbound, RoomCommand};

struct RateWindow {
    started: Instant,
    total: u32,
    inputs: u32,
    pings: u32,
    lobby: u32,
    lobby_lists: u32,
    lobby_joins: u32,
}

impl RateWindow {
    fn new() -> Self {
        Self {
            started: Instant::now(),
            total: 0,
            inputs: 0,
            pings: 0,
            lobby: 0,
            lobby_lists: 0,
            lobby_joins: 0,
        }
    }

    fn allow(&mut self, kind: MessageKind, config: &ServerConfig) -> bool {
        if self.started.elapsed() >= Duration::from_secs(1) {
            self.started = Instant::now();
            self.total = 0;
            self.inputs = 0;
            self.pings = 0;
            self.lobby = 0;
            self.lobby_lists = 0;
            self.lobby_joins = 0;
        }
        self.total = self.total.saturating_add(1);
        if self.total > config.max_client_messages_per_second {
            return false;
        }
        match kind {
            MessageKind::Input => {
                self.inputs = self.inputs.saturating_add(1);
                self.inputs <= config.max_inputs_per_second
            }
            MessageKind::Ping => {
                self.pings = self.pings.saturating_add(1);
                self.pings <= config.max_pings_per_second
            }
            MessageKind::LobbyList => {
                self.lobby = self.lobby.saturating_add(1);
                self.lobby_lists = self.lobby_lists.saturating_add(1);
                self.lobby <= config.max_lobby_requests_per_second
                    && self.lobby_lists <= config.max_lobby_lists_per_second
            }
            MessageKind::LobbyJoin => {
                self.lobby = self.lobby.saturating_add(1);
                self.lobby_joins = self.lobby_joins.saturating_add(1);
                self.lobby <= config.max_lobby_requests_per_second
                    && self.lobby_joins <= config.max_lobby_joins_per_second
            }
            MessageKind::LobbyOther => {
                self.lobby = self.lobby.saturating_add(1);
                self.lobby <= config.max_lobby_requests_per_second
            }
            MessageKind::Other => true,
        }
    }
}

#[derive(Clone, Copy)]
enum MessageKind {
    Input,
    Ping,
    LobbyList,
    LobbyJoin,
    LobbyOther,
    Other,
}

fn message_kind(message: &ClientMessage) -> MessageKind {
    match message {
        ClientMessage::Input { .. } => MessageKind::Input,
        ClientMessage::Ping { .. } => MessageKind::Ping,
        ClientMessage::Lobby(LobbyRequest::List) => MessageKind::LobbyList,
        ClientMessage::Lobby(
            LobbyRequest::Create { .. }
            | LobbyRequest::Join { .. }
            | LobbyRequest::JoinByCode { .. },
        )
        | ClientMessage::Join(JoinRequest::LobbyByCode { .. }) => MessageKind::LobbyJoin,
        ClientMessage::Lobby(_) => MessageKind::LobbyOther,
        _ => MessageKind::Other,
    }
}

struct Session {
    room: RoomSession,
    player_id: PlayerId,
}

struct OutboundQueue {
    receiver: mpsc::Receiver<Outbound>,
    metrics: Arc<Metrics>,
}

impl OutboundQueue {
    fn new(receiver: mpsc::Receiver<Outbound>, metrics: Arc<Metrics>) -> Self {
        Self { receiver, metrics }
    }

    async fn recv(&mut self) -> Option<Outbound> {
        self.receiver.recv().await
    }

    fn record_dequeued(&self) {
        self.metrics.record_queue_dequeued();
    }
}

impl Drop for OutboundQueue {
    fn drop(&mut self) {
        while self.receiver.try_recv().is_ok() {
            self.metrics.record_queue_dequeued();
        }
    }
}

enum InitialSession {
    Room(RoomSession, PlayerId),
    Lobby {
        player: LobbyPlayer,
        membership: LobbyMembership,
    },
    Unjoined(LobbyPlayer),
}

enum LobbyFlow {
    Continue,
    Room(RoomSession, PlayerId),
    Break,
}

/// Handles one accepted WebSocket until it closes.
pub async fn handle_socket(
    socket: WebSocket,
    manager: Arc<RoomManager>,
    lobbies: Arc<LobbyManager>,
    metrics: Arc<Metrics>,
    mut shutdown: tokio::sync::broadcast::Receiver<()>,
) {
    metrics.connection_opened();
    let config = manager.config().clone();
    let (mut sink, mut stream) = socket.split();
    let (outbound_tx, outbound_rx) = mpsc::channel(config.outbound_queue_capacity);

    let writer_metrics = Arc::clone(&metrics);
    let mut writer = tokio::spawn(async move {
        let mut queue = OutboundQueue::new(outbound_rx, writer_metrics);
        let mut failed = false;
        while let Some(message) = queue.recv().await {
            queue.record_dequeued();
            if failed {
                continue;
            }
            match message {
                Outbound::Text(text) => {
                    if sink
                        .send(Message::Text(text.to_string().into()))
                        .await
                        .is_err()
                    {
                        failed = true;
                    }
                }
                Outbound::Close { code, reason } => {
                    let _ = sink
                        .send(Message::Close(Some(CloseFrame {
                            code,
                            reason: reason.into(),
                        })))
                        .await;
                    failed = true;
                }
            }
        }
        if !failed {
            let _ = sink.send(Message::Close(None)).await;
        }
    });

    let shutdown_outbound = outbound_tx.clone();
    let shutdown_metrics = Arc::clone(&metrics);
    let shutdown_task = tokio::spawn(async move {
        if shutdown.recv().await.is_ok()
            && shutdown_outbound
                .try_send(Outbound::Close {
                    code: 1001,
                    reason: "server shutting down".to_owned(),
                })
                .is_ok()
        {
            shutdown_metrics.record_queue_enqueued();
        }
    });

    let initial = run_handshake(
        &mut stream,
        &outbound_tx,
        &manager,
        &lobbies,
        &metrics,
        &config,
    )
    .await;

    match initial {
        Some(InitialSession::Room(room, player_id)) => {
            let session = Session { room, player_id };
            run_connection(
                &mut stream,
                &outbound_tx,
                &manager,
                &metrics,
                &config,
                &session,
            )
            .await;
            finish_room(&session, &manager);
        }
        Some(InitialSession::Lobby { player, membership }) => {
            if let Some((room, player_id)) = run_lobby(
                &mut stream,
                &outbound_tx,
                &manager,
                &lobbies,
                &metrics,
                &config,
                player,
                Some(membership),
            )
            .await
            {
                let session = Session { room, player_id };
                run_connection(
                    &mut stream,
                    &outbound_tx,
                    &manager,
                    &metrics,
                    &config,
                    &session,
                )
                .await;
                finish_room(&session, &manager);
            }
        }
        Some(InitialSession::Unjoined(player)) => {
            if let Some((room, player_id)) = run_lobby(
                &mut stream,
                &outbound_tx,
                &manager,
                &lobbies,
                &metrics,
                &config,
                player,
                None,
            )
            .await
            {
                let session = Session { room, player_id };
                run_connection(
                    &mut stream,
                    &outbound_tx,
                    &manager,
                    &metrics,
                    &config,
                    &session,
                )
                .await;
                finish_room(&session, &manager);
            }
        }
        None => {}
    }

    if outbound_tx
        .try_send(Outbound::Close {
            code: 1000,
            reason: "connection closed".to_owned(),
        })
        .is_ok()
    {
        metrics.record_queue_enqueued();
    }
    shutdown_task.abort();
    drop(outbound_tx);
    let _ = tokio::time::timeout(Duration::from_millis(500), &mut writer).await;
    writer.abort();
    metrics.connection_closed();
}

fn finish_room(session: &Session, manager: &RoomManager) {
    session.room.send(RoomCommand::DisconnectPlayer {
        player_id: session.player_id,
    });
    manager.release_player(session.room.room_id(), session.player_id);
}

async fn run_handshake(
    stream: &mut futures_util::stream::SplitStream<WebSocket>,
    outbound: &mpsc::Sender<Outbound>,
    manager: &RoomManager,
    lobbies: &LobbyManager,
    metrics: &Metrics,
    config: &ServerConfig,
) -> Option<InitialSession> {
    let mut limiter = RateWindow::new();

    let (hello, timed_out) = match tokio::time::timeout(
        config.handshake_timeout,
        receive_client_message(stream),
    )
    .await
    {
        Ok(Ok(Some(message))) => (message, false),
        Ok(Ok(None)) => (ClientMessage::Respawn, true),
        Err(_) => (ClientMessage::Respawn, true),
        Ok(Err(message)) => {
            send_error(outbound, metrics, ErrorCode::InvalidMessage, &message).await;
            return None;
        }
    };
    if timed_out {
        send_error(
            outbound,
            metrics,
            ErrorCode::InvalidMessage,
            "handshake timed out",
        )
        .await;
        return None;
    }

    if !limiter.allow(MessageKind::Other, config) {
        send_error(
            outbound,
            metrics,
            ErrorCode::RateLimited,
            "message rate exceeded",
        )
        .await;
        return None;
    }

    let ClientMessage::Hello {
        protocol_version,
        content_version,
        codec,
        name,
        color,
    } = hello
    else {
        send_error(
            outbound,
            metrics,
            ErrorCode::InvalidMessage,
            "first message must be Hello",
        )
        .await;
        return None;
    };

    if protocol_version != protocol::PROTOCOL_VERSION {
        send_error(
            outbound,
            metrics,
            ErrorCode::VersionMismatch,
            &format!(
                "protocol version {protocol_version} is not supported; expected {}",
                protocol::PROTOCOL_VERSION
            ),
        )
        .await;
        return None;
    }
    if content_version != protocol::CONTENT_VERSION {
        send_error(
            outbound,
            metrics,
            ErrorCode::VersionMismatch,
            &format!(
                "content version {content_version} is not supported; expected {}",
                protocol::CONTENT_VERSION
            ),
        )
        .await;
        return None;
    }
    if codec != CodecId::Json {
        send_error(
            outbound,
            metrics,
            ErrorCode::CodecUnsupported,
            "only the JSON codec is supported",
        )
        .await;
        return None;
    }
    let Some(name) = validate_name(name, config.max_name_chars) else {
        send_error(
            outbound,
            metrics,
            ErrorCode::NameInvalid,
            "name must be non-empty, printable, and within the length limit",
        )
        .await;
        return None;
    };

    let message = match tokio::time::timeout(
        config.handshake_timeout,
        receive_client_message(stream),
    )
    .await
    {
        Ok(Ok(Some(message))) => message,
        Ok(Ok(None)) | Err(_) => {
            send_error(
                outbound,
                metrics,
                ErrorCode::InvalidMessage,
                "join timed out",
            )
            .await;
            return None;
        }
        Ok(Err(message)) => {
            send_error(outbound, metrics, ErrorCode::InvalidMessage, &message).await;
            return None;
        }
    };

    if !limiter.allow(message_kind(&message), config) {
        send_error(
            outbound,
            metrics,
            ErrorCode::RateLimited,
            "message rate exceeded",
        )
        .await;
        return None;
    }

    let player = LobbyPlayer {
        player_id: manager.next_player_id(),
        name,
        color,
        outbound: outbound.clone(),
    };
    initial_session(message, outbound, manager, lobbies, metrics, player).await
}

async fn initial_session(
    message: ClientMessage,
    outbound: &mpsc::Sender<Outbound>,
    manager: &RoomManager,
    lobbies: &LobbyManager,
    metrics: &Metrics,
    player: LobbyPlayer,
) -> Option<InitialSession> {
    match message {
        ClientMessage::Join(JoinRequest::QuickJoin) => {
            let player_id = player.player_id;
            match manager
                .quick_join(player_id, player.name, player.color, None, player.outbound)
                .await
            {
                Ok(room) => Some(InitialSession::Room(room, player_id)),
                Err(failure) => {
                    send_error(outbound, metrics, failure.code(), &failure_message(failure)).await;
                    None
                }
            }
        }
        ClientMessage::Join(JoinRequest::Reconnect { token }) => {
            let player_id = player.player_id;
            match manager
                .quick_join(
                    player_id,
                    player.name,
                    player.color,
                    Some(token),
                    player.outbound,
                )
                .await
            {
                Ok(room) => Some(InitialSession::Room(room, player_id)),
                Err(failure) => {
                    send_error(outbound, metrics, failure.code(), &failure_message(failure)).await;
                    None
                }
            }
        }
        ClientMessage::Join(JoinRequest::LobbyByCode { code })
        | ClientMessage::Lobby(LobbyRequest::JoinByCode { code }) => {
            match lobbies.join_by_code(player.clone(), &code) {
                Ok(membership) => Some(InitialSession::Lobby { player, membership }),
                Err(failure) => {
                    send_error(outbound, metrics, failure.code(), failure.message()).await;
                    None
                }
            }
        }
        ClientMessage::Lobby(LobbyRequest::Join { lobby_id }) => {
            match lobbies.join_by_id(player.clone(), lobby_id) {
                Ok(membership) => Some(InitialSession::Lobby { player, membership }),
                Err(failure) => {
                    send_error(outbound, metrics, failure.code(), failure.message()).await;
                    None
                }
            }
        }
        ClientMessage::Lobby(LobbyRequest::Create {
            name,
            visibility,
            human_only,
            max_players,
            bot_difficulty,
        }) => match lobbies.create(
            player.clone(),
            name,
            visibility,
            human_only,
            max_players,
            bot_difficulty,
        ) {
            Ok(membership) => Some(InitialSession::Lobby { player, membership }),
            Err(failure) => {
                send_error(outbound, metrics, failure.code(), failure.message()).await;
                None
            }
        },
        ClientMessage::Lobby(LobbyRequest::List) => {
            lobbies.send_list(outbound);
            Some(InitialSession::Unjoined(player))
        }
        ClientMessage::Leave => {
            lobbies.send_list(outbound);
            Some(InitialSession::Unjoined(player))
        }
        _ => {
            send_error(
                outbound,
                metrics,
                ErrorCode::InvalidMessage,
                "second message must be Join or a lobby request",
            )
            .await;
            None
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_lobby(
    stream: &mut futures_util::stream::SplitStream<WebSocket>,
    outbound: &mpsc::Sender<Outbound>,
    manager: &RoomManager,
    lobbies: &LobbyManager,
    metrics: &Metrics,
    config: &ServerConfig,
    player: LobbyPlayer,
    mut membership: Option<LobbyMembership>,
) -> Option<(RoomSession, PlayerId)> {
    let mut limiter = RateWindow::new();

    loop {
        enum Incoming {
            Message(Result<Option<ClientMessage>, String>),
            Timeout,
            Event(Option<LobbyEvent>),
        }

        let incoming = if let Some(active) = membership.as_mut() {
            tokio::select! {
                result = tokio::time::timeout(
                    config.heartbeat_timeout,
                    receive_client_message(stream),
                ) => match result {
                    Ok(value) => Incoming::Message(value),
                    Err(_) => Incoming::Timeout,
                },
                event = active.events.recv() => Incoming::Event(event),
            }
        } else {
            match tokio::time::timeout(config.heartbeat_timeout, receive_client_message(stream))
                .await
            {
                Ok(value) => Incoming::Message(value),
                Err(_) => Incoming::Timeout,
            }
        };

        match incoming {
            Incoming::Event(Some(LobbyEvent::Started { room, player_id })) => {
                return Some((room, player_id));
            }
            Incoming::Event(Some(LobbyEvent::Closed { reason })) => {
                send_error(outbound, metrics, ErrorCode::Internal, &reason).await;
                break;
            }
            Incoming::Event(None) => {
                send_error(
                    outbound,
                    metrics,
                    ErrorCode::Internal,
                    "lobby closed unexpectedly",
                )
                .await;
                break;
            }
            Incoming::Timeout => break,
            Incoming::Message(Ok(Some(message))) => {
                if !limiter.allow(message_kind(&message), config) {
                    send_error(
                        outbound,
                        metrics,
                        ErrorCode::RateLimited,
                        "message rate exceeded",
                    )
                    .await;
                    continue;
                }
                match handle_lobby_message(
                    message,
                    outbound,
                    manager,
                    lobbies,
                    metrics,
                    &player,
                    &mut membership,
                )
                .await
                {
                    LobbyFlow::Continue => {}
                    LobbyFlow::Room(room, player_id) => {
                        return Some((room, player_id));
                    }
                    LobbyFlow::Break => break,
                }
            }
            Incoming::Message(Ok(None)) => break,
            Incoming::Message(Err(message)) => {
                send_error(outbound, metrics, ErrorCode::InvalidMessage, &message).await;
                break;
            }
        }
    }

    if let Some(active) = membership.take() {
        let _ = lobbies.leave(active.lobby_id, player.player_id);
    }
    None
}

#[allow(clippy::too_many_arguments)]
async fn handle_lobby_message(
    message: ClientMessage,
    outbound: &mpsc::Sender<Outbound>,
    manager: &RoomManager,
    lobbies: &LobbyManager,
    metrics: &Metrics,
    player: &LobbyPlayer,
    membership: &mut Option<LobbyMembership>,
) -> LobbyFlow {
    match message {
        ClientMessage::Lobby(LobbyRequest::List) => {
            lobbies.send_list(outbound);
        }
        ClientMessage::Lobby(LobbyRequest::Create {
            name,
            visibility,
            human_only,
            max_players,
            bot_difficulty,
        }) => {
            if membership.is_some() {
                send_error(
                    outbound,
                    metrics,
                    ErrorCode::InvalidMessage,
                    "leave the current lobby before creating another",
                )
                .await;
            } else {
                match lobbies.create(
                    player.clone(),
                    name,
                    visibility,
                    human_only,
                    max_players,
                    bot_difficulty,
                ) {
                    Ok(joined) => *membership = Some(joined),
                    Err(failure) => {
                        send_error(outbound, metrics, failure.code(), failure.message()).await;
                    }
                }
            }
        }
        ClientMessage::Lobby(LobbyRequest::Join { lobby_id }) => {
            join_lobby(lobbies, outbound, metrics, player, membership, |lobbies| {
                lobbies.join_by_id(player.clone(), lobby_id)
            })
            .await;
        }
        ClientMessage::Lobby(LobbyRequest::JoinByCode { code })
        | ClientMessage::Join(JoinRequest::LobbyByCode { code }) => {
            join_lobby(lobbies, outbound, metrics, player, membership, |lobbies| {
                lobbies.join_by_code(player.clone(), &code)
            })
            .await;
        }
        ClientMessage::Lobby(LobbyRequest::Leave) => {
            return leave_lobby(lobbies, outbound, metrics, player, membership);
        }
        ClientMessage::Leave => {
            if membership.is_some() {
                return leave_lobby(lobbies, outbound, metrics, player, membership);
            }
            return LobbyFlow::Break;
        }
        ClientMessage::Lobby(LobbyRequest::Ready { ready }) => {
            let Some(active) = membership.as_ref() else {
                send_error(
                    outbound,
                    metrics,
                    ErrorCode::NotInRoom,
                    "you are not in a lobby",
                )
                .await;
                return LobbyFlow::Continue;
            };
            if let Err(failure) = lobbies.set_ready(active.lobby_id, player.player_id, ready) {
                send_error(outbound, metrics, failure.code(), failure.message()).await;
            }
        }
        ClientMessage::Lobby(LobbyRequest::Start) => {
            let Some(active) = membership.as_ref() else {
                send_error(
                    outbound,
                    metrics,
                    ErrorCode::NotInRoom,
                    "you are not in a lobby",
                )
                .await;
                return LobbyFlow::Continue;
            };
            if let Err(failure) = lobbies.start(active.lobby_id, player.player_id).await {
                send_error(outbound, metrics, failure.code(), failure.message()).await;
            }
        }
        ClientMessage::Join(JoinRequest::QuickJoin) => {
            if membership.is_some() {
                send_error(
                    outbound,
                    metrics,
                    ErrorCode::InvalidMessage,
                    "leave the lobby before quick joining",
                )
                .await;
                return LobbyFlow::Continue;
            }
            match manager
                .quick_join(
                    player.player_id,
                    player.name.clone(),
                    player.color,
                    None,
                    player.outbound.clone(),
                )
                .await
            {
                Ok(room) => return LobbyFlow::Room(room, player.player_id),
                Err(failure) => {
                    send_error(outbound, metrics, failure.code(), &failure_message(failure)).await;
                }
            }
        }
        ClientMessage::Join(JoinRequest::Reconnect { token }) => {
            if membership.is_some() {
                send_error(
                    outbound,
                    metrics,
                    ErrorCode::InvalidMessage,
                    "leave the lobby before reconnecting",
                )
                .await;
                return LobbyFlow::Continue;
            }
            match manager
                .quick_join(
                    player.player_id,
                    player.name.clone(),
                    player.color,
                    Some(token),
                    player.outbound.clone(),
                )
                .await
            {
                Ok(room) => return LobbyFlow::Room(room, player.player_id),
                Err(failure) => {
                    send_error(outbound, metrics, failure.code(), &failure_message(failure)).await;
                }
            }
        }
        ClientMessage::Ping { client_time_ms } => {
            send_message(
                outbound,
                metrics,
                &ServerMessage::Pong {
                    client_time_ms,
                    server_time_ms: now_ms(),
                },
            )
            .await;
        }
        ClientMessage::Input { .. } | ClientMessage::Respawn => {
            send_error(
                outbound,
                metrics,
                ErrorCode::NotInRoom,
                "you are not in a room",
            )
            .await;
        }
        ClientMessage::Hello { .. } => {
            send_error(
                outbound,
                metrics,
                ErrorCode::InvalidMessage,
                "connection is already initialized",
            )
            .await;
        }
    }
    LobbyFlow::Continue
}

async fn join_lobby<F>(
    _lobbies: &LobbyManager,
    outbound: &mpsc::Sender<Outbound>,
    metrics: &Metrics,
    _player: &LobbyPlayer,
    membership: &mut Option<LobbyMembership>,
    join: F,
) where
    F: FnOnce(&LobbyManager) -> Result<LobbyMembership, LobbyFailure>,
{
    if membership.is_some() {
        send_error(
            outbound,
            metrics,
            ErrorCode::InvalidMessage,
            "leave the current lobby before joining another",
        )
        .await;
        return;
    }
    match join(_lobbies) {
        Ok(joined) => *membership = Some(joined),
        Err(failure) => {
            send_error(outbound, metrics, failure.code(), failure.message()).await;
        }
    }
}

fn leave_lobby(
    lobbies: &LobbyManager,
    outbound: &mpsc::Sender<Outbound>,
    metrics: &Metrics,
    player: &LobbyPlayer,
    membership: &mut Option<LobbyMembership>,
) -> LobbyFlow {
    let Some(active) = membership.as_ref() else {
        send_error_sync(
            outbound,
            metrics,
            ErrorCode::NotInRoom,
            "you are not in a lobby",
        );
        return LobbyFlow::Continue;
    };
    match lobbies.leave(active.lobby_id, player.player_id) {
        Ok(()) => {
            *membership = None;
            lobbies.send_list(outbound);
            LobbyFlow::Continue
        }
        Err(failure) => {
            send_error_sync(outbound, metrics, failure.code(), failure.message());
            LobbyFlow::Continue
        }
    }
}

async fn run_connection(
    stream: &mut futures_util::stream::SplitStream<WebSocket>,
    outbound: &mpsc::Sender<Outbound>,
    manager: &RoomManager,
    metrics: &Metrics,
    config: &ServerConfig,
    session: &Session,
) {
    let mut limiter = RateWindow::new();

    loop {
        let message =
            match tokio::time::timeout(config.heartbeat_timeout, receive_client_message(stream))
                .await
            {
                Ok(Ok(Some(message))) => message,
                Ok(Ok(None)) | Err(_) => break,
                Ok(Err(message)) => {
                    send_error(outbound, metrics, ErrorCode::InvalidMessage, &message).await;
                    break;
                }
            };

        if !limiter.allow(message_kind(&message), config) {
            send_error(
                outbound,
                metrics,
                ErrorCode::RateLimited,
                "message rate exceeded",
            )
            .await;
            break;
        }

        match message {
            ClientMessage::Input { seq, move_dir } => {
                session.room.send(RoomCommand::Input {
                    player_id: session.player_id,
                    seq,
                    move_dir: sanitize_direction(move_dir),
                });
            }
            ClientMessage::Respawn => {
                session.room.send(RoomCommand::Respawn {
                    player_id: session.player_id,
                });
            }
            ClientMessage::Ping { client_time_ms } => {
                session.room.send(RoomCommand::Ping {
                    player_id: session.player_id,
                    client_time_ms,
                });
            }
            ClientMessage::Leave => {
                session.room.send(RoomCommand::DisconnectPlayer {
                    player_id: session.player_id,
                });
                manager.release_player(session.room.room_id(), session.player_id);
                break;
            }
            ClientMessage::Hello { .. } => {
                send_error(
                    outbound,
                    metrics,
                    ErrorCode::InvalidMessage,
                    "connection is already initialized",
                )
                .await;
            }
            ClientMessage::Join(_) | ClientMessage::Lobby(_) => {
                send_error(
                    outbound,
                    metrics,
                    ErrorCode::InvalidMessage,
                    "leave the room before using lobby operations",
                )
                .await;
            }
        }
    }
}

async fn receive_client_message(
    stream: &mut futures_util::stream::SplitStream<WebSocket>,
) -> Result<Option<ClientMessage>, String> {
    loop {
        let frame = match stream.next().await {
            Some(Ok(frame)) => frame,
            Some(Err(error)) => return Err(error.to_string()),
            None => return Ok(None),
        };
        match frame {
            Message::Text(text) => {
                return JsonCodec
                    .decode(text.as_bytes())
                    .map(Some)
                    .map_err(|error| error.to_string());
            }
            Message::Binary(_) => return Err("binary frames are not supported by JSON".to_owned()),
            Message::Close(_) => return Ok(None),
            Message::Ping(_) | Message::Pong(_) => {}
        }
    }
}

async fn send_error(
    outbound: &mpsc::Sender<Outbound>,
    metrics: &Metrics,
    code: ErrorCode,
    message: &str,
) {
    send_message(
        outbound,
        metrics,
        &ServerMessage::Error {
            code,
            message: message.to_owned(),
        },
    )
    .await;
}

fn send_error_sync(
    outbound: &mpsc::Sender<Outbound>,
    metrics: &Metrics,
    code: ErrorCode,
    message: &str,
) {
    let message = ServerMessage::Error {
        code,
        message: message.to_owned(),
    };
    let Ok(bytes) = JsonCodec.encode(&message) else {
        return;
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return;
    };
    let bytes = text.len();
    let text: Arc<str> = Arc::from(text);
    if outbound.try_send(Outbound::Text(text)).is_ok() {
        metrics.record_outbound(bytes);
        metrics.record_queue_enqueued();
    }
}

async fn send_message(
    outbound: &mpsc::Sender<Outbound>,
    metrics: &Metrics,
    message: &ServerMessage,
) {
    let Ok(bytes) = JsonCodec.encode(message) else {
        return;
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return;
    };
    let bytes = text.len();
    let text: Arc<str> = Arc::from(text);
    if outbound.try_send(Outbound::Text(text)).is_ok() {
        metrics.record_outbound(bytes);
        metrics.record_queue_enqueued();
    }
}

fn failure_message(failure: JoinFailure) -> String {
    match failure {
        JoinFailure::RoomFull => "all rooms are full".to_owned(),
        JoinFailure::Internal => "server could not allocate a room".to_owned(),
        JoinFailure::ReconnectInvalid => "reconnect token is invalid or expired".to_owned(),
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis() as u64)
}

fn validate_name(name: String, max_chars: usize) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > max_chars
        || trimmed.chars().any(char::is_control)
    {
        return None;
    }
    Some(trimmed.to_owned())
}

fn sanitize_direction(direction: Vec2) -> Vec2 {
    if !direction.is_finite() {
        return Vec2::ZERO;
    }
    let clamped = direction.clamp(Vec2::new(-1.0, -1.0), Vec2::new(1.0, 1.0));
    if clamped.length_squared() > 1.0 {
        clamped.normalized_or_zero()
    } else {
        clamped
    }
}
