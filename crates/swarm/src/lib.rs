//! Headless protocol clients, scenario drivers, and load reports.

use std::collections::{BTreeMap, VecDeque};
use std::error::Error;
use std::fmt;
use std::str::FromStr;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use protocol::{
    BinaryCodec, CONTENT_VERSION, ClientCodec, ClientMessage, CodecId, Color, GameKind,
    GunRequest, JoinRequest, JsonCodec, PROTOCOL_VERSION, RoomId, ServerMessage, Vec2,
};
use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// One swarm scenario.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ScenarioKind {
    /// A short join-and-play check.
    Smoke,
    /// Add clients gradually over a ramp window.
    Ramp,
    /// Keep a fixed client count running.
    Steady,
    /// Connect all clients at once.
    Burst,
    /// Steady load that reports room distribution.
    MultiRoom,
}

impl ScenarioKind {
    /// All scenario names.
    pub const ALL: [Self; 5] = [
        Self::Smoke,
        Self::Ramp,
        Self::Steady,
        Self::Burst,
        Self::MultiRoom,
    ];

    /// Stable report name.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Smoke => "smoke",
            Self::Ramp => "ramp",
            Self::Steady => "steady",
            Self::Burst => "burst",
            Self::MultiRoom => "multi_room",
        }
    }
}

impl fmt::Display for ScenarioKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.label())
    }
}

impl FromStr for ScenarioKind {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "smoke" => Ok(Self::Smoke),
            "ramp" => Ok(Self::Ramp),
            "steady" => Ok(Self::Steady),
            "burst" => Ok(Self::Burst),
            "multi-room" | "multi_room" | "multiroom" | "multi" => Ok(Self::MultiRoom),
            other => Err(format!(
                "unknown scenario {other:?}; expected smoke, ramp, steady, burst, or multi-room"
            )),
        }
    }
}

/// Synthetic movement used by swarm clients.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum MovementPattern {
    /// Move around a circle.
    Orbit,
    /// Change direction on a fixed cadence.
    Wander,
    /// Move steadily to the right.
    Straight,
}

impl FromStr for MovementPattern {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "orbit" | "circle" => Ok(Self::Orbit),
            "wander" | "random" => Ok(Self::Wander),
            "straight" | "line" => Ok(Self::Straight),
            other => Err(format!(
                "unknown movement pattern {other:?}; expected orbit, wander, or straight"
            )),
        }
    }
}

/// Optional client-side input latency.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct LatencyProfile {
    /// Base delay before each input is sent.
    pub input_delay: Duration,
    /// Maximum random extra delay per input.
    pub jitter: Duration,
}

/// Configuration for one swarm run.
#[derive(Debug, Clone)]
pub struct SwarmConfig {
    /// WebSocket endpoint.
    pub server_url: String,
    /// Scenario to run.
    pub scenario: ScenarioKind,
    /// Number of clients.
    pub clients: usize,
    /// Measurement window after each client joins.
    pub duration: Duration,
    /// Ramp window for [`ScenarioKind::Ramp`].
    pub ramp: Duration,
    /// Movement pattern.
    pub pattern: MovementPattern,
    /// Client-side input latency.
    pub latency: LatencyProfile,
    /// Timeout for opening the WebSocket.
    pub connect_timeout: Duration,
    /// Timeout for joining a room.
    pub join_timeout: Duration,
    /// Expected number of rooms, when the scenario requires it.
    pub expected_rooms: usize,
    /// Fetch the server's `/metrics` endpoint after the run.
    pub collect_server_metrics: bool,
    /// Game type to join.
    pub game: GameKind,
    /// Client codec.
    pub codec: CodecId,
}

impl Default for SwarmConfig {
    fn default() -> Self {
        Self {
            server_url: "ws://127.0.0.1:3000/ws".to_owned(),
            scenario: ScenarioKind::Smoke,
            clients: 4,
            duration: Duration::from_secs(3),
            ramp: Duration::from_secs(10),
            pattern: MovementPattern::Orbit,
            latency: LatencyProfile::default(),
            connect_timeout: Duration::from_secs(10),
            join_timeout: Duration::from_secs(15),
            expected_rooms: 0,
            collect_server_metrics: true,
            game: GameKind::Cell,
            codec: CodecId::Json,
        }
    }
}

