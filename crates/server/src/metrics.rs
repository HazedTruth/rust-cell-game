//! Lightweight atomic metrics and Prometheus text rendering.

use std::fmt::Write;
use std::sync::atomic::{AtomicU64, Ordering};

/// Upper bounds, in nanoseconds, for tick duration histogram buckets.
pub const TICK_BUCKET_BOUNDS_NS: [u64; 10] = [
    100_000,
    250_000,
    500_000,
    1_000_000,
    2_000_000,
    4_000_000,
    8_000_000,
    16_000_000,
    33_000_000,
    u64::MAX,
];

/// Server and room counters exposed at `/metrics`.
#[derive(Debug, Default)]
pub struct Metrics {
    active_connections: AtomicU64,
    connections_total: AtomicU64,
    joins_total: AtomicU64,
    active_rooms: AtomicU64,
    rooms_created_total: AtomicU64,
    ticks_total: AtomicU64,
    tick_ns_total: AtomicU64,
    tick_ns_max: AtomicU64,
    tick_late_ns_total: AtomicU64,
    tick_late_ns_max: AtomicU64,
    snapshots_total: AtomicU64,
    snapshots_dropped_total: AtomicU64,
    outbound_messages_total: AtomicU64,
    outbound_bytes_total: AtomicU64,
    outbound_queue_depth: AtomicU64,
    active_bots: AtomicU64,
    active_lobbies: AtomicU64,
    lobbies_created_total: AtomicU64,
    lobbies_closed_total: AtomicU64,
    lobby_joins_total: AtomicU64,
    lobby_starts_total: AtomicU64,
    takeover_total: AtomicU64,
    reconnect_total: AtomicU64,
    tick_buckets: [AtomicU64; TICK_BUCKET_BOUNDS_NS.len()],
}

impl Metrics {
    /// Records a new WebSocket connection.
    pub fn connection_opened(&self) {
        self.active_connections.fetch_add(1, Ordering::Relaxed);
        self.connections_total.fetch_add(1, Ordering::Relaxed);
    }

    /// Records a closed WebSocket connection.
    pub fn connection_closed(&self) {
        self.active_connections.fetch_sub(1, Ordering::Relaxed);
    }

    /// Current number of active WebSocket connections.
    #[must_use]
    pub fn active_connections(&self) -> u64 {
        self.active_connections.load(Ordering::Relaxed)
    }

    /// Current number of live rooms.
    #[must_use]
    pub fn active_rooms(&self) -> u64 {
        self.active_rooms.load(Ordering::Relaxed)
    }

    /// Records a successful room join.
    pub fn record_join(&self) {
        self.joins_total.fetch_add(1, Ordering::Relaxed);
    }

    /// Records a newly created room.
    pub fn room_created(&self) {
        self.active_rooms.fetch_add(1, Ordering::Relaxed);
        self.rooms_created_total.fetch_add(1, Ordering::Relaxed);
    }

    /// Records a closed room.
    pub fn room_closed(&self) {
        self.active_rooms.fetch_sub(1, Ordering::Relaxed);
    }

    /// Records one simulation tick.
    pub fn record_tick(&self, duration_ns: u64, lateness_ns: u64) {
        self.ticks_total.fetch_add(1, Ordering::Relaxed);
        self.tick_ns_total.fetch_add(duration_ns, Ordering::Relaxed);
        self.tick_ns_max.fetch_max(duration_ns, Ordering::Relaxed);
        self.tick_late_ns_total
            .fetch_add(lateness_ns, Ordering::Relaxed);
        self.tick_late_ns_max
            .fetch_max(lateness_ns, Ordering::Relaxed);
        let bucket = TICK_BUCKET_BOUNDS_NS
            .iter()
            .position(|&bound| duration_ns <= bound)
            .unwrap_or(TICK_BUCKET_BOUNDS_NS.len() - 1);
        self.tick_buckets[bucket].fetch_add(1, Ordering::Relaxed);
    }

