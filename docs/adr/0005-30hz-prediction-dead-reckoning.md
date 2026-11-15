# ADR 0005: 30 Hz with Prediction and Dead Reckoning, No Interpolation

- Status: Accepted
- Date: 2026-11-15

## Context

The project wants fast network updates and does not want client interpolation. Without interpolation, rendering uses the latest predicted or extrapolated state, and corrections are visible. The server must remain authoritative while the local player still feels responsive.

## Decision

- Tick and snapshot at 30 Hz.
- Predict the local player's cell and reconcile against server snapshots using acknowledged input sequences.
- Dead-reckon remote cells from snapshot velocity for at most 100 ms.
- Do not interpolate positions.
- Snap to authoritative state when errors exceed a threshold.

## Consequences

Positive:

- Responsive local control independent of RTT.
- No interpolation buffer or render delay.
- Simpler client rendering pipeline.
- Lower bandwidth than higher snapshot rates or interpolation schemes that require more history.

Negative:

- Remote movement can visibly step at 30 Hz.
- Dead reckoning can overshoot on sharp turns and require snapping.
- Corrections may be visible under latency.
- Fast projectiles in GunLvlUp may need a higher rate or better extrapolation.

Mitigations:

- Keep the dead-reckoning horizon short.
- Camera follows predicted local state.
- Tune thresholds and snapshot rate with playtests.
- Revisit interpolation only through a new decision record.
- GunLvlUp will re-evaluate snapshot rate and projectile extrapolation.
