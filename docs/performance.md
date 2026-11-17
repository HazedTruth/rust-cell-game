# Performance

## Goals

- Prove the cell MVP meets a stable 30 Hz tick budget.
- Establish repeatable benchmarks and load tests before optimization work.
- Measure the cost of JSON and identify the threshold for switching to binary.
- Demonstrate room-level concurrency on a single server process.
- Provide a baseline for the future GunLvlUp game type.

Performance work starts in Phase 1 and continues every phase. It is not a single late phase.

## Budgets

The tick interval is 33.3 ms at 30 Hz. Budgets are for a room at target density on one worker core.

| Metric | Target | Notes |
| --- | --- | --- |
| Cell simulation p99 | <=8 ms, aim <=5 ms | 100 cells + 2,000 food |
| Snapshot preparation p99 | <=8 ms | Includes per-client encoding at 50 players |
| Total room tick p99 | <=16 ms | Leaves headroom in the 33.3 ms interval |
| Tick lateness p99 | <5 ms | Measured from deadline |
| Allocations per tick | Stable, no unbounded growth | Reuse buffers and arenas |
| Outbound queue depth | Bounded | Drop stale snapshots |
| Room memory | <64 MiB at target density | Baseline, adjust with data |
| Workers | One room per worker at a time | Rooms distributed across worker pool |

If a budget is missed, record the measurement and either optimize or revise the target with a documented reason.

## Load Matrix

| Scenario | Configuration | Purpose |
| --- | --- | --- |
| Sim baseline | 100 cells, 2,000 food, headless | Phase 1 tick budget |
| Networked room | 50 humans, 2,000 food, JSON | MVP bandwidth and tick cost |
| Bot room | 50 bots, 2,000 food | AI and takeover overhead |
| Multi-room | 5 rooms, 50 players or bots each | Worker pool concurrency |
| Swarm ramp | 0 -> 200 clients over 60 s | Join, spawn, and queue behavior |
| Swarm steady | 200 clients for 10 min | Stability and leaks |
| Swarm burst | 500 clients if supported | Capacity discovery |
| Latency mix | Bot inputs delayed 50/150/300 ms | Prediction and correction behavior |
| Soak | Target load for 30 min | Memory, queues, tick lateness |

Post-binary scenarios raise the room cap toward 100 and the swarm target toward 500.

## Bandwidth Targets

### JSON MVP

JSON is a development choice and is expected to limit room size.

| Metric | Target |
| --- | --- |
| Room cap | ~50 players |
| Per-client bandwidth | <=150 KB/s at 50 players |
| Snapshot size | <=5 KB typical at 50 players |
| World init | <=250 KB including 2,000 food, one-time cost |
| Food deltas | Small; additions/removals only |

These targets are provisional and must be measured in Phase 2. If 50 players cannot meet them, lower the cap or move the binary codec earlier.

Phase 2 measurement (release build, 13th Gen Intel i9-13900K) revised the provisional 50-player JSON budget: snapshots measured 9.3 KiB and 280 KiB/s per client. The revised local-MVP budget is <=10 KiB and <=300 KiB/s at a 50-player cap. Tick cost remains well inside budget (0.650 ms average, 2 ms p99). The binary codec is prioritized before public-scale rooms. See [the Phase 2 load report](reports/phase2-load.json).

Phase 6 measurement (release build, same host) ran a 50-player JSON room with 200 food and a 5 s keyframe interval: snapshots averaged 5.3 KiB and 155 KiB/s per client at 29.85 snapshots/s, with p95 join latency 46 ms and p95 RTT 24 ms. A 200-client swarm split across four 50-player rooms sustained 29.83 snapshots/s and 168.5 KiB/s per client. Five 10-player rooms sustained 29.85 snapshots/s and 56.6 KiB/s per client. Maximum room tick duration was 2.30 ms and maximum tick lateness 0.20 ms; no snapshots were dropped and no client reported an error or disconnect. The 50-player JSON cap remains reasonable. See [the Phase 6 load report](reports/phase6-load.md).

### Post-Binary

| Metric | Target |
| --- | --- |
| Room cap | 100 players |
| Per-client bandwidth | <=64 KB/s |
| Snapshot size | <=2 KB typical at 100 players with AOI/delta |
| Encode p99 per room | Within snapshot budget |

