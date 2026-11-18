//! In-process lobby creation, membership, readiness, and room handoff.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::sync::{Arc, Mutex};

use protocol::{
    BotDifficulty, CodecId, Color, ErrorCode, GameKind, LobbyId, LobbyMember, LobbyStateData,
    LobbySummary, PlayerId, ServerMessage, Visibility,
};
use tokio::sync::mpsc;

use crate::config::ServerConfig;
use crate::manager::{RoomManager, RoomSession};
use crate::metrics::Metrics;
use crate::room::{Outbound, RoomOptions, encode_outbound};

const CODE_LEN: usize = 5;
const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// Reason a lobby operation could not be completed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LobbyFailure {
    /// No lobby matched the ID or code.
    NotFound,
    /// The lobby already has its maximum number of players.
    Full,
    /// The lobby is private and cannot be joined by ID.
    Private,
    /// The lobby has already started.
    InProgress,
    /// The player is not a member of the lobby.
    NotMember,
    /// The player is not the host.
    NotHost,
    /// One or more guests are not ready.
    NotReady,
    /// The lobby name, capacity, or visibility is invalid.
    Invalid,
    /// The server could not allocate a room.
    Internal,
}

impl LobbyFailure {
    /// Protocol error code for this failure.
    #[must_use]
    pub const fn code(self) -> ErrorCode {
        match self {
            Self::NotFound => ErrorCode::LobbyNotFound,
            Self::Full => ErrorCode::LobbyFull,
            Self::Private => ErrorCode::LobbyPrivate,
            Self::InProgress => ErrorCode::LobbyInProgress,
            Self::NotMember => ErrorCode::NotInRoom,
            Self::NotHost | Self::NotReady | Self::Invalid => ErrorCode::InvalidMessage,
            Self::Internal => ErrorCode::Internal,
        }
    }

    /// Human-readable description for the client.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::NotFound => "lobby not found",
            Self::Full => "lobby is full",
            Self::Private => "private lobbies can only be joined by invite code",
            Self::InProgress => "lobby has already started",
            Self::NotMember => "you are not in a lobby",
            Self::NotHost => "only the host can start the lobby",
            Self::NotReady => "all guests must be ready before starting",
            Self::Invalid => "lobby settings are invalid",
            Self::Internal => "server could not start the lobby",
        }
    }
}

impl fmt::Display for LobbyFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.message())
    }
}

/// Connection-owned identity presented to the lobby manager.
#[derive(Clone)]
pub struct LobbyPlayer {
    /// Unique player identity for this connection.
    pub player_id: PlayerId,
    /// Display name.
    pub name: String,
    /// Display color.
    pub color: Color,
    /// Codec negotiated by the connection.
    pub codec: CodecId,
    /// Encoded outbound queue for lobby state broadcasts.
    pub outbound: mpsc::Sender<Outbound>,
}

/// Event delivered when a lobby starts or closes.
pub enum LobbyEvent {
    /// The lobby transitioned into a room.
    Started {
        /// Handle for the assigned room.
        room: RoomSession,
        /// Player identity used in the room.
        player_id: PlayerId,
    },
    /// The lobby closed before starting.
    Closed {
        /// Human-readable reason.
        reason: String,
    },
}

/// A connection's membership handle.
pub struct LobbyMembership {
    /// Lobby identity.
    pub lobby_id: LobbyId,
    /// Player identity within the lobby.
    pub player_id: PlayerId,
    /// Start or close notifications.
    pub events: mpsc::Receiver<LobbyEvent>,
}

struct Member {
    name: String,
    color: Color,
    codec: CodecId,
    ready: bool,
    host: bool,
    outbound: mpsc::Sender<Outbound>,
    events: mpsc::Sender<LobbyEvent>,
}

struct Lobby {
    id: LobbyId,
    code: String,
    name: String,
    visibility: Visibility,
    human_only: bool,
    bot_difficulty: BotDifficulty,
    max_players: u16,
    game: GameKind,
    in_progress: bool,
    members: BTreeMap<PlayerId, Member>,
}

