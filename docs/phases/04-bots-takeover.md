# Phase 4: Bots and Takeover

- Status: Not started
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

- [ ] Implement a bot perception view from the simulation.
- [ ] Implement bot decision logic:
  - detect threats
  - choose food, prey, or flee target
  - handle world edges
  - wander fallback
- [ ] Implement a bot think rate lower than the tick rate.
- [ ] Implement difficulty presets:
  - reaction delay
  - decision noise
  - aggression
  - flee threshold
  - optional input error
- [ ] Implement bot inputs through the same input interface as humans.
- [ ] Implement room fill policy:
  - target population
  - maximum bots
  - fill delay
  - no bots in human-only rooms
- [ ] Implement the slot/controller model:
  - human controller with connection and last input
  - bot controller with brain
  - cell ownership
- [ ] Implement human join replacing a bot:
  - preserve cell state
  - transfer control atomically at a tick boundary
  - send welcome/world state
- [ ] Implement human disconnect:
  - enter grace period
  - keep the cell alive or safe according to policy
  - switch to bot control when grace expires
- [ ] Implement reconnect token validation and resumption.
- [ ] Prevent stale human inputs from a previous controller.
- [ ] Implement takeover metrics and logs.
- [ ] Implement human-only behavior:
  - no bot fill
  - no bot takeover
  - slot release or reservation policy
- [ ] Write tests:
  - join into a bot slot
  - disconnect -> grace -> bot takeover
  - reconnect during grace
  - reconnect after grace
  - human-only room never creates a bot
  - input from an old controller is ignored
- [ ] Run a long test with repeated joins/leaves and check for leaks.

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
