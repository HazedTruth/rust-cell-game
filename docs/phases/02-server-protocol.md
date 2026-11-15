# Phase 2: Server and Protocol

- Status: Not started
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
- A JSON performance report at 50 players and multiple rooms.

## Tasks

- [ ] Implement protocol message types and validation.
- [ ] Implement `JsonCodec` and golden encode/decode fixtures.
- [ ] Implement handshake validation:
  - protocol version
  - content version
  - codec ID
  - name and color
- [ ] Implement WebSocket connection handling with axum/tokio.
- [ ] Implement a room manager:
  - create room
  - assign player
  - find room for quick join
  - close idle rooms
- [ ] Implement the worker pool:
  - assign rooms to workers
  - 30 Hz deadline scheduler
  - tick lateness metrics
- [ ] Implement room state:
  - slots and cells
  - input queues
  - per-connection outbound queues
  - tick loop calling `cell`
- [ ] Implement `Welcome` and `WorldInit` on join.
- [ ] Implement snapshots:
  - all live cells
  - food additions and removals
  - acknowledged input sequence
  - keyframe policy
- [ ] Implement input sequencing and validation.
- [ ] Implement quick join policy for MVP:
  - select an available public room
  - create a new room when none are available
- [ ] Implement heartbeat and timeout handling.
- [ ] Implement structured logging with connection and room IDs.
- [ ] Implement metrics:
  - room count
  - tick duration and lateness
  - queue depth and drops
  - snapshot bytes
  - connections and joins
- [ ] Implement server-side message and rate limits.
- [ ] Implement slow-client handling:
  - bounded outbound queue
  - drop stale snapshots
  - keyframe recovery
- [ ] Build a headless integration client for tests.
- [ ] Write integration tests:
  - handshake success/failure
  - quick join
  - world init
  - movement
  - food eating and deltas
  - room isolation
  - slow-client recovery
- [ ] Benchmark JSON at 50 players:
  - tick time
  - snapshot size
  - per-client bandwidth
- [ ] Run five rooms concurrently and report worker behavior.

## Acceptance Criteria

- Multiple clients connect over WebSocket and join rooms.
- Clients receive world init and snapshots and can move cells.
- Food deltas keep clients consistent.
- Clients in different rooms cannot see each other.
- Slow clients do not stall room ticks.
- Version and codec mismatches are rejected cleanly.
- Metrics expose the data needed by [performance.md](../performance.md).
- A 50-player JSON room meets the documented tick and bandwidth targets or produces a documented revision.
- Five rooms run concurrently without one room starving another.

## Testing

- Codec round-trip and golden tests.
- Server integration tests with real sockets.
- Room isolation and capacity tests.
- Slow-client and keyframe recovery tests.
- Load smoke test with headless clients.
- Metrics assertions where practical.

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