### Client Startup

Phase 3 recorded the release browser client at 29.7 MB WASM (7.0 MB gzip) and 108.7 KB of JavaScript bindings. Headless Chromium with SwiftShader CPU WebGL2 reached the menu in 0.499 s for the first page; a second concurrent page took 5.681 s because the first page was already rendering in software. These are local reference numbers, not hosted-network targets. See [the Phase 3 report](reports/phase3-client.json).

## Benchmark Scenarios

Benchmarks live in the relevant crates and are orchestrated by `xtask`.

### Simulation

- Synthetic world with 100 cells and 2,000 food.
- Fixed input pattern: wandering movement, collisions, eating, respawn.
- Measure tick duration distribution (p50, p95, p99, max).
- Measure allocations and entity counts.
- Run with generation/reuse of entity IDs.

### Snapshot

- 50 clients with unique AOI or full-world state.
- Measure snapshot build, encode, and queue time.
- Measure bytes per snapshot and per second.
- Compare JSON and binary when available.

### AI

- 50 bots at configured think rates.
- Measure decision cost and its share of tick time.
- Compare difficulty presets.

### Server

- Five rooms on one process, each at target density.
- Measure per-room tick lateness, worker utilization, and queue depth.
- Verify no room starves another.

## Profiling Workflow

- Use `divan` or `criterion` for microbenchmarks.
- Use `cargo flamegraph` or `pprof` for CPU profiles.
- Use `tokio-console` for task and runtime behavior.
- Use heap profiling or allocation counters for churn.
- Capture a baseline before each optimization change.
- Keep benchmark scenarios deterministic where possible.

Profiles and benchmark output are stored outside the repository or in a documented, gitignored directory.

## Metrics

The server should export or log:

- Room count and state.
- Tick duration and lateness per room.
- Entity counts: cells, food.
- Snapshot build and encode duration.
- Snapshot bytes per room and per client.
- Outbound queue depth and dropped snapshots.
- Input messages per second and rejected inputs.
- Connection count, joins, leaves, takeovers.
- Bot count and AI tick duration.
- Worker utilization and room distribution.
- Memory per room and process RSS.
- Keyframe frequency and reasons.

Metrics should be available in tests and via an HTTP endpoint in Phase 2.

## Scaling Path

1. **JSON + full cells + food deltas.** MVP, about 50 players per room.
2. **Binary codec behind the existing trait.** Lower bandwidth and CPU per snapshot.
3. **Per-client cell deltas and AOI.** Raise room caps and reduce bandwidth.
4. **Multi-process rooms.** Horizontal scaling beyond one process.
5. **Intra-room parallelism.** Only if measurements show a single-threaded room cannot meet the target. This complicates determinism and is not planned for the cell MVP.

Do not add intra-room parallelism before measuring. Room-level parallelism is expected to be sufficient for the cell game.

## JSON Limits and Binary Decision

Switch to binary earlier than planned if any of these occur:

- 50-player rooms exceed the tick or bandwidth budget.
- Snapshot encoding dominates tick time.
- Swarm clients saturate the server before the target count.
- GunLvlUp development starts and requires bullet-scale snapshots.

The codec switch must not require changes to simulation or message semantics. See [protocol.md](protocol.md).

## Future GunLvlUp Targets

These are planning targets for the future phase, not MVP commitments:

| Metric | Target |
| --- | --- |
| Entities per room | 100 tanks, 10,000 bullets, polygons |
| Simulation p99 | <=16 ms on one core, with headroom |
| Snapshot | Binary, delta, AOI, quantized |
| Bandwidth | Documented per-client budget at 30 Hz |
| Swarm | 500 clients across rooms |
| Encoding | Per-client delta encode within tick budget |

GunLvlUp is expected to require intra-room optimization or parallelism if these targets are missed.

## Reporting

Each phase that changes performance must produce a short report containing:

- Scenario and configuration.
- Hardware and build profile.
- p50/p95/p99 results.
- Bandwidth and memory.
- Comparison with the previous baseline.
- Decisions made: optimize, defer, or revise the budget.

Load reports are linked from the phase documents.
