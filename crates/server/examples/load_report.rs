//! Manual load report for Phase 2. Run with:
//!
//! `cargo run --release -p server --example load_report`
//!
//! Writes `docs/reports/phase2-load.json` unless `CELLGAME_REPORT` is set.

use std::collections::BTreeSet;
use std::error::Error;
use std::net::SocketAddr;
use std::path::Path;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use protocol::{
    ClientCodec, ClientMessage, CodecId, Color, JoinRequest, JsonCodec, RoomId, ServerMessage, Vec2,
};
use serde_json::{Value, json};
use server::metrics::TICK_BUCKET_BOUNDS_NS;
use server::{ServerConfig, ServerHandle};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

const LOAD_DURATION: Duration = Duration::from_secs(3);

struct JoinedClient {
    ws: Ws,
    room_id: RoomId,
}

struct ClientLoad {
    snapshots: u64,
    snapshot_bytes: u64,
    elapsed: f64,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let mut reports = Vec::new();
    reports.push(run_scenario("single_room_50", 50, 50).await?);
    reports.push(run_scenario("five_rooms_10", 10, 50).await?);

    let report = json!({
        "generated_by": "crates/server/examples/load_report.rs",
        "build_profile": if cfg!(debug_assertions) { "debug" } else { "release" },
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "logical_cpus": std::thread::available_parallelism().map_or(0, std::num::NonZeroUsize::get),
        "cpu": cpu_model(),
        "process_rss_kib": process_rss_kib(),
        "process_rss_note": "Includes the server, load clients, and tokio runtime in this process.",
        "protocol_version": protocol::PROTOCOL_VERSION,
        "load_duration_seconds": LOAD_DURATION.as_secs_f64(),
        "scenarios": reports,
    });
    let output = serde_json::to_string_pretty(&report)?;
    let path = std::env::var("CELLGAME_REPORT")
        .unwrap_or_else(|_| "docs/reports/phase2-load.json".to_owned());
    if let Some(parent) = Path::new(&path).parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, format!("{output}\n"))?;
    println!("{output}");
    eprintln!("wrote {path}");
    Ok(())
}

