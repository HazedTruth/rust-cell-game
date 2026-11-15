# Phase 7: Scale and Polish

- Status: Not started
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

- [ ] Implement a room registry interface:
  - register process and rooms
  - capacity reporting
  - room lookup for quick join
- [ ] Implement a single-host multi-process mode:
  - process ID
  - room ownership
  - client routing or redirect
- [ ] Implement a reverse proxy configuration:
  - WebSocket upgrade
  - TLS termination
  - static client serving
- [ ] Build the Compose stack:
  - server
  - client static
  - swarm
  - Prometheus
  - Grafana or equivalent
- [ ] Add health and readiness endpoints.
- [ ] Add metrics export and dashboards.
- [ ] Implement client reconnect UX:
  - detect disconnect
  - retry with token
  - return to game or menu
- [ ] Implement server rate limits and connection caps.
- [ ] Implement message size caps and validation audit.
- [ ] Implement graceful shutdown:
  - stop accepting rooms
  - notify clients
  - close connections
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
- [ ] Write the deployment guide and security checklist.
- [ ] Run the full load matrix on the Compose stack.
- [ ] Produce a final cell performance report.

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

## References

- [Architecture](../architecture.md)
- [Protocol](../protocol.md)
- [Performance](../performance.md)
- [Testing](../testing.md)
