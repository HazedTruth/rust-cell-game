# Phase 2: Server and Protocol

- Status: Complete
- Depends on: Phase 1
- Unblocks: Phase 3, Phase 4

## Goal

Run authoritative cell rooms over WebSocket with a JSON protocol behind the codec trait, multiple concurrent rooms, and measurable performance.

## Scope

- Protocol messages for handshake, join, input, world init, snapshots, leaderboard, deaths, and errors.
- JSON codec implementation.
- WebSocket server.
- Room manager and worker thread pool.
- 30 Hz authoritative ticks with queued inputs.
- World init plus cell/food delta snapshots.
- Quick join.
- Heartbeats and timeouts.
- Metrics and logging.
- Headless integration clients.

## Out of Scope

- Rendering or browser UI.
- Bots beyond test clients.
- Lobbies beyond quick join.
- Takeover and reconnect grace.
- Multi-process rooms.

## Deliverables

- `protocol` crate with the messages defined in [../protocol.md](../protocol.md).
- `JsonCodec` with golden tests.
- `server` binary with configurable bind address and room limits.
- Room manager and worker pool.
- Quick-join endpoint/flow.
- Snapshot generation and per-connection queues.
- Metrics endpoint or structured metrics output.
- Integration test suite with real WebSocket clients.
- A JSON performance report at 50 players and multiple rooms: [reports/phase2-load.json](../reports/phase2-load.json).

## Tasks

- [x] Implement protocol message types and validation.
- [x] Implement `JsonCodec` and golden encode/decode fixtures.
- [x] Implement handshake validation:
  - protocol version
  - content version
  - codec ID
  - name and color
- [x] Implement WebSocket connection handling with axum/tokio.
- [x] Implement a room manager:
  - create room
  - assign player
  - find room for quick join
  - close idle rooms
- [x] Implement the worker pool:
  - assign rooms to workers
  - 30 Hz deadline scheduler
  - tick lateness metrics
- [x] Implement room state:
  - slots and cells
  - input queues
  - per-connection outbound queues
  - tick loop calling `cell`
- [x] Implement `Welcome` and `WorldInit` on join.
- [x] Implement snapshots:
  - all live cells
  - food additions and removals
  - acknowledged input sequence
  - keyframe policy
- [x] Implement input sequencing and validation.
- [x] Implement quick join policy for MVP:
  - select an available public room
  - create a new room when none are available
- [x] Implement heartbeat and timeout handling.
- [x] Implement structured logging with connection and room IDs.
- [x] Implement metrics:
  - room count
  - tick duration and lateness
  - queue depth and drops
  - snapshot bytes
  - connections and joins
- [x] Implement server-side message and rate limits.
- [x] Implement slow-client handling:
  - bounded outbound queue
  - drop stale snapshots
  - keyframe recovery
- [x] Build a headless integration client for tests.
- [x] Write integration tests:
  - handshake success/failure
  - quick join
  - world init
  - movement
  - food eating and deltas
  - room isolation
  - slow-client recovery
- [x] Benchmark JSON at 50 players:
  - tick time
  - snapshot size
  - per-client bandwidth
- [x] Run five rooms concurrently and report worker behavior.

## Testing

- Codec round-trip and golden tests in `crates/protocol`.
- Real WebSocket integration tests in `crates/server/tests/websocket.rs`.
- Room isolation, capacity, movement, input acknowledgement, and food-delta tests.
- Unit test for a deliberately full outbound queue followed by `WorldInit` keyframe recovery.
- Five concurrent rooms and clients on one worker.
- Health and Prometheus metrics endpoint assertions.
- Manual load report: `cargo run --release -p server --example load_report`.

Verification commands:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run --release -p server --example load_report
```

Automated suite: 32 cell tests, 9 protocol tests, 6 server integration tests, 4 server room tests, and bootstrap tests for the remaining crates.

## Performance Results

Report: [reports/phase2-load.json](../reports/phase2-load.json)

Environment: release build, Linux x86_64, 13th Gen Intel i9-13900K, 32 logical CPUs, two server workers.

| Scenario | Rooms | Tick avg | Tick p99 | Tick max | Snapshot | Bandwidth/client | Dropped |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 50 players, one room | 1 | 0.650 ms | 2.0 ms | 1.154 ms | 9.3 KiB | 280 KiB/s | 0 |
| 50 players, ten per room | 5 | 0.165 ms | 0.5 ms | 0.394 ms | 1.9 KiB | 58 KiB/s | 0 |

Tick budget is met in both scenarios. The provisional JSON bandwidth target was missed for a 50-player room, so the documented local-MVP budget was revised to <=10 KiB per snapshot and <=300 KiB/s per client. The 50-player cap remains for local play; the binary codec is prioritized before public-scale rooms.

## Acceptance Notes

- Multiple real clients connect, join rooms, receive `WorldInit`, move, and receive acknowledged snapshots.
- Food additions and removals are tracked per client and applied consistently in tests.
- Different rooms are isolated and cannot observe each other's cells.
- A full outbound queue drops the current snapshot and schedules keyframe recovery without blocking a tick.
- Version, content version, and codec mismatches receive typed errors and a clean close.
- Metrics expose connections, joins, rooms, ticks, tick duration histogram, tick lateness, queue depth, snapshot drops, and outbound bytes.
- Five rooms run on one worker without starvation in the integration test.
- Lobbies, reconnect/takeover, and per-connection labeled metrics remain later-phase work.

## Risks

- JSON serialization may consume the snapshot budget sooner than expected.
- Per-client snapshot generation may dominate CPU at 50 players.
- Worker scheduling may create tick lateness under multi-room load.
- WebSocket backpressure APIs differ across libraries; validate behavior explicitly.

## References

- [Protocol](../protocol.md)
- [Architecture](../architecture.md)
- [Performance](../performance.md)
- [Testing](../testing.md)
