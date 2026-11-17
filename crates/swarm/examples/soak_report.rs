//! Runs a sustained soak against an in-process server and samples resources.

use std::error::Error;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::json;
use server::{ServerConfig, ServerHandle};
use swarm::{
    LatencyProfile, MovementPattern, ScenarioKind, SwarmConfig, collect_server_metrics, run,
};

const CLIENTS: usize = 50;
const DEFAULT_SECONDS: u64 = 1_800;
const SAMPLE_INTERVAL: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Serialize)]
struct ResourceSample {
    elapsed_seconds: f64,
    rss_kib: Option<u64>,
    active_rooms: Option<f64>,
    active_connections: Option<f64>,
    active_bots: Option<f64>,
    outbound_queue_depth: Option<f64>,
    tick_latency_max_ms: Option<f64>,
    tick_duration_max_ms: Option<f64>,
    snapshots_dropped_total: Option<f64>,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let seconds = std::env::var("CELLGAME_SOAK_SECONDS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(DEFAULT_SECONDS)
        .max(10);
    let report_path = std::env::var("CELLGAME_REPORT")
        .unwrap_or_else(|_| "docs/reports/phase6-soak.json".to_owned());

    let mut server_config = ServerConfig::for_tests();
    server_config.sim.world.max_players = CLIENTS as u16;
    server_config.sim.world.food_target = 200;
    server_config.max_rooms = 2;
    server_config.bot_fill_target = 0;
    server_config.idle_timeout = Duration::from_secs(120);
    server_config.keyframe_interval = Duration::from_secs(5);
    let server = ServerHandle::start(server_config).await?;
    let server_url = server.ws_url();
    let config = SwarmConfig {
        server_url: server_url.clone(),
        scenario: ScenarioKind::Steady,
        clients: CLIENTS,
        duration: Duration::from_secs(seconds),
        ramp: Duration::ZERO,
        pattern: MovementPattern::Orbit,
        latency: LatencyProfile {
            input_delay: Duration::from_millis(25),
            jitter: Duration::from_millis(15),
        },
        expected_rooms: 1,
        ..SwarmConfig::default()
    };

    let started = Instant::now();
    let mut task = tokio::spawn(async move { run(&config).await });
    let mut sampler = tokio::time::interval(SAMPLE_INTERVAL);
    sampler.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut samples = Vec::new();

    let report = loop {
        tokio::select! {
            result = &mut task => break result??,
            _ = sampler.tick() => {
                samples.push(sample(started.elapsed(), &server_url).await);
            }
        }
    };
    samples.push(sample(started.elapsed(), &server_url).await);
    server.shutdown().await;

    let rss = samples
        .iter()
        .filter_map(|sample| sample.rss_kib)
        .collect::<Vec<_>>();
    let rss_first = rss.first().copied().unwrap_or(0);
    let rss_last = rss.last().copied().unwrap_or(0);
    let rss_peak = rss.iter().copied().max().unwrap_or(0);
    let rss_growth_kib = rss_last.saturating_sub(rss_first);
    let queue_peak = samples
        .iter()
        .filter_map(|sample| sample.outbound_queue_depth)
        .fold(0.0_f64, f64::max);
    let tick_late_peak = samples
        .iter()
        .filter_map(|sample| sample.tick_latency_max_ms)
        .fold(0.0_f64, f64::max);
    let tick_duration_peak = samples
        .iter()
        .filter_map(|sample| sample.tick_duration_max_ms)
        .fold(0.0_f64, f64::max);
    let dropped = report
        .server_metrics
        .as_ref()
        .and_then(|metrics| metrics.get("cellgame_snapshots_dropped_total"))
        .copied()
        .unwrap_or(0.0);
    let summary = json!({
        "seconds": seconds,
        "rss_first_kib": rss_first,
        "rss_last_kib": rss_last,
        "rss_peak_kib": rss_peak,
        "rss_growth_kib": rss_growth_kib,
        "outbound_queue_peak": queue_peak,
        "tick_lateness_peak_ms": tick_late_peak,
        "tick_duration_peak_ms": tick_duration_peak,
        "snapshots_dropped_total": dropped,
    });
    let document = json!({
        "generated_by": "crates/swarm/examples/soak_report.rs",
        "summary": summary,
        "scenario": report,
        "samples": samples,
    });
    if let Some(parent) = std::path::Path::new(&report_path).parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(
        &report_path,
        format!("{}\n", serde_json::to_string_pretty(&document)?),
    )?;
    eprintln!(
        "soak {}s: joined={}/{}, rooms={}, rss={}->{}KiB peak={}KiB, queue_peak={}, tick_late_peak={:.1}ms, dropped={}",
        seconds,
        report.joined,
        report.clients,
        report.rooms.len(),
        rss_first,
        rss_last,
        rss_peak,
        queue_peak,
        tick_late_peak,
        dropped
    );
    eprintln!("wrote {report_path}");

    let stable = rss_growth_kib < 64 * 1024
        && report.joined == report.clients
        && report.disconnects == 0
        && report.errors.is_empty();
    if stable {
        Ok(())
    } else {
        Err(format!(
            "soak failed stability checks (growth={}KiB, joins={}/{}, disconnects={}, errors={})",
            rss_growth_kib,
            report.joined,
            report.clients,
            report.disconnects,
            report.errors.values().sum::<u64>()
        )
        .into())
    }
}

async fn sample(elapsed: Duration, server_url: &str) -> ResourceSample {
    let metrics = collect_server_metrics(server_url).await;
    ResourceSample {
        elapsed_seconds: (elapsed.as_secs_f64() * 10.0).round() / 10.0,
        rss_kib: process_rss_kib(),
        active_rooms: metric(&metrics, "cellgame_active_rooms"),
        active_connections: metric(&metrics, "cellgame_active_connections"),
        active_bots: metric(&metrics, "cellgame_active_bots"),
        outbound_queue_depth: metric(&metrics, "cellgame_outbound_queue_depth"),
        tick_latency_max_ms: metric(&metrics, "cellgame_tick_lateness_nanoseconds_max")
            .map(|value| value / 1_000_000.0),
        tick_duration_max_ms: metric(&metrics, "cellgame_tick_nanoseconds_max")
            .map(|value| value / 1_000_000.0),
        snapshots_dropped_total: metric(&metrics, "cellgame_snapshots_dropped_total"),
    }
}

fn metric(metrics: &Option<std::collections::BTreeMap<String, f64>>, name: &str) -> Option<f64> {
    metrics
        .as_ref()
        .and_then(|metrics| metrics.get(name).copied())
}

fn process_rss_kib() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(value) = line.strip_prefix("VmRSS:") {
            return value
                .split_whitespace()
                .next()
                .and_then(|value| value.parse().ok());
        }
    }
    None
}
