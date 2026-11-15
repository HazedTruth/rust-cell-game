# ADR 0003: JSON MVP Behind a Codec Trait

- Status: Accepted
- Date: 2026-11-15

## Context

The MVP needs a protocol quickly, and JSON is easy to inspect and debug. The future GunLvlUp game type and larger rooms will require a compact binary protocol. Committing message semantics or transport code to JSON could force a rewrite.

## Decision

Use JSON over WebSocket text frames for the MVP. Define all messages independently of the serialization format and isolate encoding/decoding behind `Codec` traits. The handshake includes protocol version and codec ID. A binary codec can be added later without changing simulation or message semantics.

## Consequences

Positive:

- Fast to implement and easy to debug.
- Messages can be inspected in browser developer tools.
- The binary migration path is explicit and testable.
- JSON can remain a debug codec after binary exists.

Negative:

- Bandwidth and encode CPU limit room size.
- JSON cannot hit the post-binary targets.
- Some serde behavior must be constrained to remain binary-friendly.

Mitigations:

- Keep messages format-agnostic and golden-tested.
- Measure JSON limits early.
- Switch to binary when bandwidth or tick budgets demand it, or before GunLvlUp.
- Optionally support both codecs during migration.
