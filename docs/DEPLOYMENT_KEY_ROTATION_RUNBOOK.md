# Deployment and Key Rotation Runbook

Scoped operational procedure for Predinex contract/service deployments and privileged key rotation. This runbook does not change contract code.

## Preflight checks
- Confirm target network (`testnet`/`mainnet`) and contract IDs from the deployment record.
- Verify operator access: GitHub environment approval (mainnet), deployer wallet funded, RPC healthy, and required secrets present (`STELLAR_*_SECRET_KEY`, treasury/admin addresses as applicable).
- Confirm clean release artifact: intended commit/tag, CI green, and bytecode/build provenance available.
- Record current privileged roles before change: contract admin, treasury, oracle/signer keys, API admin keys, bot wallet, webhook secrets.
- Announce maintenance window and rollback owner.

## Deployment steps
1. **Prepare**: pull the approved tag/commit; review changelog and migration notes; back up current config/secret references (locations only, never secret values).
2. **Dry checks**: validate env/config against `docs/ENVIRONMENT_VARIABLES.md`; confirm RPC endpoint and network passphrase.
3. **Deploy**: run the approved workflow/script for the target environment (GitHub Actions deploy workflow or documented manual deploy command). Capture tx hash, contract ID/WASM hash, and timestamp.
4. **Initialize/configure**: apply required post-deploy config (admin/treasury/oracle settings) using least-privilege operator accounts.
5. **Post-deploy verification**:
   - Read contract state (`get_config`/admin/treasury/oracle addresses) and confirm expected values.
   - Run a non-destructive smoke check (health endpoint / read-only contract call).
   - Confirm API/bot/web clients point to the intended contract/network.
   - Verify monitoring/logs show no new critical alerts for 15 minutes.

## Key rotation (order and constraints)
Rotate one key class at a time; verify after each step before continuing.

1. **Non-signing service credentials** (API keys, webhook secrets): create new value, deploy config, verify consumers, then revoke old value.
2. **Oracle/resolution signer**: publish/authorize new signer, verify signature acceptance on test/staging path, switch producers, then revoke old signer.
3. **Bot/admin operational keys**: provision replacement with minimal permissions, update secret store, restart service, verify health/audit logs, then disable old key.
4. **Contract admin/treasury keys (highest risk)**: obtain required approvals, schedule window, execute on-chain role transfer, verify new key can perform admin action and old key cannot (where safe), then archive old key access.

**Constraints/approvals**
- Mainnet rotations require approved change ticket and environment approval.
- Never rotate deployer/admin/treasury and oracle in the same unverified step.
- Keep rollback credentials available until post-rotation verification passes.
- Do not log or paste secret values; record only key identifiers/fingerprints.

## Rollback and partial-failure checklist
- [ ] Stop/disable automated writers (bot/workflows) if bad state is propagating.
- [ ] Identify last known good contract ID/WASM and config version.
- [ ] If config-only failure: revert config/secret reference to previous version and restart affected services.
- [ ] If contract deploy failed before cutover: keep existing contract active; do not update clients.
- [ ] If contract deployed but unhealthy: repoint clients to previous contract (where supported), or pause affected operations per ops runbook.
- [ ] If key rotation partially applied: restore previous key from secret manager, re-apply old authorization, revoke new key.
- [ ] Verify recovery: health checks pass, no new critical alerts, and user-critical flows (read, bet/settle path as applicable) succeed.
- [ ] Record incident timeline, tx hashes, impacted components, and follow-up actions.
