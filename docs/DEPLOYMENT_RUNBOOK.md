# Predinex Operations Runbook

This runbook covers deployment, monitoring, incident response, and emergency procedures for the Predinex prediction market contract and associated infrastructure.

---

## Deployment Procedures

For full deployment instructions, including testnet and mainnet, please refer to the [Deployment Guide](deployment.md). Use the [Deployment Verification Checklist](./DEPLOYMENT_VERIFICATION_CHECKLIST.md) as the copyable pre/deploy/post-deploy gate, and confirm key handling against the [Key Custody Requirements](./KEY_CUSTODY_REQUIREMENTS.md).

### Graceful Service Shutdown & Smoke Check
For verifying clean worker exit on SIGTERM, connection draining, and audit logging during deployments, see [`docs/GRACEFUL_SHUTDOWN.md`](./GRACEFUL_SHUTDOWN.md).
```bash
python3 scripts/check-graceful-shutdown.py --command "node dist/server.js" --port 3001
```

## Part 2: Monitoring Runbook

### Key Metrics to Track

#### Transaction Health

| Metric | Normal Range | Alert Threshold | Check Interval |
|--------|--------------|-----------------|-----------------|
| Create pool success rate | >99% | <98% | 5 minutes |
| Place bet success rate | >99% | <98% | 5 minutes |
| Settlement success rate | >99% | <98% | 5 minutes |
| Average block latency | <10s | >30s | 5 minutes |
| Fee simulation accuracy | Within 5% | >10% variance | 1 hour |

#### Pool Activity

| Metric | Description | Alert When |
|--------|-------------|-----------|
| Active pools | Number of open, unsettled pools | >1000 (circuit breaker) |
| 24h volume | Sum of all bets in last 24 hours | Unusual spike (2x baseline) |
| Avg pool duration | Mean time from creation to settlement | <1 min or >30 days |
| Settlement lag | Avg delay between pool expiry and settlement | >24 hours |
| Unclaimed winnings | Total payout still pending claim | >50% of settled pools |

#### Protocol Health

| Metric | Description | Alert When |
|--------|-------------|-----------|
| Protocol fee collected | Running total of treasury fees | Drops >50% month-over-month |
| Fee accumulator growth | Growth of cumulative `treasury_credited` over 15 minutes | `delta > max(25% of baseline, 100 XLM)`; see [Fee Accumulator Growth Monitoring](./FEE_ACCUMULATOR_MONITORING.md) |
| Participant count | Avg bettors per pool | <2 (no market) |
| Win/loss distribution | Pool outcome probabilities | Skewed >90/10 |
| Rate limit triggers | Wallets hitting rate limit | >5% of active users |
| Disputed pools | Pools with active disputes | Any pool over 7 days |

#### System Health

| Metric | Description | Alert When |
|--------|-------------|-----------|
| RPC latency | Settlement bot RPC request latency (p95) | >2s for 10 minutes |
| Event indexing lag | Time behind latest ledger | >5 minutes |
| Storage size | Ledger entry count | >100,000 entries |
| TTL extensions | Per-day maintenance transactions | >1000 txns/day |
| Gas costs | Avg stroops per transaction | >2x historical average |

### Monitoring Dashboard Setup

#### Real-Time Monitoring (Prometheus + Grafana)

1. **Scrape the settlement bot:** Configure Prometheus to scrape `settlement-bot:3000/metrics` on the same Docker network (Compose exposes port 3000 internally). The endpoint reports RPC request totals by bounded operation/outcome labels and a latency histogram. Existing `/health/live`, `/health/ready`, and `/health/metrics` endpoints remain available.

  ```yaml
  scrape_configs:
    - job_name: predinex-settlement-bot
          metrics_path: /metrics
          static_configs:
             - targets: ["settlement-bot:3000"]
  ```

2. **Load alert rules:** Add [`../bot/monitoring/prometheus-alerts.yml`](../bot/monitoring/prometheus-alerts.yml) to Prometheus `rule_files`. It includes a scrape-availability alert and multi-window RPC error-budget burn alerts. Configure Alertmanager routing for `severity: sev1` and `severity: sev2` using the incident policy below.

3. **Set up dashboards:**
   - **Overview:** Active pools, 24h volume, settlement rate
   - **Transactions:** Success rates, latency, error breakdown
   - **Treasury:** Fee collection, withdrawal rate limits
   - **Incidents:** Alert history, dispute count, frozen pools

