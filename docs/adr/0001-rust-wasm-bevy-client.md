# ADR 0001: Rust + WASM Client with Bevy

- Status: Accepted
- Date: 2026-11-15

## Context

The project exists to develop Rust skills. The game needs a browser client, 2D rendering, input handling, UI, and networking. Candidate approaches included a TypeScript client, plain Canvas 2D, and a Rust/WASM client with a game engine.

## Decision

Use a Rust client compiled to WebAssembly, built with Bevy 2D and the wgpu backend. Maintain a native build of the same client for faster development and testing.

## Consequences

Positive:

- Maximizes Rust learning across the full stack.
- Shares the `cell` simulation step between server and client prediction.
- One language and toolchain for client and server.
- Bevy provides ECS, rendering, input, and app state structure.

Negative:

- WASM build size and startup need tracking.
- Bevy compile times and WASM debugging are slower than a TypeScript client.
- Browser and native behavior can diverge.

Mitigations:

- Validate the WASM pipeline in Phase 0 and Phase 3.
- Use native builds for most iteration.
- Keep client logic testable outside Bevy where practical.
- Track WASM size and startup as performance metrics.
