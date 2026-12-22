# Settlement Bot — Deployment Guide

The settlement bot is a headless Node.js process that periodically scans the
Predinex contract for expired-but-unsettled pools and calls `settle_pools` on-chain.

## Prerequisites

- **Node.js 18+** (or Docker)
- A Stellar account that is the **contract admin** (the bot wallet)
- The deployed Predinex contract ID

---

## Quick Start (local / dev)

```bash
cd bot
npm install
cp .env.example .env
# Fill in .env with your values
npm run build
npm start

# OR: skip the build and run TypeScript directly
npx ts-node --esm src/index.ts

# Dry-run: scan and log without submitting transactions
DRY_RUN=true npm start
```

---

## Environment Variables

| Variable | Required | Default | Description |
|---|---|---|---|
| `STELLAR_RPC_URL` | ✅ | — | Soroban RPC endpoint |
| `STELLAR_NETWORK` | — | `testnet` | `testnet` or `mainnet` |
| `CONTRACT_ID` | ✅ | — | Predinex contract ID (C… strkey) |
| `BOT_SECRET_KEY` | ✅ | — | Bot wallet secret key (must be contract admin) |
| `POLL_INTERVAL_MS` | — | `300000` | Poll interval (ms). 300000 = 5 minutes |
| `BATCH_SIZE` | — | `100` | Pools read per RPC call (max 100) |
| `DRY_RUN` | — | `false` | If `true`, scan and log but submit no transactions |
| `AUTO_SETTLE_ENABLED` | — | `false` | If `false`, bot logs expired pools but does not settle |
| `DEFAULT_WINNING_OUTCOME` | — | `0` | Winning outcome index used when `AUTO_SETTLE_ENABLED=true` |
| `MAX_RETRIES` | — | `3` | Max transaction retry attempts |
| `RETRY_BASE_DELAY_MS` | — | `1000` | Base delay for exponential back-off (ms) |
| `RPC_MAX_CONCURRENT_REQUESTS` | — | `4` | Max concurrent in-flight RPC requests/subscriptions made by the bot |
| `ORACLE_URL` | — | — | Trusted resolution oracle base URL |
| `ORACLE_SECRET` | — | — | Optional bearer credential sent to the oracle |
| `ORACLE_FALLBACK_TO_DEFAULT` | — | `false` | Allow unresolved pools to use `DEFAULT_WINNING_OUTCOME` |
| `ORACLE_REQUESTS_PER_SECOND` | — | `5` | Token refill rate per oracle provider origin |
| `ORACLE_RATE_LIMIT_BURST` | — | `5` | Maximum initial token bucket capacity per provider |
| `ORACLE_MAX_CONCURRENCY` | — | `2` | Maximum simultaneous requests to one provider |
| `ORACLE_RATE_LIMIT_MODE` | — | `wait` | `wait` for budget or `reject` excess requests |
| `ORACLE_RETRY_MAX_ATTEMPTS` | — | `3` | Total attempts for transient oracle errors, including the first |
| `ORACLE_RETRY_BASE_DELAY_MS` | — | `500` | Exponential retry delay base (ms), with jitter |
| `ORACLE_RETRY_MAX_DELAY_MS` | — | `10000` | Maximum retry delay (ms) |
| `ORACLE_REQUEST_TIMEOUT_MS` | — | `10000` | Timeout for an individual oracle request |
| `WEBHOOK_URL` | — | — | Optional POST endpoint for settlement notifications |
| `WEBHOOK_SECRET` | — | — | HMAC-SHA256 secret for webhook signature header |
| `WEBHOOK_CONSUMER_NAME` | — | URL hostname | Friendly consumer label in delivery alerts |
| `WEBHOOK_FAILURE_ALERT_THRESHOLD` | — | `5` | Failed deliveries within the alert window before emitting an alert |
| `WEBHOOK_FAILURE_WINDOW_SECONDS` | — | `900` | Rolling failure window in seconds |
| `WEBHOOK_TIMEOUT_MS` | — | `10000` | Timeout for one webhook delivery attempt |
| `WEBHOOK_MAX_RETRIES` | — | `3` | Total webhook delivery attempts, including the first |
| `WEBHOOK_RETRY_BASE_DELAY_MS` | — | `1000` | Base delay (ms) for webhook exponential backoff |
| `DISPUTE_SLA_ENABLED` | — | `true` | Enable scheduled stuck-dispute SLA checks |
| `DISPUTE_SLA_SECONDS` | — | `86400` | Max age in seconds before a disputed pool triggers an SLA alert |
| `LOG_LEVEL` | — | `info` | `debug`, `info`, `warn`, `error` |
| `BOT_COMMAND_SECRET` | — | — | HMAC-SHA256 secret for verifying signed admin commands (≥ 16 chars). Set this in production to reject unsigned control requests. |

