# Contract Upgrade Rollback Procedure

This document describes how to roll back a Soroban contract upgrade on Predinex.
It is the incident-response companion to the
[Contract Upgrade Procedure](./CONTRACT_UPGRADE_PROCEDURE.md), which covers
planned upgrades and storage migration strategy.

> **Soroban contracts are immutable.** There is no in-place downgrade. A rollback
> always means redeploying the previous known-good WASM binary to a new contract
> address and cutting traffic to it.

---

## When to roll back

Trigger this procedure when **any** of the following are true after a contract
upgrade:

- Read-only smoke checks fail (`is_paused`, `get_admin`, `get_pool_count`).
- Settlement attempts return unexpected errors that did not exist before the upgrade.
- The frontend reports contract panics or unexpected return values.
- Pool creation, bet placement, or payout claims are broken for a material
  fraction of users.
- An on-chain data corruption is confirmed or strongly suspected.

If the issue is limited to the web app or the settlement bot (not the contract
itself), fix that component first. Rolling back the contract is disruptive and
should only be done when the contract binary is the confirmed root cause.

---

## Decision flow

```
Upgrade lands on mainnet
        │
        ▼
Smoke checks pass?
  Yes ──→ Monitor for 15 minutes → no regression → done
  No  ──→ Is it the contract?
            Yes ──→ follow this rollback procedure
            No  ──→ fix the bot / web / config; no contract rollback needed
```

---

## Step 1 — Contain and communicate

1. **Pause risky flows** (if the contract exposes a pause control):
   ```bash
   stellar contract invoke \
     --id "$BROKEN_CONTRACT_ID" --network mainnet \
     --source admin \
     -- pause
   ```
   Confirm: `stellar contract invoke --id "$BROKEN_CONTRACT_ID" --network mainnet -- is_paused`
   must return `true`.

2. **Post an internal incident notice** so the team knows a rollback is in
   progress. Record the broken contract ID, the git SHA of the upgrade, and the
   time the incident started.

3. **Do not submit any further settlement transactions** against the broken
   contract until the rollback is complete.

---

## Step 2 — Identify the rollback target

Find the last known-good contract ID and its matching WASM hash from one of:

- The deployment records in `deployments/` (JSON files committed after every deploy).
- The `Deploy contract to mainnet` GitHub Actions workflow run that preceded the
  broken deploy. Download the `deployment-manifest` artifact; it contains
  `contract_id` and `wasm_hash`.
- The release tag in git: `git show <tag>:deployments/<version>.json`.

```bash
# Example: inspect the previous deployment record
cat deployments/v1.2.3.json
```

Note down:
- `TARGET_VERSION` — the version tag to roll back to (e.g. `v1.2.3`)
- `OLD_CONTRACT_ID` — the previous stable contract address
- `WASM_HASH` — the SHA-256 of the previous WASM binary

---

## Step 3 — Run the rollback script

The rollback script (`scripts/rollback.sh`) redeploys the old WASM to a new
contract address and initializes it. It verifies the WASM hash before deploying.

```bash
# Required environment variables
export MAINNET_DEPLOYER_SECRET="S..."    # deploy-only key; see Key Custody Requirements
export MAINNET_XLM_SAC="C..."           # XLM Stellar Asset Contract address
export MAINNET_TREASURY_ADDRESS="G..."  # treasury recipient address
export STELLAR_RPC_URL="https://mainnet.sorobanrpc.com"

./scripts/rollback.sh "$TARGET_VERSION"
```

The script will:
1. Load `deployments/$TARGET_VERSION.json` and confirm the rollback target with you.
2. Download the WASM binary from the GitHub release (or use a local artifact).
3. Verify the WASM SHA-256 against the recorded hash — it aborts on mismatch.
4. Deploy the binary to mainnet under a new contract ID.
5. Call `initialize` with the treasury and token addresses.
6. Write a rollback record to `deployments/rollback-<version>-<timestamp>.json`.
7. Print the new contract ID and manual follow-up steps.

> If the WASM binary is not available on GitHub Releases, copy it from the
> `deployments/` directory or rebuild from the target git tag:
> `git checkout "$TARGET_VERSION" && make build-contract`
> Then verify the hash against the deployment record before continuing.

---

