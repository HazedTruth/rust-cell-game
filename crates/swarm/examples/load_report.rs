//! Runs Phase 6 load scenarios against in-process servers and writes a report.

use std::error::Error;
use std::time::Duration;

use serde_json::json;
use server::{ServerConfig, ServerHandle};
use swarm::{LatencyProfile, MovementPattern, ScenarioKind, SwarmConfig, SwarmReport, run};

const CLIENTS_50: usize = 50;
const CLIENTS_200: usize = 200;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let mut cases = Vec::new();

    cases.push((
        "smoke",
        run_case(
            server_config(8, 4),
            ScenarioKind::Smoke,
            8,
            Duration::from_secs(3),
            Duration::ZERO,
            1,
            MovementPattern::Orbit,
            LatencyProfile::default(),
        )
        .await?,
    ));
    cases.push((
        "ramp_100",
        run_case(
            server_config(64, 16),
            ScenarioKind::Ramp,
            100,
            Duration::from_secs(10),
            Duration::from_secs(10),
            2,
            MovementPattern::Wander,
            LatencyProfile {
                input_delay: Duration::from_millis(30),
                jitter: Duration::from_millis(25),
            },
        )
        .await?,
    ));
    cases.push((
        "steady_100",
        run_case(
            server_config(64, 16),
            ScenarioKind::Steady,
            100,
            Duration::from_secs(15),
            Duration::ZERO,
            2,
            MovementPattern::Orbit,
            LatencyProfile::default(),
        )
        .await?,
    ));
    cases.push((
        "burst_100",
        run_case(
            server_config(64, 16),
            ScenarioKind::Burst,
            100,
            Duration::from_secs(5),
            Duration::ZERO,
            2,
            MovementPattern::Straight,
            LatencyProfile::default(),
        )
        .await?,
    ));
    cases.push((
        "json_room_50",
        run_case(
            server_config(64, 4),
            ScenarioKind::Steady,
            CLIENTS_50,
            Duration::from_secs(10),
            Duration::ZERO,
            1,
            MovementPattern::Orbit,
            LatencyProfile::default(),
        )
        .await?,
    ));
    cases.push((
        "multi_room_5x10",
        run_case(
            server_config(10, 8),
            ScenarioKind::MultiRoom,
            CLIENTS_50,
            Duration::from_secs(10),
            Duration::ZERO,
            5,
            MovementPattern::Wander,
            LatencyProfile::default(),
        )
        .await?,
    ));
    cases.push((
        "swarm_200",
        run_case(
            server_config(50, 8),
            ScenarioKind::Steady,
            CLIENTS_200,
            Duration::from_secs(10),
            Duration::ZERO,
            4,
            MovementPattern::Orbit,
            LatencyProfile {
                input_delay: Duration::from_millis(50),
                jitter: Duration::from_millis(30),
            },
        )
        .await?,
    ));

    let mut failures = Vec::new();
    for (label, report) in &cases {
        if report.joined != report.clients
            || report.disconnects > 0
            || !report.errors.is_empty()
            || !report.expected_rooms_met
        {
            failures.push(*label);
        }
    }

    let reports = cases
        .iter()
        .map(|(label, report)| (label.to_string(), report))
        .collect::<std::collections::BTreeMap<_, _>>();
    let document = json!({
        "generated_by": "crates/swarm/examples/load_report.rs",
        "scenarios": reports,
    });
    let path = std::env::var("CELLGAME_REPORT")
        .unwrap_or_else(|_| "docs/reports/phase6-load.json".to_owned());
    if let Some(parent) = std::path::Path::new(&path).parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(
        &path,
        format!("{}\n", serde_json::to_string_pretty(&document)?),
    )?;
    for (label, report) in &cases {
        eprintln!(
            "{label}: joined={}/{}, rooms={}, snapshot_fps={:.1}, snapshot_kib_s={:.1}, rtt_p95={:.1}ms, errors={}",
            report.joined,
            report.clients,
            report.rooms.len(),
            report.snapshot_frames_per_second,
            report.snapshot_kib_per_second,
            report.rtt_ms.p95,
            report.errors.values().sum::<u64>()
        );
    }
    eprintln!("wrote {path}");

    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!("failed scenarios: {}", failures.join(", ")).into())
    }
}

fn server_config(max_players: usize, max_rooms: usize) -> ServerConfig {
    let mut config = ServerConfig::for_tests();
    config.sim.world.max_players = max_players as u16;
    config.sim.world.food_target = 200;
    config.max_rooms = max_rooms;
    config.bot_fill_target = 0;
    config.idle_timeout = Duration::from_secs(120);
    config.keyframe_interval = Duration::from_secs(5);
    config
}

#[allow(clippy::too_many_arguments)]
async fn run_case(
    server_config: ServerConfig,
    scenario: ScenarioKind,
    clients: usize,
    duration: Duration,
    ramp: Duration,
    expected_rooms: usize,
    pattern: MovementPattern,
    latency: LatencyProfile,
) -> Result<SwarmReport, Box<dyn Error>> {
    let server = ServerHandle::start(server_config).await?;
    let config = SwarmConfig {
        server_url: server.ws_url(),
        scenario,
        clients,
        duration,
        ramp,
        pattern,
        latency,
        expected_rooms,
        ..SwarmConfig::default()
    };
    let report = run(&config).await?;
    server.shutdown().await;
    Ok(report)
}