4. **RPC SLO and error budget:** The initial SLI is successful bot-to-Soroban RPC requests divided by all measured requests, including retries, over a rolling 30-day window. The initial SLO is 99.5% success (0.5% error budget). Review this target against production history before treating it as a contractual availability commitment. The supplied rules alert on fast (14.4x) and sustained (6x) budget burn; they do not infer success from readiness probes.

#### Event Indexing Queries (external indexers only)

These SQL examples apply only if an independently operated indexer provides
these tables; this repository does not provision them.

```sql
-- Active pools by status
SELECT status, COUNT(*) as count
FROM pools
WHERE status IN ('Open', 'Scheduled')
GROUP BY status;

-- 24-hour volume
SELECT SUM(amount) as volume_24h
FROM bets
WHERE timestamp > NOW() - INTERVAL 24 HOUR;

-- Settlement lag (hours)
SELECT AVG(EXTRACT(HOUR FROM (settled_at - expires_at))) as avg_lag_hours
FROM pools
WHERE status = 'Settled' AND settled_at > NOW() - INTERVAL 7 DAY;

-- Unclaimed winnings
SELECT SUM(net_payout - claimed_amount) as unclaimed
FROM pools
WHERE status = 'Settled' AND claimed_amount < net_payout;
```

#### Grafana Dashboards to Configure

1. **Pool Lifecycle Dashboard**
   - Create pool trend (24h, 7d, 30d)
   - Settlement success rate timeline
   - Pool status distribution (pie chart)

2. **Financial Dashboard**
   - Protocol fee revenue trend
   - Treasury balance history
   - Fee tier utilization

3. **User Activity Dashboard**
   - Daily active wallets
   - Bet frequency distribution
   - Win/loss distribution by outcome

### Monitoring Cadence

| Time Period | Check | Owner |
|-------------|-------|-------|
| Every 5 min | Transaction success rates, RPC latency | On-call (automated alert) |
| Hourly | Fee estimation accuracy, active pool count | On-call |
| Daily | Volume trends, settlement lag, disputes | Operations team |
| Weekly | Participant trends, gas cost analysis | Engineering team |
| Monthly | Protocol health review, TTL extension costs | Engineering + Operations |

---

## Part 3: Incident Response Procedures

### Incident Severity Classification

Severity describes customer/funds impact and is authoritative for alert labels,
response targets, and incident records. Escalation contacts are routing steps,
not a second severity scale. If an exploit is suspected, classify by impact
(normally Severity 1 when funds or contract integrity are at risk) and escalate
immediately to security, legal, and executive contacts.

#### Severity 1 (`sev1`): Critical
**Impact:** Funds at risk, contract frozen, settlement failure

**Response time:** Immediate (within 5 minutes)  
**Team:** All on-call, CTO escalation  
**Actions:**
1. Freeze contract and affected pools (`freeze_pool` or `set_paused`)
2. Notify users via emergency banner
3. Begin incident investigation
4. Prepare rollback if necessary

**Examples:**
- Exploit allowing unauthorized fund withdrawal
- Settlement producing negative payouts
- Mass contract panic due to bug report

#### Severity 2 (`sev2`): High
**Impact:** Feature unavailable, degraded performance, data inconsistency

**Response time:** 30 minutes  
**Team:** Engineering lead + on-call  
**Actions:**
1. Identify root cause
2. Determine if workaround exists
3. Begin fix or rollback process
4. Communicate status to users

**Examples:**
- Cannot create pools (validation error in contract)
- Betting disabled but settlement works
- Event indexing 1+ hour behind

#### Severity 3 (`sev3`): Medium
**Impact:** Minor feature degradation, cosmetic issues, warnings in logs

**Response time:** 4 hours  
**Team:** Engineering team during business hours  
**Actions:**
1. Schedule fix in next release
2. Monitor for escalation
3. Document workaround if applicable

**Examples:**
- Rate limiting too strict (80% of users affected)
- Metadata URIs not loading (non-critical data)
- RPC latency elevated but acceptable

### Incident Response Workflow

#### Phase 1: Detection & Triage (First 5 minutes)

```
Alert Received
     ↓
Verify Alert (Test in staging)
     ↓
Classify Severity
     ↓
Gather Initial Data
  - Contract state
  - Recent events
  - User reports
  - RPC status
     ↓
→ To Phase 2
```

