//! Wire protocol types and serialization boundaries.
//!
//! The MVP uses JSON, but messages are defined independently of the encoding so
//! a binary codec can be added without changing simulation or call sites.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::ops::{Add, Div, Mul, Neg, Sub};

use serde::{Deserialize, Serialize};

/// Version of the logical message protocol.
pub const PROTOCOL_VERSION: u16 = 3;

/// Version of the shared content and tuning data.
pub const CONTENT_VERSION: u16 = 1;

/// Serialization formats supported by the protocol boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CodecId {
    /// Human-readable JSON text frames.
    Json,
    /// Compact binary frames. Reserved for a future codec implementation.
    Postcard,
}

/// WebSocket frame type used by a codec.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameKind {
    /// UTF-8 text frame.
    Text,
    /// Binary frame.
    Binary,
}

/// Failure while encoding or decoding a protocol message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodecError {
    /// The message could not be encoded.
    Encode(String),
    /// The frame could not be decoded.
    Decode(String),
}

impl CodecError {
    /// Creates an encoding error.
    #[must_use]
    pub fn encode(message: impl Into<String>) -> Self {
        Self::Encode(message.into())
    }

    /// Creates a decoding error.
    #[must_use]
    pub fn decode(message: impl Into<String>) -> Self {
        Self::Decode(message.into())
    }
}

impl fmt::Display for CodecError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Encode(message) => write!(formatter, "encode error: {message}"),
            Self::Decode(message) => write!(formatter, "decode error: {message}"),
        }
    }
}

impl Error for CodecError {}

/// Server-side encoding and decoding boundary.
pub trait ServerCodec: Send + Sync {
    /// Codec identifier negotiated during the handshake.
    fn id(&self) -> CodecId;

    /// WebSocket frame kind produced by this codec.
    fn frame_kind(&self) -> FrameKind;

    /// Encodes a server message.
    fn encode(&self, message: &ServerMessage) -> Result<Vec<u8>, CodecError>;

    /// Decodes a client message.
    fn decode(&self, bytes: &[u8]) -> Result<ClientMessage, CodecError>;
}

/// Client-side encoding and decoding boundary.
pub trait ClientCodec: Send + Sync {
    /// Codec identifier negotiated during the handshake.
    fn id(&self) -> CodecId;

    /// WebSocket frame kind produced by this codec.
    fn frame_kind(&self) -> FrameKind;

    /// Encodes a client message.
    fn encode(&self, message: &ClientMessage) -> Result<Vec<u8>, CodecError>;

    /// Decodes a server message.
    fn decode(&self, bytes: &[u8]) -> Result<ServerMessage, CodecError>;
}

/// JSON implementation of the protocol codecs.
#[derive(Debug, Default, Clone, Copy)]
pub struct JsonCodec;

impl ServerCodec for JsonCodec {
    fn id(&self) -> CodecId {
        CodecId::Json
    }

    fn frame_kind(&self) -> FrameKind {
        FrameKind::Text
    }

    fn encode(&self, message: &ServerMessage) -> Result<Vec<u8>, CodecError> {
        serde_json::to_vec(message).map_err(|error| CodecError::encode(error.to_string()))
    }

    fn decode(&self, bytes: &[u8]) -> Result<ClientMessage, CodecError> {
        serde_json::from_slice(bytes).map_err(|error| CodecError::decode(error.to_string()))
    }
}

impl ClientCodec for JsonCodec {
    fn id(&self) -> CodecId {
        CodecId::Json
    }

    fn frame_kind(&self) -> FrameKind {
        FrameKind::Text
    }

    fn encode(&self, message: &ClientMessage) -> Result<Vec<u8>, CodecError> {
        serde_json::to_vec(message).map_err(|error| CodecError::encode(error.to_string()))
    }

    fn decode(&self, bytes: &[u8]) -> Result<ServerMessage, CodecError> {
        serde_json::from_slice(bytes).map_err(|error| CodecError::decode(error.to_string()))
    }
}

macro_rules! id_type {
    ($name:ident, $inner:ty) => {
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(pub $inner);

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(formatter)
            }
        }
    };
}

id_type!(PlayerId, u64);
id_type!(RoomId, u64);
id_type!(SlotId, u32);
id_type!(CellId, u64);
id_type!(FoodId, u64);
id_type!(Tick, u64);
id_type!(LobbyId, u64);

/// A two-dimensional vector used by simulation and wire messages.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Vec2 {
    /// Horizontal component.
    pub x: f32,
    /// Vertical component.
    pub y: f32,
}

