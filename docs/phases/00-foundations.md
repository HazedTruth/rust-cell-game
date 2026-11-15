# Phase 0: Foundations

- Status: Not started
- Depends on: nothing
- Unblocks: all later phases

## Goal

Create a reliable Rust workspace, development environment, and CI baseline so game work can proceed without tooling churn.

## Scope

- Add the Rust toolchain and WASM build tools to the devcontainer.
- Convert the repository into a Cargo workspace with crate skeletons.
- Establish formatting, linting, and test standards.
- Set up CI.
- Create the codec trait and JSON codec skeleton.
- Create the benchmark and load-test harness skeleton.
- Write initial architecture decision records.
- Add a Docker Compose stub.

## Out of Scope

- Game simulation.
- Networking.
- Client rendering.
- Bot logic.
- Deployment.

## Deliverables

- Working Rust toolchain in the devcontainer, including the WASM target.
- Cargo workspace with empty or minimal crates.
- CI pipeline that builds and tests native and WASM targets.
- `protocol` crate with `Codec` traits and JSON skeleton.
- Benchmark harness skeleton.
- Compose file stub.
- ADRs in `docs/adr`.
- Updated `README`/developer commands if needed.

## Tasks

- [ ] Add Rust to the devcontainer:
  - rustup with a pinned stable toolchain.
  - `rustfmt`, `clippy`, `rust-src` if needed.
  - `wasm32-unknown-unknown` target.
  - `wasm-bindgen-cli` and a WASM bundler such as `trunk` or an equivalent.
  - `binaryen` if required by the WASM toolchain.
  - A native linker/build dependency set sufficient for Bevy.
  - Optional: `cargo-binstall`, `cargo-nextest`, `cargo-deny`, `cargo-flamegraph`.
- [ ] Verify `cargo`, `rustc`, and the WASM target work inside the container.
- [ ] Convert the root `Cargo.toml` to a workspace.
- [ ] Create crates:
  - `crates/protocol`
  - `crates/cell`
  - `crates/bot`
  - `crates/server`
  - `crates/client`
  - `crates/swarm`
  - `xtask`
- [ ] Add workspace-level lint and dependency configuration.
- [ ] Add `rustfmt.toml` and clippy settings.
- [ ] Add CI that runs:
  - `cargo fmt --all --check`
  - `cargo clippy --workspace --all-targets --all-features -- -D warnings`
  - `cargo test --workspace`
  - `cargo build -p client --target wasm32-unknown-unknown`
- [ ] Add caching for Cargo and WASM tooling in CI.
- [ ] Add a minimal WASM build path and serve a hello-world client.
- [ ] Create `protocol::Codec` traits and a `JsonCodec` skeleton with a round-trip test.
- [ ] Establish message envelope conventions, even if messages are placeholders.
- [ ] Add `divan` or `criterion` and a placeholder benchmark.
- [ ] Add a placeholder swarm binary and scenario argument parsing.
- [ ] Add a Docker Compose stub with server, client, and swarm service placeholders.
- [ ] Write ADRs 0001-0005.
- [ ] Document local commands in the repository.

## Acceptance Criteria

- `cargo fmt`, `clippy`, and `cargo test` pass on a clean checkout.
- The client builds for `wasm32-unknown-unknown` and starts in a browser.
- A JSON codec round-trip test passes.
- CI is green on the initial workspace.
- A developer can run the native and WASM client without manual toolchain setup.
- The devcontainer no longer relies on Rust being absent.

## Testing

- CI validates native and WASM builds.
- A placeholder benchmark runs.
- A placeholder game client loads in the browser.
- Codec traits compile and have at least one unit test.

## Risks

- Bevy WASM tooling may require additional system dependencies.
- CI times may grow quickly; caching is required early.
- Crate boundaries may need adjustment after Phase 1; keep skeletons minimal.

## References

- [Architecture](../architecture.md)
- [Protocol](../protocol.md)
- [Testing](../testing.md)