impl Lobby {
    fn state(&self, self_id: PlayerId) -> LobbyStateData {
        let mut members = self
            .members
            .iter()
            .map(|(&player_id, member)| LobbyMember {
                player_id,
                name: member.name.clone(),
                ready: member.ready,
                host: member.host,
            })
            .collect::<Vec<_>>();
        members.sort_by_key(|member| (!member.host, member.player_id));
        LobbyStateData {
            self_id,
            id: self.id,
            code: self.code.clone(),
            name: self.name.clone(),
            game: self.game,
            visibility: self.visibility,
            human_only: self.human_only,
            bot_difficulty: self.bot_difficulty,
            max_players: self.max_players,
            in_progress: self.in_progress,
            members,
        }
    }

    fn summary(&self) -> LobbySummary {
        LobbySummary {
            id: self.id,
            name: self.name.clone(),
            game: self.game,
            visibility: self.visibility,
            human_only: self.human_only,
            bot_difficulty: self.bot_difficulty,
            players: u16::try_from(self.members.len()).unwrap_or(u16::MAX),
            max_players: self.max_players,
            in_progress: self.in_progress,
        }
    }
}

#[derive(Default)]
struct Inner {
    lobbies: BTreeMap<LobbyId, Lobby>,
    codes: HashMap<String, LobbyId>,
    next_id: u64,
    next_code_seed: u64,
}

struct StartMember {
    player_id: PlayerId,
    name: String,
    color: Color,
    codec: CodecId,
    outbound: mpsc::Sender<Outbound>,
}

/// Owns lobby metadata and coordinates the handoff into rooms.
pub struct LobbyManager {
    config: Arc<ServerConfig>,
    metrics: Arc<Metrics>,
    rooms: Arc<RoomManager>,
    inner: Mutex<Inner>,
}

impl LobbyManager {
    /// Creates an empty lobby manager.
    #[must_use]
    pub fn new(config: Arc<ServerConfig>, metrics: Arc<Metrics>, rooms: Arc<RoomManager>) -> Self {
        Self {
            config,
            metrics,
            rooms,
            inner: Mutex::new(Inner {
                next_id: 1,
                next_code_seed: 0x9e37_79b9_7f4a_7c15,
                ..Inner::default()
            }),
        }
    }

    /// Lists public lobbies that have not started.
    #[must_use]
    pub fn list(&self) -> Vec<LobbySummary> {
        let inner = self.lock();
        inner
            .lobbies
            .values()
            .filter(|lobby| lobby.visibility == Visibility::Public && !lobby.in_progress)
            .map(Lobby::summary)
            .collect()
    }

    /// Creates a lobby and makes the player its host.
    #[allow(clippy::too_many_arguments)]
    pub fn create(
        &self,
        player: LobbyPlayer,
        game: GameKind,
        name: String,
        visibility: Visibility,
        human_only: bool,
        max_players: u16,
        bot_difficulty: BotDifficulty,
    ) -> Result<LobbyMembership, LobbyFailure> {
        let name =
            validate_lobby_name(&name, self.config.max_name_chars).ok_or(LobbyFailure::Invalid)?;
        let room_limit = self.config.max_players_for(game);
        if max_players == 0 || max_players > room_limit {
            return Err(LobbyFailure::Invalid);
        }

        let (event_tx, event_rx) = mpsc::channel(4);
        let mut inner = self.lock();
        if inner.lobbies.len() >= self.config.max_rooms {
            return Err(LobbyFailure::Full);
        }
        let id = LobbyId(inner.next_id);
        inner.next_id = inner.next_id.checked_add(1).ok_or(LobbyFailure::Internal)?;
        let code = loop {
            let seed = inner.next_code_seed;
            inner.next_code_seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let candidate = make_code(seed);
            if !inner.codes.contains_key(&candidate) {
                break candidate;
            }
        };

        let mut members = BTreeMap::new();
        members.insert(
            player.player_id,
            Member {
                name: player.name,
                color: player.color,
                codec: player.codec,
                ready: true,
                host: true,
                outbound: player.outbound,
                events: event_tx,
            },
        );
        let lobby = Lobby {
            id,
            code: code.clone(),
            name,
            visibility,
            human_only,
            bot_difficulty,
            max_players,
            game,
            in_progress: false,
            members,
        };
        inner.codes.insert(code, id);
        inner.lobbies.insert(id, lobby);
        self.metrics.lobby_created();
        if let Some(lobby) = inner.lobbies.get(&id) {
            broadcast_lobby_state(lobby, &self.metrics);
        }
        tracing::info!(
            %id,
            visibility = ?visibility,
            max_players,
            human_only,
            bot_difficulty = %bot_difficulty,
            "lobby created"
        );
        Ok(LobbyMembership {
            lobby_id: id,
            player_id: player.player_id,
            events: event_rx,
        })
    }

