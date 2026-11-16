# Phase 4: Bots and Takeover

- Status: Complete
- Depends on: Phase 3
- Unblocks: Phase 5, Phase 6

## Goal

Keep rooms populated with bots and support seamless control handoff between humans and bots.

## Scope

- Cell bot AI.
- Bot difficulty presets.
- Room fill policy.
- Human joins replace bots.
- Human disconnects hand control back to a bot after grace.
- Reconnect during grace.
- Tests for all takeover transitions.

## Out of Scope

- Browser-controlled bots.
- Simulated latency for bots (Phase 6).
- Load-test swarm (Phase 6).
- GunLvlUp bots.

## Deliverables

- `bot` crate with cell AI.
- Difficulty configuration.
- Slot/controller model in the server.
- Bot fill and takeover policy.
- Reconnect tokens and grace handling.
- Integration tests for join/leave/reconnect flows.
- Metrics for bot count and takeover events.

## Tasks

- [x] Implement a bot perception view from the simulation.
- [x] Implement bot decision logic:
  - detect threats
  - choose food, prey, or flee target
  - handle world edges
  - wander fallback
- [x] Implement a bot think rate lower than the tick rate.
- [x] Implement difficulty presets:
  - reaction delay
  - decision noise
  - aggression
  - flee threshold
  - optional input error
- [x] Implement bot inputs through the same input interface as humans.
- [x] Implement room fill policy:
  - target population
  - maximum bots
  - fill delay
  - no bots in human-only rooms
- [x] Implement the slot/controller model:
  - human controller with connection and last input
  - bot controller with brain
  - cell ownership
- [x] Implement human join replacing a bot:
  - preserve cell state
  - transfer control atomically at a tick boundary
  - send welcome/world state
- [x] Implement human disconnect:
  - enter grace period
  - keep the cell alive or safe according to policy
  - switch to bot control when grace expires
- [x] Implement reconnect token validation and resumption.
- [x] Prevent stale human inputs from a previous controller.
- [x] Implement takeover metrics and logs.
- [x] Implement human-only behavior:
  - no bot fill
  - no bot takeover
  - slot release or reservation policy
- [x] Write tests:
  - join into a bot slot
  - disconnect -> grace -> bot takeover
  - reconnect during grace
  - reconnect after grace
  - human-only room never creates a bot
  - input from an old controller is ignored
- [x] Run a long test with repeated joins/leaves and check for leaks.

## Acceptance Criteria

- Public rooms stay populated to the configured target.
- A human can join and immediately control an existing bot cell.
- A disconnected human's cell is bot-controlled after grace.
- A reconnecting human resumes the same cell during grace.
- Late reconnect after grace takes over the bot-controlled cell.
- Human-only rooms never create bots and handle disconnects according to policy.
- No stale input or ownership bugs appear in tests.
- Bots use only public simulation views and the input interface.

## Testing

- Unit tests for bot decisions.
- Integration tests for takeover transitions.
- Repeated join/leave stress test.
- Metrics assertions for takeover counts.
- Manual playtest for control handoff smoothness.

## Risks

- Handoff at the wrong point in a tick can cause double input or lost input.
- Reconnect tokens can leak if logged.
- Bots may behave poorly at room edges or in crowded areas.
- Grace-period policy affects gameplay fairness; needs tuning.

## References

- [Architecture](../architecture.md)
- [Cell Game](../games/cell.md)
- [Protocol](../protocol.md)
- [Testing](../testing.md)

## Implementation Notes

- `bot` exposes `BotView`/`perceive`, `Difficulty` presets, and `BotBrain` with
  reaction delay and a 5 Hz think rate. Inputs flow through `SlotInputs`, the
  same interface humans use.
- Rooms own `SlotController { control: Human | Bot, reconnect_token,
  token_expires_at }`. Joining takes over the lowest bot-controlled slot and
  updates the slot identity while preserving the cell. Disconnects start a
  grace period; grace expiry converts the slot to a bot, and reconnect tokens
  remain valid for `reconnect_token_ttl` afterwards.
- `RoomOptions::human_only` suppresses bot fill and takeover; expired grace
  slots are released instead of becoming bots.
- Quick join retries candidate rooms before creating a new one, and reconnect
  requests are routed back to the room that issued the token.
- Metrics: `cellgame_active_bots`, `cellgame_takeover_total`,
  `cellgame_reconnect_total`; takeover and grace transitions also emit debug
  logs.
- Tests: room unit tests cover takeover, grace, reconnect during/after grace,
  stale inputs, human-only behavior, and a 100-cycle join/leave leak check;
  WebSocket integration tests cover bot takeover, reconnect, and invalid
  tokens.
