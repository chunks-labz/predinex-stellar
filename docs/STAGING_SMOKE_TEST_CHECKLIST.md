# Staging Smoke Test Checklist

Use this checklist after every testnet deploy and before promoting any build to
mainnet. It is a quick, copyable gate that sits between the
[Deployment Verification Checklist](./DEPLOYMENT_VERIFICATION_CHECKLIST.md)
(broader pre/post-deploy gates) and the
[Deployment Runbook](./DEPLOYMENT_RUNBOOK.md) (detailed procedures).

Set these once for the staging environment before starting:

```bash
export CONTRACT_ID=C...           # newly deployed testnet contract
export NETWORK=testnet
export DEPLOYMENT_URL=https://staging.predinex.app
export EXPECTED_COMMIT=$(git rev-parse HEAD)
```

> Never paste secret keys into the release record or any chat channel. If a
> key was rotated, record only that the rotation happened (see
> [Key Custody Requirements](./KEY_CUSTODY_REQUIREMENTS.md)).

---

## 1. Infrastructure readiness

- [ ] Staging RPC endpoint is reachable:
      `curl -fsS https://soroban-testnet.stellar.org`
- [ ] Health probes are green:
      `curl -fsS "$DEPLOYMENT_URL/healthz"` → `200`
      `curl -fsS "$DEPLOYMENT_URL/readyz"`  → `200`
- [ ] Settlement bot is running and connected to the testnet contract:
      check `GET $BOT_HOST:3000/health/live` and `/health/ready`
- [ ] Deployed commit matches the expected build:
      `python3 scripts/check-deployment-health.py --url "$DEPLOYMENT_URL" --expect-commit "$EXPECTED_COMMIT"`

---

## 2. Contract read-path checks

Run each command and confirm the output matches the expected value.

```bash
# Contract must not be paused (returns "false")
stellar contract invoke \
  --id "$CONTRACT_ID" --network "$NETWORK" -- is_paused

# Admin address should be the expected deployer key
stellar contract invoke \
  --id "$CONTRACT_ID" --network "$NETWORK" -- get_admin

# Treasury recipient must match the configured address
stellar contract invoke \
  --id "$CONTRACT_ID" --network "$NETWORK" -- get_treasury_recipient

# Pool count — expected to be 0 on a fresh deploy or ≥ N on upgrade
stellar contract invoke \
  --id "$CONTRACT_ID" --network "$NETWORK" -- get_pool_count
```

- [ ] `is_paused` → `false`
- [ ] `get_admin` → expected deployer public key
- [ ] `get_treasury_recipient` → expected treasury address
- [ ] `get_pool_count` → expected value (0 for fresh deploy; ≥ previous count on upgrade)

---

## 3. Pool lifecycle smoke test

Run these steps against the testnet contract to exercise the full happy path.

### 3a. Create a pool

```bash
stellar contract invoke \
  --id "$CONTRACT_ID" --network "$NETWORK" --source deployer \
  -- create_pool \
  --title "Smoke test pool" \
  --outcome_a_name "Yes" \
  --outcome_b_name "No" \
  --expiry $(date -d "+1 hour" +%s) \
  --fee_bps 200
```

- [ ] Pool creation returns a valid `pool_id` (integer ≥ 1)

### 3b. Place a bet

```bash
stellar contract invoke \
  --id "$CONTRACT_ID" --network "$NETWORK" --source test-bettor \
  -- place_bet \
  --pool_id <pool_id from 3a> \
  --outcome 0 \
  --amount 10000000
```

- [ ] Bet is accepted (`success: true` or no error)
- [ ] Pool participant count increments (re-run `get_pool_count` or read the pool)

### 3c. Settle the pool (manual / bot dry-run)

If the pool is not yet expired, either fast-forward testnet time or use a
short-expiry pool in step 3a. Then run the settlement bot in dry-run mode:

```bash
cd bot
DRY_RUN=true CONTRACT_ID="$CONTRACT_ID" STELLAR_NETWORK=testnet \
  AUTO_SETTLE_ENABLED=true DEFAULT_WINNING_OUTCOME=0 npm start
```

- [ ] Bot logs `"[DRY-RUN] Would settle pools"` with the correct `pool_id`
- [ ] No `error`-level log lines appear

For a full settlement run, switch `DRY_RUN=false` and confirm:

- [ ] Bot logs `"settle_pools batch succeeded"` with a valid `txHash`
- [ ] Pool status transitions to `Settled` (verify via `get_pool` or indexer)

---

## 4. Claim smoke test

After settlement, verify that a winner can claim their payout.

```bash
stellar contract invoke \
  --id "$CONTRACT_ID" --network "$NETWORK" --source test-bettor \
  -- claim_winnings \
  --pool_id <pool_id>
```

- [ ] Claim succeeds (no contract error)
- [ ] Bettor's XLM balance increases by the expected payout (minus fee)

---

## 5. Frontend smoke test

- [ ] Home page loads at `$DEPLOYMENT_URL` without console errors
- [ ] Live market data appears (pool list is non-empty or empty with correct "no markets" state)
- [ ] Testnet wallet can connect (Freighter or WalletConnect)
- [ ] Pool detail page loads for the smoke test pool created in step 3a
- [ ] Bet flow reaches the confirmation step without JavaScript errors

---

## 6. Settlement bot checks

- [ ] Bot health endpoint reports `status: "ready"`:
      `curl -fsS $BOT_HOST:3000/health/ready | jq .status`
- [ ] Prometheus metrics are accessible:
      `curl -fsS $BOT_HOST:3000/metrics | grep predinex`
- [ ] No `settlement_job_failed` entries in bot logs since last deploy:
      `grep '"msg":"settlement_job_failed"' <bot-log> | tail -5`
- [ ] Webhook delivery succeeded (if `WEBHOOK_URL` is configured):
      check `webhook_delivery_failed=0` in metrics or confirm delivery at the webhook endpoint

---

## 7. Regression checks

- [ ] No increase in RPC error rate compared to the previous stable deploy
- [ ] No new `error`-level log lines unrelated to known issues
- [ ] Settlement lag metric is within normal range (< 24 hours) in the monitoring dashboard
- [ ] Indexer lag is under 5 minutes

---

## 8. Sign-off

- [ ] All checks above are recorded as pass/fail with the operator's name
- [ ] Any failed check has a linked issue or is explicitly waived by the service owner
- [ ] Release record updated with staging contract ID, commit, and checklist results
- [ ] Team notified that staging is verified and mainnet promotion is unblocked (if applicable)

---

## Related documentation

- [Deployment Verification Checklist](./DEPLOYMENT_VERIFICATION_CHECKLIST.md)
- [Deployment Runbook](./DEPLOYMENT_RUNBOOK.md)
- [Incident Runbook](./INCIDENT_RUNBOOK.md)
- [Contract Upgrade Procedure](./CONTRACT_UPGRADE_PROCEDURE.md)
- [Contract Upgrade Rollback](./CONTRACT_UPGRADE_ROLLBACK.md)
- [Bot Deployment Guide](../bot/DEPLOYMENT.md)