    /// Joins a public lobby by ID.
    pub fn join_by_id(
        &self,
        player: LobbyPlayer,
        lobby_id: LobbyId,
    ) -> Result<LobbyMembership, LobbyFailure> {
        let mut inner = self.lock();
        let visibility = inner
            .lobbies
            .get(&lobby_id)
            .map(|lobby| lobby.visibility)
            .ok_or(LobbyFailure::NotFound)?;
        if visibility == Visibility::Private {
            return Err(LobbyFailure::Private);
        }
        self.join_locked(&mut inner, player, lobby_id)
    }

    /// Joins a lobby by invite code. Codes are case-insensitive.
    pub fn join_by_code(
        &self,
        player: LobbyPlayer,
        code: &str,
    ) -> Result<LobbyMembership, LobbyFailure> {
        let code = normalize_code(code);
        let mut inner = self.lock();
        let lobby_id = *inner.codes.get(&code).ok_or(LobbyFailure::NotFound)?;
        self.join_locked(&mut inner, player, lobby_id)
    }

    fn join_locked(
        &self,
        inner: &mut Inner,
        player: LobbyPlayer,
        lobby_id: LobbyId,
    ) -> Result<LobbyMembership, LobbyFailure> {
        let lobby = inner
            .lobbies
            .get_mut(&lobby_id)
            .ok_or(LobbyFailure::NotFound)?;
        if lobby.in_progress {
            return Err(LobbyFailure::InProgress);
        }
        if lobby.members.len() >= usize::from(lobby.max_players) {
            return Err(LobbyFailure::Full);
        }
        if lobby.members.contains_key(&player.player_id) {
            return Err(LobbyFailure::Invalid);
        }
        let (event_tx, event_rx) = mpsc::channel(4);
        lobby.members.insert(
            player.player_id,
            Member {
                name: player.name,
                color: player.color,
                codec: player.codec,
                ready: false,
                host: false,
                outbound: player.outbound,
                events: event_tx,
            },
        );
        self.metrics.record_lobby_join();
        broadcast_lobby_state(lobby, &self.metrics);
        tracing::info!(%lobby_id, player_id = %player.player_id, "lobby joined");
        Ok(LobbyMembership {
            lobby_id,
            player_id: player.player_id,
            events: event_rx,
        })
    }

    /// Removes a player and promotes a new host when needed.
    pub fn leave(&self, lobby_id: LobbyId, player_id: PlayerId) -> Result<(), LobbyFailure> {
        let mut inner = self.lock();
        let Some(lobby) = inner.lobbies.get_mut(&lobby_id) else {
            return Err(LobbyFailure::NotFound);
        };
        if lobby.in_progress {
            return Err(LobbyFailure::InProgress);
        }
        let Some(removed) = lobby.members.remove(&player_id) else {
            return Err(LobbyFailure::NotMember);
        };
        if lobby.members.is_empty() {
            let code = lobby.code.clone();
            inner.lobbies.remove(&lobby_id);
            inner.codes.remove(&code);
            self.metrics.lobby_closed();
            tracing::info!(%lobby_id, "lobby closed");
            return Ok(());
        }
        if removed.host {
            if let Some((&new_host_id, new_host)) = lobby.members.iter_mut().next() {
                new_host.host = true;
                tracing::info!(%lobby_id, player_id = %new_host_id, "lobby host migrated");
            }
        }
        broadcast_lobby_state(lobby, &self.metrics);
        tracing::info!(%lobby_id, player_id = %player_id, "lobby left");
        Ok(())
    }