## Step 4 — Cut traffic to the rollback contract

After the script finishes, the new contract ID must replace the broken one in
every consumer.

### Web app

```bash
# Update the env var in your hosting provider (Vercel, Railway, etc.)
NEXT_PUBLIC_SOROBAN_CONTRACT_ID="<new contract ID from rollback script>"
```

Trigger a web app redeploy. Confirm the frontend loads live data against the
new contract.

### Settlement bot

Update `CONTRACT_ID` in the bot's secrets/env to the new contract ID, then
restart the bot:

```bash
# Railway / Fly / Docker Compose: update CONTRACT_ID and redeploy
fly secrets set CONTRACT_ID="<new contract ID>"
fly deploy
```

Confirm the bot's `/health/ready` endpoint returns `status: "ready"` and
that the first settlement cycle completes without errors.

### API service

If the API or indexer caches the contract ID, update that configuration and
restart the service.

---

## Step 5 — Run smoke checks against the rollback contract

```bash
export CONTRACT_ID="<rollback contract ID>"
export NETWORK=mainnet

stellar contract invoke --id "$CONTRACT_ID" --network "$NETWORK" -- is_paused
stellar contract invoke --id "$CONTRACT_ID" --network "$NETWORK" -- get_admin
stellar contract invoke --id "$CONTRACT_ID" --network "$NETWORK" -- get_pool_count
```

- [ ] `is_paused` → `false`
- [ ] `get_admin` → expected admin key
- [ ] `get_pool_count` → matches the expected count

Also run the full [Staging Smoke Test Checklist](./STAGING_SMOKE_TEST_CHECKLIST.md)
(sections 2–4) substituting `NETWORK=mainnet` and the rollback contract ID.

---

## Step 6 — Handle in-flight state

### Pools that were open during the outage

- Pools created under the broken contract and not yet settled must be evaluated
  individually. If the broken contract is paused, they cannot be settled there.
- If users placed bets against the broken contract and funds are at risk, work
  with the admin key to recover them before the contract is fully abandoned.
  See [Emergency Withdrawal](./EMERGENCY_WITHDRAWAL.md).
- Pools created under the previous stable contract are unaffected — they were
  on the old contract address the whole time.

### Settlement bot catch-up

After restart, the bot will scan the rollback contract for expired-unsettled
pools and settle any it finds. Monitor the first few cycles to confirm it is
processing them correctly.

---

## Step 7 — Record and communicate

1. Commit the rollback record written by `scripts/rollback.sh`:
   ```bash
   git add deployments/
   git commit -m "ops: record rollback to $TARGET_VERSION [skip ci]"
   git push
   ```

2. Update the incident record with:
   - Broken contract ID and the rollback contract ID
   - Time containment started and rollback completed
   - Any user impact (pools affected, settlement delay, etc.)

3. Post a public status update if the outage was user-visible.

4. Open a post-mortem issue to track root cause analysis and the fix that will
   allow a corrected upgrade to be attempted.

---

## Step 8 — Plan the corrected upgrade

A rollback is a temporary measure. Once the root cause is fixed:

1. Apply the fix in a new branch.
2. Follow the full [Contract Upgrade Procedure](./CONTRACT_UPGRADE_PROCEDURE.md),
   including testnet staging, before attempting the corrected mainnet upgrade.
3. Update the deployment records and tag a new release.

---

## Testnet rollback

For testnet, the procedure is simpler because funds are not at risk.
See [docs/deployments/rollback.md](./deployments/rollback.md) for the
testnet-specific steps.

---

## Related documentation

- [Contract Upgrade Procedure](./CONTRACT_UPGRADE_PROCEDURE.md)
- [Deployment Verification Checklist](./DEPLOYMENT_VERIFICATION_CHECKLIST.md)
- [Staging Smoke Test Checklist](./STAGING_SMOKE_TEST_CHECKLIST.md)
- [Incident Runbook](./INCIDENT_RUNBOOK.md)
- [Emergency Withdrawal](./EMERGENCY_WITHDRAWAL.md)
- [Key Custody Requirements](./KEY_CUSTODY_REQUIREMENTS.md)
- [Rollback script](../scripts/rollback.sh)
- [Testnet rollback runbook](./deployments/rollback.md)