/// Aggregated load report.
#[derive(Debug, Clone, Serialize)]
pub struct SwarmReport {
    /// Protocol version used by the clients.
    pub protocol_version: u16,
    /// Content version used by the clients.
    pub content_version: u16,
    /// Scenario name.
    pub scenario: String,
    /// WebSocket endpoint.
    pub server: String,
    /// Game type.
    pub game: String,
    /// Client codec.
    pub codec: String,
    /// Number of clients requested.
    pub clients: usize,
    /// Per-client measurement window.
    pub duration_seconds: f64,
    /// Ramp window.
    pub ramp_seconds: f64,
    /// Movement pattern name.
    pub movement_pattern: String,
    /// Client-side input latency.
    pub input_latency_ms: u64,
    /// Maximum client-side input jitter.
    pub input_jitter_ms: u64,
    /// Clients that opened a WebSocket.
    pub connected: usize,
    /// Clients that reached a room.
    pub joined: usize,
    /// Success ratio from attempted to joined.
    pub connection_success_ratio: f64,
    /// Join latency percentiles.
    pub join_latency_ms: Percentiles,
    /// Average snapshots per second.
    pub snapshot_frames_per_second: f64,
    /// Average snapshot bandwidth.
    pub snapshot_kib_per_second: f64,
    /// Average snapshot size.
    pub snapshot_bytes_average: f64,
    /// Ping round-trip percentiles.
    pub rtt_ms: Percentiles,
    /// Rooms reached by joined clients.
    pub rooms: Vec<RoomPopulation>,
    /// Expected room count, if configured.
    pub expected_rooms: usize,
    /// Whether the expected room count was met.
    pub expected_rooms_met: bool,
    /// Clients that disconnected or errored.
    pub disconnects: usize,
    /// Error message counts.
    pub errors: BTreeMap<String, u64>,
    /// Up to ten representative error messages.
    pub error_samples: Vec<String>,
    /// Wall-clock run time.
    pub wall_seconds: f64,
    /// Selected simple server metrics, when collected.
    pub server_metrics: Option<BTreeMap<String, f64>>,
}

/// One room and the number of swarm clients that joined it.
#[derive(Debug, Clone, Serialize)]
pub struct RoomPopulation {
    /// Room identity.
    pub room_id: u64,
    /// Joined clients.
    pub clients: usize,
}

/// Numeric percentiles.
#[derive(Debug, Default, Clone, Copy, Serialize)]
pub struct Percentiles {
    /// Median.
    pub p50: f64,
    /// 95th percentile.
    pub p95: f64,
    /// 99th percentile.
    pub p99: f64,
    /// Maximum.
    pub max: f64,
}

/// Swarm setup or execution failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwarmError(String);

impl SwarmError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for SwarmError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for SwarmError {}

struct ClientOutcome {
    connected: bool,
    room_id: Option<RoomId>,
    join_latency_ms: Option<f64>,
    snapshots: u64,
    snapshot_bytes: u64,
    measured_seconds: f64,
    rtts: Vec<f64>,
    errors: Vec<String>,
    disconnected: bool,
}

/// Runs a scenario and aggregates the clients' measurements.
pub async fn run(config: &SwarmConfig) -> Result<SwarmReport, SwarmError> {
    if config.clients == 0 {
        return Err(SwarmError::new("clients must be positive"));
    }
    let started = Instant::now();
    let mut tasks = Vec::with_capacity(config.clients);
    for index in 0..config.clients {
        let config = config.clone();
        tasks.push(tokio::spawn(async move {
            let delay = start_delay(&config, index);
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            run_client(&config, index).await
        }));
    }

    let mut outcomes = Vec::with_capacity(config.clients);
    for task in tasks {
        outcomes.push(
            task.await
                .map_err(|error| SwarmError::new(format!("client task failed: {error}")))?,
        );
    }

    let wall_seconds = started.elapsed().as_secs_f64();
    let server_metrics = if config.collect_server_metrics {
        fetch_server_metrics(&config.server_url).await
    } else {
        None
    };
    Ok(aggregate(config, outcomes, wall_seconds, server_metrics))
}

fn start_delay(config: &SwarmConfig, index: usize) -> Duration {
    if config.scenario != ScenarioKind::Ramp || config.clients <= 1 {
        return Duration::ZERO;
    }
    let fraction = index as f64 / (config.clients - 1) as f64;
    config.ramp.mul_f64(fraction)
}

