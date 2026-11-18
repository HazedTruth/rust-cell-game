# Security Checklist

The cell MVP is anonymous and unauthenticated by design. Deploy it on a trusted or disposable basis until accounts and persistence are added.

## Network

- [x] Terminate TLS at a reverse proxy before exposing `/ws` publicly.
- [x] Serve the client and WebSocket endpoint from the same origin where possible.
- [x] Forward `Upgrade`, `Connection`, and `X-Forwarded-For` headers through the proxy.
- [x] Set long proxy read/send timeouts for `/ws`; leave normal timeouts on static routes.
- [ ] Restrict Grafana and Prometheus to a private network or authenticated proxy in production.
- [ ] Change the default Grafana `admin` password before exposing port `3001`.

## Input Validation

- [x] Reject protocol and content version mismatches during the handshake.
- [x] Reject unsupported codec IDs.
- [x] Validate display names and color values.
- [x] Validate lobby names, invite codes, capacities, visibility, and human-only flags.
- [x] Validate reconnect tokens and room IDs.
- [x] Reject stale input sequence numbers.
- [x] Cap WebSocket frame and message size (`max_client_message_bytes`).
- [x] Bound per-connection outbound queues and per-room inbound queues.

## Abuse and Resource Limits

- [x] Per-connection input rate limit.
- [x] Per-connection total client message rate limit.
- [x] Per-connection ping rate limit.
- [x] Per-connection lobby request/list/join rate limits.
- [x] Global per-process WebSocket connection cap (`CELLGAME_MAX_CONNECTIONS`).
- [x] Per-process room cap (`CELLGAME_MAX_ROOMS`).
- [x] Gateway per-backend connection cap (`CELLGAME_BACKEND_MAX_CONNECTIONS`).
- [x] Idle room and lobby timeouts.
- [x] Outbound backpressure drops slow-client snapshots instead of blocking room ticks.

## Session Safety

- [x] Reconnect tokens expire after `CELLGAME_RECONNECT_TOKEN_TTL`.
- [x] Reconnect tokens are per player/room and cannot join arbitrary rooms.
- [x] Disconnect grace expires and transfers control to a bot.
- [x] Reconnect success and takeover events are counted in metrics.
- [ ] Replace anonymous identities with authenticated sessions if persistence is introduced.

## Logging and Secrets

- [x] Logs do not include reconnect tokens.
- [x] No credentials are required by the game server.
- [ ] Move Grafana/admin and any future API credentials to a secret manager.
- [ ] Restrict access to Prometheus metric endpoints if deployment topology is sensitive.

## Dependency and Build Hygiene

- [x] Workspace forbids unsafe code through Clippy configuration.
- [x] CI runs `cargo fmt`, `cargo clippy -D warnings`, `cargo test`, and the WASM build.
- [ ] Run `cargo audit` in CI and update dependencies on a schedule.

## Operational Review

Before exposing a host:

1. Confirm TLS and same-origin WebSocket behavior from a browser.
2. Confirm connection and room caps match the host size.
3. Confirm rate limits are not tighter than normal client behavior.
4. Confirm `/metrics` and `/ready` are reachable only by operators.
5. Run the swarm smoke and steady scenarios through the public gateway.
6. Exercise graceful shutdown and browser reconnect.
