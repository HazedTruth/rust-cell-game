//! WebSocket handshake, validation, rate limiting, and room command forwarding.

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::ws::{CloseFrame, Message, WebSocket};
use futures_util::{SinkExt, StreamExt};
use protocol::{
    ClientMessage, CodecId, ErrorCode, JoinRequest, JsonCodec, PlayerId, ServerCodec,
    ServerMessage, Vec2,
};
use tokio::sync::mpsc;

use crate::manager::{JoinFailure, RoomManager, RoomSession};
use crate::metrics::Metrics;
use crate::room::{Outbound, RoomCommand};

struct RateWindow {
    started: Instant,
    total: u32,
    inputs: u32,
    pings: u32,
}

impl RateWindow {
    fn new() -> Self {
        Self {
            started: Instant::now(),
            total: 0,
            inputs: 0,
            pings: 0,
        }
    }

    fn allow(
        &mut self,
        kind: MessageKind,
        max_total: u32,
        max_inputs: u32,
        max_pings: u32,
    ) -> bool {
        if self.started.elapsed() >= Duration::from_secs(1) {
            self.started = Instant::now();
            self.total = 0;
            self.inputs = 0;
            self.pings = 0;
        }
        self.total = self.total.saturating_add(1);
        if self.total > max_total {
            return false;
        }
        match kind {
            MessageKind::Input => {
                self.inputs = self.inputs.saturating_add(1);
                self.inputs <= max_inputs
            }
            MessageKind::Ping => {
                self.pings = self.pings.saturating_add(1);
                self.pings <= max_pings
            }
            MessageKind::Other => true,
        }
    }
}

#[derive(Clone, Copy)]
enum MessageKind {
    Input,
    Ping,
    Other,
}

struct Session {
    room: RoomSession,
    player_id: PlayerId,
}

/// Handles one accepted WebSocket until it closes.
pub async fn handle_socket(socket: WebSocket, manager: Arc<RoomManager>, metrics: Arc<Metrics>) {
    metrics.connection_opened();
    let config = manager.config().clone();
    let (mut sink, mut stream) = socket.split();
    let (outbound_tx, mut outbound_rx) = mpsc::channel(config.outbound_queue_capacity);

    let writer_metrics = Arc::clone(&metrics);
    let mut writer = tokio::spawn(async move {
        let mut failed = false;
        while let Some(message) = outbound_rx.recv().await {
            writer_metrics.record_queue_dequeued();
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

    let mut session = run_handshake(&mut stream, &outbound_tx, &manager, &metrics, &config).await;

    if let Some(active) = session.as_ref() {
        run_connection(
            &mut stream,
            &outbound_tx,
            &manager,
            &metrics,
            &config,
            active,
        )
        .await;
    }

    if let Some(active) = session.take() {
        active.room.send(RoomCommand::DisconnectPlayer {
            player_id: active.player_id,
        });
        manager.release_player(active.room.room_id(), active.player_id);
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
    drop(outbound_tx);
    let _ = tokio::time::timeout(Duration::from_millis(500), &mut writer).await;
    writer.abort();
    metrics.connection_closed();
}

async fn run_handshake(
    stream: &mut futures_util::stream::SplitStream<WebSocket>,
    outbound: &mpsc::Sender<Outbound>,
    manager: &RoomManager,
    metrics: &Metrics,
    config: &crate::config::ServerConfig,
) -> Option<Session> {
    let mut limiter = RateWindow::new();

    let hello = match tokio::time::timeout(config.handshake_timeout, receive_client_message(stream))
        .await
    {
        Ok(Ok(Some(message))) => message,
        Ok(Ok(None)) | Err(_) => {
            send_error(
                outbound,
                metrics,
                ErrorCode::InvalidMessage,
                "handshake timed out",
            )
            .await;
            return None;
        }
        Ok(Err(message)) => {
            send_error(outbound, metrics, ErrorCode::InvalidMessage, &message).await;
            return None;
        }
    };

    if !limiter.allow(
        MessageKind::Other,
        config.max_client_messages_per_second,
        config.max_inputs_per_second,
        config.max_pings_per_second,
    ) {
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

    let join = match tokio::time::timeout(config.handshake_timeout, receive_client_message(stream))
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

    if !limiter.allow(
        MessageKind::Other,
        config.max_client_messages_per_second,
        config.max_inputs_per_second,
        config.max_pings_per_second,
    ) {
        send_error(
            outbound,
            metrics,
            ErrorCode::RateLimited,
            "message rate exceeded",
        )
        .await;
        return None;
    }

    let (player_id, join_result) = match join {
        ClientMessage::Join(JoinRequest::QuickJoin) => {
            let player_id = manager.next_player_id();
            (
                player_id,
                manager
                    .quick_join(player_id, name, color, None, outbound.clone())
                    .await,
            )
        }
        ClientMessage::Join(JoinRequest::Reconnect { token }) => {
            let player_id = manager.next_player_id();
            (
                player_id,
                manager
                    .quick_join(player_id, name, color, Some(token), outbound.clone())
                    .await,
            )
        }
        ClientMessage::Join(JoinRequest::LobbyByCode { .. }) => {
            send_error(
                outbound,
                metrics,
                ErrorCode::LobbyNotFound,
                "lobbies are not available in this MVP",
            )
            .await;
            return None;
        }
        _ => {
            send_error(
                outbound,
                metrics,
                ErrorCode::InvalidMessage,
                "second message must be Join",
            )
            .await;
            return None;
        }
    };

    match join_result {
        Ok(room) => Some(Session { room, player_id }),
        Err(failure) => {
            send_error(outbound, metrics, failure.code(), &failure_message(failure)).await;
            None
        }
    }
}

async fn run_connection(
    stream: &mut futures_util::stream::SplitStream<WebSocket>,
    outbound: &mpsc::Sender<Outbound>,
    manager: &RoomManager,
    metrics: &Metrics,
    config: &crate::config::ServerConfig,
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

        let kind = match &message {
            ClientMessage::Input { .. } => MessageKind::Input,
            ClientMessage::Ping { .. } => MessageKind::Ping,
            _ => MessageKind::Other,
        };
        if !limiter.allow(
            kind,
            config.max_client_messages_per_second,
            config.max_inputs_per_second,
            config.max_pings_per_second,
        ) {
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
                    "lobby operations are not available in this MVP",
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

fn failure_message(failure: JoinFailure) -> String {
    match failure {
        JoinFailure::RoomFull => "all rooms are full".to_owned(),
        JoinFailure::Internal => "server could not allocate a room".to_owned(),
        JoinFailure::ReconnectInvalid => "reconnect token is invalid or expired".to_owned(),
    }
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