async fn run_client(config: &SwarmConfig, index: usize) -> ClientOutcome {
    let mut outcome = ClientOutcome {
        connected: false,
        room_id: None,
        join_latency_ms: None,
        snapshots: 0,
        snapshot_bytes: 0,
        measured_seconds: 0.0,
        rtts: Vec::new(),
        errors: Vec::new(),
        disconnected: false,
    };

    let (ws, room_id, join_latency_ms) = match connect_and_join(config, index).await {
        Ok(value) => value,
        Err(error) => {
            outcome.errors.push(error);
            return outcome;
        }
    };
    outcome.connected = true;
    outcome.room_id = Some(room_id);
    outcome.join_latency_ms = Some(join_latency_ms);

    if let Err(error) = play(ws, config, index, &mut outcome).await {
        outcome.errors.push(error);
    }
    outcome
}

async fn connect_and_join(config: &SwarmConfig, index: usize) -> Result<(Ws, RoomId, f64), String> {
    let started = Instant::now();
    let (mut ws, _) =
        tokio::time::timeout(config.connect_timeout, connect_async(&config.server_url))
            .await
            .map_err(|_| "timed out opening WebSocket".to_owned())?
            .map_err(|error| format!("WebSocket connect failed: {error}"))?;

    send(
        &mut ws,
        &ClientMessage::Hello {
            protocol_version: PROTOCOL_VERSION,
            content_version: CONTENT_VERSION,
            codec: config.codec,
            name: format!("swarm-{index}"),
            color: Color::new(
                (37 + index * 53) as u8,
                (91 + index * 29) as u8,
                (173 + index * 17) as u8,
            ),
        },
        config.codec,
    )
    .await?;
    let join = match config.game {
        GameKind::Cell => ClientMessage::Join(JoinRequest::QuickJoin),
        _ => ClientMessage::Join(JoinRequest::QuickJoinGame { game: config.game }),
    };
    send(&mut ws, &join, config.codec).await?;

    let joined = async {
        loop {
            match next_server_message(&mut ws, config.codec).await? {
                ServerMessage::Welcome { room_id, .. } => return Ok(room_id),
                ServerMessage::Error { code, message } => {
                    return Err(format!("join failed: {code:?}: {message}"));
                }
                ServerMessage::RoomClosed { reason } => {
                    return Err(format!("room closed during join: {reason}"));
                }
                _ => {}
            }
        }
    };
    let room_id = tokio::time::timeout(config.join_timeout, joined)
        .await
        .map_err(|_| "timed out waiting for Welcome".to_owned())??;
    Ok((ws, room_id, started.elapsed().as_secs_f64() * 1_000.0))
}

