use std::env;
use std::path::Path;
use std::process::ExitCode;
use std::str::FromStr;
use std::time::Duration;

use protocol::{CodecId, GameKind};
use swarm::{MovementPattern, ScenarioKind, SwarmConfig, run};

#[tokio::main]
async fn main() -> ExitCode {
    let config = match parse_args() {
        Ok(Some(config)) => config,
        Ok(None) => {
            print_help();
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("{message}");
            print_help();
            return ExitCode::FAILURE;
        }
    };
    let output = match run(&config).await {
        Ok(report) => report,
        Err(error) => {
            eprintln!("swarm failed: {error}");
            return ExitCode::FAILURE;
        }
    };
    let json = match serde_json::to_string_pretty(&output) {
        Ok(json) => json,
        Err(error) => {
            eprintln!("could not serialize report: {error}");
            return ExitCode::FAILURE;
        }
    };
    println!("{json}");
    if let Ok(path) = env::var("CELLGAME_REPORT") {
        if let Some(parent) = Path::new(&path).parent() {
            if let Err(error) = std::fs::create_dir_all(parent) {
                eprintln!("could not create report directory: {error}");
                return ExitCode::FAILURE;
            }
        }
        if let Err(error) = std::fs::write(&path, format!("{json}\n")) {
            eprintln!("could not write report: {error}");
            return ExitCode::FAILURE;
        }
        eprintln!("wrote {path}");
    }
    eprintln!(
        "scenario={} game={} codec={} joined={}/{} rooms={} disconnects={} errors={} wall={:.2}s",
        output.scenario,
        output.game,
        output.codec,
        output.joined,
        output.clients,
        output.rooms.len(),
        output.disconnects,
        output.errors.values().sum::<u64>(),
        output.wall_seconds
    );
    if output.joined < output.clients
        || output.disconnects > 0
        || !output.errors.is_empty()
        || !output.expected_rooms_met
    {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn parse_args() -> Result<Option<SwarmConfig>, String> {
    let mut config = SwarmConfig::default();
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => return Ok(None),
            "--scenario" | "-s" => {
                let value = args.next().ok_or("--scenario needs a value")?;
                config.scenario = ScenarioKind::from_str(&value)?;
            }
            "--clients" | "-n" => {
                let value = args.next().ok_or("--clients needs a value")?;
                config.clients = value
                    .parse()
                    .map_err(|_| format!("invalid client count: {value}"))?;
            }
            "--duration-seconds" | "--duration" => {
                let value = args.next().ok_or("--duration needs a value")?;
                let seconds = value
                    .parse::<f64>()
                    .map_err(|_| format!("invalid duration: {value}"))?;
                config.duration = Duration::from_secs_f64(seconds.max(0.1));
            }
            "--ramp-seconds" | "--ramp" => {
                let value = args.next().ok_or("--ramp needs a value")?;
                let seconds = value
                    .parse::<f64>()
                    .map_err(|_| format!("invalid ramp duration: {value}"))?;
                config.ramp = Duration::from_secs_f64(seconds.max(0.0));
            }
            "--server" => {
                config.server_url = args.next().ok_or("--server needs a value")?;
            }
            "--pattern" => {
                let value = args.next().ok_or("--pattern needs a value")?;
                config.pattern = MovementPattern::from_str(&value)?;
            }
            "--input-latency-ms" => {
                let value = args.next().ok_or("--input-latency-ms needs a value")?;
                let millis = value
                    .parse::<u64>()
                    .map_err(|_| format!("invalid input latency: {value}"))?;
                config.latency.input_delay = Duration::from_millis(millis);
            }
            "--jitter-ms" => {
                let value = args.next().ok_or("--jitter-ms needs a value")?;
                let millis = value
                    .parse::<u64>()
                    .map_err(|_| format!("invalid jitter: {value}"))?;
                config.latency.jitter = Duration::from_millis(millis);
            }
            "--expected-rooms" => {
                let value = args.next().ok_or("--expected-rooms needs a value")?;
                config.expected_rooms = value
                    .parse()
                    .map_err(|_| format!("invalid room count: {value}"))?;
            }
            "--game" => {
                let value = args.next().ok_or("--game needs a value")?;
                config.game = match value.trim().to_ascii_lowercase().as_str() {
                    "cell" => GameKind::Cell,
                    "gun" | "gunlvlup" | "gun-lvl-up" => GameKind::GunLvlUp,
                    other => return Err(format!("unknown game {other:?}; expected cell or gun")),
                };
            }
            "--codec" => {
                let value = args.next().ok_or("--codec needs a value")?;
                config.codec = match value.trim().to_ascii_lowercase().as_str() {
                    "json" => CodecId::Json,
                    "binary" | "postcard" => CodecId::Postcard,
                    other => return Err(format!("unknown codec {other:?}; expected json or binary")),
                };
            }
            "--no-server-metrics" => {
                config.collect_server_metrics = false;
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown option: {other}"));
            }
            other => {
                config.scenario = ScenarioKind::from_str(other)?;
            }
        }
    }
    if config.scenario == ScenarioKind::MultiRoom && config.expected_rooms == 0 {
        config.expected_rooms = 5;
    }
    if config.scenario != ScenarioKind::Ramp {
        config.ramp = Duration::ZERO;
    }
    if config.game == GameKind::GunLvlUp {
        config.codec = CodecId::Postcard;
    }
    Ok(Some(config))
}

fn print_help() {
    println!("Usage: swarm [scenario] [options]");
    println!();
    println!("Scenarios: smoke, ramp, steady, burst, multi-room");
    println!();
    println!("Options:");
    println!("  -s, --scenario <name>       Scenario (default: smoke)");
    println!("  -n, --clients <count>       Number of clients (default: 4)");
    println!("      --duration-seconds <s>  Measurement window (default: 3)");
    println!("      --ramp-seconds <s>      Ramp window for ramp (default: 10)");
    println!("      --server <ws-url>       WebSocket endpoint");
    println!("      --pattern <name>        orbit, wander, or straight");
    println!("      --input-latency-ms <n>  Base client input delay");
    println!("      --jitter-ms <n>         Maximum random input delay");
    println!("      --expected-rooms <n>    Required room count (multi-room default: 5)");
    println!("      --game <name>           cell or gun (default: cell)");
    println!("      --codec <name>          json or binary (default: json)");
    println!("      --no-server-metrics     Skip the /metrics fetch");
    println!();
    println!("Set CELLGAME_REPORT=<path> to write the JSON report.");
}
