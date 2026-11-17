use std::time::Duration;

use server::{ServerConfig, ServerHandle};
use swarm::{MovementPattern, ScenarioKind, SwarmConfig, SwarmReport, run};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn swarm_scenarios_join_move_and_receive_snapshots() {
    let smoke = run_case(ScenarioKind::Smoke, 10, 10, 4, Duration::ZERO, 1).await;
    assert_report(&smoke, 10);

    let ramp = run_case(ScenarioKind::Ramp, 20, 10, 4, Duration::from_secs(1), 2).await;
    assert_report(&ramp, 20);

    let burst = run_case(ScenarioKind::Burst, 20, 10, 4, Duration::ZERO, 2).await;
    assert_report(&burst, 20);

    let multi_room = run_case(ScenarioKind::MultiRoom, 20, 4, 8, Duration::ZERO, 5).await;
    assert_report(&multi_room, 20);
    assert_eq!(multi_room.rooms.len(), 5);
}

fn assert_report(report: &SwarmReport, clients: usize) {
    assert_eq!(report.joined, clients);
    assert_eq!(report.disconnects, 0);
    assert!(report.errors.is_empty(), "{:?}", report.error_samples);
    assert!(report.expected_rooms_met, "{:?}", report.rooms);
    assert!(
        report.snapshot_frames_per_second > 20.0,
        "snapshot rate {}",
        report.snapshot_frames_per_second
    );
    assert!(
        report.snapshot_kib_per_second > 0.0,
        "bandwidth {}",
        report.snapshot_kib_per_second
    );
    assert!(
        report.join_latency_ms.p95 < 1_000.0,
        "join latency {:?}",
        report.join_latency_ms
    );
}

async fn run_case(
    scenario: ScenarioKind,
    clients: usize,
    max_players: u16,
    max_rooms: usize,
    ramp: Duration,
    expected_rooms: usize,
) -> SwarmReport {
    let mut server_config = ServerConfig::for_tests();
    server_config.bind_addr.set_port(0);
    server_config.sim.world.max_players = max_players;
    server_config.sim.world.food_target = 50;
    server_config.max_rooms = max_rooms;
    server_config.bot_fill_target = 0;
    let server = ServerHandle::start(server_config).await.expect("server");
    let config = SwarmConfig {
        server_url: server.ws_url(),
        scenario,
        clients,
        duration: Duration::from_secs(3),
        ramp,
        pattern: MovementPattern::Wander,
        expected_rooms,
        collect_server_metrics: false,
        ..SwarmConfig::default()
    };
    let report = run(&config).await.expect("swarm");
    server.shutdown().await;
    report
}
