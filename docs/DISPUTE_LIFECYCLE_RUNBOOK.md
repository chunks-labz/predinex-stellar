# Dispute Lifecycle & Operator Runbook

Use this when a market is reported as `Disputed`, a resolution is challenged, or a pool appears stuck in dispute beyond the SLA.

## Scope

This covers the end-to-end dispute flow across:

- **Contract** (`contracts/predinex/src/lib.rs`): source of truth for dispute state, events, and admin actions.
- **Backend API** (`api/src/services/dispute-store.ts`): in-memory dispute-event ingestion/summary model and shape tests (`api/tests/dispute-ingestion.test.ts`). **Current gap:** the store is not yet wired to an on-chain indexer or API route; there is no persisted dispute table in `db/migrations/`.
- **Frontend** (`web/`): market detail/cards show disputed state and dispute history timeline from Soroban RPC events.
- **Bot/Ops** (`bot/src/dispute-sla-monitor.ts`): scheduled disputed-pool SLA check and alert payload.

## States and transitions (contract)

Relevant `PoolStatus` values:

- `Open` — normal betting.
- `ResolutionPending(outcome)` — settled with a non-zero dispute window; not final yet.
- `Settled(outcome)` — final resolution (zero window, or finalized after window).
- `Disputed` — dispute/challenge accepted; claims and normal resolution blocked.
- `Frozen` — emergency freeze (separate from dispute).

Transitions:

1. `settle_pool` (admin/authorized settler)
   - dispute window `0` -> `Open/expired -> Settled(outcome)` (`market_lifecycle` action `settled`).
   - dispute window `> 0` -> `... -> ResolutionPending(outcome)`; stores `PoolResolutionDeadline` (`market_lifecycle` action `resolution_pending`).
2. `dispute_pool` (freeze admin only)
   - allowed from `Settled` or `ResolutionPending` and only before dispute-window expiry.
   - stores pre-dispute status (`PoolPreDisputeStatus`) and disputed outcome (`PoolDisputedOutcome`).
   - if challenging `ResolutionPending`, appends a `Challenge` to `PoolChallenges` and emits `resolution_challenged`.
   - sets status to `Disputed`, emits `pool_disputed` and `market_lifecycle` action `disputed`.
3. `unfreeze_pool` (freeze admin only)
   - from `Disputed` restores `PoolPreDisputeStatus` (or `Open` fallback) and clears cooling deadline.
   - emits `pool_unfrozen` and `market_lifecycle` action `unfrozen`.
4. `finalize_resolution` / auto-finalize on claim
   - from `ResolutionPending` only, after deadline.
   - transitions to `Settled(outcome)` and emits `resolution_finalized` + lifecycle `resolution_finalized`.

Invalid/rejected dispute attempts (no dispute transition/event):

- non-freeze-admin caller -> `Unauthorized`.
- pool missing -> `PoolNotFound`.
- pool not `Settled`/`ResolutionPending` (e.g. `Open`) -> `PoolMustBeSettledToDispute`.
- frozen pool -> `PoolIsFrozen`.
- already disputed -> `PoolIsDisputed`.
- dispute window expired -> `DisputeWindowExpired`.

## Contract events and payloads

| Event topic | When | Key payload/notes |
|---|---|---|
| `dispute_window_set (v1)` | `set_dispute_window` | data: `window_secs` (`u64`). |
| `resolution_challenged (v1)` | `dispute_pool` on `ResolutionPending` | data: `ResolutionChallengedEvent { pool_id, challenger, disputed_outcome, timestamp }`. |
| `pool_disputed (v1)` | successful `dispute_pool` | data: `(caller, disputed_outcome)`; topic includes `pool_id`. |
| `market_lifecycle (v1)` | state transitions | action includes `resolution_pending`, `disputed`, `resolution_finalized`, `unfrozen`, etc. |
| `resolution_finalized (v1)` | finalize resolution | data includes `pool_id`, `winning_outcome`, `finalizer`, `auto`. |
| `pool_unfrozen (v1)` | `unfreeze_pool` | indicates admin unfreeze / auto-thaw context. |

Code: `contracts/predinex/src/lib.rs` (`emit_pool_disputed`, `emit_resolution_challenged`, `emit_resolution_finalized`, `dispute_pool`, `unfreeze_pool`, `set_dispute_window`, `settle_pool`/`finalize_resolution_internal`).

## Backend fields / API shape

`api/src/services/dispute-store.ts` (intended ingestion contract):

- `DisputeEvent`: `eventId`, `poolId`, `status` (`disputed|resolved`), `actor`, `disputedAt`, `resolvedAt?`.
- `PoolDisputeSummary`: `disputeStatus`, `disputeOpenedAt`, `disputeResolvedAt`, `disputeHistory[]`.
- Ingestion is idempotent by `eventId`.

Current operational reality:

- No DB migration/table for disputes (`db/migrations/` has only initial probe).
- `DisputeStore` is not wired into API routes/indexer yet.
- Existing indexer handles `place_bet` position events only (`api/src/services/position-indexer.ts`).

## Frontend behavior

- Market detail (`web/app/markets/[id]/page.tsx`):
  - shows `Disputed` status badge.
  - shows a disputed-state alert banner with last dispute update time (from timeline).
  - blocks betting UI and explains that claims/resolution actions are paused.
  - renders `DisputeHistoryTimeline` (`web/app/components/DisputeHistoryTimeline.tsx`).
