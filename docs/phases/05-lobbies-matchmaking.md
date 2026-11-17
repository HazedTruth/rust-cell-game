# Phase 5: Lobbies and Matchmaking

- Status: Complete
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

- [x] Implement lobby data model:
  - ID
  - short invite code
  - name
  - visibility
  - human-only flag
  - max players
  - game kind
  - members
  - in-progress state
- [x] Implement lobby lifecycle:
  - create
  - join
  - leave
  - start
  - close
- [x] Implement lobby list for public lobbies only.
- [x] Implement private lobby access by code.
- [x] Implement host/start rules for the MVP.
- [x] Implement capacity enforcement.
- [x] Implement human-only enforcement:
  - no bot creation
  - no bot takeover
  - documented disconnect behavior
- [x] Implement quick join:
  - prefer public rooms with space
  - apply bot fill policy
  - create a room if none are suitable
- [x] Implement game kind on rooms and lobbies with only Cell valid.
- [x] Implement lobby rate limits.
- [x] Implement client screens:
  - lobby browser
  - create lobby
  - join by code
  - lobby roster
  - ready/start state
- [x] Handle lobby and room transitions:
  - lobby -> starting -> in game
  - leave -> menu/browser
  - room closed -> error/menu
- [x] Implement lobby metrics.
- [x] Write tests:
  - public lobby visibility
  - private lobby code required
  - capacity limits
  - human-only never spawns bots
  - quick join fills existing rooms
  - quick join creates a room when needed
  - start transitions members into the room
- [x] Run an end-to-end multiuser lobby test.

## Acceptance Criteria

- Players can create, list, join, and start public lobbies.
- Private lobbies require the correct code and are not listed.
- Invite codes are validated and rate-limited.
- Human-only lobbies never create or retain bots.
- Quick join enters an existing suitable room or creates a new one according to policy.
- Lobby capacity and readiness are enforced server-side.
- Room/lobby transitions do not leak players or rooms.
- Client lobby flows work in the browser.

## Implementation Notes

- `server::lobby::LobbyManager` owns lobby metadata, short invite codes, host
  migration, readiness, and the handoff into a room. It does not hold room
  simulation state.
- Lobby broadcasts are personalized because `LobbyState` carries `self_id`, so
  the client can identify the local roster row without matching names.
- Lobby-started rooms use `RoomOptions { human_only }` and are excluded from
  quick join. Quick-join rooms keep the default bot fill and takeover policy.
- Public lobbies are joined by ID from the browser. Private lobbies can only be
  joined by invite code; codes are case-insensitive and unique.
- Starting requires the host and every guest to be ready. The host is ready on
  creation. If the host leaves, the oldest remaining member is promoted.
- Lobby rate limits are per connection: 30 lobby requests, 5 list refreshes, and
  10 creates/joins per second by default.
- The client adds `LobbyBrowser` and `LobbyRoom` states with a public browser,
  invite-code entry, create controls, roster, ready, start, and leave.
- Metrics: `cellgame_active_lobbies`, `cellgame_lobbies_created_total`,
  `cellgame_lobbies_closed_total`, `cellgame_lobby_joins_total`, and
  `cellgame_lobby_starts_total`.
- Protocol version is now 2 because lobby actions gained join-by-ID and
  personalized `LobbyState.self_id`.

## Testing

- Integration tests for lobby permissions and lifecycle.
- End-to-end tests with multiple clients.
- Rate-limit tests.
- Room cleanup and leak tests.
- [x] Manual browser test for lobby UX.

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