async fn play(
    ws: Ws,
    config: &SwarmConfig,
    index: usize,
    outcome: &mut ClientOutcome,
) -> Result<(), String> {
    let (mut sink, mut stream) = ws.split();
    let mut input_timer = tokio::time::interval(Duration::from_millis(50));
    input_timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // The server's documented ping budget is one per second; ping every two
    // seconds so scheduler wobble cannot put two pings in one rate window.
    let mut ping_timer = tokio::time::interval(Duration::from_secs(2));
    ping_timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    let warmup_end = Instant::now() + Duration::from_millis(250);
    let measurement_end = Instant::now() + config.duration;
    let mut measuring_since = None;
    let mut pending_inputs: VecDeque<(Instant, ClientMessage)> = VecDeque::new();
    let mut sequence = 0_u32;
    let mut last_ping: Option<(u64, Instant)> = None;
    let mut last_received = Instant::now();
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64 ^ index as u64;
    let mut closed = false;

    loop {
        tokio::select! {
            _ = input_timer.tick() => {
                sequence = sequence.wrapping_add(1);
                let elapsed = measuring_since.map_or(0.0, |started: Instant| started.elapsed().as_secs_f64());
                let direction = direction(config.pattern, &mut seed, elapsed);
                let message = match config.game {
                    GameKind::Cell => ClientMessage::Input { seq: sequence, move_dir: direction },
                    GameKind::GunLvlUp => ClientMessage::Gun(GunRequest::Input {
                        seq: sequence,
                        move_dir: direction,
                        aim: direction.y.atan2(direction.x),
                        firing: true,
                    }),
                };
                let delay = input_delay(config.latency, &mut seed);
                if delay.is_zero() {
                    send_split(&mut sink, &message, config.codec).await?;
                } else {
                    pending_inputs.push_back((Instant::now() + delay, message));
                }
                send_due_inputs(&mut sink, &mut pending_inputs, config.codec).await?;
            }
            _ = ping_timer.tick() => {
                let client_time_ms = (index as u64)
                    .wrapping_mul(1_000_000)
                    .wrapping_add(Instant::now().elapsed().as_millis() as u64);
                last_ping = Some((client_time_ms, Instant::now()));
                send_split(
                    &mut sink,
                    &ClientMessage::Ping { client_time_ms },
                    config.codec,
                )
                .await?;
            }
            frame = stream.next() => {
                let Some(frame) = frame else {
                    outcome.disconnected = true;
                    break;
                };
                match frame {
                    Ok(Message::Text(text)) => {
                        last_received = Instant::now();
                        let decoded = decode_server_message(config.codec, FrameKind::Text, text.as_bytes());
                        handle_decoded(decoded, config, &mut sink, outcome, &mut measuring_since, &mut last_ping, &mut closed, text.len()).await?;
                        if closed { break; }
                    }
                    Ok(Message::Binary(bytes)) => {
                        last_received = Instant::now();
                        let decoded = decode_server_message(config.codec, FrameKind::Binary, &bytes);
                        handle_decoded(decoded, config, &mut sink, outcome, &mut measuring_since, &mut last_ping, &mut closed, bytes.len()).await?;
                        if closed { break; }
                    }
                    Ok(Message::Close(_)) => {
                        outcome.disconnected = true;
                        closed = true;
                        break;
                    }
                    Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_)) => {}
                    Err(error) => {
                        outcome.errors.push(format!("WebSocket error: {error}"));
                        outcome.disconnected = true;
                        closed = true;
                        break;
                    }
                }
            }
        }

        let now = Instant::now();
        if measuring_since.is_none() && now >= warmup_end {
            measuring_since = Some(now);
        }
        if now >= measurement_end {
            break;
        }
        if now.duration_since(last_received) > Duration::from_secs(5) {
            outcome
                .errors
                .push("no server messages for five seconds".to_owned());
            outcome.disconnected = true;
            closed = true;
            break;
        }
    }

    if let Some(started) = measuring_since {
        outcome.measured_seconds = started.elapsed().as_secs_f64();
    } else {
        outcome.measured_seconds = config.duration.as_secs_f64().max(0.001);
    }
    if !closed {
        let _ = send_split(&mut sink, &ClientMessage::Leave, config.codec).await;
        let _ = sink.close().await;
    }
    Ok(())
}

fn input_delay(latency: LatencyProfile, seed: &mut u64) -> Duration {
    let jitter_ms = if latency.jitter.is_zero() {
        0
    } else {
        let max = latency.jitter.as_millis() as u64;
        (unit_f64(seed) * (max + 1) as f64) as u64
    };
    latency
        .input_delay
        .saturating_add(Duration::from_millis(jitter_ms))
}

async fn send_due_inputs(
    sink: &mut futures_util::stream::SplitSink<Ws, Message>,
    pending: &mut VecDeque<(Instant, ClientMessage)>,
    codec: CodecId,
) -> Result<(), String> {
    let now = Instant::now();
    while pending.front().is_some_and(|(due, _)| *due <= now) {
        let Some((_, message)) = pending.pop_front() else {
            break;
        };
        send_split(sink, &message, codec).await?;
    }
    Ok(())
}

fn direction(pattern: MovementPattern, seed: &mut u64, elapsed: f64) -> Vec2 {
    match pattern {
        MovementPattern::Orbit => {
            let angle = elapsed * 0.8;
            Vec2::new(angle.cos() as f32, angle.sin() as f32)
        }
        MovementPattern::Wander => {
            let block = (elapsed * 2.0) as u64;
            let mut mixed = *seed ^ block.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            let angle = unit_f64(&mut mixed) * std::f64::consts::TAU;
            Vec2::new(angle.cos() as f32, angle.sin() as f32)
        }
        MovementPattern::Straight => Vec2::new(1.0, 0.0),
    }
}

use protocol::FrameKind;

