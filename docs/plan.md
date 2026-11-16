# Cell Game Plan

## Goal

Build a multiplayer web game in Rust to develop practical Rust knowledge: async networking, ownership under load, game simulation, browser/WASM, testing, and performance work.

The first release is a cell game (agar.io-style). A second, more demanding game type called **GunLvlUp** (tank arena with bullets, shapes, XP, and class upgrades) is planned for later. It is a separate game type, not part of the cell MVP.

## Summary

Players control a cell in an authoritative server simulation. They eat food and smaller cells to grow. Humans connect through a browser client and are replaced by bots when they leave; bots keep rooms populated. Players can quick join or create/join public and private lobbies. A swarm tool exercises the server under load.

## Requirements

- Multiple game instances (rooms) run at once.
- Human and bot players share the same rooms.
- Humans connect through a web client.
- When a human joins a bot-controlled slot, the human takes over that bot's cell.
- When a human leaves, a bot takes over the cell after a short grace period.
- Bots keep rooms populated so they do not feel empty.
- Human-only rooms are supported but are not the default.
- Bots support several difficulty levels and can run server-side or in the browser.
- Bot inputs can simulate latency for server testing.
- A swarm tool can run many bot clients for load testing.
- Quick join places a player into a suitable game.
- Players can create lobbies and invite friends; lobbies can be open or private.
- Rooms and lobbies carry a game type. Only `Cell` exists in the MVP; `GunLvlUp` is added later.

## Build Targets

- Webapp portal: menu, quick join, lobby browser, lobby creation, and the game client.
- Server: authoritative rooms, matchmaking, bots, takeover, telemetry.
- Swarm: headless load-test clients and scenario runner.

## Locked Decisions

| Area | Decision |
| --- | --- |
| Client | Rust + WASM, Bevy 2D with the wgpu backend; native build for fast iteration |
| Server | Authoritative room simulation; room-per-task on a fixed worker thread pool |
| Tick rate | 30 Hz simulation and snapshots |
| Transport | WebSocket |
| Serialization | JSON now, behind a `Codec` trait; binary/postcard can replace it later |
| Client smoothing | Local prediction + reconciliation; remote cells use short-horizon dead reckoning (<=100 ms); no interpolation |
| Game seam | Cell-specific implementation now; extract `GameSim`/`GameClient` traits when GunLvlUp starts |
| Infra | Local development and Docker Compose first; multi-process/cloud later |
| MVP mechanics | Eat, grow, move, cell-vs-cell absorption; no split, eject, or viruses |

## Game Types

### Cell (MVP)

The first and only playable game type in the MVP. See [games/cell.md](games/cell.md).

- Top-down 2D world with food and cells.
- Mouse-directed movement.
- Eat food and smaller cells to gain mass.
- Larger cells move slower.
- Death and respawn.
- Bots and human takeover.
- Quick join and lobbies.

### GunLvlUp (Future)

A separate game type added after the cell MVP is stable. See [games/gunlvlup.md](games/gunlvlup.md).

- Tanks with mouse aim and auto-fire.
- Bullets, polygons, HP, damage, XP, levels.
- Stat upgrades and a data-driven class/upgrade tree.
- Much higher entity counts and collision load than the cell game.
- Reuses the room, lobby, bot, and client platform after the planned refactor.

## Architecture Summary

```text
crates/
  protocol/   # message types, Codec trait, JSON implementation
  cell/       # cell simulation, food, tuning, shared prediction step
  bot/        # cell bot AI and difficulty presets
  server/     # tokio/axum WebSocket server, rooms, worker pool, takeover
  client/     # Bevy app for native and WASM
  swarm/      # headless load-test clients and scenarios
  xtask/      # build, packaging, benchmark, and load-test helpers
```

Key points:

- The server is authoritative. Clients send input and render snapshots.
- A room owns its simulation and ticks exclusively on one worker thread.
- Tokio handles sockets and room scheduling; CPU-bound ticks run on dedicated workers.
- Snapshots contain all live cells and food deltas. Full world state is sent on join.
- Clients predict the local cell and reconcile against server snapshots.
- Remote cells are dead-reckoned from snapshot velocity and corrected on new snapshots.
- JSON is the initial protocol encoding, isolated behind a codec trait.
- Rooms and lobbies carry a `GameKind` value; only `Cell` is valid in the MVP.
- Bots and humans use the same input path through a controller/slot model.

