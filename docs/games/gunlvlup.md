# GunLvlUp (Future Game Type)

## Status

Planned. Not part of the cell MVP. No implementation work begins until the cell game and platform are stable.

## Concept

GunLvlUp is a top-down tank arena game in the spirit of browser tank.io games:

- Tanks move with WASD and aim with the mouse.
- Tanks fire continuously or on input, depending on the final design.
- Bullets damage polygons and other tanks.
- Destroying polygons and tanks grants XP and levels.
- Levels grant stat points and class upgrades from a tree.
- Higher entity counts and projectile churn create a much heavier server load than the cell game.

GunLvlUp is a separate game type on the same platform, not an extension of cell rules.

## Why It Comes Later

The cell MVP proves:

- Authoritative rooms and matchmaking.
- Human/bot takeover.
- Client prediction and reconciliation.
- WebSocket protocol and codec boundaries.
- Room scheduling and load testing.

GunLvlUp then exercises:

- Thousands of active projectiles per room.
- Higher collision-pair counts and more frequent entity churn.
- Larger and more dynamic snapshots.
- Data-driven class content and upgrade UI.
- More demanding AOI and binary protocol requirements.

## Planned Mechanics

### Tanks

- Position, velocity, facing/aim angle, HP, level, XP.
- Body size and barrel layout determined by the current class.
- Fire cooldown driven by reload and barrel configuration.
- Death and respawn.
- Human and bot control through the same input path.

### Bullets

- Owner, position, velocity, damage, penetration/health, lifetime, radius, and visual class.
- Spawned at barrel muzzles using the class's barrel definitions.
- Collide with polygons, tanks, and possibly other bullets.
- Despawn on hit, lifetime expiry, or world bounds.
- Client dead reckoning from position and velocity; server corrects on hit/despawn.

### Polygons

- Shapes with HP, XP reward, contact/body damage, size, and spawn zones.
- Examples: squares, triangles, pentagons, and larger variants.
- Respawn to maintain population.
- Provide the primary early-game XP source.

### Progression

- XP from polygons and tank kills.
- Level cap (for example 45) and per-level stat points.
- Eight stats, each with a point cap:
  - Health regen
  - Max health
  - Body damage
  - Bullet speed
  - Bullet penetration
  - Bullet damage
  - Reload
  - Movement speed
- Class upgrades at milestone levels from a data-driven tree.
- Server validates all stat and class choices.
- Full roster size and exact tree structure are future design decisions.

### Content

Class and barrel definitions should be data-driven and shared by server and client:

- Class ID, name, tier, prerequisites, and description.
- Stat modifiers.
- Barrel definitions: offset, angle, size, reload, damage, speed, spread, and firing pattern.
- Visual metadata.

Content is authoritative on the server and displayed by the client. Version mismatches must be detected during the handshake.

## Networking Implications

GunLvlUp cannot rely on the cell MVP's JSON protocol at target scale.

Expected requirements:

- Binary protocol as the default.
- Per-client delta snapshots and AOI.
- Quantized positions, angles, HP, and velocity.
- Strict entity caps and priority rules.
- Snapshot encode cost budgeted per client.
- No interpolation, consistent with the project-wide netcode decision.
- Local prediction for the player's tank and bullets where feasible.
- Dead reckoning for projectiles and remote tanks.

Initial future load target:

- 100 tanks, 10,000 bullets, and polygons in one room.
- 30 Hz tick with a p99 simulation + snapshot budget under 16 ms on one worker core, with headroom.
- 500 swarm clients across rooms.
- Documented bandwidth budget per client.

## Bots

GunLvlUp bots are substantially more complex than cell bots:

- Farm polygons.
- Lead targets with projectile travel time.
- Dodge incoming bullets.
- Choose fights based on HP, level, and class.
- Spend stat and class upgrades according to a build.
- Difficulty presets for reaction time, aim error, aggression, and dodge skill.
- Optional simulated latency.

## Platform Changes Required

Before GunLvlUp implementation:

1. Extract the `GameSim` trait from the cell room.
2. Introduce a game plugin registry for rooms and lobbies.
3. Split protocol messages into shared envelope plus per-game payloads.
4. Extract a `GameClient` plugin seam in the Bevy client.
5. Generalize bot controllers behind a brain trait.
6. Implement the binary codec.
7. Add AOI and delta snapshot support.
8. Extend the swarm tool with GunLvlUp scenarios.

These changes are intentionally deferred until the cell MVP is complete.

## Design Open Questions

- Exact class roster and tree shape.
- Whether firing is automatic or input-driven.
- Team modes at launch or later.
- Whether bullets collide with other bullets.
- Map layout and polygon spawn zones.
- Level curve, stat formulas, and upgrade caps.
- Whether stat respecs exist.
- Whether accounts and persistent progression are required.

## Relationship to the Cell Game

- Separate game type, separate simulation crate/module, shared platform.
- Lobbies and rooms advertise `GameKind::GunLvlUp` once enabled.
- The client menu lists available game types.
- Swarm and bot tooling support both game types.
- Cell-specific assumptions must not leak into shared room or matchmaking code.

See [../phases/08-gunlvlup-game-type.md](../phases/08-gunlvlup-game-type.md) for the future phase breakdown.