fn encode_frame(message: &ClientMessage, codec: CodecId) -> Result<Message, String> {
    match codec {
        CodecId::Json => {
            let bytes = JsonCodec
                .encode(message)
                .map_err(|error| format!("encode failed: {error}"))?;
            let text = String::from_utf8(bytes).map_err(|error| format!("invalid UTF-8: {error}"))?;
            Ok(Message::Text(text.into()))
        }
        CodecId::Postcard => {
            let bytes = BinaryCodec
                .encode(message)
                .map_err(|error| format!("encode failed: {error}"))?;
            Ok(Message::Binary(bytes.into()))
        }
    }
}

fn decode_server_message(
    codec: CodecId,
    frame: FrameKind,
    bytes: &[u8],
) -> Result<ServerMessage, String> {
    let result = match codec {
        CodecId::Json => {
            if frame != FrameKind::Text {
                return Err("server sent a binary frame for JSON codec".to_owned());
            }
            JsonCodec.decode(bytes)
        }
        CodecId::Postcard => {
            if frame != FrameKind::Binary {
                return Err("server sent a text frame for binary codec".to_owned());
            }
            BinaryCodec.decode(bytes)
        }
    };
    result.map_err(|error| format!("protocol decode error: {error}"))
}

#[allow(clippy::too_many_arguments)]
async fn handle_decoded(
    decoded: Result<ServerMessage, String>,
    config: &SwarmConfig,
    sink: &mut futures_util::stream::SplitSink<Ws, Message>,
    outcome: &mut ClientOutcome,
    measuring_since: &mut Option<Instant>,
    last_ping: &mut Option<(u64, Instant)>,
    closed: &mut bool,
    frame_len: usize,
) -> Result<(), String> {
    match decoded {
        Ok(ServerMessage::Snapshot { .. }) | Ok(ServerMessage::GunSnapshot { .. }) => {
            if measuring_since.is_some() {
                outcome.snapshots += 1;
                outcome.snapshot_bytes += frame_len as u64;
            }
        }
        Ok(ServerMessage::GunWorldInit { .. }) | Ok(ServerMessage::GunLeaderboard { .. }) => {
            // Non-snapshot gun frames keep the client active but are not counted as snapshot rate.
        }
        Ok(ServerMessage::Pong { client_time_ms, .. }) => {
            if let Some((sent_ms, sent_at)) = *last_ping {
                if sent_ms == client_time_ms {
                    outcome.rtts.push(sent_at.elapsed().as_secs_f64() * 1_000.0);
                    *last_ping = None;
                }
            }
        }
        Ok(ServerMessage::GunDied { .. }) => {
            if config.game == GameKind::GunLvlUp {
                let _ = send_split(sink, &ClientMessage::Gun(GunRequest::Respawn), config.codec).await;
            }
        }
        Ok(ServerMessage::Error { code, message }) => {
            outcome.errors.push(format!("{code:?}: {message}"));
        }
        Ok(ServerMessage::RoomClosed { reason }) => {
            outcome.errors.push(format!("room closed: {reason}"));
            outcome.disconnected = true;
            *closed = true;
        }
        Ok(_) => {}
        Err(error) => {
            outcome.errors.push(error);
        }
    }
    Ok(())
}

fn unit_f64(seed: &mut u64) -> f64 {
    *seed = seed
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    ((*seed >> 11) as f64) / ((1_u64 << 53) as f64)
}

async fn send(ws: &mut Ws, message: &ClientMessage, codec: CodecId) -> Result<(), String> {
    let frame = encode_frame(message, codec)?;
    ws.send(frame)
        .await
        .map_err(|error| format!("WebSocket send failed: {error}"))
}

async fn send_split(
    sink: &mut futures_util::stream::SplitSink<Ws, Message>,
    message: &ClientMessage,
    codec: CodecId,
) -> Result<(), String> {
    let frame = encode_frame(message, codec)?;
    sink.send(frame)
        .await
        .map_err(|error| format!("WebSocket send failed: {error}"))
}

async fn next_server_message(ws: &mut Ws, codec: CodecId) -> Result<ServerMessage, String> {
    loop {
        let frame = ws
            .next()
            .await
            .ok_or_else(|| "connection closed".to_owned())?
            .map_err(|error| format!("WebSocket receive failed: {error}"))?;
        match frame {
            Message::Text(text) => {
                return decode_server_message(codec, FrameKind::Text, text.as_bytes());
            }
            Message::Binary(bytes) => {
                return decode_server_message(codec, FrameKind::Binary, &bytes);
            }
            Message::Close(frame) => return Err(format!("server closed: {frame:?}")),
            Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
        }
    }
}

