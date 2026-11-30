# Architecture Analysis: Plan and ADR Alignment

## Matches plan

- Room-per-task worker pool and authoritative server match ADR 0002 and plan locked decisions.
- JSON behind `Codec` trait matches ADR 0003; `CodecId` includes future Postcard variant.
- Cell-specific implementation with `GameKind` seam matches ADR 0004; no premature `GameSim` trait.
- 30 Hz tick constant and prediction/dead-reckoning documented in ADR 0005.
- Crate layout and dependency direction match architecture.md.

## Gaps / deviations

- Only `Cell` game kind is valid; `GunLvlUp` refactor points are documented but not started (expected for MVP).
- Binary codec not implemented yet; JSON limits must be measured before larger rooms.
- Client `NonSend` transport state is platform-specific; native/WASM divergence risk noted in ADR 0001.
- Determinism test coverage should verify state hash reproducibility across tick sequences.
- Room migration between workers is deferred; capacity capping must be measured under load (`docs/reports`).

## Recommendations

- Keep cell rules out of room/lobby code; rooms should call simulation only.
- Add golden tests for protocol messages and determinism hash.
- Track WASM size/startup and tick lateness in CI/perf reports.
- Revisit interpolation and snapshot rate only via new ADR when GunLvlUp begins.
