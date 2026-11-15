# Cell Game

## Concept

A top-down arena where each player controls a circular cell. Cells move toward the mouse, eat food and smaller cells, and grow. Larger cells move more slowly, creating a risk/reward tradeoff. Death resets the player to a small starting cell after a short delay.

This is the only playable game type in the MVP.

## Controls

- Mouse position (or touch position) sets the movement direction relative to the cell.
- Movement is continuous while the pointer is away from the cell.
- No firing, splitting, or ejecting in the MVP.
- Keyboard: `Enter` to respawn when dead; `Escape` opens the menu.
- Touch support is optional for the MVP but must not block it.

## Entities

### Cell

- Owned by a human player or bot slot.
- Has a stable entity ID, owner slot ID, name, color, position, velocity, mass, radius, and alive state.
- Radius derives from mass.
- Cells are removed when eaten or when their slot is released.

### Food

- Static world entity with a stable ID, position, and mass.
- Food does not move in the MVP.
- Food is replenished to maintain the configured target count.
- Food is sent to clients on world init and as add/remove deltas afterward.

## Suggested Initial Tuning

Values are starting points for Phase 1 and should be tuned with playtests and benchmarks.

| Parameter | Initial Value |
| --- | --- |
| World bounds | 6000 x 6000 units |
| Tick rate | 30 Hz |
| Snapshot rate | 30 Hz |
| Target food count | 2000 |
| Starting cell mass | 10 |
| Food mass | 1 |
| Food radius | 5 units |
| Cell radius | `sqrt(mass) * 4.0` |
| Base speed at mass 10 | 320 units/second |
| Speed exponent | `speed = base_speed * (mass / 10)^-0.35` |
| Eat mass ratio | 1.25 |
| Eat overlap rule | center distance < eater_radius - 0.4 * target_radius |
| Respawn delay | 3 seconds |
| Leaderboard update | 1 Hz |
| MVP players per room | 50 (JSON), 100 target after binary codec |
| MVP bots per room | Fill to configured population target |

Mass must be bounded by a configurable maximum to prevent overflow and pathological radius values.

## Rules

### Movement

- The client sends a normalized movement direction.
- The server moves the cell at the mass-dependent speed for one tick.
- Position is clamped to world bounds.
- The MVP has no acceleration or inertia: direction changes are immediate, subject to input rate.
- Cells cannot overlap obstacles; the MVP has no obstacles.

### Eating Food

- A cell eats food when the food center is within the cell radius.
- The cell gains the food's mass.
- The food is removed and queued for replenishment elsewhere.
- Eating is resolved server-side after movement.

### Eating Cells

- A cell may eat another cell when its mass is at least 1.25 times the target's mass and the overlap rule is satisfied.
- The eater gains the target's mass.
- The eaten cell is removed, its slot enters the death/respawn flow, and a kill event is recorded.
- If neither cell satisfies the ratio, they pass through each other; there is no pushing in the MVP.

### Death and Respawn

- A human whose cell is eaten enters the `Dead` state and sees who ate them.
- After the respawn delay, the client may request respawn.
- Respawn creates a new cell at a safe random position with starting mass.
- Bots respawn automatically after the delay.
- A bot-controlled slot that loses its cell due to disconnect policy is handled by the takeover rules in [../architecture.md](../architecture.md).

### Leaderboard

- The top 10 cells by mass are published at 1 Hz.
- Entries include name and mass.
- Dead players are excluded.
- Leaderboard data may be included in snapshots or sent separately; the protocol document defines the chosen shape.

### Food Replenishment

- The world maintains the target food count.
- Eaten food is replenished using the seeded RNG.
- Replenishment is spread across ticks with a cap of 64 new food entities per tick to avoid spikes.
- New food positions attempt to avoid existing cells, then fall back to a random in-bounds position.

## Tick Order

The authoritative tick follows this order:

1. Increment the integer tick and apply queued inputs. Humans and bots use the same per-slot input map.
2. Move cells at their mass-dependent speed and clamp them to the world, accounting for cell radius.
3. Resolve food consumption.
4. Resolve cell-vs-cell consumption in deterministic order.
5. Apply deaths and set respawn availability.
6. Replenish food, up to 64 entities per tick.
7. Refresh the leaderboard at 1 Hz or immediately after a death.
8. Build snapshots and metrics outside the simulation tick.

Final deterministic rules:

- Entity and slot IDs are stable monotonic IDs and are never reused. This prevents stale-ID aliasing without recycling generations.
- Cells consume nearby food in stable cell-ID order; each food is consumed by at most one cell.
- Eaters are ordered by mass descending, then stable cell ID.
- Each eater considers edible targets by stable cell ID and eats at most one cell per tick.
- A cell marked eaten earlier in the tick cannot eat later in the same tick.
- When several cells can eat each other, the largest cell acts first and an eater that is still alive may later be eaten by another cell.
- Leaderboard ties are broken by stable slot ID.
- Food replenishment is capped per tick so a large removal spike does not create an unbounded tick spike.

These rules are covered by unit tests in `crates/cell`.

## Bots

Bot behavior is intentionally simple in the MVP:

- Scan the local neighborhood.
- Flee from cells that can eat it.
- Chase cells it can eat when the risk is acceptable.
- Seek the nearest food otherwise.
- Wander when no target is available.
- Avoid world edges.
- Decision rate is lower than the tick rate, for example 5-10 Hz.

Difficulty presets adjust:

- Reaction delay.
- Decision noise and aim/movement error.
- Aggression and flee thresholds.
- How quickly the bot reacts to a threat.
- Optional simulated input latency and jitter.

Bots must use the same input interface as humans. They must not mutate the world directly.

## Client Experience

- Camera follows the player's cell and scales zoom with mass.
- Render world bounds, food, cells, names, and mass/score.
- Local cell uses prediction; remote cells use dead reckoning with no interpolation.
- HUD shows mass, leaderboard, connection state, and optional room/player count.
- Death screen shows the killer and a respawn action.
- Menu supports quick join, lobby browser, lobby creation, and joining by code.
- Name and color are chosen before joining.

## MVP Scope

In scope:

- Move, eat food, eat smaller cells, grow, die, respawn.
- Human and bot slots.
- Takeover and reconnect grace.
- Quick join and lobbies.
- Multiple rooms.
- Server-authoritative simulation.
- Load testing.

Out of scope:

- Splitting.
- Ejecting mass.
- Viruses or hazards.
- Teams.
- Accounts or persistent progression.
- Cosmetics or skins beyond name/color.
- Mobile-specific UI polish.

## Anti-Cheat Baseline

- The client never sends position, mass, or ownership.
- The server validates movement direction magnitude and input rate.
- The server enforces respawn, death, and ownership rules.
- The server caps message sizes and room/entity counts.
- The MVP does not attempt to detect automation; bots and humans use the same input path.

## Open Questions

- Final world size and food density.
- Final player cap per room under JSON versus binary.
- Whether to allow manual respawn immediately or enforce the full delay.
- Whether human-only rooms release slots or keep them reserved for reconnect.
- Whether to display dead players as spectators.
