# Phase 6: Load and Bot Levels

- Status: Complete
- Depends on: Phase 5
- Unblocks: Phase 7

## Goal

Prove the server under sustained load, provide configurable bot levels, and document the JSON performance limits.

## Scope

- Server-side bot difficulty and latency simulation.
- Optional browser bot mode.
- Headless swarm client scenarios.
- Load reports.
- Queue, tick, bandwidth, and memory measurements.
- JSON capacity limits.

## Out of Scope

- Binary protocol implementation.
- AOI/delta cell compression.
- Multi-process scaling.
- GunLvlUp load scenarios.

## Deliverables

- Configurable bot difficulty presets exposed to server configuration and lobbies.
- Bot latency simulation.
- Swarm scenarios: ramp, steady, burst, multi-room.
- Load reports with hardware and build details.
- Documented JSON room caps and bandwidth.
- Fixes for any leaks or stalls found under load.
- Optional browser bot mode if prioritized.

## Tasks

- [x] Implement bot difficulty configuration:
  - Easy
  - Normal
  - Hard
  - Expert
- [x] Expose difficulty settings to room/lobby configuration.
- [x] Implement simulated bot latency:
  - delayed perception
  - delayed inputs
  - jitter
- [ ] Implement optional browser bot mode:
  - drive the local client through the normal input path
  - expose a development flag or menu option
  - document limitations
  - Deferred: optional and not prioritized; server bots and headless swarm clients cover the input path.
- [x] Implement swarm client scenarios:
  - ramp from 0 to N clients
  - steady N clients
  - burst joins
  - multiple rooms
- [x] Implement swarm input generation:
  - movement patterns
  - optional latency profiles
- [x] Collect client-side metrics:
  - connection success
  - join time
  - snapshot rate
  - RTT or message latency
  - errors/disconnects
- [x] Collect server metrics during scenarios.
- [ ] Run and record:
  - [x] 50-player JSON room
  - [x] 200-client swarm
  - [x] 5-room multi-room load
  - [x] 30-minute soak
- [x] Analyze tick lateness, queue depth, bandwidth, CPU, and memory.
- [x] Identify and fix:
  - leaks
  - unbounded queues
  - tick stalls
  - unnecessary allocations
- [x] Document JSON limits and when the binary codec is required.
- [x] Produce a load report linked from this phase.
- [x] Update performance targets with measured results.

## Acceptance Criteria

- Bot difficulty presets produce observably different behavior.
- Simulated latency works for server bots without affecting other rooms.
- Swarm clients connect, join, move, and receive snapshots.
- A 200-client swarm runs without server failure or unbounded resource growth.
- A 30-minute soak completes with stable memory and tick lateness.
- Five rooms run concurrently under load.
- A load report documents scenarios, hardware, results, and limits.
- JSON room caps are documented and enforced.
- Any budget misses have a documented mitigation plan.


## Implementation Notes

- Protocol version is now `3`. `LobbyRequest::Create`, `LobbySummary`, and `LobbyStateData` carry `bot_difficulty`.
- Bot presets are `Easy`, `Normal`, `Hard`, and `Expert`. `Normal` maps to the existing medium preset; configuration and text parsing also accept `medium` as an alias.
- `BotBrain::with_latency` delays perception and outgoing inputs independently, adds optional jitter, and keeps the existing zero-latency path unchanged.
- Server settings are exposed through `ServerConfig` and environment variables: `CELLGAME_BOT_DIFFICULTY`, `CELLGAME_BOT_PERCEPTION_LATENCY_MS`, `CELLGAME_BOT_INPUT_LATENCY_MS`, `CELLGAME_BOT_JITTER_MS`, plus the existing population settings.
- Lobby hosts can select difficulty in the browser; `D` cycles the preset for newly created lobbies, and the selected preset is shown in the lobby summary and room.
- The swarm crate provides smoke, ramp, steady, burst, and multi-room scenarios with orbit, wander, and straight movement patterns plus optional input latency and jitter.
- Client metrics cover connections, joins, join latency, snapshot rate, snapshot bandwidth, RTT, errors, disconnects, and room distribution. Optional Prometheus scraping adds server tick, queue, and drop metrics.
- Fix: simultaneous quick joins now serialize the find-or-create decision. Without the join lock, a burst could race past room lookup and create one room per client until `max_rooms` was exhausted.
- Fix: swarm clients ping every two seconds so scheduler wobble cannot place two pings inside the server's fixed one-second rate window.
- Load report: [Phase 6 load report](../reports/phase6-load.md), raw [JSON](../reports/phase6-load.json), and [soak samples](../reports/phase6-soak.json).
- The 30-minute soak held 50 clients in one room: 50/50 joined with no errors, RSS plateaued around 25-26 MiB and returned to 12.5 MiB after clients left, queue depth stayed at most one message, tick lateness peaked at 1.11 ms, and no snapshots were dropped.
- Optional browser bot mode was deferred. It is not required for Phase 6 acceptance; the local client still supports manual difficulty selection and the swarm exercises the same input path headlessly.

## Testing

- `cargo test --workspace` passes, including bot difficulty/latency tests, room/lobby difficulty plumbing, the WebSocket suite, and the new swarm scenario integration test.
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` and `cargo fmt --all --check` pass.
- `cargo run --release -p swarm --example load_report` produced the recorded load matrix.
- `CELLGAME_SOAK_SECONDS=1800 cargo run --release -p swarm --example soak_report` produced the soak report.
- Browser smoke test with two Playwright clients against protocol version 3 completed with both clients playing, movement working, and zero console errors.

- Automated swarm scenarios with pass/fail thresholds.
- Soak test with leak detection.
- Metrics assertions for queue depth and drops.
- Manual playtest with mixed human and bot difficulty.
- Bot behavior sanity tests.

## Risks

- Swarm clients may become the bottleneck instead of the server.
- JSON bandwidth may cap load before server CPU does.
- Browser bot mode may distort performance measurements.
- Soak runs may surface rare race or cleanup bugs.
- Local development hardware may not represent deployment hardware.

## References

- [Performance](../performance.md)
- [Cell Game](../games/cell.md)
- [Testing](../testing.md)
- [Architecture](../architecture.md)