- Market cards (`web/components/MarketCard.tsx`): show disputed badge/banner.
- Claim card (`web/components/SettlementClaimCard.tsx`): hides claim action and shows explicit unavailable message while disputed.
- Dispute history source (`web/app/lib/dispute-history.ts` + `useDisputeHistory`): reads Soroban RPC `getEvents`, decodes `pool_disputed`/`pool_frozen`/`pool_unfrozen`, and builds a chronological timeline.

## SLA alert for stuck disputes (bot)

The bot runs a scheduled dispute SLA check during its poll cycle (`bot/src/poller.ts`) using `bot/src/dispute-sla-monitor.ts`.

- Config:
  - `DISPUTE_SLA_ENABLED` (default `true`)
  - `DISPUTE_SLA_SECONDS` (default `86400`)
- Behavior:
  - scans pools and selects `Disputed` pools.
  - fetches last dispute event timestamp from Soroban RPC events.
  - emits `disputed_pool_sla_breach` (structured error log) when age > SLA.
- Alert payload fields:
  - `alert`, `poolId`, `ageSeconds`, `lastDisputeEventTimestamp` (ISO), `lastDisputeEventUnix`, `thresholdSeconds`, `runbook`.

Example alert log:

```json
{"level":"error","msg":"disputed_pool_sla_breach","alert":"disputed_pool_sla_breach","poolId":42,"ageSeconds":172800,"lastDisputeEventTimestamp":"2026-12-17T10:00:00.000Z","lastDisputeEventUnix":1765965600,"thresholdSeconds":86400,"runbook":"docs/DISPUTE_LIFECYCLE_RUNBOOK.md"}
```

## Operator runbook: investigate a stuck disputed pool

### 1) Confirm on-chain state (source of truth)

```bash
# Pool status / winning outcome / settled fields
stellar contract invoke \
  --id <CONTRACT_ID> --network <NETWORK> \
  -- get_pool --pool_id <POOL_ID>

# Dispute window (seconds)
stellar contract invoke --id <CONTRACT_ID> --network <NETWORK> -- get_dispute_window

# Dispute details
stellar contract invoke --id <CONTRACT_ID> --network <NETWORK> -- get_disputed_outcome --pool_id <POOL_ID>
stellar contract invoke --id <CONTRACT_ID> --network <NETWORK> -- get_pool_challenges --pool_id <POOL_ID>
stellar contract invoke --id <CONTRACT_ID> --network <NETWORK> -- get_resolution_deadline --pool_id <POOL_ID>
```

Expected signals:

- `status` is `Disputed`.
- `get_disputed_outcome` returns the challenged outcome.
- `get_pool_challenges` shows challenger(s) and timestamps (for `ResolutionPending` challenges).

### 2) Confirm timeline/events

Check explorer/Soroban event history for the pool:

- `pool_disputed` / `resolution_challenged` (dispute opened)
- `pool_unfrozen` / lifecycle `unfrozen` (admin action)
- `resolution_finalized` (normal unchallenged finalization; should not appear as a disputed transition)

If bot alert fired, capture the alert payload (`poolId`, `ageSeconds`, `lastDisputeEventTimestamp`).

### 3) Decide action

- **Dispute is valid / investigation ongoing:** keep pool disputed. Communicate status; do not attempt manual claims.
- **Dispute resolved and pool should return to previous state:** freeze admin runs `unfreeze_pool`.
- **Operational safety issue (suspected exploit / bad oracle / systemic risk):** follow `docs/PAUSED_CONTRACT_RUNBOOK.md` and pause/freeze as appropriate.

Unfreeze command (freeze admin only):

```bash
stellar contract invoke \
  --id <CONTRACT_ID> --network <NETWORK> \
  -- unfreeze_pool --caller <FREEZE_ADMIN_ADDRESS> --pool_id <POOL_ID>
```

### 4) Verify resolution

```bash
stellar contract invoke --id <CONTRACT_ID> --network <NETWORK> -- get_pool --pool_id <POOL_ID>
```

Verify:

- status restored to pre-dispute status (often `ResolutionPending` or `Settled` depending on flow).
- no new `pool_disputed` events emitted by the unfreeze action.
- if restored to `ResolutionPending` and window elapsed, finalize/claim path can proceed.

### 5) Close-out

- Record pool id, timestamps, actor, decision, and tx hashes.
- Confirm bot SLA alert clears on next cycle (pool no longer disputed).
- If dispute-store/API wiring is added later, backfill/verify event ingestion idempotency (`eventId`).

## Related docs / code

- `docs/MARKET_LIFECYCLE.md`
- `docs/CLAIM_LIFECYCLE.md`
- `docs/PAUSED_CONTRACT_RUNBOOK.md`
- `docs/STUCK_SETTLEMENT_QUEUE_RUNBOOK.md`
- `contracts/predinex/src/lib.rs`
- `contracts/predinex/src/issue_1865_tests.rs`
- `api/src/services/dispute-store.ts`
- `web/app/lib/dispute-history.ts`
- `web/app/markets/[id]/page.tsx`
- `bot/src/dispute-sla-monitor.ts`