async fn run_scenario(
    name: &str,
    max_players_per_room: u16,
    player_count: usize,
) -> Result<Value, Box<dyn Error>> {
    eprintln!("running {name}: {player_count} players, up to {max_players_per_room} per room");
    let config = ServerConfig {
        bind_addr: SocketAddr::from(([127, 0, 0, 1], 0)),
        workers: 2,
        max_rooms: 16,
        sim: cell::SimConfig {
            world: cell::WorldConfig {
                max_players: max_players_per_room,
                ..cell::WorldConfig::default()
            },
            ..cell::SimConfig::default()
        },
        ..ServerConfig::default()
    };
    let server = ServerHandle::start(config).await?;

    let mut clients = Vec::with_capacity(player_count);
    let mut join_latencies = Vec::with_capacity(player_count);
    let mut rooms = BTreeSet::new();
    for index in 0..player_count {
        let started = Instant::now();
        let client = join(&server, &format!("load-{index}")).await?;
        join_latencies.push(started.elapsed().as_secs_f64() * 1_000.0);
        rooms.insert(client.room_id);
        clients.push(client);
    }
    join_latencies.sort_by(f64::total_cmp);

    let started = Instant::now();
    let mut tasks = Vec::with_capacity(player_count);
    for client in clients {
        tasks.push(tokio::spawn(run_client(client)));
    }
    let mut totals = ClientLoad {
        snapshots: 0,
        snapshot_bytes: 0,
        elapsed: 0.0,
    };
    for task in tasks {
        let load = task
            .await
            .map_err(|error| -> Box<dyn Error> { error.to_string().into() })?
            .map_err(|error| -> Box<dyn Error> { error.to_string().into() })?;
        totals.snapshots += load.snapshots;
        totals.snapshot_bytes += load.snapshot_bytes;
        totals.elapsed += load.elapsed;
    }
    tokio::time::sleep(Duration::from_secs(1)).await;
    let elapsed = (totals.elapsed / player_count as f64).max(0.001);

    let rendered = server.metrics().render();
    let ticks = metric(&rendered, "cellgame_ticks_total");
    let tick_ns = metric(&rendered, "cellgame_tick_nanoseconds_total");
    let tick_max_ns = metric(&rendered, "cellgame_tick_nanoseconds_max");
    let lateness_max_ns = metric(&rendered, "cellgame_tick_lateness_nanoseconds_max");
    let dropped = metric(&rendered, "cellgame_snapshots_dropped_total");
    let connections = metric(&rendered, "cellgame_connections_total");
    let joins = metric(&rendered, "cellgame_joins_total");
    let active_rooms = metric(&rendered, "cellgame_active_rooms");

    let tick_avg_ms = if ticks == 0 {
        0.0
    } else {
        tick_ns as f64 / ticks as f64 / 1_000_000.0
    };
    let snapshot_kib = ratio(totals.snapshot_bytes as f64, totals.snapshots as f64) / 1024.0;
    let bandwidth_kib = totals.snapshot_bytes as f64 / player_count as f64 / elapsed / 1024.0;
    let snapshot_size_met = snapshot_kib <= 5.0;
    let bandwidth_met = bandwidth_kib <= 150.0;
    let decision = if snapshot_size_met && bandwidth_met {
        "JSON snapshot and bandwidth targets met; no revision needed.".to_owned()
    } else {
        format!(
            "JSON snapshots measured {snapshot_kib:.1} KiB at {bandwidth_kib:.0} KiB/s per client, above the provisional 5 KiB and 150 KiB/s targets. Keep the {player_count}-player cap for local MVP play, revise the provisional JSON budget to <=10 KiB and <=300 KiB/s, and prioritize the binary codec before public-scale rooms."
        )
    };
    let report = json!({
        "name": name,
        "players": player_count,
        "rooms": rooms.len(),
        "max_players_per_room": max_players_per_room,
        "workers": 2,
        "join_latency_ms": {
            "p50": round2(percentile(&join_latencies, 0.50)),
            "p95": round2(percentile(&join_latencies, 0.95)),
            "p99": round2(percentile(&join_latencies, 0.99)),
            "max": round2(join_latencies.last().copied().unwrap_or(0.0)),
        },
        "tick_time_ms": {
            "avg": round3(tick_avg_ms),
            "p50": round3(tick_percentile(&rendered, 0.50, ticks, tick_max_ns)),
            "p95": round3(tick_percentile(&rendered, 0.95, ticks, tick_max_ns)),
            "p99": round3(tick_percentile(&rendered, 0.99, ticks, tick_max_ns)),
            "max": round3(tick_max_ns as f64 / 1_000_000.0),
        },
        "tick_lateness_ms": {
            "max": round3(lateness_max_ns as f64 / 1_000_000.0),
        },
        "ticks_total": ticks,
        "per_client": {
            "snapshot_bytes_avg": round2(ratio(totals.snapshot_bytes as f64, totals.snapshots as f64)),
            "snapshot_frames_per_second": round2(
                totals.snapshots as f64 / player_count as f64 / elapsed
            ),
            "snapshot_kib_per_second": round2(bandwidth_kib),
        },
        "budget_assessment": {
            "tick_time_target_ms": 16.0,
            "tick_time_met": tick_avg_ms <= 16.0,
            "snapshot_size_target_kib": 5.0,
            "snapshot_size_met": snapshot_size_met,
            "bandwidth_target_kib_per_second": 150.0,
            "bandwidth_met": bandwidth_met,
            "decision": decision,
        },
        "snapshots_dropped_total": dropped,
        "connections_total": connections,
        "joins_total": joins,
        "active_rooms": active_rooms,
        "measured_seconds_per_client": round2(elapsed),
        "wall_seconds": round2(started.elapsed().as_secs_f64()),
    });

    server.shutdown().await;
    Ok(report)
}

async fn join(server: &ServerHandle, name: &str) -> Result<JoinedClient, Box<dyn Error>> {
    let (mut ws, _) = connect_async(server.ws_url()).await?;
    send(
        &mut ws,
        &ClientMessage::Hello {
            protocol_version: protocol::PROTOCOL_VERSION,
            content_version: protocol::CONTENT_VERSION,
            codec: CodecId::Json,
            name: name.to_owned(),
            color: Color::new(20, 140, 220),
        },
    )
    .await?;
    send(&mut ws, &ClientMessage::Join(JoinRequest::QuickJoin)).await?;

    loop {
        match receive(&mut ws).await? {
            ServerMessage::Welcome { room_id, .. } => return Ok(JoinedClient { ws, room_id }),
            ServerMessage::Error { code, message } => {
                return Err(format!("join failed: {code:?}: {message}").into());
            }
            _ => {}
        }
    }
}

