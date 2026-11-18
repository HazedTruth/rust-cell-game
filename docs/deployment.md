# Deployment and Operations

## Single Host with Docker Compose

The Compose stack contains:

- `server`: authoritative room process.
- `gateway`: public WebSocket entry point and backend process registry.
- `client`: static WASM client served by nginx; `/ws`, `/health`, and `/ready` are reverse-proxied to the gateway.
- `prometheus`: scrapes server metrics every 5 seconds.
- `grafana`: provisions the Prometheus datasource and the **Cell Game** dashboard.
- `swarm`: optional load client, enabled with the `load` profile.

Start the stack:

```bash
docker compose up --build
```

Open:

- Game: <http://localhost:8080>
- Prometheus: <http://localhost:9090>
- Grafana: <http://localhost:3001> (`admin` / `admin`)

The browser client uses the same origin for `/ws`, so no `?server=` query parameter is needed. Change the Grafana password in `compose.yaml` before exposing the stack beyond localhost.

Stop with `docker compose down`. Add `-v` to discard Prometheus and Grafana volumes.

## Local Development Without Docker

```bash
cargo run -p server
cargo xtask wasm-build
python3 -m http.server 8000 -d dist
```

Visit <http://localhost:8000/?server=ws://localhost:3000/ws>. The static server on port 8000 is special-cased to pair with the dev game server on port 3000; other ports use a same-origin `/ws` proxy.

## Multi-Process Mode

Run two authoritative backends behind the gateway:

```bash
docker compose -f compose.yaml -f compose.multi.yaml up --build
```

The overlay adds `backend-b` and sets:

```text
CELLGAME_BACKENDS=ws://server:3000/ws,ws://backend-b:3000/ws
```

The gateway:

- Registers backend processes from `CELLGAME_BACKENDS`.
- Reports active connection counts at `GET /ready`.
- Routes by round robin for clients without `X-Forwarded-For`.
- Routes by a stable hash of `X-Forwarded-For`/`X-Real-Ip` when present, so a browser reconnect normally returns to the process that owns its reconnect token.
- Falls back to another process when the selected process is full.

Quick join and room ownership are local to each backend process. Lobby browser listings are therefore per-process; this is a single-host scale-out layer, not a global matchmaking service. Reconnects that cannot return to the owning process are rejected and the client returns to the menu.

Tune the gateway with:

| Variable | Default | Purpose |
| --- | --- | --- |
| `CELLGAME_GATEWAY_BIND` | `0.0.0.0:3000` | Gateway listen address |
| `CELLGAME_BACKENDS` | required | Comma-separated backend WebSocket URLs |
| `CELLGAME_BACKEND_MAX_CONNECTIONS` | unset | Per-process connection cap used by the registry |

## Reverse Proxy and TLS

`deploy/nginx.conf` terminates plain HTTP in the Compose development stack and proxies WebSocket upgrades. For production TLS:

1. Put a TLS-terminating proxy in front of the gateway or nginx service.
2. Forward `Upgrade` and `Connection` headers for `/ws`.
3. Forward `X-Forwarded-For` so reconnect routing stays sticky.
4. Set a long read timeout (at least one hour) for `/ws`.
5. Redirect HTTP to HTTPS and serve the client from the same origin.

The client derives `ws://` or `wss://` from `window.location.protocol`, so same-origin hosting works without configuration changes.

## Health, Readiness, and Metrics

| Endpoint | Purpose |
| --- | --- |
| `GET /health` | Liveness and protocol/content versions |
| `GET /ready` | Readiness plus active connections/rooms and configured caps |
| `GET /metrics` | Prometheus metrics |

Useful metrics:

- `cellgame_active_connections`, `cellgame_active_rooms`, `cellgame_active_bots`
- `cellgame_ticks_total`, `cellgame_tick_nanoseconds_bucket`
- `cellgame_snapshots_total`, `cellgame_snapshots_dropped_total`
- `cellgame_outbound_bytes_total`, `cellgame_outbound_queue_depth`
- `cellgame_reconnect_total`, `cellgame_takeover_total`
- Lobby counters and tick lateness counters

The Grafana dashboard is provisioned from `deploy/grafana/dashboards/cellgame.json`.

## Graceful Shutdown

`Ctrl-C` stops accepting HTTP connections and broadcasts a close frame with code `1001` to connected clients. Clients with a valid reconnect token automatically retry and rejoin when a backend is available again. Rooms are notified through the normal player-disconnect path, so slots enter the configured grace period and then become bot-controlled.

In Compose, use `docker compose stop server gateway` to exercise shutdown, or `docker compose down` for immediate teardown.

## Load Testing

Against a local server or gateway:

```bash
cargo run --release -p swarm -- steady --clients 100 --duration-seconds 15 \
  --server ws://127.0.0.1:3000/ws
cargo run --release -p swarm -- multi-room --clients 50 --expected-rooms 5 \
  --server ws://127.0.0.1:3000/ws
```

Inside Compose:

```bash
docker compose --profile load run --rm swarm
```

Reports can be written with `CELLGAME_REPORT=/path/report.json`.

## Browser Tests

```bash
cargo build -p server
cargo xtask wasm-build
cd scripts
npm install
npm run smoke
npm run reconnect
```

The reconnect test kills and restarts the gateway while the browser is in a room, then verifies the client returns to `Playing` with a populated world.

## Operational Limits

- `CELLGAME_MAX_ROOMS` bounds authoritative rooms per backend.
- `CELLGAME_MAX_CONNECTIONS` bounds WebSocket connections per backend.
- `CELLGAME_BOT_FILL_TARGET` controls public-room bot population.
- Rate limits cover inputs, pings, lobby lists, and lobby requests.
- Client messages and WebSocket frames are capped by `max_client_message_bytes`.

See [security.md](security.md) before exposing the service publicly.
