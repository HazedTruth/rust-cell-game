# Architecture

## Overview

The system is an authoritative multiplayer game server with a Rust/WASM browser client.

```text
Browser                          Server process
+-------------------+            +--------------------------------------+
| Bevy client (WASM)|  WebSocket | tokio/axum connection tasks          |
| - prediction      |<---------->|        |                             |
| - dead reckoning  |   JSON     |        v                             |
| - rendering/UI    |            | room manager + matchmaking           |
+-------------------+            |        |                             |
                                 |        v                             |
+-------------------+            | worker thread pool                   |
| Native dev client |            |  +--------+  +--------+  +--------+  |
| (same code)       |            |  | Room A |  | Room B |  | Room C |  |
+-------------------+            |  | cell   |  | cell   |  | cell   |  |
                                 |  | sim    |  | sim    |  | sim    |  |
+-------------------+            |  +--------+  +--------+  +--------+  |
| Swarm clients     |            +--------------------------------------+
| (headless)        |                         | metrics/logs
+-------------------+                         v
                                   Prometheus / logs / traces
```

The client and server share the `cell` simulation crate. The server uses it for the authoritative tick; the client uses the movement step for local prediction.

For multi-host or multi-process deployments, a lightweight gateway sits in front of the server processes. It terminates the public WebSocket connection, selects a backend from a process registry, and forwards frames unchanged. Room ownership remains local to the selected process; the gateway does not decode game messages.

## Workspace Layout

```text
crates/
  protocol/   # ClientMessage, ServerMessage, Codec trait, JSON codec
  cell/       # cell world, entities, rules, tuning, shared movement step
  bot/        # cell bot controllers, difficulty presets, latency simulation
  server/     # WebSocket server, rooms, worker pool, takeover, matchmaking, gateway binary
  client/     # Bevy app, transport, prediction, rendering, menus, lobbies
  swarm/      # headless clients, scenarios, load reporting
xtask/        # wasm packaging, content checks, benchmark and load wrappers
```

Dependency direction:

```text
protocol <- cell <- bot
    ^         ^
    |         |
    +---- server
    +---- client
    +---- swarm

xtask -> any crate (build/test orchestration only)
```

`cell` must not depend on tokio, axum, Bevy, or WebSocket libraries. This keeps the simulation portable to the WASM client and reusable by bots.

## Server Runtime

### Responsibilities

- Accept WebSocket connections and perform handshakes.
- Authenticate nothing in the MVP; assign anonymous player identities.
- Route players to rooms via quick join or lobby membership.
- Apply lobby access rules.
- Run authoritative room ticks at 30 Hz.
- Send per-player snapshots with backpressure control.
- Manage bots, takeover, disconnect grace, and reconnect tokens.
- Enforce connection, room, message-size, and rate limits.
- Notify clients with a close frame and drain player slots during graceful shutdown.
- Expose health, readiness, and metrics endpoints.

### Tokio and Worker Threads

Tokio handles all socket I/O and timers. It does not execute simulation ticks directly.

- A fixed pool of OS worker threads owns rooms.
- Each room is assigned to exactly one worker at a time.
- A worker steps its rooms on a 30 Hz deadline schedule.
- A room that overruns its budget delays only the rooms on the same worker; tick lateness is measured and reported.
- Rooms can be moved between workers during low activity if needed later, but not while ticking.

The MVP starts with one worker per available CPU core, capped by configuration. This is the "room-per-task" model: rooms are independent tasks distributed across workers, and each room's simulation is single-threaded.

### Room Lifecycle

1. Created by quick join or lobby start.
2. Assigned a `RoomId`, `GameKind::Cell`, world config, and worker.
3. Accepts slots (human or bot).
4. Ticks continuously while active.
5. Becomes idle when empty or only bots remain beyond a configured timeout.
6. Is shut down and removed; metrics are recorded.

### Gateway and Multi-Process Routing

`crates/server/src/registry.rs` models the backend process pool used by the `gateway` binary. The gateway reads `CELLGAME_BACKENDS`, tracks active connection leases, and exposes capacity through `/ready`.

