# Phase 1: Cell Simulation

- Status: Complete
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

- [x] Define world configuration types.
- [x] Define stable monotonic IDs for entities and slots (never reused).
- [x] Implement entity storage for cells and food.
- [x] Implement a seeded RNG with a stable algorithm.
- [x] Implement unit conversion helpers:
  - mass to radius
  - mass to speed
- [x] Implement input normalization and validation.
- [x] Implement movement:
  - Apply direction at the mass-dependent speed.
  - Clamp to world bounds.
  - Update velocity for dead reckoning.
- [x] Implement food consumption:
  - Detect food within cell radius.
  - Gain mass.
  - Remove food and queue replenishment.
- [x] Implement cell-vs-cell eating:
  - Enforce the mass ratio and overlap rule.
  - Choose a deterministic resolution order.
  - Prevent multiple eats per cell per tick.
  - Record kill/death events.
- [x] Implement death and respawn timers.
- [x] Implement food replenishment to the target count.
- [x] Implement the leaderboard data snapshot.
- [x] Implement a uniform spatial grid:
  - Insert cells and food.
  - Query neighbors for eating.
  - Rebuild or update per tick with measured cost.
- [x] Extract a pure movement step that the client can reuse.
- [x] Define a simulation view API for bots and snapshots.
- [x] Implement state hashing over the full simulation state.
- [x] Implement deterministic replay from a seed and input script.
- [x] Add synthetic input generation for benchmarks.
- [x] Benchmark:
  - 100 cells, 2,000 food.
  - 30 Hz tick loop.
  - p50/p95/p99 tick time.
  - Allocation behavior bounded by long-run entity-count tests; allocator counters deferred.
- [x] Document the chosen eating tie-break rules and tick order.
- [x] Add unit and property tests for invariants:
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

## Verification Log

Local checks completed:

- `cargo fmt --all --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace` (32 cell tests, including determinism and long-run invariants)
- `cargo run -p xtask -- bench-sim`
- `cargo bench -p cell --bench smoke`

Measured 100 cells + 2,000 food over 600 ticks in a release build:

| Metric | Result | Budget |
| --- | --- | --- |
| Mean | 0.182 ms | - |
| p50 | 0.177 ms | - |
| p95 | 0.209 ms | - |
| p99 | 0.326 ms | <= 8 ms |
| Max | 0.417 ms | - |

Divan median was 188.4 microseconds. The simulation is well under the p99 target on the development container. Allocation counters are not instrumented yet; long-run tests verify stable entity counts and bounded caches, but allocator profiling remains a Phase 2+ performance follow-up.

## References

- [Cell Game](../games/cell.md)
- [Architecture](../architecture.md)
- [Performance](../performance.md)
- [Testing](../testing.md)