**Key commands:**
```bash
# Check contract pause status
stellar contract invoke --id $CONTRACT_ID --network mainnet \
  -- is_paused

# Check recent events
soroban-rpc-client get_events --contract-id $CONTRACT_ID --limit 100

# Check treasury balance
stellar contract invoke --id $CONTRACT_ID --network mainnet \
   -- get_treasury_balance

# Verify RPC connectivity
soroban-rpc-client health-check
```

#### Phase 2: Mitigation (5-30 minutes)

**For financial threats:**
```bash
# Pause entire contract (admin or treasury recipient only; see PAUSED_CONTRACT_RUNBOOK.md)
stellar contract invoke --id $CONTRACT_ID \
  --source admin --network mainnet \
  -- set_paused --caller $ADMIN --paused true

# Freeze specific pool
stellar contract invoke --id $CONTRACT_ID \
  --source freeze_admin --network mainnet \
  -- freeze_pool --pool_id <ID>
```

**For indexing issues:**
```bash
# Skip to latest ledger
soroban-rpc-client catchup-indexer --ledger <latest>

# Clear event cache and rescan
DELETE FROM events WHERE timestamp > <issue-start>;
-- Reindex from Stellar ledger
```

**For performance issues:**
```bash
# Scale RPC endpoints
# (Depends on provider: ValidationCloud, Stellar public RPC, etc.)
# Contact provider for urgent scaling

# Reduce client-side polling if applicable
# Deploy frontend hotfix to reduce request rate
```

#### Phase 3: Root Cause Analysis (During incident + 24 hours after)

1. **Timeline:** Reconstruct exact sequence of events
   ```bash
   # Query event log
   SELECT timestamp, event_type, data FROM events
   WHERE timestamp > <incident-start>
   ORDER BY timestamp;
   ```

2. **Data validation:** Check for inconsistencies
   ```bash
   # Verify pool totals match bet sums
   SELECT pool_id, 
          (SELECT SUM(amount) FROM bets WHERE pool_id = pools.id) as bet_sum,
          total_a + total_b as stored_total
   FROM pools
   WHERE ABS(bet_sum - stored_total) > 1;
   ```

3. **Code review:** Identify the bug
   - Compare deployment version against source
   - Review recent commits
   - Check contract state migrations

4. **Reproduce:** Confirm fix in testnet
   - Apply fix to testnet contract
   - Replicate incident scenario
   - Verify no side effects

#### Phase 4: Communication

**Escalation chain:**
1. **5 min:** Notify on-call slack channel #incidents
2. **15 min:** Update status.predinex.io with incident page
3. **30 min:** Email all users with impact assessment + ETA
4. **Resolved:** Post-mortem summary and remediation plan

**Sample incident page:**
```
INCIDENT: Create Pool Validation Error
Started: 2025-01-15 14:23 UTC
Status: INVESTIGATING

Impact: Users cannot create new pools. Existing pools unaffected.

Workaround: None at this time. Check back in 30 minutes.

Updates:
14:25 - Contract paused to prevent new errors
14:35 - Root cause identified: validation regex bug
14:45 - Fix tested on testnet successfully
14:50 - Deploying fix to mainnet
15:00 - RESOLVED - New pools working again
```

### Common Incidents & Resolution

#### Cannot Create Pools

**Diagnosis:**
```sql
-- Check for validation errors in event log
SELECT error_message, COUNT(*) FROM contract_errors
WHERE timestamp > NOW() - INTERVAL 1 HOUR
GROUP BY error_message;
```

**Resolution:**
- If validation issue: Deploy contract fix
- If state corruption: Investigate initialization
- If rate limiting: Increase rate limit threshold
- Workaround: None (requires contract update)

#### Settlement Produces Incorrect Payouts

**Diagnosis:**
```sql
-- Verify payout math
SELECT pool_id, winning_outcome, 
       winning_total, losing_total,
       fee_amount, payout_per_winner
FROM pools WHERE id = <affected_pool>;

-- Cross-check with claim events
SELECT SUM(amount) FROM claims WHERE pool_id = <affected_pool>;
```

**Resolution:**
- Freeze pool immediately (`freeze_pool`)
- Audit all claims from this pool
- Calculate corrected amount owed to each winner
- Deploy contract fix or manual adjustment transaction
- Redeploy with fix before unfreezing

