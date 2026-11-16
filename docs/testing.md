# Testing

## Strategy

Testing is layered so failures are localized:

1. **Unit tests** for pure logic and tuning.
2. **Determinism tests** for the simulation.
3. **Protocol tests** for message and codec compatibility.
4. **Netcode tests** for prediction, reconciliation, and dead reckoning.
5. **Integration tests** with real WebSocket clients and server rooms.
6. **End-to-end tests** for lobby, join, takeover, and reconnect flows.
7. **Performance tests** and load scenarios.
8. **Soak tests** for leaks and long-running stability.
9. **WASM smoke tests** for the browser build.

Tests must be runnable locally and in CI. Performance and soak tests may run nightly or manually.

## Planned Commands

Commands will be finalized as the workspace grows.

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo build -p client --target wasm32-unknown-unknown
cargo run -p xtask -- wasm-build
cargo build -p server
(cd scripts && npm install && npm run smoke)
cargo run -p swarm -- --scenario <name>
cargo bench
```

Notes:

- Native tests are the default. WASM tests are limited to what runs in a browser or wasm runtime.
- The devcontainer installs the Rust toolchain and native Bevy build dependencies.
- CI must cache Rust builds and WASM tooling to stay fast.

## Unit Tests

### Cell simulation

- Mass/radius conversion.
- Speed curve bounds.
- Movement and world-bound clamping.
- Food consumption and mass gain.
- Cell eat ratio and overlap rules.
- Death and respawn timers.
- Food replenishment does not exceed target counts.
- Leaderboard ordering and ties.
- Input normalization and invalid input rejection.

### Bots

- Threat detection and flee decisions.
- Target selection boundaries.
- Difficulty parameters affect decisions as intended.
- Bots never mutate state outside the input interface.

### Protocol

- Round-trip encode/decode for every message.
- Golden JSON fixtures for stable representation.
- Unknown fields and missing optional fields behave as documented.
- Invalid sizes, values, and enum tags are rejected.
- Version and codec mismatch produce the correct error.
- Reconnect token handling does not log secrets.

### Client logic

- Prediction step matches the server step for the same input.
- Reconciliation replays only unacknowledged inputs.
- Dead reckoning horizon and correction thresholds.
- Removal of dead/despawned entities.
- Leaderboard and HUD state updates.

## Determinism Tests

- Create a world with a fixed seed and scripted inputs.
- Run N ticks and compute a state hash.
- Verify the same seed and inputs produce the same hash across runs.
- Verify that changing inputs changes the hash.
- Cover food consumption, cell eating, deaths, and respawns.
- Keep a small recorded replay fixture for regression.

Cross-platform determinism is not required. The server is authoritative, and the client only predicts its own cell.

## Protocol Tests

- Maintain golden fixtures for JSON messages.
- Run the same logical fixtures through every supported codec.
- Fuzz message decoding when a fuzzing harness exists.
- Assert that malformed input never panics the server.
- Verify server error responses and close behavior.
- Verify message size and rate limits.

## Integration Tests

Use a real server bound to an ephemeral port and headless WebSocket test clients.

Cases:

- Handshake success and failure.
- Quick join creates or selects a room.
- World init contains expected cells and food.
- Snapshot progression advances ticks.
- Input moves the player's cell.
- Eating food changes mass and produces food deltas.
- Cell death and respawn.
- Multiple clients in one room see each other.
- Room isolation: clients in different rooms do not see each other.
- Slow client: queue overflow drops snapshots and recovery works.
- Server shutdown closes rooms cleanly.

## End-to-End Tests

- Create public lobby, join, start, play.
- Private lobby requires the correct code.
- Human-only lobby never spawns bots.
- Quick join fills a public room before creating a new one.
- Human replaces a bot and preserves the cell.
- Human disconnects, grace expires, bot takes over.
- Human reconnects during grace and resumes control.
- Protocol/content version mismatch is rejected.
- Room cap and lobby capacity are enforced.

## Load and Soak Tests

Scenarios are defined in [performance.md](performance.md).

- Use the swarm crate to create real protocol clients.
- Validate that clients join, move, and receive snapshots.
- Measure tick lateness, dropped snapshots, bandwidth, and memory.
- Run a 30-minute soak at target load.
- Check for entity leaks, queue growth, and unbounded memory.
- Compare results with the previous baseline and record them in the phase report.

## WASM Tests

- Build the client for `wasm32-unknown-unknown`.
- Serve the build and verify startup in a browser.
- Smoke test load, connect, quick join, two-client visibility, and movement with `scripts/browser-smoke.mjs`.
- Server integration tests cover death and respawn; scripted browser death/respawn is a Phase 6 follow-up.
- Track build size and startup time.
- Keep native tests as the primary logic coverage; use browser smoke tests for integration.

## CI Gates

Pull requests must pass:

- Formatting.
- Clippy with warnings denied.
- Workspace tests.
- Protocol golden tests.
- WASM build.
- Content validation, once content exists.

Nightly or scheduled jobs:

- Performance benchmarks with threshold comparisons.
- Swarm scenarios.
- Soak tests.
- Fuzzing.

Performance tests should fail only on significant regressions with recorded baselines, not on noisy micro-variation.

## Fixtures and Tools

- Deterministic world seeds.
- Recorded input replays for determinism and netcode tests.
- Golden protocol messages.
- Synthetic load scenarios.
- A test-only headless client that can act quickly or with simulated latency.

Fixtures must be small enough to review and stable enough to diff intentionally.

## Phase Gates

| Phase | Required Tests |
| --- | --- |
| 0 | CI, formatting, clippy, workspace check, WASM target build |
| 1 | Sim unit tests, determinism, benchmark baseline |
| 2 | Protocol goldens, server integration, room isolation, slow-client recovery |
| 3 | Prediction/reconciliation, dead reckoning, browser smoke test |
| 4 | Bot decisions, takeover, reconnect grace |
| 5 | Lobby permissions, quick join, human-only behavior |
| 6 | Swarm scenarios, latency simulation, load report |
| 7 | Multi-process, soak, metrics, reconnect, deployment smoke test |
| 8 | GunLvlUp-specific protocol, content validation, heavy load |

## Open Questions

- Exact benchmark threshold variance allowed in CI.
- Whether browser automation is required for every PR or only scheduled runs.
- Whether protocol fuzzing runs in CI or nightly.
- How long soak tests run in the default workflow.
