# Pool Stake-Cap Configuration

This page covers how the pool position cap (stake cap) is configured and enforced
across the contract, the HTTP API, and the frontend UI.

## Overview

A *capped pool* limits how much any single participant can stake in a pool. When a
pool's stake cap is set, every `place_bet` call that would push the caller's
cumulative exposure in that pool above the cap is rejected with
`ExposureLimitExceeded` (error code 80). Uncapped pools place no such per-user
restriction.

The cap is distinct from the contract-wide `MaxPoolSize` circuit-breaker (which
limits the total aggregate stake across *all* participants). The position cap is
a per-user ceiling, while `MaxPoolSize` is a per-pool aggregate ceiling.

---

## Contract

### Storage field

The cap is stored under the `PoolPositionCap(pool_id)` key in persistent
storage. When no value is stored for a pool the cap is treated as `0`, which
means the pool is uncapped.

### Setter

```rust
pub fn set_pool_position_cap(
    env: Env,
    caller: Address,    // must be the treasury recipient
    pool_id: u32,
    max_position: i128, // 0 = uncapped; positive value = cap in raw token units (stroops)
) -> Result<(), ContractError>
```

Only the treasury recipient may call this. Passing `max_position = 0` removes
the cap. Passing a negative value is rejected with `InvalidBetAmount`.

The call emits an `AuditSetPoolPositionCap` audit-log entry that records
`pool_id`, `old_cap`, and `new_cap`.

### Getter

```rust
pub fn get_pool_position_cap(env: Env, pool_id: u32) -> i128
// Returns 0 when no cap is set (uncapped pool).
```

### Enforcement in `place_bet`

Before any transfer is initiated, the contract calls the internal
`check_pool_position_cap` helper:

1. Read `PoolPositionCap(pool_id)`; return `Ok(())` immediately when `cap <= 0`.
2. Read `UserExposurePerPool(user, pool_id)` (defaults to `0`).
3. Compute `new_exposure = current_exposure + bet_amount` (checked add; overflows
   as `PoolTotalOverflow`).
4. If `new_exposure > cap` → reject with `ExposureLimitExceeded`.

The same check runs in `place_bet_multi_asset` after amount normalisation.

### Error codes

| Rust variant | Numeric code | Meaning |
|---|---|---|
| `ExposureLimitExceeded` | `80` | The bet would push the caller's position past the pool's stake cap. |
| `PoolSizeLimitExceeded` | `46` | The bet would push the pool's aggregate total past `MaxPoolSize`. |

---

## Capped vs uncapped pools

| Property | Uncapped pool | Capped pool |
|---|---|---|
| `get_pool_position_cap` | returns `0` | returns the cap in stroops |
| `place_bet` rejection | never for cap | `ExposureLimitExceeded` when new exposure > cap |
| Remaining user capacity | unlimited | `cap - current_exposure` |
| Setter required | (default) | treasury recipient calls `set_pool_position_cap` |

A pool may be recapped at any time; the new limit applies to bets placed after
the update.

---

## API — response fields and error semantics

### `GET /api/v1/markets/:id`

The API exposes the cap and the caller's remaining capacity in the response body:

```jsonc
{
  "id": "42",
  "stake_cap": 5000000,          // null when uncapped
  "remaining_capacity": 3500000  // null when uncapped or caller unknown
}
```

`remaining_capacity` is omitted on unauthenticated requests.

### Over-cap bet — `POST /api/v1/markets/:id/bet`

When the submitted `amount` would exceed the caller's remaining capacity, the
API returns:

```json
{
  "success": false,
  "error": {
    "code": "STAKE_CAP_EXCEEDED",
    "message": "Your stake would exceed the per-user cap for this pool.",
    "details": {
      "pool_id": 42,
      "cap": 5000000,
      "current_exposure": 3500000,
      "remaining": 1500000,
      "requested": 2000000
    }
  }
}
```

| HTTP status | Code | When |
|---|---|---|
| 422 | `STAKE_CAP_EXCEEDED` | `place_bet` returned `ExposureLimitExceeded` (80) |
| 422 | `POOL_SIZE_LIMIT_EXCEEDED` | `place_bet` returned `PoolSizeLimitExceeded` (46) |

---

## Frontend UX states

### Remaining capacity indicator

When a pool has a non-zero `stake_cap`, the pool detail page shows a
**Capacity** progress bar beneath the pool header:

```
Capacity used   ████████░░  70%  (3.5 XLM of 5 XLM)
```

The bar turns orange at ≥ 90 % utilisation and red at 100 %.

### Bet input validation

The bet amount input enforces the remaining capacity on the client side:

- If `amount > remaining_capacity`, the input is highlighted red and the
  submit button is disabled with the tooltip *"Exceeds your remaining cap
  (X XLM available)"*.
- When the pool is at 100 % for the current user, the entire betting section is
  replaced with a **Pool Full for your account** notice.
- When `stake_cap` is `null`, no capacity UI is shown.

### Full-pool banner

When `remaining_capacity === 0` and the pool is still open, a banner reads:

> **This pool has reached your stake cap.**
> You have used your maximum allowed position in this market.

---

## Operator / developer guide

### Setting a cap

```bash
stellar contract invoke \
  --id $CONTRACT_ID \
  --source $TREASURY_KEYPAIR \
  -- set_pool_position_cap \
  --pool_id 42 \
  --max_position 5000000  # 0.5 XLM in stroops
```

### Reading the current cap

```bash
stellar contract invoke \
  --id $CONTRACT_ID \
  --source $TREASURY_KEYPAIR \
  -- get_pool_position_cap \
  --pool_id 42
```

### Removing the cap

Pass `max_position = 0` to disable the per-user cap without deleting the pool:

```bash
stellar contract invoke \
  --id $CONTRACT_ID \
  --source $TREASURY_KEYPAIR \
  -- set_pool_position_cap \
  --pool_id 42 \
  --max_position 0
```

### Verifying enforcement

After setting a cap you can confirm enforcement by querying a user's exposure:

```bash
stellar contract invoke \
  --id $CONTRACT_ID \
  -- get_user_exposure_per_pool \
  --user $USER_ADDRESS \
  --pool_id 42
```

Compare the returned value against `get_pool_position_cap` to determine the
remaining capacity.

---

## Related references

- [`docs/API_ERROR_CODES.md`](./API_ERROR_CODES.md) — HTTP API error code catalogue
- [`docs/CONTRACT_API.md`](./CONTRACT_API.md) — `set_pool_position_cap`, `get_pool_position_cap`
- [`docs/MARKET_LIFECYCLE.md`](./MARKET_LIFECYCLE.md) — pool state machine
- [`docs/OPS_TOOLS.md`](./OPS_TOOLS.md) — monitoring stake-cap utilisation (issue #1890)