impl Vec2 {
    /// The zero vector.
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    /// Creates a vector.
    #[must_use]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// Squared length.
    #[must_use]
    pub fn length_squared(self) -> f32 {
        self.x * self.x + self.y * self.y
    }

    /// Euclidean length.
    #[must_use]
    pub fn length(self) -> f32 {
        self.length_squared().sqrt()
    }

    /// Returns a unit vector, or zero for a zero-length or non-finite vector.
    #[must_use]
    pub fn normalized_or_zero(self) -> Self {
        let length = self.length();
        if length > f32::EPSILON && length.is_finite() {
            self / length
        } else {
            Self::ZERO
        }
    }

    /// Clamps each component to a range.
    #[must_use]
    pub fn clamp(self, min: Self, max: Self) -> Self {
        Self {
            x: self.x.clamp(min.x, max.x),
            y: self.y.clamp(min.y, max.y),
        }
    }

    /// Returns true when both components are finite.
    #[must_use]
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

impl Add for Vec2 {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }
}

impl Sub for Vec2 {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }
}

impl Mul<f32> for Vec2 {
    type Output = Self;

    fn mul(self, scalar: f32) -> Self {
        Self::new(self.x * scalar, self.y * scalar)
    }
}

impl Div<f32> for Vec2 {
    type Output = Self;

    fn div(self, scalar: f32) -> Self {
        Self::new(self.x / scalar, self.y / scalar)
    }
}

impl Neg for Vec2 {
    type Output = Self;

    fn neg(self) -> Self {
        Self::new(-self.x, -self.y)
    }
}

/// An RGB color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color {
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
}

impl Color {
    /// Creates a color.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

/// Bot behavior preset chosen by server configuration or a lobby host.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BotDifficulty {
    /// Slow reactions, noisy aim, and short perception.
    Easy,
    /// Default room-fill behavior.
    #[default]
    Normal,
    /// Fast reactions and aggressive target selection.
    Hard,
    /// Maximum reaction speed, aim accuracy, and perception.
    Expert,
}

impl BotDifficulty {
    /// All presets in increasing difficulty order.
    pub const ALL: [Self; 4] = [Self::Easy, Self::Normal, Self::Hard, Self::Expert];

    /// Short human-readable label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Easy => "Easy",
            Self::Normal => "Normal",
            Self::Hard => "Hard",
            Self::Expert => "Expert",
        }
    }

    /// Returns the next preset, wrapping from Expert back to Easy.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Easy => Self::Normal,
            Self::Normal => Self::Hard,
            Self::Hard => Self::Expert,
            Self::Expert => Self::Easy,
        }
    }
}

impl fmt::Display for BotDifficulty {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.label())
    }
}

impl std::str::FromStr for BotDifficulty {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "easy" => Ok(Self::Easy),
            "normal" | "medium" => Ok(Self::Normal),
            "hard" => Ok(Self::Hard),
            "expert" => Ok(Self::Expert),
            other => Err(format!(
                "unknown bot difficulty {other:?}; expected easy, normal, hard, or expert"
            )),
        }
    }
}

/// Game type hosted by a room.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GameKind {
    /// The cell game.
    Cell,
}

/// Lobby visibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Visibility {
    /// Listed in the lobby browser.
    Public,
    /// Joinable only by invite code.
    Private,
}

/// Simulation configuration shared with clients.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorldConfig {
    /// Lower world bound.
    pub bounds_min: Vec2,
    /// Upper world bound.
    pub bounds_max: Vec2,
    /// Authoritative ticks per second.
    pub tick_rate: u16,
    /// Snapshots per second.
    pub snapshot_rate: u16,
    /// Target number of food entities.
    pub food_target: u32,
    /// Maximum players in the room.
    pub max_players: u16,
    /// Mass of a newly spawned cell.
    pub starting_mass: f32,
    /// Maximum cell mass.
    pub max_mass: f32,
    /// Respawn delay in simulation ticks.
    pub respawn_delay_ticks: u32,
}

impl Default for WorldConfig {
    fn default() -> Self {
        Self {
            bounds_min: Vec2::new(-3_000.0, -3_000.0),
            bounds_max: Vec2::new(3_000.0, 3_000.0),
            tick_rate: 30,
            snapshot_rate: 30,
            food_target: 2_000,
            max_players: 50,
            starting_mass: 10.0,
            max_mass: 10_000.0,
            respawn_delay_ticks: 90,
        }
    }
}

