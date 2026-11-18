//! Wire protocol types and serialization boundaries.
//!
//! Messages are defined independently of the encoding. JSON text frames and the
//! compact `Postcard` binary frames share the same message types, so simulation
//! and call sites do not depend on the selected codec.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::ops::{Add, Div, Mul, Neg, Sub};

use serde::{Deserialize, Serialize};

/// Version of the logical message protocol.
pub const PROTOCOL_VERSION: u16 = 4;

/// Version of the shared content and tuning data.
pub const CONTENT_VERSION: u16 = 2;

/// Serialization formats supported by the protocol boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CodecId {
    /// Human-readable JSON text frames.
    Json,
    /// Compact binary frames produced by [`BinaryCodec`].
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

/// Compact binary implementation of the protocol codecs.
#[derive(Debug, Default, Clone, Copy)]
pub struct BinaryCodec;

impl ServerCodec for BinaryCodec {
    fn id(&self) -> CodecId {
        CodecId::Postcard
    }

    fn frame_kind(&self) -> FrameKind {
        FrameKind::Binary
    }

    fn encode(&self, message: &ServerMessage) -> Result<Vec<u8>, CodecError> {
        binary::encode_server(message)
    }

    fn decode(&self, bytes: &[u8]) -> Result<ClientMessage, CodecError> {
        binary::decode_client(bytes)
    }
}

impl ClientCodec for BinaryCodec {
    fn id(&self) -> CodecId {
        CodecId::Postcard
    }

    fn frame_kind(&self) -> FrameKind {
        FrameKind::Binary
    }

    fn encode(&self, message: &ClientMessage) -> Result<Vec<u8>, CodecError> {
        binary::encode_client(message)
    }

    fn decode(&self, bytes: &[u8]) -> Result<ServerMessage, CodecError> {
        binary::decode_server(bytes)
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
id_type!(BulletId, u64);
id_type!(PolygonId, u64);
id_type!(GunClassId, u16);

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
    /// The tank arena game with bullets, polygons, and progression.
    GunLvlUp,
}

impl GameKind {
    /// All game kinds in menu order.
    pub const ALL: [Self; 2] = [Self::Cell, Self::GunLvlUp];

    /// Short human-readable label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Cell => "Cell",
            Self::GunLvlUp => "GunLvlUp",
        }
    }
}

impl fmt::Display for GameKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.label())
    }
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

/// Tank statistic that a GunLvlUp player can upgrade.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum GunStat {
    /// Health restored per second.
    HealthRegen,
    /// Maximum health.
    MaxHealth,
    /// Contact damage dealt to other tanks and polygons.
    BodyDamage,
    /// Bullet travel speed.
    BulletSpeed,
    /// Bullet penetration before it is destroyed.
    BulletPenetration,
    /// Damage dealt by bullets.
    BulletDamage,
    /// Rate of fire.
    Reload,
    /// Tank movement speed.
    MovementSpeed,
}

/// Event emitted by the GunLvlUp simulation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum GunEvent {
    /// A polygon was destroyed.
    PolygonDestroyed {
        /// Destroyed polygon.
        polygon_id: PolygonId,
        /// XP awarded for the destroy.
        xp: f32,
        /// Slot credited with the destroy.
        killer_slot: SlotId,
    },
    /// One tank damaged another.
    TankHit {
        /// Slot that received the damage.
        victim_slot: SlotId,
        /// Slot that fired the damaging bullet.
        attacker_slot: SlotId,
        /// Amount of damage dealt.
        damage: f32,
    },
    /// One tank killed another.
    TankKilled {
        /// Slot credited with the kill.
        killer_slot: SlotId,
        /// Slot that was killed.
        victim_slot: SlotId,
        /// XP awarded for the kill.
        xp: f32,
    },
    /// A tank reached a new level.
    LevelUp {
        /// Slot that leveled up.
        slot_id: SlotId,
        /// New level.
        level: u32,
    },
    /// A bullet expired without hitting anything.
    BulletExpired {
        /// Bullet that expired.
        bullet_id: BulletId,
    },
    /// A tank unlocked a class.
    ClassUnlocked {
        /// Slot that unlocked the class.
        slot_id: SlotId,
        /// Unlocked class.
        class: GunClassId,
    },
}

/// Simulation configuration for a GunLvlUp room.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GunWorldConfig {
    /// Lower world bound.
    pub bounds_min: Vec2,
    /// Upper world bound.
    pub bounds_max: Vec2,
    /// Authoritative ticks per second.
    pub tick_rate: u16,
    /// Snapshots per second.
    pub snapshot_rate: u16,
    /// Maximum players in the room.
    pub max_players: u16,
    /// Maximum live bullets.
    pub max_bullets: u32,
    /// Target number of polygons.
    pub polygon_target: u32,
    /// Area-of-interest radius.
    pub aoi_radius: f32,
    /// Respawn delay in simulation ticks.
    pub respawn_delay_ticks: u32,
    /// Maximum reachable level.
    pub level_cap: u32,
    /// Stat points awarded per level.
    pub points_per_level: u32,
}

impl Default for GunWorldConfig {
    fn default() -> Self {
        Self {
            bounds_min: Vec2::new(-3_000.0, -3_000.0),
            bounds_max: Vec2::new(3_000.0, 3_000.0),
            tick_rate: 30,
            snapshot_rate: 30,
            max_players: 100,
            max_bullets: 10_000,
            polygon_target: 400,
            aoi_radius: 1_200.0,
            respawn_delay_ticks: 90,
            level_cap: 45,
            points_per_level: 1,
        }
    }
}

/// Authoritative state of a GunLvlUp tank.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GunTankState {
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
    /// Aim angle in radians.
    pub aim: f32,
    /// Current health.
    pub hp: f32,
    /// Maximum health.
    pub max_hp: f32,
    /// Current level.
    pub level: u32,
    /// Accumulated experience.
    pub xp: f32,
    /// Unspent stat points.
    pub stat_points: u32,
    /// Selected class.
    pub class: GunClassId,
    /// Whether the tank is alive.
    pub alive: bool,
    /// Number of tank kills.
    pub kills: u32,
}

/// Authoritative state of a GunLvlUp bullet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GunBulletState {
    /// Bullet identity.
    pub id: BulletId,
    /// Slot that fired the bullet.
    pub owner: SlotId,
    /// Position.
    pub pos: Vec2,
    /// Velocity in units per second.
    pub vel: Vec2,
    /// Collision radius.
    pub radius: f32,
    /// Damage dealt on hit.
    pub damage: f32,
    /// Remaining penetration.
    pub penetration: f32,
    /// Remaining lifetime in ticks.
    pub life_ticks: u32,
    /// Bullet color.
    pub color: Color,
}

/// Authoritative state of a GunLvlUp polygon.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GunPolygonState {
    /// Polygon identity.
    pub id: PolygonId,
    /// Number of sides.
    pub sides: u8,
    /// Position.
    pub pos: Vec2,
    /// Current health.
    pub hp: f32,
    /// Maximum health.
    pub max_hp: f32,
    /// Collision radius.
    pub radius: f32,
    /// XP awarded on destruction.
    pub xp: f32,
    /// Polygon color.
    pub color: Color,
}

/// GunLvlUp leaderboard entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GunLeaderboardEntry {
    /// Slot ID.
    pub slot_id: SlotId,
    /// Display name.
    pub name: String,
    /// Leaderboard score.
    pub score: u32,
    /// Current level.
    pub level: u32,
    /// Number of tank kills.
    pub kills: u32,
}

/// Requests handled by the GunLvlUp simulation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum GunRequest {
    /// Movement, aim, and firing input.
    Input {
        /// Input sequence.
        seq: u32,
        /// Movement direction, length 0..=1.
        move_dir: Vec2,
        /// Aim angle in radians.
        aim: f32,
        /// Whether the tank is firing.
        firing: bool,
    },
    /// Spend one stat point.
    UpgradeStat {
        /// Stat to upgrade.
        stat: GunStat,
    },
    /// Select an unlocked class.
    ChooseClass {
        /// Class to select.
        class: GunClassId,
    },
    /// Respawn after death.
    Respawn,
}