    /// Records a queued snapshot or keyframe.
    pub fn record_snapshot(&self) {
        self.snapshots_total.fetch_add(1, Ordering::Relaxed);
    }

    /// Records a dropped snapshot or keyframe.
    pub fn record_snapshot_dropped(&self) {
        self.snapshots_dropped_total.fetch_add(1, Ordering::Relaxed);
    }

    /// Records one encoded outbound message.
    pub fn record_outbound(&self, bytes: usize) {
        self.outbound_messages_total.fetch_add(1, Ordering::Relaxed);
        self.outbound_bytes_total
            .fetch_add(bytes as u64, Ordering::Relaxed);
    }

    /// Records a message entering a connection queue.
    pub fn record_queue_enqueued(&self) {
        self.outbound_queue_depth.fetch_add(1, Ordering::Relaxed);
    }

    /// Records a message leaving a connection queue.
    pub fn record_queue_dequeued(&self) {
        let mut depth = self.outbound_queue_depth.load(Ordering::Relaxed);
        loop {
            let next = depth.saturating_sub(1);
            match self.outbound_queue_depth.compare_exchange_weak(
                depth,
                next,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(actual) => depth = actual,
            }
        }
    }

    /// Adjusts active bot count.
    pub fn add_bots(&self, count: u64) {
        self.active_bots.fetch_add(count, Ordering::Relaxed);
    }

    /// Adjusts active bot count.
    pub fn sub_bots(&self, count: u64) {
        self.active_bots.fetch_sub(count, Ordering::Relaxed);
    }

    /// Records a human/bot control takeover.
    pub fn record_takeover(&self) {
        self.takeover_total.fetch_add(1, Ordering::Relaxed);
    }

    /// Records a successful reconnect.
    pub fn record_reconnect(&self) {
        self.reconnect_total.fetch_add(1, Ordering::Relaxed);
    }

    /// Records a newly created lobby.
    pub fn lobby_created(&self) {
        self.active_lobbies.fetch_add(1, Ordering::Relaxed);
        self.lobbies_created_total.fetch_add(1, Ordering::Relaxed);
    }

    /// Records a closed lobby.
    pub fn lobby_closed(&self) {
        self.active_lobbies.fetch_sub(1, Ordering::Relaxed);
        self.lobbies_closed_total.fetch_add(1, Ordering::Relaxed);
    }

    /// Records a player joining a lobby.
    pub fn record_lobby_join(&self) {
        self.lobby_joins_total.fetch_add(1, Ordering::Relaxed);
    }

    /// Records a lobby transitioning into a room.
    pub fn lobby_started(&self) {
        self.active_lobbies.fetch_sub(1, Ordering::Relaxed);
        self.lobby_starts_total.fetch_add(1, Ordering::Relaxed);
    }

