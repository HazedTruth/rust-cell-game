# Phase 3: WASM Client

- Status: Complete (Phase 6 follow-ups)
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

- [x] Set up the Bevy app and plugin/module structure.
- [x] Implement native and WASM entry points.
- [x] Implement a transport abstraction:
  - WebSocket connection
  - text frame handling for JSON
  - reconnect/error states
- [x] Implement the protocol client codec and message dispatch.
- [x] Implement app states:
  - Connecting
  - MainMenu
  - QuickJoin
  - Playing
  - Dead
- [x] Implement name and color selection.
- [x] Implement quick join.
- [x] Implement world initialization:
  - bounds
  - food
  - cells
- [x] Implement rendering:
  - world bounds/grid
  - food
  - cells
  - names
  - mass/score
  - health/death state if applicable
- [x] Implement camera:
  - follow predicted local cell
  - zoom based on mass
  - clamp to world bounds where appropriate
- [x] Implement local prediction:
  - shared movement step
  - input sequence history
  - send input at configured rate
- [x] Implement reconciliation:
  - apply acked sequence
  - reset to server state
  - replay unacknowledged inputs
  - snap on large corrections
- [x] Implement remote dead reckoning:
  - integrate velocity up to 100 ms
  - hold after horizon
  - snap on threshold
  - no interpolation
- [x] Implement food add/remove handling.
- [x] Implement cell add/remove/update handling.
- [x] Implement leaderboard display.
- [x] Implement death and respawn flow.
- [x] Implement connection status and error display.
- [x] Implement a main menu shell with game type = Cell.
- [x] Add client-side tests:
  - movement step parity
  - reconciliation replay
  - dead-reckoning horizon
  - correction threshold
  - entity removal
- [x] Build the WASM client and serve it from the server or a static server.
- [x] Add a browser smoke test for connect, join, two-client visibility, and movement.
- [ ] Add scripted browser coverage for death and respawn; server and client netcode tests cover both flows.
- [x] Measure and record WASM build size and startup time.
- [ ] Tune threshold behavior under 50/150/300 ms simulated latency in Phase 6.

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

## Verification

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo check -p client --target wasm32-unknown-unknown
cargo run -p xtask -- wasm-build
cargo build -p server
cd scripts && npm install && npm run smoke
```

Automated client coverage: 8 netcode/profile unit tests and 1 native WebSocket integration test that joins a real server, predicts movement, applies snapshots, and reconciles acknowledged inputs. The workspace also includes the Phase 2 server suite.

## Results

Environment: Linux x86_64, 13th Gen Intel i9-13900K, 32 logical CPUs, release WASM build with `wasm-bindgen` 0.2.130.

| Metric | Result |
| --- | ---: |
| WASM binary | 29,742,623 bytes (28.4 MiB) |
| WASM gzip | 7,043,644 bytes (6.7 MiB) |
| JavaScript bindings | 108,698 bytes |
| Browser startup, first page | 0.499 s |
| Browser startup, second concurrent page | 5.681 s |
| Two-client smoke | 2 cells visible per page |
| Local movement smoke | Passed |

Startup was measured with headless Chromium using SwiftShader CPU WebGL2. The second page started while the first page was rendering, so its startup is not a clean warm-start measurement. See [the browser screenshot](../reports/phase3-browser.png).

## Acceptance Notes

- The client loads, connects, quick joins, renders the world, and moves in Chromium.
- Two browser clients appear in each other's snapshots.
- Local prediction uses the shared `cell` movement step; snapshots reconcile unacknowledged inputs.
- Remote cells use dead reckoning capped at 100 ms with no interpolation.
- Input sequences start at 1 and remain monotonic across clear/death so the server never ignores new-life inputs after a respawn.
- A native integration test exercises the real handshake, join, input, snapshot, and reconciliation path.
- Native rendering could not be launched in the container because Xvfb has no usable GPU; the browser path validates the same app code.
- Browser automation does not yet force a death; death and respawn are covered by server integration tests and client state tests.
- Threshold tuning under simulated latency remains Phase 6 work.

## Follow-ups

- Add deterministic browser death/respawn coverage using a test scenario with a larger hostile cell.
- Measure local correction rates and movement feel at 50/150/300 ms RTT.
- Add an optimized WASM pipeline if binaryen `wasm-opt` is available and compatible; the current 29.7 MB unoptimized release artifact is acceptable for local play.
- Consider splitting debug symbols or Brotli precompression for hosted builds.
