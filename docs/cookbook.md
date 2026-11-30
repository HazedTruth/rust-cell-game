# Cell Game Cookbook

Onboarding guide for running, testing, and stress-testing this repo. It explains **every practical scenario**, the commands to run, and **why** you would run them.

For system design, see [architecture.md](architecture.md). For roadmap/status, see [plan.md](plan.md). For performance targets and baselines, see [performance.md](performance.md) and `docs/reports/`.

---

## Quick reference

| Goal | Scenario | Command (typical) |
| --- | --- | --- |
| Fast sanity check | Unit/integration tests | `cargo test --workspace` |
| Lint/format gate | CI-style checks | `cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings` |
| Play locally (browser) | Dev server + WASM client | `cargo run -p server` + `cargo xtask wasm-build` + static serve `dist/` |
| Play locally (native) | Native Bevy client | `cargo run -p server` + `cargo run -p client` (needs display/GPU) |
| Quick protocol/load smoke | Swarm CLI, few clients | `cargo run --release -p swarm -- smoke -n 8 --server ws://127.0.0.1:3000/ws` |
| Sustained load | Swarm steady | `cargo run --release -p swarm -- steady -n 100 --duration-seconds 30 ...` |
| Join-pressure/load ramp | Swarm ramp | `cargo run --release -p swarm -- ramp -n 100 --ramp-seconds 10 ...` |
| Connection storm | Swarm burst | `cargo run --release -p swarm -- burst -n 100 --duration-seconds 5 ...` |
| Room distribution/scaling | Swarm multi-room | `cargo run --release -p swarm -- multi-room -n 50 --expected-rooms 5 ...` |
| GunLvlUp stress (current) | Swarm CLI with gun/binary | `... --game gun --codec binary` |
| Repeatable in-process matrices | Example report binaries | `cargo run --release -p server --example load_report` / `-p swarm --example ...` |
| Soak (stability/leaks) | Swarm soak example | `CELLGAME_SOAK_SECONDS=1800 cargo run --release -p swarm --example soak_report` |
| Full stack + observability | Docker Compose | `docker compose up --build` |
| Multi-backend routing | Compose overlay + gateway | `docker compose -f compose.yaml -f compose.multi.yaml up --build` |
| Browser E2E | Playwright scripts | `(cd scripts && npm install && npm run smoke)` / `npm run reconnect` |