See [architecture.md](architecture.md) for details.

## Phase Index

| Phase | Name | Status | Exit Criteria |
| --- | --- | --- | --- |
| 0 | [Foundations](phases/00-foundations.md) | In progress | Workspace, CI, Rust/WASM toolchain, codec skeleton, benchmark harness |
| 1 | [Cell Simulation](phases/01-cell-simulation.md) | Complete | Deterministic headless sim; 100 cells + 2k food under 8 ms p99 |
| 2 | [Server and Protocol](phases/02-server-protocol.md) | Complete | Multiple rooms over WebSocket with world init and food/cell deltas |
| 3 | [WASM Client](phases/03-wasm-client.md) | Complete (Phase 6 follow-ups) | Playable in browser with prediction and dead reckoning |
| 4 | [Bots and Takeover](phases/04-bots-takeover.md) | Not started | Bots fill rooms; human join/leave handoff preserves cells |
| 5 | [Lobbies and Matchmaking](phases/05-lobbies-matchmaking.md) | Not started | Quick join, public/private lobbies, invite codes, human-only rooms |
| 6 | [Load and Bot Levels](phases/06-load-bot-levels.md) | Not started | Bot difficulty/latency modes and swarm load reports |
| 7 | [Scale and Polish](phases/07-scale-ops-polish.md) | Not started | Multi-process rooms, Compose stack, metrics, reconnect, optional binary codec |
| 8 | [GunLvlUp Game Type](phases/08-gunlvlup-game-type.md) | Future | New game type with bullets, shapes, classes, and heavy load testing |

## Milestones

| Milestone | Phases | Definition |
| --- | --- | --- |
| M1: Simulation proof | 0-1 | Headless cell simulation meets tick budget with deterministic replays |
| M2: Networked proof | 2 | Multiple rooms run over WebSocket with validated protocol |
| M3: Internal playable | 3 | Browser client is playable against a local server with bots |
| M4: Feature-complete MVP | 4-5 | Bots, takeover, quick join, and lobbies work end-to-end |
| M5: Load-proven | 6-7 | Swarm targets met; deployment stack documented and runnable |
| M6: Second game type | 8 | GunLvlUp ships as a separate game type on the same platform |

## MVP Definition

The MVP is complete when:

- A new player can open the web client, quick join, and play.
- Bots populate public rooms and can be replaced by humans.
- A disconnected human is replaced by a bot after a grace period.
- Public and private lobbies work, including human-only rooms.
- Multiple rooms run concurrently on one server process.
- The swarm tool can generate load and produce a repeatable report.
- The documented performance budgets are met or explicitly revised with data.

## MVP Non-Goals

- Split, eject mass, viruses, teams, or other advanced cell mechanics.
- GunLvlUp mechanics or classes.
- Accounts, persistence, matchmaking ratings, or cross-region play.
- Binary protocol as the default (the codec seam must exist).
- Kubernetes or cloud autoscaling.
- Anti-cheat beyond server authority and input validation.

## Performance Summary

Initial targets, detailed in [performance.md](performance.md):

- 30 Hz tick (33.3 ms interval).
- Cell simulation p99 <=8 ms (target <=5 ms) for 100 cells and 2,000 food on one core.
- JSON MVP room cap of about 50 players, adjusted by measurement.
- Post-binary target of 100 players per room and <=64 KB/s per client.
- Five parallel rooms on a 4-core development machine.
- 200 swarm clients initially; 500 after binary/AOI work.
- Never block a tick on a slow client; drop stale snapshots instead.

## Documentation

- [Architecture](architecture.md)
- [Cell Game](games/cell.md)
- [GunLvlUp](games/gunlvlup.md)
- [Protocol](protocol.md)
- [Netcode](netcode.md)
- [Performance](performance.md)
- [Testing](testing.md)
- [Architecture decisions](adr/)

## Risks

- JSON bandwidth limits room size; deltas and food events come first, binary before scaling.
- Dead reckoning overshoots on sharp direction changes; cap the horizon and snap on large corrections.
- Cell-specific code will need refactoring for GunLvlUp; keep boundaries tidy and document extraction points.
- No interpolation makes 30 Hz stepping visible; prediction and dead reckoning need tuning in Phase 3.
- Bevy WASM build size and input latency must be validated early.
- The room worker pool may develop scheduling unfairness; measure tick lateness and queue depth from Phase 2.
