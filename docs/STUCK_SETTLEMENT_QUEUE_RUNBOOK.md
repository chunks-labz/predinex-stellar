# Runbook: Stuck Settlement Queue

Use this when expired/closed pools remain unsettled and the settlement queue is
not draining. It expands [Incident Runbook §3](./INCIDENT_RUNBOOK.md#3-settlement-stalled-or-incorrect)
into a step-by-step quarantine-and-drain procedure. This is a SEV-1 if winning
outcomes are wrong or funds are at risk; otherwise SEV-2. The incident commander
owns the timeline; record commands, transaction hashes, and decisions in the
incident channel. All commands below are read-only until the "Safe retry" step.

> **Never submit a second settlement for a pool whose transaction status is
> unknown.** A transaction may have been accepted even if the response was lost.
> Settlement is idempotent on-chain, but blind retries waste fees and can hide a
> wrong-outcome settlement.

Set these once:

```bash
export CONTRACT_ID=C...
export NETWORK=mainnet
export BOT_HEALTH_URL=http://localhost:3000
export POOL_ID=<id>
```

## 1. Detect and size the backlog

- [ ] Confirm the signal: `market_stuck_alert` / `monitor-stuck-markets.sh` output, growing
      settlement lag, or a rising bot `pendingPoolsCount`.
- [ ] Record the first observed time, affected pool IDs, and the latest ledger/indexer height.
- [ ] Snapshot bot telemetry before touching anything:

```bash
curl -fsS "$BOT_HEALTH_URL/healthz"
curl -fsS "$BOT_HEALTH_URL/readyz"
curl -fsS "$BOT_HEALTH_URL/health/metrics"
# { "running": true, "cycleCount": ..., "lastSettlementAt": "...",
#   "pendingPoolsCount": ..., "errorCount": ..., "upstreamTimeouts": { ... } }

# One-shot stuck-market check and continuous watcher
./scripts/monitor-stuck-markets.sh --contract-id "$CONTRACT_ID" --network "$NETWORK" --once
./scripts/monitor-stuck-markets.sh --contract-id "$CONTRACT_ID" --network "$NETWORK"
```

## 2. Triage the cause

Work down this table; do not retry anything until the cause is known.

| Observation | Likely cause | Go to |
| --- | --- | --- |
| `upstreamTimeouts` climbing, RPC 5xx, ledger height not advancing | RPC degraded | [Incident Runbook §4](./INCIDENT_RUNBOOK.md#4-rpc-degraded-or-unavailable) |
| `stale_oracle_feed_alert`, `update_twap` stopped, settlement rejected as stale | Stale oracle/TWAP | [Incident Runbook §8](./INCIDENT_RUNBOOK.md#8-stale-oracle-or-twap) |
| Contract paused (`is_paused` true) | Globally paused | [Paused Contract Runbook](./PAUSED_CONTRACT_RUNBOOK.md) |
| `PoolIsFrozen` (16) on the pool | Targeted freeze/dispute | [Market Lifecycle](./MARKET_LIFECYCLE.md) |
| Bot `running:false`, `lastSettlementAt` not advancing | Bot crashed or auto-settlement disabled | Restart/recover bot, then resume here |
| Pool unsettled, outcome ambiguous or disputed | Wrong-outcome risk | Quarantine (step 3), escalate SEV-1 |
| Pool unsettled, transaction status unknown | Possible accepted-but-unreported tx | Confirm on-chain before any retry |

For each suspicious pool, read authoritative state before acting:

```bash
stellar contract invoke --id "$CONTRACT_ID" --network "$NETWORK" -- get_pool "$POOL_ID"
stellar contract invoke --id "$CONTRACT_ID" --network "$NETWORK" -- is_paused
soroban-rpc-client get_events --contract-id "$CONTRACT_ID" --limit 100
```

Check the winning outcome against the [Oracle Message Format](./ORACLE_MESSAGE_FORMAT.md)
and the state rules in [ADR-0001](./adr/0001-settlement-flow.md). Never substitute
an unverified outcome to unblock the queue.

## 3. Quarantine (stop the queue safely)

1. Set `AUTO_SETTLE_ENABLED=false` (and use `DRY_RUN=true` while diagnosing) in the
   bot environment and restart it. This stops new submissions without changing
   on-chain state.
2. Wait one `POLL_INTERVAL_MS` and confirm no `settle_pools` transaction is still
   pending (the bot polls each transaction for up to
   `TX_POLL_MAX_ATTEMPTS × TX_POLL_INTERVAL_MS`).
3. If outcomes are uncertain, pause the contract per the
   [Paused Contract Runbook](./PAUSED_CONTRACT_RUNBOOK.md) — read-only calls and
   cancellation paths remain available — and escalate to the protocol lead.
4. Freeze a single affected pool with `freeze_pool` if it has incorrect state or a
   disputed settlement (freeze admin only); see
   [Incident Runbook §3](./INCIDENT_RUNBOOK.md#3-settlement-stalled-or-incorrect).
5. Post a user-facing status note and list the quarantined pool IDs.

## 4. Resolve the underlying cause

- **RPC/oracle upstream:** restore or fail over to the approved endpoint; resume only
  after ledger height advances and a read-only contract call succeeds.
- **Stale TWAP:** ensure `update_twap` is running; rotate credentials only through the
  [Oracle Rotation Procedure](./ORACLE_ROTATION.md).
- **Wrong outcome:** keep the pool frozen, get protocol-lead approval for any manual
  correction, and follow the incorrect-payout steps in the
  [Deployment Runbook](./DEPLOYMENT_RUNBOOK.md#settlement-produces-incorrect-payouts).
  Never settle to an unverified outcome.
- **Bot defect:** deploy a fix and verify with the
  [Deployment Verification Checklist](./DEPLOYMENT_VERIFICATION_CHECKLIST.md).

## 5. Safe retry and drain

Only after the cause is resolved and every affected pool's state is confirmed:

1. Re-enable auto-settlement with `DRY_RUN=true` and watch one cycle in the logs:
   the bot logs expired pools but submits nothing.
2. Retry **one bounded batch** (not the whole queue) with `DRY_RUN=false`.
3. For each retried pool, confirm the transaction reaches finality with
   `get_events`, then re-check `get_pool`: status must be settled and the winning
   outcome must match the authoritative result.
4. Drain remaining batches one at a time, rechecking `pendingPoolsCount`, settlement
   lag, and `upstreamTimeouts` after each.
5. If any check regresses, stop and return to step 2 of "Triage".

**Stop conditions — stop and escalate immediately if:**

- The winning outcome is disputed or cannot be verified.
- The previous transaction is still pending / status is unknown.
- `upstreamTimeouts` or `errorCount` is climbing.
- A retried pool settles to an unexpected outcome (freeze it and escalate SEV-1).

## 6. Verify and close

- [ ] `pendingPoolsCount` is back to baseline and `lastSettlementAt` is advancing.
- [ ] Every affected pool is settled with the correct outcome; no duplicate payouts
      (cross-check claim totals per [Claim Lifecycle](./CLAIM_LIFECYCLE.md)).
- [ ] Settlement lag and indexer lag are normal; ledger/indexer heights advance.
- [ ] Temporary mitigations reversed (`DRY_RUN=false`, `AUTO_SETTLE_ENABLED=true`,
      contract/pool unfrozen) with each reversal confirmed on-chain.
- [ ] Timeline, pool IDs, transaction hashes, and decisions attached to the incident
      ticket; follow-up actions have owners and due dates per
      [Incident Runbook §11](./INCIDENT_RUNBOOK.md#11-closure).
