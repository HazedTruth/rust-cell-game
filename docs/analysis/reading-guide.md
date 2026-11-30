# Reading Guide: Codebase as a Book

## Suggested reading order (book chapters)

1. `README.md` and `docs/plan.md` — goals, locked decisions, phase index.
2. `docs/architecture.md` — system overview, crate layout, dependency direction.
3. `docs/adr/*` — rationale for Rust/WASM, room-per-task, codec, cell-first, 30 Hz.
4. `Cargo.toml` (workspace) — crates, deps, lints, rust-version.
5. `crates/protocol/src/lib.rs` — message types, `Codec` trait, versions.
6. `crates/cell/src/lib.rs`, `world.rs`, `grid.rs`, `rng.rs` — simulation core and determinism.
7. `crates/bot/src/lib.rs` — bot perception/decision and difficulty.
8. `crates/server/src/lib.rs`, `config.rs`, `pool.rs`, `room.rs`, `manager.rs`, `connection.rs`, `lobby.rs` — runtime, ticks, lifecycle, matchmaking.
9. `crates/client/src/lib.rs`, `main.rs`, `netcode.rs`, `transport.rs`, `render.rs`, `ui.rs` — Bevy app, prediction, rendering.
10. `crates/swarm/src/main.rs` — headless clients and load scenarios.
11. `xtask/` — build/test/load orchestration.
12. `docs/netcode.md`, `docs/protocol.md`, `docs/testing.md`, `docs/performance.md`.

## Topic-focused entry points

- **Simulation rules**: `crates/cell/src/world.rs`, `grid.rs`; needs `protocol` types and `TICK_RATE_HZ`.
- **Networking/protocol**: `crates/protocol/src/lib.rs` plus server `connection.rs`; needs codec trait and frame kinds.
- **Server runtime**: `server/src/lib.rs`, `pool.rs`, `room.rs`; needs `RoomManager`, config validation.
- **Client prediction**: `client/src/netcode.rs`, `transport.rs`; needs `cell::movement_step`, protocol snapshots.
- **Bots/takeover**: `bot/src/lib.rs`, server `room.rs` slot/controller logic; needs slot model in architecture.
- **Lobbies/matchmaking**: `server/src/lobby.rs`, `manager.rs`; needs `GameKind`, room capacity rules.
- **Determinism/replays**: `cell` RNG + tick counter; needs same initial state/inputs/seed.

## Context prerequisites

- Read architecture + ADRs before code to understand constraints (no async in cell, single-threaded rooms).
- Understand `GameKind` seam and codec boundary before modifying protocol or room code.
- Check `docs/phases/*` for intended implementation order and deferred features.
