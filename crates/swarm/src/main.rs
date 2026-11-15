use std::env;
use std::process::ExitCode;

const SCENARIOS: &[&str] = &["smoke", "ramp", "steady", "burst"];

fn main() -> ExitCode {
    let scenario = env::args().nth(1).unwrap_or_else(|| "smoke".to_owned());

    if scenario == "--help" || scenario == "-h" {
        print_help();
        return ExitCode::SUCCESS;
    }

    if !SCENARIOS.contains(&scenario.as_str()) {
        eprintln!("unknown scenario: {scenario}");
        print_help();
        return ExitCode::FAILURE;
    }

    println!(
        "swarm skeleton: scenario={scenario}, protocol=v{}",
        protocol::PROTOCOL_VERSION
    );
    println!("Headless clients and load reporting are implemented in Phase 6.");
    ExitCode::SUCCESS
}

fn print_help() {
    println!("Usage: swarm [scenario]");
    println!("Scenarios: {}", SCENARIOS.join(", "));
}
