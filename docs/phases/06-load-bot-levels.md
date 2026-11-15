# Phase 6: Load and Bot Levels

- Status: Not started
- Depends on: Phase 5
- Unblocks: Phase 7

## Goal

Prove the server under sustained load, provide configurable bot levels, and document the JSON performance limits.

## Scope

- Server-side bot difficulty and latency simulation.
- Optional browser bot mode.
- Headless swarm client scenarios.
- Load reports.
- Queue, tick, bandwidth, and memory measurements.
- JSON capacity limits.

## Out of Scope

- Binary protocol implementation.
- AOI/delta cell compression.
- Multi-process scaling.
- GunLvlUp load scenarios.

## Deliverables

- Configurable bot difficulty presets exposed to server configuration and lobbies.
- Bot latency simulation.
- Swarm scenarios: ramp, steady, burst, multi-room.
- Load reports with hardware and build details.
- Documented JSON room caps and bandwidth.
- Fixes for any leaks or stalls found under load.
- Optional browser bot mode if prioritized.

## Tasks

- [ ] Implement bot difficulty configuration:
  - Easy
  - Normal
  - Hard
  - Expert
- [ ] Expose difficulty settings to room/lobby configuration.
- [ ] Implement simulated bot latency:
  - delayed perception
  - delayed inputs
  - jitter
- [ ] Implement optional browser bot mode:
  - drive the local client through the normal input path
  - expose a development flag or menu option
  - document limitations
- [ ] Implement swarm client scenarios:
  - ramp from 0 to N clients
  - steady N clients
  - burst joins
  - multiple rooms
- [ ] Implement swarm input generation:
  - movement patterns
  - optional latency profiles
- [ ] Collect client-side metrics:
  - connection success
  - join time
  - snapshot rate
  - RTT or message latency
  - errors/disconnects
- [ ] Collect server metrics during scenarios.
- [ ] Run and record:
  - 50-player JSON room
  - 200-client swarm
  - 5-room multi-room load
  - 30-minute soak
- [ ] Analyze tick lateness, queue depth, bandwidth, CPU, and memory.
- [ ] Identify and fix:
  - leaks
  - unbounded queues
  - tick stalls
  - unnecessary allocations
- [ ] Document JSON limits and when the binary codec is required.
- [ ] Produce a load report linked from this phase.
- [ ] Update performance targets with measured results.

## Acceptance Criteria

- Bot difficulty presets produce observably different behavior.
- Simulated latency works for server bots without affecting other rooms.
- Swarm clients connect, join, move, and receive snapshots.
- A 200-client swarm runs without server failure or unbounded resource growth.
- A 30-minute soak completes with stable memory and tick lateness.
- Five rooms run concurrently under load.
- A load report documents scenarios, hardware, results, and limits.
- JSON room caps are documented and enforced.
- Any budget misses have a documented mitigation plan.

## Testing

- Automated swarm scenarios with pass/fail thresholds.
- Soak test with leak detection.
- Metrics assertions for queue depth and drops.
- Manual playtest with mixed human and bot difficulty.
- Bot behavior sanity tests.

## Risks

- Swarm clients may become the bottleneck instead of the server.
- JSON bandwidth may cap load before server CPU does.
- Browser bot mode may distort performance measurements.
- Soak runs may surface rare race or cleanup bugs.
- Local development hardware may not represent deployment hardware.

## References

- [Performance](../performance.md)
- [Cell Game](../games/cell.md)
- [Testing](../testing.md)
- [Architecture](../architecture.md)
