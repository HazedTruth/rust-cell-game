//! Server configuration and tuning.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use cell::SimConfig;
use protocol::{BotDifficulty, GameKind};

/// Runtime configuration for the WebSocket server.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// Address the HTTP/WebSocket listener binds to.
    pub bind_addr: SocketAddr,
    /// Number of room worker threads.
    pub workers: usize,
    /// Maximum number of live rooms.
    pub max_rooms: usize,
    /// Maximum number of simultaneous WebSocket connections.
    pub max_connections: usize,
    /// Cell simulation tuning shared by all cell rooms.
    pub sim: SimConfig,
    /// GunLvlUp simulation tuning shared by all gun rooms.
    pub gun: gunlvlup::SimConfig,
    /// Empty rooms are closed after this long.
    pub idle_timeout: Duration,
    /// Full keyframes are sent at least this often.
    pub keyframe_interval: Duration,
    /// Maximum time from connect to joining a room.
    pub handshake_timeout: Duration,
    /// Connections without client messages are closed after this long.
    pub heartbeat_timeout: Duration,
    /// Per-connection outbound message queue capacity.
    pub outbound_queue_capacity: usize,
    /// Per-room inbound command queue capacity.
    pub inbound_queue_capacity: usize,
    /// Maximum accepted WebSocket message size.
    pub max_client_message_bytes: usize,
    /// Maximum display-name character count.
    pub max_name_chars: usize,
    /// Maximum input messages per second per connection.
    pub max_inputs_per_second: u32,
    /// Maximum total client messages per second per connection.
    pub max_client_messages_per_second: u32,
    /// Maximum client heartbeat messages per second.
    pub max_pings_per_second: u32,
    /// Maximum lobby requests per second per connection.
    pub max_lobby_requests_per_second: u32,
    /// Maximum lobby list refreshes per second per connection.
    pub max_lobby_lists_per_second: u32,
    /// Maximum lobby creates and joins per second per connection.
    pub max_lobby_joins_per_second: u32,
    /// Target population for public bot-filled rooms.
    pub bot_fill_target: usize,
    /// Delay before adding bots to a new or underfilled room.
    pub bot_fill_delay: Duration,
    /// Bot behavior preset for rooms that do not override it.
    pub bot_difficulty: BotDifficulty,
    /// Simulated delay before bots perceive the world.
    pub bot_perception_latency_ms: u64,
    /// Simulated delay between a bot decision and its input.
    pub bot_input_latency_ms: u64,
    /// Maximum random latency jitter applied to each bot decision.
    pub bot_jitter_ms: u64,
    /// Grace period before a disconnected human slot becomes bot-controlled.
    pub disconnect_grace: Duration,
    /// How long reconnect tokens remain valid after grace.
    pub reconnect_token_ttl: Duration,
}

impl Default for ServerConfig {
    fn default() -> Self {
        let workers = std::thread::available_parallelism()
            .map(std::num::NonZeroUsize::get)
            .unwrap_or(2)
            .clamp(1, 8);

        Self {
            bind_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 3000),
            workers,
            max_rooms: 32,
            max_connections: 1_024,
            sim: SimConfig::default(),
            gun: gunlvlup::SimConfig::default(),
            idle_timeout: Duration::from_secs(60),
            keyframe_interval: Duration::from_secs(30),
            handshake_timeout: Duration::from_secs(10),
            heartbeat_timeout: Duration::from_secs(45),
            outbound_queue_capacity: 64,
            inbound_queue_capacity: 1_024,
            max_client_message_bytes: 64 * 1024,
            max_name_chars: 24,
            max_inputs_per_second: 60,
            max_client_messages_per_second: 180,
            max_pings_per_second: 1,
            max_lobby_requests_per_second: 30,
            max_lobby_lists_per_second: 5,
            max_lobby_joins_per_second: 10,
            bot_fill_target: 8,
            bot_fill_delay: Duration::from_secs(2),
            bot_difficulty: BotDifficulty::Normal,
            bot_perception_latency_ms: 0,
            bot_input_latency_ms: 0,
            bot_jitter_ms: 0,
            disconnect_grace: Duration::from_secs(30),
            reconnect_token_ttl: Duration::from_secs(120),
        }
    }
}