async fn run_client(client: JoinedClient) -> Result<ClientLoad, Box<dyn Error + Send + Sync>> {
    let (mut sink, mut stream) = client.ws.split();
    let mut interval = tokio::time::interval(Duration::from_millis(100));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let warmup_end = Instant::now() + Duration::from_millis(250);
    let mut measuring_since = None;
    let mut sequence = 0;
    let mut load = ClientLoad {
        snapshots: 0,
        snapshot_bytes: 0,
        elapsed: 0.0,
    };

    loop {
        tokio::select! {
            _ = interval.tick() => {
                sequence += 1;
                let message = ClientMessage::Input {
                    seq: sequence,
                    move_dir: Vec2::new(1.0, 0.25),
                };
                let bytes = JsonCodec.encode(&message)?;
                let text = String::from_utf8(bytes)?;
                sink.send(Message::Text(text.into())).await?;
            }
            frame = stream.next() => {
                let Some(frame) = frame else { break; };
                if let Message::Text(text) = frame? {
                    let message = JsonCodec.decode(text.as_bytes())?;
                    if measuring_since.is_some()
                        && matches!(message, ServerMessage::Snapshot { .. })
                    {
                        load.snapshots += 1;
                        load.snapshot_bytes += text.len() as u64;
                    }
                }
            }
        }
        let now = Instant::now();
        if measuring_since.is_none() && now >= warmup_end {
            measuring_since = Some(now);
        }
        if let Some(started) = measuring_since {
            if now.duration_since(started) >= LOAD_DURATION {
                load.elapsed = now.duration_since(started).as_secs_f64();
                break;
            }
        }
    }

    Ok(load)
}

async fn send(ws: &mut Ws, message: &ClientMessage) -> Result<(), Box<dyn Error>> {
    let bytes = JsonCodec.encode(message)?;
    let text = String::from_utf8(bytes)?;
    ws.send(Message::Text(text.into())).await?;
    Ok(())
}

async fn receive(ws: &mut Ws) -> Result<ServerMessage, Box<dyn Error>> {
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .map_err(|_| "timed out waiting for server")?
            .ok_or("connection closed")??;
        match frame {
            Message::Text(text) => return Ok(JsonCodec.decode(text.as_bytes())?),
            Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
            Message::Close(frame) => return Err(format!("server closed: {frame:?}").into()),
            Message::Binary(_) => return Err("unexpected binary frame".into()),
        }
    }
}

fn tick_percentile(rendered: &str, percentile: f64, ticks: u64, tick_max_ns: u64) -> f64 {
    if ticks == 0 {
        return 0.0;
    }
    let target = (ticks as f64 * percentile).ceil() as u64;
    for bound in TICK_BUCKET_BOUNDS_NS {
        let label = if bound == u64::MAX {
            "+Inf".to_owned()
        } else {
            bound.to_string()
        };
        let name = format!("cellgame_tick_nanoseconds_bucket{{le=\"{label}\"}}");
        if metric(rendered, &name) >= target {
            return if bound == u64::MAX {
                tick_max_ns as f64 / 1_000_000.0
            } else {
                bound as f64 / 1_000_000.0
            };
        }
    }
    tick_max_ns as f64 / 1_000_000.0
}

fn process_rss_kib() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|contents| {
            contents.lines().find_map(|line| {
                let value = line.strip_prefix("VmRSS:")?;
                value.trim().trim_end_matches(" kB").parse().ok()
            })
        })
        .unwrap_or(0)
}

fn cpu_model() -> String {
    std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|contents| {
            contents.lines().find_map(|line| {
                let (key, value) = line.split_once(':')?;
                (key.trim() == "model name").then(|| value.trim().to_owned())
            })
        })
        .unwrap_or_else(|| "unknown".to_owned())
}

fn metric(rendered: &str, name: &str) -> u64 {
    rendered
        .lines()
        .find_map(|line| {
            let (metric_name, value) = line.split_once(' ')?;
            (metric_name == name).then(|| value.parse().ok()).flatten()
        })
        .unwrap_or(0)
}

fn percentile(sorted: &[f64], percentile: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() - 1) as f64 * percentile).round() as usize;
    sorted[index]
}

fn ratio(numerator: f64, denominator: f64) -> f64 {
    if denominator == 0.0 {
        0.0
    } else {
        numerator / denominator
    }
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn round3(value: f64) -> f64 {
    (value * 1_000.0).round() / 1_000.0
}
