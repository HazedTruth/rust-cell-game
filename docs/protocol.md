# Protocol

## Transport

- WebSocket over TCP.
- One connection per player.
- Client to server and server to client use the same connection.
- The MVP uses JSON text frames.
- A future binary codec uses binary frames.
- The WebSocket path and port are configuration values; local defaults are defined in Phase 2.

## Handshake

The first client message must be `Hello`.

1. Client connects.
2. Client sends `Hello` with protocol version, codec, name, and color.
3. Server validates version, codec, and name/color bounds.
4. Server responds with `Welcome` or closes with an error.
5. Client sends a join request (`QuickJoin` or a lobby action).
6. Server responds with lobby state or world initialization.

A connection that does not complete the handshake within a timeout is closed. A protocol or codec mismatch must produce a clear error and a clean close.

## Codec Boundary

All messages are defined in the `protocol` crate independently of the serialization format. The codec trait isolates encoding.

```rust
pub enum CodecId {
    Json,
    Postcard,
}

pub enum FrameKind {
    Text,
    Binary,
}

pub trait ServerCodec: Send + Sync {
    fn id(&self) -> CodecId;
    fn frame_kind(&self) -> FrameKind;
    fn encode(&self, message: &ServerMessage) -> Result<Vec<u8>, CodecError>;
    fn decode(&self, bytes: &[u8]) -> Result<ClientMessage, CodecError>;
}

pub trait ClientCodec: Send + Sync {
    fn id(&self) -> CodecId;
    fn frame_kind(&self) -> FrameKind;
    fn encode(&self, message: &ClientMessage) -> Result<Vec<u8>, CodecError>;
    fn decode(&self, bytes: &[u8]) -> Result<ServerMessage, CodecError>;
}
```

Rules:

- The MVP implements `JsonCodec` with `serde_json`.
- Message structs may use serde derives, but no field may depend on JSON-specific encoding behavior.
- Optional fields must have explicit defaults.
- Floats must not rely on NaN/Infinity.
- Enum representations must be stable and documented.
- Golden tests exercise both encode and decode.
- Binary migration adds a `PostcardCodec` and handshake negotiation; it does not rewrite message semantics.

## Versioning

- `PROTOCOL_VERSION` is a single integer for the MVP. The current version is `3`; version 3 added `bot_difficulty` to lobby create, summary, and state messages.
- `CONTENT_VERSION` identifies cell tuning and, later, game content.
- `Hello` includes both versions and the codec ID.
- The server rejects incompatible versions with `Error { code: VersionMismatch, ... }`.
- Additive fields are allowed only when older clients can ignore them safely or when the version is bumped.
- During a migration window, the server may support multiple codecs and versions; the welcome message confirms the selected codec.

## Message Types

These are planned shapes. Field names and exact representations will be finalized in Phase 2 with golden fixtures.

### Client to Server

```rust
enum ClientMessage {
    Hello {
        protocol_version: u16,
        content_version: u16,
        codec: CodecId,
        name: String,
        color: Color,
    },
    Join(JoinRequest),
    Input {
        seq: u32,
        move_dir: Vec2,
    },
    Respawn,
    Leave,
    Lobby(LobbyRequest),
    Ping {
        client_time_ms: u64,
    },
}

enum JoinRequest {
    QuickJoin,
    Reconnect { token: String },
    LobbyByCode { code: String },
}

enum LobbyRequest {
    List,
    Create {
        name: String,
        visibility: Visibility,
        human_only: bool,
        max_players: u16,
        bot_difficulty: BotDifficulty,
    },
    Join { lobby_id: LobbyId },
    JoinByCode { code: String },
    Leave,
    Ready { ready: bool },
    Start,
}
```

Notes:

- `move_dir` is a direction vector with length <= 1. The server clamps or rejects invalid magnitudes.
- `seq` is monotonic and starts at 1 for a client process. It stays increasing across respawns and reconnects; the server accepts any first sequence greater than zero and rejects stale sequences.
- Clients send input at a rate configured by the server, expected to be 30 Hz in the MVP.
- The MVP has no fire or split actions.
- Lobby messages may be handled before a player is in a room.

### Server to Client