    /// Updates a member's ready flag and broadcasts the roster.
    pub fn set_ready(
        &self,
        lobby_id: LobbyId,
        player_id: PlayerId,
        ready: bool,
    ) -> Result<(), LobbyFailure> {
        let mut inner = self.lock();
        let lobby = inner
            .lobbies
            .get_mut(&lobby_id)
            .ok_or(LobbyFailure::NotFound)?;
        if lobby.in_progress {
            return Err(LobbyFailure::InProgress);
        }
        let member = lobby
            .members
            .get_mut(&player_id)
            .ok_or(LobbyFailure::NotMember)?;
        member.ready = ready;
        broadcast_lobby_state(lobby, &self.metrics);
        Ok(())
    }

    /// Starts a lobby as host, requiring every guest to be ready.
    pub async fn start(&self, lobby_id: LobbyId, player_id: PlayerId) -> Result<(), LobbyFailure> {
        let (members, human_only, game, bot_difficulty) = {
            let mut inner = self.lock();
            let lobby = inner
                .lobbies
                .get_mut(&lobby_id)
                .ok_or(LobbyFailure::NotFound)?;
            if lobby.in_progress {
                return Err(LobbyFailure::InProgress);
            }
            let Some(host) = lobby.members.get(&player_id) else {
                return Err(LobbyFailure::NotMember);
            };
            if !host.host {
                return Err(LobbyFailure::NotHost);
            }
            if lobby
                .members
                .values()
                .any(|member| !member.host && !member.ready)
            {
                return Err(LobbyFailure::NotReady);
            }
            lobby.in_progress = true;
            broadcast_lobby_state(lobby, &self.metrics);
            let members = lobby
                .members
                .iter()
                .map(|(&player_id, member)| StartMember {
                    player_id,
                    name: member.name.clone(),
                    color: member.color,
                    codec: member.codec,
                    outbound: member.outbound.clone(),
                })
                .collect::<Vec<_>>();
            (members, lobby.human_only, lobby.game, lobby.bot_difficulty)
        };

        let room_id = match self.rooms.create_lobby_room(RoomOptions {
            human_only,
            game,
            bot_difficulty: Some(bot_difficulty),
        }) {
            Ok(room_id) => room_id,
            Err(_) => {
                self.revert_start(lobby_id);
                return Err(LobbyFailure::Internal);
            }
        };

        let mut sessions = Vec::with_capacity(members.len());
        for member in &members {
            match self
                .rooms
                .add_player(
                    room_id,
                    member.player_id,
                    member.name.clone(),
                    member.color,
                    member.codec,
                    member.outbound.clone(),
                )
                .await
            {
                Ok(session) => sessions.push((member.player_id, session)),
                Err(failure) => {
                    for (added_id, session) in sessions {
                        session.send(crate::room::RoomCommand::DisconnectPlayer {
                            player_id: added_id,
                        });
                        self.rooms.release_player(room_id, added_id);
                    }
                    self.revert_start(lobby_id);
                    tracing::warn!(%lobby_id, ?failure, "lobby start failed");
                    return Err(LobbyFailure::Internal);
                }
            }
        }

        let lobby = {
            let mut inner = self.lock();
            let lobby = inner
                .lobbies
                .remove(&lobby_id)
                .ok_or(LobbyFailure::NotFound)?;
            inner.codes.remove(&lobby.code);
            lobby
        };
        self.metrics.lobby_started();
        tracing::info!(
            %lobby_id,
            %room_id,
            players = lobby.members.len(),
            human_only,
            bot_difficulty = %bot_difficulty,
            "lobby started"
        );

        for (player_id, session) in sessions {
            let Some(member) = lobby.members.get(&player_id) else {
                session.send(crate::room::RoomCommand::DisconnectPlayer { player_id });
                self.rooms.release_player(room_id, player_id);
                continue;
            };
            let event = LobbyEvent::Started {
                room: session,
                player_id,
            };
            match member.events.try_send(event) {
                Ok(()) => {}
                Err(
                    tokio::sync::mpsc::error::TrySendError::Full(event)
                    | tokio::sync::mpsc::error::TrySendError::Closed(event),
                ) => {
                    if let LobbyEvent::Started { room, player_id } = event {
                        room.send(crate::room::RoomCommand::DisconnectPlayer { player_id });
                        self.rooms.release_player(room_id, player_id);
                    }
                }
            }
        }
        Ok(())
    }