/// Authoritative state of a cell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CellState {
    /// Entity ID.
    pub id: CellId,
    /// Owning slot.
    pub slot_id: SlotId,
    /// Display name.
    pub name: String,
    /// Display color.
    pub color: Color,
    /// Position.
    pub pos: Vec2,
    /// Velocity in units per second.
    pub vel: Vec2,
    /// Mass.
    pub mass: f32,
    /// Radius derived from mass.
    pub radius: f32,
    /// Whether the cell is alive.
    pub alive: bool,
}

/// State of a food entity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoodState {
    /// Entity ID.
    pub id: FoodId,
    /// Position.
    pub pos: Vec2,
    /// Mass.
    pub mass: f32,
    /// Radius derived from mass.
    pub radius: f32,
}

/// Leaderboard entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LeaderboardEntry {
    /// Slot ID.
    pub slot_id: SlotId,
    /// Display name.
    pub name: String,
    /// Current mass.
    pub mass: f32,
}

/// World event included with a snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum WorldEvent {
    /// One cell ate another cell.
    CellEaten {
        /// Eater slot.
        eater_slot: SlotId,
        /// Eaten slot.
        eaten_slot: SlotId,
        /// Eater name.
        eater_name: String,
        /// Eaten name.
        eaten_name: String,
    },
}

/// Join request sent after the handshake.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum JoinRequest {
    /// Join the best available room.
    QuickJoin,
    /// Reconnect to an existing slot during grace.
    Reconnect {
        /// Opaque reconnect token.
        token: String,
    },
    /// Join a lobby by invite code.
    LobbyByCode {
        /// Invite code.
        code: String,
    },
}

/// Lobby operations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LobbyRequest {
    /// List public lobbies.
    List,
    /// Create a lobby.
    Create {
        /// Display name.
        name: String,
        /// Public or private.
        visibility: Visibility,
        /// Whether bots are disabled.
        human_only: bool,
        /// Maximum players.
        max_players: u16,
        /// Bot behavior preset for the resulting room.
        bot_difficulty: BotDifficulty,
    },
    /// Join a public lobby by ID.
    Join {
        /// Lobby identity.
        lobby_id: LobbyId,
    },
    /// Join a lobby by invite code.
    JoinByCode {
        /// Invite code.
        code: String,
    },
    /// Leave the current lobby.
    Leave,
    /// Set ready state.
    Ready {
        /// Ready flag.
        ready: bool,
    },
    /// Start the lobby.
    Start,
}

/// Messages sent by a client.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ClientMessage {
    /// First message on a connection.
    Hello {
        /// Logical protocol version.
        protocol_version: u16,
        /// Content version.
        content_version: u16,
        /// Requested codec.
        codec: CodecId,
        /// Display name.
        name: String,
        /// Display color.
        color: Color,
    },
    /// Join a room or lobby.
    Join(JoinRequest),
    /// Movement input with a monotonic sequence number.
    Input {
        /// Input sequence.
        seq: u32,
        /// Movement direction, length 0..=1.
        move_dir: Vec2,
    },
    /// Request to respawn.
    Respawn,
    /// Leave the current room or lobby.
    Leave,
    /// Lobby operations.
    Lobby(LobbyRequest),
    /// Application-level heartbeat.
    Ping {
        /// Client send time in milliseconds.
        client_time_ms: u64,
    },
}

/// Messages sent by the server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ServerMessage {
    /// Handshake response.
    Welcome {
        /// Assigned player identity.
        player_id: PlayerId,
        /// Room identity.
        room_id: RoomId,
        /// Assigned slot.
        slot_id: SlotId,
        /// Reconnect token, if reconnect is supported.
        reconnect_token: Option<String>,
        /// Game type.
        game: GameKind,
        /// Logical protocol version.
        protocol_version: u16,
        /// Content version.
        content_version: u16,
        /// Selected codec.
        codec: CodecId,
        /// Tick rate.
        tick_rate: u16,
        /// World configuration.
        world: WorldConfig,
    },
    /// Full world state.
    WorldInit {
        /// Current tick.
        tick: Tick,
        /// All live cells.
        cells: Vec<CellState>,
        /// All food.
        food: Vec<FoodState>,
    },
    /// Incremental world state.
    Snapshot {
        /// Current tick.
        tick: Tick,
        /// Highest input sequence processed for the recipient.
        acked_input_seq: u32,
        /// All live cells.
        cells: Vec<CellState>,
        /// Food added since the previous snapshot.
        food_added: Vec<FoodState>,
        /// Food removed since the previous snapshot.
        food_removed: Vec<FoodId>,
        /// World events.
        events: Vec<WorldEvent>,
    },
    /// Leaderboard update.
    Leaderboard {
        /// Sorted entries.
        entries: Vec<LeaderboardEntry>,
    },
    /// A player joined the room.
    PlayerJoined {
        /// Slot ID.
        slot_id: SlotId,
        /// Display name.
        name: String,
    },
    /// A player left the room.
    PlayerLeft {
        /// Slot ID.
        slot_id: SlotId,
        /// Display name.
        name: String,
    },
    /// The recipient's cell died.
    Died {
        /// Killer name, if known.
        killer_name: Option<String>,
        /// Tick at which respawn becomes available.
        respawn_available_at: Tick,
    },
    /// The recipient respawned.
    Respawned {
        /// New cell state.
        cell: CellState,
    },
    /// Public lobby list.
    LobbyList {
        /// Lobby summaries.
        lobbies: Vec<LobbySummary>,
    },
    /// Current lobby state.
    LobbyState {
        /// Lobby details.
        lobby: LobbyStateData,
    },
    /// Heartbeat response.
    Pong {
        /// Client time echoed back.
        client_time_ms: u64,
        /// Server time.
        server_time_ms: u64,
    },
    /// Non-fatal or fatal error.
    Error {
        /// Machine-readable code.
        code: ErrorCode,
        /// Human-readable message.
        message: String,
    },
    /// The room closed.
    RoomClosed {
        /// Reason.
        reason: String,
    },
}