fn aggregate(
    config: &SwarmConfig,
    outcomes: Vec<ClientOutcome>,
    wall_seconds: f64,
    server_metrics: Option<BTreeMap<String, f64>>,
) -> SwarmReport {
    let attempted = config.clients;
    let connected = outcomes.iter().filter(|outcome| outcome.connected).count();
    let joined_outcomes: Vec<&ClientOutcome> = outcomes
        .iter()
        .filter(|outcome| outcome.room_id.is_some())
        .collect();
    let joined = joined_outcomes.len();

    let mut join_latencies = joined_outcomes
        .iter()
        .filter_map(|outcome| outcome.join_latency_ms)
        .collect::<Vec<_>>();
    sort(&mut join_latencies);

    let mut rtts = outcomes
        .iter()
        .flat_map(|outcome| outcome.rtts.iter().copied())
        .collect::<Vec<_>>();
    sort(&mut rtts);

    let total_snapshots = joined_outcomes
        .iter()
        .map(|outcome| outcome.snapshots)
        .sum::<u64>();
    let total_bytes = joined_outcomes
        .iter()
        .map(|outcome| outcome.snapshot_bytes)
        .sum::<u64>();
    let total_seconds = joined_outcomes
        .iter()
        .map(|outcome| outcome.measured_seconds.max(0.001))
        .sum::<f64>()
        .max(0.001);

    let mut rooms = BTreeMap::<RoomId, usize>::new();
    for outcome in &joined_outcomes {
        if let Some(room_id) = outcome.room_id {
            *rooms.entry(room_id).or_default() += 1;
        }
    }
    let rooms = rooms
        .into_iter()
        .map(|(room_id, clients)| RoomPopulation {
            room_id: room_id.0,
            clients,
        })
        .collect::<Vec<_>>();

    let mut error_counts = BTreeMap::<String, u64>::new();
    let mut error_samples = Vec::new();
    let mut disconnects = 0;
    for outcome in &outcomes {
        if outcome.disconnected {
            disconnects += 1;
        }
        for error in &outcome.errors {
            *error_counts.entry(error.clone()).or_default() += 1;
            if error_samples.len() < 10 && !error_samples.contains(error) {
                error_samples.push(error.clone());
            }
        }
    }

    SwarmReport {
        protocol_version: PROTOCOL_VERSION,
        content_version: CONTENT_VERSION,
        scenario: config.scenario.label().to_owned(),
        server: config.server_url.clone(),
        game: config.game.label().to_ascii_lowercase(),
        codec: match config.codec {
            CodecId::Json => "json".to_owned(),
            CodecId::Postcard => "binary".to_owned(),
        },
        clients: attempted,
        duration_seconds: config.duration.as_secs_f64(),
        ramp_seconds: config.ramp.as_secs_f64(),
        movement_pattern: format!("{:?}", config.pattern).to_ascii_lowercase(),
        input_latency_ms: config.latency.input_delay.as_millis() as u64,
        input_jitter_ms: config.latency.jitter.as_millis() as u64,
        connected,
        joined,
        connection_success_ratio: ratio(joined as f64, attempted as f64),
        join_latency_ms: percentiles(&join_latencies),
        snapshot_frames_per_second: ratio(total_snapshots as f64, total_seconds),
        snapshot_kib_per_second: ratio(total_bytes as f64 / 1024.0, total_seconds),
        snapshot_bytes_average: ratio(total_bytes as f64, total_snapshots as f64),
        rtt_ms: percentiles(&rtts),
        rooms,
        expected_rooms: config.expected_rooms,
        expected_rooms_met: config.expected_rooms == 0 || joined == 0 || {
            let actual = outcomes
                .iter()
                .filter_map(|outcome| outcome.room_id)
                .collect::<std::collections::BTreeSet<_>>()
                .len();
            actual >= config.expected_rooms
        },
        disconnects,
        errors: error_counts,
        error_samples,
        wall_seconds,
        server_metrics,
    }
}

fn sort(values: &mut [f64]) {
    values.sort_by(f64::total_cmp);
}

fn percentiles(values: &[f64]) -> Percentiles {
    Percentiles {
        p50: round2(percentile(values, 0.50)),
        p95: round2(percentile(values, 0.95)),
        p99: round2(percentile(values, 0.99)),
        max: round2(values.last().copied().unwrap_or(0.0)),
    }
}