impl ServerConfig {
    /// Validates server and simulation tuning.
    pub fn validate(&self) -> Result<(), String> {
        self.sim.validate().map_err(|error| error.to_string())?;
        self.gun.validate().map_err(|error| error.to_string())?;
        if self.workers == 0 {
            return Err("workers must be positive".to_owned());
        }
        if self.max_rooms == 0 {
            return Err("max rooms must be positive".to_owned());
        }
        if self.max_connections == 0 {
            return Err("max connections must be positive".to_owned());
        }
        if self.outbound_queue_capacity == 0 {
            return Err("outbound queue capacity must be positive".to_owned());
        }
        if self.inbound_queue_capacity == 0 {
            return Err("inbound queue capacity must be positive".to_owned());
        }
        if self.max_client_message_bytes < 1_024 {
            return Err("client message limit must be at least 1024 bytes".to_owned());
        }
        if self.max_name_chars == 0 {
            return Err("name limit must be positive".to_owned());
        }
        if self.max_inputs_per_second == 0
            || self.max_client_messages_per_second == 0
            || self.max_pings_per_second == 0
            || self.max_lobby_requests_per_second == 0
            || self.max_lobby_lists_per_second == 0
            || self.max_lobby_joins_per_second == 0
        {
            return Err("rate limits must be positive".to_owned());
        }
        if self.handshake_timeout.is_zero()
            || self.heartbeat_timeout.is_zero()
            || self.idle_timeout.is_zero()
            || self.keyframe_interval.is_zero()
            || self.bot_fill_delay.is_zero()
            || self.disconnect_grace.is_zero()
            || self.reconnect_token_ttl.is_zero()
        {
            return Err("timeouts must be positive".to_owned());
        }
        Ok(())
    }

    /// Converts the configured bot latency into simulation ticks.
    #[must_use]
    pub fn bot_latency(&self) -> bot::Latency {
        bot::Latency::from_millis(
            self.bot_perception_latency_ms,
            self.bot_input_latency_ms,
            self.bot_jitter_ms,
            self.sim.world.tick_rate,
        )
    }

    /// Converts the configured GunLvlUp bot latency into simulation ticks.
    #[must_use]
    pub fn gun_bot_latency(&self) -> bot::Latency {
        bot::Latency::from_millis(
            self.bot_perception_latency_ms,
            self.bot_input_latency_ms,
            self.bot_jitter_ms,
            self.gun.world.tick_rate,
        )
    }

    /// Maximum players supported for a game type.
    #[must_use]
    pub const fn max_players_for(&self, game: GameKind) -> u16 {
        match game {
            GameKind::Cell => self.sim.world.max_players,
            GameKind::GunLvlUp => self.gun.world.max_players,
        }
    }

    /// Creates a test-friendly configuration using small worlds and no food.
    #[must_use]
    pub fn for_tests() -> Self {
        let world = cell::WorldConfig {
            bounds_min: cell::Vec2::new(-600.0, -600.0),
            bounds_max: cell::Vec2::new(600.0, 600.0),
            food_target: 0,
            max_players: 8,
            ..cell::WorldConfig::default()
        };
        let gun_world = gunlvlup::GunWorldConfig {
            bounds_min: protocol::Vec2::new(-600.0, -600.0),
            bounds_max: protocol::Vec2::new(600.0, 600.0),
            polygon_target: 24,
            max_players: 8,
            aoi_radius: 800.0,
            ..gunlvlup::GunWorldConfig::default()
        };
        Self {
            workers: 1,
            max_rooms: 8,
            max_connections: 64,
            sim: SimConfig {
                world,
                ..SimConfig::default()
            },
            gun: gunlvlup::SimConfig { world: gun_world },
            idle_timeout: Duration::from_secs(5),
            handshake_timeout: Duration::from_secs(2),
            heartbeat_timeout: Duration::from_secs(5),
            outbound_queue_capacity: 16,
            inbound_queue_capacity: 256,
            bot_fill_target: 0,
            bot_fill_delay: Duration::from_millis(100),
            disconnect_grace: Duration::from_secs(2),
            reconnect_token_ttl: Duration::from_secs(10),
            ..Self::default()
        }
    }
}
