# Cell Game

A multiplayer browser cell game written in Rust. The server is authoritative, the client is Rust/WASM, and bots keep rooms populated.

See [docs/plan.md](docs/plan.md) for the roadmap, [docs/architecture.md](docs/architecture.md) for the system design, and [docs/cookbook.md](docs/cookbook.md) for scenario-by-scenario commands and onboarding.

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

## Setup

### Inside the devcontainer

The devcontainer's `postCreateCommand` installs the Rust toolchain, `wasm32-unknown-unknown`, clippy, rustfmt, `wasm-bindgen`, Node, and the native Bevy build dependencies. No per-run setup is needed.

If `cargo` is not found in a shell, run:

```bash
export PATH="$HOME/.cargo/bin:$PATH"
```

Ports `3000` and `8000` are already forwarded by `.devcontainer/devcontainer.json`.

### Outside the devcontainer

Install Rust and the WASM target:

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
rustup component add clippy rustfmt
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
```

Install the native Bevy dependencies. On Debian/Ubuntu:

```bash
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  build-essential pkg-config \
  libasound2-dev libudev-dev \
  libx11-dev libxcursor-dev libxi-dev libxkbcommon-dev libxkbcommon-x11-0 \
  libxrandr-dev libwayland-dev
```

You also need Python 3 for the static file server. Node 20 and npm are only needed for the optional browser smoke test.

## Run the Browser Game

Use two terminals.

Terminal 1, start the authoritative server:

```bash
cargo run -p server
```

Terminal 2, build the browser client and serve it:

```bash
cargo xtask wasm-build
python3 -m http.server 8000 -d dist
```

Open this URL in your browser:

```text
http://localhost:8000/?server=ws://localhost:3000/ws
```

The `server` query parameter is the WebSocket endpoint. It is explicit here so the browser always connects to the forwarded port.

The first `wasm-build` takes a few minutes because it compiles Bevy in release mode. Later builds are incremental.

If you access the container through Docker port publishing instead of VS Code port forwarding, the server may need to listen on all interfaces:

```bash
CELLGAME_BIND=0.0.0.0:3000 cargo run -p server
```

### Rebuild the browser client

With the static server still running, build from another terminal:

```bash
cargo xtask wasm-build
```

Then refresh the browser tab. Restart the server terminal after server-side changes.

## Docker Compose

Build and start the documented single-host stack:

```bash
docker compose up --build
```

Open <http://localhost:8080>. The client uses same-origin `/ws` through nginx, so the WebSocket query parameter is not needed. Prometheus is at <http://localhost:9090> and Grafana at <http://localhost:3001> (`admin` / `admin`).

Run two authoritative backends behind the gateway:

```bash
docker compose -f compose.yaml -f compose.multi.yaml up --build
```

See [docs/deployment.md](docs/deployment.md) for endpoints, proxy/TLS notes, shutdown behavior, and operational limits. See [docs/security.md](docs/security.md) before exposing the stack publicly.

## Run the Native Client

Terminal 1:

```bash
cargo run -p server
```

Terminal 2:

```bash
cargo run -p client
```

The native client connects to `ws://127.0.0.1:3000/ws` by default. Override it with:

```bash
CELLGAME_SERVER=ws://127.0.0.1:3000/ws cargo run -p client
```

Native rendering needs an X/Wayland display and a usable GPU. In a headless devcontainer, use the browser workflow.

## Controls

- `Enter` in the menu quick-joins a room.
- `L` in the menu opens the lobby browser.
- `A`/`D` changes the name and `Left`/`Right` changes the color in the menu.
- In the lobby browser: `Up`/`Down` selects, `Enter` joins, `J` enters an invite code, `C`/`P` creates a public/private lobby, `H` toggles human-only, `D` cycles bot difficulty, `-`/`=` changes capacity, and `R` refreshes.
- In a lobby: `R` toggles ready, `Enter` starts the game as host, and `Esc` leaves.
- `WASD` or arrow keys move.
- `Enter` respawns after death.
- `Esc` leaves the room.
- During a reconnect, `Esc` cancels and returns to the menu.

## Development Commands

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo check -p client --target wasm32-unknown-unknown
cargo bench -p cell
cargo run -p xtask -- bench-sim
cargo run -p swarm -- smoke
```

## Server

The server binds to `127.0.0.1:3000` by default. Override it with environment variables:

| Variable | Default | Purpose |
| --- | --- | --- |
| `CELLGAME_BIND` | `127.0.0.1:3000` | HTTP/WebSocket listen address |
| `CELLGAME_WORKERS` | available CPUs, capped at 8 | Room worker threads |
| `CELLGAME_MAX_ROOMS` | `32` | Maximum live rooms |
| `CELLGAME_MAX_CONNECTIONS` | `1024` | Maximum simultaneous WebSocket connections |
| `CELLGAME_MAX_PLAYERS` | `50` | Per-room player cap |
| `CELLGAME_BOT_FILL_TARGET` | `8` | Public room population target |
| `CELLGAME_BOT_FILL_DELAY_MS` | `2000` | Delay before filling with bots |
| `CELLGAME_BOT_DIFFICULTY` | `normal` | `easy`, `normal`/`medium`, `hard`, or `expert` |
| `CELLGAME_BOT_PERCEPTION_LATENCY_MS` | `0` | Delayed bot perception |
| `CELLGAME_BOT_INPUT_LATENCY_MS` | `0` | Delayed bot inputs |
| `CELLGAME_BOT_JITTER_MS` | `0` | Random bot latency jitter |

Endpoints:

- `GET /health` returns liveness and protocol/content versions.
- `GET /ready` reports readiness, active connections/rooms, and configured caps.
- `GET /metrics` returns Prometheus text metrics.
- `GET /ws` upgrades to the JSON WebSocket protocol.

The Phase 2 load report is generated with:

```bash
cargo run --release -p server --example load_report
```

The Phase 6 swarm scenarios run headless clients against any server:

```bash
cargo run -p swarm -- steady --clients 100 --duration-seconds 15 --server ws://127.0.0.1:3000/ws
cargo run -p swarm -- multi-room --clients 50 --expected-rooms 5 --server ws://127.0.0.1:3000/ws
```

Set `CELLGAME_REPORT=path.json` to write the report. The full in-process load matrix and 30-minute soak are generated with:

```bash
cargo run -p swarm --example load_report
CELLGAME_SOAK_SECONDS=1800 cargo run -p swarm --example soak_report
```

## Browser Smoke Test

The smoke test starts its own server and static file server on ports `3000` and `8000`, then drives two Chromium pages with Playwright. Stop any dev server using those ports first.

```bash
cargo build -p server
cd scripts
npm install
npm run smoke
npm run reconnect
```

The release WASM artifact is about 29.7 MB (7.0 MB gzip). The smoke test covers load, quick join, two-client visibility, and local movement. The reconnect test kills and restarts the gateway, then verifies the browser returns to `Playing` with a populated world.