/// Lobby summary shown in the browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LobbySummary {
    /// Lobby ID.
    pub id: LobbyId,
    /// Display name.
    pub name: String,
    /// Game type.
    pub game: GameKind,
    /// Visibility.
    pub visibility: Visibility,
    /// Whether bots are disabled.
    pub human_only: bool,
    /// Bot behavior preset for the resulting room.
    pub bot_difficulty: BotDifficulty,
    /// Current player count.
    pub players: u16,
    /// Maximum players.
    pub max_players: u16,
    /// Whether the lobby is in progress.
    pub in_progress: bool,
}

/// Member of a lobby.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LobbyMember {
    /// Slot or player identity.
    pub player_id: PlayerId,
    /// Display name.
    pub name: String,
    /// Ready state.
    pub ready: bool,
    /// Whether this member is the host.
    pub host: bool,
}

/// Detailed lobby state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LobbyStateData {
    /// Recipient player identity.
    pub self_id: PlayerId,
    /// Lobby ID.
    pub id: LobbyId,
    /// Invite code.
    pub code: String,
    /// Display name.
    pub name: String,
    /// Game type.
    pub game: GameKind,
    /// Visibility.
    pub visibility: Visibility,
    /// Whether bots are disabled.
    pub human_only: bool,
    /// Bot behavior preset for the resulting room.
    pub bot_difficulty: BotDifficulty,
    /// Maximum players.
    pub max_players: u16,
    /// Whether the lobby is in progress.
    pub in_progress: bool,
    /// Current members.
    pub members: Vec<LobbyMember>,
}

/// Error codes sent to clients.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErrorCode {
    /// Protocol version mismatch.
    VersionMismatch,
    /// Codec not supported.
    CodecUnsupported,
    /// Message failed validation.
    InvalidMessage,
    /// Name is invalid.
    NameInvalid,
    /// Room is full.
    RoomFull,
    /// Lobby was not found.
    LobbyNotFound,
    /// Lobby is full.
    LobbyFull,
    /// Lobby is private.
    LobbyPrivate,
    /// Lobby has already started.
    LobbyInProgress,
    /// Player is not in a room.
    NotInRoom,
    /// Rate limit exceeded.
    RateLimited,
    /// Internal server error.
    Internal,
}

/// Input sequence map used by simulation helpers.
pub type SlotInputs = BTreeMap<SlotId, Vec2>;

#[cfg(test)]
mod tests {
    use super::{
        BotDifficulty, ClientCodec, ClientMessage, CodecError, CodecId, Color, FrameKind, GameKind,
        JoinRequest, JsonCodec, LobbyRequest, ServerCodec, ServerMessage, Vec2, Visibility,
    };

    #[test]
    fn server_encodes_pong() {
        let codec = JsonCodec;
        let message = ServerMessage::Pong {
            client_time_ms: 42,
            server_time_ms: 99,
        };

        let bytes = ServerCodec::encode(&codec, &message).expect("pong should encode");
        let decoded: ServerMessage =
            serde_json::from_slice(&bytes).expect("encoded pong should be valid JSON");

        assert_eq!(decoded, message);
    }

    #[test]
    fn server_decodes_ping() {
        let codec = JsonCodec;
        let message = ClientMessage::Ping { client_time_ms: 7 };
        let bytes = serde_json::to_vec(&message).expect("ping should encode");

        assert_eq!(
            ServerCodec::decode(&codec, &bytes).expect("ping should decode"),
            message
        );
    }