> **Security note**: `BOT_SECRET_KEY` gives full admin control over the contract.
> Treat it like a root password. Use a secrets manager in production — never
> commit it to source control.

---

## Failed Settlement Alerting

Each cycle with failed settlement attempts writes a `settlement_job_failed`
error log containing the cycle, affected pool IDs, and transaction errors.
Configure the log provider to alert on this event. If `WEBHOOK_URL` is set,
the bot also sends the existing `settlement_cycle` webhook with failed attempts
in its payload; webhook delivery can be signed with `WEBHOOK_SECRET`.

The bot's Docker Compose logging policy keeps five 20 MB rotated files (about
100 MB maximum local storage per container). For production, forward logs to a
centralized provider with the 30-day retention policy described in
[`docs/LOGGING.md`](../docs/LOGGING.md).

---

## Auto-Settlement and Oracle Integration

By default, `AUTO_SETTLE_ENABLED=false`. In this mode the bot is an **alerting
agent** only — it logs every expired unsettled pool to stdout but does not
submit any transactions. A human admin can review the output and call
`settle_pool` manually.

To enable automatic settlement, set `AUTO_SETTLE_ENABLED=true`. The bot will
then settle every expired pool using `DEFAULT_WINNING_OUTCOME`.

**For production markets with real funds you MUST configure a trusted oracle.**
Set `ORACLE_URL` to its base URL; the bot requests
`GET {ORACLE_URL}/resolve/{poolId}` and accepts `{ "outcome": 0 }` or
`{ "outcome": 1 }`. Set `ORACLE_SECRET` if the provider requires an
`Authorization` header. These requests use the built-in rate-limited,
timeout-bounded retry client; do not replace them with an unprotected `fetch`.

Return `null` to skip a pool (it will be logged as needing manual settlement).

Oracle HTTP requests share a token bucket and concurrency cap per provider
origin (scheme, host, and port). Requests wait for budget by default; set
`ORACLE_RATE_LIMIT_MODE=reject` to skip a request immediately when its provider
budget is unavailable. The fetcher retries network failures, timeouts, HTTP 429,
and HTTP 5xx responses up to `ORACLE_RETRY_MAX_ATTEMPTS` total attempts. Delays
use exponential backoff with jitter, honor `Retry-After` where supplied, and
are bounded by `ORACLE_RETRY_MAX_DELAY_MS`. Retries, waits, and fail-fast
rejections are written to the bot's structured logs. Other HTTP 4xx responses
continue directly to the existing on-chain/default fallback chain.

---

## Docker

### Build and run locally

```bash
cd bot
docker build -t predinex-settlement-bot .
docker run --rm \
  -e STELLAR_RPC_URL="https://soroban-testnet.stellar.org" \
  -e STELLAR_NETWORK="testnet" \
  -e CONTRACT_ID="C..." \
  -e BOT_SECRET_KEY="S..." \
  -e AUTO_SETTLE_ENABLED="true" \
  predinex-settlement-bot
```

### docker-compose

```bash
cd bot
cp .env.example .env
# Edit .env
docker compose up -d
docker compose logs -f
```

---

## Deploy to Railway

