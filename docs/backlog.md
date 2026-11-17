# Backlog

Small follow-ups that are not phase blockers.

## Server observability

- [ ] Persist server logs to a file by default in development. The server
      currently logs to the terminal only, so a `tracing` appender or a small
      launch script is needed for post-session review.
- [ ] Takeover, grace, reconnect, and lobby transitions use `debug` logging and
      are hidden by the default `RUST_LOG=server=info`. Consider an opt-in
      development filter such as `RUST_LOG=server=debug`.