    #[test]
    fn client_encodes_ping() {
        let codec = JsonCodec;
        let message = ClientMessage::Ping { client_time_ms: 7 };

        let bytes = ClientCodec::encode(&codec, &message).expect("ping should encode");

        assert_eq!(bytes, br#"{"Ping":{"client_time_ms":7}}"#);
    }

    #[test]
    fn client_decodes_pong() {
        let codec = JsonCodec;
        let message = ServerMessage::Pong {
            client_time_ms: 7,
            server_time_ms: 11,
        };
        let bytes = serde_json::to_vec(&message).expect("pong should encode");

        assert_eq!(
            ClientCodec::decode(&codec, &bytes).expect("pong should decode"),
            message
        );
    }

    #[test]
    fn hello_and_join_round_trip() {
        let codec = JsonCodec;
        let hello = ClientMessage::Hello {
            protocol_version: 1,
            content_version: 1,
            codec: CodecId::Json,
            name: "tester".to_owned(),
            color: Color::new(10, 20, 30),
        };
        let join = ClientMessage::Join(JoinRequest::QuickJoin);

        let hello_bytes = ClientCodec::encode(&codec, &hello).expect("hello should encode");
        let join_bytes = ClientCodec::encode(&codec, &join).expect("join should encode");

        assert_eq!(
            ServerCodec::decode(&codec, &hello_bytes).expect("hello should decode"),
            hello
        );
        assert_eq!(
            ServerCodec::decode(&codec, &join_bytes).expect("join should decode"),
            join
        );
    }

    #[test]
    fn welcome_round_trip() {
        let codec = JsonCodec;
        let message = ServerMessage::Welcome {
            player_id: super::PlayerId(1),
            room_id: super::RoomId(2),
            slot_id: super::SlotId(3),
            reconnect_token: Some("token".to_owned()),
            game: GameKind::Cell,
            protocol_version: 1,
            content_version: 1,
            codec: CodecId::Json,
            tick_rate: 30,
            world: super::WorldConfig::default(),
        };
        let bytes = ServerCodec::encode(&codec, &message).expect("welcome should encode");
        assert_eq!(
            ClientCodec::decode(&codec, &bytes).expect("welcome should decode"),
            message
        );
    }

    #[test]
    fn vector_math_is_sane() {
        let vector = Vec2::new(3.0, 4.0);
        assert_eq!(vector.length(), 5.0);
        assert_eq!(vector.normalized_or_zero(), Vec2::new(0.6, 0.8));
        assert_eq!(Vec2::ZERO.normalized_or_zero(), Vec2::ZERO);
        assert_eq!(
            Vec2::new(10.0, -10.0).clamp(Vec2::new(0.0, -5.0), Vec2::new(5.0, 5.0)),
            Vec2::new(5.0, -5.0)
        );
    }

    #[test]
    fn codec_metadata_is_stable() {
        let codec = JsonCodec;
        assert_eq!(ServerCodec::id(&codec), CodecId::Json);
        assert_eq!(ServerCodec::frame_kind(&codec), FrameKind::Text);
        assert_eq!(ClientCodec::id(&codec), CodecId::Json);
        assert_eq!(ClientCodec::frame_kind(&codec), FrameKind::Text);
    }

    #[test]
    fn malformed_json_is_rejected() {
        let codec = JsonCodec;
        let error = ServerCodec::decode(&codec, b"{not json}").expect_err("json should fail");
        assert!(matches!(error, CodecError::Decode(_)));
    }
    #[test]
    fn bot_difficulty_round_trips_and_cycles() {
        let codec = JsonCodec;
        for difficulty in BotDifficulty::ALL {
            let message = ClientMessage::Lobby(LobbyRequest::Create {
                name: "lobby".to_owned(),
                visibility: Visibility::Public,
                human_only: false,
                max_players: 4,
                bot_difficulty: difficulty,
            });
            let bytes = ClientCodec::encode(&codec, &message).expect("lobby create should encode");
            assert_eq!(
                ServerCodec::decode(&codec, &bytes).expect("lobby create should decode"),
                message
            );
        }
        assert_eq!(BotDifficulty::Easy.next(), BotDifficulty::Normal);
        assert_eq!(BotDifficulty::Expert.next(), BotDifficulty::Easy);
        assert_eq!("expert".parse(), Ok(BotDifficulty::Expert));
        assert_eq!("medium".parse(), Ok(BotDifficulty::Normal));
    }
}
