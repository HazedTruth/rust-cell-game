# Phase 3: WASM Client

- Status: Not started
- Depends on: Phase 2
- Unblocks: Phase 4

## Goal

Deliver a playable browser client with local prediction and remote dead reckoning, using the same code natively for development.

## Scope

- Bevy client with native and WASM builds.
- WebSocket transport and protocol decoding.
- Connection, menu, quick join, gameplay, and death states.
- World, food, and cell rendering.
- Camera follow and mass-based zoom.
- Local prediction and reconciliation.
- Remote dead reckoning with no interpolation.
- HUD, leaderboard, and death/respawn UI.
- Name and color selection.
- Basic game-type selection showing Cell only.

## Out of Scope

- Lobby browser and lobby creation.
- Bot difficulty UI.
- Accounts.
- Mobile polish.
- GunLvlUp.

## Deliverables

- `client` crate with Bevy plugins/modules.
- Native and WASM run instructions.
- Browser build served locally.
- Prediction and reconciliation implementation.
- Dead-reckoning implementation.
- Playable rendering and HUD.
- Client-side tests for netcode logic.
- Browser smoke test.

## Tasks

- [ ] Set up the Bevy app and plugin/module structure.
- [ ] Implement native and WASM entry points.
- [ ] Implement a transport abstraction:
  - WebSocket connection
  - text frame handling for JSON
  - reconnect/error states
- [ ] Implement the protocol client codec and message dispatch.
- [ ] Implement app states:
  - Connecting
  - MainMenu
  - QuickJoin
  - Playing
  - Dead
- [ ] Implement name and color selection.
- [ ] Implement quick join.
- [ ] Implement world initialization:
  - bounds
  - food
  - cells
- [ ] Implement rendering:
  - world bounds/grid
  - food
  - cells
  - names
  - mass/score
  - health/death state if applicable
- [ ] Implement camera:
  - follow predicted local cell
  - zoom based on mass
  - clamp to world bounds where appropriate
- [ ] Implement local prediction:
  - shared movement step
  - input sequence history
  - send input at configured rate
- [ ] Implement reconciliation:
  - apply acked sequence
  - reset to server state
  - replay unacknowledged inputs
  - snap on large corrections
- [ ] Implement remote dead reckoning:
  - integrate velocity up to 100 ms
  - hold after horizon
  - snap on threshold
  - no interpolation
- [ ] Implement food add/remove handling.
- [ ] Implement cell add/remove/update handling.
- [ ] Implement leaderboard display.
- [ ] Implement death and respawn flow.
- [ ] Implement connection status and error display.
- [ ] Implement a main menu shell with game type = Cell.
- [ ] Add client-side tests:
  - movement step parity
  - reconciliation replay
  - dead-reckoning horizon
  - correction threshold
  - entity removal
- [ ] Build the WASM client and serve it from the server or a static server.
- [ ] Add a browser smoke test for connect, join, move, die, respawn.
- [ ] Measure and record WASM build size and startup time.
- [ ] Tune prediction and dead-reckoning thresholds with playtests.

## Acceptance Criteria

- The client loads in a browser and connects to a local server.
- A player can quick join, move, eat food, grow, die, and respawn.
- Two human clients see each other in the same room.
- Local movement feels responsive under simulated 100 ms RTT.
- Remote cells do not use interpolation.
- Dead reckoning corrects without visible drift accumulation.
- The native build runs the same gameplay code.
- Browser smoke test passes.
- WASM build size and startup are recorded.

## Testing

- Client logic unit tests outside Bevy where possible.
- Manual playtest with two clients.
- Automated browser smoke test.
- Native integration test against a real server.
- Latency simulation through a delayed test client or proxy.
- Visual check for interpolation absence and correction behavior.

## Risks

- Bevy WASM startup and asset loading may need extra tuning.
- Prediction can drift if client and server tuning diverge; share tuning data.
- Dead reckoning may look poor on sharp turns; tune horizon and thresholds.
- Input timing and browser throttling may affect responsiveness.
- WASM build/debug cycles are slower; rely on native builds.

## References

- [Netcode](../netcode.md)
- [Protocol](../protocol.md)
- [Cell Game](../games/cell.md)
- [Performance](../performance.md)
