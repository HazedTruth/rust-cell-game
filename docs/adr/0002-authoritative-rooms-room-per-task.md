# ADR 0002: Authoritative Rooms with Room-per-Task Workers

- Status: Accepted
- Date: 2026-11-15

## Context

The server must run multiple independent game rooms, support human and bot players, and remain stable under load. The simulation is CPU-bound and must not be blocked by network I/O. Options included a single-threaded server, process-per-room, room-per-thread, and parallel ECS inside each room.

## Decision

The server is authoritative. Tokio handles WebSocket I/O and scheduling. A fixed pool of OS worker threads owns rooms. Each room is ticked by exactly one worker at a time, and rooms run in parallel across workers. Simulation within a room is single-threaded for the MVP.

## Consequences

Positive:

- Room state needs no locks during a tick.
- Network I/O cannot stall simulation.
- Rooms scale across cores with a simple ownership model.
- Determinism is easier per room.
- Process-per-room overhead is avoided.

Negative:

- A busy room can delay other rooms on the same worker.
- Intra-room scaling is limited to one core.
- Moving rooms between workers later requires care.

Mitigations:

- Measure tick lateness and queue depth per room.
- Cap rooms per worker based on measured load.
- Defer intra-room parallelism until data shows it is necessary.
- Keep the simulation free of async and shared global state.
