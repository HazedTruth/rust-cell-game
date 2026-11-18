# Netcode

## Principles

- Server authoritative.
- 30 Hz simulation and snapshots.
- No interpolation on the client.
- Local prediction plus server reconciliation for the player's cell.
- Short-horizon dead reckoning for remote cells.
- Visible corrections are acceptable; delayed or inaccurate control is not.

The absence of interpolation means the client renders the latest predicted/dead-reckoned state rather than blending between snapshots. Corrections snap to the authoritative state when they exceed a threshold.

## Tick and Snapshot Model

- Server ticks at 30 Hz (33.3 ms interval).
- Snapshots are produced every tick in the MVP.
- The server processes client inputs at the start of a tick.
- Each snapshot carries the tick number and the highest input sequence processed for the receiving player.
- The client sends inputs at up to 30-60 Hz, bounded by server limits.
- Simulation time is the integer tick count; wall-clock time is used only for deadlines and timeouts.

## Local Prediction

The client predicts only its own cell.

1. On input, assign a new monotonic sequence number. The first is 1; sequences keep increasing across respawns so a new life is not rejected as stale.
2. Apply the movement step immediately using the shared `cell` step function.
3. Send `Input { seq, move_dir }` to the server.
4. Store the input in an unacknowledged history buffer.
5. Render the predicted cell position.

Prediction must use the same tuning constants and movement formula as the server. The client obtains tuning from `WorldConfig`/content version, not from hardcoded duplicate values.

### Reconciliation

When a snapshot arrives:

1. Read `acked_input_seq`.
2. Discard acknowledged inputs from the history.
3. Reset the local predicted state to the authoritative cell state.
4. Replay all unacknowledged inputs in order.
5. Render the reconciled result.

The replay must be cheap. At 60 Hz input and 100 ms RTT, the buffer is roughly six inputs.

### Correction Thresholds

- If the authoritative position differs from the predicted position by more than a configurable threshold, snap immediately.
- Small differences are still corrected by reconciliation; there is no interpolation.
- A large correction caused by respawn or takeover replaces the local state entirely.

Suggested initial threshold: `max(2.0 units, 0.1 * cell_radius)`. Tune in Phase 3.

## Remote Cells and Dead Reckoning

Remote cells are not predicted from input, because the client does not know their input.

- Snapshots provide position and velocity for each cell.
- The client integrates remote cell position using snapshot velocity for at most 100 ms after the snapshot.
- After the horizon expires, hold the last position until a new snapshot arrives.
- On a new snapshot, compare the dead-reckoned position with the authoritative position:
  - Below the correction threshold: accept the new authoritative state directly.
  - Above the threshold: snap to the authoritative state.
- There is no position blending or interpolation.

Dead reckoning is intentionally short because cells change direction sharply. The goal is to hide sub-tick gaps, not to simulate remote input.

## Visual Stepping

At 30 Hz with no interpolation, remote cells update in visible steps. Mitigations:

- Local prediction keeps the player's own cell responsive.
- Short dead reckoning reduces apparent gaps between snapshots.
- Camera follows the predicted local cell, so local motion appears smooth even when remote updates step.
- If playtests show unacceptable stepping, the first response is tuning the dead-reckoning horizon and snapshot rate/codec, not adding interpolation. Revisiting interpolation requires a new decision record.

## Join and Recovery Flow

1. Handshake completes.
2. Join request is accepted.
3. Server sends `Welcome` with IDs, tick rate, world config, and reconnect token if applicable.
4. Server sends `WorldInit` with all cells and food.
5. Client initializes local state and begins sending input.
6. Snapshots update the world; local prediction begins after the first authoritative local cell state is received.
7. If the socket drops unexpectedly, the client keeps its reconnect token, waits one second, and retries up to five times before returning to the menu.

If a snapshot or keyframe is missed or rejected by validation, the client requests recovery or waits for the next keyframe. In the MVP, recovery is a full `WorldInit`.

## Death and Respawn

- A snapshot/event informs the client that its cell died.
- The client stops prediction and shows the death state.
- Respawn is a client request after the server-provided respawn time.
- The server creates a new cell, returns `Respawned`, and resets input sequence expectations.
- Inputs with sequences from the previous life are ignored.
- Remote observers see the old cell removed and the new cell added.

## Takeover and Reconnect

- A human replacing a bot receives the existing cell state in `Welcome`/`WorldInit`.
- Prediction starts from the server's authoritative state; unacknowledged input history is empty.
- A reconnecting human must present the reconnect token during the grace period.
- After grace expires, the bot controller takes over the same cell; on reconnect, the human resumes from the bot's current state.
- The client shows a `Reconnecting` state, retries with the saved token, and returns to the menu if the token is rejected or retries are exhausted.
- Behind the multi-process gateway, `X-Forwarded-For` hashing normally routes the retry to the same backend process that owns the token.
- Sequence numbers are per connection/life, and the server must not apply stale inputs from a previous controller.

## Slow Clients and Backpressure

- Each connection has a bounded outbound queue.
- The room never waits for a client.
- When a client's queue is full, the server drops snapshots for that client.
- Food deltas are not safe to drop independently; the server forces a keyframe after dropping or retains deltas until acknowledgement.
- The MVP policy is: on queue overflow, drop queued snapshots for that client and send a keyframe when the queue drains.
- Metrics track queue depth, dropped snapshots, keyframe frequency, and RTT.

## Latency Targets

Initial targets for playability, not hard requirements:

| Metric | Target |
| --- | --- |
| Local RTT | <60 ms ideal, <150 ms playable |
| Input-to-predicted-motion | <1 frame locally |
| Snapshot interval | 33.3 ms |
| Dead-reckoning horizon | <=100 ms |
| Correction frequency | Rare below 100 ms RTT, measurable above |

These targets are validated with bot latency simulation and swarm tests in Phase 6.

## Testing

- Unit-test the shared movement step on server and client code paths.
- Test prediction and reconciliation with synthetic snapshot sequences.
- Test dead reckoning horizon, threshold snapping, and correction behavior.
- Test join, death, respawn, takeover, and reconnect state transitions.
- Add deterministic netcode scenarios that replay recorded message sequences.
- Measure bandwidth and correction rates under simulated latency and input rates.
- Verify no interpolation logic exists in remote cell rendering paths.

## Future GunLvlUp Changes

GunLvlUp adds projectiles and more dynamic entities:

- Bullets use dead reckoning from spawn position/velocity and correction on hit/despawn.
- AOI and binary snapshots become mandatory at target density.
- Prediction may include local firing visuals while hits remain server-authoritative.
- The same no-interpolation rule applies unless explicitly reconsidered.

See [games/gunlvlup.md](games/gunlvlup.md).
