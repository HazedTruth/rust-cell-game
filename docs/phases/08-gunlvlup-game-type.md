# Phase 8: GunLvlUp Game Type (Future)

- Status: Future
- Depends on: Phases 0-7
- Unblocks: none

## Goal

Add GunLvlUp as a second game type on the shared platform, with tanks, bullets, polygons, XP, stat upgrades, and a class tree, and prove the server under heavy entity load.

## Scope

- Extract game seams from the cell-specific implementation.
- Implement the GunLvlUp simulation.
- Data-driven class and content definitions.
- Bullets, polygons, HP, damage, XP, levels, and upgrades.
- Netcode for projectiles and higher entity counts.
- Binary protocol as the default.
- AOI and per-client delta snapshots.
- GunLvlUp bots.
- GunLvlUp swarm scenarios and load reports.
- Client UI for game selection, classes, upgrades, and gameplay.

## Out of Scope

- Accounts and persistent progression unless separately approved.
- Teams or special game modes unless separately approved.
- Cross-region deployment.

## Deliverables

- `GameSim`, `GameClient`, and bot-brain seams.
- `gunlvlup` simulation module/crate.
- Content definitions for classes, barrels, stats, and polygons.
- Server and client support for the new game kind.
- Protocol payloads and versioning.
- Bullet netcode with dead reckoning.
- Binary codec plus AOI/delta snapshots.
- Upgrade and class-selection UI.
- Bots with class builds and difficulty presets.
- Load report at target density.

## Tasks

### Platform Refactor

- [ ] Extract `GameSim` from the cell room.
- [ ] Add a game plugin registry for rooms and lobbies.
- [ ] Split protocol into a shared envelope and per-game payloads.
- [ ] Extract `GameClient` registration in the Bevy app.
- [ ] Extract a `BotBrain` trait.
- [ ] Generalize swarm scenarios by game kind.
- [ ] Add game kind to lobby creation and browser UI.
- [ ] Verify the cell game still passes all tests after refactoring.

### GunLvlUp Simulation

- [ ] Define tank, bullet, and polygon entities.
- [ ] Implement movement, aim, firing, and barrel layouts.
- [ ] Implement bullet motion, lifetime, and collisions.
- [ ] Implement HP, damage, penetration, and death.
- [ ] Implement polygon spawning and XP rewards.
- [ ] Implement XP, levels, and stat points.
- [ ] Implement server-validated stat upgrades.
- [ ] Implement the data-driven class tree.
- [ ] Implement class upgrades at milestone levels.
- [ ] Add deterministic ordering for bullet and collision resolution.
- [ ] Benchmark the target density:
  - 100 tanks
  - 10,000 bullets
  - polygons

### Protocol and Netcode

- [ ] Define GunLvlUp messages and snapshot types.
- [ ] Implement binary codec as the default.
- [ ] Implement per-client delta snapshots.
- [ ] Implement AOI filtering.
- [ ] Implement quantized fields.
- [ ] Implement bullet dead reckoning.
- [ ] Implement local tank prediction and reconciliation.
- [ ] Implement hit/despawn corrections.
- [ ] Validate bandwidth and tick budgets.
- [ ] Add protocol golden tests for the new payloads.

### Client

- [ ] Add GunLvlUp game selection.
- [ ] Render tanks, barrels, bullets, polygons, HP bars, and effects.
- [ ] Implement class and upgrade UI.
- [ ] Implement stat allocation UI.
- [ ] Implement death/respawn and kill feedback.
- [ ] Add leaderboard and minimap.
- [ ] Add browser smoke tests.

### Bots and Load

- [ ] Implement bot farming, aiming with lead, dodging, and upgrades.
- [ ] Implement difficulty presets.
- [ ] Implement GunLvlUp swarm scenarios.
- [ ] Run 500-client and high-entity load tests.
- [ ] Produce a GunLvlUp performance report.
- [ ] Optimize or introduce intra-room parallelism only if measurements require it.

## Acceptance Criteria

- GunLvlUp is selectable as a separate game type and does not alter cell behavior.
- Players can choose a tank, move, aim, fire, damage, level up, and upgrade.
- The class tree is data-driven and server-validated.
- Bullets and tanks use no interpolation and correct cleanly.
- Binary protocol is the default and passes all protocol tests.
- AOI/delta snapshots meet the documented bandwidth budget.
- Bots can play and upgrade.
- Target density is benchmarked, with results and any budget revisions documented.
- The load matrix includes multi-room GunLvlUp scenarios.

## Testing

- Simulation unit and determinism tests.
- Collision property tests.
- Class/content validation tests.
- Protocol golden tests for binary.
- Prediction and bullet dead-reckoning tests.
- Bots behavior tests.
- High-density benchmarks.
- Swarm and soak tests.
- Browser smoke tests.

## Risks

- High bullet counts make collision resolution and snapshot encoding the dominant costs.
- Intra-room parallelism may be needed, complicating determinism.
- Full class content and balance can grow without bound; define a roster cap.
- Binary/AOI work may change client assumptions and require careful debugging.
- Platform refactor may regress the cell game; keep the cell test suite as a gate.

## References

- [GunLvlUp Design](../games/gunlvlup.md)
- [Architecture](../architecture.md)
- [Protocol](../protocol.md)
- [Netcode](../netcode.md)
- [Performance](../performance.md)
- [Testing](../testing.md)
