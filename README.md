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

## Server

```bash
cargo run -p server
```

The server binds to `127.0.0.1:3000` by default. Override it with environment variables:

| Variable | Default | Purpose |
| --- | --- | --- |
| `CELLGAME_BIND` | `127.0.0.1:3000` | HTTP/WebSocket listen address |
| `CELLGAME_WORKERS` | available CPUs, capped at 8 | Room worker threads |
| `CELLGAME_MAX_ROOMS` | `32` | Maximum live rooms |

Endpoints:

- `GET /health` returns `ok`.
- `GET /metrics` returns Prometheus text metrics.
- `GET /ws` upgrades to the JSON WebSocket protocol.

The Phase 2 load report is generated with:

```bash
cargo run --release -p server --example load_report
```

## Client

Run the native client against a local server:

```bash
cargo run -p server
cargo run -p client
```

The native client connects to `ws://127.0.0.1:3000/ws`. Override this with `CELLGAME_SERVER`.

Controls:

- `Enter` in the menu quick-joins a room.
- `A`/`D` changes the name and `Left`/`Right` changes the color in the menu.
- `WASD` or arrow keys move.
- `Enter` respawns after death.
- `Esc` leaves the room.

## Browser Build

```bash
cargo xtask wasm-build
python3 -m http.server 8000 -d dist
```

Open <http://localhost:8000>. The browser client connects to the page host on port `3000` by default. Override the endpoint with a query parameter:

```text
http://localhost:8000/?server=ws://127.0.0.1:3000/ws
```

The release WASM artifact is about 29.7 MB (7.0 MB gzip). The browser smoke test covers load, quick join, two-client visibility, and local movement:

```bash
cargo build -p server
cd scripts
npm install
npm run smoke
```

The smoke test starts the server and static file server, then drives two Chromium pages with Playwright.