    fn revert_start(&self, lobby_id: LobbyId) {
        let mut inner = self.lock();
        if let Some(lobby) = inner.lobbies.get_mut(&lobby_id) {
            lobby.in_progress = false;
            broadcast_lobby_state(lobby, &self.metrics);
        }
    }

    /// Sends the current public lobby list directly to one connection.
    pub fn send_list(&self, outbound: &mpsc::Sender<Outbound>, codec: CodecId) {
        let message = ServerMessage::LobbyList {
            lobbies: self.list(),
        };
        send_message(outbound, &self.metrics, codec, &message);
    }

    /// Sends one member's current lobby state directly to its connection.
    pub fn send_state(
        &self,
        membership: &LobbyMembership,
        outbound: &mpsc::Sender<Outbound>,
        codec: CodecId,
    ) {
        let inner = self.lock();
        let Some(lobby) = inner.lobbies.get(&membership.lobby_id) else {
            return;
        };
        let message = ServerMessage::LobbyState {
            lobby: lobby.state(membership.player_id),
        };
        send_message(outbound, &self.metrics, codec, &message);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn broadcast_lobby_state(lobby: &Lobby, metrics: &Metrics) {
    for (&player_id, member) in &lobby.members {
        let message = ServerMessage::LobbyState {
            lobby: lobby.state(player_id),
        };
        let Ok(outbound) = encode_outbound(member.codec, &message) else {
            continue;
        };
        let len = outbound.len();
        if member.outbound.try_send(outbound).is_ok() {
            metrics.record_outbound(len);
            metrics.record_queue_enqueued();
        }
    }
}

fn send_message(
    outbound_send: &mpsc::Sender<Outbound>,
    metrics: &Metrics,
    codec: CodecId,
    message: &ServerMessage,
) {
    let Ok(outbound) = encode_outbound(codec, message) else {
        return;
    };
    let len = outbound.len();
    if outbound_send.try_send(outbound).is_ok() {
        metrics.record_outbound(len);
        metrics.record_queue_enqueued();
    }
}

fn validate_lobby_name(name: &str, max_chars: usize) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > max_chars
        || trimmed.chars().any(char::is_control)
    {
        return None;
    }
    Some(trimmed.to_owned())
}

fn normalize_code(code: &str) -> String {
    code.trim().to_ascii_uppercase()
}

fn make_code(mut seed: u64) -> String {
    let mut code = String::with_capacity(CODE_LEN);
    for _ in 0..CODE_LEN {
        seed = seed
            .wrapping_mul(2_862_933_555_777_941_757)
            .wrapping_add(3_037_000_493);
        let index = (seed >> 33) as usize % CODE_ALPHABET.len();
        code.push(char::from(CODE_ALPHABET[index]));
    }
    code
}

#[cfg(test)]
mod tests {
    use super::{make_code, normalize_code, validate_lobby_name};

    #[test]
    fn codes_are_short_and_use_the_expected_alphabet() {
        let code = make_code(123);
        assert_eq!(code.len(), 5);
        assert!(code.bytes().all(|byte| byte != b'0' && byte != b'O'));
    }

    #[test]
    fn codes_are_normalized() {
        assert_eq!(normalize_code("  ab12c "), "AB12C");
    }

    #[test]
    fn lobby_names_are_validated() {
        assert_eq!(validate_lobby_name("  Room  ", 24).as_deref(), Some("Room"));
        assert!(validate_lobby_name("   ", 24).is_none());
        assert!(validate_lobby_name("a\nb", 24).is_none());
        assert!(validate_lobby_name(&"a".repeat(25), 24).is_none());
    }
}
