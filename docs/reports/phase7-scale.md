# Phase 7 Scale Report

Generated with release binaries on a 13th Gen Intel i9-13900K (32 logical CPUs, 15 GiB RAM), Linux 6.6 WSL2, rustc 1.100.0. All clients connected through the Phase 7 WebSocket gateway to one authoritative backend process. The gateway forwards frames without decoding protocol messages.

| Scenario | Clients | Rooms | Snapshot fps | Outbound KiB/s | Avg snapshot | RTT p95 | Errors |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `gateway_50` | 50 | 1 | 29.94 | 282.2 | 9.7 KiB | 45.8 ms | 0 |
| `gateway_200` | 200 | 4 | 29.98 | 281.0 | 9.6 KiB | 50.1 ms | 0 |
| `gateway_multi_5x10` | 50 | 5 | 30.03 | 58.5 | 2.0 KiB | 44.1 ms | 0 |

All clients joined, no disconnects occurred, and no protocol errors were reported. The 200-client run produced four 50-player rooms; the multi-room run produced five 10-player rooms. Compared with the direct-connect Phase 6 matrix, the gateway adds no measurable snapshot-rate loss; RTT remains below the 60 ms target on localhost.

The gateway's round-robin/sticky routing was also checked with two backend processes: six clients were distributed 3/3, and `GET /ready` reported the active count for each backend. Raw samples are in [phase7-scale.json](phase7-scale.json).

Compose-level load execution was not run because Docker is unavailable in the development environment. The equivalent local process topology (backend + gateway) was measured instead.