#### Event Indexing Lagging >5 Minutes

This procedure applies only when an external indexer is deployed; this
repository does not include that service.

**Diagnosis:**
```bash
# Compare the external indexer's persisted cursor with the latest ledger.
# Use the RPC provider's documented CLI/API for the current ledger and the
# actual indexer's deployment tooling/logs for its cursor and worker status.
soroban-rpc-client get_latest_ledger
```

**Resolution:**
- Increase indexer worker threads (if available)
- Clear event cache and rescan from known good point
- Contact RPC provider for infrastructure scaling
- Fall back to polling contract state if indexing critical

#### Users Cannot Claim Winnings

**Diagnosis:**
```bash
# Try a test claim from contract
stellar contract invoke --id $CONTRACT_ID --source testuser \
  --network mainnet \
  -- claim_winnings --pool_id <ID>
  
# Check for SAC (token contract) issues
stellar contract info --id <SAC_ADDRESS> --network mainnet
```

**Resolution:**
- If SAC issue: Contact Stellar support (external)
- If contract issue: Deploy fix to claim logic
- If rate limiting: Batch claims or increase limits
- If TTL: Bump storage TTL for affected pool

---

## Part 4: Indexed Data Backup & Restore

The repository does not deploy or define a durable off-chain indexer database.
The web activity view reads events from the configured Soroban RPC endpoint and
keeps only a short-lived in-process cache; the API market source is also
in-memory. These caches are not backups. Contract state remains on Stellar and
is separate from any external indexer's database. Before operating a separate
indexer, document its actual database, schema/version, RPC/archive source,
retention, backup destination, and owner here; the commands below are generic
PostgreSQL examples and are not an enabled repository service.

### Back up an externally operated PostgreSQL indexer

For an external indexer, take an encrypted, access-controlled backup on a
defined schedule and before schema changes. Record the last fully indexed
ledger alongside each backup. Keep at least one off-host copy and periodically
restore into an isolated database to verify it is usable.

```bash
# Set DATABASE_URL via the deployment's secret manager; do not put credentials
# in shell history or commit them. Store the resulting dump in approved storage.
umask 077
pg_dump --format=custom --no-owner "$DATABASE_URL" \
  --file="/secure-backup/indexer-$(date -u +%Y%m%dT%H%M%SZ).dump"
```

Also export the contract's current state for comparison when needed. The
supported pool views are `get_pool_count` and `get_pools_batch` (IDs start at 1;
batch size is capped at 100); use a client compatible with the deployed
contract version. Do not treat this current-state snapshot as a replacement
for historical events or an indexer database backup.

### Restore an external indexer

1. Pause indexer writes/consumers and preserve the damaged database for
   investigation. Identify a verified dump and its corresponding indexed-ledger
   cursor.
2. Restore to a new, empty database first, using the service's secret-managed
   connection string:

   ```bash
   pg_restore --no-owner --dbname="$RESTORE_DATABASE_URL" \
     /secure-backup/indexer-<timestamp>.dump
   ```

3. Validate schema version, row counts, uniqueness constraints, and that the
   stored cursor matches the backup record. Compare representative current pool
   records with `get_pools_batch` through the configured Soroban RPC.
4. Restart the indexer from the next ledger after the recorded cursor. If the
   backup is unusable, rebuild using the actual indexer's replay procedure from
   an archive-capable event source; RPC event retention may not reach ledger 1.
   Current contract state cannot reconstruct every historical event or time
   series, so identify and document any irrecoverable history before cutover.
5. Cut over only after the indexer has caught up and consistency checks pass;
   retain the old database and restore logs according to the incident policy.

This procedure restores off-chain indexed data only. It does not roll back,
restore, or modify on-chain contract state.

---

## Part 5: Key Management Procedures

### Admin Key Hierarchy

```
Master Admin (Hardware Wallet - OFFLINE)
    ├── Mainnet Admin (Multi-Sig 2-of-3)
    │   ├── Admin Key 1 (Vault)
    │   ├── Admin Key 2 (Vault)
    │   └── Admin Key 3 (Backup, Offline)
    ├── Testnet Admin (Single sig for testing)
    └── Deploy Key (CI/CD - Limited scope)
```

### Key Rotation Schedule