```rust
enum ServerMessage {
    Welcome {
        player_id: PlayerId,
        room_id: RoomId,
        slot_id: SlotId,
        reconnect_token: Option<ReconnectToken>,
        game: GameKind,
        protocol_version: u16,
        content_version: u16,
        codec: CodecId,
        tick_rate: u16,
        world: WorldConfig,
    },
    WorldInit {
        tick: Tick,
        cells: Vec<CellState>,
        food: Vec<FoodState>,
    },
    Snapshot {
        tick: Tick,
        acked_input_seq: u32,
        cells: Vec<CellState>,
        food_added: Vec<FoodState>,
        food_removed: Vec<FoodId>,
        events: Vec<WorldEvent>,
    },
    Leaderboard {
        entries: Vec<LeaderboardEntry>,
    },
    PlayerJoined {
        slot_id: SlotId,
        name: String,
    },
    PlayerLeft {
        slot_id: SlotId,
        name: String,
    },
    Died {
        killer_name: Option<String>,
        respawn_available_at: Tick,
    },
    Respawned {
        cell: CellState,
    },
    LobbyList {
        lobbies: Vec<LobbySummary>,
    },
    LobbyState {
        lobby: LobbyState,
    },
    Pong {
        client_time_ms: u64,
        server_time_ms: u64,
    },
    Error {
        code: ErrorCode,
        message: String,
    },
    RoomClosed {
        reason: String,
    },
}
```

### State Types

```rust
struct CellState {
    id: CellId,
    slot_id: SlotId,
    name: String,
    color: Color,
    pos: Vec2,
    vel: Vec2,
    mass: f32,
    radius: f32,
    alive: bool,
}

struct FoodState {
    id: FoodId,
    pos: Vec2,
    mass: f32,
    radius: f32,
}

struct WorldConfig {
    bounds_min: Vec2,
    bounds_max: Vec2,
    tick_rate: u16,
    snapshot_rate: u16,
    food_target: u32,
    max_players: u16,
    starting_mass: f32,
    max_mass: f32,
}

struct LobbySummary {
    id: LobbyId,
    name: String,
    game: GameKind,
    visibility: Visibility,
    human_only: bool,
    players: u16,
    max_players: u16,
    bot_difficulty: BotDifficulty,
    in_progress: bool,
}

struct LobbyState {
    self_id: PlayerId,
    id: LobbyId,
    code: String,
    name: String,
    game: GameKind,
    visibility: Visibility,
    human_only: bool,
    max_players: u16,
    bot_difficulty: BotDifficulty,
    in_progress: bool,
    members: Vec<LobbyMember>,
}

enum BotDifficulty {
    Easy,
    Normal,
    Hard,
    Expert,
}
```

`BotDifficulty` selects the server bot preset for rooms started from a lobby or quick join. Lobbies default to `Normal`; `Medium` is accepted as an alias for `Normal` when parsing configuration or text.

## Snapshot Strategy

The MVP favors clarity and stable behavior over maximum compression.

### World Init

- Sent once after joining a room or after a full-state recovery.
- Contains the world configuration, all live cells, and all food.
- The client replaces its local world state with this message.

### Snapshots

- Sent at 30 Hz.
- Contain all live cells.
- Contain food additions and removals since the previous acknowledged snapshot.
- Carry the highest processed input sequence for the receiving player.
- May contain world events such as deaths and level-ups (cell game currently has deaths only).

The MVP does not implement per-client delta compression for cells. Cells are few compared with food, and full cell lists keep recovery simple. Food is the dominant static entity count and is delta-encoded.

### Keyframes

- A full `WorldInit` keyframe is sent every 30 seconds and whenever the server detects outbound backpressure or pending food deltas exceeding the bounded history.
- The interval is a configuration value and is validated by tests.

### Ordering and Loss

WebSocket over TCP preserves order and does not lose frames. The server may drop snapshots when a client is slow, but it must drop only complete messages and must maintain a consistent per-connection sequence of snapshots. Because world state is resent on keyframes and food deltas are cumulative since the last acknowledged snapshot, dropping a snapshot requires the server to retain food deltas until acknowledged or to resend a keyframe.

Phase 2 must choose and document one of these food-delta retention policies:

1. Keep a bounded history of food deltas per client until acknowledged.
2. Send food deltas relative to the last snapshot actually queued, and force a keyframe if the queue overflows.
3. Make food deltas absolute within an AOI chunk set, which can be repeated safely.

Phase 2 uses policy 2: food deltas are tracked per client until the next snapshot is queued. A full client queue sets a keyframe flag; the next available queue slot receives a `WorldInit`, which resynchronizes all world state. Deltas are capped per client and trigger the same recovery path.

## Input and Reconciliation

- The client sends `Input { seq, move_dir }`.
- The server ignores stale sequences, keeps the latest direction per slot for the next tick, and records the highest accepted sequence per slot.
- Snapshots include `acked_input_seq` for the receiving player.
- The client keeps unacknowledged inputs, resets the local cell to the server state, and replays unacknowledged inputs.
- Inputs received after respawn may reference the previous cell; the server ignores inputs for dead or replaced cells.

See [netcode.md](netcode.md) for client behavior.

