# Deployment Verification Checklist

Use this checklist for every testnet and mainnet release. It is the short,
copyable gate that complements the [Deployment Runbook](./DEPLOYMENT_RUNBOOK.md)
(details) and the [Incident Runbook](./INCIDENT_RUNBOOK.md#10-bad-deployment-or-rollback-needed)
(if a gate fails). Record each check's result and the operator in the release
record; a failed gate blocks the release until it is resolved or explicitly
waived by the service owner.

Set these once for the target environment:

```bash
export CONTRACT_ID=C...                 # deployed predinex contract (new deploy)
export NETWORK=mainnet                  # or testnet
export DEPLOYMENT_URL=https://predinex.app
export EXPECTED_COMMIT=$(git rev-parse HEAD)
```

> Never paste secret keys or seed phrases into the release record or chat.
> If a key was used or rotated, record only that fact (see
> [Key Custody Requirements](./KEY_CUSTODY_REQUIREMENTS.md)).

---

## 1. Pre-deployment

- [ ] Target commit and network recorded; release record links the PR and build artifact.
- [ ] CI is green on the target commit (`lint`, `test`, contract checks, and `Dependency Audit`).
- [ ] Dependencies are clean per the [Dependency Update Cadence](./DEPENDENCY_UPDATE_CADENCE.md); no unresolved high/critical advisory in the release set.
- [ ] Contract builds reproducibly and its WASM hash matches the committed checksums:
      `bash scripts/verify-wasm-checksums.sh`
- [ ] Bytecode is verified against the local build:
      `./scripts/verify-contract.sh "$CONTRACT_ID" ./target/wasm32-unknown-unknown/release/predinex.wasm`
- [ ] Pre-deploy gate passes:
      `./scripts/verify-deployment.sh pre-deploy --network "$NETWORK"`
- [ ] Configuration reviewed: contract ID, RPC endpoint, and required env vars per
      [Environment Variables and Secrets](./ENVIRONMENT_VARIABLES.md). Contract/web IDs agree
      (`NEXT_PUBLIC_SOROBAN_CONTRACT_ID`).
- [ ] Backup taken and recoverable per the [Backup Restore Drill](./BACKUP_RESTORE_DRILL.md):
      `bash scripts/drill-backup-restore.sh --lint-only`
- [ ] Rollback target identified (`git rev-parse HEAD` of the last known-good release) and
      [rollback.md](./deployments/rollback.md) reviewed.
- [ ] Key custody confirmed: deploy key scope is deploy-only and the required signers are available
      (see [Key Custody Requirements](./KEY_CUSTODY_REQUIREMENTS.md)).

## 2. Deploy

- [ ] Deploy to testnet first; smoke checks below pass there before mainnet is unlocked.
- [ ] Deploy with the approved pipeline (`.github/workflows/deploy-testnet.yml` or `deploy-mainnet.yml`);
      no ad-hoc invocations from a personal machine.
- [ ] Contract ID / version endpoint output captured and added to the release record.

## 3. Post-deployment (immediately)

- [ ] Deployed bytecode matches the reviewed local build:
      `./scripts/verify-deployment.sh post-deploy "$CONTRACT_ID" --network "$NETWORK"`
- [ ] HTTP health/smoke gate passes for the deployed web/API target:
      `python3 scripts/check-deployment-health.py --url "$DEPLOYMENT_URL" --expect-commit "$EXPECTED_COMMIT"`
- [ ] Health probes green:
      `curl -fsS "$DEPLOYMENT_URL/healthz"`, `/readyz`, and `/health`.
- [ ] Read-only contract calls succeed and return expected state:
      `stellar contract invoke --id "$CONTRACT_ID" --network "$NETWORK" -- is_paused`
      (must be `false` unless a maintenance pause is recorded), then `get_admin`,
      `get_treasury_recipient`, and `get_pool_count`.
- [ ] Graceful-shutdown smoke check passes for the released service:
      `python3 scripts/check-graceful-shutdown.py --command "node dist/server.js" --port 3001`
- [ ] A read-only user flow loads live market data and a fresh testnet bet/settlement succeeds
      end to end.
- [ ] No error-rate, settlement-lag, indexer-lag, or oracle-freshness regression in the first
      15 minutes (see [Deployment Runbook monitoring](./DEPLOYMENT_RUNBOOK.md#part-2-monitoring-runbook)).

## 4. Sign-off and monitoring

- [ ] Release record lists every check result, operator, contract ID, and commit.
- [ ] On-call notified that the release is live and which dashboards to watch.
- [ ] Monitoring window observed per the deployment runbook cadence; after it passes, mark the
      release verified and clear any maintenance banner.
- [ ] If any gate failed, stop and follow [rollback.md](./deployments/rollback.md) and
      [Incident Runbook §10](./INCIDENT_RUNBOOK.md#10-bad-deployment-or-rollback-needed).
