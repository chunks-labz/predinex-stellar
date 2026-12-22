# Stake-Cap Analytics: Metrics, Events, and Dashboard Queries

This page defines the metric names emitted by the settlement bot for pool
stake-cap utilisation and blocked bet attempts, and provides copy-paste
Prometheus/Grafana and log-query examples for building dashboards.

## Metric inventory

All metrics are served by the bot's `GET /metrics` endpoint in Prometheus text
exposition format alongside the existing RPC metrics.

| Metric | Type | Labels | Description |
|--------|------|--------|-------------|
| `predinex_pool_cap_utilisation_ratio` | gauge | `pool_id` | Fraction of the per-user stake cap currently used. Range `[0, 1]`; `0` for uncapped pools. |
| `predinex_pool_cap_total_staked` | gauge | `pool_id` | Total tokens staked in the pool across all participants (stroops). |
| `predinex_pool_cap_limit` | gauge | `pool_id` | Configured per-user position cap for the pool (stroops). `0` = uncapped. |
| `predinex_pool_cap_blocked_attempts_total` | counter | `pool_id` | Cumulative bets rejected because they would exceed the pool's stake cap (ContractError 80 / `ExposureLimitExceeded`). |

Metrics are recorded once per poll cycle for every pool that has a non-zero cap
(`get_pool_position_cap` > 0). Uncapped pools are not included.

### Label dimensions

`pool_id` is the string representation of the numeric pool identifier (e.g.
`pool_id="42"`). This allows per-pool queries and aggregations without
pre-registration.

---

## Structured log events

The bot emits the following structured JSON log lines (at `warn` level) in
addition to the Prometheus metrics. These can be queried in Datadog, Logtail,
CloudWatch Logs Insights, or any log aggregator that supports JSON filtering.

### `stake_cap_near`

Emitted when a pool's utilisation is ≥ 90% but < 100%.

```json
{
  "ts": "2026-12-20T14:00:00.000Z",
  "level": "warn",
  "service": "predinex-settlement-bot",
  "msg": "stake_cap_near",
  "poolId": 42,
  "cap": "5000000",
  "totalStaked": "4600000",
  "utilisationPct": "0.9200"
}
```

### `stake_cap_full`

Emitted when a pool's utilisation is ≥ 100%.

```json
{
  "ts": "2026-12-20T14:05:00.000Z",
  "level": "warn",
  "service": "predinex-settlement-bot",
  "msg": "stake_cap_full",
  "poolId": 42,
  "cap": "5000000",
  "totalStaked": "5000000",
  "utilisationPct": "1.0000"
}
```

### `pool_cap_reached` (webhook / notification)

Emitted once per pool per bot session when the pool first reaches 100%
utilisation. Delivered as both a log line and a webhook POST.

```json
{
  "event": "pool_cap_reached",
  "ts": "2026-12-20T14:05:00.000Z",
  "network": "mainnet",
  "contractId": "CXXX...",
  "poolId": 42,
  "poolTitle": "Will XLM reach $1 by end of Q1?",
  "cap": "5000000",
  "totalStaked": "5000000",
  "poolUrl": "https://app.predinex.io/markets/42"
}
```

---

## Prometheus / Grafana query examples

### Cap utilisation ratio for all capped pools

```promql
predinex_pool_cap_utilisation_ratio
```

### Pools above 90% capacity (near-cap)

```promql
predinex_pool_cap_utilisation_ratio >= 0.9
```

### Pools at full capacity (100%)

```promql
predinex_pool_cap_utilisation_ratio >= 1.0
```

### Remaining capacity in stroops for a specific pool

```promql
predinex_pool_cap_limit{pool_id="42"} - predinex_pool_cap_total_staked{pool_id="42"}
```

### Remaining capacity as a percentage

```promql
(1 - predinex_pool_cap_utilisation_ratio{pool_id="42"}) * 100
```

### Rate of blocked bet attempts per pool (per minute, 5-minute window)

```promql
rate(predinex_pool_cap_blocked_attempts_total[5m]) * 60
```

### Pools with the highest blocked-attempt rate

```promql
topk(5, rate(predinex_pool_cap_blocked_attempts_total[5m]))
```

### Total blocked attempts across all pools

```promql
sum(predinex_pool_cap_blocked_attempts_total)
```

### Cap utilisation heatmap panel (for Grafana)

Use `predinex_pool_cap_utilisation_ratio` as the query, group by `pool_id`, and
apply a threshold-coloured gauge or stat panel:
- 0–0.6: green
- 0.6–0.9: yellow
- 0.9–1.0: orange
- 1.0: red

---

## Cloudwatch Logs Insights / Datadog log queries

### All near-cap events in the last 24 hours (CWI)

```sql
fields @timestamp, poolId, utilisationPct, cap, totalStaked
| filter msg = "stake_cap_near"
| sort @timestamp desc
| limit 50
```

### All full-cap events in the last 24 hours (CWI)

```sql
fields @timestamp, poolId, cap, totalStaked
| filter msg = "stake_cap_full"
| sort @timestamp desc
```

### Count cap events per pool (CWI)

```sql
filter msg in ["stake_cap_near", "stake_cap_full"]
| stats count() by poolId, msg
```

### Datadog

```
service:predinex-settlement-bot @msg:(stake_cap_full OR stake_cap_near)
```

---

## Alerting rules

Prometheus alert rules for near-cap and full-cap conditions are defined in
`bot/monitoring/prometheus-alerts.yml` under the `predinex-stake-cap` rule
group. See [`docs/STAKE_CAP.md`](./STAKE_CAP.md) for the response playbook.

Alert thresholds:

| Alert | Condition | Severity |
|-------|-----------|----------|
| `PredinexPoolNearStakeCap` | `utilisation_ratio >= 0.9` for 5 min | sev2 |
| `PredinexPoolAtStakeCap` | `utilisation_ratio >= 1.0` for 1 min | sev1 |
| `PredinexPoolCapBlockedSpike` | `rate(blocked_attempts[5m]) > 0.083` (≈5/min) for 2 min | sev2 |

---

## Metric lifecycle and retention

Metrics are in-process only; they reset when the bot restarts. For long-lived
trend data configure Prometheus remote-write or federation to a time-series
database (Thanos, Cortex, Mimir). The `blocked_attempts_total` counter is
monotonically increasing within a session; a reset after restart is expected
and visible as a counter reset in Prometheus.

---

## Related references

- [`docs/STAKE_CAP.md`](./STAKE_CAP.md) — stake-cap contract field, API errors, and frontend UX
- [`bot/monitoring/prometheus-alerts.yml`](../bot/monitoring/prometheus-alerts.yml) — alert definitions
- [`bot/src/cap-metrics.ts`](../bot/src/cap-metrics.ts) — metric registration and Prometheus renderer
- [`bot/src/cap-notification.ts`](../bot/src/cap-notification.ts) — cap-reached webhook notification
- [`docs/LOGGING.md`](./LOGGING.md) — log schema and correlation IDs
- [`docs/OPS_TOOLS.md`](./OPS_TOOLS.md) — ops tooling index
