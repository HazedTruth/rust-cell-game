//! Server configuration and tuning.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use cell::SimConfig;

/// Runtime configuration for the WebSocket server.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// Address the HTTP/WebSocket listener binds to.
    pub bind_addr: SocketAddr,
    /// Number of room worker threads.
    pub workers: usize,
    /// Maximum number of live rooms.
    pub max_rooms: usize,
    /// Simulation tuning shared by all rooms.
    pub sim: SimConfig,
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
            sim: SimConfig::default(),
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
        }
    }
}

impl ServerConfig {
    /// Validates server and simulation tuning.
    pub fn validate(&self) -> Result<(), String> {
        self.sim.validate().map_err(|error| error.to_string())?;
        if self.workers == 0 {
            return Err("workers must be positive".to_owned());
        }
        if self.max_rooms == 0 {
            return Err("max rooms must be positive".to_owned());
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
        {
            return Err("rate limits must be positive".to_owned());
        }
        if self.handshake_timeout.is_zero()
            || self.heartbeat_timeout.is_zero()
            || self.idle_timeout.is_zero()
            || self.keyframe_interval.is_zero()
        {
            return Err("timeouts must be positive".to_owned());
        }
        Ok(())
    }

    /// Creates a test-friendly configuration using a small world and no food.
    #[must_use]
    pub fn for_tests() -> Self {
        let world = cell::WorldConfig {
            bounds_min: cell::Vec2::new(-600.0, -600.0),
            bounds_max: cell::Vec2::new(600.0, 600.0),
            food_target: 0,
            max_players: 8,
            ..cell::WorldConfig::default()
        };
        Self {
            workers: 1,
            max_rooms: 8,
            sim: SimConfig {
                world,
                ..SimConfig::default()
            },
            idle_timeout: Duration::from_secs(5),
            handshake_timeout: Duration::from_secs(2),
            heartbeat_timeout: Duration::from_secs(5),
            outbound_queue_capacity: 16,
            inbound_queue_capacity: 256,
            ..Self::default()
        }
    }
}