/// Join request sent after the handshake.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum JoinRequest {
    /// Join the best available room.
    QuickJoin,
    /// Join the best available room for a specific game.
    QuickJoinGame {
        /// Requested game type.
        game: GameKind,
    },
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
        /// Game type to host.
        game: GameKind,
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
    /// GunLvlUp request.
    Gun(GunRequest),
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
    /// Full GunLvlUp world state.
    GunWorldInit {
        /// Current tick.
        tick: Tick,
        /// GunLvlUp configuration.
        config: GunWorldConfig,
        /// All live tanks.
        tanks: Vec<GunTankState>,
        /// All live bullets.
        bullets: Vec<GunBulletState>,
        /// All live polygons.
        polygons: Vec<GunPolygonState>,
    },
    /// Incremental GunLvlUp world state.
    GunSnapshot {
        /// Current tick.
        tick: Tick,
        /// Highest input sequence processed for the recipient.
        acked_input_seq: u32,
        /// Tanks added since the previous snapshot.
        tanks_added: Vec<GunTankState>,
        /// Tanks updated since the previous snapshot.
        tanks_updated: Vec<GunTankState>,
        /// Tanks removed since the previous snapshot.
        tanks_removed: Vec<SlotId>,
        /// Bullets added since the previous snapshot.
        bullets_added: Vec<GunBulletState>,
        /// Bullets updated since the previous snapshot.
        bullets_updated: Vec<GunBulletState>,
        /// Bullets removed since the previous snapshot.
        bullets_removed: Vec<BulletId>,
        /// Polygons added since the previous snapshot.
        polygons_added: Vec<GunPolygonState>,
        /// Polygons updated since the previous snapshot.
        polygons_updated: Vec<GunPolygonState>,
        /// Polygons removed since the previous snapshot.
        polygons_removed: Vec<PolygonId>,
        /// World events.
        events: Vec<GunEvent>,
    },
    /// GunLvlUp leaderboard update.
    GunLeaderboard {
        /// Sorted entries.
        entries: Vec<GunLeaderboardEntry>,
    },
    /// The recipient's tank died.
    GunDied {
        /// Killer name, if known.
        killer_name: Option<String>,
        /// Tick at which respawn becomes available.
        respawn_available_at: Tick,
    },
    /// The recipient respawned.
    GunRespawned {
        /// New tank state.
        tank: GunTankState,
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

/// Encodes a server message with the requested codec.
pub fn encode_server(
    codec: CodecId,
    message: &ServerMessage,
) -> Result<(Vec<u8>, FrameKind), CodecError> {
    match codec {
        CodecId::Json => {
            let bytes = serde_json::to_vec(message)
                .map_err(|error| CodecError::encode(error.to_string()))?;
            Ok((bytes, FrameKind::Text))
        }
        CodecId::Postcard => Ok((binary::encode_server(message)?, FrameKind::Binary)),
    }
}

/// Decodes a client message from a frame matching the requested codec.
pub fn decode_client(
    codec: CodecId,
    frame: FrameKind,
    bytes: &[u8],
) -> Result<ClientMessage, CodecError> {
    match (codec, frame) {
        (CodecId::Json, FrameKind::Text) => {
            serde_json::from_slice(bytes).map_err(|error| CodecError::decode(error.to_string()))
        }
        (CodecId::Postcard, FrameKind::Binary) => binary::decode_client(bytes),
        _ => Err(CodecError::decode("frame kind does not match codec")),
    }
}

mod binary {
    use super::*;

    const POSITION_SCALE: f32 = 1_000.0;
    const VELOCITY_SCALE: f32 = 1_000.0;
    const ANGLE_SCALE: f32 = 1_000_000.0;
    const HEALTH_SCALE: f32 = 1_000.0;
    const RADIUS_SCALE: f32 = 1_000.0;
    const DAMAGE_SCALE: f32 = 1_000.0;
    const XP_SCALE: f32 = 1_000.0;

    fn quantize(value: f32, scale: f32) -> i32 {
        let scaled = f64::from(value) * f64::from(scale);
        if !scaled.is_finite() {
            return 0;
        }
        scaled
            .round()
            .clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
    }

    fn dequantize(value: i32, scale: f32) -> f32 {
        (f64::from(value) / f64::from(scale)) as f32
    }

    fn unknown_tag(kind: &str, value: u8) -> CodecError {
        CodecError::decode(format!("unknown {kind} tag {value}"))
    }

    fn codec_tag(codec: CodecId) -> u8 {
        match codec {
            CodecId::Json => 0,
            CodecId::Postcard => 1,
        }
    }

    fn codec_from_tag(value: u8) -> Result<CodecId, CodecError> {
        match value {
            0 => Ok(CodecId::Json),
            1 => Ok(CodecId::Postcard),
            _ => Err(unknown_tag("codec", value)),
        }
    }

    fn game_tag(game: GameKind) -> u8 {
        match game {
            GameKind::Cell => 0,
            GameKind::GunLvlUp => 1,
        }
    }

    fn game_from_tag(value: u8) -> Result<GameKind, CodecError> {
        match value {
            0 => Ok(GameKind::Cell),
            1 => Ok(GameKind::GunLvlUp),
            _ => Err(unknown_tag("game kind", value)),
        }
    }

    fn visibility_tag(visibility: Visibility) -> u8 {
        match visibility {
            Visibility::Public => 0,
            Visibility::Private => 1,
        }
    }

    fn visibility_from_tag(value: u8) -> Result<Visibility, CodecError> {
        match value {
            0 => Ok(Visibility::Public),
            1 => Ok(Visibility::Private),
            _ => Err(unknown_tag("visibility", value)),
        }
    }

    fn difficulty_tag(difficulty: BotDifficulty) -> u8 {
        match difficulty {
            BotDifficulty::Easy => 0,
            BotDifficulty::Normal => 1,
            BotDifficulty::Hard => 2,
            BotDifficulty::Expert => 3,
        }
    }

    fn difficulty_from_tag(value: u8) -> Result<BotDifficulty, CodecError> {
        match value {
            0 => Ok(BotDifficulty::Easy),
            1 => Ok(BotDifficulty::Normal),
            2 => Ok(BotDifficulty::Hard),
            3 => Ok(BotDifficulty::Expert),
            _ => Err(unknown_tag("bot difficulty", value)),
        }
    }

    fn error_code_tag(code: ErrorCode) -> u8 {
        match code {
            ErrorCode::VersionMismatch => 0,
            ErrorCode::CodecUnsupported => 1,
            ErrorCode::InvalidMessage => 2,
            ErrorCode::NameInvalid => 3,
            ErrorCode::RoomFull => 4,
            ErrorCode::LobbyNotFound => 5,
            ErrorCode::LobbyFull => 6,
            ErrorCode::LobbyPrivate => 7,
            ErrorCode::LobbyInProgress => 8,
            ErrorCode::NotInRoom => 9,
            ErrorCode::RateLimited => 10,
            ErrorCode::Internal => 11,
        }
    }

    fn error_code_from_tag(value: u8) -> Result<ErrorCode, CodecError> {
        match value {
            0 => Ok(ErrorCode::VersionMismatch),
            1 => Ok(ErrorCode::CodecUnsupported),
            2 => Ok(ErrorCode::InvalidMessage),
            3 => Ok(ErrorCode::NameInvalid),
            4 => Ok(ErrorCode::RoomFull),
            5 => Ok(ErrorCode::LobbyNotFound),
            6 => Ok(ErrorCode::LobbyFull),
            7 => Ok(ErrorCode::LobbyPrivate),
            8 => Ok(ErrorCode::LobbyInProgress),
            9 => Ok(ErrorCode::NotInRoom),
            10 => Ok(ErrorCode::RateLimited),
            11 => Ok(ErrorCode::Internal),
            _ => Err(unknown_tag("error code", value)),
        }
    }

    fn gun_stat_tag(stat: &GunStat) -> u8 {
        match stat {
            GunStat::HealthRegen => 0,
            GunStat::MaxHealth => 1,
            GunStat::BodyDamage => 2,
            GunStat::BulletSpeed => 3,
            GunStat::BulletPenetration => 4,
            GunStat::BulletDamage => 5,
            GunStat::Reload => 6,
            GunStat::MovementSpeed => 7,
        }
    }

    fn gun_stat_from_tag(value: u8) -> Result<GunStat, CodecError> {
        match value {
            0 => Ok(GunStat::HealthRegen),
            1 => Ok(GunStat::MaxHealth),
            2 => Ok(GunStat::BodyDamage),
            3 => Ok(GunStat::BulletSpeed),
            4 => Ok(GunStat::BulletPenetration),
            5 => Ok(GunStat::BulletDamage),
            6 => Ok(GunStat::Reload),
            7 => Ok(GunStat::MovementSpeed),
            _ => Err(unknown_tag("gun stat", value)),
        }
    }

    #[derive(Default)]
    struct Encoder {
        bytes: Vec<u8>,
    }

    impl Encoder {
        fn u8(&mut self, value: u8) {
            self.bytes.push(value);
        }

        fn u16(&mut self, value: u16) {
            self.bytes.extend_from_slice(&value.to_le_bytes());
        }

        fn u32(&mut self, value: u32) {
            self.bytes.extend_from_slice(&value.to_le_bytes());
        }

        fn u64(&mut self, value: u64) {
            self.bytes.extend_from_slice(&value.to_le_bytes());
        }

        fn i32(&mut self, value: i32) {
            self.bytes.extend_from_slice(&value.to_le_bytes());
        }

        fn f32(&mut self, value: f32) {
            self.bytes.extend_from_slice(&value.to_le_bytes());
        }

        #[allow(dead_code)]
        fn f64(&mut self, value: f64) {
            self.bytes.extend_from_slice(&value.to_le_bytes());
        }

        fn boolean(&mut self, value: bool) {
            self.u8(u8::from(value));
        }

        fn color(&mut self, value: Color) {
            self.u8(value.r);
            self.u8(value.g);
            self.u8(value.b);
        }

        fn vec2(&mut self, value: Vec2) {
            self.f32(value.x);
            self.f32(value.y);
        }

        fn quantized(&mut self, value: f32, scale: f32) {
            self.i32(quantize(value, scale));
        }

        fn quantized_vec2(&mut self, value: Vec2, scale: f32) {
            self.quantized(value.x, scale);
            self.quantized(value.y, scale);
        }

        fn string(&mut self, value: &str) -> Result<(), CodecError> {
            let length = u16::try_from(value.len())
                .map_err(|_| CodecError::encode("string longer than u16"))?;
            self.u16(length);
            self.bytes.extend_from_slice(value.as_bytes());
            Ok(())
        }

        fn option_string(&mut self, value: &Option<String>) -> Result<(), CodecError> {
            match value {
                Some(value) => {
                    self.u8(1);
                    self.string(value)
                }
                None => {
                    self.u8(0);
                    Ok(())
                }
            }
        }

        fn vec<T>(
            &mut self,
            values: &[T],
            mut write: impl FnMut(&mut Self, &T) -> Result<(), CodecError>,
        ) -> Result<(), CodecError> {
            let length = u32::try_from(values.len())
                .map_err(|_| CodecError::encode("vector longer than u32"))?;
            self.u32(length);
            for value in values {
                write(self, value)?;
            }
            Ok(())
        }

        fn client_message(&mut self, message: &ClientMessage) -> Result<(), CodecError> {
            match message {
                ClientMessage::Hello {
                    protocol_version,
                    content_version,
                    codec,
                    name,
                    color,
                } => {
                    self.u8(0);
                    self.u16(*protocol_version);
                    self.u16(*content_version);
                    self.u8(codec_tag(*codec));
                    self.string(name)?;
                    self.color(*color);
                }
                ClientMessage::Join(request) => {
                    self.u8(1);
                    self.join_request(request)?;
                }
                ClientMessage::Input { seq, move_dir } => {
                    self.u8(2);
                    self.u32(*seq);
                    self.vec2(*move_dir);
                }
                ClientMessage::Respawn => self.u8(3),
                ClientMessage::Leave => self.u8(4),
                ClientMessage::Lobby(request) => {
                    self.u8(5);
                    self.lobby_request(request)?;
                }
                ClientMessage::Ping { client_time_ms } => {
                    self.u8(6);
                    self.u64(*client_time_ms);
                }
                ClientMessage::Gun(request) => {
                    self.u8(7);
                    self.gun_request(request)?;
                }
            }
            Ok(())
        }

        fn join_request(&mut self, request: &JoinRequest) -> Result<(), CodecError> {
            match request {
                JoinRequest::QuickJoin => self.u8(0),
                JoinRequest::QuickJoinGame { game } => {
                    self.u8(1);
                    self.u8(game_tag(*game));
                }
                JoinRequest::Reconnect { token } => {
                    self.u8(2);
                    self.string(token)?;
                }
                JoinRequest::LobbyByCode { code } => {
                    self.u8(3);
                    self.string(code)?;
                }
            }
            Ok(())
        }

        fn lobby_request(&mut self, request: &LobbyRequest) -> Result<(), CodecError> {
            match request {
                LobbyRequest::List => self.u8(0),
                LobbyRequest::Create {
                    game,
                    name,
                    visibility,
                    human_only,
                    max_players,
                    bot_difficulty,
                } => {
                    self.u8(1);
                    self.u8(game_tag(*game));
                    self.string(name)?;
                    self.u8(visibility_tag(*visibility));
                    self.boolean(*human_only);
                    self.u16(*max_players);
                    self.u8(difficulty_tag(*bot_difficulty));
                }
                LobbyRequest::Join { lobby_id } => {
                    self.u8(2);
                    self.u64(lobby_id.0);
                }
                LobbyRequest::JoinByCode { code } => {
                    self.u8(3);
                    self.string(code)?;
                }
                LobbyRequest::Leave => self.u8(4),
                LobbyRequest::Ready { ready } => {
                    self.u8(5);
                    self.boolean(*ready);
                }
                LobbyRequest::Start => self.u8(6),
            }
            Ok(())
        }

        fn gun_request(&mut self, request: &GunRequest) -> Result<(), CodecError> {
            match request {
                GunRequest::Input {
                    seq,
                    move_dir,
                    aim,
                    firing,
                } => {
                    self.u8(0);
                    self.u32(*seq);
                    self.vec2(*move_dir);
                    self.f32(*aim);
                    self.boolean(*firing);
                }
                GunRequest::UpgradeStat { stat } => {
                    self.u8(1);
                    self.u8(gun_stat_tag(stat));
                }
                GunRequest::ChooseClass { class } => {
                    self.u8(2);
                    self.u16(class.0);
                }
                GunRequest::Respawn => self.u8(3),
            }
            Ok(())
        }

        fn world_config(&mut self, config: &WorldConfig) {
            self.vec2(config.bounds_min);
            self.vec2(config.bounds_max);
            self.u16(config.tick_rate);
            self.u16(config.snapshot_rate);
            self.u32(config.food_target);
            self.u16(config.max_players);
            self.f32(config.starting_mass);
            self.f32(config.max_mass);
            self.u32(config.respawn_delay_ticks);
        }

        fn cell_state(&mut self, state: &CellState) -> Result<(), CodecError> {
            self.u64(state.id.0);
            self.u32(state.slot_id.0);
            self.string(&state.name)?;
            self.color(state.color);
            self.vec2(state.pos);
            self.vec2(state.vel);
            self.f32(state.mass);
            self.f32(state.radius);
            self.boolean(state.alive);
            Ok(())
        }

        fn food_state(&mut self, state: &FoodState) {
            self.u64(state.id.0);
            self.vec2(state.pos);
            self.f32(state.mass);
            self.f32(state.radius);
        }

        fn leaderboard_entry(&mut self, entry: &LeaderboardEntry) -> Result<(), CodecError> {
            self.u32(entry.slot_id.0);
            self.string(&entry.name)?;
            self.f32(entry.mass);
            Ok(())
        }

        fn world_event(&mut self, event: &WorldEvent) -> Result<(), CodecError> {
            match event {
                WorldEvent::CellEaten {
                    eater_slot,
                    eaten_slot,
                    eater_name,
                    eaten_name,
                } => {
                    self.u8(0);
                    self.u32(eater_slot.0);
                    self.u32(eaten_slot.0);
                    self.string(eater_name)?;
                    self.string(eaten_name)?;
                }
            }
            Ok(())
        }

        fn lobby_summary(&mut self, lobby: &LobbySummary) -> Result<(), CodecError> {
            self.u64(lobby.id.0);
            self.string(&lobby.name)?;
            self.u8(game_tag(lobby.game));
            self.u8(visibility_tag(lobby.visibility));
            self.boolean(lobby.human_only);
            self.u8(difficulty_tag(lobby.bot_difficulty));
            self.u16(lobby.players);
            self.u16(lobby.max_players);
            self.boolean(lobby.in_progress);
            Ok(())
        }

        fn lobby_member(&mut self, member: &LobbyMember) -> Result<(), CodecError> {
            self.u64(member.player_id.0);
            self.string(&member.name)?;
            self.boolean(member.ready);
            self.boolean(member.host);
            Ok(())
        }

        fn lobby_state_data(&mut self, lobby: &LobbyStateData) -> Result<(), CodecError> {
            self.u64(lobby.self_id.0);
            self.u64(lobby.id.0);
            self.string(&lobby.code)?;
            self.string(&lobby.name)?;
            self.u8(game_tag(lobby.game));
            self.u8(visibility_tag(lobby.visibility));
            self.boolean(lobby.human_only);
            self.u8(difficulty_tag(lobby.bot_difficulty));
            self.u16(lobby.max_players);
            self.boolean(lobby.in_progress);
            self.vec(&lobby.members, |encoder, member| {
                encoder.lobby_member(member)
            })
        }

        fn gun_world_config(&mut self, config: &GunWorldConfig) {
            self.vec2(config.bounds_min);
            self.vec2(config.bounds_max);
            self.u16(config.tick_rate);
            self.u16(config.snapshot_rate);
            self.u16(config.max_players);
            self.u32(config.max_bullets);
            self.u32(config.polygon_target);
            self.f32(config.aoi_radius);
            self.u32(config.respawn_delay_ticks);
            self.u32(config.level_cap);
            self.u32(config.points_per_level);
        }

        fn gun_tank_state(&mut self, state: &GunTankState) -> Result<(), CodecError> {
            self.u32(state.slot_id.0);
            self.string(&state.name)?;
            self.color(state.color);
            self.quantized_vec2(state.pos, POSITION_SCALE);
            self.quantized_vec2(state.vel, VELOCITY_SCALE);
            self.quantized(state.aim, ANGLE_SCALE);
            self.quantized(state.hp, HEALTH_SCALE);
            self.quantized(state.max_hp, HEALTH_SCALE);
            self.u32(state.level);
            self.quantized(state.xp, XP_SCALE);
            self.u32(state.stat_points);
            self.u16(state.class.0);
            self.boolean(state.alive);
            self.u32(state.kills);
            Ok(())
        }

        fn gun_bullet_state(&mut self, state: &GunBulletState) {
            self.u64(state.id.0);
            self.u32(state.owner.0);
            self.quantized_vec2(state.pos, POSITION_SCALE);
            self.quantized_vec2(state.vel, VELOCITY_SCALE);
            self.quantized(state.radius, RADIUS_SCALE);
            self.quantized(state.damage, DAMAGE_SCALE);
            self.f32(state.penetration);
            self.u32(state.life_ticks);
            self.color(state.color);
        }

        fn gun_polygon_state(&mut self, state: &GunPolygonState) {
            self.u64(state.id.0);
            self.u8(state.sides);
            self.quantized_vec2(state.pos, POSITION_SCALE);
            self.quantized(state.hp, HEALTH_SCALE);
            self.quantized(state.max_hp, HEALTH_SCALE);
            self.quantized(state.radius, RADIUS_SCALE);
            self.quantized(state.xp, XP_SCALE);
            self.color(state.color);
        }

        fn gun_leaderboard_entry(&mut self, entry: &GunLeaderboardEntry) -> Result<(), CodecError> {
            self.u32(entry.slot_id.0);
            self.string(&entry.name)?;
            self.u32(entry.score);
            self.u32(entry.level);
            self.u32(entry.kills);
            Ok(())
        }

        fn gun_event(&mut self, event: &GunEvent) -> Result<(), CodecError> {
            match event {
                GunEvent::PolygonDestroyed {
                    polygon_id,
                    xp,
                    killer_slot,
                } => {
                    self.u8(0);
                    self.u64(polygon_id.0);
                    self.f32(*xp);
                    self.u32(killer_slot.0);
                }
                GunEvent::TankHit {
                    victim_slot,
                    attacker_slot,
                    damage,
                } => {
                    self.u8(1);
                    self.u32(victim_slot.0);
                    self.u32(attacker_slot.0);
                    self.f32(*damage);
                }
                GunEvent::TankKilled {
                    killer_slot,
                    victim_slot,
                    xp,
                } => {
                    self.u8(2);
                    self.u32(killer_slot.0);
                    self.u32(victim_slot.0);
                    self.f32(*xp);
                }
                GunEvent::LevelUp { slot_id, level } => {
                    self.u8(3);
                    self.u32(slot_id.0);
                    self.u32(*level);
                }
                GunEvent::BulletExpired { bullet_id } => {
                    self.u8(4);
                    self.u64(bullet_id.0);
                }
                GunEvent::ClassUnlocked { slot_id, class } => {
                    self.u8(5);
                    self.u32(slot_id.0);
                    self.u16(class.0);
                }
            }
            Ok(())
        }

        fn server_message(&mut self, message: &ServerMessage) -> Result<(), CodecError> {
            match message {
                ServerMessage::Welcome {
                    player_id,
                    room_id,
                    slot_id,
                    reconnect_token,
                    game,
                    protocol_version,
                    content_version,
                    codec,
                    tick_rate,
                    world,
                } => {
                    self.u8(0);
                    self.u64(player_id.0);
                    self.u64(room_id.0);
                    self.u32(slot_id.0);
                    self.option_string(reconnect_token)?;
                    self.u8(game_tag(*game));
                    self.u16(*protocol_version);
                    self.u16(*content_version);
                    self.u8(codec_tag(*codec));
                    self.u16(*tick_rate);
                    self.world_config(world);
                }
                ServerMessage::WorldInit { tick, cells, food } => {
                    self.u8(1);
                    self.u64(tick.0);
                    self.vec(cells, |encoder, cell| encoder.cell_state(cell))?;
                    self.vec(food, |encoder, item| {
                        encoder.food_state(item);
                        Ok(())
                    })?;
                }
                ServerMessage::Snapshot {
                    tick,
                    acked_input_seq,
                    cells,
                    food_added,
                    food_removed,
                    events,
                } => {
                    self.u8(2);
                    self.u64(tick.0);
                    self.u32(*acked_input_seq);
                    self.vec(cells, |encoder, cell| encoder.cell_state(cell))?;
                    self.vec(food_added, |encoder, item| {
                        encoder.food_state(item);
                        Ok(())
                    })?;
                    self.vec(food_removed, |encoder, id| {
                        encoder.u64(id.0);
                        Ok(())
                    })?;
                    self.vec(events, |encoder, event| encoder.world_event(event))?;
                }
                ServerMessage::Leaderboard { entries } => {
                    self.u8(3);
                    self.vec(entries, |encoder, entry| encoder.leaderboard_entry(entry))?;
                }
                ServerMessage::PlayerJoined { slot_id, name } => {
                    self.u8(4);
                    self.u32(slot_id.0);
                    self.string(name)?;
                }
                ServerMessage::PlayerLeft { slot_id, name } => {
                    self.u8(5);
                    self.u32(slot_id.0);
                    self.string(name)?;
                }
                ServerMessage::Died {
                    killer_name,
                    respawn_available_at,
                } => {
                    self.u8(6);
                    self.option_string(killer_name)?;
                    self.u64(respawn_available_at.0);
                }
                ServerMessage::Respawned { cell } => {
                    self.u8(7);
                    self.cell_state(cell)?;
                }
                ServerMessage::LobbyList { lobbies } => {
                    self.u8(8);
                    self.vec(lobbies, |encoder, lobby| encoder.lobby_summary(lobby))?;
                }
                ServerMessage::LobbyState { lobby } => {
                    self.u8(9);
                    self.lobby_state_data(lobby)?;
                }
                ServerMessage::Pong {
                    client_time_ms,
                    server_time_ms,
                } => {
                    self.u8(10);
                    self.u64(*client_time_ms);
                    self.u64(*server_time_ms);
                }
                ServerMessage::Error { code, message } => {
                    self.u8(11);
                    self.u8(error_code_tag(*code));
                    self.string(message)?;
                }
                ServerMessage::RoomClosed { reason } => {
                    self.u8(12);
                    self.string(reason)?;
                }
                ServerMessage::GunWorldInit {
                    tick,
                    config,
                    tanks,
                    bullets,
                    polygons,
                } => {
                    self.u8(13);
                    self.u64(tick.0);
                    self.gun_world_config(config);
                    self.vec(tanks, |encoder, tank| encoder.gun_tank_state(tank))?;
                    self.vec(bullets, |encoder, bullet| {
                        encoder.gun_bullet_state(bullet);
                        Ok(())
                    })?;
                    self.vec(polygons, |encoder, polygon| {
                        encoder.gun_polygon_state(polygon);
                        Ok(())
                    })?;
                }
                ServerMessage::GunSnapshot {
                    tick,
                    acked_input_seq,
                    tanks_added,
                    tanks_updated,
                    tanks_removed,
                    bullets_added,
                    bullets_updated,
                    bullets_removed,
                    polygons_added,
                    polygons_updated,
                    polygons_removed,
                    events,
                } => {
                    self.u8(14);
                    self.u64(tick.0);
                    self.u32(*acked_input_seq);
                    self.vec(tanks_added, |encoder, tank| encoder.gun_tank_state(tank))?;
                    self.vec(tanks_updated, |encoder, tank| encoder.gun_tank_state(tank))?;
                    self.vec(tanks_removed, |encoder, id| {
                        encoder.u32(id.0);
                        Ok(())
                    })?;
                    self.vec(bullets_added, |encoder, bullet| {
                        encoder.gun_bullet_state(bullet);
                        Ok(())
                    })?;
                    self.vec(bullets_updated, |encoder, bullet| {
                        encoder.gun_bullet_state(bullet);
                        Ok(())
                    })?;
                    self.vec(bullets_removed, |encoder, id| {
                        encoder.u64(id.0);
                        Ok(())
                    })?;
                    self.vec(polygons_added, |encoder, polygon| {
                        encoder.gun_polygon_state(polygon);
                        Ok(())
                    })?;
                    self.vec(polygons_updated, |encoder, polygon| {
                        encoder.gun_polygon_state(polygon);
                        Ok(())
                    })?;
                    self.vec(polygons_removed, |encoder, id| {
                        encoder.u64(id.0);
                        Ok(())
                    })?;
                    self.vec(events, |encoder, event| encoder.gun_event(event))?;
                }
                ServerMessage::GunLeaderboard { entries } => {
                    self.u8(15);
                    self.vec(entries, |encoder, entry| {
                        encoder.gun_leaderboard_entry(entry)
                    })?;
                }
                ServerMessage::GunDied {
                    killer_name,
                    respawn_available_at,
                } => {
                    self.u8(16);
                    self.option_string(killer_name)?;
                    self.u64(respawn_available_at.0);
                }
                ServerMessage::GunRespawned { tank } => {
                    self.u8(17);
                    self.gun_tank_state(tank)?;
                }
            }
            Ok(())
        }
    }

    struct Decoder<'a> {
        bytes: &'a [u8],
        offset: usize,
    }

    impl<'a> Decoder<'a> {
        fn new(bytes: &'a [u8]) -> Self {
            Self { bytes, offset: 0 }
        }

        fn take(&mut self, length: usize) -> Result<&'a [u8], CodecError> {
            let end = self
                .offset
                .checked_add(length)
                .ok_or_else(|| CodecError::decode("length overflow"))?;
            let slice = self
                .bytes
                .get(self.offset..end)
                .ok_or_else(|| CodecError::decode("truncated frame"))?;
            self.offset = end;
            Ok(slice)
        }

        fn u8(&mut self) -> Result<u8, CodecError> {
            Ok(self.take(1)?[0])
        }

        fn u16(&mut self) -> Result<u16, CodecError> {
            let bytes = self.take(2)?;
            Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
        }

        fn u32(&mut self) -> Result<u32, CodecError> {
            let bytes = self.take(4)?;
            Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        }

        fn u64(&mut self) -> Result<u64, CodecError> {
            let bytes = self.take(8)?;
            Ok(u64::from_le_bytes([
                bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
            ]))
        }

        fn i32(&mut self) -> Result<i32, CodecError> {
            let bytes = self.take(4)?;
            Ok(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        }

        fn f32(&mut self) -> Result<f32, CodecError> {
            let bytes = self.take(4)?;
            Ok(f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        }

        #[allow(dead_code)]
        fn f64(&mut self) -> Result<f64, CodecError> {
            let bytes = self.take(8)?;
            Ok(f64::from_le_bytes([
                bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
            ]))
        }

        fn boolean(&mut self) -> Result<bool, CodecError> {
            match self.u8()? {
                0 => Ok(false),
                1 => Ok(true),
                value => Err(unknown_tag("bool", value)),
            }
        }

        fn color(&mut self) -> Result<Color, CodecError> {
            Ok(Color::new(self.u8()?, self.u8()?, self.u8()?))
        }

        fn vec2(&mut self) -> Result<Vec2, CodecError> {
            Ok(Vec2::new(self.f32()?, self.f32()?))
        }

        fn quantized(&mut self, scale: f32) -> Result<f32, CodecError> {
            Ok(dequantize(self.i32()?, scale))
        }

        fn quantized_vec2(&mut self, scale: f32) -> Result<Vec2, CodecError> {
            Ok(Vec2::new(self.quantized(scale)?, self.quantized(scale)?))
        }

        fn string(&mut self) -> Result<String, CodecError> {
            let length = usize::from(self.u16()?);
            let bytes = self.take(length)?;
            std::str::from_utf8(bytes)
                .map(str::to_owned)
                .map_err(|_| CodecError::decode("invalid UTF-8 string"))
        }

        fn option_string(&mut self) -> Result<Option<String>, CodecError> {
            match self.u8()? {
                0 => Ok(None),
                1 => Ok(Some(self.string()?)),
                value => Err(unknown_tag("optional string", value)),
            }
        }

        fn vec<T>(
            &mut self,
            mut read: impl FnMut(&mut Self) -> Result<T, CodecError>,
        ) -> Result<Vec<T>, CodecError> {
            let length = self.u32()? as usize;
            if length > self.bytes.len() - self.offset {
                return Err(CodecError::decode("vector length exceeds frame"));
            }
            let mut values = Vec::with_capacity(length);
            for _ in 0..length {
                values.push(read(self)?);
            }
            Ok(values)
        }

        fn finish(self) -> Result<(), CodecError> {
            if self.offset == self.bytes.len() {
                Ok(())
            } else {
                Err(CodecError::decode("trailing bytes after message"))
            }
        }

        fn client_message(&mut self) -> Result<ClientMessage, CodecError> {
            match self.u8()? {
                0 => {
                    let protocol_version = self.u16()?;
                    let content_version = self.u16()?;
                    let codec = codec_from_tag(self.u8()?)?;
                    let name = self.string()?;
                    let color = self.color()?;
                    Ok(ClientMessage::Hello {
                        protocol_version,
                        content_version,
                        codec,
                        name,
                        color,
                    })
                }
                1 => Ok(ClientMessage::Join(self.join_request()?)),
                2 => {
                    let seq = self.u32()?;
                    let move_dir = self.vec2()?;
                    Ok(ClientMessage::Input { seq, move_dir })
                }
                3 => Ok(ClientMessage::Respawn),
                4 => Ok(ClientMessage::Leave),
                5 => Ok(ClientMessage::Lobby(self.lobby_request()?)),
                6 => {
                    let client_time_ms = self.u64()?;
                    Ok(ClientMessage::Ping { client_time_ms })
                }
                7 => Ok(ClientMessage::Gun(self.gun_request()?)),
                value => Err(unknown_tag("client message", value)),
            }
        }

        fn join_request(&mut self) -> Result<JoinRequest, CodecError> {
            match self.u8()? {
                0 => Ok(JoinRequest::QuickJoin),
                1 => Ok(JoinRequest::QuickJoinGame {
                    game: game_from_tag(self.u8()?)?,
                }),
                2 => {
                    let token = self.string()?;
                    Ok(JoinRequest::Reconnect { token })
                }
                3 => {
                    let code = self.string()?;
                    Ok(JoinRequest::LobbyByCode { code })
                }
                value => Err(unknown_tag("join request", value)),
            }
        }

        fn lobby_request(&mut self) -> Result<LobbyRequest, CodecError> {
            match self.u8()? {
                0 => Ok(LobbyRequest::List),
                1 => {
                    let game = game_from_tag(self.u8()?)?;
                    let name = self.string()?;
                    let visibility = visibility_from_tag(self.u8()?)?;
                    let human_only = self.boolean()?;
                    let max_players = self.u16()?;
                    let bot_difficulty = difficulty_from_tag(self.u8()?)?;
                    Ok(LobbyRequest::Create {
                        game,
                        name,
                        visibility,
                        human_only,
                        max_players,
                        bot_difficulty,
                    })
                }
                2 => Ok(LobbyRequest::Join {
                    lobby_id: LobbyId(self.u64()?),
                }),
                3 => {
                    let code = self.string()?;
                    Ok(LobbyRequest::JoinByCode { code })
                }
                4 => Ok(LobbyRequest::Leave),
                5 => Ok(LobbyRequest::Ready {
                    ready: self.boolean()?,
                }),
                6 => Ok(LobbyRequest::Start),
                value => Err(unknown_tag("lobby request", value)),
            }
        }

        fn gun_request(&mut self) -> Result<GunRequest, CodecError> {
            match self.u8()? {
                0 => {
                    let seq = self.u32()?;
                    let move_dir = self.vec2()?;
                    let aim = self.f32()?;
                    let firing = self.boolean()?;
                    Ok(GunRequest::Input {
                        seq,
                        move_dir,
                        aim,
                        firing,
                    })
                }
                1 => Ok(GunRequest::UpgradeStat {
                    stat: gun_stat_from_tag(self.u8()?)?,
                }),
                2 => Ok(GunRequest::ChooseClass {
                    class: GunClassId(self.u16()?),
                }),
                3 => Ok(GunRequest::Respawn),
                value => Err(unknown_tag("gun request", value)),
            }
        }

        fn world_config(&mut self) -> Result<WorldConfig, CodecError> {
            Ok(WorldConfig {
                bounds_min: self.vec2()?,
                bounds_max: self.vec2()?,
                tick_rate: self.u16()?,
                snapshot_rate: self.u16()?,
                food_target: self.u32()?,
                max_players: self.u16()?,
                starting_mass: self.f32()?,
                max_mass: self.f32()?,
                respawn_delay_ticks: self.u32()?,
            })
        }

        fn cell_state(&mut self) -> Result<CellState, CodecError> {
            Ok(CellState {
                id: CellId(self.u64()?),
                slot_id: SlotId(self.u32()?),
                name: self.string()?,
                color: self.color()?,
                pos: self.vec2()?,
                vel: self.vec2()?,
                mass: self.f32()?,
                radius: self.f32()?,
                alive: self.boolean()?,
            })
        }

        fn food_state(&mut self) -> Result<FoodState, CodecError> {
            Ok(FoodState {
                id: FoodId(self.u64()?),
                pos: self.vec2()?,
                mass: self.f32()?,
                radius: self.f32()?,
            })
        }

        fn leaderboard_entry(&mut self) -> Result<LeaderboardEntry, CodecError> {
            Ok(LeaderboardEntry {
                slot_id: SlotId(self.u32()?),
                name: self.string()?,
                mass: self.f32()?,
            })
        }

        fn world_event(&mut self) -> Result<WorldEvent, CodecError> {
            match self.u8()? {
                0 => {
                    let eater_slot = SlotId(self.u32()?);
                    let eaten_slot = SlotId(self.u32()?);
                    let eater_name = self.string()?;
                    let eaten_name = self.string()?;
                    Ok(WorldEvent::CellEaten {
                        eater_slot,
                        eaten_slot,
                        eater_name,
                        eaten_name,
                    })
                }
                value => Err(unknown_tag("world event", value)),
            }
        }

        fn lobby_summary(&mut self) -> Result<LobbySummary, CodecError> {
            Ok(LobbySummary {
                id: LobbyId(self.u64()?),
                name: self.string()?,
                game: game_from_tag(self.u8()?)?,
                visibility: visibility_from_tag(self.u8()?)?,
                human_only: self.boolean()?,
                bot_difficulty: difficulty_from_tag(self.u8()?)?,
                players: self.u16()?,
                max_players: self.u16()?,
                in_progress: self.boolean()?,
            })
        }

        fn lobby_member(&mut self) -> Result<LobbyMember, CodecError> {
            Ok(LobbyMember {
                player_id: PlayerId(self.u64()?),
                name: self.string()?,
                ready: self.boolean()?,
                host: self.boolean()?,
            })
        }

        fn lobby_state_data(&mut self) -> Result<LobbyStateData, CodecError> {
            Ok(LobbyStateData {
                self_id: PlayerId(self.u64()?),
                id: LobbyId(self.u64()?),
                code: self.string()?,
                name: self.string()?,
                game: game_from_tag(self.u8()?)?,
                visibility: visibility_from_tag(self.u8()?)?,
                human_only: self.boolean()?,
                bot_difficulty: difficulty_from_tag(self.u8()?)?,
                max_players: self.u16()?,
                in_progress: self.boolean()?,
                members: self.vec(|decoder| decoder.lobby_member())?,
            })
        }

        fn gun_world_config(&mut self) -> Result<GunWorldConfig, CodecError> {
            Ok(GunWorldConfig {
                bounds_min: self.vec2()?,
                bounds_max: self.vec2()?,
                tick_rate: self.u16()?,
                snapshot_rate: self.u16()?,
                max_players: self.u16()?,
                max_bullets: self.u32()?,
                polygon_target: self.u32()?,
                aoi_radius: self.f32()?,
                respawn_delay_ticks: self.u32()?,
                level_cap: self.u32()?,
                points_per_level: self.u32()?,
            })
        }

        fn gun_tank_state(&mut self) -> Result<GunTankState, CodecError> {
            Ok(GunTankState {
                slot_id: SlotId(self.u32()?),
                name: self.string()?,
                color: self.color()?,
                pos: self.quantized_vec2(POSITION_SCALE)?,
                vel: self.quantized_vec2(VELOCITY_SCALE)?,
                aim: self.quantized(ANGLE_SCALE)?,
                hp: self.quantized(HEALTH_SCALE)?,
                max_hp: self.quantized(HEALTH_SCALE)?,
                level: self.u32()?,
                xp: self.quantized(XP_SCALE)?,
                stat_points: self.u32()?,
                class: GunClassId(self.u16()?),
                alive: self.boolean()?,
                kills: self.u32()?,
            })
        }

        fn gun_bullet_state(&mut self) -> Result<GunBulletState, CodecError> {
            Ok(GunBulletState {
                id: BulletId(self.u64()?),
                owner: SlotId(self.u32()?),
                pos: self.quantized_vec2(POSITION_SCALE)?,
                vel: self.quantized_vec2(VELOCITY_SCALE)?,
                radius: self.quantized(RADIUS_SCALE)?,
                damage: self.quantized(DAMAGE_SCALE)?,
                penetration: self.f32()?,
                life_ticks: self.u32()?,
                color: self.color()?,
            })
        }

        fn gun_polygon_state(&mut self) -> Result<GunPolygonState, CodecError> {
            Ok(GunPolygonState {
                id: PolygonId(self.u64()?),
                sides: self.u8()?,
                pos: self.quantized_vec2(POSITION_SCALE)?,
                hp: self.quantized(HEALTH_SCALE)?,
                max_hp: self.quantized(HEALTH_SCALE)?,
                radius: self.quantized(RADIUS_SCALE)?,
                xp: self.quantized(XP_SCALE)?,
                color: self.color()?,
            })
        }

        fn gun_leaderboard_entry(&mut self) -> Result<GunLeaderboardEntry, CodecError> {
            Ok(GunLeaderboardEntry {
                slot_id: SlotId(self.u32()?),
                name: self.string()?,
                score: self.u32()?,
                level: self.u32()?,
                kills: self.u32()?,
            })
        }

        fn gun_event(&mut self) -> Result<GunEvent, CodecError> {
            match self.u8()? {
                0 => {
                    let polygon_id = PolygonId(self.u64()?);
                    let xp = self.f32()?;
                    let killer_slot = SlotId(self.u32()?);
                    Ok(GunEvent::PolygonDestroyed {
                        polygon_id,
                        xp,
                        killer_slot,
                    })
                }
                1 => {
                    let victim_slot = SlotId(self.u32()?);
                    let attacker_slot = SlotId(self.u32()?);
                    let damage = self.f32()?;
                    Ok(GunEvent::TankHit {
                        victim_slot,
                        attacker_slot,
                        damage,
                    })
                }
                2 => {
                    let killer_slot = SlotId(self.u32()?);
                    let victim_slot = SlotId(self.u32()?);
                    let xp = self.f32()?;
                    Ok(GunEvent::TankKilled {
                        killer_slot,
                        victim_slot,
                        xp,
                    })
                }
                3 => {
                    let slot_id = SlotId(self.u32()?);
                    let level = self.u32()?;
                    Ok(GunEvent::LevelUp { slot_id, level })
                }
                4 => Ok(GunEvent::BulletExpired {
                    bullet_id: BulletId(self.u64()?),
                }),
                5 => {
                    let slot_id = SlotId(self.u32()?);
                    let class = GunClassId(self.u16()?);
                    Ok(GunEvent::ClassUnlocked { slot_id, class })
                }
                value => Err(unknown_tag("gun event", value)),
            }
        }

        fn server_message(&mut self) -> Result<ServerMessage, CodecError> {
            match self.u8()? {
                0 => {
                    let player_id = PlayerId(self.u64()?);
                    let room_id = RoomId(self.u64()?);
                    let slot_id = SlotId(self.u32()?);
                    let reconnect_token = self.option_string()?;
                    let game = game_from_tag(self.u8()?)?;
                    let protocol_version = self.u16()?;
                    let content_version = self.u16()?;
                    let codec = codec_from_tag(self.u8()?)?;
                    let tick_rate = self.u16()?;
                    let world = self.world_config()?;
                    Ok(ServerMessage::Welcome {
                        player_id,
                        room_id,
                        slot_id,
                        reconnect_token,
                        game,
                        protocol_version,
                        content_version,
                        codec,
                        tick_rate,
                        world,
                    })
                }
                1 => {
                    let tick = Tick(self.u64()?);
                    let cells = self.vec(|decoder| decoder.cell_state())?;
                    let food = self.vec(|decoder| decoder.food_state())?;
                    Ok(ServerMessage::WorldInit { tick, cells, food })
                }
                2 => {
                    let tick = Tick(self.u64()?);
                    let acked_input_seq = self.u32()?;
                    let cells = self.vec(|decoder| decoder.cell_state())?;
                    let food_added = self.vec(|decoder| decoder.food_state())?;
                    let food_removed = self.vec(|decoder| Ok(FoodId(decoder.u64()?)))?;
                    let events = self.vec(|decoder| decoder.world_event())?;
                    Ok(ServerMessage::Snapshot {
                        tick,
                        acked_input_seq,
                        cells,
                        food_added,
                        food_removed,
                        events,
                    })
                }
                3 => Ok(ServerMessage::Leaderboard {
                    entries: self.vec(|decoder| decoder.leaderboard_entry())?,
                }),
                4 => {
                    let slot_id = SlotId(self.u32()?);
                    let name = self.string()?;
                    Ok(ServerMessage::PlayerJoined { slot_id, name })
                }
                5 => {
                    let slot_id = SlotId(self.u32()?);
                    let name = self.string()?;
                    Ok(ServerMessage::PlayerLeft { slot_id, name })
                }
                6 => {
                    let killer_name = self.option_string()?;
                    let respawn_available_at = Tick(self.u64()?);
                    Ok(ServerMessage::Died {
                        killer_name,
                        respawn_available_at,
                    })
                }
                7 => Ok(ServerMessage::Respawned {
                    cell: self.cell_state()?,
                }),
                8 => Ok(ServerMessage::LobbyList {
                    lobbies: self.vec(|decoder| decoder.lobby_summary())?,
                }),
                9 => Ok(ServerMessage::LobbyState {
                    lobby: self.lobby_state_data()?,
                }),
                10 => {
                    let client_time_ms = self.u64()?;
                    let server_time_ms = self.u64()?;
                    Ok(ServerMessage::Pong {
                        client_time_ms,
                        server_time_ms,
                    })
                }
                11 => {
                    let code = error_code_from_tag(self.u8()?)?;
                    let message = self.string()?;
                    Ok(ServerMessage::Error { code, message })
                }
                12 => {
                    let reason = self.string()?;
                    Ok(ServerMessage::RoomClosed { reason })
                }
                13 => {
                    let tick = Tick(self.u64()?);
                    let config = self.gun_world_config()?;
                    let tanks = self.vec(|decoder| decoder.gun_tank_state())?;
                    let bullets = self.vec(|decoder| decoder.gun_bullet_state())?;
                    let polygons = self.vec(|decoder| decoder.gun_polygon_state())?;
                    Ok(ServerMessage::GunWorldInit {
                        tick,
                        config,
                        tanks,
                        bullets,
                        polygons,
                    })
                }
                14 => {
                    let tick = Tick(self.u64()?);
                    let acked_input_seq = self.u32()?;
                    let tanks_added = self.vec(|decoder| decoder.gun_tank_state())?;
                    let tanks_updated = self.vec(|decoder| decoder.gun_tank_state())?;
                    let tanks_removed = self.vec(|decoder| Ok(SlotId(decoder.u32()?)))?;
                    let bullets_added = self.vec(|decoder| decoder.gun_bullet_state())?;
                    let bullets_updated = self.vec(|decoder| decoder.gun_bullet_state())?;
                    let bullets_removed = self.vec(|decoder| Ok(BulletId(decoder.u64()?)))?;
                    let polygons_added = self.vec(|decoder| decoder.gun_polygon_state())?;
                    let polygons_updated = self.vec(|decoder| decoder.gun_polygon_state())?;
                    let polygons_removed = self.vec(|decoder| Ok(PolygonId(decoder.u64()?)))?;
                    let events = self.vec(|decoder| decoder.gun_event())?;
                    Ok(ServerMessage::GunSnapshot {
                        tick,
                        acked_input_seq,
                        tanks_added,
                        tanks_updated,
                        tanks_removed,
                        bullets_added,
                        bullets_updated,
                        bullets_removed,
                        polygons_added,
                        polygons_updated,
                        polygons_removed,
                        events,
                    })
                }
                15 => Ok(ServerMessage::GunLeaderboard {
                    entries: self.vec(|decoder| decoder.gun_leaderboard_entry())?,
                }),
                16 => {
                    let killer_name = self.option_string()?;
                    let respawn_available_at = Tick(self.u64()?);
                    Ok(ServerMessage::GunDied {
                        killer_name,
                        respawn_available_at,
                    })
                }
                17 => Ok(ServerMessage::GunRespawned {
                    tank: self.gun_tank_state()?,
                }),
                value => Err(unknown_tag("server message", value)),
            }
        }
    }

    pub(super) fn encode_client(message: &ClientMessage) -> Result<Vec<u8>, CodecError> {
        let mut encoder = Encoder::default();
        encoder.client_message(message)?;
        Ok(encoder.bytes)
    }

    pub(super) fn decode_client(bytes: &[u8]) -> Result<ClientMessage, CodecError> {
        let mut decoder = Decoder::new(bytes);
        let message = decoder.client_message()?;
        decoder.finish()?;
        Ok(message)
    }

    pub(super) fn encode_server(message: &ServerMessage) -> Result<Vec<u8>, CodecError> {
        let mut encoder = Encoder::default();
        encoder.server_message(message)?;
        Ok(encoder.bytes)
    }

    pub(super) fn decode_server(bytes: &[u8]) -> Result<ServerMessage, CodecError> {
        let mut decoder = Decoder::new(bytes);
        let message = decoder.server_message()?;
        decoder.finish()?;
        Ok(message)
    }
}

/// Input sequence map used by simulation helpers.
pub type SlotInputs = BTreeMap<SlotId, Vec2>;

#[cfg(test)]
mod tests {
    use super::{
        BinaryCodec, BotDifficulty, BulletId, CONTENT_VERSION, ClientCodec, ClientMessage,
        CodecError, CodecId, Color, FrameKind, GameKind, GunBulletState, GunClassId, GunEvent,
        GunLeaderboardEntry, GunPolygonState, GunRequest, GunStat, GunTankState, GunWorldConfig,
        JoinRequest, JsonCodec, LobbyRequest, PROTOCOL_VERSION, PolygonId, ServerCodec,
        ServerMessage, SlotId, Tick, Vec2, Visibility, decode_client, encode_server,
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
                game: GameKind::Cell,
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

    fn sample_tank() -> GunTankState {
        GunTankState {
            slot_id: SlotId(1),
            name: "ace".to_owned(),
            color: Color::new(10, 20, 30),
            pos: Vec2::new(12.5, -4.25),
            vel: Vec2::new(1.5, -2.75),
            aim: 0.75,
            hp: 42.25,
            max_hp: 100.0,
            level: 3,
            xp: 12.5,
            stat_points: 2,
            class: GunClassId(7),
            alive: true,
            kills: 4,
        }
    }

    fn sample_bullet() -> GunBulletState {
        GunBulletState {
            id: BulletId(9),
            owner: SlotId(1),
            pos: Vec2::new(2.25, 3.5),
            vel: Vec2::new(-40.5, 12.25),
            radius: 4.5,
            damage: 7.25,
            penetration: 3.5,
            life_ticks: 60,
            color: Color::new(200, 100, 50),
        }
    }

    fn sample_polygon() -> GunPolygonState {
        GunPolygonState {
            id: PolygonId(11),
            sides: 5,
            pos: Vec2::new(-8.75, 16.25),
            hp: 20.5,
            max_hp: 20.5,
            radius: 14.25,
            xp: 5.5,
            color: Color::new(30, 40, 50),
        }
    }

    fn sample_snapshot() -> ServerMessage {
        ServerMessage::GunSnapshot {
            tick: Tick(12),
            acked_input_seq: 7,
            tanks_added: vec![sample_tank()],
            tanks_updated: Vec::new(),
            tanks_removed: vec![SlotId(9)],
            bullets_added: vec![sample_bullet()],
            bullets_updated: Vec::new(),
            bullets_removed: vec![BulletId(4)],
            polygons_added: vec![sample_polygon()],
            polygons_updated: Vec::new(),
            polygons_removed: vec![PolygonId(5)],
            events: vec![GunEvent::LevelUp {
                slot_id: SlotId(1),
                level: 2,
            }],
        }
    }

    fn sample_client_messages() -> Vec<ClientMessage> {
        vec![
            ClientMessage::Join(JoinRequest::QuickJoinGame {
                game: GameKind::GunLvlUp,
            }),
            ClientMessage::Lobby(LobbyRequest::Create {
                game: GameKind::GunLvlUp,
                name: "gun lobby".to_owned(),
                visibility: Visibility::Private,
                human_only: true,
                max_players: 8,
                bot_difficulty: BotDifficulty::Hard,
            }),
            ClientMessage::Gun(GunRequest::Input {
                seq: 3,
                move_dir: Vec2::new(0.5, -0.5),
                aim: 0.25,
                firing: true,
            }),
            ClientMessage::Gun(GunRequest::UpgradeStat {
                stat: GunStat::BulletDamage,
            }),
            ClientMessage::Gun(GunRequest::ChooseClass {
                class: GunClassId(7),
            }),
            ClientMessage::Gun(GunRequest::Respawn),
        ]
    }

    fn sample_server_messages() -> Vec<ServerMessage> {
        vec![
            ServerMessage::GunWorldInit {
                tick: Tick(5),
                config: GunWorldConfig::default(),
                tanks: vec![sample_tank()],
                bullets: vec![sample_bullet()],
                polygons: vec![sample_polygon()],
            },
            sample_snapshot(),
            ServerMessage::GunLeaderboard {
                entries: vec![GunLeaderboardEntry {
                    slot_id: SlotId(1),
                    name: "ace".to_owned(),
                    score: 125,
                    level: 3,
                    kills: 4,
                }],
            },
            ServerMessage::GunDied {
                killer_name: Some("rival".to_owned()),
                respawn_available_at: Tick(90),
            },
            ServerMessage::GunRespawned {
                tank: sample_tank(),
            },
        ]
    }

    #[test]
    fn gun_messages_json_round_trip() {
        let codec = JsonCodec;
        for message in sample_client_messages() {
            let bytes =
                ClientCodec::encode(&codec, &message).expect("client message should encode");
            assert_eq!(
                ServerCodec::decode(&codec, &bytes).expect("client message should decode"),
                message
            );
        }
        for message in sample_server_messages() {
            let bytes =
                ServerCodec::encode(&codec, &message).expect("server message should encode");
            assert_eq!(
                ClientCodec::decode(&codec, &bytes).expect("server message should decode"),
                message
            );
        }
    }

    #[test]
    fn gun_messages_binary_round_trip() {
        let codec = BinaryCodec;
        for message in sample_client_messages() {
            let bytes =
                ClientCodec::encode(&codec, &message).expect("client message should encode");
            assert_eq!(
                decode_client(CodecId::Postcard, FrameKind::Binary, &bytes)
                    .expect("client message should decode"),
                message
            );
        }
        for message in sample_server_messages() {
            let (bytes, frame) =
                encode_server(CodecId::Postcard, &message).expect("server message should encode");
            assert_eq!(frame, FrameKind::Binary);
            assert_eq!(
                ClientCodec::decode(&codec, &bytes).expect("server message should decode"),
                message
            );
        }
    }

    #[test]
    fn gun_snapshot_binary_golden() {
        let message = ServerMessage::GunSnapshot {
            tick: Tick(1),
            acked_input_seq: 2,
            tanks_added: vec![sample_tank()],
            tanks_updated: Vec::new(),
            tanks_removed: Vec::new(),
            bullets_added: Vec::new(),
            bullets_updated: Vec::new(),
            bullets_removed: Vec::new(),
            polygons_added: Vec::new(),
            polygons_updated: Vec::new(),
            polygons_removed: Vec::new(),
            events: Vec::new(),
        };
        let (bytes, frame) =
            encode_server(CodecId::Postcard, &message).expect("snapshot should encode");
        assert_eq!(frame, FrameKind::Binary);
        assert_eq!(
            ClientCodec::decode(&BinaryCodec, &bytes).expect("golden snapshot should decode"),
            message
        );
        let golden = [
            14, 1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 3, 0, 97, 99, 101, 10,
            20, 30, 212, 48, 0, 0, 102, 239, 255, 255, 220, 5, 0, 0, 66, 245, 255, 255, 176, 113,
            11, 0, 10, 165, 0, 0, 160, 134, 1, 0, 3, 0, 0, 0, 212, 48, 0, 0, 2, 0, 0, 0, 7, 0, 1,
            4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        assert_eq!(bytes, golden);
    }

    #[test]
    fn binary_codec_metadata_is_stable() {
        let codec = BinaryCodec;
        assert_eq!(ServerCodec::id(&codec), CodecId::Postcard);
        assert_eq!(ServerCodec::frame_kind(&codec), FrameKind::Binary);
        assert_eq!(ClientCodec::id(&codec), CodecId::Postcard);
        assert_eq!(ClientCodec::frame_kind(&codec), FrameKind::Binary);
        assert_eq!(GameKind::ALL, [GameKind::Cell, GameKind::GunLvlUp]);
        assert_eq!(GameKind::Cell.label(), "Cell");
        assert_eq!(GameKind::GunLvlUp.label(), "GunLvlUp");
    }

    #[test]
    fn malformed_binary_is_rejected() {
        assert!(matches!(
            decode_client(CodecId::Postcard, FrameKind::Binary, &[255]),
            Err(CodecError::Decode(_))
        ));
        assert!(matches!(
            decode_client(CodecId::Postcard, FrameKind::Binary, &[0]),
            Err(CodecError::Decode(_))
        ));
        let invalid_utf8 = [0, 4, 0, 2, 0, 0, 1, 0, 0xff, 1, 2, 3];
        assert!(matches!(
            decode_client(CodecId::Postcard, FrameKind::Binary, &invalid_utf8),
            Err(CodecError::Decode(_))
        ));
        let mut huge_vector = vec![14, 1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0];
        huge_vector.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            ServerCodec::decode(&BinaryCodec, &huge_vector),
            Err(CodecError::Decode(_))
        ));
        assert!(matches!(
            decode_client(CodecId::Json, FrameKind::Binary, b"{}"),
            Err(CodecError::Decode(_))
        ));
        assert!(matches!(
            decode_client(CodecId::Postcard, FrameKind::Text, &[0]),
            Err(CodecError::Decode(_))
        ));
    }

    #[test]
    fn existing_messages_binary_round_trip() {
        let client_messages = [
            ClientMessage::Hello {
                protocol_version: PROTOCOL_VERSION,
                content_version: CONTENT_VERSION,
                codec: CodecId::Postcard,
                name: "tester".to_owned(),
                color: Color::new(1, 2, 3),
            },
            ClientMessage::Join(JoinRequest::QuickJoin),
            ClientMessage::Join(JoinRequest::QuickJoinGame {
                game: GameKind::Cell,
            }),
            ClientMessage::Join(JoinRequest::Reconnect {
                token: "token".to_owned(),
            }),
            ClientMessage::Join(JoinRequest::LobbyByCode {
                code: "code".to_owned(),
            }),
            ClientMessage::Input {
                seq: 9,
                move_dir: Vec2::new(0.25, -0.75),
            },
            ClientMessage::Respawn,
            ClientMessage::Leave,
            ClientMessage::Lobby(LobbyRequest::List),
            ClientMessage::Lobby(LobbyRequest::Create {
                game: GameKind::Cell,
                name: "lobby".to_owned(),
                visibility: Visibility::Public,
                human_only: false,
                max_players: 4,
                bot_difficulty: BotDifficulty::Normal,
            }),
            ClientMessage::Lobby(LobbyRequest::Join {
                lobby_id: super::LobbyId(6),
            }),
            ClientMessage::Lobby(LobbyRequest::JoinByCode {
                code: "abc".to_owned(),
            }),
            ClientMessage::Lobby(LobbyRequest::Leave),
            ClientMessage::Lobby(LobbyRequest::Ready { ready: true }),
            ClientMessage::Lobby(LobbyRequest::Start),
            ClientMessage::Ping { client_time_ms: 7 },
        ];
        for message in client_messages {
            let bytes = ClientCodec::encode(&BinaryCodec, &message).expect("client encode");
            assert_eq!(
                decode_client(CodecId::Postcard, FrameKind::Binary, &bytes).expect("client decode"),
                message
            );
        }

        let cell = super::CellState {
            id: super::CellId(3),
            slot_id: SlotId(2),
            name: "cell".to_owned(),
            color: Color::new(4, 5, 6),
            pos: Vec2::new(10.5, -20.25),
            vel: Vec2::new(1.25, 2.5),
            mass: 15.75,
            radius: 8.5,
            alive: true,
        };
        let food = super::FoodState {
            id: super::FoodId(11),
            pos: Vec2::new(3.5, 4.5),
            mass: 1.25,
            radius: 2.5,
        };
        let lobby = super::LobbySummary {
            id: super::LobbyId(8),
            name: "open".to_owned(),
            game: GameKind::Cell,
            visibility: Visibility::Public,
            human_only: false,
            bot_difficulty: BotDifficulty::Normal,
            players: 2,
            max_players: 4,
            in_progress: false,
        };
        let lobby_state = super::LobbyStateData {
            self_id: super::PlayerId(1),
            id: super::LobbyId(8),
            code: "open".to_owned(),
            name: "open".to_owned(),
            game: GameKind::Cell,
            visibility: Visibility::Public,
            human_only: false,
            bot_difficulty: BotDifficulty::Normal,
            max_players: 4,
            in_progress: false,
            members: vec![super::LobbyMember {
                player_id: super::PlayerId(1),
                name: "host".to_owned(),
                ready: true,
                host: true,
            }],
        };
        let server_messages = [
            ServerMessage::Welcome {
                player_id: super::PlayerId(1),
                room_id: super::RoomId(2),
                slot_id: SlotId(3),
                reconnect_token: Some("token".to_owned()),
                game: GameKind::GunLvlUp,
                protocol_version: PROTOCOL_VERSION,
                content_version: CONTENT_VERSION,
                codec: CodecId::Postcard,
                tick_rate: 30,
                world: super::WorldConfig::default(),
            },
            ServerMessage::WorldInit {
                tick: Tick(5),
                cells: vec![cell.clone()],
                food: vec![food],
            },
            ServerMessage::Snapshot {
                tick: Tick(6),
                acked_input_seq: 7,
                cells: vec![cell.clone()],
                food_added: vec![super::FoodState {
                    id: super::FoodId(12),
                    pos: Vec2::new(1.0, 2.0),
                    mass: 1.0,
                    radius: 2.0,
                }],
                food_removed: vec![super::FoodId(11)],
                events: vec![super::WorldEvent::CellEaten {
                    eater_slot: SlotId(1),
                    eaten_slot: SlotId(2),
                    eater_name: "eater".to_owned(),
                    eaten_name: "eaten".to_owned(),
                }],
            },
            ServerMessage::Leaderboard {
                entries: vec![super::LeaderboardEntry {
                    slot_id: SlotId(3),
                    name: "cell".to_owned(),
                    mass: 15.75,
                }],
            },
            ServerMessage::PlayerJoined {
                slot_id: SlotId(3),
                name: "cell".to_owned(),
            },
            ServerMessage::PlayerLeft {
                slot_id: SlotId(3),
                name: "cell".to_owned(),
            },
            ServerMessage::Died {
                killer_name: None,
                respawn_available_at: Tick(90),
            },
            ServerMessage::Respawned { cell: cell.clone() },
            ServerMessage::LobbyList {
                lobbies: vec![lobby],
            },
            ServerMessage::LobbyState { lobby: lobby_state },
            ServerMessage::Pong {
                client_time_ms: 7,
                server_time_ms: 11,
            },
            ServerMessage::Error {
                code: super::ErrorCode::RoomFull,
                message: "full".to_owned(),
            },
            ServerMessage::RoomClosed {
                reason: "shutdown".to_owned(),
            },
        ];
        for message in server_messages {
            let (bytes, frame) = encode_server(CodecId::Postcard, &message).expect("server encode");
            assert_eq!(frame, FrameKind::Binary);
            assert_eq!(
                ClientCodec::decode(&BinaryCodec, &bytes).expect("server decode"),
                message
            );
        }
    }
}