## Lobby and Room Flow

1. Player connects and sends `Hello`.
2. Player requests `QuickJoin` or lists/creates/joins a lobby.
3. Quick join returns a `Welcome` and `WorldInit` on success.
4. Lobby join returns a personalized `LobbyState`; the room starts when the host sends `Start`.
5. When the room starts, members receive `Welcome` and `WorldInit`.
6. Leaving a room returns the player to the lobby browser or menu.

The MVP uses a simple host/start model. Detailed lobby rules are defined in [phases/05-lobbies-matchmaking.md](phases/05-lobbies-matchmaking.md).

## Heartbeats and Timeouts

- Client sends `Ping` every few seconds.
- Server replies with `Pong`.
- The server closes connections that miss heartbeats beyond a threshold.
- Disconnected human slots enter takeover grace before bot control resumes.
- Client RTT is computed from ping timestamps for diagnostics, not for game logic.

## Errors

```rust
enum ErrorCode {
    VersionMismatch,
    CodecUnsupported,
    InvalidMessage,
    NameInvalid,
    RoomFull,
    LobbyNotFound,
    LobbyFull,
    LobbyPrivate,
    LobbyInProgress,
    NotInRoom,
    RateLimited,
    Internal,
}
```

- Errors include a human-readable message for development.
- Production clients should branch on the code, not the message.
- Fatal errors are followed by a clean WebSocket close.

## Limits and Validation

Initial limits, configurable:

| Item | Limit |
| --- | --- |
| WebSocket message size | 64 KiB for client messages |
| Name length | 1-24 visible characters |
| Color | RGB, validated range |
| Total client message rate | 180 messages/second per connection |
| Input rate | 60 messages/second per connection, burst allowance |
| Ping rate | 1 per second |
| Lobby list rate | 5 per second |
| Lobby create/join rate | 10 per second |
| Lobby request rate | 30 per second |
| Room player cap | 50 for JSON MVP, 100 post-binary |
| Entity cap per snapshot | Enforced later with AOI; not expected to bind in cell MVP |
| Outbound queue | Bounded; drop stale snapshots and force keyframe on overflow |

All limits are enforced server-side. Rate-limit violations may be dropped or may close the connection for repeated abuse.

## JSON Capacity and Measured Load

The JSON full-snapshot format is the MVP bottleneck. Phase 6 measured the local release profile with 50 human-like swarm clients per room, 200 food, 30 Hz snapshots, and a 5 s keyframe interval. The 50-player room delivered about 180-263 KiB/s of snapshot bandwidth per client, 30 snapshots/s, and p95 RTT under 50 ms on localhost. A 200-client swarm across four rooms sustained 29.3 snapshots/s per client without message errors or disconnects. Five concurrent 10-player rooms sustained 29.8 snapshots/s per client.

Practical limits:

- Keep JSON rooms at or below 50 players.
- Expect roughly 10 KiB snapshots at 50 players and a 300 KiB/s per-client budget.
- Bound outbound queues and drop stale snapshots; a slow client must receive a keyframe rather than grow memory without limit.
- Move to the binary codec before raising the room cap toward 100 players, shortening the keyframe interval, or adding AOI/delta cell compression.

The measured load matrix and resource soak live in [reports/phase6-load.json](reports/phase6-load.json) and [reports/phase6-soak.json](reports/phase6-soak.json). The server enforces the room player cap from `CELLGAME_MAX_PLAYERS`; the phase 6 report records the tested 50-player configuration.

## JSON Example

```json
{
  "Snapshot": {
    "tick": 12045,
    "acked_input_seq": 4412,
    "cells": [
      {
        "id": 1042,
        "slot_id": 7,
        "name": "player",
        "color": [80, 200, 255],
        "pos": [1200.5, 900.25],
        "vel": [42.0, -13.5],
        "mass": 34.5,
        "radius": 23.49,
        "alive": true
      }
    ],
    "food_added": [
      { "id": 90122, "pos": [1500.0, 700.0], "mass": 1.0, "radius": 5.0 }
    ],
    "food_removed": [77123],
    "events": []
  }
}
```

The exact serde representation will be fixed with golden fixtures in Phase 2. Binary migration must preserve the same logical messages.

## Future Binary Migration

1. Implement `PostcardCodec` behind the existing trait.
2. Add codec negotiation to `Hello`/`Welcome`.
3. Run both codecs in tests against the same logical message fixtures.
4. Measure bandwidth and CPU against the JSON baseline.
5. Switch the default codec in configuration.
6. Remove JSON from production paths only after binary is proven, keeping JSON for debugging if useful.

No game logic or message semantics should need to change for the codec switch.