- Connections without client address headers are distributed round robin.
- Connections behind a proxy are hashed by `X-Forwarded-For` or `X-Real-Ip`, so browser reconnects normally return to the backend process that issued the reconnect token.
- Full backends are skipped; if every backend is full, the gateway returns `503`.
- Room creation, lookup, and ownership remain inside each backend's `RoomManager`. There is no global room directory; multi-process mode is intended for a single host, not multi-region matchmaking.

The Compose stack uses nginx for static client files and reverse-proxying `/ws`, the gateway for process routing, and one or more server processes as backends.

### Input and Output Paths

- Each room has a bounded inbound command queue. Connections queue commands without waiting for a tick.
- Each connection has a bounded outbound snapshot queue.
- The room reads queued inputs at the start of a tick.
- Snapshot generation creates one encoded message per player based on that player's acknowledged tick and view.
- If the outbound queue is full, the current snapshot is dropped, the client is marked for keyframe recovery, and ticks never wait on a network client.
- Metrics record dropped snapshots and aggregate outbound queue depth; per-connection labels can be added later.

### Tick Order (Cell)

1. Drain inputs and apply to human-controlled slots.
2. Run bot think steps for bot-controlled slots (at a lower think rate than the tick).
3. Apply movement to all cells.
4. Resolve cell-food collisions and update mass.
5. Resolve cell-cell collisions and eating.
6. Process deaths and respawn timers.
7. Replenish food toward the target count.
8. Update leaderboard data at a lower frequency.
9. Build snapshots and hand them to connection queues.
10. Record tick metrics.

The implementation may fuse steps, but the order must be deterministic and documented in `crates/cell`.

## Simulation

The `cell` crate contains:

- World configuration: bounds, food target, tick rate, mass/speed/eat constants.
- Entity storage with generational IDs.
- Food and cell state.
- A uniform spatial grid for neighbor queries.
- Rules for movement, eating, death, and respawn.
- A pure movement step shared with client prediction.
- Snapshot data structures consumed by `protocol`.

The simulation uses a seeded RNG. Given the same initial state, inputs, and seed, a server tick sequence must reproduce the same state hash. Determinism is required for tests and replays, not for cross-platform lockstep.

## Protocol and Codec

`protocol` defines serializable message types and a codec boundary:

```rust
pub trait ServerCodec: Send + Sync {
    fn id(&self) -> CodecId;
    fn frame_kind(&self) -> FrameKind;
    fn encode(&self, message: &ServerMessage) -> Result<Vec<u8>, CodecError>;
    fn decode(&self, bytes: &[u8]) -> Result<ClientMessage, CodecError>;
}
```

- The MVP implementation uses `serde_json` and WebSocket text frames.
- A future binary implementation will use `postcard` or a comparable compact format and binary frames.
- The handshake carries the protocol version and codec ID.
- The server may support both codecs during migration.
- Message definitions must not rely on JSON-specific behavior.

See [protocol.md](protocol.md).

## Client

The `client` crate is a Bevy application that builds natively for development and for `wasm32-unknown-unknown` for the browser.

### States

- `MainMenu`
- `Connecting`
- `Reconnecting`
- `QuickJoin`
- `LobbyBrowser`
- `LobbyRoom`
- `Playing`
- `Dead`

### Plugins/Modules

- `transport`: non-send WebSocket state, handshake/join, frame handling, input clock, disconnect detection, and token-based reconnect retries.
- `netcode`: message-derived world state, input sequencing, local prediction/reconciliation, and remote dead reckoning.
- `profile`: name and color selection.
- `render`: world, food, cells, names, camera follow, and mass-based zoom.
- `ui`: menu, connecting/quick-join screens, HUD, leaderboard, and death screen.

The client uses the same `cell` movement step as the server for local prediction. Rendering reads predicted local state and dead-reckoned remote state. There is no interpolation buffer. Bevy's `NonSend` resource is used for `ewebsock` because its sender and receiver are not `Send + Sync` on all targets.

