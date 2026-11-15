# Phase 5: Lobbies and Matchmaking

- Status: Not started
- Depends on: Phase 4
- Unblocks: Phase 6

## Goal

Support quick join and player-created lobbies with public/private visibility, invite codes, and human-only rooms.

## Scope

- Lobby list, create, join, leave, ready, and start.
- Public and private lobbies.
- Invite codes.
- Human-only lobbies.
- Lobby roster and capacity.
- Quick-join policy across public rooms and new rooms.
- Game type field with Cell only.
- Client lobby screens.

## Out of Scope

- Persistent groups or friends lists.
- Ranked matchmaking.
- Cross-process lobby discovery.
- GunLvlUp lobby options beyond the game kind field.

## Deliverables

- Lobby protocol messages and validation.
- In-process lobby manager.
- Quick-join policy.
- Client lobby browser and creation UI.
- Lobby state and roster UI.
- Access-control tests.
- Lobby metrics.

## Tasks

- [ ] Implement lobby data model:
  - ID
  - short invite code
  - name
  - visibility
  - human-only flag
  - max players
  - game kind
  - members
  - in-progress state
- [ ] Implement lobby lifecycle:
  - create
  - join
  - leave
  - start
  - close
- [ ] Implement lobby list for public lobbies only.
- [ ] Implement private lobby access by code.
- [ ] Implement host/start rules for the MVP.
- [ ] Implement capacity enforcement.
- [ ] Implement human-only enforcement:
  - no bot creation
  - no bot takeover
  - documented disconnect behavior
- [ ] Implement quick join:
  - prefer public rooms with space
  - apply bot fill policy
  - create a room if none are suitable
- [ ] Implement game kind on rooms and lobbies with only Cell valid.
- [ ] Implement lobby rate limits.
- [ ] Implement client screens:
  - lobby browser
  - create lobby
  - join by code
  - lobby roster
  - ready/start state
- [ ] Handle lobby and room transitions:
  - lobby -> starting -> in game
  - leave -> menu/browser
  - room closed -> error/menu
- [ ] Implement lobby metrics.
- [ ] Write tests:
  - public lobby visibility
  - private lobby code required
  - capacity limits
  - human-only never spawns bots
  - quick join fills existing rooms
  - quick join creates a room when needed
  - start transitions members into the room
- [ ] Run an end-to-end multiuser lobby test.

## Acceptance Criteria

- Players can create, list, join, and start public lobbies.
- Private lobbies require the correct code and are not listed.
- Invite codes are validated and rate-limited.
- Human-only lobbies never create or retain bots.
- Quick join enters an existing suitable room or creates a new one according to policy.
- Lobby capacity and readiness are enforced server-side.
- Room/lobby transitions do not leak players or rooms.
- Client lobby flows work in the browser.

## Testing

- Integration tests for lobby permissions and lifecycle.
- End-to-end tests with multiple clients.
- Rate-limit tests.
- Room cleanup and leak tests.
- Manual browser test for lobby UX.

## Risks

- Lobby and room state can diverge during start/leave transitions.
- Private code enumeration needs rate limiting.
- Human-only disconnect semantics need an explicit policy.
- Host absence may block starts; define auto-start or host migration behavior.

## References

- [Protocol](../protocol.md)
- [Architecture](../architecture.md)
- [Cell Game](../games/cell.md)
- [Testing](../testing.md)
