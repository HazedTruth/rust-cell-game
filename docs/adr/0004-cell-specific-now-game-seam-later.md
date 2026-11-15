# ADR 0004: Cell-Specific Implementation Now, Game Seam Later

- Status: Accepted
- Date: 2026-11-15

## Context

The MVP is a cell game. A second game type, GunLvlUp, is planned but not designed or scheduled in detail. Building a full multi-game framework now risks abstraction overhead and speculative design. Building with no boundaries at all risks a costly rewrite later.

## Decision

Implement the MVP cell-specific. Do not introduce `GameSim`, `GameClient`, or bot-brain traits yet. Add only cheap seams:

- A `GameKind` value on rooms and lobbies, with only `Cell` valid now.
- A codec trait for serialization.
- A `cell` crate that stays free of server and client dependencies.
- Protocol, bot, and client code organized so cell-specific logic is localized.

Document the expected refactor points for GunLvlUp.

## Consequences

Positive:

- Less upfront abstraction and faster MVP delivery.
- Cell code can be shaped by real requirements.
- The codec seam and crate boundaries remain useful.
- Refactor points are known and documented.

Negative:

- Adding GunLvlUp will require extraction work in the room, protocol, client, and bot layers.
- Cell assumptions may leak into shared code if not watched.

Mitigations:

- Keep game-specific code in `cell`, `bot::cell`, and client cell modules.
- Keep room/lobby code free of cell rules beyond calling the simulation.
- Revisit this ADR when GunLvlUp work begins.