> **Note:** `--game`/`--codec` and GunLvlUp swarm behavior depend on the swarm CLI in this checkout (see [Swarm CLI](#swarm-cli-headless-load-clients)). Build/run from the same working tree you intend to test.

---

## 1. Prerequisites and environment

### Toolchain
- **Rust** (stable, workspace uses 2024 edition deps), `cargo`, `rustfmt`, `clippy`.
- **WASM:** `rustup target add wasm32-unknown-unknown` and `wasm-bindgen-cli` **0.2.130** (must match client deps) for `cargo xtask wasm-build`.
- **Native client:** Bevy system deps (audio/input/window/wayland/x11) and a display+GPU. In headless containers, prefer the browser workflow.
- **Python 3** for simple static serving of `dist/`.
- **Node 20+ / npm** only for browser Playwright tests in `scripts/`.
- **Docker / Docker Compose** only for containerized stack, gateway/multi-backend, and Compose-based load/observability.

Inside the provided devcontainer, most of this is installed by `.devcontainer/post-create.sh`. If `cargo` is missing in a shell: `export PATH="$HOME/.cargo/bin:$PATH"`.

### Ports (defaults)
- `3000` — server/gateway HTTP + WebSocket (`/ws`, `/health`, `/ready`, `/metrics`).
- `8000` — local static file server for browser dev (`python3 -m http.server 8000 -d dist`).
- Browser scripts start their own services: smoke uses `3000` + `8000`; reconnect uses backend `3301`, gateway `3300`, static `8310` (stop conflicting dev servers first).
- Compose: client `8080`, gateway `3000`, Prometheus `9090`, Grafana `3001`.

### Build profile for load/stress
Use **release** builds for any meaningful performance or stress numbers:
```bash
cargo build --release -p server -p swarm
```
Debug builds are fine for correctness checks but will distort tick time, bandwidth, and join latency.

### Current repo-state notes
- There may be **uncommitted** swarm changes in a working checkout (e.g. GunLvlUp/game+codec support). Stress tests for GunLvlUp via the CLI require building that code.
- Do not commit or rely on untracked local folders such as `docs/analysis/` or `.idea/`.

---

## 2. Build, lint, and correctness checks

**Why:** catch regressions before running longer/manual scenarios; mirrors CI gates.

```bash
# Format check
cargo fmt --all --check

# Lints (workspace, all targets/features, warnings denied)
cargo clippy --workspace --all-targets --all-features -- -D warnings

# Tests
cargo test --workspace

# WASM compile check / browser artifact
cargo check -p client --target wasm32-unknown-unknown
cargo xtask wasm-build   # writes dist/ (release client, can take minutes first time)

# Simulation benchmarks (cell)
cargo bench -p cell
cargo run -p xtask -- bench-sim
```

**When to use:** after code changes, before committing, or before trusting load results.

---

## 3. Running the server

**Why:** the authoritative process all clients (browser/native/swarm) connect to.

```bash
# Default: binds 127.0.0.1:3000
cargo run -p server

# Or release for stress runs
cargo run --release -p server
```

### Useful environment variables

| Variable | Default | Purpose |
| --- | --- | --- |
| `CELLGAME_BIND` | `127.0.0.1:3000` | Listen address (`0.0.0.0:3000` for Docker/remote port publishing) |
| `CELLGAME_WORKERS` | CPUs, capped at 8 | Room worker threads |
| `CELLGAME_MAX_ROOMS` | `32` | Max live rooms |
| `CELLGAME_MAX_CONNECTIONS` | `1024` | Max WebSocket connections |
| `CELLGAME_MAX_PLAYERS` | `50` | Per-room player cap (sim/world) |
| `CELLGAME_BOT_FILL_TARGET` | `8` | Public-room bot population target |
| `CELLGAME_BOT_FILL_DELAY_MS` | `2000` | Delay before bot fill |
| `CELLGAME_BOT_DIFFICULTY` | `normal` | `easy`, `normal`/`medium`, `hard`, `expert` |
| `CELLGAME_BOT_PERCEPTION_LATENCY_MS` | `0` | Artificial bot perception delay |
| `CELLGAME_BOT_INPUT_LATENCY_MS` | `0` | Artificial bot input delay |
| `CELLGAME_BOT_JITTER_MS` | `0` | Random bot latency jitter |

**Endpoints:** `GET /health` (liveness, protocol/content versions), `GET /ready` (readiness, caps, counts), `GET /metrics` (Prometheus), `GET /ws` (WebSocket).

**Tip:** for controlled load measurements, consider reducing/disabling bot fill (`CELLGAME_BOT_FILL_TARGET=0`) so swarm clients are the primary load, unless you explicitly want bot+human load.

---

## 4. Playing and manual verification

### 4.1 Browser client (dev)

**Why:** end-user path; validates WASM, transport, prediction/rendering, lobbies, GunLvlUp UI when selected.

Terminal 1:
```bash
cargo run -p server
```

Terminal 2:
```bash
cargo xtask wasm-build
python3 -m http.server 8000 -d dist
```

Open: `http://localhost:8000/?server=ws://localhost:3000/ws`

- The `?server=` query param points the client at the dev WebSocket (port 8000 static server is special-cased to pair with dev server on 3000 in some setups; being explicit is safest).
- Rebuild with `cargo xtask wasm-build` and refresh after client changes; restart server after server changes.
- If accessing via published ports (not IDE forwarding), bind server to all interfaces: `CELLGAME_BIND=0.0.0.0:3000 cargo run -p server`.

**Controls (menu/lobby):** `Enter` quick join, `L` lobby browser, `A/D` name, `Left/Right` color, `G` toggle game type (Cell / GunLvlUp). Lobby browser: arrows select, `Enter` join, `J` invite code, `C/P` create public/private, `H` human-only, `D` bot difficulty, `-/=` capacity, `R` refresh. Lobby room: `R` ready, `Enter` start (host), `Esc` leave.

**Controls (in-game):** `WASD`/arrows move. GunLvlUp: mouse aim, click/Space fire, class/upgrade UI as available. `Enter` respawn after death, `Esc` leave, `Esc` cancels reconnect.

### 4.2 Native client

**Why:** faster iteration than WASM rebuilds when you have a local display/GPU.

```bash
cargo run -p server
cargo run -p client
# Override endpoint:
CELLGAME_SERVER=ws://127.0.0.1:3000/ws cargo run -p client
```

Not suitable for headless environments without a display.

---

## 5. Swarm CLI (headless load clients)

**Why:** protocol-accurate headless clients for smoke/load/stress, latency simulation, and room-distribution checks without browsers. This is the primary tool for repeatable stress scenarios against a running server or gateway.

### 5.1 Basic usage

```bash
# Build once (recommended)
cargo build --release -p server -p swarm

# Start a server in another terminal
cargo run --release -p server

# Run a scenario
cargo run --release -p swarm -- <scenario> [options]
```

Help: `cargo run -p swarm -- --help`

**Scenarios:** `smoke`, `ramp`, `steady`, `burst`, `multi-room` (positional or `-s/--scenario`).

**Key options:**
- `-n, --clients <count>` — number of clients (default 4).
- `--duration-seconds <s>` — per-client measurement window after join/warmup (default 3).
- `--ramp-seconds <s>` — ramp window (used by `ramp`; default 10).
- `--server <ws-url>` — WebSocket endpoint (default `ws://127.0.0.1:3000/ws`).
- `--pattern <orbit|wander|straight>` — synthetic movement.
- `--input-latency-ms <n>` / `--jitter-ms <n>` — client-side input delay simulation.
- `--expected-rooms <n>` — required room count (`multi-room` defaults to 5).
- `--game <cell|gun>` — game type (default `cell`).
- `--codec <json|binary>` — wire codec (default `json`; **GunLvlUp forces binary/postcard**).
- `--no-server-metrics` — skip fetching `GET /metrics`.

**Reports:** prints JSON to stdout and a summary line to stderr. Set `CELLGAME_REPORT=/path/report.json` to write the JSON report to disk.

**Exit status:** non-zero if not all clients joined, any disconnects/errors occurred, or expected rooms not met.

### 5.2 How swarm clients behave (important for interpretation)

- Connect -> `Hello` (protocol/content/codec, name, color) -> join (`QuickJoin` or `QuickJoinGame` for non-cell) -> wait for `Welcome`.
- Inputs sent ~every 50 ms with monotonic `seq`; movement follows selected pattern. Pings every ~2 s (within server budget).
- **Cell:** sends `Input { move_dir }`.
- **GunLvlUp:** sends `Gun(GunRequest::Input { move_dir, aim, firing: true })`, counts `GunSnapshot` frames, auto-sends `Respawn` on `GunDied`.
- 250 ms warmup before measurement; run fails a client if no server messages for 5 s; clean exit sends `Leave`.
- Server metrics are scraped from the HTTP `/metrics` endpoint derived from the WS URL (simple numeric, non-labeled values).

### 5.3 Scenario cookbook

#### Smoke — “is it alive?”
**Why:** fastest end-to-end check that clients can connect, handshake, join, receive snapshots, and exchange pings with zero errors.
```bash
cargo run --release -p swarm -- smoke -n 8 --duration-seconds 4 \
  --server ws://127.0.0.1:3000/ws
```
**Look for:** `joined == clients`, `disconnects == 0`, `errors == {}`, snapshot fps ~30, reasonable join/RTT.

#### Steady — sustained baseline load
**Why:** holds a fixed population to measure tick/snapshot stability, bandwidth, RTT, and server metrics under constant load.
```bash
cargo run --release -p swarm -- steady -n 50 --duration-seconds 15 \
  --server ws://127.0.0.1:3000/ws
```
**Look for:** stable ~30 snapshot fps, bounded snapshot size/KBps, no drops/disconnects, tick lateness/duration within budget in `server_metrics`.

#### Ramp — join/queue pressure
**Why:** staggers connections over time to observe join latency under admission pressure and warm-up behavior (not a single thundering herd).
```bash
cargo run --release -p swarm -- ramp -n 100 --duration-seconds 15 --ramp-seconds 10 \
  --server ws://127.0.0.1:3000/ws
```
**Look for:** join latency distribution (p95/p99), whether joins/rooms stabilize, errors under ramp.

#### Burst — connection storm
**Why:** connects all clients at once to stress accept/handshake/join paths and backpressure.
```bash
cargo run --release -p swarm -- burst -n 100 --duration-seconds 5 \
  --server ws://127.0.0.1:3000/ws
```
**Look for:** join success ratio, timeout/connect errors, early disconnects.

#### Multi-room — distribution across rooms
**Why:** verifies clients spread into multiple rooms (capacity/placement) and measures per-room-style aggregate behavior.
```bash
cargo run --release -p swarm -- multi-room -n 50 --expected-rooms 5 --duration-seconds 10 \
  --server ws://127.0.0.1:3000/ws
```
**Look for:** `rooms` list/count meets `expected_rooms`, balanced populations (depends on server caps/config), no errors. Tune server `CELLGAME_MAX_PLAYERS`/room caps to force splits as needed.

### 5.4 Movement and latency variants

**Why:** exercise prediction/correction and different traffic patterns.
```bash
# Movement patterns: orbit (default-like circle), wander (changing directions), straight
cargo run --release -p swarm -- steady -n 50 --pattern wander --duration-seconds 10 \
  --server ws://127.0.0.1:3000/ws

# Simulated client-side input latency/jitter (ms)
cargo run --release -p swarm -- steady -n 50 --input-latency-ms 50 --jitter-ms 30 \
  --duration-seconds 10 --server ws://127.0.0.1:3000/ws
```
**Look for:** RTT/join unaffected by client-side send delay except timing; movement pattern mainly changes simulation/correction behavior.

### 5.5 Cell vs GunLvlUp runs

**Cell (default):** JSON codec by default, cell quick-join/input/snapshots.
```bash
cargo run --release -p swarm -- steady -n 50 --duration-seconds 10 --game cell --codec json \
  --server ws://127.0.0.1:3000/ws
```

**GunLvlUp:** binary/postcard, `GunWorldInit`/`GunSnapshot`, gun input/aim/fire, auto-respawn. CLI forces binary for `--game gun`.
```bash
cargo run --release -p swarm -- smoke -n 8 --duration-seconds 4 --game gun \
  --server ws://127.0.0.1:3000/ws

cargo run --release -p swarm -- steady -n 50 --duration-seconds 10 --game gun --codec binary \
  --server ws://127.0.0.1:3000/ws
```
**Look for:** same success criteria (join, ~30 fps snapshots, 0 errors/disconnects). Compare snapshot bytes/KBps vs cell/JSON. Use `CELLGAME_REPORT` to capture artifacts.

**Known/expected constraints:** 500-client and high-entity targets (e.g. ~100 tanks / 10k bullets / dense polygons) may require specific server tuning/scenarios and may exceed local host/time budgets—treat as measured experiments and document limits.

### 5.6 Saving and reading reports

```bash
CELLGAME_REPORT=./out/gun-steady-50.json cargo run --release -p swarm -- steady -n 50 \
  --duration-seconds 10 --game gun --server ws://127.0.0.1:3000/ws
```

Key fields: `joined/connected`, `connection_success_ratio`, `join_latency_ms` (p50/p95/p99/max), `snapshot_frames_per_second`, `snapshot_bytes_average`, `snapshot_kib_per_second`, `rtt_ms`, `rooms`, `disconnects`, `errors`, `server_metrics` (e.g. `cellgame_tick_nanoseconds_*`, `cellgame_tick_lateness_nanoseconds_*`, `cellgame_snapshots_dropped_total`, queue depth/counts when present).

---

## 6. In-process example report generators

**Why:** self-contained, repeatable runs that start their own server(s) and emit structured reports (good for baselines/regressions). They pin configs and scenarios in code.

> These examples reflect earlier phases/configs (largely **Cell/JSON, Phase 2/6**) and may need adaptation for Phase 8/GunLvlUp reporting.

### 6.1 Phase 2 server load example
```bash
cargo run --release -p server --example load_report
# Writes docs/reports/phase2-load.json unless CELLGAME_REPORT is set
```
- Scenarios: `single_room_50`, `five_rooms_10` (in-process clients/server, short 3s load).
- Use for historical/baseline comparison of the original JSON path.

### 6.2 Phase 6 swarm load matrix
```bash
cargo run --release -p swarm --example load_report
# Writes docs/reports/phase6-load.json unless CELLGAME_REPORT is set
```
- Runs multiple in-process cases (smoke, ramp, steady, burst, 50-player room, multi-room 5x10, 200-client swarm) with fixed configs/latency patterns.
- Use for repeatable cell-matrix baselines; not parameterized for GunLvlUp.

### 6.3 Phase 6 soak
```bash
CELLGAME_SOAK_SECONDS=1800 cargo run --release -p swarm --example soak_report
# Writes docs/reports/phase6-soak.json unless CELLGAME_REPORT is set (>=10s)
```
- Sustained in-process run (default 30 min), samples RSS (`/proc/self/status`) and server metrics periodically.
- **Why:** detect leaks, queue growth, tick-lateness drift, or drops over time.
- Stability check in example expects no join/disconnect/error failures and bounded RSS growth (<64 MiB) — treat thresholds as example policy.

---

## 7. Docker Compose scenarios

**Why:** production-like single-host topology, reverse proxying, metrics/observability, and optional load container.

### 7.1 Single-host stack
```bash
docker compose up --build
```
- Services: `server`, `gateway` (public WS entry), `client` (nginx static + proxy `/ws,/health,/ready`), `prometheus`, `grafana`, optional `swarm` profile.
- Open: game `http://localhost:8080`, Prometheus `http://localhost:9090`, Grafana `http://localhost:3001` (`admin`/`admin` — change before exposing).
- Same-origin `/ws` means no `?server=` needed in the browser. Stop with `docker compose down` (`-v` to drop volumes).

### 7.2 Multi-backend (scale-out on one host)
```bash
docker compose -f compose.yaml -f compose.multi.yaml up --build
```
- Adds `backend-b`; gateway routes by round-robin or sticky hash on forwarded client IP; falls back if a backend is full.
- Quick join/room ownership/lobby listings are per-backend process (no global directory). Reconnects that can’t return to the owning process are rejected by that topology’s semantics.

### 7.3 Swarm inside Compose
```bash
docker compose --profile load run --rm swarm
# Default command (see compose): smoke --server ws://gateway:3000/ws --clients 8
```
Override command/args as needed for heavier scenarios against `ws://gateway:3000/ws`.

### 7.4 Shutdown/reconnect behavior
- `Ctrl-C` or stop signals: server/gateway stop accepting, broadcast close (1001); clients with valid reconnect tokens retry and rejoin when possible. Slots enter grace then bot-controlled per config.
- Exercise with `docker compose stop server gateway` (or targeted service stops) and observe client state/metrics.

**Environment caveat:** if Docker is unavailable, use the local server + swarm CLI for equivalent load generation; gateway/multi-backend and containerized observability cannot be exercised there.

---

## 8. Browser end-to-end tests (Playwright)

**Why:** validates real browser/WASM behavior (startup, connect/join, multi-client visibility, movement, reconnect flow).

### 8.1 Setup
```bash
cargo build -p server
cargo xtask wasm-build
cd scripts
npm install
```
- Requires Playwright browsers/Chromium and system deps. `browser-smoke.mjs` and `browser-reconnect.mjs` launch headless Chromium with SwiftShader args for headless GPU-less runs.
- **Ports must be free:** smoke uses `3000`/`8000`; reconnect uses `3301`/`3300`/`8310`. Scripts start/stop their own server/gateway/static processes.

### 8.2 Smoke test
```bash
cd scripts && npm run smoke
```
- Starts server + static server, opens two pages, quick-joins, waits for visibility/movement, checks for page errors, writes screenshot/report artifacts (e.g. `docs/reports/phase3-browser.png` per script).
- **Why:** basic browser regression (load/connect/play/move, two clients).

### 8.3 Reconnect test
```bash
cd scripts && npm run reconnect
```
- Starts backend + gateway + static server, joins a room, kills/restarts gateway, expects client to transition through reconnect and return to `Playing` with populated world.
- **Why:** validates reconnect token flow and gateway restart handling in-browser.

---

## 9. Benchmarks and profiling-oriented runs

**Why:** isolate simulation cost and track tick-budget regressions independent of network noise.

```bash
cargo bench -p cell
cargo run -p xtask -- bench-sim
```
Record results alongside hardware/build profile when comparing to targets in [performance.md](performance.md).

---

## 10. Choosing the right scenario

- **“Does anything work?”** -> `cargo test -p ...` / `swarm smoke -n 4`.
- **“Can N clients sustain play?”** -> `swarm steady -n N --duration-seconds 30` (release, tuned server caps/bots).
- **“Can we handle join spikes?”** -> `swarm burst` and `swarm ramp`.
- **“Do we split/fill multiple rooms correctly?”** -> `swarm multi-room` with `--expected-rooms` and matching server `max_players`.
- **“How does GunLvlUp behave under load now?”** -> `swarm --game gun --codec binary` (feasible client counts first; expand carefully).
- **“Is it stable over time?”** -> soak example (long duration) and watch RSS/tick lateness/drops.
- **“Is the deployed topology healthy?”** -> Compose + Prometheus/Grafana + swarm (profile or external) against gateway.
- **“Does the browser actually work?”** -> Playwright smoke/reconnect.

---

## 11. Troubleshooting

- **Clients fail to join / time out:** check server is running, `--server` URL matches bind/port, `CELLGAME_MAX_CONNECTIONS`/`CELLGAME_MAX_ROOMS` not exceeded, firewall/port forwarding correct.
- **No server metrics in report:** `/metrics` unreachable from swarm host or scrape failed; try `--no-server-metrics` to isolate, or verify HTTP endpoint.
- **Unexpected bot load:** set `CELLGAME_BOT_FILL_TARGET=0` for client-only measurements.
- **Browser can’t connect in dev:** include `?server=ws://localhost:3000/ws` (or correct host/port); ensure server bound to reachable interface.
- **Browser scripts fail immediately:** ports in use, missing `target/debug/server` or `dist/`, or Playwright/Chromium deps missing.
- **Docker commands unavailable:** run local process scenarios; document results as non-containerized.
- **High-entity/500-client goals not met locally:** reduce scale to feasible numbers, capture metrics, and record environment limits rather than assuming targets are reachable on this host.

---

## 12. Related docs

- [README.md](../README.md) — quick start
- [testing.md](testing.md) — test strategy and phase gates
- [performance.md](performance.md) — budgets and load matrix
- [deployment.md](deployment.md) — Compose, gateway, ops endpoints
- [security.md](security.md) — exposure checklist and limits
- [protocol.md](protocol.md), [netcode.md](netcode.md) — wire/runtime behavior
- [games/cell.md](games/cell.md), [games/gunlvlup.md](games/gunlvlup.md) — game-specific behavior