| Key Type | Rotation Interval | Process | Owner |
|----------|-------------------|---------|-------|
| Deploy key (CI/CD) | Every 30 days | Regenerate in GitHub secrets | DevOps |
| Testnet admin | Every 90 days | New testnet deployment | Engineering |
| Mainnet multi-sig signers | Every 180 days | Replace 1 signer at a time | Security team |
| Treasury key | Never (audit trail) | Keep offline backup only | CFO |
| Freeze admin key | Every 90 days | New account, revoke old | Security team |

### Key Storage

**Master Admin (Hardware Wallet):**
- Device: Ledger Nano X or equivalent
- Location: Physical vault (bank/office safe)
- Access: Requires 2 senior team members
- Backup: Seed phrase in sealed envelope, stored separately

**Mainnet Multi-Sig Keys:**
- Location A: Vault (encrypted private key file)
- Location B: AWS KMS (encrypted, access-controlled)
- Location C: Offline backup (paper backup in safe)
- Passwords: Shared via separate secure channels

**Testnet Admin:**
- Storage: Encrypted file in GitHub secrets
- Rotation: Automatic via CI/CD pipeline every 30 days
- Scope: Testnet only, no mainnet access

**Deploy Key:**
- Storage: GitHub secrets + AWS Secrets Manager
- Rotation: Automatic every 30 days
- Scope: Limited to contract deploy action only

### Emergency Key Recovery

If mainnet admin key is lost/compromised:

1. **Immediate response:**
   - Pause contract: `set_paused(true)` from any remaining key
   - Notify all stakeholders
   - Initiate incident response

2. **Prepare recovery transaction:**
   - Use master admin key (hardware wallet)
   - Update all admin/settler roles to new key
   - `set_freeze_admin` to known address

3. **Execute recovery:**
   - Sign transaction with 2+ multi-sig keys
   - Broadcast to network
   - Verify transaction success

4. **Communication:**
   - Post incident report
   - Update key management procedures
   - Schedule key rotation for all related keys

---

## Part 6: Emergency Procedures

### Contract Pause (Emergency Stop)

**When to use:** Any critical issue requiring immediate user action halt

```bash
# Pause contract (no bets, claims, refunds or settlements)
# Caller must be the admin or treasury recipient — the freeze admin is rejected.
stellar contract invoke --id $CONTRACT_ID \
  --source admin --network mainnet \
  -- set_paused --caller $ADMIN --paused true

# Resume contract
stellar contract invoke --id $CONTRACT_ID \
  --source admin --network mainnet \
  -- set_paused --caller $ADMIN --paused false
```

**Effects:**
- ✅ No new bets can be placed
- ✅ No claims, refunds or settlements processed
- ⚠️ Pool creation is **not** blocked
- ⚠️ Treasury withdrawals, admin/fee setters, disputes and `finalize_resolution` still work

See [`PAUSED_CONTRACT_RUNBOOK.md`](./PAUSED_CONTRACT_RUNBOOK.md) for the full caller-impact table, unpause checklist and post-incident checks.

**Recovery:** Deploy fixed contract or `set_paused(false)`

### Pool Freeze (Targeted Stop)

**When to use:** Specific pool has incorrect state or disputed settlement

```bash
# Freeze pool (no further state changes)
stellar contract invoke --id $CONTRACT_ID \
  --source freeze_admin --network mainnet \
  -- freeze_pool --pool_id <ID>

# Dispute frozen pool (extend freeze until resolution)
stellar contract invoke --id $CONTRACT_ID \
  --source <user> --network mainnet \
  -- dispute_pool --pool_id <ID>

# Unfreeze pool (after dispute resolved)
stellar contract invoke --id $CONTRACT_ID \
  --source freeze_admin --network mainnet \
  -- unfreeze_pool --pool_id <ID>
```

### Void Pool (Refund All Bettors)

**When to use:** Pool is cancelled, disputed unresolvably, or contract bug affected outcome

```bash
stellar contract invoke --id $CONTRACT_ID \
  --source admin --network mainnet \
  -- void_pool --pool_id <ID>
```

**Effects:**
- ✅ All bettors can claim full refunds
- ❌ Creator does not receive pool creation fee back
- ❌ Settlement is cancelled

### Upgrade Contract (Replace with Fixed Version)

**When to use:** Critical bug requires code change