### Native Development

The native client talks to the local server over the same WebSocket protocol. A native build avoids the WASM rebuild loop for most gameplay and UI work.

### WASM Packaging

Phase 0 validates the toolchain. Phase 3 produces the browser build and serves it from the server or a separate static container. WASM size and startup time are tracked as performance metrics.

## Bots

`bot` contains cell AI:

- Perception from the room's public simulation view.
- Target selection: food, smaller cells, or fleeing larger cells.
- Movement decisions at a lower frequency than the simulation tick.
- Difficulty presets controlling reaction time, decision noise, and aggression.
- Optional simulated latency and input jitter.

Bots do not access private server state directly; they consume the same view a player would receive, within the room process. Swarm clients are separate processes/tasks that speak the real protocol.

## Slots, Controllers, and Takeover

A room has slots. Each slot owns at most one cell.

```text
Slot
  id
  cell_id
  controller = Human { connection, last_input_seq, grace } | Bot { brain }
```

Rules:

- Joining a room with an available bot-controlled slot replaces the bot controller with a human controller. The cell and its state are preserved.
- Joining a room with no available slot creates a new slot and cell if capacity allows.
- On human disconnect, the slot enters a grace period.
- Reconnecting with the correct token during grace restores human control.
- If grace expires, the slot becomes bot-controlled and the cell continues playing.
- In human-only rooms, bot takeover is disabled; the slot's cell is removed or the slot is released according to room policy.

## Lobbies and Matchmaking

- A lobby has an ID, short invite code, name, visibility, human-only flag, max players, game kind, and slot roster.
- Public lobbies appear in the lobby browser.
- Private lobbies are joinable only by invite code.
- Quick join prefers a public room with space and acceptable bot status; otherwise it creates a new room with the default bot fill policy. Rooms started from a lobby are reserved for their members and are not quick-join candidates.
- Human-only rooms never create or retain bots.
- Rooms report capacity and state to the matchmaker. The MVP keeps this in-process; multi-process registration is a Phase 7 concern.

## Determinism and Time

- Fixed 30 Hz tick with a monotonic deadline scheduler.
- Simulation time is an integer tick counter, not wall-clock time.
- Bot think rates and leaderboard updates are derived from tick counts.
- Wall-clock time is used only for deadlines, timeouts, metrics, and connection handling.

## Security and Limits

- Server-authoritative movement, eating, and respawn.
- Validate message size, field ranges, input rate, and lobby permissions.
- Rate-limit connections and messages.
- Cap room size, entity counts, and per-connection queues.
- Never trust client-provided mass, position, or ownership.
- Anonymous identities in the MVP; reconnect tokens are secrets and are not logged.

## Future GunLvlUp Refactor Points

The MVP is intentionally cell-specific. When GunLvlUp starts, the following seams become traits/registries:

| Current | Future |
| --- | --- |
| `Room` owns `cell::World` directly | `Room` owns `Box<dyn GameSim>` created by a game plugin |
| `ClientMessage`/`ServerMessage` are cell-specific | Per-game message modules plus a shared envelope |
| Bevy systems register directly for cell | A game client plugin registers states/systems per game |
| `bot::cell` AI | A `BotBrain` trait with cell and GunLvlUp implementations |
| Swarm scenario hardcodes cell | Scenario driver selected by game kind |
| JSON codec only | JSON and binary codecs selected by handshake |

These are documented now so cell code stays modular, not to implement them early.

## Deployment Topology (Target)

Local and Compose:

```text
+------------------+      +------------------+      +------------------+
| client static    |      | server           |      | swarm            |
| (WASM + assets)  |----->| :8080 WS + HTTP  |<-----| headless clients |
+------------------+      +------------------+      +------------------+
                                   |
                          +--------+--------+
                          | Prometheus/Grafana|
                          +-------------------+
```

Phase 7 adds a reverse proxy/TLS option, multi-process room registration, and a documented single-host deployment. The room protocol and state remain server-authoritative regardless of topology.
