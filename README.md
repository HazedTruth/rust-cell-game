# Cell Game

A multiplayer browser cell game written in Rust. The server is authoritative, the client is Rust/WASM, and bots keep rooms populated.

See [docs/plan.md](docs/plan.md) for the roadmap and [docs/architecture.md](docs/architecture.md) for the system design.

## Layout

```text
crates/protocol/   wire messages and codecs
crates/cell/       authoritative simulation and shared prediction step
crates/bot/        bot controllers
crates/server/     WebSocket server and rooms
crates/client/     Bevy client and browser entry point
crates/swarm/      headless load-test clients
xtask/             build and packaging commands
```

## Prerequisites

The devcontainer installs the Rust toolchain, `wasm32-unknown-unknown`, clippy, rustfmt, and `wasm-bindgen`.

Outside the devcontainer, install Rust with rustup and run:

```bash
rustup component add clippy rustfmt
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
```

## Commands

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo run -p server
cargo run -p client
cargo bench -p cell
cargo run -p xtask -- bench-sim
cargo run -p swarm -- smoke
```

## Browser Build

```bash
cargo xtask wasm-build
python3 -m http.server 8000 -d dist
```

Open <http://localhost:8000>.

The current client is a WASM bootstrap. The playable Bevy client arrives in Phase 3.