1. **Prepare upgrade:**
   ```bash
   # Build new version
   cargo build --release --target wasm32-unknown-unknown
   
   # Compute hash for verification
   sha256sum target/wasm32-unknown-unknown/release/predinex.optimized.wasm
   
   # Test on testnet
   stellar contract deploy --wasm ... --network testnet
   ```

2. **Record current state:** Save the contract ID, deployed WASM hash, current
   pool count, and an export of pools using `get_pools_batch` in pages of at
   most 100 (starting at pool ID 1). This current-state export is a comparison
   aid, not a backup of historical events or on-chain state.

3. **Deploy upgraded contract:**
   ```bash
   stellar contract deploy \
     --wasm target/wasm32-unknown-unknown/release/predinex.optimized.wasm \
     --source admin-multisig --network mainnet
   
   export NEW_CONTRACT_ID=<result>
   ```

4. **Migrate state (if needed):**
   ```bash
   # If contract storage schema changed:
   python3 scripts/migrate_pools.py \
     --old-contract $CONTRACT_ID \
     --new-contract $NEW_CONTRACT_ID
   ```

5. **Verify upgrade:**
   ```bash
   stellar contract invoke --id $NEW_CONTRACT_ID --network mainnet \
     -- get_pool_count

    # Compare a sample of pools (batch size is capped at 100; IDs start at 1)
   stellar contract invoke --id $NEW_CONTRACT_ID --network mainnet \
       -- get_pools_batch --start_id 1 --count 10 > /tmp/pools_after.json
   ```

6. **Switch frontend:**
   ```bash
   # Update contract ID in environment
   vercel env add NEXT_PUBLIC_SOROBAN_CONTRACT_ID=$NEW_CONTRACT_ID --prod
   ```

### Fund Recovery (After Exploit)

**When to use:** Attacker stole funds or drained treasury

1. **Immediate containment:**
   - Freeze contract: `set_paused(true)`
   - Identify affected pools/users
   - Estimate total loss

2. **Calculate refunds:**
   ```sql
   -- Find all bets on affected pool
   SELECT user, SUM(amount) as user_total
   FROM bets
   WHERE pool_id = <affected_pool>
   GROUP BY user;
   ```

3. **Execute recovery transaction:**
   ```bash
   # Manual transfer if SAC allows admin recovery
   stellar contract invoke --id $SAC_ADDRESS \
     --source treasury --network mainnet \
     -- transfer \
     --from treasury \
     --to <affected_user> \
     --amount <refund_amount>
   ```

4. **Alternatively, redeploy upgraded contract:**
   - Upgrade contract with new logic if exploit found
   - New contract pre-populates user balances
   - Migrate to new contract

5. **Post-recovery:**
   - Publish detailed incident report
   - Announce audit timeline
   - Provide compensation if necessary

---

## Runbook Maintenance

### Update Schedule
- **Monthly:** Review incident logs, update procedures if needed
- **Quarterly:** Test backup/restore procedures
- **Quarterly:** Run disaster recovery drill
- **Annual:** Full security audit and penetration testing

### Document Ownership
- Deployment: Tech lead
- Monitoring: DevOps team
- Incident response: CTO + On-call rotation
- Database: Database administrator
- Key management: Security team
- Emergency: CTO on-call

### Contacts & Escalation

```
Severity 1 (`sev1`): Page primary on-call and CTO; involve security/legal for suspected exploit.
Severity 2 (`sev2`): Notify engineering on-call and engineering lead.
Severity 3 (`sev3`): Assign to engineering during business hours and monitor for escalation.
```

---

## Appendix: Useful Commands

```bash
# Get contract info
stellar contract info --id $CONTRACT_ID --network mainnet

# Query pool state
stellar contract invoke --id $CONTRACT_ID --source admin --network mainnet \
  -- get_pool --pool_id <ID>

# Check treasury balance
stellar contract invoke --id $CONTRACT_ID --source admin --network mainnet \
   -- get_treasury_balance

# View recent events
soroban-rpc-client get_events \
  --contract-id $CONTRACT_ID \
  --start-ledger $(soroban-rpc-client get_latest_ledger | jq .ledger - 1000) \
  --limit 100

# Monitor ongoing transactions
stellar transactions --account admin --network mainnet --streaming

# Check current fee stats
stellar contract invoke --id $CONTRACT_ID --source admin --network mainnet \
  -- get_protocol_fee
```

---

**Last Updated:** 2025-01-15  
**Next Review:** 2025-02-15  
**Maintained by:** Operations Team

