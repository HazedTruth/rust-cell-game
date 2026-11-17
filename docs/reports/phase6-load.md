# Phase 6 Load Report

## Environment

- Host: 13th Gen Intel Core i9-13900K, 16 cores / 32 logical CPUs, 15 GiB RAM.
- OS: Linux 6.6 in WSL2.
- Toolchain: rustc 1.100.0, optimized `release` build.
- Server and swarm clients ran on the same host over localhost.
- Server room config: 30 Hz ticks/snapshots, 200 food, 5 s keyframe interval, no bot fill, `ServerConfig::for_tests`-derived world bounds.
- Report data: [phase6-load.json](phase6-load.json). Soak data: [phase6-soak.json](phase6-soak.json).

Run the matrix with:

```bash
cargo run --release -p swarm --example load_report
```

## Scenarios

| Scenario | Clients | Room cap | Rooms | Snapshot rate | Snapshot bandwidth | Snapshot size | Join p95 | RTT p95 | Errors |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Smoke | 8 | 8 | 1 | 30.17/s | 45.7 KiB/s | 1.5 KiB | 44.2 ms | 21.3 ms | 0 |
| Ramp over 10 s | 100 | 64 | 2 | 29.79/s | 249.8 KiB/s | 8.6 KiB | 45.0 ms | 43.9 ms | 0 |
| Steady 15 s | 100 | 64 | 2 | 29.83/s | 154.8 KiB/s | 5.3 KiB | 51.5 ms | 50.2 ms | 0 |
| Burst join | 100 | 64 | 2 | 29.89/s | 276.2 KiB/s | 9.5 KiB | 50.8 ms | 22.5 ms | 0 |
| JSON room | 50 | 64 | 1 | 29.85/s | 155.3 KiB/s | 5.3 KiB | 46.3 ms | 23.5 ms | 0 |
| Five rooms | 50 | 10 | 5 | 29.85/s | 56.6 KiB/s | 1.9 KiB | 46.5 ms | 22.8 ms | 0 |
| 200-client swarm | 200 | 50 | 4 | 29.83/s | 168.5 KiB/s | 5.8 KiB | 79.7 ms | 48.1 ms | 0 |

All clients joined, received snapshots, and disconnected cleanly. No scenario reported a protocol or WebSocket error. The largest server tick was 2.30 ms and the largest tick lateness was 0.20 ms. The post-run outbound queue gauge was at most 1 message and `cellgame_snapshots_dropped_total` stayed at 0.

## Soak

The 30-minute soak ran 50 clients in one JSON room with 25 ms base input latency and 15 ms jitter. Clients joined once and moved continuously for the full 1,800 seconds.

| Metric | Result |
| --- | --- |
| Join success | 50/50, no disconnects or protocol errors |
| Snapshot rate | 29.80/s per client |
| Snapshot bandwidth | 75.5 KiB/s per client |
| RSS during run | 24.8-26.5 MiB, peak 27.1 MiB |
| RSS after clients left | 12.5 MiB |
| Outbound queue peak | 1 message |
| Tick duration max | 2.23 ms |
| Tick lateness max | 1.11 ms |
| Snapshots dropped | 0 |

RSS was effectively flat after the first minute and returned to the idle baseline after clients left, so the soak found no monotonic memory growth or unbounded queue. Raw 10-second samples are in [phase6-soak.json](phase6-soak.json).

## Analysis

- The 50-player JSON room used about 5.3 KiB per snapshot and 155 KiB/s per client, inside the revised 10 KiB / 300 KiB/s local budget.
- A 64-player room reached 9.5 KiB and 276 KiB/s per client in the burst scenario. That is close to the snapshot budget and reinforces the 50-player JSON cap.
- Four rooms and 200 clients ran concurrently without server failure or unbounded queue growth.
- The 30-minute soak kept one 50-client room stable: RSS plateaued around 25-26 MiB, the outbound queue peak stayed at one message, tick lateness stayed near 1 ms, and no snapshots were dropped.
- Five rooms ran concurrently and each retained its own 10-client population.
- Join p95 rose from roughly 46 ms at 50 clients to roughly 80 ms at 200 clients. This is acceptable for the local matrix but should be rechecked when server and clients run on separate hosts.
- The swarm intentionally pings every two seconds. The documented limit is one ping per second, and a two-second cadence keeps scheduler wobble from putting two pings into one fixed rate window.
- The post-run outbound queue gauge now returns to zero when a connection writer is aborted by draining the remaining queued entries in the writer's queue guard.

## Fixes

- Serialized quick-join room selection and creation. Without this, a simultaneous burst could race past the room lookup and create one room per client, hitting `max_rooms` and failing joins. The join lock preserves capacity enforcement while keeping room creation bounded.
- Added latency-aware bot brains, bot difficulty presets, and lobby difficulty plumbing as part of Phase 6.
- Added a headless swarm with smoke, ramp, steady, burst, and multi-room scenarios; movement patterns; optional input latency and jitter; client-side join/snapshot/RTT/error metrics; and optional server metric collection.

## Limits and Mitigation

- Keep JSON rooms at or below 50 players.
- Keep the per-client snapshot budget at or below about 10 KiB and 300 KiB/s.
- Move to the binary codec before raising the cap toward 100 players or shrinking the keyframe interval.
- Keep outbound queues bounded and drop stale snapshots; slow clients must recover through a keyframe.
- Run the matrix on the Compose stack with separate server and client hosts before treating these numbers as deployment capacity.
- Browser bot mode remains optional and was deferred; server-side bots and headless swarm clients already exercise the same input path.

The 30-minute soak samples process RSS, queue depth, tick lateness, and snapshot drops every 10 seconds. See [phase6-soak.json](phase6-soak.json) for the raw samples.
