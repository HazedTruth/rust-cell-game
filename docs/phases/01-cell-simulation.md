# Phase 1: Cell Simulation

- Status: Not started
- Depends on: Phase 0
- Unblocks: Phase 2, Phase 3

## Goal

Build a deterministic, headless cell simulation that meets the tick budget before any networking or rendering exists.

## Scope

- Fixed 30 Hz tick.
- Cell and food entities.
- Movement, eating, growth, death, and respawn.
- Food replenishment.
- Spatial grid for neighbor queries.
- A movement step shared with client prediction.
- Deterministic RNG and state hashing.
- A synthetic benchmark with 100 cells and 2,000 food.
- A snapshot data model for later protocol use.

## Out of Scope

- Networking.
- Rendering.
- Lobby logic.
- Advanced bot AI.
- Split, eject, viruses, teams.

## Deliverables

- `cell` crate with a documented public simulation API.
- Tuning constants from [../games/cell.md](../games/cell.md).
- World initialization with a seed.
- Tick function taking per-slot inputs and returning updated state.
- Determinism and replay tests.
- Benchmark report against the performance budget.
- Snapshot/state types suitable for `protocol` integration.

## Tasks

- [ ] Define world configuration types.
- [ ] Define generational IDs for entities and slots.
- [ ] Implement entity storage for cells and food.
- [ ] Implement a seeded RNG with a stable algorithm.
- [ ] Implement unit conversion helpers:
  - mass to radius
  - mass to speed
- [ ] Implement input normalization and validation.
- [ ] Implement movement:
  - Apply direction at the mass-dependent speed.
  - Clamp to world bounds.
  - Update velocity for dead reckoning.
- [ ] Implement food consumption:
  - Detect food within cell radius.
  - Gain mass.
  - Remove food and queue replenishment.
- [ ] Implement cell-vs-cell eating:
  - Enforce the mass ratio and overlap rule.
  - Choose a deterministic resolution order.
  - Prevent multiple eats per cell per tick.
  - Record kill/death events.
- [ ] Implement death and respawn timers.
- [ ] Implement food replenishment to the target count.
- [ ] Implement the leaderboard data snapshot.
- [ ] Implement a uniform spatial grid:
  - Insert cells and food.
  - Query neighbors for eating.
  - Rebuild or update per tick with measured cost.
- [ ] Extract a pure movement step that the client can reuse.
- [ ] Define a simulation view API for bots and snapshots.
- [ ] Implement state hashing over the full simulation state.
- [ ] Implement deterministic replay from a seed and input script.
- [ ] Add synthetic input generation for benchmarks.
- [ ] Benchmark:
  - 100 cells, 2,000 food.
  - 30 Hz tick loop.
  - p50/p95/p99 tick time.
  - Allocation behavior.
- [ ] Document the chosen eating tie-break rules and tick order.
- [ ] Add unit and property tests for invariants:
  - No NaN or infinite positions.
  - Positions remain in bounds.
  - Mass is positive and bounded.
  - Food count returns to target over time.
  - Dead cells cannot eat.

## Acceptance Criteria

- The simulation runs headless with no network or rendering dependencies.
- A scripted replay produces an identical state hash across runs.
- 100 cells and 2,000 food complete a tick at p99 <=8 ms, targeting <=5 ms.
- No unbounded allocation growth across a long run.
- Invariant tests pass.
- The shared movement step is usable by a client without server dependencies.
- The final tick order and tie-break rules are documented.

## Testing

- Unit tests for formulas, movement, eating, and respawn.
- Determinism tests with fixed seeds and scripted inputs.
- Property tests for invariants.
- Benchmark scenario committed and runnable through `xtask`.
- Long-run simulation test for entity leaks.

## Risks

- Spatial grid overhead may exceed brute force at MVP entity counts; measure both.
- Deterministic tie-breaking can be subtle when multiple cells overlap.
- Food replenishment spikes may distort benchmarks; smooth if needed.
- Float determinism is limited to the same platform; do not promise cross-platform lockstep.

## References

- [Cell Game](../games/cell.md)
- [Architecture](../architecture.md)
- [Performance](../performance.md)
- [Testing](../testing.md)
