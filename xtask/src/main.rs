use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const WASM_BINDGEN_VERSION: &str = "0.2.130";
const WASM_TARGET: &str = "wasm32-unknown-unknown";
const CLIENT_PACKAGE: &str = "client";
const CLIENT_LIB: &str = "cellgame_client";

fn main() -> ExitCode {
    match env::args().nth(1).as_deref() {
        Some("wasm-build") => finish(wasm_build()),
        Some("bench-sim") => finish(bench_sim()),
        Some("help" | "--help" | "-h") | None => {
            print_help();
            ExitCode::SUCCESS
        }
        Some(command) => {
            eprintln!("unknown xtask command: {command}");
            print_help();
            ExitCode::FAILURE
        }
    }
}

fn finish(result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn wasm_build() -> Result<(), String> {
    let artifact_dir = Path::new("target/wasm");
    run(
        Path::new("cargo"),
        &[
            "build",
            "-p",
            CLIENT_PACKAGE,
            "--lib",
            "--target",
            WASM_TARGET,
            "--release",
            "--target-dir",
            artifact_dir
                .to_str()
                .ok_or_else(|| "artifact path is not valid UTF-8".to_owned())?,
        ],
    )?;

    let wasm = artifact_dir
        .join(WASM_TARGET)
        .join("release")
        .join(format!("{CLIENT_LIB}.wasm"));
    if !wasm.is_file() {
        return Err(format!("expected WASM artifact at {}", wasm.display()));
    }

    let dist = Path::new("dist");
    let pkg = dist.join("pkg");
    fs::create_dir_all(&pkg)
        .map_err(|error| format!("failed to create {}: {error}", pkg.display()))?;

    let wasm_bindgen = resolve_tool("WASM_BINDGEN", "wasm-bindgen");
    run(
        &wasm_bindgen,
        &[
            "--target",
            "web",
            "--out-dir",
            pkg.to_str()
                .ok_or_else(|| "output path is not valid UTF-8".to_owned())?,
            "--out-name",
            CLIENT_LIB,
            "--remove-name-section",
            "--remove-producers-section",
            wasm.to_str()
                .ok_or_else(|| "WASM path is not valid UTF-8".to_owned())?,
        ],
    )?;

    let index = Path::new("crates/client/web/index.html");
    let output = dist.join("index.html");
    fs::copy(index, &output).map_err(|error| {
        format!(
            "failed to copy {} to {}: {error}",
            index.display(),
            output.display()
        )
    })?;

    println!("WASM client written to {}", dist.display());
    println!("Serve it with: python3 -m http.server 8000 -d dist");
    println!("Expected wasm-bindgen version: {WASM_BINDGEN_VERSION}");
    Ok(())
}

fn bench_sim() -> Result<(), String> {
    run(
        Path::new("cargo"),
        &["run", "--release", "-p", "cell", "--example", "sim_bench"],
    )
}

fn run(program: &Path, args: &[&str]) -> Result<(), String> {
    let status = Command::new(program)
        .args(args)
        .status()
        .map_err(|error| format!("failed to run {}: {error}", program.display()))?;

    if status.success() {
        Ok(())
    } else {
        Err(format!("{} exited with status {status}", program.display()))
    }
}

fn resolve_tool(env_var: &str, name: &str) -> PathBuf {
    if let Ok(path) = env::var(env_var) {
        return PathBuf::from(path);
    }

    for root in [
        env::var_os("CARGO_HOME").map(PathBuf::from),
        env::var_os("HOME").map(PathBuf::from),
    ]
    .into_iter()
    .flatten()
    {
        let candidate = root.join("bin").join(name);
        if candidate.is_file() {
            return candidate;
        }
    }

    PathBuf::from(name)
}

fn print_help() {
    println!("Usage: cargo xtask <command>");
    println!();
    println!("Commands:");
    println!("  wasm-build  Build the client for the browser into dist/");
    println!("  bench-sim   Run the 100-cell/2,000-food simulation benchmark");
}
