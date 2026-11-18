# Phase 7: Scale and Polish

- Status: In progress (core stack complete; Docker-executed load matrix and optional codecs pending)
- Depends on: Phase 6
- Unblocks: Phase 8

## Goal

Make the cell game deployable and stable beyond a single local process, and switch to binary if measurements require it.

## Scope

- Multi-process room registry and routing.
- Reverse proxy and TLS options.
- Docker Compose stack.
- Prometheus/Grafana or equivalent metrics.
- Reconnect UX.
- Rate limits and security hardening.
- Optional AOI and binary codec if needed.
- Gameplay and UI polish.
- Deployment and operations documentation.

## Out of Scope

- Kubernetes.
- Multi-region.
- Accounts and persistence.
- GunLvlUp implementation.

## Deliverables

- Room registry abstraction with an in-process default and a multi-process option.
- Compose stack for server, client static files, swarm, and metrics.
- Health and metrics endpoints.
- Deployment guide for a single host.
- Reconnect flow in the client.
- Security checklist.
- Optional binary codec behind the existing trait.
- Performance report after scaling changes.

## Tasks

- [x] Implement a room registry interface:
  - backend process registration and capacity reporting in `crates/server/src/registry.rs`
  - local room lookup/ownership remains in `RoomManager`
  - global room lookup is intentionally deferred for this single-host scale-out layer
- [x] Implement a single-host multi-process mode:
  - `docker compose -f compose.yaml -f compose.multi.yaml` runs two backends
  - room ownership is local to each backend process
  - the gateway routes with round robin or sticky client-address hashing
- [x] Implement nginx reverse proxy configuration for static files, `/ws`, `/health`, and `/ready`
  - TLS termination is documented in `docs/deployment.md` because certificates are environment-specific
- [x] Build the Compose stack:
  - server, gateway, client static, swarm profile, Prometheus, and Grafana
- [x] Add `/health` and `/ready` endpoints to servers and the gateway.
- [x] Add Prometheus export and a provisioned Grafana dashboard.
- [x] Implement client reconnect UX: detect disconnect, retry with token, return to game or menu.
- [x] Implement server rate limits and connection caps, with an integration test.
- [x] Review message size caps and input validation; see `docs/security.md`.
- [x] Implement graceful shutdown: stop accepting connections, notify clients with close code 1001, and route disconnect through normal room cleanup.
- [ ] Implement optional AOI:
  - viewport-based entity filtering
  - food chunk initialization
  - bandwidth comparison
- [ ] Implement optional binary codec:
  - postcard or equivalent
  - handshake negotiation
  - golden and load tests
  - default switch only with measurements
- [ ] Polish gameplay:
  - tuning pass
  - leaderboard
  - death/kill feedback
  - connection indicators
- [ ] Polish UI:
  - lobby empty/error states
  - loading states
  - responsive layout basics
- [x] Write `docs/deployment.md` and `docs/security.md`.
- [ ] Run the full load matrix on the Compose stack (blocked locally: Docker is unavailable). The backend+gateway topology was measured in `docs/reports/phase7-scale.md`.
- [x] Produce `docs/reports/phase7-scale.md` and `docs/reports/phase7-scale.json`.

## Acceptance Criteria

- `docker compose up` starts the documented stack and a player can join and play.
- Multiple server processes can host rooms and be discovered by the matchmaker.
- Health and metrics endpoints work.
- Reconnect during grace works from the browser.
- Rate limits and message caps are enforced and tested.
- Graceful shutdown closes rooms and connections cleanly.
- Binary codec, if implemented, passes the same protocol tests as JSON and shows measured improvement.
- AOI, if implemented, is validated against the bandwidth target.
- Deployment and operations steps are documented and reproducible.

## Testing

- Compose smoke test.
- Multi-process matchmaking test.
- Reconnect end-to-end test.
- Security and limit tests.
- Full load matrix.
- Binary codec golden and load comparison.
- Graceful shutdown test.

## Risks

- Multi-process routing adds failure modes and debugging complexity.
- TLS/proxy configuration can break WebSocket upgrades.
- Binary codec can introduce subtle serialization differences.
- AOI can cause entity pop-in or missing-state bugs.
- Operational scope can expand indefinitely; keep deployment single-host for this phase.

## Deferred

- Area-of-interest filtering and the binary codec remain optional: the measured JSON snapshot rate and bandwidth still meet the cell-game budgets.
- Global room lookup, accounts, and multi-region routing are outside this single-host phase.
- Compose execution requires a Docker-capable host; local backend+gateway measurements are recorded instead.

## References

- [Architecture](../architecture.md)
- [Protocol](../protocol.md)
- [Performance](../performance.md)
- [Testing](../testing.md)