fn percentile(values: &[f64], fraction: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let index = ((values.len() - 1) as f64 * fraction).round() as usize;
    values[index.min(values.len() - 1)]
}

fn ratio(numerator: f64, denominator: f64) -> f64 {
    if denominator <= 0.0 {
        0.0
    } else {
        numerator / denominator
    }
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// Fetches simple numeric values from the server's Prometheus endpoint.
pub async fn collect_server_metrics(ws_url: &str) -> Option<BTreeMap<String, f64>> {
    fetch_server_metrics(ws_url).await
}

async fn fetch_server_metrics(ws_url: &str) -> Option<BTreeMap<String, f64>> {
    let (host, port) = metrics_endpoint(ws_url)?;
    let mut stream = tokio::time::timeout(
        Duration::from_secs(2),
        TcpStream::connect((host.as_str(), port)),
    )
    .await
    .ok()?
    .ok()?;
    let request = format!("GET /metrics HTTP/1.0\r\nHost: {host}:{port}\r\n\r\n");
    stream.write_all(request.as_bytes()).await.ok()?;
    let mut response = String::new();
    tokio::time::timeout(Duration::from_secs(2), stream.read_to_string(&mut response))
        .await
        .ok()?
        .ok()?;
    let body = response.split_once("\r\n\r\n")?.1;
    let mut metrics = BTreeMap::new();
    for line in body.lines() {
        if line.starts_with('#') || line.trim().is_empty() || line.contains('{') {
            continue;
        }
        let Some((name, value)) = line.split_once(' ') else {
            continue;
        };
        if let Ok(value) = value.parse::<f64>() {
            metrics.insert(name.to_owned(), value);
        }
    }
    Some(metrics)
}

fn metrics_endpoint(ws_url: &str) -> Option<(String, u16)> {
    let rest = ws_url
        .strip_prefix("ws://")
        .or_else(|| ws_url.strip_prefix("http://"))?;
    let authority = rest.split('/').next()?;
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host.to_owned(), port.parse().ok()?),
        None => (authority.to_owned(), 80),
    };
    Some((host, port))
}

#[cfg(test)]
mod tests {
    use super::{
        LatencyProfile, MovementPattern, ScenarioKind, SwarmConfig, direction, input_delay,
        percentiles,
    };
    use std::time::Duration;

    #[test]
    fn scenario_names_parse() {
        assert_eq!("multi-room".parse(), Ok(ScenarioKind::MultiRoom));
        assert_eq!("RAMp".parse(), Ok(ScenarioKind::Ramp));
        assert!("unknown".parse::<ScenarioKind>().is_err());
        assert_eq!("wander".parse(), Ok(MovementPattern::Wander));
    }

    #[test]
    fn percentiles_use_sorted_values() {
        let result = percentiles(&[1.0, 2.0, 3.0, 4.0]);
        assert_eq!(result.p50, 3.0);
        assert_eq!(result.p95, 4.0);
        assert_eq!(result.max, 4.0);
    }

    #[test]
    fn ramp_start_delays_span_the_window() {
        let config = SwarmConfig {
            scenario: ScenarioKind::Ramp,
            clients: 3,
            ramp: Duration::from_secs(10),
            ..SwarmConfig::default()
        };
        assert_eq!(super::start_delay(&config, 0), Duration::ZERO);
        assert_eq!(super::start_delay(&config, 1), Duration::from_secs(5));
        assert_eq!(super::start_delay(&config, 2), Duration::from_secs(10));
    }

    #[test]
    fn latency_jitter_is_bounded_and_deterministic() {
        let profile = LatencyProfile {
            input_delay: Duration::from_millis(50),
            jitter: Duration::from_millis(20),
        };
        let mut first_seed = 7;
        let mut second_seed = 7;
        for _ in 0..16 {
            let first = input_delay(profile, &mut first_seed);
            let second = input_delay(profile, &mut second_seed);
            assert_eq!(first, second);
            assert!(first >= Duration::from_millis(50));
            assert!(first <= Duration::from_millis(70));
        }
    }

    #[test]
    fn movement_patterns_stay_normalized() {
        let mut seed = 1;
        for pattern in [
            MovementPattern::Orbit,
            MovementPattern::Wander,
            MovementPattern::Straight,
        ] {
            let direction = direction(pattern, &mut seed, 1.25);
            assert!((direction.length() - 1.0).abs() < 0.001);
        }
    }
}