[Railway](https://railway.app) is the simplest cloud option — supports
environment variables natively and auto-restarts on crashes.

1. Push the `bot/` directory to a GitHub repository (or the monorepo).

2. In Railway, create a new project → **Deploy from GitHub**.

3. Set the **Root Directory** to `bot/`.

4. Railway will detect the `Dockerfile` and build it automatically.

5. Add environment variables in the Railway dashboard:
   ```
   STELLAR_RPC_URL=https://soroban-mainnet.stellar.org
   STELLAR_NETWORK=mainnet
   CONTRACT_ID=C...
   BOT_SECRET_KEY=S...
   AUTO_SETTLE_ENABLED=true
   POLL_INTERVAL_MS=300000
   LOG_LEVEL=info
   ```
   Set `BOT_SECRET_KEY` as a **Railway Secret** (encrypted at rest).

6. Click **Deploy**. Railway starts the container and restarts it on failure.

Railway logs stream in the dashboard and can be forwarded to Datadog, Logtail,
or any log drain via the Railway integrations panel.

---

## Deploy to Fly.io

[Fly.io](https://fly.io) runs containers close to your users. Suits bots
because it auto-restarts and has a simple secrets management system.

### One-time setup

```bash
cd bot

# Install flyctl if needed
curl -L https://fly.io/install.sh | sh

# Login
fly auth login

# Launch (creates fly.toml — do this once)
fly launch --no-deploy --name predinex-settlement-bot
```

Fly will create a `fly.toml`. Adjust it:

```toml
[build]
  dockerfile = "Dockerfile"

[env]
  STELLAR_NETWORK = "mainnet"
  STELLAR_RPC_URL = "https://soroban-mainnet.stellar.org"
  LOG_LEVEL       = "info"
  AUTO_SETTLE_ENABLED = "true"
  POLL_INTERVAL_MS    = "300000"
  DRY_RUN             = "false"

# No HTTP server needed — this is a background worker
[[services]]
  # Empty — no inbound ports
```

### Set secrets (never use env for the secret key)

```bash
fly secrets set CONTRACT_ID="C..."
fly secrets set BOT_SECRET_KEY="S..."
fly secrets set WEBHOOK_SECRET="your-webhook-secret"
```

### Deploy

```bash
fly deploy
fly logs  # stream logs
fly status
```

### Scale to zero (when not in use)

```bash
fly scale count 0  # stop
fly scale count 1  # start again
```

---

## Monitoring and Alerting

The bot exposes Prometheus text metrics at `GET /metrics` on port `3000` by
default (`HEALTH_CHECK_PORT`), alongside the existing `/health/live`,
`/health/ready`, and JSON `/health/metrics` endpoints. The RPC counters record
success/error for measured Soroban calls, and the histogram records each call's
latency, including failed attempts. Health checks and application health
metrics remain compatible.

For Docker Compose, the health port is exposed to peer containers only. Add a
Prometheus scrape target on the same Compose network:

```yaml
scrape_configs:
  - job_name: predinex-settlement-bot
    metrics_path: /metrics
    static_configs:
      - targets: ["settlement-bot:3000"]
```

Load [`monitoring/prometheus-alerts.yml`](monitoring/prometheus-alerts.yml) as
Prometheus rules. It defines an RPC p95 latency alert (>2 seconds for 10
minutes), multi-window error-budget burn alerts, and an unavailable-metrics
alert. The starting SLO is 99.5% successful RPC requests over 30 days; see the
[operations runbook](../docs/DEPLOYMENT_RUNBOOK.md#monitoring-dashboard-setup)
for the SLI, thresholds, and severity routing. For non-Compose deployments,
make port 3000 reachable only by the private monitoring network; do not expose
the metrics endpoint publicly.

The bot emits structured JSON logs to stdout/stderr. Each log line contains:
- `ts` — ISO-8601 timestamp
- `level` — `debug` | `info` | `warn` | `error`
- `msg` — human-readable message
- Additional structured fields (poolId, txHash, etc.)

**Key log messages to monitor:**

| Message | Level | Meaning |
|---|---|---|
| `"Pool needs manual settlement"` | `warn` | Expired pool needs admin attention |
| `"settle_pools batch succeeded"` | `info` | Settlement confirmed on-chain |
| `"settle_pools batch failed"` | `error` | All retries exhausted — investigate |
| `"Pool has failed to settle repeatedly"` | `error` | Same pool failing 3+ cycles — manual action needed |
| `"Settlement cycle encountered unhandled error"` | `error` | Bug or network issue |

Monitor error-level logs, but configure paging from named alert events rather
than paging on every error line. Webhook failures are paged from
`webhook_delivery_failure_alert` and resolved from
`webhook_delivery_alert_recovered`.

### Webhook notifications

Set `WEBHOOK_URL` to receive a POST after each cycle that contains settlements.
Verify the `X-Predinex-Signature` header (HMAC-SHA256 of the request body using
`WEBHOOK_SECRET`) to authenticate the sender:

Repeated permanent delivery failures emit one structured
`webhook_delivery_failure_alert` error per consumer and event type after the
configured threshold. A successful delivery emits
`webhook_delivery_alert_recovered` and clears that incident. Route the alert
log event to the team's paging system; details and log-pipeline guidance are in
[`docs/WEBHOOK_DELIVERY_MONITORING.md`](../docs/WEBHOOK_DELIVERY_MONITORING.md).

```typescript
import { createHmac } from "crypto";

function verifyWebhook(body: string, secret: string, header: string): boolean {
  const expected = `sha256=${createHmac("sha256", secret).update(body).digest("hex")}`;
  return expected === header;
}
```

---

## Security Checklist

- [ ] Bot wallet holds only enough XLM for transaction fees (~1 XLM buffer is sufficient)
- [ ] `BOT_SECRET_KEY` is stored in a secrets manager (Railway secrets, Fly secrets, AWS Secrets Manager, etc.) — never in source control or plaintext files
- [ ] `WEBHOOK_SECRET` is set so webhook consumers can verify requests
- [ ] `BOT_COMMAND_SECRET` is set (≥ 16 chars) so the bot rejects unsigned admin commands
- [ ] Firewall / egress rules allow only the Soroban RPC endpoint
- [ ] Alerts configured for `error`-level log messages
- [ ] `DRY_RUN=true` tested before enabling `AUTO_SETTLE_ENABLED=true` in production

---

## Signed Admin Commands

The bot can verify signed commands before acting on privileged operations.
Any caller (admin tooling, CI pipeline, control plane) must sign its request
with the `BOT_COMMAND_SECRET` using HMAC-SHA256 and include two headers:

| Header | Value |
|---|---|
| `X-Predinex-Timestamp` | Unix epoch seconds (integer string) |
| `X-Predinex-Signature` | `sha256=<hex digest>` |

The signature covers the request body and timestamp:

```
HMAC-SHA256(key=BOT_COMMAND_SECRET, message="${timestamp}:${bodyString}")
```

The bot rejects any command whose timestamp is more than 5 minutes old
(replay protection) or whose signature does not match.

Use the `signCommand` helper from `bot/src/signed-command.ts` in admin tooling:

```typescript
import { signCommand } from "./signed-command.js";

const body = JSON.stringify({ action: "pause_polling" });
const { timestamp, signature } = signCommand(body, process.env.BOT_COMMAND_SECRET);

fetch(botControlUrl, {
  method: "POST",
  headers: {
    "Content-Type": "application/json",
    "X-Predinex-Timestamp": timestamp,
    "X-Predinex-Signature": signature,
  },
  body,
});
```

If `BOT_COMMAND_SECRET` is not set, the bot will reject all signed-command
verification calls with a `missing_secret` error. Set the secret in production.

---

## Troubleshooting

**"Not initialized" error from contract**
The contract has not been initialized. Ensure the contract is deployed and initialized before running the bot.

**"Unauthorized" error on settle**
The bot wallet is not the contract admin. Check `CONTRACT_ID` and `BOT_SECRET_KEY`.

**"PoolNotExpired" in simulation**
A pool appeared expired during the scan but the ledger timestamp advanced before the transaction was submitted. The bot skips these automatically (no retry). This is harmless and self-correcting.

**Bot stops settling after a while**
The bot wallet may have run out of XLM for transaction fees. Top up the account with `stellar friendbot` (testnet) or send XLM (mainnet).

**High sequence number errors**
Ensure only one bot instance runs per wallet. Multiple instances racing with the same key will cause sequence number conflicts.

## Market alert commands

`src/alert-commands.ts` provides a transport-agnostic handler for per-user market alerts: `add <poolId> <above|below> <percent> [label]`, `list`, `remove <alertId>` and `help [command]`.

- Identical alerts (same user, pool, condition and threshold) are rejected rather than stored twice.
- Labels are trimmed, stripped of control characters and capped at 64 characters.
- Stellar RPC outages while validating a pool return a "temporarily unavailable, nothing was saved" message instead of throwing.
- Every command has help text via `help` or `help <command>`.