    /// Renders the Prometheus text exposition.
    #[must_use]
    pub fn render(&self) -> String {
        let mut output = String::new();
        let gauges = [
            (
                "cellgame_active_connections",
                "Active WebSocket connections",
                self.active_connections.load(Ordering::Relaxed),
            ),
            (
                "cellgame_active_rooms",
                "Active rooms",
                self.active_rooms.load(Ordering::Relaxed),
            ),
            (
                "cellgame_outbound_queue_depth",
                "Encoded messages waiting in connection queues",
                self.outbound_queue_depth.load(Ordering::Relaxed),
            ),
            (
                "cellgame_active_bots",
                "Active bot-controlled slots",
                self.active_bots.load(Ordering::Relaxed),
            ),
            (
                "cellgame_active_lobbies",
                "Lobbies waiting to start",
                self.active_lobbies.load(Ordering::Relaxed),
            ),
        ];
        for (name, help, value) in gauges {
            let _ = writeln!(output, "# HELP {name} {help}");
            let _ = writeln!(output, "# TYPE {name} gauge");
            let _ = writeln!(output, "{name} {value}");
        }

        let _ = writeln!(
            output,
            "# HELP cellgame_tick_nanoseconds Simulation tick duration"
        );
        let _ = writeln!(output, "# TYPE cellgame_tick_nanoseconds histogram");
        let mut cumulative = 0_u64;
        for (index, bound) in TICK_BUCKET_BOUNDS_NS.iter().enumerate() {
            cumulative =
                cumulative.saturating_add(self.tick_buckets[index].load(Ordering::Relaxed));
            let le = if *bound == u64::MAX {
                "+Inf".to_owned()
            } else {
                bound.to_string()
            };
            let _ = writeln!(
                output,
                "cellgame_tick_nanoseconds_bucket{{le=\"{le}\"}} {cumulative}"
            );
        }
        let _ = writeln!(
            output,
            "cellgame_tick_nanoseconds_sum {}",
            self.tick_ns_total.load(Ordering::Relaxed)
        );
        let _ = writeln!(
            output,
            "cellgame_tick_nanoseconds_count {}",
            self.ticks_total.load(Ordering::Relaxed)
        );

        let counters = [
            (
                "cellgame_connections_total",
                "Accepted WebSocket connections",
                self.connections_total.load(Ordering::Relaxed),
            ),
            (
                "cellgame_joins_total",
                "Successful room joins",
                self.joins_total.load(Ordering::Relaxed),
            ),
            (
                "cellgame_rooms_created_total",
                "Rooms created",
                self.rooms_created_total.load(Ordering::Relaxed),
            ),
            (
                "cellgame_ticks_total",
                "Simulation ticks",
                self.ticks_total.load(Ordering::Relaxed),
            ),
            (
                "cellgame_tick_nanoseconds_total",
                "Total simulation tick time",
                self.tick_ns_total.load(Ordering::Relaxed),
            ),
            (
                "cellgame_tick_nanoseconds_max",
                "Maximum simulation tick time",
                self.tick_ns_max.load(Ordering::Relaxed),
            ),
            (
                "cellgame_tick_lateness_nanoseconds_total",
                "Total tick lateness",
                self.tick_late_ns_total.load(Ordering::Relaxed),
            ),
            (
                "cellgame_tick_lateness_nanoseconds_max",
                "Maximum tick lateness",
                self.tick_late_ns_max.load(Ordering::Relaxed),
            ),
            (
                "cellgame_snapshots_total",
                "Queued snapshots and keyframes",
                self.snapshots_total.load(Ordering::Relaxed),
            ),
            (
                "cellgame_snapshots_dropped_total",
                "Snapshots dropped by backpressure",
                self.snapshots_dropped_total.load(Ordering::Relaxed),
            ),
            (
                "cellgame_outbound_messages_total",
                "Encoded outbound messages",
                self.outbound_messages_total.load(Ordering::Relaxed),
            ),
            (
                "cellgame_outbound_bytes_total",
                "Encoded outbound bytes",
                self.outbound_bytes_total.load(Ordering::Relaxed),
            ),
            (
                "cellgame_takeover_total",
                "Controller takeover events",
                self.takeover_total.load(Ordering::Relaxed),
            ),
            (
                "cellgame_reconnect_total",
                "Successful reconnects",
                self.reconnect_total.load(Ordering::Relaxed),
            ),
            (
                "cellgame_lobbies_created_total",
                "Lobbies created",
                self.lobbies_created_total.load(Ordering::Relaxed),
            ),
            (
                "cellgame_lobbies_closed_total",
                "Lobbies closed before starting",
                self.lobbies_closed_total.load(Ordering::Relaxed),
            ),
            (
                "cellgame_lobby_joins_total",
                "Successful lobby joins",
                self.lobby_joins_total.load(Ordering::Relaxed),
            ),
            (
                "cellgame_lobby_starts_total",
                "Lobbies that started a room",
                self.lobby_starts_total.load(Ordering::Relaxed),
            ),
        ];
        for (name, help, value) in counters {
            let _ = writeln!(output, "# HELP {name} {help}");
            let _ = writeln!(output, "# TYPE {name} counter");
            let _ = writeln!(output, "{name} {value}");
        }
        output
    }
}
