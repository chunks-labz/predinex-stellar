# Contract Event Schema Versioning

This document defines how Predinex contract events are versioned so indexers and clients can decode payloads safely.

## Current version

- **Schema version:** `v1`
- **Contract constant:** `EVENT_SCHEMA_VERSION = "v1"` (`contracts/predinex/src/lib.rs`)
- **Topic layout (versioned events):**

  ```
  (Symbol(event_name), Symbol("v1"), ...identifiers)
  ```

  - Topic 0: event name (e.g. `create_pool`, `place_bet`)
  - Topic 1: schema version marker (`v1`)
  - Topic 2+: identifiers such as `pool_id`, `user`, or other context

Consumers should filter/pin by the version marker when subscribing (example: `[["create_pool", "v1"]]`) and reject unknown versions rather than guessing a payload shape.

## Compatibility rules

When changing events, follow these rules:

1. **Backward-compatible payload extension** (additive/optional fields, no topic meaning change): keep the same version marker (`v1`).
2. **Breaking change** (topic layout change, renamed/removed/retyped fields, semantic change): bump the marker (e.g. `v2`) and document the new schema.
3. **Single version per event per release:** do not emit two schema versions for the same event in the same release.
4. **Document deviations:** if a payload changes without a version bump for compatibility reasons, document the legacy/new shapes and the reason.

## Consumer guidance

- Treat the version marker as authoritative for decoding.
- Handle unknown versions explicitly (ignore, queue for review, or fail closed) instead of silently mis-decoding.
- For historical events, support legacy payload shapes when documented (history is immutable on-chain).

## Known documented deviation

- `pool_unfrozen` keeps the `v1` topic marker but its data payload was widened from a bare `Address` to `PoolUnfrozenEvent { actor, trigger, had_cooling_deadline }`. Consumers must accept both the legacy bare-`Address` payload and the struct payload. See `web/docs/CONTRACT_EVENTS.md` for details.

## References

- Canonical per-event schema: [`web/docs/CONTRACT_EVENTS.md`](../web/docs/CONTRACT_EVENTS.md)
- Contract API event notes: [`docs/CONTRACT_API.md`](./CONTRACT_API.md)
- Contract implementation / version constant: `contracts/predinex/src/lib.rs` (`EVENT_SCHEMA_VERSION`)
