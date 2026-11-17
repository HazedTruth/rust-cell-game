# Backlog

Small follow-ups that are not phase blockers.

## Server observability

- [ ] `cellgame_outbound_queue_depth` can remain at `1` after all connections
      close. The gauge is incremented when a message enters a connection queue
      and decremented when the writer drains it; if the writer task is aborted
      after the shutdown timeout, a queued close frame can leave the gauge
      permanently above zero. Decrement the gauge when the connection channel
      is dropped or account for the close frame explicitly.
- [ ] Persist server logs to a file by default in development. The server
      currently logs to the terminal only, so a `tracing` appender or a small
      launch script is needed for post-session review.
- [ ] Takeover, grace, reconnect, and lobby transitions use `debug` logging and
      are hidden by the default `RUST_LOG=server=info`. Consider an opt-in
      development filter such as `RUST_LOG=server=debug`.
