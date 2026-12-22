# Market Lifecycle State Machine

This document provides the **canonical lifecycle state machine and consolidated transition matrix** for prediction markets (pools) in the Predinex Soroban smart contract. It describes all market states, valid transitions, payout/claim sub-states, disallowed/terminal transitions, permissioned roles, and the on-chain/off-chain boundary.

---

## 1. Overview of Market States

Every prediction pool in Predinex maintains an explicit status represented by the [`PoolStatus` enum](../contracts/predinex/src/lib.rs#L1874).

There are **8 states** in the market lifecycle. For detailed view behavior around resolved, finalized, and per-user claimed checks, see [`CLAIM_LIFECYCLE.md`](./CLAIM_LIFECYCLE.md).

| Status | Type | Description | Allowed Operations |
|---|---|---|---|
| **`Scheduled(open_at)`** | Non-terminal | Market parameters are stored on-chain, but betting does not open until the `open_at` Unix timestamp is reached. | `activate_scheduled_pool` (once `now >= open_at`), `cancel_scheduled_pool` (creator). No bets allowed. |
| **`Open`** | Non-terminal | Market is actively accepting bets. Expiry has not yet passed. | `place_bet`, `place_bets`, `place_bet_with_referral`, `cancel_bet`, `cancel_pool` (if 0 bets), `freeze_pool` / `pause_market`, `void_pool`, `settle_pool` / `settle_pools` (after expiry). |
| **`Frozen`** | Non-terminal | Market is temporarily halted (due to manual admin action or automatic circuit-breaker cooling). Betting and claim payouts are blocked. Read-only queries remain available. | `unfreeze_pool` / `unpause_market` (freeze admin), `override_pool_cooling` (treasury admin), auto-thaw on bet after cooling window. |
| **`ResolutionPending(winning_outcome)`** | Non-terminal | Winning outcome declared while a dispute window is configured (`get_dispute_window() > 0`). Not final: claims revert with `ResolutionNotFinal` (94) until `get_resolution_deadline(pool_id)` passes. | `finalize_resolution` (anyone, after deadline), auto-finalize on claim, `dispute_pool` (within window). |
| **`Settled(winning_outcome)`** | Provisional / final after dispute window | Betting is closed and a winning outcome is declared. Remains `Settled` through payout claims; a dispute can move it to `Disputed` while the dispute window is open. | `claim_winnings`, `claim_all_winnings`, `claim_multi_asset_winnings`, `dispute_pool` (during dispute window). |
| **`Disputed`** | Non-terminal | A settlement outcome is challenged during the dispute window. Payout claims fail with `PoolIsDisputed` (17) pending review. | `unfreeze_pool` (restores pre-dispute status: `ResolutionPending`, `Settled`, or `Open`). Claims are blocked. |
| **`Voided`** | Terminal | The creator declared an open market void. Full principal refunds are enabled for all participants. | `claim_refund`. No new bets, freezes, or settlements. |
| **`Cancelled`** | Terminal | A scheduled market or empty open market was cancelled, or an expired single-asset market entered its refund sweep. Creator cancellations return the creation deposit; expired-market refunds are paid to bettors. | `claim_refund` for remaining bettors; `refund_expired_pool` continues an in-progress expired-market sweep. Cannot reactivate. |

---

## 2. State Machine Diagram

The following Mermaid diagram maps the consolidated market and claim lifecycle, including transitions, conditions, roles, and payout sub-states:

```mermaid
stateDiagram-v2
    [*] --> Scheduled: create_pool (open_at > now)\n[Role: Creator]
    [*] --> Open: create_pool / create_pool_from_template\ncreate_pool_mirror\n[Role: Creator / Authorized]

    Scheduled --> Open: activate_scheduled_pool (now >= open_at)\n[Permissionless]
    Scheduled --> Cancelled: cancel_scheduled_pool\n[Role: Creator]

    Open --> Cancelled: cancel_pool (total_pool == 0)\n[Role: Creator]
    Open --> Cancelled: cancel_pool_mirror (mirror pools)\n[Role: Creator]
    Open --> Cancelled: refund_expired_pool (expiry + grace period)\n[Permissionless]
    Open --> Voided: void_pool\n[Role: Creator]

    Open --> Frozen: freeze_pool / pause_market\n[Role: Freeze Admin]
    Open --> Frozen: place_bet crosses large-bet threshold\n[Automatic: Circuit Breaker]

    Frozen --> Open: unfreeze_pool / unpause_market\n[Role: Freeze Admin]
    Frozen --> Open: place_bet after cooling period\n[Automatic: Auto-Thaw]
    Frozen --> Open: override_pool_cooling\n[Role: Treasury Admin]

    Open --> Settled: settle_pool / settle_pools (now >= expiry, window == 0)\n[Role: Creator / Assigned Settler / Admin]
    Open --> ResolutionPending: settle_pool / settle_pools (now >= expiry, window > 0)\n[Role: Creator / Assigned Settler / Admin]
    ResolutionPending --> Settled: finalize_resolution / claim auto-finalize (now >= deadline)\n[Permissionless]
    ResolutionPending --> Disputed: dispute_pool (within window)\n[Role: Freeze Admin]
    Disputed --> ResolutionPending: unfreeze_pool (pre-dispute status was pending)\n[Role: Freeze Admin]

    Settled --> Disputed: dispute_pool (now <= settlement_time + window)\n[Role: Freeze Admin]
    Disputed --> Settled: unfreeze_pool (review confirmed outcome)\n[Role: Freeze Admin]
    Disputed --> Open: unfreeze_pool (pre-dispute status was Open)\n[Role: Freeze Admin]

    state Settled {
        direction LR
        Unclaimed --> PartiallyClaimed: first claim_winnings\n(protocol fee credited)
        PartiallyClaimed --> FullyClaimed: last winning stake claimed\n(payout dust swept to treasury)
        Unclaimed --> FullyClaimed: single winner claims
    }

    Cancelled --> [*]
    Voided --> [*]
```

`claim_winnings` and expiry do not alter the stored `Settled` status variant; `Unclaimed -> PartiallyClaimed -> FullyClaimed` track `PoolPayoutState` within `Settled`.

---

## 3. Consolidated Transition Matrix

### 3.1 Primary `PoolStatus` State Transitions

| Source | Target | Contract entrypoint | Preconditions | Responsible actor | Mode / emitted event |
|---|---|---|---|---|---|
| `[*]` | `Scheduled(open_at)` | [`create_pool`](../contracts/predinex/src/lib.rs#L4942) | Creation arguments are valid and `open_at` is in the future. | Pool creator | Permissioned; `create_pool`, `pool_scheduled` |
| `[*]` | `Open` | [`create_pool`](../contracts/predinex/src/lib.rs#L4942) / [`create_pool_with_twap_period`](../contracts/predinex/src/lib.rs#L4978) / [`create_pool_from_template`](../contracts/predinex/src/lib.rs#L10217) / [`create_pool_mirror`](../contracts/predinex/src/lib.rs#L12581) | Arguments/template/mirror parameters are valid and immediate open (`open_at <= now`). | Pool creator | Permissioned; `create_pool` |
| `Scheduled(open_at)` | `Open` | [`activate_scheduled_pool`](../contracts/predinex/src/lib.rs#L5211) | Current ledger timestamp is at or after `open_at`. | Any caller | Permissionless; `scheduled_pool_activated` |
| `Scheduled(open_at)` | `Cancelled` | [`cancel_scheduled_pool`](../contracts/predinex/src/lib.rs#L5277) | Pool is still scheduled and caller is its creator. | Pool creator | Permissioned; `scheduled_pool_cancelled` |
| `Open` | `Cancelled` | [`cancel_pool`](../contracts/predinex/src/lib.rs#L6372) / [`cancel_pool_mirror`](../contracts/predinex/src/lib.rs#L12667) | `total_pool == 0` and caller is the creator (or authorized mirror canceller). | Pool creator | Permissioned; `cancel_pool` |
| `Open` | `Cancelled` | [`refund_expired_pool`](../contracts/predinex/src/lib.rs#L7522) | Pool is single-asset and remains unsettled until expiry plus the refund grace period. | Any caller | Permissionless; `expired_refund_sweep_started`, `refund_expired_pool` |
| `Open` | `Voided` | [`void_pool`](../contracts/predinex/src/lib.rs#L7179) | Pool status is `Open` and caller is its creator. | Pool creator | Permissioned; `void_pool` |
| `Open` | `Frozen` | [`freeze_pool`](../contracts/predinex/src/lib.rs#L9004) / [`pause_market`](../contracts/predinex/src/lib.rs#L9329) | Pool is `Open` and caller is freeze admin. | Freeze admin | Permissioned; `pool_frozen` / `MarketPaused` |
| `Open` | `Frozen` | [`place_bet`](../contracts/predinex/src/lib.rs#L5422) / [`place_bets`](../contracts/predinex/src/lib.rs#L5357) | A bet crosses the configured large-pool circuit-breaker threshold. | Circuit breaker | Automatic; `pool_cooling_started` |
| `Frozen` | `Open` | [`unfreeze_pool`](../contracts/predinex/src/lib.rs#L9249) / [`unpause_market`](../contracts/predinex/src/lib.rs#L9336) | Pool is `Frozen` and caller is freeze admin. | Freeze admin | Permissioned; `pool_unfrozen` / `MarketUnpaused` |
| `Frozen` | `Open` | [`place_bet`](../contracts/predinex/src/lib.rs#L5422) / [`place_bet_with_referral`](../contracts/predinex/src/lib.rs#L10883) | Pool has a cooling deadline and current ledger timestamp is at or after it. | Any bettor | Automatic auto-thaw; `pool_unfrozen` |
| `Frozen` | `Open` | [`override_pool_cooling`](../contracts/predinex/src/lib.rs#L9347) | Freeze was triggered by circuit-breaker cooling and caller is treasury admin. | Treasury admin | Permissioned; `pool_cooling_overridden` |
| `Open` | `Settled(outcome)` | [`settle_pool`](../contracts/predinex/src/lib.rs#L6974) / [`settle_pools`](../contracts/predinex/src/lib.rs#L7020) | Expiry has passed, `get_dispute_window() == 0`, and caller is an authorized settler. | Creator / assigned settler / admin | Permissioned; `settle_pool` |
| `Open` | `ResolutionPending(outcome)` | [`settle_pool`](../contracts/predinex/src/lib.rs#L6974) / [`settle_pools`](../contracts/predinex/src/lib.rs#L7020) | Expiry has passed, `get_dispute_window() > 0`, and caller is an authorized settler. | Creator / assigned settler / admin | Permissioned; `settle_pool` |
| `ResolutionPending(outcome)` | `Settled(outcome)` | [`finalize_resolution`](../contracts/predinex/src/lib.rs#L7085) or [`claim_winnings`](../contracts/predinex/src/lib.rs#L7695) | `now >= get_resolution_deadline(pool_id)` without an accepted dispute (`finalize_resolution` is unaffected by global pause). | Any caller / claimant | Permissionless or automatic on claim; `resolution_finalized` (`auto = false \| true`) |
| `ResolutionPending(outcome)` | `Disputed` | [`dispute_pool`](../contracts/predinex/src/lib.rs#L9132) | Dispute window is open (`now <= deadline`) and caller is freeze admin. | Freeze admin | Permissioned; `resolution_challenged`, `pool_disputed` |
| `Settled(outcome)` | `Disputed` | [`dispute_pool`](../contracts/predinex/src/lib.rs#L9132) | Current time is within `settlement_time + window` and caller is freeze admin. | Freeze admin | Permissioned; `pool_disputed` |
| `Disputed` | `ResolutionPending(outcome)` | [`unfreeze_pool`](../contracts/predinex/src/lib.rs#L9249) | Pre-dispute status was `ResolutionPending`; restores original deadline. | Freeze admin | Permissioned; `pool_unfrozen` |
| `Disputed` | `Settled(outcome)` | [`unfreeze_pool`](../contracts/predinex/src/lib.rs#L9249) | Review confirms the settled outcome and caller is freeze admin. | Freeze admin | Permissioned; `pool_unfrozen`, `MarketUnpaused` |
| `Disputed` | `Open` | [`unfreeze_pool`](../contracts/predinex/src/lib.rs#L9249) | Pre-dispute status was `Open` and caller is freeze admin. | Freeze admin | Permissioned; `pool_unfrozen`, `MarketUnpaused` |

### 3.2 Claim & Payout Transitions (Within Terminal/Settled States)

| State / Precondition | Resulting State Change | Contract entrypoint | Side effects |
|---|---|---|---|
| `ResolutionPending(w)` with `now >= deadline` | `PoolStatus` -> `Settled(w)`, `PoolPayoutState` updates | `claim_winnings` / `claim_all_winnings` / `claim_multi_asset_winnings` | Auto-finalizes resolution (`resolution_finalized`, `auto = true`), credits fee on first claim, deletes caller `UserBet`, sweeps floor dust on final claim. |
| `Settled(w)` with unclaimed winner stake | `Settled(w)` (`PoolPayoutState` advances toward `FullyClaimed`) | `claim_winnings` / `claim_all_winnings` / `claim_multi_asset_winnings` | Transfers `floor(user_stake * (total - fee) / winning_total)`, credits treasury fee on first claim, sweeps payout dust on last claim. |
| `Voided` or `Cancelled` (expired sweep) | `Voided` / `Cancelled` (per-user bet deleted) | `claim_refund` | Transfers 100% of remaining net stake back to the bettor. |

### 3.3 Disallowed & Terminal Transitions

| Source State | Attempted Action / Target | Outcome / `ContractError` | Reason |
|---|---|---|---|
| `Cancelled` / `Voided` | Any bet, settle, freeze, dispute, void, or re-activate | Refused (terminal state check) | `Cancelled` and `Voided` are strictly terminal. |
| `Scheduled(open_at)` | `place_bet` / `activate_scheduled_pool` before `open_at` | Refused | Market has not reached its opening ledger timestamp. |
| `Open` | `cancel_pool` when `total_pool > 0` | Refused | Existing bettors cannot be bypassed via empty-pool cancellation. |
| `Frozen` | `override_pool_cooling` on a manual `freeze_pool` | Refused | Treasury overrides apply only to automatic cooling freezes, never manual security freezes. |
| `ResolutionPending(w)` | `claim_winnings` or `finalize_resolution` when `now < deadline` | `ResolutionNotFinal` (94) | Dispute window is still open. |
| `Open` / `Settled` / `Disputed` | `finalize_resolution` | `ResolutionNotPending` (95) | Only `ResolutionPending` pools can be finalized. |
| `Settled(w)` / `Disputed` | `settle_pool` or `void_pool` | `PoolAlreadySettled` | Resolved outcomes cannot be overwritten or voided post-settlement. |
| `Settled(w)` / `ResolutionPending(w)` | `dispute_pool` after window closes | `DisputeWindowExpired` (78) | Dispute deadline has elapsed. |
| `Disputed` | `claim_winnings` | `PoolIsDisputed` (17) | Payouts are suspended pending freeze-admin resolution. |

---

## 4. Role Taxonomy & Permissions

| Role | Definition in Contract | Permissions |
|---|---|---|
| **Pool Creator** | The account that signed `create_pool` and paid the creation deposit. | Can cancel empty market (`cancel_pool`), cancel scheduled market (`cancel_scheduled_pool`), void market (`void_pool`), settle market (`settle_pool`), or delegate settlement (`assign_settler`). |
| **Freeze Admin** | Dedicated administrative security account set by contract admin (`set_freeze_admin`). | Can manually freeze any market (`freeze_pool` / `pause_market`), unfreeze markets (`unfreeze_pool` / `unpause_market`), dispute settlements (`dispute_pool`), and configure dispute windows (`set_dispute_window`). |
| **Treasury Admin** | Contract recipient address (`DataKey::TreasuryRecipient`). | Can override automatic circuit-breaker cooling freezes (`override_pool_cooling`) and pause/unpause the entire contract globally (`set_paused`). Cannot bypass freeze admin manual locks. |
| **Assigned Settler** | Account delegated by the creator via `assign_settler`. | Can settle the market (`settle_pool`) once expiry timestamp has passed. |
| **Bettor / Participant** | Any Stellar account placing a bet or claiming funds. | Can place bets, cancel bets before lockup, trigger auto-thaw after cooling period, claim winnings, and claim refunds. |

---

## 5. Invariants and Safety Guarantees

1. **Cancellation Guarantee**: Creator-initiated `cancel_pool` can only transition an `Open` market to `Cancelled` if **zero bets** have been accepted (`total_pool == 0`). A separate permissionless `refund_expired_pool` path moves an unsettled single-asset market to `Cancelled` after expiry plus the grace period so bettor refunds can be swept in batches.
2. **Circuit Breaker vs. Manual Freeze**:
   - An automatic cooling freeze writes a `PoolCoolingUntil` entry and auto-thaws when the cooling duration elapses.
   - A manual administrative freeze via `freeze_pool` writes no cooling deadline and **must** be lifted by the Freeze Admin via `unfreeze_pool`. Treasury overrides cannot bypass manual administrative freezes.
3. **Dispute Window Protection**:
   - When a market is settled, `PoolSettlementTime` is recorded.
   - A dispute can only be filed within `DisputeWindow` seconds, configured by the freeze admin via `set_dispute_window`. It defaults to `0`, meaning settlement is immediately final. Once this window elapses, the settlement outcome is final and disputes revert with `DisputeWindowExpired` (78).
   - With a positive window, settlement lands in `ResolutionPending` and claims are blocked until the window closes. See [`CLAIM_LIFECYCLE.md`](./CLAIM_LIFECYCLE.md).
4. **Terminal States**:
   - `Cancelled` and `Voided` are strictly terminal. No subsequent transition can reactivate the market.
   - In a `Voided` market, winnings cannot be claimed; instead, all bettors can call `claim_refund` to receive 100% of their deposited principal.

---

## 6. On-Chain vs Off-Chain Responsibilities

The market lifecycle is **owned by the Soroban contract**; everything off-chain is a projection of it.

| Concern | On-chain (`contracts/predinex`) | Off-chain (`api/`, `web/`) |
|---|---|---|
| State ownership | The `PoolStatus` enum is the single source of truth. Only contract entrypoints may transition a pool. | Never mutates status. Reads are served from indexed projections and refreshed after each transaction confirms. |
| Transitions | `create_pool`, `activate_scheduled_pool`, `freeze_pool` / `unfreeze_pool`, `settle_pool`, `dispute_pool`, `void_pool`, `cancel_pool` / `cancel_scheduled_pool`. | Submits transactions on behalf of the wallet holder, then polls/re-indexes until the emitted event is observed. |
| Authorization | Enforced by the roles in §4 (creator, freeze admin, treasury admin, assigned settler). | Surfaces only the actions the connected wallet may take; the contract remains the enforcement point. |
| Events | Emits the events listed in §3 (`create_pool`, `pool_frozen`, `settle_pool`, …). | The HTTP indexer (`api/src/routes/markets.ts`) consumes these events to maintain the read model (`open` / `settled` / `voided` / `cancelled` / `archived` in `api/src/services/market-query.ts`). |
| Terminality & refunds | `claim_refund` / `claim_winnings` move funds; terminal states are enforced in the contract. | Displays claim eligibility; a claim is only shown as available once the projected status allows it. |
| Soft deletes | Not represented on-chain. | The API supports archiving resolved markets (soft delete); archived markets are hidden from default listings but never alter the on-chain status. |

**Rule of thumb:** if a transition moves funds or changes who may act, it happens on-chain; if it only changes what users see, it happens off-chain.

---

## 7. HTTP API Status Mapping

The REST read model uses a smaller vocabulary than the contract (`MarketStatus` in `api/src/services/market-query.ts`). When projecting on-chain `PoolStatus` into API records, use this mapping:

| Contract `PoolStatus` | API `MarketStatus` | Notes |
|---|---|---|
| `Scheduled(open_at)` | `open` | Scheduled markets are listed as `open`; the contract rejects bets until `open_at`. |
| `Open` | `open` | Accepting bets. |
| `Frozen` | `open` | Frozen markets stay listed as `open`; the contract blocks bets/claims while frozen. |
| `ResolutionPending(_)` | `settled` | Not yet claimable; check `get_resolution_deadline`. See [`CLAIM_LIFECYCLE.md`](./CLAIM_LIFECYCLE.md#5-which-view-reports-what). |
| `Settled(_)` | `settled` | |
| `Disputed` | `settled` | Projections are refreshed once the dispute resolves. |
| `Voided` | `voided` | Refund-eligible. |
| `Cancelled` | `cancelled` | |
| *(any terminal state)* | `archived` | Off-chain soft delete via `POST /api/markets/admin/archive-resolved`; never mutates on-chain state. |
