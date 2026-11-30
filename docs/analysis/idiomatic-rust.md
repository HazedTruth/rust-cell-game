# Architecture Analysis: Idiomatic Rust

## Concurrency model

- Tokio owns I/O; simulation runs on dedicated OS worker threads (`crates/server/src/pool.rs`).
- Rooms are owned by one worker at a time; no locks during a tick, matching ADR 0002.
- `Arc<...>` is used for shared immutable config/metrics/manager state; mutable room state stays worker-local. This is idiomatic.

## Crate boundaries

- `cell` has no async/network/rendering deps, as required by architecture doc.
- `protocol` is serialization-only and defines a `Codec` trait; message enums are format-agnostic.
- Dependency direction matches documented graph (`protocol <- cell <- bot`, server/client/swarm depend on them).

## Error handling

- Domain errors (`ConfigError`, `CodecError`, `RespawnError`) are enums with `Display`/`Error`, idiomatic.
- Server uses `io::Result` at boundaries and `tracing` for diagnostics.
- Validation is centralized (`ServerConfig::validate`) before bind.

## Determinism

- Simulation uses seeded RNG and integer tick counter; no wall-clock in sim step.
- `TICK_INTERVAL_MS = 1000 / 30 = 33` (integer division) is slightly off 33.333ms; scheduling should use tick index/deadline math, not this constant, to avoid drift.

## Notable non-idiomatic / risks

- `CodecId::Postcard` exists but no binary codec implementation; handshake negotiation must not advertise it as usable.
- `FrameKind` is not serialized/derived; ensure codec frame kind is consistently mapped at transport layer.
- Workspace forbids `unsafe_code`, good.
- `todo!`/`unimplemented!` are lint-warned; acceptable for MVP stubs but should be tracked.

## Verification

- `cargo clippy --workspace` and `cargo test --workspace` should gate changes; rustfmt config present.
