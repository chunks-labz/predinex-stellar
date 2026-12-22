#![no_std]
// The soroban contractimpl/contractclient macros generate functions that exceed
// clippy's default argument limit. Allow this for macro-generated code only.
#![allow(clippy::too_many_arguments)]
extern crate alloc;
use alloc::vec;
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, panic_with_error, token, Address, Env,
    String, Symbol, Vec,
};

mod benchmark_tests;
mod benchmarks;
mod batch_settlement_tests;
mod bet_management_tests;
mod budget_planner;
pub mod audit_log;
// #1234 — The planner types are re-exported at the crate root so they are part
// of the contract's public interface. While the module was gated behind
// `#![cfg(test)]` these were unreachable from any build of the contract.
pub use budget_planner::{
    AllocationStrategy, BudgetPlan, BudgetPlanner, PortfolioMetrics, RiskTolerance,
};
mod concurrent_tests;
mod contract_guards_tests;
mod create_pool_validation_tests;
mod creator_deadline_claim_tests;
mod cross_chain_tests;
mod e2e_tests;

mod fee_config_tests;
mod fee_on_transfer_tests;
mod fuzz;
mod fuzz_tests;
mod integration_tests;
mod issue_1621_1624_tests;
mod issue_1865_tests;
mod issue_1704_tests;
mod issue_1705_tests;
mod issue_1706_tests;
mod issue_1744_1745_tests;
mod issue_1860_1883_tests;
mod lp_settlement_tests;
mod lp_tests;
mod multi_asset_tests;
mod multi_outcome_tests;
mod multi_user_tests;
mod pause_guard_tests;
mod pause_guard_mutation_tests;
mod pause_tests;
mod pool_categories_tests;
mod pool_stake_cap_tests;
mod protocol_fee_tests;
mod resolver_tests;
mod settlement_tests;
mod stale_oracle_tests;
mod test;
mod validation_hardening_tests;
mod validation_prop_tests;
mod verification;
mod webhook_test;

// ── Issue #175: Event schema versioning ──────────────────────────────────────
//
// Every event emitted by this contract uses the same topic layout:
//
//   (Symbol(event_name), Symbol(EVENT_SCHEMA_VERSION), ...identifiers)
//
// Topic position 0 is the event name (e.g. `create_pool`). Topic position 1 is
// always the schema version marker (currently `"v1"`). Subsequent topics carry
// pool / user identifiers as before. Indexers and frontend consumers can
// therefore pin a specific schema version with a positional topic filter, e.g.
// `[["create_pool", "v1"]]`, and reject events whose version they do not yet
// understand instead of silently mis-decoding payloads.
//
// Upgrade rules for future schema changes:
//   * A backward-compatible payload extension (additional optional fields)
//     SHOULD reuse the same version marker.
//   * A breaking change to topics or data shape MUST bump the version marker
//     (e.g. `"v2"`) and be documented in `web/docs/CONTRACT_EVENTS.md`.
//   * The contract MUST never emit two version markers for the same event in
//     the same release; consumers can rely on exactly one version per event.
//
// Documented deviation — `pool_unfrozen` payload (#1309):
//   The `pool_unfrozen` data payload was widened from a bare `Address` to
//   `PoolUnfrozenEvent { actor, trigger, had_cooling_deadline }`. The topics
//   are unchanged, so the version marker deliberately stays `"v1"`, for two
//   reasons:
//     1. Topic position 1 is what indexers filter on, and #1230 added this
//        event specifically so state reconstruction always observes the
//        Frozen -> Open transition. Bumping the marker would make every
//        consumer pinned to `"v1"` silently drop all future events, defeating
//        the reason the event exists.
//     2. The marker is a single crate-wide constant shared by every event;
//        there is no per-event marker. Bumping it would relabel all events,
//        which is a far larger coordinated change than this fix.
//   Consumers that parse the data payload must therefore accept both the
//   legacy bare-`Address` shape (still present in historical events, which
//   cannot be rewritten) and the new struct. See `web/docs/CONTRACT_EVENTS.md`.
//   If a future change does alter topics, the marker MUST be bumped.
//
// See `web/docs/CONTRACT_EVENTS.md` for the full per-event schema and the
// upgrade expectations published to consumers.
pub const EVENT_SCHEMA_VERSION: &str = "v1";

// â”€â”€ Emit helpers â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€
//
// These thin wrappers publish typed events via `env.events().publish()`.
// Topic layout: (Symbol(event_name), Symbol("v1"), â€¦pool_id/user/â€¦).
// Data payload: event-specific fields as a tuple or single value.

fn emit_fee_config_updated(
    env: &Env,
    old_fee_rate: i128,
    old_fee_recipient: Option<Address>,
    fee_rate: i128,
    fee_recipient: Address,
) {
    env.events().publish(
        (Symbol::new(env, "FeeConfigUpdated"), event_version(env)),
        (old_fee_rate, old_fee_recipient, fee_rate, fee_recipient),
    );
}

fn emit_creation_fee_set(env: &Env, old_fee: i128, fee: i128) {
    env.events().publish(
        (Symbol::new(env, "creation_fee_set"), event_version(env)),
        (old_fee, fee),
    );
}

fn emit_creation_fee_exemption_set(env: &Env, account: Address, exempt: bool) {
    env.events().publish(
        (
            Symbol::new(env, "creation_fee_exemption_set"),
            event_version(env),
        ),
        (account, exempt),
    );
}

fn emit_protocol_fee_set(env: &Env, caller: Address, old_fee_bps: u32, fee_bps: u32) {
    env.events().publish(
        (Symbol::new(env, "protocol_fee_set"), event_version(env)),
        (caller, old_fee_bps, fee_bps),
    );
}

fn emit_protocol_fee_cap_set(env: &Env, caller: Address, old_cap_bps: u32, cap_bps: u32) {
    env.events().publish(
        (Symbol::new(env, "protocol_fee_cap_set"), event_version(env)),
        (caller, old_cap_bps, cap_bps),
    );
}

fn emit_volume_fee_tiers_set(env: &Env, caller: Address, tiers: Vec<FeeTier>) {
    env.events().publish(
        (Symbol::new(env, "volume_fee_tiers_set"), event_version(env)),
        (caller, tiers),
    );
}

fn emit_pool_bet_limits_set(
    env: &Env,
    pool_id: u32,
    old_min_bet: i128,
    old_max_bet: i128,
    min_bet: i128,
    max_bet: i128,
) {
    env.events().publish(
        (
            Symbol::new(env, "pool_bet_limits_set"),
            event_version(env),
            pool_id,
        ),
        (old_min_bet, old_max_bet, min_bet, max_bet),
    );
}

fn emit_circuit_breaker_config_set(
    env: &Env,
    old_max_pool_size: i128,
    old_large_pool_threshold: i128,
    old_cooling_period_secs: u64,
    max_pool_size: i128,
    large_pool_threshold: i128,
    cooling_period_secs: u64,
) {
    env.events().publish(
        (
            Symbol::new(env, "circuit_breaker_config_set"),
            event_version(env),
        ),
        (
            old_max_pool_size,
            old_large_pool_threshold,
            old_cooling_period_secs,
            max_pool_size,
            large_pool_threshold,
            cooling_period_secs,
        ),
    );
}

fn emit_rate_limit_config_set(
    env: &Env,
    old_max_bets_per_window: u32,
    old_window_secs: u64,
    max_bets_per_window: u32,
    window_secs: u64,
) {
    env.events().publish(
        (
            Symbol::new(env, "rate_limit_config_set"),
            event_version(env),
        ),
        (
            old_max_bets_per_window,
            old_window_secs,
            max_bets_per_window,
            window_secs,
        ),
    );
}

fn emit_user_exposure_config_set(
    env: &Env,
    max_exposure_per_pool_bps: u32,
    max_bet_per_transaction: i128,
    daily_loss_limit: i128,
    weekly_loss_limit: i128,
    large_bet_cooldown_secs: u64,
    large_bet_threshold: i128,
) {
    env.events().publish(
        (
            Symbol::new(env, "user_exposure_config_set"),
            event_version(env),
        ),
        (
            max_exposure_per_pool_bps,
            max_bet_per_transaction,
            daily_loss_limit,
            weekly_loss_limit,
            large_bet_cooldown_secs,
            large_bet_threshold,
        ),
    );
}

/// #1444 — Emitted when the oracle staleness threshold is updated.
fn emit_stale_oracle_threshold_set(
    env: &Env,
    old_threshold_secs: u64,
    new_threshold_secs: u64,
) {
    env.events().publish(
        (
            Symbol::new(env, "stale_oracle_threshold_set"),
            event_version(env),
        ),
        (old_threshold_secs, new_threshold_secs),
    );
}

fn emit_user_bet_limit_exceeded(env: &Env, user: Address, pool_id: u32, amount: i128, max: i128) {
    env.events().publish(
        (
            Symbol::new(env, "user_bet_limit_exceeded"),
            event_version(env),
            user,
            pool_id,
        ),
        (amount, max),
    );
}

fn emit_user_exposure_limit_exceeded(
    env: &Env,
    user: Address,
    pool_id: u32,
    new_exposure: i128,
    max_exposure: i128,
) {
    env.events().publish(
        (
            Symbol::new(env, "user_exposure_limit_exceeded"),
            event_version(env),
            user,
            pool_id,
        ),
        (new_exposure, max_exposure),
    );
}

fn emit_user_daily_loss_limit_exceeded(
    env: &Env,
    user: Address,
    potential_loss: i128,
    limit: i128,
) {
    env.events().publish(
        (
            Symbol::new(env, "user_daily_loss_limit_exceeded"),
            event_version(env),
            user,
        ),
        (potential_loss, limit),
    );
}

fn emit_user_weekly_loss_limit_exceeded(
    env: &Env,
    user: Address,
    potential_loss: i128,
    limit: i128,
) {
    env.events().publish(
        (
            Symbol::new(env, "user_weekly_loss_limit_exceeded"),
            event_version(env),
            user,
        ),
        (potential_loss, limit),
    );
}

fn emit_user_large_bet_cooldown_active(env: &Env, user: Address, amount: i128, cooldown_secs: u64) {
    env.events().publish(
        (
            Symbol::new(env, "user_large_bet_cooldown_active"),
            event_version(env),
            user,
        ),
        (amount, cooldown_secs),
    );
}

fn emit_create_pool(env: &Env, pool_id: u32, payload: CreatePoolEvent) {
    env.events().publish(
        (Symbol::new(env, "create_pool"), event_version(env), pool_id),
        payload,
    );
}

fn emit_pool_scheduled(env: &Env, pool_id: u32, creator: Address, open_at: u64) {
    env.events().publish(
        (
            Symbol::new(env, "pool_scheduled"),
            event_version(env),
            pool_id,
        ),
        (creator, open_at),
    );
}

fn emit_scheduled_pool_activated(env: &Env, pool_id: u32, open_at: u64) {
    env.events().publish(
        (
            Symbol::new(env, "scheduled_pool_activated"),
            event_version(env),
            pool_id,
        ),
        open_at,
    );
}

fn emit_scheduled_pool_cancelled(env: &Env, pool_id: u32, creator: Address) {
    env.events().publish(
        (
            Symbol::new(env, "scheduled_pool_cancelled"),
            event_version(env),
            pool_id,
        ),
        creator,
    );
}

fn emit_pool_cooling_started(env: &Env, pool_id: u32, cooling_until: u64, new_total: i128) {
    env.events().publish(
        (
            Symbol::new(env, "pool_cooling_started"),
            event_version(env),
            pool_id,
        ),
        (cooling_until, new_total),
    );
}

fn emit_twap_updated(env: &Env, pool_id: u32, payload: TwapUpdatedEvent) {
    env.events().publish(
        (
            Symbol::new(env, "twap_updated"),
            event_version(env),
            pool_id,
        ),
        payload,
    );
}

fn emit_place_bet(env: &Env, pool_id: u32, user: Address, payload: BetEvent) {
    env.events().publish(
        (
            Symbol::new(env, "place_bet"),
            event_version(env),
            pool_id,
            user,
        ),
        payload,
    );
}

fn emit_referral_bet(env: &Env, pool_id: u32, payload: ReferralBetEvent) {
    env.events().publish(
        (
            Symbol::new(env, "referral_bet"),
            event_version(env),
            pool_id,
        ),
        payload,
    );
}

fn emit_bet_cancelled(env: &Env, pool_id: u32, user: Address, payload: BetCancelledEvent) {
    env.events().publish(
        (
            Symbol::new(env, "bet_cancelled"),
            event_version(env),
            pool_id,
            user,
        ),
        payload,
    );
}

fn emit_cancel_pool(env: &Env, pool_id: u32, payload: PoolCancelledEvent) {
    env.events().publish(
        (Symbol::new(env, "cancel_pool"), event_version(env), pool_id),
        payload,
    );
}

fn emit_pool_duration_extended(env: &Env, pool_id: u32, payload: PoolDurationExtendedEvent) {
    env.events().publish(
        (
            Symbol::new(env, "pool_duration_extended"),
            event_version(env),
            pool_id,
        ),
        payload,
    );
}

fn emit_assign_settler(env: &Env, pool_id: u32, creator: Address, settler: Address) {
    env.events().publish(
        (
            Symbol::new(env, "assign_settler"),
            event_version(env),
            pool_id,
        ),
        (creator, settler),
    );
}

fn emit_min_settlement_participants_set(env: &Env, old_min: u32, min_participants: u32) {
    env.events().publish(
        (
            Symbol::new(env, "min_settlement_participants_set"),
            event_version(env),
        ),
        (old_min, min_participants),
    );
}

fn emit_settle_pool(env: &Env, pool_id: u32, payload: SettlePoolEvent) {
    env.events().publish(
        (Symbol::new(env, "settle_pool"), event_version(env), pool_id),
        payload,
    );
}

fn emit_void_pool(env: &Env, pool_id: u32, caller: Address) {
    env.events().publish(
        (Symbol::new(env, "void_pool"), event_version(env), pool_id),
        caller,
    );
}

fn emit_claim_refund(env: &Env, pool_id: u32, user: Address, refund: i128) {
    env.events().publish(
        (
            Symbol::new(env, "claim_refund"),
            event_version(env),
            pool_id,
            user,
        ),
        refund,
    );
}

fn emit_claim_expired(env: &Env, pool_id: u32, user: Address, refund: i128) {
    env.events().publish(
        (
            Symbol::new(env, "claim_expired"),
            event_version(env),
            pool_id,
            user,
        ),
        refund,
    );
}

fn emit_refund_expired_pool(env: &Env, pool_id: u32, payload: PoolRefundedEvent) {
    env.events().publish(
        (
            Symbol::new(env, "refund_expired_pool"),
            event_version(env),
            pool_id,
        ),
        payload,
    );
}

fn emit_claim_winnings(env: &Env, pool_id: u32, user: Address, payload: ClaimEvent) {
    env.events().publish(
        (
            Symbol::new(env, "claim_winnings"),
            event_version(env),
            pool_id,
            user,
        ),
        payload,
    );
}

fn emit_claim_scheduled(env: &Env, pool_id: u32, user: Address, id: u32, claim_at: u64) {
    env.events().publish(
        (
            Symbol::new(env, "claim_scheduled"),
            event_version(env),
            pool_id,
            user,
        ),
        (id, claim_at),
    );
}

fn emit_scheduled_claim_cancelled(env: &Env, pool_id: u32, user: Address, id: u32) {
    env.events().publish(
        (
            Symbol::new(env, "scheduled_claim_cancelled"),
            event_version(env),
            pool_id,
            user,
        ),
        id,
    );
}

fn emit_scheduled_claim_executed(env: &Env, pool_id: u32, user: Address, id: u32, amount: i128) {
    env.events().publish(
        (
            Symbol::new(env, "scheduled_claim_executed"),
            event_version(env),
            pool_id,
            user,
        ),
        (id, amount),
    );
}

fn emit_treasury_withdraw_limit_set(
    env: &Env,
    max_withdrawal_per_window: i128,
    withdrawal_window_secs: u64,
) {
    env.events().publish(
        (
            Symbol::new(env, "treasury_withdraw_limit_set"),
            event_version(env),
        ),
        (max_withdrawal_per_window, withdrawal_window_secs),
    );
}

fn emit_treasury_recipient_rotated(env: &Env, current_recipient: Address, new_recipient: Address) {
    env.events().publish(
        (
            Symbol::new(env, "treasury_recipient_rotated"),
            event_version(env),
        ),
        (current_recipient, new_recipient),
    );
}

fn emit_treasury_withdrawn(env: &Env, caller: Address, treasury_recipient: Address, amount: i128) {
    env.events().publish(
        (Symbol::new(env, "treasury_withdrawn"), event_version(env)),
        (caller, treasury_recipient, amount),
    );
}

fn emit_freeze_admin_set(env: &Env, old_freeze_admin: Option<Address>, freeze_admin: Address) {
    env.events().publish(
        (Symbol::new(env, "freeze_admin_set"), event_version(env)),
        (old_freeze_admin, freeze_admin),
    );
}

fn emit_pool_paused(env: &Env, caller: Address) {
    env.events()
        .publish((Symbol::new(env, "PoolPaused"), event_version(env)), caller);
}

fn emit_pool_unpaused(env: &Env, caller: Address) {
    env.events().publish(
        (Symbol::new(env, "PoolUnpaused"), event_version(env)),
        caller,
    );
}

fn emit_admin_set(env: &Env, old_admin: Option<Address>, admin: Address) {
    env.events().publish(
        (Symbol::new(env, "admin_set"), event_version(env)),
        (old_admin, admin),
    );
}

fn emit_admin_proposed(env: &Env, proposer: Address, proposed: Address) {
    env.events().publish(
        (Symbol::new(env, "admin_proposed"), event_version(env)),
        (proposer, proposed),
    );
}

fn emit_bridge_timeout_set(env: &Env, timeout_secs: u64) {
    env.events().publish(
        (Symbol::new(env, "bridge_timeout_set"), event_version(env)),
        timeout_secs,
    );
}

fn emit_cross_chain_dispute_window_set(env: &Env, window_secs: u64) {
    env.events().publish(
        (
            Symbol::new(env, "cross_chain_dispute_window_set"),
            event_version(env),
        ),
        window_secs,
    );
}

fn emit_cross_chain_settled(env: &Env, pool_id: u32, payload: CrossChainSettlementEvent) {
    env.events().publish(
        (
            Symbol::new(env, "cross_chain_settled"),
            event_version(env),
            pool_id,
        ),
        payload,
    );
}

fn emit_dispute_window_set(env: &Env, window_secs: u64) {
    env.events().publish(
        (Symbol::new(env, "dispute_window_set"), event_version(env)),
        window_secs,
    );
}

fn emit_lp_deposit(env: &Env, pool_id: u32, user: Address, payload: LpDepositEvent) {
    env.events().publish(
        (
            Symbol::new(env, "lp_deposit"),
            event_version(env),
            pool_id,
            user,
        ),
        payload,
    );
}

fn emit_lp_fee_allocation_set(env: &Env, fee_allocation_bps: u32) {
    env.events().publish(
        (
            Symbol::new(env, "lp_fee_allocation_set"),
            event_version(env),
        ),
        fee_allocation_bps,
    );
}

fn emit_lp_reward_claimed(env: &Env, pool_id: u32, user: Address, payload: LpRewardClaimEvent) {
    env.events().publish(
        (
            Symbol::new(env, "lp_reward_claimed"),
            event_version(env),
            pool_id,
            user,
        ),
        payload,
    );
}

fn emit_lp_rewards_distributed(env: &Env, pool_id: u32, amount: i128) {
    env.events().publish(
        (
            Symbol::new(env, "lp_rewards_distributed"),
            event_version(env),
            pool_id,
        ),
        amount,
    );
}

fn emit_lp_stake_boost_set(env: &Env, boost_bps: u32) {
    env.events().publish(
        (Symbol::new(env, "lp_stake_boost_set"), event_version(env)),
        boost_bps,
    );
}

fn emit_lp_staked(env: &Env, pool_id: u32, user: Address, new_staked: i128, lock_until: u64) {
    env.events().publish(
        (
            Symbol::new(env, "lp_staked"),
            event_version(env),
            pool_id,
            user,
        ),
        (new_staked, lock_until),
    );
}

fn emit_lp_unstaked(env: &Env, pool_id: u32, user: Address, released: i128) {
    env.events().publish(
        (
            Symbol::new(env, "lp_unstaked"),
            event_version(env),
            pool_id,
            user,
        ),
        released,
    );
}

fn emit_lp_withdraw(env: &Env, pool_id: u32, user: Address, payload: LpWithdrawEvent) {
    env.events().publish(
        (
            Symbol::new(env, "lp_withdraw"),
            event_version(env),
            pool_id,
            user,
        ),
        payload,
    );
}

fn emit_mirror_created(env: &Env, pool_id: u32, payload: MirrorCreatedEvent) {
    env.events().publish(
        (
            Symbol::new(env, "mirror_created"),
            event_version(env),
            pool_id,
        ),
        payload,
    );
}

fn emit_mirror_cancelled(env: &Env, pool_id: u32, payload: MirrorCancelledEvent) {
    env.events().publish(
        (
            Symbol::new(env, "mirror_cancelled"),
            event_version(env),
            pool_id,
        ),
        payload,
    );
}

fn emit_pool_cooling_overridden(env: &Env, pool_id: u32, caller: Address) {
    env.events().publish(
        (
            Symbol::new(env, "pool_cooling_overridden"),
            event_version(env),
            pool_id,
        ),
        caller,
    );
}

fn emit_pool_created_from_template(env: &Env, template_id: u32, pool_id: u32) {
    env.events().publish(
        (
            Symbol::new(env, "pool_created_from_template"),
            event_version(env),
            template_id,
            pool_id,
        ),
        (),
    );
}

/// #1860 — Dedicated event payload emitted when a pool enters `Disputed`.
#[derive(Clone, PartialEq, Debug)]
#[contracttype]
pub struct PoolDisputedEvent {
    pub pool_id: u32,
    pub disputer: Address,
    pub disputed_outcome: u32,
    pub timestamp: u64,
    pub ledger_sequence: u32,
}

fn emit_pool_disputed(env: &Env, pool_id: u32, caller: Address, disputed_outcome: u32) {
    env.events().publish(
        (
            Symbol::new(env, "pool_disputed"),
            event_version(env),
            pool_id,
        ),
        PoolDisputedEvent {
            pool_id,
            disputer: caller,
            disputed_outcome,
            timestamp: env.ledger().timestamp(),
            ledger_sequence: env.ledger().sequence(),
        },
    );
}

/// #1416 — Publish the `resolution_finalized` domain event.
fn emit_resolution_finalized(
    env: &Env,
    pool_id: u32,
    winning_outcome: u32,
    finalizer: Option<Address>,
    auto: bool,
) {
    env.events().publish(
        (
            Symbol::new(env, "resolution_finalized"),
            event_version(env),
            pool_id,
        ),
        ResolutionFinalizedEvent {
            pool_id,
            winning_outcome,
            finalizer,
            auto,
        },
    );
}

/// #1416 — Publish the `resolution_challenged` domain event.
fn emit_resolution_challenged(
    env: &Env,
    pool_id: u32,
    challenger: Address,
    disputed_outcome: u32,
    timestamp: u64,
) {
    env.events().publish(
        (
            Symbol::new(env, "resolution_challenged"),
            event_version(env),
            pool_id,
        ),
        ResolutionChallengedEvent {
            pool_id,
            challenger,
            disputed_outcome,
            timestamp,
        },
    );
}

fn emit_pool_ext_metadata_set(env: &Env, pool_id: u32, creator: Address) {
    env.events().publish(
        (
            Symbol::new(env, "pool_ext_metadata_set"),
            event_version(env),
            pool_id,
        ),
        creator,
    );
}

fn emit_pool_frozen(env: &Env, pool_id: u32, caller: Address) {
    env.events().publish(
        (Symbol::new(env, "pool_frozen"), event_version(env), pool_id),
        caller,
    );
}

fn emit_pool_metadata_cleared(env: &Env, pool_id: u32, creator: Address) {
    env.events().publish(
        (
            Symbol::new(env, "pool_metadata_cleared"),
            event_version(env),
            pool_id,
        ),
        creator,
    );
}

fn emit_pool_metadata_set(env: &Env, pool_id: u32, uri: String) {
    env.events().publish(
        (
            Symbol::new(env, "pool_metadata_set"),
            event_version(env),
            pool_id,
        ),
        uri,
    );
}

fn emit_pool_template_created(env: &Env, template_id: u32, title: String) {
    env.events().publish(
        (
            Symbol::new(env, "pool_template_created"),
            event_version(env),
            template_id,
        ),
        title,
    );
}

fn emit_pool_template_deleted(env: &Env, template_id: u32) {
    env.events().publish(
        (
            Symbol::new(env, "pool_template_deleted"),
            event_version(env),
            template_id,
        ),
        (),
    );
}

fn emit_pool_template_updated(env: &Env, template_id: u32, title: String) {
    env.events().publish(
        (
            Symbol::new(env, "pool_template_updated"),
            event_version(env),
            template_id,
        ),
        title,
    );
}

fn emit_pool_token_bet_limits_set(
    env: &Env,
    pool_id: u32,
    token: Address,
    old_min: i128,
    old_max: i128,
    min_bet: i128,
    max_bet: i128,
) {
    env.events().publish(
        (
            Symbol::new(env, "pool_token_bet_limits_set"),
            event_version(env),
            pool_id,
            token,
        ),
        (old_min, old_max, min_bet, max_bet),
    );
}

/// #1309 — Publishes the `Frozen -> Open` transition.
///
/// `trigger` disambiguates the administrative path from the automatic
/// cooling-period path; without it both emitted an identical event carrying
/// only a caller address, so the thaw was attributed to a random bettor.
fn emit_pool_unfrozen(
    env: &Env,
    pool_id: u32,
    actor: Address,
    trigger: UnfreezeTrigger,
    had_cooling_deadline: bool,
) {
    env.events().publish(
        (
            Symbol::new(env, "pool_unfrozen"),
            event_version(env),
            pool_id,
        ),
        PoolUnfrozenEvent {
            actor,
            trigger,
            had_cooling_deadline,
        },
    );
}

/// #1449 — Publishes the `MarketPaused` domain event when a market is paused/frozen.
fn emit_market_paused(env: &Env, market_id: u32, actor: Address, timestamp: u64) {
    env.events().publish(
        (
            Symbol::new(env, "MarketPaused"),
            event_version(env),
            market_id,
        ),
        MarketPausedEvent {
            market_id,
            actor,
            timestamp,
        },
    );
}

/// #1449 — Publishes the `MarketUnpaused` domain event when a market is unpaused/resumed.
fn emit_market_unpaused(env: &Env, market_id: u32, actor: Address, timestamp: u64) {
    env.events().publish(
        (
            Symbol::new(env, "MarketUnpaused"),
            event_version(env),
            market_id,
        ),
        MarketUnpausedEvent {
            market_id,
            actor,
            timestamp,
        },
    );
}

fn emit_referral_bps_set(env: &Env, caller: Address, old_bps: u32, bps: u32) {
    env.events().publish(
        (Symbol::new(env, "referral_bps_set"), event_version(env)),
        (caller, old_bps, bps),
    );
}

fn emit_referral_reward_claimed(env: &Env, payload: ReferralRewardClaimedEvent) {
    env.events().publish(
        (
            Symbol::new(env, "referral_reward_claimed"),
            event_version(env),
        ),
        payload,
    );
}

fn emit_token_rate_set(env: &Env, token: Address, old_rate: Option<i128>, rate_bps: i128) {
    env.events().publish(
        (Symbol::new(env, "token_rate_set"), event_version(env)),
        (token, old_rate, rate_bps),
    );
}

fn emit_tokens_rescued(env: &Env, token: Address, to: Address, amount: i128) {
    env.events().publish(
        (Symbol::new(env, "tokens_rescued"), event_version(env)),
        (token, to, amount),
    );
}

fn emit_webhook_registered(env: &Env, url: String, event_types_len: u32) {
    env.events().publish(
        (Symbol::new(env, "webhook_registered"), event_version(env)),
        (url, event_types_len),
    );
}

fn emit_webhook_unregistered(env: &Env, url: String) {
    env.events().publish(
        (Symbol::new(env, "webhook_unregistered"), event_version(env)),
        url,
    );
}

fn emit_contract_paused(env: &Env, caller: Address) {
    env.events().publish(
        (Symbol::new(env, "contract_paused"), event_version(env)),
        caller,
    );
}

fn emit_contract_unpaused(env: &Env, caller: Address) {
    env.events().publish(
        (Symbol::new(env, "contract_unpaused"), event_version(env)),
        caller,
    );
}

pub const CONTRACT_STATE_VERSION: &str = "v1";

/// Build the schema-version `Symbol` used as topic position 1 on every event.
fn event_version(env: &Env) -> Symbol {
    Symbol::new(env, EVENT_SCHEMA_VERSION)
}

fn pool_status_code(status: &PoolStatus) -> u32 {
    match status {
        PoolStatus::Open => 0,
        PoolStatus::Settled(_) => 1,
        PoolStatus::Voided => 2,
        PoolStatus::Frozen => 3,
        PoolStatus::Disputed => 4,
        PoolStatus::Cancelled => 5,
        PoolStatus::Scheduled(_) => 6,
        PoolStatus::ResolutionPending(_) => 7,
    }
}

/// #1621 — Emit one normalized, indexable event for every persisted market
/// lifecycle transition. The four topics are event name, schema version,
/// pool id, and action; the payload carries the before/after states.
fn emit_market_lifecycle(
    env: &Env,
    pool_id: u32,
    action: &str,
    previous_status: Option<PoolStatus>,
    current_status: PoolStatus,
    actor: Option<Address>,
) {
    let action_symbol = Symbol::new(env, action);
    env.events().publish(
        (
            Symbol::new(env, "market_lifecycle"),
            event_version(env),
            pool_id,
            action_symbol.clone(),
        ),
        MarketLifecycleEvent {
            action: action_symbol,
            previous_status: previous_status.as_ref().map(pool_status_code),
            current_status,
            actor,
            timestamp: env.ledger().timestamp(),
        },
    );
}

// Recommended dispute-window duration (7 days). Used as the default for the
// cross-chain dispute window. For regular pools the dispute window defaults to
// 0 (immediately final); the freeze admin enables it via `set_dispute_window`.
const DISPUTE_WINDOW_SECS: u64 = 7 * 24 * 3600;

// Precision multiplier for LP fee-per-share accumulator (avoids rounding to zero)
const LP_PRECISION: i128 = 1_000_000_000;

#[derive(Clone)]
#[contracttype]
pub enum DataKey {
    Admin,
    Pool(u32),
    UserBet(u32, Address),
    PoolOutcomes(u32),
    PoolOutcomeTotals(u32),
    UserOutcomeBets(u32, Address),
    PoolMetadata(u32),
    PoolTemplate(u32),
    PoolTemplateCounter,
    PoolCounter,
    Token,
    Treasury,
    /// Per-token treasury balance ledger.
    TreasuryToken(Address),
    TreasuryRecipient,
    FeeRate,
    FeeRecipient,
    DelegatedSettler(u32),
    FreezeAdmin,
    /// Per-pool minimum bet amount (in raw token units / i128).
    ///
    /// When absent, defaults to `DEFAULT_MIN_BET_STROOPS`.
    PoolMinBet(u32),
    /// Per-pool maximum bet amount (in raw token units / i128).
    ///
    /// When absent, defaults to `DEFAULT_MAX_BET_STROOPS`.
    /// A value of `0` is treated as "no maximum" in `place_bet`.
    PoolMaxBet(u32),
    /// #179 — per-pool creation fee in stroops. Set by the admin via
    /// `set_creation_fee`; defaults to 0 (no fee) when absent.
    CreationFee,
    /// Per-address creation-fee exemption flag. When present and `true`, the
    /// account is not charged the creation fee in `create_pool_internal`. Set
    /// by the treasury recipient via `set_creation_fee_exemption`.
    CreationFeeExempt(Address),
    /// #167 — protocol fee in basis points. Set by the treasury recipient via
    /// `set_protocol_fee`; defaults to 200 (2%) when absent.
    ProtocolFee,
    /// Maximum protocol fee accepted by governance setters. Missing values
    /// retain the 1,000 bps compatibility ceiling for existing deployments.
    ProtocolFeeCap,
    /// #158 — per-pool claim / payout progress for winner claims.
    PoolPayoutState(u32),
    /// #195 — floor(bps × pool volume) protocol fee for this market (set at settlement).
    PoolSettlementProtocolFee(u32),
    /// #195 — running total credited to aggregate `Treasury` from this pool (fee + dust).
    PoolTreasuryCredited(u32),
    /// #1706 — contract-wide ceiling on the cumulative protocol fee that may be
    /// credited to the treasury from a single market. `0` (the default) disables
    /// the cap. Set by the treasury recipient via `set_protocol_fee_per_market_cap`.
    ProtocolFeePerMarketCap,
    /// #191 — contract state schema version stored on-chain for compatibility checks.
    ContractVersion,
    /// #1400 — Pending admin address staged by `propose_admin`, consumed by `accept_admin`.
    PendingAdmin,
    /// #635 — template that was used to create this pool, if any.
    PoolTemplateId(u32),
    /// #176 — who triggered settlement for this pool (Creator or Operator).
    PoolSettlementSource(u32),
    /// Pre-dispute status stored prior to pool dispute transition.
    PoolPreDisputeStatus(u32),
    /// #1407 — Outcome index that was under dispute when the pool was marked Disputed.
    PoolDisputedOutcome(u32),
    /// Maximum allowed total pool size. 0 disables the cap.
    MaxPoolSize,
    /// Threshold at/above which the pool enters automatic cooling. 0 disables.
    LargePoolThreshold,
    /// Cooling duration (seconds) applied when threshold is reached.
    LargePoolCoolingPeriodSecs,
    /// #1036 — Snapshotted maximum total pool size for a specific pool.
    PoolMaxPoolSize(u32),
    /// #1036 — Snapshotted large-pool cooling threshold for a specific pool.
    PoolLargePoolThreshold(u32),
    /// #1036 — Snapshotted large-pool cooling duration for a specific pool.
    PoolLargePoolCoolingPeriod(u32),
    /// #1038 — Count of active/created pools referencing this template.
    TemplateUsageCount(u32),
    /// If present and in the future, pool is in mandatory cooling period.
    PoolCoolingUntil(u32),
    /// Max bets allowed per wallet within rate-limit window. 0 disables.
    RateLimitMaxBetsPerWindow,
    /// Rate-limit window length in seconds. 0 disables.
    RateLimitWindowSecs,
    /// Per-wallet rate-limit usage state.
    WalletRateLimit(Address),
    /// #350 — Whether the contract is paused for non-admin operations.
    Paused,
    /// #355 — Stored params for a scheduled pool awaiting activation.
    ScheduledPool(u32),
    /// #358 — Auto-incrementing scheduled claim id.
    ScheduledClaimCounter,
    /// #358 — Pending/cancelled/executed delayed claim entry.
    ScheduledClaim(u32),
    /// #358 — Prevent duplicate pending delayed claims per user/pool.
    ScheduledClaimByUserPool(u32, Address),
    /// #363 — Max treasury withdrawal in a configured time window. 0 disables.
    TreasuryWithdrawalMaxPerWindow,
    /// #363 — Treasury withdrawal rate-limit window length. 0 disables.
    TreasuryWithdrawalWindowSecs,
    /// #363 — Current treasury withdrawal rate-limit usage state.
    TreasuryWithdrawalState,
    /// List of all bettor addresses in a pool.
    PoolBettors(u32),
    /// Cancellation refund cursor for batched refunds in cancel_pool.
    CancelRefundCursor(u32),
    /// Contract-wide cumulative betting volume across all pools, incremented by
    /// the bet amount on every `place_bet`. Read via `get_total_contract_volume`.
    TotalContractVolume,
    /// TWAP cumulative state per (pool, outcome).
    TwapState(u32, u32),
    /// Historical TWAP snapshots per (pool, outcome) for period lookback.
    TwapSnapshots(u32, u32),
    /// Per-pool TWAP lookback period in seconds. Defaults to `DEFAULT_TWAP_PERIOD_SECS`.
    PoolTwapPeriod(u32),
    /// Optional volume-based protocol fee tiers (`Vec<FeeTier>`). When absent or
    /// empty, the flat `ProtocolFee` applies. Set via `set_volume_fee_tiers`.
    VolumeFeeTiers,
    /// Protocol fee in basis points fixed for a pool at settlement when fee
    /// tiers are configured. Read by claim/preview so the deducted fee matches
    /// the tier resolved at settlement. Absent for pools settled under the flat
    /// fee (those fall back to the live `ProtocolFee`).
    PoolFeeBps(u32),
    /// Minimum number of participants a pool must have before it can be settled.
    /// Set by the treasury recipient; defaults to `DEFAULT_MIN_SETTLEMENT_PARTICIPANTS`.
    MinSettlementParticipants,
    /// #396 — Registered off-chain notification webhooks (Vec<Webhook>).
    Webhooks,
    /// #481 — Ordered list of token addresses accepted by a multi-asset pool.
    /// Absent for single-asset pools. Presence of this key marks the pool as
    /// multi-asset (together with `PoolIsMultiAsset`).
    PoolAllowedTokens(u32),
    /// #481 — Boolean flag set to `true` for multi-asset pools. Checked by
    /// `claim_winnings_internal` to redirect callers to `claim_multi_asset_winnings`.
    PoolIsMultiAsset(u32),
    /// #481 — Exchange rate for a token relative to the base token, in basis
    /// points. Rate convention: 1 bet-token = rate_bps / 10_000 base-tokens.
    /// Example: rate_bps = 5_000 means 1 alt-token is worth 0.5 base tokens.
    /// Set by the treasury recipient via `set_token_exchange_rate`.
    TokenExchangeRate(Address),
    /// #481 — Cumulative amount deposited into a multi-asset pool in a specific
    /// token (in that token's own units, not normalized). Used at claim time to
    /// compute per-token payouts and fees.
    PoolTokenDeposit(u32, Address),
    /// #481 — Per-pool, per-token minimum bet amount (in that token's own units).
    PoolTokenMinBet(u32, Address),
    /// #481 — Per-pool, per-token maximum bet amount (in that token's own units).
    /// A value of 0 means no upper limit.
    PoolTokenMaxBet(u32, Address),
    /// #481 — Fee owed per token for a multi-asset pool, populated on the first
    /// `claim_multi_asset_winnings` call. Treasury collects it via
    /// `collect_multi_asset_fees`.
    PoolTokenFeePending(u32, Address),
    /// Snapshotted exchange rate for pending fee per (pool, token) at fee accrual time.
    PoolTokenFeePendingRate(u32, Address),
    /// #420 — Referral reward basis points (shared from protocol fee).
    ReferralBps,
    /// #420 — Accumulated referral rewards balance per referrer address.
    ReferralBalance(Address),
    /// #420 — Total volume generated through referrals across all referrers.
    TotalReferralVolume,
    /// #1271 — Sum of all outstanding ReferralBalance entries. Incremented when
    /// a reward is credited and decremented when it is claimed, so rescue_tokens
    /// can treat the aggregate as a liability.
    TotalPendingReferralRewards,
    /// #1232 — Cumulative amount already paid out of a multi-asset pool in a
    /// specific token (in that token's own units). Recorded so the final-claim
    /// dust sweep can bound itself to the settling pool's own remainder instead
    /// of reading the contract-wide balance, which includes every other pool's
    /// escrow.
    PoolTokenPaidOut(u32, Address),
    /// Cumulative total winnings claimed by a user across all pools.
    UserTotalClaimed(Address),
    /// Claim history entries for a user (capped ring buffer).
    UserClaimHistory(Address),
    /// #625 — Pending rescue request waiting out the 24-hour timelock.
    /// Value: (token: Address, to: Address, amount: i128, not_before: u64)
    PendingRescue,
    /// #716 — Cross-chain mirror configuration for a pool.
    PoolMirror(u32),
    /// #716 — Mapping from unified pool ID to source chain pool.
    MirrorByUnifiedId(u32),
    /// #716 — Auto-incrementing unified pool ID counter.
    UnifiedPoolCounter,
    /// #716 — Bridge timeout in seconds for cross-chain settlements.
    BridgeTimeout,
    /// #716 — Dispute window for cross-chain settlements (seconds).
    CrossChainDisputeWindow,
    /// #714 — Per-pool LP position for a user (shares + reward debt).
    LpPosition(u32, Address),
    /// #714 — Total LP shares minted for a pool.
    LpTotalShares(u32),
    /// #714 — Total liquidity deposited by LPs into a pool.
    LpTotalLiquidity(u32),
    /// #714 — Cumulative fee-per-share accumulator (scaled by LP_PRECISION).
    LpFeePerShare(u32),
    /// #714 — Percentage of protocol fees allocated to LP rewards (basis points).
    LpFeeAllocationBps,
    /// #714 — Per-pool accumulated LP reward pool (unclaimed fees).
    LpRewardPool(u32),
    /// #807 — Rounding remainder from fee-per-share updates (scaled: amount * LP_PRECISION + prior dust).
    LpRewardDust(u32),
    /// #714 — Optional time-locked LP stake for bonus multiplier.
    LpStake(u32, Address),
    /// #714 — Bonus multiplier for time-locked LP staking (basis points, 10000 = 1x).
    LpStakeBoostBps,
    /// Dispute window for local pools (seconds).
    DisputeWindow,
    /// Record of settlement timestamp for enforcing local dispute window.
    PoolSettlementTime(u32),
    /// #725 — Extended, structured metadata for a pool.
    PoolExtMetadata(u32),
    /// #705 — Total exposure (outstanding bets) for a user in a specific pool.
    UserExposurePerPool(Address, u32),
    /// #1404 — Cumulative normalised stake for a user per token per pool.
    /// Used to enforce per-token max-bet limits across multiple calls.
    UserTokenExposure(u32, Address, Address),
    /// #705 — Max exposure per pool as percentage of pool volume (basis points).
    /// e.g., 1000 = 10% of pool volume. 0 disables the cap.
    UserMaxExposurePerPoolBps,
    /// #705 — Max bet size per transaction in stroops. 0 disables the cap.
    UserMaxBetPerTransaction,
    /// #705 — Max daily loss per wallet in stroops. 0 disables the limit.
    UserDailyLossLimit,
    /// #705 — Daily loss tracking window in seconds (default: 86400 = 1 day).
    UserDailyLossWindowSecs,
    /// #705 — Max weekly loss per wallet in stroops. 0 disables the limit.
    UserWeeklyLossLimit,
    /// #705 — Weekly loss tracking window in seconds (default: 604800 = 7 days).
    UserWeeklyLossWindowSecs,
    /// #705 — Per-wallet daily loss state tracking.
    UserDailyLossState(Address),
    /// #705 — Per-wallet weekly loss state tracking.
    UserWeeklyLossState(Address),
    /// #705 — Cooldown (seconds) between large bets from the same wallet.
    UserLargeBetCooldownSecs,
    /// #705 — Threshold (stroops) above which cooldown applies.
    UserLargeBetThreshold,

    LastLargeBetTimestamp(Address, u32),
    PoolCategory(u32),
    PoolTags(u32),
    /// #1257 — Resume cursor for `refund_expired_pool` batched sweep.
    /// Stores the index of the next bettor to refund so the sweep can be
    /// continued across multiple transactions for large pools.
    PoolExpiredRefundCursor(u32),
    /// #1413 — Snapshot of the per-pool bet limits in force when a user's
    /// position in the pool was last opened or added to. `cancel_bet` re-checks
    /// the remaining stake against these limits so a later
    /// `set_pool_bet_limits` change only applies to bets placed afterwards.
    UserBetLimits(u32, Address),
    /// #1414 — Monotonic count of claim-history entries ever appended for a
    /// user, including entries dropped by the retention cap. Lets
    /// `get_user_claim_history` page by a stable absolute sequence offset
    /// instead of a raw storage index that shifts when old entries are trimmed.
    UserClaimHistorySeq(Address),
    /// #1416 — Deadline (ledger timestamp) after which a `ResolutionPending`
    /// pool can be finalized to `Settled`. Set at settlement time to
    /// `settlement_time + dispute_window`.
    PoolResolutionDeadline(u32),
    /// #1416 — Recorded challenges against a pending resolution. Stores a
    /// `Vec<Challenge>` so the UI and indexers can display who challenged and
    /// when. Each entry is appended when [`dispute_pool`](Self::dispute_pool) is
    /// called on a `ResolutionPending` pool.
    PoolChallenges(u32),
    /// Accepted (round, reporter) for the pool's oracle-driven settlement.
    OracleReport(u32),
    /// #1679 — Per-pool per-user exposure cap in raw base-token units. `0` disables the cap.
    PoolPositionCap(u32),
    /// #1444 — Configurable maximum age, in seconds, of the last oracle update
    /// accepted at settlement. `0` disables the check.
    StaleOracleThresholdSecs,
    /// #1444 — Ledger timestamp of the last oracle/TWAP refresh for a pool.
    OracleLastUpdated(u32),
    /// Monotonic sequence for the admin audit log.
    AuditSeq,
    /// A single admin-action audit record.
    AuditRecord(u64),
}

// #189 — TTL bump policy for persistent storage entries.
// Ledger closes every ~5 seconds on Stellar mainnet: 17,280 ledgers ≈ 1 day.
// Active pool records and user positions are extended to POOL_BUMP_TARGET
// whenever their remaining TTL falls below POOL_BUMP_THRESHOLD.
//
// Assumption: active pools and user positions must survive at least until the
// pool is settled and all participants have claimed. 30 days is a safe upper
// bound for most markets; operators running longer markets should call
// bump-only maintenance transactions before the threshold is reached.
const LEDGERS_PER_DAY: u32 = 17_280;
const POOL_BUMP_TARGET: u32 = LEDGERS_PER_DAY * 30; // extend to 30 days
const POOL_BUMP_THRESHOLD: u32 = LEDGERS_PER_DAY * 25; // trigger bump when < 25 days remain

/// #167 — Protocol fee bounds in basis points.
/// Minimum fee: 0 (0%) — no fee floor, allows fee-free operation.
/// Maximum fee: 1000 (10%) — protects users from excessive fees.
/// Default fee: 200 (2%) — matches the original hard-coded value.
const PROTOCOL_FEE_MIN_BPS: u32 = 0;
const PROTOCOL_FEE_MAX_BPS: u32 = 1000;
const PROTOCOL_FEE_DEFAULT_BPS: u32 = 200;

fn protocol_fee_cap_bps(env: &Env) -> u32 {
    let persistent = env.storage().persistent();
    if persistent.has(&DataKey::ProtocolFeeCap) {
        persistent.extend_ttl(
            &DataKey::ProtocolFeeCap,
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
    }
    persistent
        .get::<_, u32>(&DataKey::ProtocolFeeCap)
        .unwrap_or(PROTOCOL_FEE_MAX_BPS)
}

/// #1706 — Read the configured per-market cumulative protocol-fee cap. A
/// value of `0` means the cap is disabled and fees accrue without a market
/// ceiling.
fn protocol_fee_per_market_cap(env: &Env) -> i128 {
    env.storage()
        .persistent()
        .get::<_, i128>(&DataKey::ProtocolFeePerMarketCap)
        .unwrap_or(DEFAULT_PROTOCOL_FEE_PER_MARKET_CAP)
}

/// #1706 — Clamp a proposed treasury credit so cumulative fees for a market
/// never exceed the configured per-market cap. Returns the amount that may
/// actually be credited (`<= requested`). When the cap is disabled (`0`) the
/// requested amount is returned unchanged.
fn clamp_market_fee_credit(env: &Env, pool_id: u32, requested: i128) -> i128 {
    if requested <= 0 {
        return requested;
    }
    let cap = protocol_fee_per_market_cap(env);
    if cap == 0 {
        return requested;
    }
    let credited: i128 = env
        .storage()
        .persistent()
        .get(&DataKey::PoolTreasuryCredited(pool_id))
        .unwrap_or(0);
    if credited >= cap {
        return 0;
    }
    let remaining = cap - credited;
    if requested > remaining {
        remaining
    } else {
        requested
    }
}

/// Maximum bet fee rate in basis points. Matches the protocol fee cap so that
/// a privileged key cannot silently confiscate an outsized share of bets.
const BET_FEE_MAX_BPS: u32 = 1000;

/// Maximum number of bettors processed in a single `cancel_pool` /
/// `refund_expired_pool` transaction. When there are more bettors than the
/// batch size the function returns after persisting a cursor so the next call
/// continues where it left off.
const CANCEL_REFUND_BATCH_SIZE: u32 = 50;

/// Maximum number of volume-based fee tiers accepted by `set_volume_fee_tiers`.
const MAX_FEE_TIERS: u32 = 5;
/// #1622 — Maximum number of operations processed by a batch call.
const MAX_BATCH_OPERATIONS: u32 = 20;
/// #1622 — Maximum distinct token addresses accepted by a multi-asset pool.
const MAX_ALLOWED_TOKENS: u32 = 10;

/// Default minimum participant count required to settle a pool. A value of 1
/// preserves the historical behaviour of allowing any pool with at least one
/// bettor to settle while blocking settlement of completely empty pools.
const DEFAULT_MIN_SETTLEMENT_PARTICIPANTS: u32 = 1;

/// #396 — Maximum webhooks that can be registered per contract instance.
const MAX_WEBHOOKS: u32 = 10;
/// #396 — Maximum byte length for a webhook URL.
const MAX_WEBHOOK_URL_LENGTH: u32 = 512;
/// #1622 — Maximum number of event filters accepted by one webhook.
const MAX_WEBHOOK_EVENT_TYPES: u32 = 5;

/// #151 — Minimum pool lifetime in seconds (matches `web/docs/POOL_DURATION.md`).
const MIN_POOL_DURATION_SECS: u64 = 300;
/// #151 / #570 — Maximum pool lifetime in seconds (~1 year / 365 days). Matches web validators and tests.
const MAX_POOL_DURATION_SECS: u64 = 31_536_000;
/// #1414 — Maximum claim-history entries retained per user. Older entries are
/// dropped from the front once this cap is reached.
const MAX_USER_CLAIM_HISTORY: u32 = 50;
/// #570 — Maximum duration a single `extend_pool_duration` call may add (30 days).
///
/// The total-lifetime cap (`MAX_POOL_DURATION_SECS`) already bounds how far a
/// pool can be pushed out overall; this per-call cap additionally bounds how
/// far it can jump at once, so bettors are never surprised by a single
/// multi-month extension of a market they have funds locked in.
const MAX_EXTENSION_SECS: u64 = 30 * 24 * 3600;
/// #570 — Minimum creator deposit in stroops (1 XLM).
pub const MIN_CREATOR_DEPOSIT: i128 = 10_000_000;

/// #154 — Maximum length for pool title in bytes.
const MAX_TITLE_LENGTH: u32 = 100;
/// #154 — Maximum length for pool description in bytes.
const MAX_DESCRIPTION_LENGTH: u32 = 1_000;
/// #154 — Maximum length for pool outcome labels in bytes.
const MAX_OUTCOME_LENGTH: u32 = 50;
const MIN_OUTCOME_COUNT: u32 = 2;
/// #634 — Hard upper bound on outcomes per pool. Prevents gas exhaustion from
/// unbounded storage writes and iteration in place_bet / settlement paths.
/// Raising this requires auditing all loops that iterate over outcomes.
const MAX_OUTCOME_COUNT: u32 = 20;
const MAX_METADATA_URI_LENGTH: u32 = 256;
const MAX_SCHEDULE_POOL_HORIZON_SECS: u64 = 30 * 24 * 60 * 60;
const SCHEDULED_CLAIM_EXECUTION_CAP: u32 = 10;
/// #1236 — Hard cap on ids scanned per `execute_scheduled_claims` call.
/// The execution cap alone doesn't bound work: entries that fail (frozen
/// pool, unsettled, etc.) are skipped without counting toward it, so a run
/// of permanently-failing ids let the scan continue unbounded. This bounds
/// the scan independently of how many claims actually succeed.
const SCHEDULED_CLAIM_SCAN_CAP: u32 = 200;

/// Contract-wide minimum bet amount (1 stroop).
const MIN_BET_AMOUNT: i128 = 1;

/// Default per-pool minimum bet: 0 (no minimum past the contract-wide floor).
///
/// Admin/treasury can set explicit limits per pool. When absent, we
/// intentionally avoid enforcing UI-level constraints so existing pools /
/// contract tests keep working.
const DEFAULT_MIN_BET_STROOPS: i128 = 0;
/// Default per-pool maximum bet: 0 (no maximum).
const DEFAULT_MAX_BET_STROOPS: i128 = 0;
/// Default absolute cap for a pool total (A+B). 0 means "no cap".
const DEFAULT_MAX_POOL_SIZE_STROOPS: i128 = 0;
/// Default threshold for triggering automatic cooling. 0 means disabled.
const DEFAULT_LARGE_POOL_THRESHOLD_STROOPS: i128 = 0;
/// Default cooling duration for large pools.
const DEFAULT_LARGE_POOL_COOLING_PERIOD_SECS: u64 = 0;
/// Default TWAP lookback period: 1 hour.
pub const DEFAULT_TWAP_PERIOD_SECS: u64 = 3_600;
/// Minimum time between TWAP snapshots for a given pool/outcome.
pub const MIN_UPDATE_INTERVAL: u64 = 60;

/// #1444 — Default oracle staleness threshold: 0 (disabled). Set via
/// `set_stale_oracle_threshold` by the treasury recipient.
const DEFAULT_STALE_ORACLE_THRESHOLD_SECS: u64 = 0;

/// #1706 — Default per-market cumulative protocol-fee cap in stroops. `0`
/// disables the cap, preserving the pre-feature behaviour where fees accrue
/// without a market-level ceiling. Set via `set_protocol_fee_per_market_cap`.
const DEFAULT_PROTOCOL_FEE_PER_MARKET_CAP: i128 = 0;

pub const GRACE_PERIOD_SECS: u64 = 7 * 24 * 60 * 60; // 7 days grace period for refunds

/// Odds are represented in basis points: 10_000 = 100%.
pub const ODDS_SCALE: i128 = 10_000;
const MAX_TWAP_SNAPSHOTS: u32 = 64;

/// #156 — Typed contract error model. Replaces string panics for all failure
/// paths so SDK consumers can match on a stable error code rather than parsing
/// panic strings, and so error compatibility is preserved across upgrades.
#[contracterror]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub enum ContractError {
    AlreadyInitialized = 1,
    NotInitialized = 2,
    Unauthorized = 3,
    FeeOutOfBounds = 4,
    InvalidBetAmount = 5,
    InvalidOutcome = 6,
    PoolExpired = 7,
    PoolNotExpired = 8,
    PoolNotFound = 9,
    PoolNotOpen = 10,
    PoolAlreadySettled = 11,
    PoolAlreadyVoided = 12,
    // (reserved — removed variant)
    _Reserved13 = 13,
    // (reserved — removed variant)
    _Reserved14 = 14,
    PoolIsCancelled = 15,
    PoolIsFrozen = 16,
    PoolIsDisputed = 17,
    PoolNotSettled = 18,
    PoolNotFrozenOrDisputed = 19,
    // (reserved — removed variant)
    _Reserved20 = 20,
    PoolCannotBeVoided = 21,
    PoolMustBeSettledToDispute = 22,
    NoBetFound = 23,
    NothingToRefund = 24,
    NoWinningsToClaim = 25,
    InsufficientTreasuryBalance = 26,
    InvalidWithdrawalAmount = 27,
    FreezeAdminNotSet = 28,
    TitleEmpty = 29,
    TitleTooLong = 30,
    DescriptionEmpty = 31,
    DescriptionTooLong = 32,
    OutcomeEmpty = 33,
    OutcomeTooLong = 34,
    DuplicateOutcomeLabels = 35,
    DurationTooShort = 36,
    DurationTooLong = 37,
    FeeMustBeNonNegative = 38,
    StringWhitespaceOnly = 39,
    ExpiryOverflow = 40,
    PoolTotalOverflow = 41,
    UserBetOverflow = 42,
    TreasuryOverflow = 43,
    // (reserved — removed variant)
    _Reserved44 = 44,
    // (reserved — removed variant)
    _Reserved45 = 45,
    PoolSizeLimitExceeded = 46,
    InvalidCoolingPeriod = 47,
    InvalidRateLimitConfig = 48,
    RateLimitExceeded = 49,
    ContractPaused = 50,
    InsufficientParticipants = 51,
    WebhookLimitReached = 52,
    InvalidWebhookUrl = 53,
    WebhookNotFound = 54,
    /// No collateral was supplied, or the token is not approved for this market.
    UnsupportedToken = 55,
    /// #481 — No exchange rate is set for this token; admin must call
    /// `set_token_exchange_rate` before it can be used in a multi-asset pool.
    ExchangeRateNotSet = 56,
    /// #481 — The pool is multi-asset; callers must use
    /// `claim_multi_asset_winnings` instead of `claim_winnings`.
    MultiAssetClaimRequired = 57,
    /// Bet amount is below the pool's minimum bet limit.
    BetBelowMinBet = 58,
    /// Bet amount is above the pool's maximum bet limit.
    BetAboveMaxBet = 59,
    /// User has no winning bets to claim.
    NoWinningBets = 60,
    /// Referrer cannot refer themselves.
    SelfReferral = 61,
    /// No referral rewards available to claim.
    NoReferralRewards = 62,
    /// Referrer cannot be the contract address.
    InvalidReferrer = 999,
    /// Pool grace period has not expired yet.
    PoolNotExpiredGracePeriod = 63,
    /// Computed pool deadline is not in the future.
    DeadlineInPast = 64,
    /// Creator deposit is below the minimum required at pool creation.
    InsufficientCreatorDeposit = 65,
    /// #634 — Outcome count exceeds the hard upper bound.
    TooManyOutcomes = 66,
    /// A duplicate token was provided in the allowed-token list.
    DuplicateToken = 67,
    /// A scheduled claim is not yet due for execution.
    ScheduledClaimNotDue = 68,
    /// #716 — Pool mirror already exists.
    MirrorAlreadyExists = 69,
    /// #716 — No mirror found for this pool.
    MirrorNotFound = 70,
    /// #716 — Source chain settlement not verified.
    SourceSettlementNotVerified = 71,
    /// #716 — Bridge timeout exceeded.
    BridgeTimeoutExceeded = 72,
    /// #714 — LP deposit amount must be positive.
    InvalidLpAmount = 73,
    /// #714 — Insufficient LP shares for withdrawal.
    InsufficientLpShares = 74,
    /// #714 — No LP rewards available to claim.
    NoLpRewards = 75,
    /// #714 — LP stake is still locked; cannot unstake before lock expires.
    LpStakeLocked = 76,
    /// #714 — No active LP stake found.
    NoLpStake = 77,
    /// Dispute window has expired.
    DisputeWindowExpired = 78,
    BetExceedsMaxBetPerTx = 79,
    ExposureLimitExceeded = 80,
    DailyLossLimitExceeded = 81,
    WeeklyLossLimitExceeded = 82,
    CreatorCannotBet = 83,
    InvalidDepositDeadline = 84,
    DepositDeadlinePassed = 85,
    LargeBetCooldownActive = 86,
    /// On-ledger token balance is less than required obligation/payout.
    BalanceShortfall = 87,
    /// Template is currently in use and cannot be deleted.
    TemplateInUse = 88,
    /// #1176 — `get_leaderboard` was called with a `cursor` that does not match
    /// any entry in the pool's leaderboard (unknown address, or an address whose
    /// bet was removed). Returning page 1 in that case would silently duplicate
    /// data, so the call fails instead.
    InvalidLeaderboardCursor = 89,
    /// #1237 — `override_pool_cooling` was called on a pool with no active
    /// automatic cooling lock (no `PoolCoolingUntil` entry). A manually
    /// frozen pool (via `freeze_pool`) must be unfrozen by the freeze admin
    /// through `unfreeze_pool`, not bypassed via the treasury-recipient role.
    PoolCoolingNotActive = 90,
    /// #1400 — `accept_admin` called when no two-step admin transfer is pending.
    NoPendingAdminTransfer = 91,
    /// #1402 — Token transfer succeeded but the on-chain balance did not decrease
    /// by the expected amount (e.g. fee-on-transfer or silent no-op token).
    TransferBalanceMismatch = 92,
    /// TWAP lookback period must be greater than zero.
    InvalidTwapPeriod = 93,
    /// #1416 — A claim or finalization was attempted on a pool whose resolution
    /// is still within the dispute window and has not yet been finalized.
    ResolutionNotFinal = 94,
    /// #1416 — `finalize_resolution` was called on a pool that is not in the
    /// `ResolutionPending` status (already settled, disputed, or still open).
    ResolutionNotPending = 95,
    /// Shared registry: requested expiry does not strictly increase.
    ExpiryMustIncrease = 96,
    /// Shared registry: requested expiry is not after the current ledger time.
    ExpiryMustBeFuture = 97,
    /// Shared registry: pool is frozen or disputed and cannot be modified.
    PoolLocked = 98,
    /// #1622 — Multi-asset pool exceeds MAX_ALLOWED_TOKENS.
    TooManyAllowedTokens = 99,
    /// #1622 — Webhook filter list exceeds MAX_WEBHOOK_EVENT_TYPES.
    TooManyWebhookEventTypes = 100,
    /// #1622 — Webhook filter list repeats an event type.
    DuplicateWebhookEventType = 101,
    InvalidTradeBatchSize = 102,
    DuplicateOracleReport = 103,
    /// #1744 — A pool id about to be handed out by the counter already has a
    /// pool stored under it. Only reachable if the counter regresses (manual
    /// storage repair, restore from an older snapshot); creation must refuse to
    /// overwrite an existing market instead of silently shadowing it.
    DuplicateMarketId = 104,
    /// #1753 — Oracle price feed reported decimals that are not supported.
    UnsupportedOracleDecimals = 105,
    /// #1444 — Operation was attempted with an oracle price older than the
    /// configured maximum age.
    StaleOraclePrice = 106,
    /// #1705 — Batch settlement request repeated a pool ID.
    DuplicateSettlementRequest = 107,
    /// #1680 — Pool close time (`expiry`) has not yet been reached.
    MarketStillOpen = 108,
}

/// #176 — Settlement source tag indicating who initiated pool settlement.
/// Stored on-chain alongside the winning outcome so indexers and dashboards
/// can distinguish creator-initiated settlements from delegated-operator ones,
/// and leave a slot open for future oracle paths without a schema bump.
#[derive(Clone, PartialEq, Debug)]
#[contracttype]
pub enum SettlementSource {
    /// Admin called `settle_pool` directly.
    Admin,
    /// Pool creator called `settle_pool` directly.
    Creator,
    /// A delegated operator (assigned via `assign_settler`) called `settle_pool`.
    Operator,
    /// Permissionless settlement of an expired pool.
    Expired,
    /// Delegated settlement.
    Delegated,
}

/// #1309 — Identifies what caused a pool to transition back to `Open`.
///
/// `pool_unfrozen` is emitted from two paths with very different actors: a
/// freeze admin calling `unfreeze_pool`, and the first `place_bet` submitted
/// after an automatic cooling period elapses. Without this tag an indexer
/// cannot tell an administrative unfreeze from a bettor incidentally
/// reopening a pool, so "which admin unfroze this pool" answers wrongly and
/// attributes an administrative action to an unrelated account.
///
/// Mirrors `SettlementSource` (#176), which solves the same ambiguity for
/// settlements.
#[derive(Clone, PartialEq, Debug)]
#[contracttype]
pub enum UnfreezeTrigger {
    /// A freeze admin called `unfreeze_pool`. The actor is that admin.
    Admin,
    /// An automatic cooling period elapsed and the first `place_bet` reopened
    /// the pool. The actor is that bettor, **not** an administrator.
    AutoThaw,
}

/// #1309 — Event payload emitted by `pool_unfrozen`.
///
/// Previously the payload was a bare `Address` (the caller), which was
/// ambiguous across the admin and auto-thaw paths. The `actor` field keeps the
/// address that signed the triggering transaction so existing consumers that
/// only need "who" keep working; `trigger` disambiguates the cause.
#[derive(Clone)]
#[contracttype]
pub struct PoolUnfrozenEvent {
    /// Address that triggered the transition: the freeze admin for
    /// `UnfreezeTrigger::Admin`, or the bettor whose bet ended the cooling
    /// period for `UnfreezeTrigger::AutoThaw`.
    pub actor: Address,
    /// What caused the Frozen -> Open transition.
    pub trigger: UnfreezeTrigger,
    /// Whether a `PoolCoolingUntil` deadline was set when the pool was frozen.
    /// Lets an indexer distinguish a cooling-lock expiry from a manual freeze
    /// without having to reconstruct it from `pool_cooling_started`.
    pub had_cooling_deadline: bool,
}

/// #1449 — Event payload emitted by `MarketPaused`.
#[derive(Clone, PartialEq, Debug)]
#[contracttype]
pub struct MarketPausedEvent {
    /// Identifier of the market/pool being paused.
    pub market_id: u32,
    /// Freeze admin account that paused the market.
    pub actor: Address,
    /// Ledger timestamp when the market was paused.
    pub timestamp: u64,
}

/// #1449 — Event payload emitted by `MarketUnpaused`.
#[derive(Clone, PartialEq, Debug)]
#[contracttype]
pub struct MarketUnpausedEvent {
    /// Identifier of the market/pool being resumed.
    pub market_id: u32,
    /// Freeze admin account that resumed the market.
    pub actor: Address,
    /// Ledger timestamp when the market was resumed.
    pub timestamp: u64,
}

/// #396 — Event types that can trigger an off-chain webhook notification.
///
/// Stored inside a `Webhook` entry; an indexer/satsuma that reads the contract
/// ledger uses this list to decide which on-chain events it should forward as
/// an HTTP POST to the registered URL.
#[derive(Clone, PartialEq, Debug)]
#[contracttype]
pub enum WebhookEventType {
    PoolCreated = 0,
    BetPlaced = 1,
    PoolSettled = 2,
    ClaimProcessed = 3,
    PoolDisputed = 4,
}

/// #396 — A single webhook registration entry.
///
/// `url` must be an HTTPS URL (validated on registration). `event_types`
/// lists the contract events the off-chain indexer should forward to `url`.
#[derive(Clone)]
#[contracttype]
pub struct Webhook {
    pub url: String,
    pub event_types: Vec<WebhookEventType>,
}

/// Explicit lifecycle status for a prediction pool.
///
/// Transitions:
///   Open  ──(cancel_pool)──►  Cancelled  (terminal)
///   Open  ──(void_pool called)──►  Voided
///   Open  ──(expiry reached + settle_pool called)──►  Settled(winning_outcome)
///   Open  ──(freeze_pool called)──►  Frozen
///   Settled  ──(dispute_pool called)──►  Disputed
///   Frozen/Disputed  ──(unfreeze_pool called)──►  Open
///
/// Cancelled, Settled, and Voided are terminal states.
#[derive(Clone, PartialEq, Debug)]
#[contracttype]
pub enum PoolStatus {
    /// Accepting bets; expiry has not yet passed.
    Open,
    /// Betting closed and a winning outcome has been declared.
    Settled(u32),
    /// Creator voided the pool; all participants can claim a full refund.
    Voided,
    /// Pool is temporarily frozen, blocking bets and claims.
    Frozen,
    /// Pool settlement is disputed, blocking claims pending review.
    Disputed,
    /// #160 — Creator cancelled the pool before any bet was placed. Terminal.
    Cancelled,
    /// #355 — Pool parameters are stored but betting opens at this timestamp.
    Scheduled(u64),
    /// #1416 — A winning outcome has been declared but the resolution is not
    /// yet final. The pool enters this state immediately after settlement and
    /// remains here until the configured dispute window elapses. During the
    /// window any authorised party may challenge the resolution, transitioning
    /// the pool to [`Disputed`](Self::Disputed). Once the window closes without
    /// a challenge, [`finalize_resolution`](Self::finalize_resolution) (or an
    /// automatic check during a claim) transitions the pool to
    /// [`Settled`](Self::Settled), after which winner claims proceed normally.
    ResolutionPending(u32),
}

/// #1621 — Canonical state-change payload for indexers.
#[derive(Clone)]
#[contracttype]
pub struct MarketLifecycleEvent {
    /// Stable action identifier, e.g. created, settled, frozen, or cancelled.
    pub action: Symbol,
    /// Prior state code; None for initial creation.
    pub previous_status: Option<u32>,
    /// State persisted by the transaction.
    pub current_status: PoolStatus,
    /// Authenticated actor when attributable; None for permissionless/internal changes.
    pub actor: Option<Address>,
    /// Ledger timestamp when the transition was persisted.
    pub timestamp: u64,
}

/// #718 — Category for grouping prediction pools by topic for discovery.
#[derive(Clone, PartialEq, Debug)]
#[contracttype]
pub enum PoolCategory {
    /// General / uncategorised pool.
    General,
    /// Sports and athletics markets.
    Sports,
    /// Cryptocurrency and DeFi markets.
    Crypto,
    /// Politics and governance markets.
    Politics,
    /// Entertainment and pop-culture markets.
    Entertainment,
    /// Science and technology markets.
    Science,
    /// Financial markets (stocks, commodities, FX).
    Finance,
    /// Custom / other category.
    Other,
}

#[derive(Clone)]
#[contracttype]
pub struct Pool {
    pub creator: Address,
    pub title: String,
    pub description: String,
    pub outcome_a_name: String,
    pub outcome_b_name: String,
    pub total_a: i128,
    pub total_b: i128,
    pub participant_count: u32,
    pub settled: bool,
    pub winning_outcome: Option<u32>,
    pub created_at: u64,
    pub expiry: u64,
    /// Timestamp after which no new bets are accepted (the betting-window
    /// cutoff). Always `<= expiry` (the
    /// resolution deadline). When a creator does not specify a custom value at
    /// creation it defaults to `expiry`, preserving the original behaviour of
    /// betting being open right up to the resolution deadline.
    pub deposit_deadline: u64,
    /// Current operational status of the pool. Defaults to `Open`.
    pub status: PoolStatus,
    /// Cumulative betting volume routed through this pool, incremented by the
    /// bet amount on every `place_bet`. Unlike `total_a`/`total_b` (which an
    /// indexer could net out by outcome), this is a monotonically increasing
    /// lifetime figure that persists unchanged through settlement and claims —
    /// an on-chain source for analytics displays without an off-chain indexer.
    pub cumulative_volume: i128,
    /// #635 — The template this pool was created from, if any.
    /// `Some(template_id)` when the pool was created via
    /// `create_pool_from_template`; `None` for pools created directly via
    /// `create_pool` or `create_pool_with_twap_period`.
    pub template_id: Option<u32>,
}

/// #1883 — Read summary of a pool's current total stake and optional max-stake cap.
#[derive(Clone, PartialEq, Debug)]
#[contracttype]
pub struct PoolStakeSummary {
    pub pool_id: u32,
    pub current_total: i128,
    pub max_stake: Option<i128>,
}

#[derive(Clone)]
#[contracttype]
pub struct PoolOutcome {
    pub index: u32,
    pub label: String,
    pub total: i128,
}

/// #679 — On-chain pool metadata (immutable after creation) exposed via
/// `get_pool_info` so callers do not need to deserialise the full `Pool`.
#[derive(Clone)]
#[contracttype]
pub struct PoolInfo {
    pub name: String,
    pub description: String,
}

/// #721 — Optional extended pool metadata stored separately from the core Pool
/// struct. All fields are optional. Once any bet has been placed on the pool,
/// this record becomes immutable to prevent manipulation.
#[derive(Clone)]
#[contracttype]
pub struct PoolExtendedMetadata {
    /// Long-form description / terms in plain text (Markdown accepted by the UI).
    pub resolution_criteria: Option<String>,
    /// Pipe-separated list of external reference URLs (max 5, each max 500 bytes).
    pub external_links: Option<String>,
    /// URL of a cover image shown on pool cards and the detail page.
    pub cover_image: Option<String>,
}

const MAX_RESOLUTION_CRITERIA_LENGTH: u32 = 2_000;
const MAX_EXTERNAL_LINKS_LENGTH: u32 = 2_500;
const MAX_COVER_IMAGE_URL_LENGTH: u32 = 500;
/// #1745 — Maximum number of pipe-separated reference pointers stored in
/// `PoolExtendedMetadata::external_links`.
const MAX_EXTERNAL_LINK_POINTERS: u32 = 5;
/// #1745 — Maximum length in bytes of a single reference pointer entry.
const MAX_METADATA_POINTER_LENGTH: u32 = 500;

/// #680 — A single entry in a pool's leaderboard.
#[derive(Clone)]
#[contracttype]
pub struct PoolLeaderboardEntry {
    pub user: Address,
    pub total_bet: i128,
    pub winnings_claimed: bool,
}

#[derive(Clone)]
#[contracttype]
pub struct PoolTemplate {
    pub id: u32,
    pub title: String,
    pub description: String,
    pub outcomes: Vec<String>,
    pub duration: u64,
    pub metadata_uri: Option<String>,
    pub is_public: bool,
}

#[derive(Clone)]
#[contracttype]
pub struct PoolTemplateOverrides {
    pub title: Option<String>,
    pub description: Option<String>,
    pub outcomes: Option<Vec<String>>,
    pub duration: Option<u64>,
    pub metadata_uri: Option<String>,
}

#[derive(Clone)]
#[contracttype]
pub struct ScheduledPool {
    pub pool_id: u32,
    pub creator: Address,
    pub open_at: u64,
}

#[derive(Clone, PartialEq, Debug)]
#[contracttype]
pub enum ScheduledClaimStatus {
    Pending,
    Executed,
    Cancelled,
}

#[derive(Clone, PartialEq, Debug)]
#[contracttype]
pub enum UserClaimStatus {
    Paid,
    Pending,
    Refunded,
}

#[derive(Clone)]
#[contracttype]
pub struct ScheduledClaim {
    pub id: u32,
    pub pool_id: u32,
    pub user: Address,
    pub claim_at: u64,
    pub status: ScheduledClaimStatus,
}

/// Per-pool bet limits exposed for frontend validation.
///
/// Values are in raw token units (the same units accepted by `place_bet`).
#[derive(Clone)]
#[contracttype]
pub struct PoolBetLimits {
    pub min_bet: i128,
    pub max_bet: i128,
}

#[derive(Clone)]
#[contracttype]
pub struct CircuitBreakerConfig {
    pub max_pool_size: i128,
    pub large_pool_threshold: i128,
    pub cooling_period_secs: u64,
}

#[derive(Clone)]
#[contracttype]
pub struct RateLimitConfig {
    pub max_bets_per_window: u32,
    pub window_secs: u64,
}

/// A single volume-based protocol fee tier.
///
/// When a pool's total volume at settlement is at least `volume_threshold`, the
/// associated `fee_bps` may apply (the highest matching tier wins). Pools whose
/// volume is below the first tier fall back to the flat default protocol fee.
#[derive(Clone, PartialEq, Debug)]
#[contracttype]
pub struct FeeTier {
    /// Minimum total pool volume (inclusive) for this tier to apply.
    pub volume_threshold: i128,
    /// Protocol fee in basis points charged when this tier is the match.
    pub fee_bps: u32,
}

#[derive(Clone)]
#[contracttype]
pub struct WalletRateLimitState {
    pub window_start: u64,
    pub used: u32,
}

#[derive(Clone)]
#[contracttype]
pub struct WalletRateLimitStatus {
    pub max_bets_per_window: u32,
    pub window_secs: u64,
    pub window_start: u64,
    pub used: u32,
    pub remaining: u32,
}

#[derive(Clone)]
#[contracttype]
pub struct TreasuryWithdrawalRateLimitConfig {
    pub max_withdrawal_per_window: i128,
    pub withdrawal_window_secs: u64,
}

#[derive(Clone)]
#[contracttype]
pub struct TreasuryWithdrawalRateLimitState {
    pub window_start: u64,
    pub used: i128,
}

/// #705 — Per-user betting limits and exposure cap configuration.
#[derive(Clone, PartialEq, Debug)]
#[contracttype]
pub struct UserExposureConfig {
    /// Max exposure per pool as percentage of pool volume (basis points).
    /// e.g., 1000 = 10% of pool volume. 0 disables the cap.
    pub max_exposure_per_pool_bps: u32,
    /// Max bet size per transaction in stroops. 0 disables the cap.
    pub max_bet_per_transaction: i128,
    /// Max daily loss per wallet in stroops. 0 disables the limit.
    pub daily_loss_limit: i128,
    /// Daily loss tracking window in seconds.
    pub daily_loss_window_secs: u64,
    /// Max weekly loss per wallet in stroops. 0 disables the limit.
    pub weekly_loss_limit: i128,
    /// Weekly loss tracking window in seconds.
    pub weekly_loss_window_secs: u64,
    /// Cooldown (seconds) between large bets from the same wallet.
    pub large_bet_cooldown_secs: u64,
    /// Threshold (stroops) above which cooldown applies.
    pub large_bet_threshold: i128,
}

/// #705 — Per-wallet daily/weekly loss tracking state.
#[derive(Clone, PartialEq, Debug)]
#[contracttype]
pub struct UserLossTrackingState {
    /// Start of the current tracking window.
    pub window_start: u64,
    /// Cumulative loss within the current window.
    pub loss: i128,
}

/// Claim status for a user in a specific pool.
///
/// Transitions (winner):
///   NeverBet  ──(place_bet)──►  Claimable  ──(claim_winnings)──►  AlreadyClaimed
/// Transitions (loser):
///   NeverBet  ──(place_bet)──►  NotEligible
/// Transitions (voided pool):
///   NeverBet  ──(place_bet)──►  RefundClaimable  ──(claim_refund)──►  AlreadyClaimed
#[derive(Clone, PartialEq, Debug)]
#[contracttype]
pub enum ClaimStatus {
    /// User has never placed a bet in this pool.
    NeverBet,
    /// Pool is settled, user bet on the winning side, and has not yet claimed.
    Claimable,
    /// Pool is voided, user has a stake, and has not yet claimed a refund.
    RefundClaimable,
    /// User bet on the losing side; no winnings available.
    NotEligible,
    /// User has already claimed (bet record removed).
    AlreadyClaimed,
}

#[derive(Clone)]
#[contracttype]
pub struct UserBet {
    pub amount_a: i128,
    pub amount_b: i128,
    pub total_bet: i128,
}

#[derive(Clone)]
#[contracttype]
pub struct UserOutcomeBet {
    pub outcome: u32,
    pub amount: i128,
}

/// #172 — Position entry returned by `get_user_pools`.
///
/// Fields
/// ------
/// - `pool_id`   – the pool in which the user holds a position
/// - `amount_a`  – user's stake on outcome A
/// - `amount_b`  – user's stake on outcome B
/// - `total_bet` – total tokens staked by the user in this pool
///
/// This struct mirrors `UserBet` but carries the `pool_id` so dashboard
/// consumers can reconstruct the full position model from a single call.
#[derive(Clone)]
#[contracttype]
pub struct UserPoolPosition {
    pub pool_id: u32,
    pub amount_a: i128,
    pub amount_b: i128,
    pub total_bet: i128,
}

/// #1056 — Batched snapshot returned by `get_user_portfolio`.
///
/// Combines the user's bet position, LP stake, pending LP rewards, and claim
/// status for a single pool into one struct so dashboard screens can retrieve
/// all per-pool data with a single contract call instead of N fan-out reads.
///
/// Fields
/// ------
/// - `pool_id`              – pool identifier
/// - `amount_a`             – user's stake on outcome A (raw units / stroops)
/// - `amount_b`             – user's stake on outcome B (raw units / stroops)
/// - `total_bet`            – total tokens staked by the user (`amount_a + amount_b`)
/// - `lp_shares`            – LP shares held by the user in this pool; 0 if none
/// - `pending_rewards`      – accrued but unclaimed LP rewards in raw token units;
///                            0 when `rewards_unavailable` is true
/// - `rewards_unavailable`  – true when the LP rewards arithmetic overflowed and
///                            the real pending amount could not be computed.
///                            UIs should show "unavailable" rather than "0" in
///                            this case. (#1258)
/// - `claim_status`         – whether the user can claim winnings / a refund
#[derive(Clone)]
#[contracttype]
pub struct UserPoolSnapshot {
    pub pool_id: u32,
    pub amount_a: i128,
    pub amount_b: i128,
    pub total_bet: i128,
    pub lp_shares: i128,
    pub pending_rewards: i128,
    /// #1258 — set to true when pending_lp_rewards returned an error so callers
    /// can distinguish a genuine zero-reward position from an unavailable one.
    pub rewards_unavailable: bool,
    pub claim_status: ClaimStatus,
}

/// #159 — Result type returned by `preview_claimable_amount`.
///
/// Variants
/// --------
/// - `Unclaimable`     – pool is not yet settled (or is frozen/disputed/cancelled);
///                       no payout is available regardless of the user's position.
/// - `NeverBet`        – pool is settled but the user has no position (or already claimed).
/// - `NotEligible`     – pool is settled; user bet on the losing side.
/// - `Claimable(i128)` – pool is settled; user bet on the winning side and the
///                       value equals exactly what `claim_winnings` would transfer.
/// - `ArithmeticError` – pool is settled and the user holds a winning position, but
///                       the payout arithmetic overflowed; the user should retry later
///                       or fall back to `claim_winnings` directly. (#1260)
#[derive(Clone, PartialEq, Debug)]
#[contracttype]
pub enum ClaimPreview {
    /// Pool is not in a settled state; payout cannot be computed yet.
    Unclaimable,
    /// User has no active position in this pool (never bet or already claimed).
    NeverBet,
    /// User bet on the losing side; no payout available.
    NotEligible,
    /// User bet on the winning side; value is the exact transferable amount.
    Claimable(i128),
    /// #1260 — The payout arithmetic overflowed; the preview cannot be computed.
    /// This does NOT mean the user cannot claim — `claim_winnings` propagates the
    /// error so the caller can handle it explicitly.
    ArithmeticError,
}

/// #158 — Per-pool payout tracking state for reconciliation.
///
/// Tracks cumulative claimed winning stake and paid out amounts
/// across multiple claims to enable fee-on-first-claim and dust-sweep-on-last.
#[derive(Clone, Default, PartialEq)]
#[contracttype]
pub struct PoolPayoutState {
    /// Whether the protocol fee has been credited to treasury for this pool.
    /// The fee is credited only once, on the first winner claim.
    pub fee_credited: bool,
    /// Cumulative winning stake that has been claimed (in terms of the winner's
    /// contribution to the winning side, not the payout amount).
    pub claimed_winning_stake: i128,
    /// Total payout amount that has been distributed to winners.
    pub paid_out: i128,
}

/// Event payload emitted by `claim_winnings`.
///
/// Fields
/// ------
/// - `amount`        – tokens transferred to the claimant
/// - `fee_amount`    – protocol fee credited to treasury (only on first claim)
/// - `winning_outcome` – which outcome was declared the winner (0 or 1)
/// - `total_pool_size` – total tokens in the pool at settlement time
#[derive(Clone)]
#[contracttype]
pub struct ClaimEvent {
    pub amount: i128,
    pub fee_amount: i128,
    pub winning_outcome: u32,
    pub total_pool_size: i128,
}

/// A single entry in a user's claim history for read-only analytics.
///
/// Fields
/// ------
/// - `pool_id`         – the pool from which winnings were claimed
/// - `amount`          – tokens transferred to the claimant
/// - `fee`             – protocol fee deducted from this claim
/// - `timestamp`       – ledger timestamp at the time of claim
/// - `winning_outcome` – which outcome was declared the winner
#[derive(Clone)]
#[contracttype]
pub struct UserClaimEntry {
    pub pool_id: u32,
    pub amount: i128,
    pub fee: i128,
    pub timestamp: u64,
    pub winning_outcome: u32,
    pub status: UserClaimStatus,
}

/// #193 — Global contract configuration returned by `get_config`.
///
/// Provides a single view of all contract configuration values for
/// frontend bootstrapping and diagnostics, replacing multiple reads.
#[derive(Clone)]
#[contracttype]
pub struct ContractConfig {
    /// The token address used for bets and settlements.
    pub token: Address,
    /// The address authorized to receive protocol fees and rotate.
    pub treasury_recipient: Address,
    /// Per-pool creation fee in stroops (0 if not set).
    pub creation_fee: i128,
    /// Protocol fee in basis points (default: 200 = 2%).
    pub protocol_fee_bps: u32,
    /// Event schema version for indexer compatibility.
    pub event_schema_version: Symbol,
    /// #191 — contract state schema version for on-chain compatibility checks.
    pub contract_state_version: Symbol,
}

/// Event payload emitted by `place_bet`.
///
/// Fields
/// ------
/// - `outcome`   – which side was bet on (0 = A, 1 = B)
/// - `amount`    – tokens staked in this single bet, **net of the bet fee**
///                 (gross amount minus `fee_rate` bps). This is the value
///                 added to `cumulative_volume` and the pool outcome totals.
/// - `amount_a`  – user's cumulative stake on outcome A after this bet
/// - `amount_b`  – user's cumulative stake on outcome B after this bet
/// - `total_bet` – user's total exposure in this pool after this bet
///
/// The `amount_a`, `amount_b`, and `total_bet` values are identical to what
/// `get_user_bet` would return immediately after the call, allowing indexers
/// and UI consumers to maintain a local position model from events alone.
#[derive(Clone)]
#[contracttype]
pub struct BetEvent {
    pub outcome: u32,
    pub amount: i128,
    pub total_yes: i128,
    pub total_no: i128,
}

/// #169 — Event payload emitted by `create_pool`.
///
/// Fields
/// ------\n/// - `creator`        – address that created the pool
/// - `expiry`         – unix timestamp when the pool expires
/// - `title`          – short market title
/// - `outcome_a_name` – label for outcome A
/// - `outcome_b_name` – label for outcome B
///
/// This payload allows indexers to populate a lightweight market list entry
/// without performing follow-up reads for every new pool.
#[derive(Clone)]
#[contracttype]
pub struct CreatePoolEvent {
    pub creator: Address,
    pub expiry: u64,
    pub title: String,
    pub outcome_a_name: String,
    pub outcome_b_name: String,
}

/// #195 — Pool-level protocol revenue exposed for analytics and audits.
///
/// `settlement_protocol_fee` is the bps fee amount fixed when the pool is
/// settled (same value emitted on the `settle_pool` event). `treasury_credited`
/// increases as winners claim: protocol fee on the first winner claim, plus
/// payout rounding dust on the final claim — mirroring aggregate `Treasury`.
#[derive(Clone)]
#[contracttype]
pub struct PoolProtocolRevenue {
    pub settlement_protocol_fee: i128,
    pub treasury_credited: i128,
}

/// #176 — Event payload emitted by `settle_pool`, enriched with settlement source metadata.
#[derive(Clone)]
#[contracttype]
pub struct SettlePoolEvent {
    pub caller: Address,
    pub winning_outcome: u32,
    pub winning_side_total: i128,
    pub total_pool_volume: i128,
    pub fee_amount: i128,
    /// Whether the caller was the pool creator or a delegated operator.
    pub source: SettlementSource,
}

/// Event payload emitted by `settle_expired_pool`.
#[derive(Clone)]
#[contracttype]
pub struct SettleExpiredEvent {
    pub caller: Address,
    pub winning_outcome: u32,
    pub winning_side_total: i128,
    pub total_pool_volume: i128,
    pub fee_amount: i128,
}

/// #351 — Result of a single pool settlement attempt in a batch call.
#[derive(Clone)]
#[contracttype]
pub struct SettleResult {
    pub pool_id: u32,
    pub success: bool,
    pub error_code: u32,
}

/// A position to open in one atomic batch. Multi-asset pools require a bet token.
#[derive(Clone)]
#[contracttype]
pub struct TradeRequest {
    pub pool_id: u32,
    pub bet_token: Option<Address>,
    pub outcome: u32,
    pub amount: i128,
}

/// #351 — Settlement request for a single pool in a batch call.
#[derive(Clone)]
#[contracttype]
pub struct PoolSettleRequest {
    pub pool_id: u32,
    pub winning_outcome: u32,
}

/// #1247 — Batch result wrapper for settle_pools, signalling truncation.
#[derive(Clone)]
#[contracttype]
pub struct SettleBatchResult {
    pub results: Vec<SettleResult>,
    pub truncated: bool,
}

/// #356 — Event payload emitted alongside `place_bet` when a referrer is present.
///
/// #1226 — `amount` is **net of the bet fee** and always equals the
/// `amount` of the `place_bet` event emitted in the same transaction, so
/// referral volume reconciles against `cumulative_volume`.
#[derive(Clone)]
#[contracttype]
pub struct ReferralBetEvent {
    pub referrer: Address,
    pub pool_id: u32,
    pub outcome: u32,
    /// Bet amount net of the bet fee (same value as `BetEvent.amount`).
    pub amount: i128,
}

/// #420 — Event payload emitted when a referrer claims their accumulated rewards.
#[derive(Clone)]
#[contracttype]
pub struct ReferralRewardClaimedEvent {
    pub referrer: Address,
    pub amount: i128,
}

/// #194 — Per-pool result returned by `claim_all_winnings`.
#[derive(Clone)]
#[contracttype]
pub struct ClaimAllEntry {
    pub pool_id: u32,
    pub amount: i128,
    pub error_code: u32,
}

/// #1248 — Batch result wrapper for claim_all_winnings, signalling truncation.
#[derive(Clone)]
#[contracttype]
pub struct ClaimBatchResult {
    pub results: Vec<ClaimAllEntry>,
    pub truncated: bool,
}

/// Per-token payout entry within a multi-asset claim. `amount` is in the raw
/// units of `token` (not normalised to base units).
#[derive(Clone, Debug, PartialEq)]
#[contracttype]
pub struct AssetClaimEntry {
    pub token: Address,
    pub amount: i128,
}

/// Result returned by `claim_multi_asset_winnings`. `total_normalized` is the
/// claim value expressed in base-token units (the figure used for analytics and
/// odds), while `per_asset` breaks the payout down into the raw amount paid for
/// each token the pool accepted. This lets the frontend display exactly how
/// much of each asset a winner received without reading events.
#[derive(Clone, Debug, PartialEq)]
#[contracttype]
pub struct MultiAssetClaimResult {
    pub total_normalized: i128,
    pub per_asset: Vec<AssetClaimEntry>,
}

/// Event payload emitted by `cancel_bet` (partial/full bet cancellation).
///
/// Fields
/// ------
/// - `user`    – address that cancelled part (or all) of its position
/// - `pool_id` – the pool the bet was cancelled in
/// - `outcome` – which outcome the cancelled stake was on
/// - `amount`  – the refunded amount removed from the user's position
///
/// `user` and `pool_id` are also carried as event topics so indexers can filter
/// on them; they are duplicated here so a single payload fully describes the
/// cancellation without a follow-up read.
#[derive(Clone)]
#[contracttype]
pub struct BetCancelledEvent {
    pub user: Address,
    pub pool_id: u32,
    pub outcome: u32,
    pub amount: i128,
}

/// Event payload emitted by `refund_expired_pool`.
#[derive(Clone)]
#[contracttype]
pub struct PoolRefundedEvent {
    pub total_refunded: i128,
}

/// Event payload emitted by the enhanced `cancel_pool`.
#[derive(Clone)]
#[contracttype]
pub struct PoolCancelledEvent {
    pub cancelled_by: Address,
    pub reason: String,
    pub total_refunded: i128,
    pub participant_count: u32,
}

/// Event payload emitted by `extend_pool_duration`.
///
/// Fields
/// ------
/// - `creator`    – pool creator that extended the duration
/// - `new_expiry` – the pool's new expiry timestamp after the extension
#[derive(Clone)]
#[contracttype]
pub struct PoolDurationExtendedEvent {
    pub creator: Address,
    pub new_expiry: u64,
}

/// Per-pool/outcome TWAP accumulator.
///
/// `last_odds` is stored in basis points (`ODDS_SCALE` = 100%). The
/// accumulator stores `basis_points * seconds`, so dividing a cumulative delta
/// by elapsed seconds returns average odds in the same basis-point scale.
#[derive(Clone)]
#[contracttype]
pub struct TwapState {
    pub last_odds: i128,
    pub last_updated_at: u64,
    pub cumulative_odds_time: i128,
}

/// TWAP checkpoint for reconstructing bounded lookback windows.
#[derive(Clone)]
#[contracttype]
pub struct TwapSnapshot {
    pub timestamp: u64,
    pub odds: i128,
    pub cumulative_odds_time: i128,
}

/// Event payload emitted by `update_twap`.
#[derive(Clone)]
#[contracttype]
pub struct TwapUpdatedEvent {
    pub timestamp: u64,
    pub odds: Vec<i128>,
}

/// #716 — Supported chain identifier for cross-chain pool mirroring.
#[derive(Clone, PartialEq, Debug)]
#[contracttype]
pub enum ChainId {
    Stellar = 0,
    Ethereum = 1,
    Polygon = 2,
    Arbitrum = 3,
    Solana = 4,
}

/// #716 — Cross-chain pool mirror configuration.
#[derive(Clone)]
#[contracttype]
pub struct PoolMirrorConfig {
    pub source_pool_id: u32,
    pub unified_pool_id: u32,
    pub source_chain: ChainId,
    pub target_chain: ChainId,
    pub bridge_contract: Address,
    pub created_at: u64,
    pub is_settled: bool,
    pub winning_outcome: Option<u32>,
}

/// #716 — Event payload emitted when a mirror pool is created.
#[derive(Clone)]
#[contracttype]
pub struct MirrorCreatedEvent {
    pub source_pool_id: u32,
    pub unified_pool_id: u32,
    pub source_chain: ChainId,
    pub target_chain: ChainId,
}

/// #1097 — Event payload emitted when a pending pool mirror is cancelled.
///
/// The `unified_pool_id` is reported so an indexer can retire the cross-chain
/// identifier the cancelled mirror was holding.
#[derive(Clone)]
#[contracttype]
pub struct MirrorCancelledEvent {
    pub source_pool_id: u32,
    pub unified_pool_id: u32,
    pub target_chain: ChainId,
}

/// #716 — Event payload emitted on cross-chain settlement.
#[derive(Clone)]
#[contracttype]
pub struct CrossChainSettlementEvent {
    pub unified_pool_id: u32,
    pub winning_outcome: u32,
    pub source_chain: ChainId,
}

/// #716 — Cross-chain bridge transfer event.
#[derive(Clone)]
#[contracttype]
pub struct BridgeTransferEvent {
    pub unified_pool_id: u32,
    pub user: Address,
    pub amount: i128,
    pub source_chain: ChainId,
    pub target_chain: ChainId,
}

/// #1416 — A recorded challenge against a pending pool resolution. Appended to
/// `PoolChallenges` when a party calls [`dispute_pool`](PredinexContract::dispute_pool)
/// on a pool in [`ResolutionPending`](PoolStatus::ResolutionPending) status.
#[derive(Clone, PartialEq, Debug)]
#[contracttype]
pub struct Challenge {
    /// Address that raised the challenge.
    pub challenger: Address,
    /// Ledger timestamp at which the challenge was recorded.
    pub timestamp: u64,
    /// The outcome index that was under dispute (the pending resolution).
    pub disputed_outcome: u32,
}

/// #1416 — Event payload emitted when a resolution is finalized (transitions
/// from `ResolutionPending` to `Settled`).
#[derive(Clone)]
#[contracttype]
pub struct ResolutionFinalizedEvent {
    pub pool_id: u32,
    pub winning_outcome: u32,
    pub finalizer: Option<Address>,
    /// Whether finalization was triggered automatically by a claim path
    /// (`true`) or by an explicit `finalize_resolution` call (`false`).
    pub auto: bool,
}

/// #1416 — Event payload emitted when a challenge is recorded against a
/// pending resolution.
#[derive(Clone)]
#[contracttype]
pub struct ResolutionChallengedEvent {
    pub pool_id: u32,
    pub challenger: Address,
    pub disputed_outcome: u32,
    pub timestamp: u64,
}

/// #714 — LP position for a user in a specific pool.
#[derive(Clone)]
#[contracttype]
pub struct LpPosition {
    pub shares: i128,
    pub reward_debt: i128,
    /// #1246 — Unpaid reward shortfall carried forward from underfunded withdrawals.
    pub unpaid_reward_debt: i128,
}

/// #714 — Time-locked LP stake for bonus rewards.
#[derive(Clone)]
#[contracttype]
pub struct LpStakeInfo {
    pub shares: i128,
    pub lock_until: u64,
    /// #1245 — Timestamp when the stake was created, for boost accrual.
    pub staked_at: u64,
}

/// #714 — LP reward configuration returned by view functions.
#[derive(Clone)]
#[contracttype]
pub struct LpRewardConfig {
    pub fee_allocation_bps: u32,
    pub stake_boost_bps: u32,
}

/// #714 — Event payload emitted by LP deposit.
#[derive(Clone)]
#[contracttype]
pub struct LpDepositEvent {
    pub user: Address,
    pub pool_id: u32,
    pub amount: i128,
    pub shares_minted: i128,
}

/// #714 — Event payload emitted by LP withdrawal.
#[derive(Clone)]
#[contracttype]
pub struct LpWithdrawEvent {
    pub user: Address,
    pub pool_id: u32,
    pub amount: i128,
    pub shares_burned: i128,
}

/// #714 — Event payload emitted by LP reward claim.
#[derive(Clone)]
#[contracttype]
pub struct LpRewardClaimEvent {
    pub user: Address,
    pub pool_id: u32,
    pub amount: i128,
}

#[contract]
pub struct PredinexContract;

#[allow(clippy::too_many_arguments)]
#[contractimpl]
impl PredinexContract {
    /// Initialize the contract. Must be called exactly once before any pool
    /// can be created or any bet placed.
    ///
    /// Sets the bet/settlement token, the treasury recipient (which also acts
    /// as the protocol admin for fee/limit configuration), zeroes the treasury
    /// ledger, and records the contract state schema version.
    ///
    /// # Arguments
    /// * `token` – address of the token used for all bets, payouts, and refunds.
    /// * `treasury_recipient` – address that receives protocol fees and is
    ///   authorized to perform admin actions (fees, limits, pausing, etc.).
    ///
    /// # Errors
    /// * `AlreadyInitialized` – the contract has already been initialized.
    pub fn initialize(
        env: Env,
        token: Address,
        treasury_recipient: Address,
        admin: Address,
    ) -> Result<(), ContractError> {
        if env.storage().persistent().has(&DataKey::Token) {
            return Err(ContractError::AlreadyInitialized);
        }
        env.storage().persistent().set(&DataKey::Token, &token);
        env.storage()
            .persistent()
            .set(&DataKey::TreasuryRecipient, &treasury_recipient);
        env.storage()
            .persistent()
            .set(&DataKey::FeeRecipient, &treasury_recipient);
        env.storage().persistent().set(&DataKey::FeeRate, &0u32);
        env.storage().persistent().set(&DataKey::Treasury, &0i128);
        env.storage()
            .persistent()
            .set(&DataKey::TreasuryToken(token.clone()), &0i128);
        env.storage().persistent().set(&DataKey::Admin, &admin);
        env.storage()
            .persistent()
            .set(&DataKey::ProtocolFeeCap, &PROTOCOL_FEE_MAX_BPS);
        env.storage().persistent().extend_ttl(
            &DataKey::ProtocolFeeCap,
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        emit_admin_set(&env, None, admin.clone());
        // #191 — persist the contract state schema version on initialization.
        env.storage().persistent().set(
            &DataKey::ContractVersion,
            &Symbol::new(&env, CONTRACT_STATE_VERSION),
        );
        audit_log::append(
            &env,
            admin.clone(),
            Symbol::new(&env, "initialize"),
            audit_log::AdminActionDetail::Initialize(audit_log::AuditInitialize {
                token,
                treasury_recipient,
                admin,
            }),
        );
        Ok(())
    }

    /// Configure the contract-wide bet fee in basis points.
    ///
    /// Only the treasury recipient may call this. The configured fee is deducted
    /// from each `place_bet` amount before it is added to the pool; the fee
    /// amount is transferred to the configured recipient.
    pub fn set_fee_config(
        env: Env,
        caller: Address,
        fee_rate: u32,
        fee_recipient: Address,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;
        if fee_rate > BET_FEE_MAX_BPS {
            return Err(ContractError::FeeOutOfBounds);
        }

        let old_fee_rate: u32 = env
            .storage()
            .persistent()
            .get::<_, u32>(&DataKey::FeeRate)
            .unwrap_or(0);
        let old_fee_recipient: Address = env
            .storage()
            .persistent()
            .get::<_, Address>(&DataKey::FeeRecipient)
            .or_else(|| {
                env.storage()
                    .persistent()
                    .get::<_, Address>(&DataKey::TreasuryRecipient)
            })
            .unwrap_or_else(|| env.current_contract_address());

        env.storage().persistent().set(&DataKey::FeeRate, &fee_rate);
        env.storage()
            .persistent()
            .set(&DataKey::FeeRecipient, &fee_recipient);
        emit_fee_config_updated(
            &env,
            old_fee_rate.into(),
            Some(old_fee_recipient),
            fee_rate.into(),
            fee_recipient.clone(),
        );
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "set_fee_config"),
            audit_log::AdminActionDetail::SetFeeConfig(audit_log::AuditSetFeeConfig {
                old_fee_rate,
                new_fee_rate: fee_rate,
                fee_recipient,
            }),
        );
        Ok(())
    }

    /// Return the contract-wide bet fee configuration.
    pub fn get_fee_config(env: Env) -> (u32, Address) {
        let fee_rate = env
            .storage()
            .persistent()
            .get::<_, u32>(&DataKey::FeeRate)
            .unwrap_or(0);
        let fee_recipient = env
            .storage()
            .persistent()
            .get::<_, Address>(&DataKey::FeeRecipient)
            .or_else(|| {
                env.storage()
                    .persistent()
                    .get::<_, Address>(&DataKey::TreasuryRecipient)
            })
            .unwrap_or_else(|| env.current_contract_address());
        (fee_rate, fee_recipient)
    }

    /// #179 — Set the per-pool creation fee (in stroops). Only the treasury
    /// recipient may call this so the admin key is the same as the withdrawal
    /// destination, keeping the permission model simple.
    /// Pass 0 to remove the fee requirement.
    pub fn set_creation_fee(env: Env, caller: Address, fee: i128) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;
        if fee < 0 {
            return Err(ContractError::FeeMustBeNonNegative);
        }
        let old_fee: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::CreationFee)
            .unwrap_or(0);
        env.storage().persistent().set(&DataKey::CreationFee, &fee);
        emit_creation_fee_set(&env, old_fee, fee);
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "set_creation_fee"),
            audit_log::AdminActionDetail::SetCreationFee(audit_log::AuditSetCreationFee { before: old_fee, after: fee }),
        );
        Ok(())
    }

    /// #179 — Return the current creation fee in stroops (0 if not set).
    pub fn get_creation_fee(env: Env) -> i128 {
        env.storage()
            .persistent()
            .get::<_, i128>(&DataKey::CreationFee)
            .unwrap_or(0)
    }

    /// Grant or revoke a per-address exemption from the creation fee.
    ///
    /// Only the treasury recipient may call this (same permission model as
    /// `set_creation_fee`). When an account is exempt, `create_pool` /
    /// `create_multi_outcome_pool` / `schedule_pool` will not charge the
    /// configured creation fee for that creator. Passing `exempt = false`
    /// removes the exemption so the account is charged normally again.
    ///
    /// A `creation_fee_exemption_set` event is emitted with the affected
    /// account and the new flag so indexers can track exemptions.
    pub fn set_creation_fee_exemption(
        env: Env,
        caller: Address,
        account: Address,
        exempt: bool,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;

        let key = DataKey::CreationFeeExempt(account.clone());
        if exempt {
            env.storage().persistent().set(&key, &true);
            env.storage()
                .persistent()
                .extend_ttl(&key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);
        } else {
            // Removing the entry keeps storage tidy and is equivalent to the
            // default (not exempt) for reads.
            env.storage().persistent().remove(&key);
        }

        emit_creation_fee_exemption_set(&env, account.clone(), exempt);
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "set_creation_fee_exemption"),
            audit_log::AdminActionDetail::SetCreationFeeExemption(audit_log::AuditSetCreationFeeExemption { account, exempt }),
        );
        Ok(())
    }

    /// Return whether `account` is currently exempt from the creation fee.
    pub fn is_creation_fee_exempt(env: Env, account: Address) -> bool {
        env.storage()
            .persistent()
            .get::<_, bool>(&DataKey::CreationFeeExempt(account))
            .unwrap_or(false)
    }

    /// #167 — Set the protocol fee in basis points.
    ///
    /// Only the treasury recipient may call this. The fee must be within
    /// [PROTOCOL_FEE_MIN_BPS, get_max_protocol_fee_bps()].
    /// The fee applies to future settlements and claims; existing settled pools
    /// are not affected.
    ///
    /// # Arguments
    /// * `caller` – must be the current treasury recipient
    /// * `fee_bps` – new fee in basis points (1 bp = 0.01%)
    ///
    /// # Panics
    /// * "Unauthorized" – if caller is not the treasury recipient
    /// * `FeeOutOfBounds` – if fee_bps is outside the configured range
    pub fn set_protocol_fee(env: Env, caller: Address, fee_bps: u32) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;
        if !(PROTOCOL_FEE_MIN_BPS..=protocol_fee_cap_bps(&env)).contains(&fee_bps) {
            return Err(ContractError::FeeOutOfBounds);
        }
        let old_fee_bps: u32 = env
            .storage()
            .persistent()
            .get::<_, u32>(&DataKey::ProtocolFee)
            .unwrap_or(PROTOCOL_FEE_DEFAULT_BPS);
        env.storage()
            .persistent()
            .set(&DataKey::ProtocolFee, &fee_bps);

        emit_protocol_fee_set(&env, caller.clone(), old_fee_bps, fee_bps);
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "set_protocol_fee"),
            audit_log::AdminActionDetail::SetProtocolFee(audit_log::AuditSetProtocolFee { before: old_fee_bps, after: fee_bps }),
        );
        Ok(())
    }

    /// #166 — Return the current protocol fee in basis points.
    ///
    /// The returned value is the canonical source of truth for fee display
    /// in frontends and analytics. Use `get_protocol_fee` to preview fees
    /// before placing bets or claiming winnings.
    ///
    /// # Returns
    /// The protocol fee in basis points (default: 200 = 2%).
    pub fn get_protocol_fee(env: Env) -> u32 {
        env.storage()
            .persistent()
            .get::<_, u32>(&DataKey::ProtocolFee)
            .unwrap_or(PROTOCOL_FEE_DEFAULT_BPS)
    }

    /// Set the maximum protocol settlement fee accepted by fee governance.
    ///
    /// The cap cannot exceed the protocol hard ceiling of 1,000 bps. Existing
    /// flat and volume-tier fees must fit under the new cap. Only the admin or
    /// treasury recipient may change this setting.
    pub fn set_max_protocol_fee_bps(
        env: Env,
        caller: Address,
        cap_bps: u32,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_admin_or_treasury_recipient(&env, &caller)?;
        if cap_bps > PROTOCOL_FEE_MAX_BPS {
            return Err(ContractError::FeeOutOfBounds);
        }

        let current_fee = env
            .storage()
            .persistent()
            .get::<_, u32>(&DataKey::ProtocolFee)
            .unwrap_or(PROTOCOL_FEE_DEFAULT_BPS);
        if current_fee > cap_bps {
            return Err(ContractError::FeeOutOfBounds);
        }
        let tiers: Option<Vec<FeeTier>> = env
            .storage()
            .persistent()
            .get(&DataKey::VolumeFeeTiers);
        if tiers
            .map(|configured| configured.iter().any(|tier| tier.fee_bps > cap_bps))
            .unwrap_or(false)
        {
            return Err(ContractError::FeeOutOfBounds);
        }

        let old_cap_bps = protocol_fee_cap_bps(&env);
        env.storage()
            .persistent()
            .set(&DataKey::ProtocolFeeCap, &cap_bps);
        env.storage().persistent().extend_ttl(
            &DataKey::ProtocolFeeCap,
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        emit_protocol_fee_cap_set(&env, caller, old_cap_bps, cap_bps);
        Ok(())
    }

    /// Return the configured maximum settlement fee in basis points.
    ///
    /// Older contract instances retain the historic 1,000 bps hard ceiling.
    pub fn get_max_protocol_fee_bps(env: Env) -> u32 {
        protocol_fee_cap_bps(&env)
    }

    /// Configure volume-based protocol fee tiers.
    ///
    /// Tiers let larger markets pay a reduced (or otherwise different) fee than
    /// the flat protocol fee. Each entry is a `(volume_threshold, fee_bps)`
    /// pair; at settlement the contract picks the highest tier whose
    /// `volume_threshold` is `<=` the pool's total volume. Pools below the first
    /// tier — and all pools when no tiers are configured — use the flat
    /// `ProtocolFee`, so the feature is fully backward compatible.
    ///
    /// Only the treasury recipient may call this. Passing an empty vector clears
    /// any configured tiers and restores flat-fee behaviour.
    ///
    /// Validation (rejected with `FeeOutOfBounds`):
    /// * at most `MAX_FEE_TIERS` (5) tiers
    /// * every `volume_threshold >= 0`
    /// * strictly ascending `volume_threshold` (no duplicates, defined order)
    /// * every `fee_bps` within `[PROTOCOL_FEE_MIN_BPS, get_max_protocol_fee_bps()]`
    ///
    /// Emits `volume_fee_tiers_set` with the caller and the full set of tiers
    /// now configured (empty when tiers were cleared).
    pub fn set_volume_fee_tiers(
        env: Env,
        caller: Address,
        tiers: Vec<FeeTier>,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;

        if tiers.len() > MAX_FEE_TIERS {
            return Err(ContractError::FeeOutOfBounds);
        }

        let mut prev_threshold: Option<i128> = None;
        for tier in tiers.iter() {
            if tier.volume_threshold < 0 {
                return Err(ContractError::FeeOutOfBounds);
            }
            if !(PROTOCOL_FEE_MIN_BPS..=protocol_fee_cap_bps(&env)).contains(&tier.fee_bps) {
                return Err(ContractError::FeeOutOfBounds);
            }
            if let Some(prev) = prev_threshold {
                if tier.volume_threshold <= prev {
                    return Err(ContractError::FeeOutOfBounds);
                }
            }
            prev_threshold = Some(tier.volume_threshold);
        }

        if tiers.is_empty() {
            env.storage().persistent().remove(&DataKey::VolumeFeeTiers);
        } else {
            env.storage()
                .persistent()
                .set(&DataKey::VolumeFeeTiers, &tiers);
            env.storage().persistent().extend_ttl(
                &DataKey::VolumeFeeTiers,
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
        }

        emit_volume_fee_tiers_set(&env, caller.clone(), tiers.clone());
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "set_volume_fee_tiers"),
            audit_log::AdminActionDetail::SetVolumeFeeTiers(audit_log::AuditSetVolumeFeeTiers { tier_count: tiers.len() }),
        );
        Ok(())
    }

    /// Return the configured volume fee tiers (empty when none are set).
    pub fn get_volume_fee_tiers(env: Env) -> Vec<FeeTier> {
        env.storage()
            .persistent()
            .get::<_, Vec<FeeTier>>(&DataKey::VolumeFeeTiers)
            .unwrap_or_else(|| Vec::new(&env))
    }

    /// Resolve the protocol fee (bps) that applies to a pool whose total volume
    /// is `volume`, honouring configured fee tiers.
    ///
    /// Returns the flat `ProtocolFee` when no tiers are configured or when the
    /// volume is below the first tier; otherwise the `fee_bps` of the highest
    /// tier whose threshold is `<= volume`.
    fn resolve_fee_bps_for_volume(env: &Env, volume: i128) -> u32 {
        let _ = protocol_fee_cap_bps(env);
        let tiers = env
            .storage()
            .persistent()
            .get::<_, Vec<FeeTier>>(&DataKey::VolumeFeeTiers)
            .unwrap_or_else(|| Vec::new(env));

        // Tiers are stored in strictly ascending threshold order, so the last
        // tier whose threshold is satisfied is the highest matching tier.
        let mut matched: Option<u32> = None;
        for tier in tiers.iter() {
            if volume >= tier.volume_threshold {
                matched = Some(tier.fee_bps);
            } else {
                break;
            }
        }

        matched.unwrap_or_else(|| Self::get_protocol_fee(env.clone()))
    }

    /// Return the protocol fee (bps) used for a settled pool's payouts: the
    /// value fixed at settlement when fee tiers applied, otherwise the live flat
    /// `ProtocolFee` (preserving pre-tier behaviour for untiered pools).
    fn pool_effective_fee_bps(env: &Env, pool_id: u32) -> i128 {
        env.storage()
            .persistent()
            .get::<_, u32>(&DataKey::PoolFeeBps(pool_id))
            .unwrap_or_else(|| Self::get_protocol_fee(env.clone())) as i128
    }

    /// Pure payout calculation shared by `preview_claimable_amount` and
    /// `claim_winnings_internal` to prevent logic drift (#1030).
    ///
    /// Returns `None` on overflow or when the pool has zero balance / no
    /// winning bets, which callers translate to their respective error /
    /// "unclaimable" signals.
    fn compute_winnings(
        user_winning_bet: i128,
        total_pool_balance: i128,
        pool_winning_total: i128,
        fee_bps: i128,
    ) -> Option<i128> {
        if total_pool_balance == 0 || pool_winning_total == 0 {
            return None;
        }
        let fee = Self::calc_protocol_fee(total_pool_balance, fee_bps)?;
        let net_pool_balance = total_pool_balance.checked_sub(fee)?;
        Self::calc_payout_share(user_winning_bet, net_pool_balance, pool_winning_total)
    }

    // ── Shared claim helpers (single-asset & multi-asset) ─────────────────────

    /// Shared auth helper for all claim paths — requires caller authentication
    /// and checks that the contract is not paused.
    fn require_claim_auth(env: &Env, user: &Address) -> Result<(), ContractError> {
        user.require_auth();
        Self::require_not_paused(env)
    }

    /// Shared helper to extract winning outcome or map pool status to claim errors.
    ///
    /// Both `claim_winnings_internal` and `claim_multi_asset_winnings` use the
    /// same status mapping so Frozen/Disputed/Cancelled/Settled handling cannot diverge.
    ///
    /// #1416 — `ResolutionPending` is rejected with `ResolutionNotFinal`. In
    /// practice the claim paths call `try_auto_finalize` first, so a
    /// `ResolutionPending` pool reaching here means the dispute window has not
    /// yet elapsed.
    fn claim_winning_outcome(pool: &Pool) -> Result<u32, ContractError> {
        match pool.status {
            PoolStatus::Settled(o) => Ok(o),
            PoolStatus::ResolutionPending(_) => Err(ContractError::ResolutionNotFinal),
            PoolStatus::Frozen => Err(ContractError::PoolIsFrozen),
            PoolStatus::Disputed => Err(ContractError::PoolIsDisputed),
            PoolStatus::Cancelled => Err(ContractError::PoolIsCancelled),
            _ => Err(ContractError::PoolNotSettled),
        }
    }

    /// Shared helper to load and validate a claimant's winning stake.
    ///
    /// Reads `UserOutcomeBets` (falling back to legacy `UserBet` fields) and
    /// returns `NoWinningsToClaim` when the caller has no stake on the winning
    /// outcome. Used by both single- and multi-asset claim paths.
    fn claim_user_winning_stake(
        env: &Env,
        pool_id: u32,
        user: Address,
        user_bet: &UserBet,
        winning_outcome: u32,
    ) -> Result<i128, ContractError> {
        let bets = Self::read_user_outcome_bets(env, pool_id, user, user_bet);
        let stake = bets.get(winning_outcome).unwrap_or(0);
        if stake == 0 {
            return Err(ContractError::NoWinningsToClaim);
        }
        Ok(stake)
    }

    /// Shared helper for protocol fee calculation: floor(amount * fee_bps / 10_000).
    ///
    /// Split the amount into quotient and remainder before multiplying. This
    /// preserves floor rounding while avoiding an overflowing intermediate
    /// product for large valid token amounts.
    fn calc_protocol_fee(amount: i128, fee_bps: i128) -> Option<i128> {
        if amount < 0 || !(0..=10_000).contains(&fee_bps) {
            return None;
        }
        let whole = amount.checked_div(10_000)?;
        let remainder = amount.checked_rem(10_000)?;
        whole
            .checked_mul(fee_bps)?
            .checked_add(remainder.checked_mul(fee_bps)?.checked_div(10_000)?)
    }

    /// Shared helper for proportional payout: floor(user_stake * net_pool / total_winning).
    fn calc_payout_share(user_stake: i128, net_pool: i128, total_winning: i128) -> Option<i128> {
        if total_winning <= 0 || user_stake < 0 || user_stake > total_winning || net_pool < 0 {
            return None;
        }
        if user_stake == total_winning {
            return Some(net_pool);
        }
        user_stake.checked_mul(net_pool)?.checked_div(total_winning)
    }

    /// Shared helper that wraps `calc_protocol_fee` + `calc_payout_share` for a
    /// single outcome-to-token payout. Equivalent to `compute_winnings` but
    /// exposed as a named helper so multi-asset per-token math can reuse it
    /// without duplicating the fee-then-divide sequence.
    #[allow(dead_code)]
    fn compute_payout_for_outcome(
        user_stake: i128,
        total_for_token: i128,
        total_winning: i128,
        fee_bps: i128,
    ) -> Option<i128> {
        Self::compute_winnings(user_stake, total_for_token, total_winning, fee_bps)
    }

    /// Set per-pool bet limits.
    ///
    /// Only the treasury recipient may call this (same permission model as
    /// other admin configuration).
    ///
    /// - `min_bet` must be >= 0
    /// - `max_bet` must be >= 0, and either be 0 (no max) or >= `min_bet`
    pub fn set_pool_bet_limits(
        env: Env,
        caller: Address,
        pool_id: u32,
        min_bet: i128,
        max_bet: i128,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;

        // Ensure pool exists.
        let _pool_exists: Pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        if min_bet < 0 || max_bet < 0 {
            return Err(ContractError::InvalidBetAmount);
        }
        if max_bet != 0 && min_bet > max_bet {
            return Err(ContractError::InvalidBetAmount);
        }

        let old_min_bet: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::PoolMinBet(pool_id))
            .unwrap_or(0);
        let old_max_bet: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::PoolMaxBet(pool_id))
            .unwrap_or(0);

        env.storage()
            .persistent()
            .set(&DataKey::PoolMinBet(pool_id), &min_bet);
        env.storage()
            .persistent()
            .set(&DataKey::PoolMaxBet(pool_id), &max_bet);

        // Keep bet limit entries alive alongside the pool for UI reads.
        env.storage().persistent().extend_ttl(
            &DataKey::PoolMinBet(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        env.storage().persistent().extend_ttl(
            &DataKey::PoolMaxBet(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        emit_pool_bet_limits_set(&env, pool_id, old_min_bet, old_max_bet, min_bet, max_bet);
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "set_pool_bet_limits"),
            audit_log::AdminActionDetail::SetPoolBetLimits(audit_log::AuditSetPoolBetLimits {
                pool_id,
                old_min: old_min_bet,
                old_max: old_max_bet,
                new_min: min_bet,
                new_max: max_bet,
            }),
        );
        Ok(())
    }

    pub fn set_pool_position_cap(
        env: Env,
        caller: Address,
        pool_id: u32,
        max_position: i128,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;

        let _pool_exists: Pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        if max_position < 0 {
            return Err(ContractError::InvalidBetAmount);
        }

        let key = DataKey::PoolPositionCap(pool_id);
        let old_cap: i128 = env.storage().persistent().get(&key).unwrap_or(0);
        env.storage().persistent().set(&key, &max_position);
        env.storage()
            .persistent()
            .extend_ttl(&key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);

        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "set_pool_position_cap"),
            audit_log::AdminActionDetail::SetPoolPositionCap(audit_log::AuditSetPoolPositionCap {
                pool_id,
                old_cap,
                new_cap: max_position,
            }),
        );
        Ok(())
    }

    pub fn get_pool_position_cap(env: Env, pool_id: u32) -> i128 {
        env.storage()
            .persistent()
            .get(&DataKey::PoolPositionCap(pool_id))
            .unwrap_or(0)
    }

    /// Configure pool circuit breaker for large pools.
    ///
    /// Only treasury recipient can modify this config.
    /// - `max_pool_size` must be >= 0 (0 disables cap)
    /// - `large_pool_threshold` must be >= 0 (0 disables auto-cooling)
    /// - If threshold > 0 then `cooling_period_secs` must be > 0
    /// - If both are set, `max_pool_size` must be 0 (disabled) or >= threshold
    pub fn set_circuit_breaker_config(
        env: Env,
        caller: Address,
        max_pool_size: i128,
        large_pool_threshold: i128,
        cooling_period_secs: u64,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;
        if max_pool_size < 0 || large_pool_threshold < 0 {
            return Err(ContractError::InvalidBetAmount);
        }
        if large_pool_threshold > 0 && cooling_period_secs == 0 {
            return Err(ContractError::InvalidCoolingPeriod);
        }
        if max_pool_size > 0 && large_pool_threshold > 0 && max_pool_size < large_pool_threshold {
            return Err(ContractError::InvalidBetAmount);
        }

        let old_max_pool_size: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::MaxPoolSize)
            .unwrap_or(0);
        let old_large_pool_threshold: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::LargePoolThreshold)
            .unwrap_or(0);
        let old_cooling_period_secs: u64 = env
            .storage()
            .persistent()
            .get(&DataKey::LargePoolCoolingPeriodSecs)
            .unwrap_or(0);

        env.storage()
            .persistent()
            .set(&DataKey::MaxPoolSize, &max_pool_size);
        env.storage()
            .persistent()
            .set(&DataKey::LargePoolThreshold, &large_pool_threshold);
        env.storage()
            .persistent()
            .set(&DataKey::LargePoolCoolingPeriodSecs, &cooling_period_secs);

        emit_circuit_breaker_config_set(
            &env,
            old_max_pool_size,
            old_large_pool_threshold,
            old_cooling_period_secs,
            max_pool_size,
            large_pool_threshold,
            cooling_period_secs,
        );
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "set_circuit_breaker_config"),
            audit_log::AdminActionDetail::SetCircuitBreakerConfig(audit_log::AuditSetCircuitBreakerConfig {
                max_pool_size,
                large_pool_threshold,
                cooling_period_secs,
            }),
        );
        Ok(())
    }

    /// Read current circuit breaker config.
    pub fn get_circuit_breaker_config(env: Env) -> CircuitBreakerConfig {
        CircuitBreakerConfig {
            max_pool_size: env
                .storage()
                .persistent()
                .get::<_, i128>(&DataKey::MaxPoolSize)
                .unwrap_or(DEFAULT_MAX_POOL_SIZE_STROOPS),
            large_pool_threshold: env
                .storage()
                .persistent()
                .get::<_, i128>(&DataKey::LargePoolThreshold)
                .unwrap_or(DEFAULT_LARGE_POOL_THRESHOLD_STROOPS),
            cooling_period_secs: env
                .storage()
                .persistent()
                .get::<_, u64>(&DataKey::LargePoolCoolingPeriodSecs)
                .unwrap_or(DEFAULT_LARGE_POOL_COOLING_PERIOD_SECS),
        }
    }

    /// #1444 — Configure the oracle staleness threshold.
    ///
    /// Only treasury recipient may call this. When `threshold_secs > 0`,
    /// `place_bet` and `settle_pool` reject operations on any pool whose last
    /// oracle (`update_twap`) update is older than the threshold. A value of
    /// `0` disables the check entirely (default).
    pub fn set_stale_oracle_threshold(
        env: Env,
        caller: Address,
        threshold_secs: u64,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;

        let old_threshold: u64 = env
            .storage()
            .persistent()
            .get(&DataKey::StaleOracleThresholdSecs)
            .unwrap_or(DEFAULT_STALE_ORACLE_THRESHOLD_SECS);

        env.storage()
            .persistent()
            .set(&DataKey::StaleOracleThresholdSecs, &threshold_secs);

        emit_stale_oracle_threshold_set(&env, old_threshold, threshold_secs);
        Ok(())
    }

    /// #1444 — Read the current oracle staleness threshold (seconds).
    ///
    /// Returns `0` when the check is disabled (default).
    pub fn get_stale_oracle_threshold(env: Env) -> u64 {
        env.storage()
            .persistent()
            .get(&DataKey::StaleOracleThresholdSecs)
            .unwrap_or(DEFAULT_STALE_ORACLE_THRESHOLD_SECS)
    }

    /// #1444 — Returns `true` when the pool's oracle feed is considered fresh
    /// (staleness check is disabled or last update is within the threshold).
    /// Returns `false` when the feed is stale.
    pub fn is_oracle_fresh(env: Env, pool_id: u32) -> bool {
        Self::check_oracle_freshness(&env, pool_id).is_ok()
    }

    /// #1706 — Set the per-market cumulative protocol-fee cap (in stroops).
    ///
    /// Once the treasury has accrued `cap_stroops` worth of protocol fees from
    /// a single market, further accrual on that market is clamped to the
    /// remaining allowance. A value of `0` disables the cap and preserves the
    /// pre-feature behaviour where fees accrue without a market ceiling.
    ///
    /// Only the treasury recipient may call this.
    pub fn set_protocol_fee_per_market_cap(
        env: Env,
        caller: Address,
        cap_stroops: i128,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;
        if cap_stroops < 0 {
            return Err(ContractError::FeeOutOfBounds);
        }
        env.storage()
            .persistent()
            .set(&DataKey::ProtocolFeePerMarketCap, &cap_stroops);
        Ok(())
    }

    /// #1706 — Read the configured per-market cumulative protocol-fee cap.
    /// Returns `0` when the cap is disabled.
    pub fn get_protocol_fee_per_market_cap(env: Env) -> i128 {
        protocol_fee_per_market_cap(&env)
    }

    /// Configure per-wallet rate limiting.
    ///
    /// Only treasury recipient may call this.
    /// - `max_bets_per_window == 0` OR `window_secs == 0` disables limiter
    /// - Otherwise both must be > 0
    pub fn set_rate_limit_config(
        env: Env,
        caller: Address,
        max_bets_per_window: u32,
        window_secs: u64,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;
        if (max_bets_per_window == 0 && window_secs > 0)
            || (max_bets_per_window > 0 && window_secs == 0)
        {
            return Err(ContractError::InvalidRateLimitConfig);
        }

        let old_max_bets_per_window: u32 = env
            .storage()
            .persistent()
            .get(&DataKey::RateLimitMaxBetsPerWindow)
            .unwrap_or(0);
        let old_window_secs: u64 = env
            .storage()
            .persistent()
            .get(&DataKey::RateLimitWindowSecs)
            .unwrap_or(0);

        env.storage()
            .persistent()
            .set(&DataKey::RateLimitMaxBetsPerWindow, &max_bets_per_window);
        env.storage()
            .persistent()
            .set(&DataKey::RateLimitWindowSecs, &window_secs);

        emit_rate_limit_config_set(
            &env,
            old_max_bets_per_window,
            old_window_secs,
            max_bets_per_window,
            window_secs,
        );
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "set_rate_limit_config"),
            audit_log::AdminActionDetail::SetRateLimitConfig(audit_log::AuditSetRateLimitConfig {
                max_bets_per_window,
                window_secs,
            }),
        );
        Ok(())
    }

    /// Return configured per-wallet rate limiting thresholds.
    pub fn get_rate_limit_config(env: Env) -> RateLimitConfig {
        RateLimitConfig {
            max_bets_per_window: env
                .storage()
                .persistent()
                .get::<_, u32>(&DataKey::RateLimitMaxBetsPerWindow)
                .unwrap_or(0),
            window_secs: env
                .storage()
                .persistent()
                .get::<_, u64>(&DataKey::RateLimitWindowSecs)
                .unwrap_or(0),
        }
    }

    /// Return live per-wallet usage against current rate-limit config.
    pub fn get_wallet_rate_limit_status(env: Env, user: Address) -> WalletRateLimitStatus {
        let cfg = Self::get_rate_limit_config(env.clone());
        let now = env.ledger().timestamp();
        let state = env
            .storage()
            .persistent()
            .get::<_, WalletRateLimitState>(&DataKey::WalletRateLimit(user))
            .unwrap_or(WalletRateLimitState {
                window_start: now,
                used: 0,
            });
        let (window_start, used) =
            if cfg.window_secs > 0 && now.saturating_sub(state.window_start) >= cfg.window_secs {
                (now, 0u32)
            } else {
                (state.window_start, state.used)
            };
        let remaining = cfg.max_bets_per_window.saturating_sub(used);

        WalletRateLimitStatus {
            max_bets_per_window: cfg.max_bets_per_window,
            window_secs: cfg.window_secs,
            window_start,
            used,
            remaining,
        }
    }

    // ── #705 Per-user betting limits and exposure caps ──────────────────────

    /// Configure per-user betting limits and exposure caps.
    ///
    /// Only the treasury recipient may call this. All values are optional;
    /// pass 0 to disable a specific limit.
    ///
    /// - `max_exposure_per_pool_bps`: max exposure as % of pool volume (bps).
    ///   e.g., 1000 = 10%. 0 disables.
    /// - `max_bet_per_transaction`: max bet size per tx in stroops. 0 disables.
    /// - `daily_loss_limit`: max loss per day in stroops. 0 disables.
    /// - `daily_loss_window_secs`: window for daily loss (default 86400).
    /// - `weekly_loss_limit`: max loss per week in stroops. 0 disables.
    /// - `weekly_loss_window_secs`: window for weekly loss (default 604800).
    /// - `large_bet_cooldown_secs`: cooldown after large bet. 0 disables.
    /// - `large_bet_threshold`: stroops threshold for cooldown. 0 disables.
    pub fn set_user_exposure_config(
        env: Env,
        caller: Address,
        max_exposure_per_pool_bps: u32,
        max_bet_per_transaction: i128,
        daily_loss_limit: i128,
        daily_loss_window_secs: u64,
        weekly_loss_limit: i128,
        weekly_loss_window_secs: u64,
        large_bet_cooldown_secs: u64,
        large_bet_threshold: i128,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;

        if max_exposure_per_pool_bps > 10_000 {
            return Err(ContractError::FeeOutOfBounds);
        }
        if max_bet_per_transaction < 0
            || daily_loss_limit < 0
            || weekly_loss_limit < 0
            || large_bet_threshold < 0
        {
            return Err(ContractError::InvalidBetAmount);
        }

        let config = UserExposureConfig {
            max_exposure_per_pool_bps,
            max_bet_per_transaction,
            daily_loss_limit,
            daily_loss_window_secs,
            weekly_loss_limit,
            weekly_loss_window_secs,
            large_bet_cooldown_secs,
            large_bet_threshold,
        };

        env.storage().persistent().set(
            &DataKey::UserMaxExposurePerPoolBps,
            &config.max_exposure_per_pool_bps,
        );
        env.storage().persistent().set(
            &DataKey::UserMaxBetPerTransaction,
            &config.max_bet_per_transaction,
        );
        env.storage()
            .persistent()
            .set(&DataKey::UserDailyLossLimit, &config.daily_loss_limit);
        env.storage().persistent().set(
            &DataKey::UserDailyLossWindowSecs,
            &config.daily_loss_window_secs,
        );
        env.storage()
            .persistent()
            .set(&DataKey::UserWeeklyLossLimit, &config.weekly_loss_limit);
        env.storage().persistent().set(
            &DataKey::UserWeeklyLossWindowSecs,
            &config.weekly_loss_window_secs,
        );
        env.storage().persistent().set(
            &DataKey::UserLargeBetCooldownSecs,
            &config.large_bet_cooldown_secs,
        );
        env.storage()
            .persistent()
            .set(&DataKey::UserLargeBetThreshold, &config.large_bet_threshold);

        emit_user_exposure_config_set(
            &env,
            max_exposure_per_pool_bps,
            max_bet_per_transaction,
            daily_loss_limit,
            weekly_loss_limit,
            large_bet_cooldown_secs,
            large_bet_threshold,
        );
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "set_user_exposure_config"),
            audit_log::AdminActionDetail::SetUserExposureConfig(audit_log::AuditSetUserExposureConfig {
                max_exposure_per_pool_bps,
                max_bet_per_tx: max_bet_per_transaction,
                daily_loss_limit,
                weekly_loss_limit,
            }),
        );
        Ok(())
    }

    /// Return the current per-user exposure configuration.
    pub fn get_user_exposure_config(env: Env) -> UserExposureConfig {
        UserExposureConfig {
            max_exposure_per_pool_bps: env
                .storage()
                .persistent()
                .get(&DataKey::UserMaxExposurePerPoolBps)
                .unwrap_or(0),
            max_bet_per_transaction: env
                .storage()
                .persistent()
                .get(&DataKey::UserMaxBetPerTransaction)
                .unwrap_or(0),
            daily_loss_limit: env
                .storage()
                .persistent()
                .get(&DataKey::UserDailyLossLimit)
                .unwrap_or(0),
            daily_loss_window_secs: env
                .storage()
                .persistent()
                .get(&DataKey::UserDailyLossWindowSecs)
                .unwrap_or(86400),
            weekly_loss_limit: env
                .storage()
                .persistent()
                .get(&DataKey::UserWeeklyLossLimit)
                .unwrap_or(0),
            weekly_loss_window_secs: env
                .storage()
                .persistent()
                .get(&DataKey::UserWeeklyLossWindowSecs)
                .unwrap_or(604800),
            large_bet_cooldown_secs: env
                .storage()
                .persistent()
                .get(&DataKey::UserLargeBetCooldownSecs)
                .unwrap_or(0),
            large_bet_threshold: env
                .storage()
                .persistent()
                .get(&DataKey::UserLargeBetThreshold)
                .unwrap_or(0),
        }
    }

    /// Return the user's current exposure in a specific pool (total outstanding bets).
    pub fn get_user_pool_exposure(env: Env, user: Address, pool_id: u32) -> i128 {
        env.storage()
            .persistent()
            .get(&DataKey::UserExposurePerPool(user, pool_id))
            .unwrap_or(0)
    }

    /// Internal: read a loss-tracking entry, rolling the window forward when the
    /// configured window has elapsed since `window_start`.
    ///
    /// Both the pre-bet check and the post-bet write go through here so that a
    /// bet can never be validated against one window and recorded into another.
    /// A `window_secs` of 0 disables the roll-over and keeps a single window
    /// open indefinitely.
    fn load_loss_state(
        env: &Env,
        key: &DataKey,
        now: u64,
        window_secs: u64,
    ) -> UserLossTrackingState {
        let state = env
            .storage()
            .persistent()
            .get::<_, UserLossTrackingState>(key)
            .unwrap_or(UserLossTrackingState {
                window_start: now,
                loss: 0,
            });

        if window_secs > 0 && now.saturating_sub(state.window_start) >= window_secs {
            UserLossTrackingState {
                window_start: now,
                loss: 0,
            }
        } else {
            state
        }
    }

    /// Return the user's current daily loss tracking state.
    pub fn get_user_daily_loss_status(env: Env, user: Address) -> UserLossTrackingState {
        let config = Self::get_user_exposure_config(env.clone());
        let now = env.ledger().timestamp();
        Self::load_loss_state(
            &env,
            &DataKey::UserDailyLossState(user),
            now,
            config.daily_loss_window_secs,
        )
    }

    /// Return the user's current weekly loss tracking state.
    pub fn get_user_weekly_loss_status(env: Env, user: Address) -> UserLossTrackingState {
        let config = Self::get_user_exposure_config(env.clone());
        let now = env.ledger().timestamp();
        Self::load_loss_state(
            &env,
            &DataKey::UserWeeklyLossState(user),
            now,
            config.weekly_loss_window_secs,
        )
    }

    fn check_pool_position_cap(
        env: &Env,
        user: &Address,
        pool_id: u32,
        amount: i128,
    ) -> Result<(), ContractError> {
        let cap: i128 = Self::get_pool_position_cap(env.clone(), pool_id);
        if cap <= 0 {
            return Ok(());
        }

        let current_exposure: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::UserExposurePerPool(user.clone(), pool_id))
            .unwrap_or(0);
        let new_exposure = current_exposure
            .checked_add(amount)
            .ok_or(ContractError::PoolTotalOverflow)?;
        if new_exposure > cap {
            return Err(ContractError::ExposureLimitExceeded);
        }
        Ok(())
    }

    /// Internal: check all user exposure limits before placing a bet.
    /// Returns Ok(()) if the bet is allowed, or an appropriate error.
    fn check_user_exposure_limits(
        env: &Env,
        user: &Address,
        pool_id: u32,
        amount: i128,
    ) -> Result<(), ContractError> {
        let config = Self::get_user_exposure_config(env.clone());

        // Check max bet per transaction
        if config.max_bet_per_transaction > 0 && amount > config.max_bet_per_transaction {
            emit_user_bet_limit_exceeded(
                env,
                user.clone(),
                pool_id,
                amount,
                config.max_bet_per_transaction,
            );
            return Err(ContractError::BetExceedsMaxBetPerTx);
        }

        // Check exposure per pool
        if config.max_exposure_per_pool_bps > 0 {
            let current_exposure: i128 = env
                .storage()
                .persistent()
                .get(&DataKey::UserExposurePerPool(user.clone(), pool_id))
                .unwrap_or(0);
            let new_exposure = current_exposure
                .checked_add(amount)
                .ok_or(ContractError::PoolTotalOverflow)?;

            // Use the per-outcome vector so multi-outcome pools do not rely on
            // legacy binary mirrors.
            let pool: Pool = env
                .storage()
                .persistent()
                .get(&DataKey::Pool(pool_id))
                .ok_or(ContractError::PoolNotFound)?;
            let pool_volume = Self::sum_totals(&Self::read_outcome_totals(env, pool_id, &pool))?;
            let max_exposure = pool_volume
                .checked_mul(config.max_exposure_per_pool_bps as i128)
                .ok_or(ContractError::PoolTotalOverflow)?
                / 10_000;

            if max_exposure > 0 && new_exposure > max_exposure {
                emit_user_exposure_limit_exceeded(
                    env,
                    user.clone(),
                    pool_id,
                    new_exposure,
                    max_exposure,
                );
                return Err(ContractError::ExposureLimitExceeded);
            }
        }

        // Check daily loss limit. The accumulated total comes from storage, so
        // the cap applies across every bet in the window, not just this one.
        if config.daily_loss_limit > 0 {
            let now = env.ledger().timestamp();
            let daily_state = Self::load_loss_state(
                env,
                &DataKey::UserDailyLossState(user.clone()),
                now,
                config.daily_loss_window_secs,
            );

            // For a bet, we don't know if it will win or lose yet, so we track the bet amount
            // as potential loss. The actual loss is updated on settlement.
            let potential_loss = daily_state
                .loss
                .checked_add(amount)
                .ok_or(ContractError::PoolTotalOverflow)?;
            if potential_loss > config.daily_loss_limit {
                emit_user_daily_loss_limit_exceeded(
                    env,
                    user.clone(),
                    potential_loss,
                    config.daily_loss_limit,
                );
                return Err(ContractError::DailyLossLimitExceeded);
            }
        }

        // Check weekly loss limit
        if config.weekly_loss_limit > 0 {
            let now = env.ledger().timestamp();
            let weekly_state = Self::load_loss_state(
                env,
                &DataKey::UserWeeklyLossState(user.clone()),
                now,
                config.weekly_loss_window_secs,
            );

            let potential_loss = weekly_state
                .loss
                .checked_add(amount)
                .ok_or(ContractError::PoolTotalOverflow)?;
            if potential_loss > config.weekly_loss_limit {
                emit_user_weekly_loss_limit_exceeded(
                    env,
                    user.clone(),
                    potential_loss,
                    config.weekly_loss_limit,
                );
                return Err(ContractError::WeeklyLossLimitExceeded);
            }
        }

        // Check large bet cooldown against the timestamp of the user's last
        // large bet in this pool, written by `record_user_bet_limits_state`.
        if config.large_bet_cooldown_secs > 0
            && config.large_bet_threshold > 0
            && amount >= config.large_bet_threshold
        {
            let now = env.ledger().timestamp();
            // Absence of the key means the wallet has not yet placed a large
            // bet here. A stored 0 is a real timestamp, so presence — not a
            // non-zero sentinel — is what distinguishes the two.
            let last_large_bet_ts: Option<u64> = env
                .storage()
                .persistent()
                .get(&DataKey::LastLargeBetTimestamp(user.clone(), pool_id));

            if last_large_bet_ts
                .is_some_and(|ts| now.saturating_sub(ts) < config.large_bet_cooldown_secs)
            {
                emit_user_large_bet_cooldown_active(
                    env,
                    user.clone(),
                    amount,
                    config.large_bet_cooldown_secs,
                );
                return Err(ContractError::LargeBetCooldownActive);
            }
        }

        Ok(())
    }

    /// Internal: persist the per-wallet bet-limit state after a bet is accepted.
    ///
    /// `check_user_exposure_limits` validates a bet against the accumulated
    /// daily and weekly totals; without this write those totals would stay at
    /// zero and each limit would only ever reject a single oversized bet.
    /// `amount` is the same value the check was given, so the recorded total
    /// and the validated total stay in step.
    ///
    /// State is only written for limits the admin has enabled, so wallets pay
    /// no storage cost for caps that are switched off.
    fn record_user_bet_limits_state(env: &Env, user: &Address, pool_id: u32, amount: i128) {
        let config = Self::get_user_exposure_config(env.clone());
        let now = env.ledger().timestamp();

        if config.daily_loss_limit > 0 {
            let key = DataKey::UserDailyLossState(user.clone());
            let mut state = Self::load_loss_state(env, &key, now, config.daily_loss_window_secs);
            state.loss = state.loss.saturating_add(amount);
            env.storage().persistent().set(&key, &state);
            env.storage()
                .persistent()
                .extend_ttl(&key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);
        }

        if config.weekly_loss_limit > 0 {
            let key = DataKey::UserWeeklyLossState(user.clone());
            let mut state = Self::load_loss_state(env, &key, now, config.weekly_loss_window_secs);
            state.loss = state.loss.saturating_add(amount);
            env.storage().persistent().set(&key, &state);
            env.storage()
                .persistent()
                .extend_ttl(&key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);
        }

        // #811 — Record large bet timestamp so the cooldown can be enforced.
        if config.large_bet_cooldown_secs > 0
            && config.large_bet_threshold > 0
            && amount >= config.large_bet_threshold
        {
            let key = DataKey::LastLargeBetTimestamp(user.clone(), pool_id);
            env.storage().persistent().set(&key, &now);
            env.storage()
                .persistent()
                .extend_ttl(&key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);
        }
    }

    /// Internal: update user exposure after a bet is placed.
    fn update_user_exposure(env: &Env, user: &Address, pool_id: u32, amount: i128) {
        let key = DataKey::UserExposurePerPool(user.clone(), pool_id);
        let current: i128 = env.storage().persistent().get(&key).unwrap_or(0);
        let new_exposure = current.saturating_add(amount);
        env.storage().persistent().set(&key, &new_exposure);
        env.storage()
            .persistent()
            .extend_ttl(&key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);
    }

    /// Internal: reduce user exposure when a claim or refund happens.
    fn reduce_user_exposure(env: &Env, user: &Address, pool_id: u32, amount: i128) {
        let key = DataKey::UserExposurePerPool(user.clone(), pool_id);
        let current: i128 = env.storage().persistent().get(&key).unwrap_or(0);
        let new_exposure = current.saturating_sub(amount);
        if new_exposure > 0 {
            env.storage().persistent().set(&key, &new_exposure);
        } else {
            env.storage().persistent().remove(&key);
        }
    }

    /// #193 — Return the complete contract configuration in a single call.
    ///
    /// Provides all configuration values needed for frontend bootstrapping
    /// and diagnostics. This replaces multiple individual reads and provides
    /// a stable interface for consumers.
    ///
    /// # Returns
    /// `ContractConfig` with token address, treasury recipient, creation fee,
    /// protocol fee, and event schema version.
    pub fn get_config(env: Env) -> Result<ContractConfig, ContractError> {
        let token: Address = env
            .storage()
            .persistent()
            .get(&DataKey::Token)
            .ok_or(ContractError::NotInitialized)?;
        let treasury_recipient: Address = env
            .storage()
            .persistent()
            .get(&DataKey::TreasuryRecipient)
            .ok_or(ContractError::NotInitialized)?;
        let creation_fee: i128 = env
            .storage()
            .persistent()
            .get::<_, i128>(&DataKey::CreationFee)
            .unwrap_or(0);
        let protocol_fee_bps: u32 = env
            .storage()
            .persistent()
            .get::<_, u32>(&DataKey::ProtocolFee)
            .unwrap_or(PROTOCOL_FEE_DEFAULT_BPS);

        Ok(ContractConfig {
            token,
            treasury_recipient,
            creation_fee,
            protocol_fee_bps,
            event_schema_version: Symbol::new(&env, EVENT_SCHEMA_VERSION),
            contract_state_version: env
                .storage()
                .persistent()
                .get(&DataKey::ContractVersion)
                .unwrap_or(Symbol::new(&env, CONTRACT_STATE_VERSION)),
        })
    }

    /// Normalize a Soroban `String` to a comparable form by converting to
    /// lowercase bytes and stripping leading/trailing ASCII spaces.
    /// Uses a fixed 64-byte stack buffer — outcome labels longer than 64 bytes
    /// are compared on their first 64 bytes only, which is sufficient for
    /// practical market labels.
    fn normalize_outcome(env: &Env, s: &String) -> soroban_sdk::Bytes {
        let len = s.len() as usize;
        let mut raw = vec![0u8; len];
        s.copy_into_slice(&mut raw);
        let copy_len = if len < 64 { len } else { 64 };
        let mut buf = [0u8; 64];
        let mut i = 0usize;
        while i < copy_len {
            buf[i] = raw[i];
            i += 1;
        }

        let mut start = 0usize;
        let mut end = copy_len;
        while start < end && buf[start] == b' ' {
            start += 1;
        }
        while end > start && buf[end - 1] == b' ' {
            end -= 1;
        }

        let mut result = soroban_sdk::Bytes::new(env);
        let mut i = start;
        while i < end {
            let b = buf[i];
            let lower = if b.is_ascii_uppercase() { b + 32 } else { b };
            result.push_back(lower);
            i += 1;
        }
        result
    }

    /// Validate that a string is not empty or whitespace-only.
    fn validate_non_empty_string(
        s: &String,
        empty_err: ContractError,
        ws_err: ContractError,
    ) -> Result<(), ContractError> {
        let len = s.len() as usize;
        if len == 0 {
            return Err(empty_err);
        }

        let mut raw = vec![0u8; len];
        s.copy_into_slice(&mut raw);
        let mut has_non_whitespace = false;
        let mut i = 0usize;
        while i < len {
            let b = raw[i];
            if b != b' ' && b != b'\t' && b != b'\n' && b != b'\r' {
                has_non_whitespace = true;
                break;
            }
            i += 1;
        }

        if !has_non_whitespace {
            return Err(ws_err);
        }
        Ok(())
    }

    fn string_starts_with(s: &String, prefix: &[u8]) -> bool {
        let len = s.len() as usize;
        if len < prefix.len() {
            return false;
        }
        let mut raw = vec![0u8; len];
        s.copy_into_slice(&mut raw);
        let mut i = 0usize;
        while i < prefix.len() {
            if raw[i] != prefix[i] {
                return false;
            }
            i += 1;
        }
        true
    }

    fn validate_metadata_uri(uri: &Option<String>) -> Result<(), ContractError> {
        if let Some(value) = uri {
            if value.len() > MAX_METADATA_URI_LENGTH {
                return Err(ContractError::DescriptionTooLong);
            }
            if !Self::string_starts_with(value, b"https://")
                && !Self::string_starts_with(value, b"ipfs://")
                && !Self::string_starts_with(value, b"ar://")
            {
                return Err(ContractError::InvalidOutcome);
            }
        }
        Ok(())
    }

    fn validate_outcomes(env: &Env, outcomes: &Vec<String>) -> Result<(), ContractError> {
        if outcomes.len() < MIN_OUTCOME_COUNT || outcomes.len() > MAX_OUTCOME_COUNT {
            return Err(if outcomes.len() > MAX_OUTCOME_COUNT {
                ContractError::TooManyOutcomes
            } else {
                ContractError::InvalidOutcome
            });
        }

        for i in 0..outcomes.len() {
            let outcome = outcomes.get(i).ok_or(ContractError::InvalidOutcome)?;
            Self::validate_non_empty_string(
                &outcome,
                ContractError::OutcomeEmpty,
                ContractError::StringWhitespaceOnly,
            )?;
            if outcome.len() > MAX_OUTCOME_LENGTH {
                return Err(ContractError::OutcomeTooLong);
            }

            for j in (i + 1)..outcomes.len() {
                let other = outcomes.get(j).ok_or(ContractError::InvalidOutcome)?;
                if Self::normalize_outcome(env, &outcome) == Self::normalize_outcome(env, &other) {
                    return Err(ContractError::DuplicateOutcomeLabels);
                }
            }
        }

        Ok(())
    }

    fn read_outcomes(env: &Env, pool_id: u32, pool: &Pool) -> Vec<String> {
        if let Some(outcomes) = env
            .storage()
            .persistent()
            .get::<_, Vec<String>>(&DataKey::PoolOutcomes(pool_id))
        {
            return outcomes;
        }
        let mut outcomes = Vec::new(env);
        outcomes.push_back(pool.outcome_a_name.clone());
        outcomes.push_back(pool.outcome_b_name.clone());
        outcomes
    }

    pub(crate) fn read_outcome_totals(env: &Env, pool_id: u32, pool: &Pool) -> Vec<i128> {
        if let Some(totals) = env
            .storage()
            .persistent()
            .get::<_, Vec<i128>>(&DataKey::PoolOutcomeTotals(pool_id))
        {
            return totals;
        }
        // #1415 — Legacy pools predate `PoolOutcomeTotals`. Rebuild the vector
        // from the legacy binary fields, but size it to the pool's actual label
        // set so the result always aligns 1:1 with `read_outcomes`. Without
        // this, a multi-outcome pool missing its totals key would report two
        // totals alongside N labels, and settlement could index a different
        // outcome than the one the UI rendered.
        let outcomes = Self::read_outcomes(env, pool_id, pool);
        let mut totals = Vec::new(env);
        totals.push_back(pool.total_a);
        if outcomes.len() > 1 {
            totals.push_back(pool.total_b);
        }
        while totals.len() < outcomes.len() {
            totals.push_back(0);
        }
        totals
    }

    pub(crate) fn read_user_outcome_bets(
        env: &Env,
        pool_id: u32,
        user: Address,
        bet: &UserBet,
    ) -> Vec<i128> {
        if let Some(amounts) = env
            .storage()
            .persistent()
            .get::<_, Vec<i128>>(&DataKey::UserOutcomeBets(pool_id, user))
        {
            return amounts;
        }
        let mut amounts = Vec::new(env);
        amounts.push_back(bet.amount_a);
        amounts.push_back(bet.amount_b);
        amounts
    }

    pub(crate) fn sum_totals(totals: &Vec<i128>) -> Result<i128, ContractError> {
        let mut total = 0i128;
        for value in totals.iter() {
            total = total
                .checked_add(value)
                .ok_or(ContractError::PoolTotalOverflow)?;
        }
        Ok(total)
    }

    fn current_odds_for_outcome(totals: &Vec<i128>, outcome: u32) -> Result<i128, ContractError> {
        if outcome >= totals.len() {
            return Err(ContractError::InvalidOutcome);
        }
        if totals.is_empty() {
            return Err(ContractError::InvalidOutcome);
        }

        let total = Self::sum_totals(totals)?;
        if total <= 0 {
            return Ok(ODDS_SCALE / totals.len() as i128);
        }

        Ok((totals.get(outcome).ok_or(ContractError::InvalidOutcome)? * ODDS_SCALE) / total)
    }

    fn current_odds(env: &Env, pool_id: u32, pool: &Pool) -> Result<Vec<i128>, ContractError> {
        let totals = Self::read_outcome_totals(env, pool_id, pool);
        let mut odds = Vec::new(env);
        for outcome in 0..totals.len() {
            odds.push_back(Self::current_odds_for_outcome(&totals, outcome)?);
        }
        Ok(odds)
    }

    fn extend_twap_ttl(env: &Env, pool_id: u32, outcome: u32) {
        env.storage().persistent().extend_ttl(
            &DataKey::TwapState(pool_id, outcome),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        env.storage().persistent().extend_ttl(
            &DataKey::TwapSnapshots(pool_id, outcome),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
    }

    fn write_twap_checkpoint(env: &Env, pool_id: u32, outcome: u32, state: &TwapState) {
        let key = DataKey::TwapSnapshots(pool_id, outcome);
        let mut snapshots = env
            .storage()
            .persistent()
            .get::<_, Vec<TwapSnapshot>>(&key)
            .unwrap_or_else(|| Vec::new(env));
        snapshots.push_back(TwapSnapshot {
            timestamp: state.last_updated_at,
            odds: state.last_odds,
            cumulative_odds_time: state.cumulative_odds_time,
        });
        while snapshots.len() > MAX_TWAP_SNAPSHOTS {
            snapshots.remove(0);
        }
        env.storage().persistent().set(&key, &snapshots);
    }

    fn initialize_twap_for_pool(
        env: &Env,
        pool_id: u32,
        outcome_count: u32,
        twap_period_secs: u64,
        timestamp: u64,
    ) {
        env.storage()
            .persistent()
            .set(&DataKey::PoolTwapPeriod(pool_id), &twap_period_secs);
        env.storage().persistent().extend_ttl(
            &DataKey::PoolTwapPeriod(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        let initial_odds = if outcome_count == 0 {
            0
        } else {
            ODDS_SCALE / outcome_count as i128
        };
        for outcome in 0..outcome_count {
            let state = TwapState {
                last_odds: initial_odds,
                last_updated_at: timestamp,
                cumulative_odds_time: 0,
            };
            env.storage()
                .persistent()
                .set(&DataKey::TwapState(pool_id, outcome), &state);
            Self::write_twap_checkpoint(env, pool_id, outcome, &state);
            Self::extend_twap_ttl(env, pool_id, outcome);
        }
    }

    fn cumulative_at(snapshots: &Vec<TwapSnapshot>, target: u64) -> Option<i128> {
        if snapshots.is_empty() {
            return None;
        }

        let mut previous = snapshots.get(0)?;
        if target < previous.timestamp {
            return None;
        }
        if target == previous.timestamp {
            return Some(previous.cumulative_odds_time);
        }

        for i in 1..snapshots.len() {
            let next = snapshots.get(i)?;
            if target == next.timestamp {
                return Some(next.cumulative_odds_time);
            }
            if target < next.timestamp {
                let elapsed = target.saturating_sub(previous.timestamp) as i128;
                return previous
                    .odds
                    .checked_mul(elapsed)
                    .and_then(|weighted| previous.cumulative_odds_time.checked_add(weighted));
            }
            previous = next;
        }

        let elapsed = target.saturating_sub(previous.timestamp) as i128;
        previous
            .odds
            .checked_mul(elapsed)
            .and_then(|weighted| previous.cumulative_odds_time.checked_add(weighted))
    }

    /// Validate and collect the creator deposit. Called by every public
    /// pool-creation entrypoint so the anti-spam floor is enforced uniformly.
    fn collect_creator_deposit(
        env: &Env,
        creator: &Address,
        amount: i128,
    ) -> Result<(), ContractError> {
        if amount < MIN_CREATOR_DEPOSIT {
            return Err(ContractError::InsufficientCreatorDeposit);
        }
        let token_address: Address = env
            .storage()
            .persistent()
            .get(&DataKey::Token)
            .ok_or(ContractError::NotInitialized)?;
        let token_client = token::Client::new(env, &token_address);
        token_client.transfer(creator, &env.current_contract_address(), &amount);
        Ok(())
    }

    fn create_pool_internal(
        env: &Env,
        creator: Address,
        title: String,
        description: String,
        outcomes: Vec<String>,
        duration: u64,
        metadata_uri: Option<String>,
        created_at: u64,
        status: PoolStatus,
        twap_period_secs: u64,
        template_id: Option<u32>,
        deposit_deadline: Option<u64>,
    ) -> Result<u32, ContractError> {
        // Check length bounds before calling validate_non_empty_string, which
        // calls copy_into_slice internally. Attempting to copy an oversized
        // string would panic with a WasmVm error before the contract's own
        // validation runs, masking the typed ContractError. Length is checked
        // first so callers always receive TitleTooLong / DescriptionTooLong.
        if title.len() > MAX_TITLE_LENGTH {
            return Err(ContractError::TitleTooLong);
        }
        Self::validate_non_empty_string(
            &title,
            ContractError::TitleEmpty,
            ContractError::StringWhitespaceOnly,
        )?;

        if description.len() > MAX_DESCRIPTION_LENGTH {
            return Err(ContractError::DescriptionTooLong);
        }
        Self::validate_non_empty_string(
            &description,
            ContractError::DescriptionEmpty,
            ContractError::StringWhitespaceOnly,
        )?;

        // #634 — Fast-fail before validate_outcomes to surface a clear error
        // (TooManyOutcomes) and avoid allocating/iterating over a huge vec.
        if outcomes.len() > MAX_OUTCOME_COUNT {
            return Err(ContractError::TooManyOutcomes);
        }

        Self::validate_outcomes(env, &outcomes)?;
        Self::validate_metadata_uri(&metadata_uri)?;

        if duration < MIN_POOL_DURATION_SECS {
            return Err(ContractError::DurationTooShort);
        }
        if duration == 0 || duration > MAX_POOL_DURATION_SECS {
            return Err(ContractError::DurationTooLong);
        }
        // #570 — The computed deadline must be strictly in the future.
        let deadline = created_at
            .checked_add(duration)
            .ok_or(ContractError::ExpiryOverflow)?;
        if deadline <= env.ledger().timestamp() {
            return Err(ContractError::DeadlineInPast);
        }
        // #1619 — Cap the market end timestamp relative to the creation
        // ledger, not just relative to `created_at`. Scheduled pools use their
        // future `open_at` as `created_at`, so without this the end timestamp
        // could reach `now + schedule horizon + MAX_POOL_DURATION_SECS`.
        let max_end = env
            .ledger()
            .timestamp()
            .checked_add(MAX_POOL_DURATION_SECS)
            .ok_or(ContractError::ExpiryOverflow)?;
        if deadline > max_end {
            return Err(ContractError::DurationTooLong);
        }

        if twap_period_secs == 0 {
            return Err(ContractError::DurationTooShort);
        }

        let creation_fee: i128 = env
            .storage()
            .persistent()
            .get::<_, i128>(&DataKey::CreationFee)
            .unwrap_or(0);

        // Exempt creators (e.g. partners, the treasury, or promotional
        // accounts) skip the creation fee entirely.
        let fee_exempt = env
            .storage()
            .persistent()
            .get::<_, bool>(&DataKey::CreationFeeExempt(creator.clone()))
            .unwrap_or(false);

        if creation_fee > 0 && !fee_exempt {
            let token_address: Address = env
                .storage()
                .persistent()
                .get(&DataKey::Token)
                .ok_or(ContractError::NotInitialized)?;
            let token_client = token::Client::new(env, &token_address);
            let treasury_recipient: Address = env
                .storage()
                .persistent()
                .get(&DataKey::TreasuryRecipient)
                .ok_or(ContractError::NotInitialized)?;
            token_client.transfer(&creator, &treasury_recipient, &creation_fee);
            // #1227 — Record the creation fee in the treasury ledger so that
            // get_treasury_balance accurately reflects this revenue stream.
            let current_treasury: i128 = env
                .storage()
                .persistent()
                .get(&DataKey::Treasury)
                .unwrap_or(0);
            let next_treasury = current_treasury
                .checked_add(creation_fee)
                .ok_or(ContractError::TreasuryOverflow)?;
            env.storage()
                .persistent()
                .set(&DataKey::Treasury, &next_treasury);
        }

        // #1744 — Allocate the next market id with a collision guard. The id
        // normally comes from a monotonic counter, but a regressed counter
        // (manual repair, restore from an older snapshot) would hand out an id
        // whose storage slot already holds a live pool; writing it would
        // silently replace that market's creator, stakes, and status. Refuse
        // with a typed error instead of overwriting, and fail closed on
        // counter exhaustion rather than wrapping to an existing id.
        let pool_id = Self::get_pool_counter(env)
            .checked_add(1)
            .ok_or(ContractError::PoolTotalOverflow)?;
        if env
            .storage()
            .persistent()
            .has(&DataKey::Pool(pool_id))
        {
            return Err(ContractError::DuplicateMarketId);
        }
        let expiry = created_at
            .checked_add(duration)
            .ok_or(ContractError::ExpiryOverflow)?;

        // Resolve the betting cutoff. A creator-supplied deposit deadline must
        // be strictly in the future and strictly before the resolution
        // deadline (`expiry`). When omitted it defaults to `expiry`, so betting
        // stays open right up to resolution — the original behaviour.
        let deposit_deadline = match deposit_deadline {
            Some(dd) => {
                if dd <= env.ledger().timestamp() || dd >= expiry {
                    return Err(ContractError::InvalidDepositDeadline);
                }
                dd
            }
            None => expiry,
        };

        let outcome_a = outcomes.get(0).ok_or(ContractError::InvalidOutcome)?;
        let outcome_b = outcomes.get(1).ok_or(ContractError::InvalidOutcome)?;

        let pool = Pool {
            creator: creator.clone(),
            title: title.clone(),
            description: description.clone(),
            outcome_a_name: outcome_a.clone(),
            outcome_b_name: outcome_b.clone(),
            total_a: 0,
            total_b: 0,
            participant_count: 0,
            settled: false,
            winning_outcome: None,
            created_at,
            expiry,
            deposit_deadline,
            status,
            cumulative_volume: 0,
            template_id,
        };

        let mut totals = Vec::new(env);
        for _ in 0..outcomes.len() {
            totals.push_back(0i128);
        }
        // #1415 — the per-outcome totals vector must line up 1:1 with the
        // label vector. It is derived from `outcomes` above, so this holds by
        // construction; the explicit check pins the invariant at creation time
        // so a future refactor cannot silently desynchronise the labels the UI
        // renders from the totals settlement indexes into.
        if totals.len() != outcomes.len() {
            return Err(ContractError::InvalidOutcome);
        }

        env.storage()
            .persistent()
            .set(&DataKey::Pool(pool_id), &pool);
        env.storage()
            .persistent()
            .set(&DataKey::PoolOutcomes(pool_id), &outcomes);
        env.storage()
            .persistent()
            .set(&DataKey::PoolOutcomeTotals(pool_id), &totals);
        Self::initialize_twap_for_pool(env, pool_id, outcomes.len(), twap_period_secs, created_at);
        if let Some(ref uri) = metadata_uri {
            env.storage()
                .persistent()
                .set(&DataKey::PoolMetadata(pool_id), uri);
        }
        env.storage().persistent().extend_ttl(
            &DataKey::Pool(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        env.storage().persistent().extend_ttl(
            &DataKey::PoolOutcomes(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        env.storage().persistent().extend_ttl(
            &DataKey::PoolOutcomeTotals(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        // #1036 — Snapshot circuit breaker thresholds at pool creation time.
        let max_pool_size: i128 = env
            .storage()
            .persistent()
            .get::<_, i128>(&DataKey::MaxPoolSize)
            .unwrap_or(DEFAULT_MAX_POOL_SIZE_STROOPS);
        let large_pool_threshold: i128 = env
            .storage()
            .persistent()
            .get::<_, i128>(&DataKey::LargePoolThreshold)
            .unwrap_or(DEFAULT_LARGE_POOL_THRESHOLD_STROOPS);
        let cooling_period_secs: u64 = env
            .storage()
            .persistent()
            .get::<_, u64>(&DataKey::LargePoolCoolingPeriodSecs)
            .unwrap_or(DEFAULT_LARGE_POOL_COOLING_PERIOD_SECS);

        if max_pool_size > 0 {
            env.storage()
                .persistent()
                .set(&DataKey::PoolMaxPoolSize(pool_id), &max_pool_size);
            env.storage().persistent().extend_ttl(
                &DataKey::PoolMaxPoolSize(pool_id),
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
        }
        if large_pool_threshold > 0 {
            env.storage().persistent().set(
                &DataKey::PoolLargePoolThreshold(pool_id),
                &large_pool_threshold,
            );
            env.storage().persistent().extend_ttl(
                &DataKey::PoolLargePoolThreshold(pool_id),
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
        }
        if cooling_period_secs > 0 {
            env.storage().persistent().set(
                &DataKey::PoolLargePoolCoolingPeriod(pool_id),
                &cooling_period_secs,
            );
            env.storage().persistent().extend_ttl(
                &DataKey::PoolLargePoolCoolingPeriod(pool_id),
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
        }

        if metadata_uri.is_some() {
            env.storage().persistent().extend_ttl(
                &DataKey::PoolMetadata(pool_id),
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
        }

        env.storage()
            .persistent()
            .set(&DataKey::PoolCounter, &pool_id);

        emit_create_pool(
            env,
            pool_id,
            CreatePoolEvent {
                creator: creator.clone(),
                expiry,
                title,
                outcome_a_name: outcome_a,
                outcome_b_name: outcome_b,
            },
        );
        emit_market_lifecycle(
            env,
            pool_id,
            "created",
            None,
            pool.status.clone(),
            Some(creator),
        );

        Ok(pool_id)
    }

    /// Create a binary (two-outcome) prediction pool that opens immediately.
    ///
    /// The pool starts in `Open` status with `created_at` set to the current
    /// ledger timestamp and `expiry = created_at + duration`. If a non-zero
    /// creation fee is configured, it is transferred from `creator` to the
    /// treasury recipient as part of this call.
    ///
    /// # Arguments
    /// * `creator` – pool creator; must authorize the call and pay any creation fee.
    /// * `title` – market question; must be non-empty (non-whitespace) and at
    ///   most `MAX_TITLE_LENGTH` bytes.
    /// * `description` – resolution details; non-empty and at most
    ///   `MAX_DESCRIPTION_LENGTH` bytes.
    /// * `outcome_a` / `outcome_b` – the two outcome labels; each must be
    ///   non-empty, within length bounds, and distinct from the other.
    /// * `duration` – pool lifetime in seconds; must be within
    ///   `[MIN_POOL_DURATION_SECS, MAX_POOL_DURATION_SECS]`.
    /// * `amount` – creator's committed deposit; must be at least
    ///   `MIN_CREATOR_DEPOSIT`. Enforced as an anti-spam floor on pool creation.
    ///
    /// # Returns
    /// The newly assigned `pool_id` (monotonically increasing from 1).
    ///
    /// # Errors
    /// * `NotInitialized` – the contract has not been initialized.
    /// * `InsufficientCreatorDeposit` – `amount < MIN_CREATOR_DEPOSIT`.
    /// * `TitleEmpty` / `TitleTooLong` / `DescriptionEmpty` / `DescriptionTooLong`
    ///   / `StringWhitespaceOnly` – title/description fail validation.
    /// * `InvalidOutcome` / `OutcomeEmpty` / `OutcomeTooLong` /
    ///   `DuplicateOutcomeLabels` – outcome labels fail validation.
    /// * `DurationTooShort` / `DurationTooLong` – duration is out of bounds.
    /// * `ExpiryOverflow` / `PoolTotalOverflow` – arithmetic overflow.
    ///
    /// # Events
    /// Emits a `create_pool` event carrying the creator, expiry, title, and
    /// both outcome names.
    pub fn create_pool(
        env: Env,
        creator: Address,
        title: String,
        description: String,
        outcome_a: String,
        outcome_b: String,
        duration: u64,
        amount: i128,
        deposit_deadline: Option<u64>,
    ) -> Result<u32, ContractError> {
        if !Self::is_initialized(&env) {
            panic_with_error!(&env, ContractError::NotInitialized);
        }
        creator.require_auth();
        Self::collect_creator_deposit(&env, &creator, amount)?;

        let mut outcomes = Vec::new(&env);
        outcomes.push_back(outcome_a);
        outcomes.push_back(outcome_b);
        Self::create_pool_internal(
            &env,
            creator,
            title,
            description,
            outcomes,
            duration,
            None,
            env.ledger().timestamp(),
            PoolStatus::Open,
            DEFAULT_TWAP_PERIOD_SECS,
            None,
            deposit_deadline,
        )
    }

    /// #1883 — Create a pool with an optional configurable maximum total stake cap.
    /// When `max_stake` is `Some(cap)`, `cap` must be strictly positive; stakes
    /// that would push the pool's total stake above `cap` fail with
    /// `ContractError::PoolMaxStakeExceeded`.
    #[allow(clippy::too_many_arguments)]
    pub fn create_pool_with_max_stake(
        env: Env,
        creator: Address,
        title: String,
        description: String,
        outcome_a: String,
        outcome_b: String,
        duration: u64,
        amount: i128,
        deposit_deadline: Option<u64>,
        max_stake: Option<i128>,
    ) -> Result<u32, ContractError> {
        if !Self::is_initialized(&env) {
            panic_with_error!(&env, ContractError::NotInitialized);
        }
        if let Some(cap) = max_stake {
            if cap <= 0 {
                return Err(ContractError::InvalidMaxStake);
            }
        }
        creator.require_auth();
        Self::collect_creator_deposit(&env, &creator, amount)?;

        let mut outcomes = Vec::new(&env);
        outcomes.push_back(outcome_a);
        outcomes.push_back(outcome_b);
        let pool_id = Self::create_pool_internal(
            &env,
            creator,
            title,
            description,
            outcomes,
            duration,
            None,
            env.ledger().timestamp(),
            PoolStatus::Open,
            DEFAULT_TWAP_PERIOD_SECS,
            None,
            deposit_deadline,
        )?;

        if let Some(cap) = max_stake {
            let key = DataKey::PoolMaxStake(pool_id);
            env.storage().persistent().set(&key, &cap);
            env.storage()
                .persistent()
                .extend_ttl(&key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);
        }

        Ok(pool_id)
    }

    /// #1883 — Configure or clear (`None`) the maximum total stake cap for a pool.
    /// Callable by the contract admin or the pool creator.
    pub fn set_pool_max_stake(
        env: Env,
        caller: Address,
        pool_id: u32,
        max_stake: Option<i128>,
    ) -> Result<(), ContractError> {
        if !Self::is_initialized(&env) {
            panic_with_error!(&env, ContractError::NotInitialized);
        }
        caller.require_auth();

        let pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        let is_admin = env
            .storage()
            .persistent()
            .get::<_, Address>(&DataKey::Admin)
            .map(|a| a == caller)
            .unwrap_or(false);
        if !is_admin && pool.creator != caller {
            return Err(ContractError::Unauthorized);
        }

        let key = DataKey::PoolMaxStake(pool_id);
        match max_stake {
            Some(cap) => {
                if cap <= 0 {
                    return Err(ContractError::InvalidMaxStake);
                }
                env.storage().persistent().set(&key, &cap);
                env.storage()
                    .persistent()
                    .extend_ttl(&key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);
            }
            None => {
                env.storage().persistent().remove(&key);
            }
        }

        env.events().publish(
            (
                Symbol::new(&env, "pool_max_stake_updated"),
                event_version(&env),
                pool_id,
            ),
            (caller, max_stake),
        );

        Ok(())
    }

    /// #1883 — Return the configured maximum total stake cap for a pool, if any.
    pub fn get_pool_max_stake(env: Env, pool_id: u32) -> Result<Option<i128>, ContractError> {
        if !env.storage().persistent().has(&DataKey::Pool(pool_id)) {
            return Err(ContractError::PoolNotFound);
        }
        Ok(env
            .storage()
            .persistent()
            .get::<_, i128>(&DataKey::PoolMaxStake(pool_id)))
    }

    /// #1883 — Return current total stake and optional max-stake cap for a pool.
    pub fn get_pool_stake_status(
        env: Env,
        pool_id: u32,
    ) -> Result<PoolStakeSummary, ContractError> {
        let pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;
        let totals = Self::read_outcome_totals(&env, pool_id, &pool);
        let current_total = Self::sum_totals(&totals)?;
        let max_stake = env
            .storage()
            .persistent()
            .get::<_, i128>(&DataKey::PoolMaxStake(pool_id));
        Ok(PoolStakeSummary {
            pool_id,
            current_total,
            max_stake,
        })
    }

    pub fn create_pool_with_twap_period(
        env: Env,
        creator: Address,
        title: String,
        description: String,
        outcome_a: String,
        outcome_b: String,
        duration: u64,
        amount: i128,
        twap_period_secs: u64,
    ) -> Result<u32, ContractError> {
        if !Self::is_initialized(&env) {
            panic_with_error!(&env, ContractError::NotInitialized);
        }
        if twap_period_secs == 0 {
            return Err(ContractError::InvalidTwapPeriod);
        }
        creator.require_auth();
        Self::collect_creator_deposit(&env, &creator, amount)?;

        let mut outcomes = Vec::new(&env);
        outcomes.push_back(outcome_a);
        outcomes.push_back(outcome_b);
        Self::create_pool_internal(
            &env,
            creator,
            title,
            description,
            outcomes,
            duration,
            None,
            env.ledger().timestamp(),
            PoolStatus::Open,
            twap_period_secs,
            None,
            None,
        )
    }

    /// Create a multi-outcome prediction pool (two or more outcomes) that opens
    /// immediately, with optional off-chain metadata.
    ///
    /// Behaves like [`create_pool`](Self::create_pool) but accepts an arbitrary
    /// `outcomes` vector and an optional `metadata_uri`. The same validation,
    /// creation-fee charge, and `create_pool` event apply.
    ///
    /// # Arguments
    /// * `creator` – pool creator; must authorize the call and pay any creation fee.
    /// * `title` / `description` – validated as in [`create_pool`](Self::create_pool).
    /// * `outcomes` – list of outcome labels; the count must be within
    ///   `[MIN_OUTCOME_COUNT, MAX_OUTCOME_COUNT]` and each label must be
    ///   non-empty, length-bounded, and distinct (case-insensitive).
    /// * `duration` – pool lifetime in seconds; within
    ///   `[MIN_POOL_DURATION_SECS, MAX_POOL_DURATION_SECS]`.
    /// * `metadata_uri` – optional off-chain metadata URI; when present it must
    ///   be at most `MAX_METADATA_URI_LENGTH` bytes and use an `https://`,
    ///   `ipfs://`, or `ar://` scheme.
    ///
    /// # Returns
    /// The newly assigned `pool_id`.
    ///
    /// # Errors
    /// Same error set as [`create_pool`](Self::create_pool). An invalid
    /// `metadata_uri` surfaces as `InvalidOutcome` (bad scheme) or
    /// `DescriptionTooLong` (too long).
    ///
    /// # Events
    /// Emits a `create_pool` event.
    pub fn create_multi_outcome_pool(
        env: Env,
        creator: Address,
        title: String,
        description: String,
        outcomes: Vec<String>,
        duration: u64,
        metadata_uri: Option<String>,
        amount: i128,
    ) -> Result<u32, ContractError> {
        if !Self::is_initialized(&env) {
            panic_with_error!(&env, ContractError::NotInitialized);
        }
        creator.require_auth();
        Self::collect_creator_deposit(&env, &creator, amount)?;
        Self::create_pool_internal(
            &env,
            creator,
            title,
            description,
            outcomes,
            duration,
            metadata_uri,
            env.ledger().timestamp(),
            PoolStatus::Open,
            DEFAULT_TWAP_PERIOD_SECS,
            None,
            None,
        )
    }

    pub fn create_multi_pool_with_twap(
        env: Env,
        creator: Address,
        title: String,
        description: String,
        outcomes: Vec<String>,
        duration: u64,
        metadata_uri: Option<String>,
        amount: i128,
        twap_period_secs: u64,
    ) -> Result<u32, ContractError> {
        if !Self::is_initialized(&env) {
            panic_with_error!(&env, ContractError::NotInitialized);
        }
        creator.require_auth();
        Self::collect_creator_deposit(&env, &creator, amount)?;
        Self::create_pool_internal(
            &env,
            creator,
            title,
            description,
            outcomes,
            duration,
            metadata_uri,
            env.ledger().timestamp(),
            PoolStatus::Open,
            twap_period_secs,
            None,
            None,
        )
    }

    /// Create a binary pool that stays in `Scheduled` status until `open_at`.
    ///
    /// The pool is created up front (so its `pool_id` is reserved and any
    /// creation fee is charged immediately) but cannot accept bets until it is
    /// activated via [`activate_scheduled_pool`](Self::activate_scheduled_pool)
    /// at or after `open_at`. The pool's `expiry` is `open_at + duration`.
    ///
    /// # Arguments
    /// * `creator` – pool creator; must authorize the call and pay any creation fee.
    /// * `title` / `description` / `outcome_a` / `outcome_b` / `duration` –
    ///   validated as in [`create_pool`](Self::create_pool).
    /// * `open_at` – future timestamp when the pool becomes activatable; must be
    ///   strictly after now and within `MAX_SCHEDULE_POOL_HORIZON_SECS`.
    ///
    /// # Returns
    /// The newly assigned `pool_id`.
    ///
    /// # Errors
    /// * `DurationTooShort` – `open_at` is not in the future.
    /// * `DurationTooLong` – `open_at` is beyond the scheduling horizon.
    /// * `ExpiryOverflow` – timestamp arithmetic overflow.
    /// * Plus the validation errors of [`create_pool`](Self::create_pool).
    ///
    /// # Events
    /// Emits a `pool_scheduled` event with the creator and `open_at`.
    pub fn schedule_pool(
        env: Env,
        creator: Address,
        title: String,
        description: String,
        outcome_a: String,
        outcome_b: String,
        duration: u64,
        amount: i128,
        open_at: u64,
    ) -> Result<u32, ContractError> {
        creator.require_auth();
        let now = env.ledger().timestamp();
        if open_at <= now {
            return Err(ContractError::DurationTooShort);
        }
        let horizon = now
            .checked_add(MAX_SCHEDULE_POOL_HORIZON_SECS)
            .ok_or(ContractError::ExpiryOverflow)?;
        if open_at > horizon {
            return Err(ContractError::DurationTooLong);
        }

        Self::collect_creator_deposit(&env, &creator, amount)?;

        let mut outcomes = Vec::new(&env);
        outcomes.push_back(outcome_a);
        outcomes.push_back(outcome_b);
        let pool_id = Self::create_pool_internal(
            &env,
            creator.clone(),
            title,
            description,
            outcomes,
            duration,
            None,
            open_at,
            PoolStatus::Scheduled(open_at),
            DEFAULT_TWAP_PERIOD_SECS,
            None,
            None,
        )?;
        let scheduled = ScheduledPool {
            pool_id,
            creator: creator.clone(),
            open_at,
        };
        env.storage()
            .persistent()
            .set(&DataKey::ScheduledPool(pool_id), &scheduled);
        env.storage().persistent().extend_ttl(
            &DataKey::ScheduledPool(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        emit_pool_scheduled(&env, pool_id, creator, open_at);
        Ok(pool_id)
    }

    /// Activate a scheduled pool once its `open_at` time has been reached,
    /// transitioning it from `Scheduled` to `Open` so bets can be placed.
    ///
    /// Permissionless: anyone may call this once the pool is due, which lets a
    /// keeper or the first bettor flip the pool open.
    ///
    /// # Arguments
    /// * `pool_id` – the scheduled pool to activate.
    ///
    /// # Errors
    /// * `PoolNotFound` – pool does not exist.
    /// * `PoolNotOpen` – pool is not in `Scheduled` status.
    /// * `PoolNotExpired` – the current time is still before `open_at`.
    /// * `PoolExpired` – the pool's close time has already passed, so it can no
    ///   longer be opened (cancel it instead).
    ///
    /// # Events
    /// Emits a `scheduled_pool_activated` event with the `open_at` time.
    pub fn activate_scheduled_pool(env: Env, pool_id: u32) -> Result<(), ContractError> {
        let mut pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;
        let previous_status = pool.status.clone();
        let open_at = match pool.status {
            PoolStatus::Scheduled(open_at) => open_at,
            _ => return Err(ContractError::PoolNotOpen),
        };
        if env.ledger().timestamp() < open_at {
            return Err(ContractError::PoolNotExpired);
        }

        // #1412 — Never open a pool whose close time has already passed. A
        // scheduled pool activated after its `expiry` would be settleable in
        // the very ledger it opens, with no betting window at all: settlement
        // could race (and beat) the first bet. The creator can still cancel it
        // via `cancel_scheduled_pool`; unreachable-open pools must be retired
        // rather than opened already closed.
        if env.ledger().timestamp() >= pool.expiry {
            return Err(ContractError::PoolExpired);
        }

        pool.status = PoolStatus::Open;
        env.storage()
            .persistent()
            .set(&DataKey::Pool(pool_id), &pool);
        env.storage()
            .persistent()
            .remove(&DataKey::ScheduledPool(pool_id));
        env.storage().persistent().extend_ttl(
            &DataKey::Pool(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        emit_scheduled_pool_activated(&env, pool_id, open_at);
        emit_market_lifecycle(
            &env,
            pool_id,
            "scheduled_activated",
            Some(previous_status),
            pool.status.clone(),
            None,
        );
        Ok(())
    }

    /// Cancel a pool that is still in `Scheduled` status before it opens.
    ///
    /// Only the creator may cancel. The pool transitions to the terminal
    /// `Cancelled` status and its scheduling record is removed. Since no bets
    /// can exist on a scheduled pool, no refunds are involved.
    ///
    /// # Arguments
    /// * `creator` – must authorize the call and be the pool creator.
    /// * `pool_id` – the scheduled pool to cancel.
    ///
    /// # Errors
    /// * `PoolNotFound` – pool does not exist.
    /// * `Unauthorized` – caller is not the creator.
    /// * `PoolNotOpen` – pool is not in `Scheduled` status.
    ///
    /// # Events
    /// Emits a `scheduled_pool_cancelled` event with the creator.
    pub fn cancel_scheduled_pool(
        env: Env,
        creator: Address,
        pool_id: u32,
    ) -> Result<(), ContractError> {
        creator.require_auth();
        let mut pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;
        if creator != pool.creator {
            return Err(ContractError::Unauthorized);
        }
        if !matches!(pool.status, PoolStatus::Scheduled(_)) {
            return Err(ContractError::PoolNotOpen);
        }
        let previous_status = pool.status.clone();
        pool.status = PoolStatus::Cancelled;
        env.storage()
            .persistent()
            .set(&DataKey::Pool(pool_id), &pool);
        env.storage()
            .persistent()
            .remove(&DataKey::ScheduledPool(pool_id));
        env.storage().persistent().extend_ttl(
            &DataKey::Pool(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        emit_scheduled_pool_cancelled(&env, pool_id, creator.clone());
        emit_market_lifecycle(
            &env,
            pool_id,
            "scheduled_cancelled",
            Some(previous_status),
            pool.status.clone(),
            Some(creator),
        );
        Ok(())
    }

    /// Return scheduling records for pools whose IDs fall in
    /// `[start_id, start_id + count)`, skipping any that are not (or no longer)
    /// scheduled. Read-only.
    ///
    /// # Arguments
    /// * `start_id` – first pool ID to inspect.
    /// * `count` – number of IDs to scan; capped at 100 per call.
    ///
    /// # Returns
    /// A `Vec<ScheduledPool>` of matching records (may be shorter than `count`).
    pub fn get_scheduled_pools(env: Env, start_id: u32, count: u32) -> Vec<ScheduledPool> {
        let mut scheduled = Vec::new(&env);
        let pool_count = Self::get_pool_count(env.clone());

        // Early return if start_id is beyond the pool count to prevent overflow
        if start_id > pool_count {
            return scheduled;
        }

        let effective_count = if count > 100 { 100 } else { count };
        for i in 0..effective_count {
            let pool_id = start_id + i;
            if pool_id > pool_count {
                break;
            }
            if let Some(item) = env
                .storage()
                .persistent()
                .get::<_, ScheduledPool>(&DataKey::ScheduledPool(pool_id))
            {
                scheduled.push_back(item);
            }
        }
        scheduled
    }

    /// Apply up to 20 trades in one Soroban invocation. Propagating
    /// an item error reverts every earlier transfer and position in the batch.
    pub fn place_bets(
        env: Env,
        user: Address,
        trades: Vec<TradeRequest>,
    ) -> Result<(), ContractError> {
        user.require_auth();
        if trades.is_empty() || trades.len() > MAX_BATCH_OPERATIONS {
            return Err(ContractError::InvalidTradeBatchSize);
        }
        if !Self::is_initialized(&env) {
            return Err(ContractError::NotInitialized);
        }
        for trade in trades.iter() {
            if let Some(token) = trade.bet_token {
                Self::place_authorized_asset_bet(
                    env.clone(), user.clone(), trade.pool_id, trade.outcome, trade.amount, token, None,
                )?;
            } else {
                if env.storage().persistent()
                    .get::<_, bool>(&DataKey::PoolIsMultiAsset(trade.pool_id))
                    .unwrap_or(false)
                {
                    return Err(ContractError::UnsupportedToken);
                }
                Self::place_authorized_bet(
                    env.clone(), user.clone(), trade.pool_id, trade.outcome, trade.amount, None,
                )?;
            }
        }
        Ok(())
    }

    /// Place a bet of `amount` tokens on `outcome` in an open pool.
    ///
    /// Transfers `amount` from `user` into the contract, records/updates the
    /// user's position and the pool's per-outcome totals, increments the
    /// participant count on the user's first bet, and applies per-wallet rate
    /// limiting and per-pool bet limits when configured. A user may bet on the
    /// same or multiple outcomes across calls; stakes accumulate.
    ///
    /// # Arguments
    /// * `user` – bettor; must authorize the call and hold sufficient token balance.
    /// * `pool_id` – target pool; must exist and be `Open` and not yet expired.
    /// * `outcome` – zero-based outcome index; must be `< outcome count`.
    /// * `amount` – stake in token base units; must be `> 0` and within the
    ///   pool's `[min_bet, max_bet]` limits when set.
    /// * `referrer` – optional referrer address recorded for the bet (no effect
    ///   on payout math).
    ///
    /// # Errors
    /// * `ContractPaused` – the contract is globally paused.
    /// * `InvalidBetAmount` – `amount <= 0`.
    /// * `PoolNotFound` – pool does not exist.
    /// * `PoolIsFrozen` – pool is frozen and still within its cooling period.
    /// * `PoolNotOpen` – pool is not in `Open` status.
    /// * `PoolExpired` – the pool's expiry timestamp has passed.
    /// * `InvalidOutcome` – `outcome` is out of range.
    /// * `RateLimitExceeded` – the per-wallet rate limit was hit.
    /// * `BetBelowMinBet` / `BetAboveMaxBet` – amount violates pool bet limits.
    /// * `PoolTotalOverflow` / `UserBetOverflow` – stake accumulation overflow.
    /// * `PoolSizeLimitExceeded` – the bet would push the pool past `MaxPoolSize`.
    ///
    /// # Events
    /// Emits a `place_bet` event with the bettor, outcome, and amount; a
    /// `referral_bet` event is also emitted when a `referrer` is supplied.
    pub fn place_bet(
        env: Env,
        user: Address,
        pool_id: u32,
        outcome: u32,
        amount: i128,
        referrer: Option<Address>,
    ) -> Result<(), ContractError> {
        if !Self::is_initialized(&env) {
            panic_with_error!(&env, ContractError::NotInitialized);
        }
        user.require_auth();

        Self::place_authorized_bet(env, user, pool_id, outcome, amount, referrer)
    }

    fn place_authorized_bet(
        env: Env,
        user: Address,
        pool_id: u32,
        outcome: u32,
        amount: i128,
        referrer: Option<Address>,
    ) -> Result<(), ContractError> {
        Self::require_not_paused(&env)?;

        if amount <= 0 {
            return Err(ContractError::InvalidBetAmount);
        }

        if let Some(ref ref_addr) = referrer {
            if *ref_addr == user {
                return Err(ContractError::SelfReferral);
            }
        }

        // #673 — Enforce contract-wide minimum bet to prevent dust.
        if amount < MIN_BET_AMOUNT {
            return Err(ContractError::BetBelowMinBet);
        }

        let mut pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        if pool.status == PoolStatus::Frozen {
            if let Some(cooling_until) = env
                .storage()
                .persistent()
                .get::<_, u64>(&DataKey::PoolCoolingUntil(pool_id))
            {
                if env.ledger().timestamp() >= cooling_until {
                    let previous_status = pool.status.clone();
                    pool.status = PoolStatus::Open;
                    env.storage()
                        .persistent()
                        .remove(&DataKey::PoolCoolingUntil(pool_id));
                    // #1230 — emit the same pool_unfrozen event as the
                    // dedicated unfreeze_pool path so indexers always observe
                    // the Frozen→Open transition.
                    // #1309 — tagged AutoThaw. `user` is the bettor whose bet
                    // happened to land after the cooling period elapsed, not an
                    // administrator, so consumers must not read this as an
                    // admin action. A cooling deadline is necessarily present
                    // here, hence `true`.
                    emit_pool_unfrozen(
                        &env,
                        pool_id,
                        user.clone(),
                        UnfreezeTrigger::AutoThaw,
                        true,
                    );
                    emit_market_lifecycle(
                        &env,
                        pool_id,
                        "auto_thawed",
                        Some(previous_status),
                        pool.status.clone(),
                        Some(user.clone()),
                    );
                } else {
                    return Err(ContractError::PoolIsFrozen);
                }
            }
        }

        if pool.status != PoolStatus::Open {
            return Err(ContractError::PoolNotOpen);
        }

        // The pool creator has inside knowledge of the eventual resolution and
        // is barred from betting on their own pool. Checked before the time
        // windows so the creator always gets the clearer CreatorCannotBet error.
        if user == pool.creator {
            return Err(ContractError::CreatorCannotBet);
        }

        if env.ledger().timestamp() >= pool.expiry {
            return Err(ContractError::PoolExpired);
        }

        // Enforce a custom deposit deadline (betting cutoff) when one was set
        // earlier than the resolution deadline. Pools without a custom deadline
        // have `deposit_deadline == expiry`, so this is a no-op for them and the
        // expiry check above governs.
        if pool.deposit_deadline < pool.expiry && env.ledger().timestamp() >= pool.deposit_deadline
        {
            return Err(ContractError::DepositDeadlinePassed);
        }

        let outcomes = Self::read_outcomes(&env, pool_id, &pool);
        if outcome >= outcomes.len() {
            return Err(ContractError::InvalidOutcome);
        }

        // #1444 — Reject wagers against a stale oracle price feed.
        Self::check_oracle_freshness(&env, pool_id)?;

        // Per-wallet rate limiting for abuse prevention.
        let max_bets_per_window: u32 = env
            .storage()
            .persistent()
            .get::<_, u32>(&DataKey::RateLimitMaxBetsPerWindow)
            .unwrap_or(0);
        let window_secs: u64 = env
            .storage()
            .persistent()
            .get::<_, u64>(&DataKey::RateLimitWindowSecs)
            .unwrap_or(0);
        if max_bets_per_window > 0 && window_secs > 0 {
            let now = env.ledger().timestamp();
            let key = DataKey::WalletRateLimit(user.clone());
            let mut rate_state = env
                .storage()
                .persistent()
                .get::<_, WalletRateLimitState>(&key)
                .unwrap_or(WalletRateLimitState {
                    window_start: now,
                    used: 0,
                });

            if now.saturating_sub(rate_state.window_start) >= window_secs {
                rate_state.window_start = now;
                rate_state.used = 0;
            }
            if rate_state.used >= max_bets_per_window {
                return Err(ContractError::RateLimitExceeded);
            }
            rate_state.used += 1;
            env.storage().persistent().set(&key, &rate_state);
            env.storage()
                .persistent()
                .extend_ttl(&key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);
        }

        // Enforce per-pool bet limits (admin-configurable).
        let min_bet: i128 = env
            .storage()
            .persistent()
            .get::<_, i128>(&DataKey::PoolMinBet(pool_id))
            .unwrap_or(DEFAULT_MIN_BET_STROOPS);
        let max_bet: i128 = env
            .storage()
            .persistent()
            .get::<_, i128>(&DataKey::PoolMaxBet(pool_id))
            .unwrap_or(DEFAULT_MAX_BET_STROOPS);

        if min_bet > 0 && amount < min_bet {
            return Err(ContractError::BetBelowMinBet);
        }
        // max_bet == 0 => no maximum.
        if max_bet > 0 && amount > max_bet {
            return Err(ContractError::BetAboveMaxBet);
        }

        // #705 — Enforce per-user betting limits and exposure caps.
        Self::check_user_exposure_limits(&env, &user, pool_id, amount)?;

        let mut totals = Self::read_outcome_totals(&env, pool_id, &pool);
        let current_total = Self::sum_totals(&totals)?;
        let new_total = current_total
            .checked_add(amount)
            .ok_or(ContractError::PoolTotalOverflow)?;

        let max_pool_size: i128 = env
            .storage()
            .persistent()
            .get::<_, i128>(&DataKey::PoolMaxPoolSize(pool_id))
            .or_else(|| {
                env.storage()
                    .persistent()
                    .get::<_, i128>(&DataKey::MaxPoolSize)
            })
            .unwrap_or(DEFAULT_MAX_POOL_SIZE_STROOPS);
        if max_pool_size > 0 && new_total > max_pool_size {
            return Err(ContractError::PoolSizeLimitExceeded);
        }

        if let Some(max_stake) = env
            .storage()
            .persistent()
            .get::<_, i128>(&DataKey::PoolMaxStake(pool_id))
        {
            if new_total > max_stake {
                return Err(ContractError::PoolMaxStakeExceeded);
            }
        }

        let token_address = env
            .storage()
            .persistent()
            .get::<_, Address>(&DataKey::Token)
            .ok_or(ContractError::NotInitialized)?;
        let token_client = token::Client::new(&env, &token_address);

        let (fee_rate, fee_recipient) = Self::get_fee_config(env.clone());
        let fee_amount = Self::calc_protocol_fee(amount, fee_rate as i128)
            .ok_or(ContractError::PoolTotalOverflow)?;
        let net_amount = amount
            .checked_sub(fee_amount)
            .ok_or(ContractError::InvalidBetAmount)?;

        Self::check_pool_position_cap(&env, &user, pool_id, net_amount)?;

        // #1229 — All state writes happen before external token transfers
        // (checks-effects-interactions). The transfer block is at the bottom
        // of this function, after every storage key has been updated.

        let current_outcome_total = totals.get(outcome).ok_or(ContractError::InvalidOutcome)?;
        totals.set(
            outcome,
            current_outcome_total
                .checked_add(net_amount)
                .ok_or(ContractError::PoolTotalOverflow)?,
        );

        if outcome == 0 {
            pool.total_a = pool
                .total_a
                .checked_add(net_amount)
                .ok_or(ContractError::PoolTotalOverflow)?;
        } else if outcome == 1 {
            pool.total_b = pool
                .total_b
                .checked_add(net_amount)
                .ok_or(ContractError::PoolTotalOverflow)?;
        }

        // Track cumulative betting volume for on-chain analytics. This figure
        // only ever grows and is never reset by settlement or claims, so it
        // diverges from total_a/total_b once winners withdraw.
        pool.cumulative_volume = pool
            .cumulative_volume
            .checked_add(net_amount)
            .ok_or(ContractError::PoolTotalOverflow)?;
        let total_contract_volume: i128 = env
            .storage()
            .persistent()
            .get::<_, i128>(&DataKey::TotalContractVolume)
            .unwrap_or(0)
            .checked_add(net_amount)
            .ok_or(ContractError::PoolTotalOverflow)?;
        env.storage()
            .persistent()
            .set(&DataKey::TotalContractVolume, &total_contract_volume);

        let mut user_bet = env
            .storage()
            .persistent()
            .get::<_, UserBet>(&DataKey::UserBet(pool_id, user.clone()))
            .unwrap_or(UserBet {
                amount_a: 0,
                amount_b: 0,
                total_bet: 0,
            });

        // Determine newness by checking whether the user already appears in
        // PoolBettors, not by a zero running total. A cancel-then-re-bet cycle
        // zeros `total_bet` but must not duplicate the address or inflate the
        // participant count.
        let mut bettors = env
            .storage()
            .persistent()
            .get::<_, Vec<Address>>(&DataKey::PoolBettors(pool_id))
            .unwrap_or_else(|| Vec::new(&env));
        let already_registered = bettors.iter().any(|b| b == user);
        if !already_registered {
            pool.participant_count += 1;
            bettors.push_back(user.clone());
            env.storage()
                .persistent()
                .set(&DataKey::PoolBettors(pool_id), &bettors);
            env.storage().persistent().extend_ttl(
                &DataKey::PoolBettors(pool_id),
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
        }

        env.storage()
            .persistent()
            .set(&DataKey::Pool(pool_id), &pool);
        // #189 — keep pool TTL alive on every write.
        env.storage().persistent().extend_ttl(
            &DataKey::Pool(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        env.storage()
            .persistent()
            .set(&DataKey::PoolOutcomeTotals(pool_id), &totals);
        env.storage().persistent().extend_ttl(
            &DataKey::PoolOutcomeTotals(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        if outcome == 0 {
            user_bet.amount_a = user_bet
                .amount_a
                .checked_add(net_amount)
                .ok_or(ContractError::UserBetOverflow)?;
        } else if outcome == 1 {
            user_bet.amount_b = user_bet
                .amount_b
                .checked_add(net_amount)
                .ok_or(ContractError::UserBetOverflow)?;
        }
        user_bet.total_bet = user_bet
            .total_bet
            .checked_add(net_amount)
            .ok_or(ContractError::UserBetOverflow)?;

        env.storage()
            .persistent()
            .set(&DataKey::UserBet(pool_id, user.clone()), &user_bet);
        let mut outcome_bets = env
            .storage()
            .persistent()
            .get::<_, Vec<i128>>(&DataKey::UserOutcomeBets(pool_id, user.clone()))
            .unwrap_or_else(|| Vec::new(&env));
        while outcome_bets.len() < outcomes.len() {
            outcome_bets.push_back(0);
        }
        let current_user_outcome = outcome_bets
            .get(outcome)
            .ok_or(ContractError::InvalidOutcome)?;
        outcome_bets.set(
            outcome,
            current_user_outcome
                .checked_add(net_amount)
                .ok_or(ContractError::UserBetOverflow)?,
        );
        env.storage().persistent().set(
            &DataKey::UserOutcomeBets(pool_id, user.clone()),
            &outcome_bets,
        );
        // #189 — user position must survive at least as long as the pool.
        env.storage().persistent().extend_ttl(
            &DataKey::UserBet(pool_id, user.clone()),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        env.storage().persistent().extend_ttl(
            &DataKey::UserOutcomeBets(pool_id, user.clone()),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        // #1413 — Snapshot the pool bet limits in force for this position.
        // `cancel_bet` re-checks the remaining stake against these snapshotted
        // limits rather than the live values, so a later
        // `set_pool_bet_limits` change only applies to bets placed afterwards
        // and cannot retroactively lock an existing bettor out of a partial
        // cancellation.
        env.storage().persistent().set(
            &DataKey::UserBetLimits(pool_id, user.clone()),
            &PoolBetLimits { min_bet, max_bet },
        );
        env.storage().persistent().extend_ttl(
            &DataKey::UserBetLimits(pool_id, user.clone()),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        // #705 — Update user exposure tracking after bet is placed.
        Self::update_user_exposure(&env, &user, pool_id, net_amount);

        // #705/#811 — Persist the daily/weekly loss windows and large-bet
        // timestamp this bet was validated against.
        Self::record_user_bet_limits_state(&env, &user, pool_id, amount);

        // #1229 — External token transfers come after all state writes
        // (checks-effects-interactions). If the token reverts, the whole
        // transaction rolls back with no state change.
        // #1227 — Credit the treasury ledger for the bet fee so
        // get_treasury_balance accurately tracks this revenue stream.
        token_client.transfer(&user, &env.current_contract_address(), &amount);
        if fee_amount > 0 {
            token_client.transfer(&env.current_contract_address(), &fee_recipient, &fee_amount);
            // Credit the fee to the treasury ledger.
            let current_treasury: i128 = env
                .storage()
                .persistent()
                .get(&DataKey::Treasury)
                .unwrap_or(0);
            let next_treasury = current_treasury
                .checked_add(fee_amount)
                .ok_or(ContractError::TreasuryOverflow)?;
            env.storage()
                .persistent()
                .set(&DataKey::Treasury, &next_treasury);
        }

        // Calculate totals for the event
        let total_yes = pool.total_a;
        let total_no = pool.total_b;

        emit_place_bet(
            &env,
            pool_id,
            user.clone(),
            BetEvent {
                outcome,
                amount: net_amount,
                total_yes,
                total_no,
            },
        );

        // #356 — emit referral_bet event alongside place_bet when referrer present.
        // #1430 — Accrue referral fees at placement time.
        if let Some(ref_referrer) = referrer {
            emit_referral_bet(
                &env,
                pool_id,
                ReferralBetEvent {
                    referrer: ref_referrer.clone(),
                    pool_id,
                    outcome,
                    // #1226 — net of fee, identical to `place_bet.amount`.
                    amount: net_amount,
                },
            );

            let bps = Self::get_referral_bps(env.clone());
            if bps > 0 {
                let reward = amount
                    .checked_mul(bps as i128)
                    .ok_or(ContractError::TreasuryOverflow)?
                    / 10_000;
                if reward > 0 {
                    let key = DataKey::ReferralBalance(ref_referrer.clone());
                    let current: i128 = env.storage().persistent().get(&key).unwrap_or(0);
                    let next = current
                        .checked_add(reward)
                        .ok_or(ContractError::TreasuryOverflow)?;
                    env.storage().persistent().set(&key, &next);
                    env.storage().persistent().extend_ttl(
                        &key,
                        POOL_BUMP_THRESHOLD,
                        POOL_BUMP_TARGET,
                    );

                    let pending_key = DataKey::TotalPendingReferralRewards;
                    let pending: i128 = env
                        .storage()
                        .persistent()
                        .get::<_, i128>(&pending_key)
                        .unwrap_or(0);
                    let next_pending = pending
                        .checked_add(reward)
                        .ok_or(ContractError::TreasuryOverflow)?;
                    env.storage().persistent().set(&pending_key, &next_pending);

                    let total: i128 = env
                        .storage()
                        .persistent()
                        .get::<_, i128>(&DataKey::TotalReferralVolume)
                        .unwrap_or(0)
                        .checked_add(amount)
                        .ok_or(ContractError::TreasuryOverflow)?;
                    env.storage()
                        .persistent()
                        .set(&DataKey::TotalReferralVolume, &total);
                }
            }
        }

        let large_pool_threshold: i128 = env
            .storage()
            .persistent()
            .get::<_, i128>(&DataKey::PoolLargePoolThreshold(pool_id))
            .or_else(|| {
                env.storage()
                    .persistent()
                    .get::<_, i128>(&DataKey::LargePoolThreshold)
            })
            .unwrap_or(DEFAULT_LARGE_POOL_THRESHOLD_STROOPS);
        let cooling_period_secs: u64 = env
            .storage()
            .persistent()
            .get::<_, u64>(&DataKey::PoolLargePoolCoolingPeriod(pool_id))
            .or_else(|| {
                env.storage()
                    .persistent()
                    .get::<_, u64>(&DataKey::LargePoolCoolingPeriodSecs)
            })
            .unwrap_or(DEFAULT_LARGE_POOL_COOLING_PERIOD_SECS);
        if large_pool_threshold > 0
            && cooling_period_secs > 0
            && current_total < large_pool_threshold
            && new_total >= large_pool_threshold
            && pool.status == PoolStatus::Open
        {
            let cooling_until = env
                .ledger()
                .timestamp()
                .checked_add(cooling_period_secs)
                .ok_or(ContractError::ExpiryOverflow)?;
            let previous_status = pool.status.clone();
            pool.status = PoolStatus::Frozen;
            env.storage()
                .persistent()
                .set(&DataKey::Pool(pool_id), &pool);
            env.storage().persistent().extend_ttl(
                &DataKey::Pool(pool_id),
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
            env.storage()
                .persistent()
                .set(&DataKey::PoolCoolingUntil(pool_id), &cooling_until);
            env.storage().persistent().extend_ttl(
                &DataKey::PoolCoolingUntil(pool_id),
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
            emit_pool_cooling_started(&env, pool_id, cooling_until, new_total);
            emit_market_lifecycle(
                &env,
                pool_id,
                "cooling_frozen",
                Some(previous_status),
                pool.status.clone(),
                None,
            );
        }
        Ok(())
    }

    /// Record the current outcome odds for TWAP reads.
    ///
    /// Callable by anyone. Odds are stored in basis points (`ODDS_SCALE` =
    /// 100%) and snapshots are accepted at most once per `MIN_UPDATE_INTERVAL`
    /// for each pool/outcome.
    pub fn update_twap(env: Env, pool_id: u32) -> Result<(), ContractError> {
        let pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;
        let outcomes = Self::read_outcomes(&env, pool_id, &pool);
        let odds = Self::current_odds(&env, pool_id, &pool)?;
        let now = env.ledger().timestamp();

        for outcome in 0..outcomes.len() {
            let state = env
                .storage()
                .persistent()
                .get::<_, TwapState>(&DataKey::TwapState(pool_id, outcome))
                .unwrap_or(TwapState {
                    last_odds: ODDS_SCALE / outcomes.len() as i128,
                    last_updated_at: pool.created_at,
                    cumulative_odds_time: 0,
                });
            if now.saturating_sub(state.last_updated_at) < MIN_UPDATE_INTERVAL {
                return Err(ContractError::RateLimitExceeded);
            }
        }

        for outcome in 0..outcomes.len() {
            let mut state = env
                .storage()
                .persistent()
                .get::<_, TwapState>(&DataKey::TwapState(pool_id, outcome))
                .unwrap_or(TwapState {
                    last_odds: ODDS_SCALE / outcomes.len() as i128,
                    last_updated_at: pool.created_at,
                    cumulative_odds_time: 0,
                });
            let elapsed = now.saturating_sub(state.last_updated_at) as i128;
            let weighted = state
                .last_odds
                .checked_mul(elapsed)
                .ok_or(ContractError::PoolTotalOverflow)?;
            state.cumulative_odds_time = state
                .cumulative_odds_time
                .checked_add(weighted)
                .ok_or(ContractError::PoolTotalOverflow)?;
            state.last_updated_at = now;
            state.last_odds = odds.get(outcome).ok_or(ContractError::InvalidOutcome)?;

            env.storage()
                .persistent()
                .set(&DataKey::TwapState(pool_id, outcome), &state);
            Self::write_twap_checkpoint(&env, pool_id, outcome, &state);
            Self::extend_twap_ttl(&env, pool_id, outcome);
        }

        env.storage().persistent().extend_ttl(
            &DataKey::Pool(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        // #1444 — Record the last oracle update timestamp for this pool so
        // `check_oracle_freshness` can compare it against the staleness threshold.
        env.storage()
            .persistent()
            .set(&DataKey::OracleLastUpdated(pool_id), &now);

        emit_twap_updated(
            &env,
            pool_id,
            TwapUpdatedEvent {
                timestamp: now,
                odds,
            },
        );
        Ok(())
    }

    /// Return average odds for `outcome` over `period_secs`.
    ///
    /// Passing `0` uses the pool's configured TWAP period, defaulting to one
    /// hour. The return value uses basis points (`10_000 = 100%`). When the
    /// requested window starts before available history, current odds are
    /// returned as a conservative fallback.
    pub fn get_twap(
        env: Env,
        pool_id: u32,
        outcome: u32,
        period_secs: u64,
    ) -> Result<i128, ContractError> {
        let pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;
        // #1618 — Never hand out an oracle-derived price once its freshness
        // window has expired. No-op while the staleness check is disabled.
        Self::check_oracle_freshness(&env, pool_id)?;
        let totals = Self::read_outcome_totals(&env, pool_id, &pool);
        let current_odds = Self::current_odds_for_outcome(&totals, outcome)?;
        let effective_period = if period_secs == 0 {
            env.storage()
                .persistent()
                .get::<_, u64>(&DataKey::PoolTwapPeriod(pool_id))
                .unwrap_or(DEFAULT_TWAP_PERIOD_SECS)
        } else {
            period_secs
        };
        if effective_period == 0 {
            return Err(ContractError::DurationTooShort);
        }

        let now = env.ledger().timestamp();
        let pool_age = now.saturating_sub(pool.created_at);
        if effective_period >= pool_age || pool_age == 0 {
            return Ok(current_odds);
        }

        let state = match env
            .storage()
            .persistent()
            .get::<_, TwapState>(&DataKey::TwapState(pool_id, outcome))
        {
            Some(state) => state,
            None => return Ok(current_odds),
        };
        let snapshots = match env
            .storage()
            .persistent()
            .get::<_, Vec<TwapSnapshot>>(&DataKey::TwapSnapshots(pool_id, outcome))
        {
            Some(snapshots) => snapshots,
            None => return Ok(current_odds),
        };
        let window_start = now.saturating_sub(effective_period);
        let start_cumulative = match Self::cumulative_at(&snapshots, window_start) {
            Some(value) => value,
            None => return Ok(current_odds),
        };
        let elapsed_since_update = now.saturating_sub(state.last_updated_at) as i128;
        // #1031 — use current odds (not last snapshot) for the elapsed window
        // to avoid stale extrapolation when odds have moved since last update.
        let current_cumulative = current_odds
            .checked_mul(elapsed_since_update)
            .and_then(|weighted| state.cumulative_odds_time.checked_add(weighted))
            .ok_or(ContractError::PoolTotalOverflow)?;
        let numerator = current_cumulative
            .checked_sub(start_cumulative)
            .ok_or(ContractError::PoolTotalOverflow)?;
        Ok(numerator / effective_period as i128)
    }

    pub fn get_pool_twap_period(env: Env, pool_id: u32) -> Result<u64, ContractError> {
        if !env.storage().persistent().has(&DataKey::Pool(pool_id)) {
            return Err(ContractError::PoolNotFound);
        }
        Ok(env
            .storage()
            .persistent()
            .get::<_, u64>(&DataKey::PoolTwapPeriod(pool_id))
            .unwrap_or(DEFAULT_TWAP_PERIOD_SECS))
    }

    /// Cancel part (or all) of a previously placed bet before the pool resolves.
    ///
    /// Lets a bettor reduce their exposure on a given outcome while the market is
    /// still live. The cancelled `amount` is transferred straight back to the
    /// caller and removed from the relevant outcome total and the user's position.
    ///
    /// # Conditions
    /// * Only the betting user may cancel their own position (`user.require_auth`).
    /// * Pool must exist and be `Open` (not settled, voided, cancelled, frozen,
    ///   or disputed) and not yet expired.
    /// * `amount` must be positive and at most the user's current stake on
    ///   `outcome`.
    /// * After the cancellation, any non-zero remaining stake on `outcome` must
    ///   still satisfy the pool's configured min/max bet limits. A full
    ///   cancellation (remaining == 0) is always allowed.
    ///
    /// # Post-conditions
    /// * `amount` is refunded to the caller.
    /// * The outcome total and the pool's `total_a`/`total_b` are reduced by
    ///   `amount`; `participant_count` is left unchanged even on a full
    ///   cancellation (the participant slot is retained).
    /// * A `bet_cancelled` event is emitted with `(user, pool_id, outcome, amount)`.
    ///
    /// # Errors
    /// * `PoolNotFound` — pool ID does not exist.
    /// * `PoolNotOpen` — pool is not in the `Open` state.
    /// * `PoolExpired` — pool expiry has already passed.
    /// * `InvalidOutcome` — `outcome` index is out of range.
    /// * `InvalidBetAmount` — `amount` is non-positive or exceeds the user's
    ///   stake on `outcome`.
    /// * `NoBetFound` — caller has no position in this pool.
    /// * `BetBelowMinBet` / `BetAboveMaxBet` — remaining stake would violate the
    ///   configured per-pool bet limits.
    pub fn cancel_bet(
        env: Env,
        user: Address,
        pool_id: u32,
        outcome: u32,
        amount: i128,
    ) -> Result<i128, ContractError> {
        user.require_auth();
        Self::require_not_paused(&env)?;

        // #645 — Multi-asset pools track per-token stakes; the base-token
        // refund path here is incorrect for alt-token bets.  Callers must use
        // `cancel_multi_asset_bet` (or the equivalent multi-asset flow) instead.
        if env
            .storage()
            .persistent()
            .get::<_, bool>(&DataKey::PoolIsMultiAsset(pool_id))
            .unwrap_or(false)
        {
            return Err(ContractError::MultiAssetClaimRequired);
        }

        if amount <= 0 {
            return Err(ContractError::InvalidBetAmount);
        }

        let mut pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        // Cancellation is only allowed while the market is live.
        if pool.status != PoolStatus::Open {
            return Err(ContractError::PoolNotOpen);
        }
        if env.ledger().timestamp() >= pool.expiry {
            return Err(ContractError::PoolExpired);
        }

        let outcomes = Self::read_outcomes(&env, pool_id, &pool);
        if outcome >= outcomes.len() {
            return Err(ContractError::InvalidOutcome);
        }

        let mut user_bet = env
            .storage()
            .persistent()
            .get::<_, UserBet>(&DataKey::UserBet(pool_id, user.clone()))
            .ok_or(ContractError::NoBetFound)?;

        // Read-only here: the refund removes the position outright below, so
        // there is no reduced per-outcome balance left to persist.
        let mut outcome_bets = Self::read_user_outcome_bets(&env, pool_id, user.clone(), &user_bet);
        while outcome_bets.len() < outcomes.len() {
            outcome_bets.push_back(0);
        }
        let user_outcome_amount = outcome_bets
            .get(outcome)
            .ok_or(ContractError::InvalidOutcome)?;

        // Cannot cancel more than the user staked on this outcome.
        if amount > user_outcome_amount {
            return Err(ContractError::InvalidBetAmount);
        }

        let remaining = user_outcome_amount
            .checked_sub(amount)
            .ok_or(ContractError::InvalidBetAmount)?;

        // Re-check per-pool bet limits against the remaining stake. A full
        // cancellation (remaining == 0) closes the position and is always allowed.
        if remaining > 0 {
            // #1413 — Enforce the limits that were in force when this position
            // was placed (snapshotted by `place_bet`), not the live values. An
            // admin raising the minimum after the fact must not lock an honest
            // bettor out of partially cancelling. Positions opened before the
            // snapshot existed fall back to the live limits.
            let limits: PoolBetLimits = env
                .storage()
                .persistent()
                .get(&DataKey::UserBetLimits(pool_id, user.clone()))
                .unwrap_or(PoolBetLimits {
                    min_bet: env
                        .storage()
                        .persistent()
                        .get::<_, i128>(&DataKey::PoolMinBet(pool_id))
                        .unwrap_or(DEFAULT_MIN_BET_STROOPS),
                    max_bet: env
                        .storage()
                        .persistent()
                        .get::<_, i128>(&DataKey::PoolMaxBet(pool_id))
                        .unwrap_or(DEFAULT_MAX_BET_STROOPS),
                });
            if limits.min_bet > 0 && remaining < limits.min_bet {
                return Err(ContractError::InvalidBetAmount);
            }
            if limits.max_bet > 0 && remaining > limits.max_bet {
                return Err(ContractError::InvalidBetAmount);
            }
        }

        // Reduce the relevant outcome total.
        let mut totals = Self::read_outcome_totals(&env, pool_id, &pool);
        let current_outcome_total = totals.get(outcome).ok_or(ContractError::InvalidOutcome)?;
        totals.set(
            outcome,
            current_outcome_total
                .checked_sub(amount)
                .ok_or(ContractError::InvalidBetAmount)?,
        );

        // Mirror the legacy binary fields only for the first two outcomes.
        // Full multi-outcome accounting lives in PoolOutcomeTotals.
        if outcome == 0 {
            pool.total_a = pool
                .total_a
                .checked_sub(amount)
                .ok_or(ContractError::InvalidBetAmount)?;
            user_bet.amount_a = user_bet
                .amount_a
                .checked_sub(amount)
                .ok_or(ContractError::InvalidBetAmount)?;
        } else if outcome == 1 {
            pool.total_b = pool
                .total_b
                .checked_sub(amount)
                .ok_or(ContractError::InvalidBetAmount)?;
            user_bet.amount_b = user_bet
                .amount_b
                .checked_sub(amount)
                .ok_or(ContractError::InvalidBetAmount)?;
        }
        user_bet.total_bet = user_bet
            .total_bet
            .checked_sub(amount)
            .ok_or(ContractError::InvalidBetAmount)?;
        outcome_bets.set(outcome, remaining);

        // Refund the cancelled stake to the user.
        let token_address = env
            .storage()
            .persistent()
            .get::<_, Address>(&DataKey::Token)
            .ok_or(ContractError::NotInitialized)?;
        let token_client = token::Client::new(&env, &token_address);
        token_client.transfer(&env.current_contract_address(), &user, &amount);

        // Persist pool + outcome totals. `participant_count` is intentionally
        // left untouched, even when the user's position drops to zero.
        env.storage()
            .persistent()
            .set(&DataKey::Pool(pool_id), &pool);
        env.storage().persistent().extend_ttl(
            &DataKey::Pool(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        env.storage()
            .persistent()
            .set(&DataKey::PoolOutcomeTotals(pool_id), &totals);
        env.storage().persistent().extend_ttl(
            &DataKey::PoolOutcomeTotals(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        // Persist the user's reduced position.
        env.storage()
            .persistent()
            .set(&DataKey::UserBet(pool_id, user.clone()), &user_bet);
        env.storage().persistent().set(
            &DataKey::UserOutcomeBets(pool_id, user.clone()),
            &outcome_bets,
        );
        env.storage().persistent().extend_ttl(
            &DataKey::UserBet(pool_id, user.clone()),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        env.storage().persistent().extend_ttl(
            &DataKey::UserOutcomeBets(pool_id, user.clone()),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        emit_bet_cancelled(
            &env,
            pool_id,
            user.clone(),
            BetCancelledEvent {
                user,
                pool_id,
                outcome,
                amount,
            },
        );

        Ok(amount)
    }

    /// #160 — Cancel a pool before it is settled.
    /// Cancel a pool and refund all participants.
    ///
    /// Allows:
    /// 1. The creator to cancel the pool while status is Open.
    /// 2. The admin to cancel the pool at any time (emergency cancel).
    pub fn cancel_pool(
        env: Env,
        caller: Address,
        pool_id: u32,
        reason: String,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_not_paused(&env)?;

        if env
            .storage()
            .persistent()
            .get::<_, bool>(&DataKey::PoolIsMultiAsset(pool_id))
            .unwrap_or(false)
        {
            return Err(ContractError::MultiAssetClaimRequired);
        }

        if reason.len() > 256 {
            return Err(ContractError::DescriptionTooLong);
        }

        let mut pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;
        let original_status = pool.status.clone();

        // #1228 — Reject terminal and protected states unconditionally,
        // regardless of caller role. Disputed pools must not be cancellable
        // because that would discard a contested settlement under review.
        // Frozen pools are in a temporary protection window. Scheduled pools
        // have not yet opened for betting and cancellation would bypass the
        // scheduled lifecycle.
        match pool.status {
            PoolStatus::Settled(_) | PoolStatus::ResolutionPending(_) => {
                return Err(ContractError::PoolAlreadySettled)
            }
            PoolStatus::Voided => return Err(ContractError::PoolAlreadyVoided),
            PoolStatus::Cancelled => return Err(ContractError::PoolIsCancelled),
            PoolStatus::Disputed => return Err(ContractError::PoolIsDisputed),
            PoolStatus::Frozen => return Err(ContractError::PoolIsFrozen),
            PoolStatus::Scheduled(_) => return Err(ContractError::Unauthorized),
            _ => {}
        }

        let admin = Self::get_admin(env.clone());
        let is_admin = admin.as_ref() == Some(&caller);
        let is_creator = pool.creator == caller;
        // Admin can cancel an Open pool (emergency); creator can only cancel their own Open pool.
        let auth_ok = is_admin || (is_creator && pool.status == PoolStatus::Open);

        if !auth_ok {
            return Err(ContractError::Unauthorized);
        }

        // Refund participants in bounded batches so popular pools never exceed
        // the per-transaction instruction budget. A cursor is persisted between
        // calls; callers re-invoke `cancel_pool` until the pool reaches
        // `Cancelled` status.
        let bettors = env
            .storage()
            .persistent()
            .get::<_, Vec<Address>>(&DataKey::PoolBettors(pool_id))
            .unwrap_or_else(|| Vec::new(&env));

        let cursor_key = DataKey::CancelRefundCursor(pool_id);
        let start: u32 = env
            .storage()
            .persistent()
            .get::<_, u32>(&cursor_key)
            .unwrap_or(0);
        let end = core::cmp::min(start + CANCEL_REFUND_BATCH_SIZE, bettors.len());

        let mut total_refunded: i128 = 0;
        let mut participant_count: u32 = 0;

        let token_address = env
            .storage()
            .persistent()
            .get::<_, Address>(&DataKey::Token)
            .ok_or(ContractError::NotInitialized)?;
        let token_client = token::Client::new(&env, &token_address);

        for i in start..end {
            let bettor = bettors.get(i).unwrap();
            if let Some(user_bet) = env
                .storage()
                .persistent()
                .get::<_, UserBet>(&DataKey::UserBet(pool_id, bettor.clone()))
            {
                let refund = user_bet.total_bet;
                if refund > 0 {
                    token_client.transfer(&env.current_contract_address(), &bettor, &refund);
                    total_refunded = total_refunded.checked_add(refund).unwrap_or(total_refunded);
                    participant_count += 1;
                }
                env.storage()
                    .persistent()
                    .remove(&DataKey::UserBet(pool_id, bettor.clone()));
                env.storage()
                    .persistent()
                    .remove(&DataKey::UserOutcomeBets(pool_id, bettor.clone()));
            }
        }

        if end < bettors.len() {
            // More bettors remain — persist cursor and keep pool in its current
            // status so the next call continues refunding.
            env.storage().persistent().set(&cursor_key, &end);
            env.storage().persistent().extend_ttl(
                &cursor_key,
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
            // Persist pool (status unchanged) so it stays alive.
            env.storage()
                .persistent()
                .set(&DataKey::Pool(pool_id), &pool);
            env.storage().persistent().extend_ttl(
                &DataKey::Pool(pool_id),
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
        } else {
            // All bettors processed — finalize cancellation.
            env.storage().persistent().remove(&cursor_key);
            pool.status = PoolStatus::Cancelled;
            env.storage()
                .persistent()
                .set(&DataKey::Pool(pool_id), &pool);
            // #189 — cancelled pool must stay accessible for queries/records.
            env.storage().persistent().extend_ttl(
                &DataKey::Pool(pool_id),
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
        }

        emit_cancel_pool(
            &env,
            pool_id,
            PoolCancelledEvent {
                cancelled_by: caller.clone(),
                reason,
                total_refunded,
                participant_count,
            },
        );
        if original_status != pool.status {
            emit_market_lifecycle(
                &env,
                pool_id,
                "cancelled",
                Some(original_status),
                pool.status.clone(),
                Some(caller),
            );
        }

        Ok(())
    }

    /// Extend an open pool's duration before it expires.
    ///
    /// Gives a market more time to resolve without having to settle/void and
    /// recreate it. The expiry is pushed out by `additional_seconds`, subject to
    /// two bounds: a per-call cap of `MAX_EXTENSION_SECS`, and a hard cap of
    /// `MAX_POOL_DURATION_SECS` total lifetime measured from the pool's
    /// `created_at` timestamp.
    ///
    /// # Conditions
    /// * Only the pool creator may extend (`creator.require_auth`).
    /// * Pool must exist and be `Open` (extension is rejected for settled,
    ///   voided, cancelled, frozen, or disputed pools).
    /// * Pool must not have expired yet.
    /// * `additional_seconds` must be positive — duration can only be increased.
    /// * `additional_seconds` must not exceed `MAX_EXTENSION_SECS`.
    /// * The resulting expiry must not exceed `created_at + MAX_POOL_DURATION_SECS`.
    ///
    /// # Post-conditions
    /// * `pool.expiry` is increased by `additional_seconds`.
    /// * A `pool_duration_extended` event is emitted carrying the new expiry.
    ///
    /// Returns the pool's new expiry timestamp.
    ///
    /// # Errors
    /// * `PoolNotFound` — pool ID does not exist.
    /// * `Unauthorized` — caller is not the pool creator.
    /// * `PoolNotOpen` — pool is not in the `Open` state (covers frozen/disputed).
    /// * `PoolExpired` — pool expiry has already passed.
    /// * `DurationTooShort` — `additional_seconds` is zero.
    /// * `DurationTooLong` — `additional_seconds` exceeds `MAX_EXTENSION_SECS`,
    ///   or the extension would exceed `MAX_POOL_DURATION_SECS`.
    /// * `ExpiryOverflow` — expiry arithmetic overflowed.
    pub fn extend_pool_duration(
        env: Env,
        creator: Address,
        pool_id: u32,
        additional_seconds: u64,
    ) -> Result<u64, ContractError> {
        let mut pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        // Authorize the on-chain pool admin (creator) with an explicit
        // signature rather than trusting a caller-supplied invoker address.
        // This must happen before pause/state gating for admin paths.
        pool.creator.require_auth();
        if creator != pool.creator {
            return Err(ContractError::Unauthorized);
        }

        Self::require_not_paused(&env)?;

        // Only open pools can be extended — frozen/disputed/settled/voided/
        // cancelled all reject here.
        if pool.status != PoolStatus::Open {
            return Err(ContractError::PoolNotOpen);
        }

        if env.ledger().timestamp() >= pool.expiry {
            return Err(ContractError::PoolExpired);
        }

        // Duration can only be increased.
        if additional_seconds == 0 {
            return Err(ContractError::DurationTooShort);
        }

        // Bound how far a single call can push the expiry out.
        if additional_seconds > MAX_EXTENSION_SECS {
            return Err(ContractError::DurationTooLong);
        }

        let new_expiry = pool
            .expiry
            .checked_add(additional_seconds)
            .ok_or(ContractError::ExpiryOverflow)?;

        // Enforce the maximum total lifetime measured from creation.
        let max_expiry = pool
            .created_at
            .checked_add(MAX_POOL_DURATION_SECS)
            .ok_or(ContractError::ExpiryOverflow)?;
        if new_expiry > max_expiry {
            return Err(ContractError::DurationTooLong);
        }

        if pool.deposit_deadline == pool.expiry {
            pool.deposit_deadline = new_expiry;
        }
        pool.expiry = new_expiry;
        env.storage()
            .persistent()
            .set(&DataKey::Pool(pool_id), &pool);
        env.storage().persistent().extend_ttl(
            &DataKey::Pool(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        emit_pool_duration_extended(
            &env,
            pool_id,
            PoolDurationExtendedEvent {
                creator,
                new_expiry,
            },
        );

        Ok(new_expiry)
    }

    /// Assign a delegated settler for a pool. Only the pool creator can call this.
    pub fn assign_settler(
        env: Env,
        creator: Address,
        pool_id: u32,
        settler: Address,
    ) -> Result<(), ContractError> {
        creator.require_auth();
        // #1620 — Admin flows that mutate market state are blocked while paused.
        Self::require_not_paused(&env)?;

        let pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        if creator != pool.creator {
            return Err(ContractError::Unauthorized);
        }

        env.storage()
            .persistent()
            .set(&DataKey::DelegatedSettler(pool_id), &settler);

        emit_assign_settler(&env, pool_id, creator, settler);
        Ok(())
    }

    /// Get the delegated settler for a pool, if one has been assigned.
    pub fn get_delegated_settler(env: Env, pool_id: u32) -> Option<Address> {
        env.storage()
            .persistent()
            .get(&DataKey::DelegatedSettler(pool_id))
    }

    /// Set the minimum number of participants a pool must have before it can be
    /// settled. A creator could otherwise settle a market with a single
    /// participant (or none); requiring a threshold prevents unfair early
    /// settlement of thin markets.
    ///
    /// Only the treasury recipient may call this. The value persists and applies
    /// to all future `settle_pool` / `settle_pools` calls. Pass 0 to disable the
    /// check entirely. Emits `min_settlement_participants_set`.
    pub fn set_min_settlement_participants(
        env: Env,
        caller: Address,
        min_participants: u32,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;

        let old_min: u32 = env
            .storage()
            .persistent()
            .get(&DataKey::MinSettlementParticipants)
            .unwrap_or(DEFAULT_MIN_SETTLEMENT_PARTICIPANTS);
        env.storage()
            .persistent()
            .set(&DataKey::MinSettlementParticipants, &min_participants);

        emit_min_settlement_participants_set(&env, old_min, min_participants);
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "set_min_settlement_participants"),
            audit_log::AdminActionDetail::SetMinSettlementParticipants(audit_log::AuditSetMinSettlementParticipants {
                before: old_min,
                after: min_participants,
            }),
        );
        Ok(())
    }

    /// Return the configured minimum participant count required to settle a pool
    /// (defaults to `DEFAULT_MIN_SETTLEMENT_PARTICIPANTS`).
    pub fn get_min_settlement_participants(env: Env) -> u32 {
        env.storage()
            .persistent()
            .get::<_, u32>(&DataKey::MinSettlementParticipants)
            .unwrap_or(DEFAULT_MIN_SETTLEMENT_PARTICIPANTS)
    }

    /// Internal settlement logic shared by `settle_pool` and `settle_pools`.
    /// Does NOT call `require_auth` — the caller must authenticate before calling.
    fn settle_single_pool(
        env: &Env,
        caller: &Address,
        pool_id: u32,
        winning_outcome: u32,
    ) -> Result<(), ContractError> {
        Self::require_not_paused(env)?;

        let mut pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        let admin = Self::get_admin(env.clone());
        let is_admin = admin.is_some() && admin.as_ref().unwrap() == caller;
        let is_creator = pool.creator == *caller;
        let delegated_settler = Self::get_delegated_settler(env.clone(), pool_id);
        let is_delegated =
            delegated_settler.is_some() && delegated_settler.as_ref().unwrap() == caller;

        if !is_admin && !is_creator && !is_delegated {
            return Err(ContractError::Unauthorized);
        }

        let source = if is_admin {
            SettlementSource::Admin
        } else if is_creator {
            SettlementSource::Creator
        } else {
            SettlementSource::Operator
        };

        if pool.status != PoolStatus::Open {
            return Err(ContractError::PoolAlreadySettled);
        }

        // #1680 — Reject resolution while the market is still open for trading.
        // The ledger timestamp must be at or after the pool's close time (expiry)
        // before an oracle result can be accepted.
        if env.ledger().timestamp() < pool.expiry {
            return Err(ContractError::MarketStillOpen);
        }

        // Block settlement of pools that have not reached the configured minimum
        // participant count, preventing unfair early settlement of thin markets.
        let min_participants = Self::get_min_settlement_participants(env.clone());
        if pool.participant_count < min_participants {
            return Err(ContractError::InsufficientParticipants);
        }

        // #1444 — Reject resolution against a stale oracle price feed.
        Self::check_oracle_freshness(env, pool_id)?;

        let outcomes = Self::read_outcomes(env, pool_id, &pool);
        // #1415 — Settlement validates `winning_outcome` against the label set
        // the UI renders, then pays it out of the per-outcome totals. If the
        // two vectors describe a different number of outcomes, a winner could
        // be validated against one set and displayed from another, so require
        // them to agree before resolving.
        let totals = Self::read_outcome_totals(env, pool_id, &pool);
        if outcomes.len() != totals.len() {
            return Err(ContractError::InvalidOutcome);
        }
        if winning_outcome >= outcomes.len() {
            return Err(ContractError::InvalidOutcome);
        }

        // #1416 — A zero dispute window means the resolution is immediately
        // final (Open → Settled). A positive window opens a time-bounded
        // dispute window (Open → ResolutionPending) during which challenges may
        // be submitted and payouts are paused until finalization.
        let previous_status = pool.status.clone();
        let dispute_window = env
            .storage()
            .persistent()
            .get::<_, u64>(&DataKey::DisputeWindow)
            .unwrap_or(0);
        if dispute_window == 0 {
            pool.status = PoolStatus::Settled(winning_outcome);
        } else {
            pool.status = PoolStatus::ResolutionPending(winning_outcome);
        }
        pool.settled = true;
        pool.winning_outcome = Some(winning_outcome);

        // #171 — compute totals for the enriched settlement event.
        // #167 — use configurable protocol fee instead of hard-coded 2%.
        let winning_side_total = totals
            .get(winning_outcome)
            .ok_or(ContractError::InvalidOutcome)?;
        let total_pool_volume = Self::sum_totals(&totals)?;
        // Resolve the fee against any configured volume tiers (flat fee when
        // none apply), and always lock the resolved bps for this pool so
        // winner claims deduct exactly the fee fixed here — including
        // untiered pools, which would otherwise fall back to the live,
        // mutable `ProtocolFee` at claim time (#1235).
        let fee_bps = Self::resolve_fee_bps_for_volume(env, total_pool_volume);
        // #1233 — Refuse to resolve a market nobody backed. Only the index was
        // range-checked, so a pool whose only bettor staked outcome 0 could be
        // settled to outcome 1: `claim_winnings` then returned `NoWinningBets`
        // for everyone, every exit path requires a non-settled status, and a
        // settlement fee was recorded that nobody could ever collect. The
        // creator could lock every bettor's deposit permanently.
        if winning_side_total <= 0 {
            return Err(ContractError::NoWinningBets);
        }
        let fee_amount = Self::calc_protocol_fee(total_pool_volume, fee_bps as i128)
            .ok_or(ContractError::PoolTotalOverflow)?;
        env.storage()
            .persistent()
            .set(&DataKey::PoolFeeBps(pool_id), &fee_bps);
        env.storage().persistent().extend_ttl(
            &DataKey::PoolFeeBps(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        env.storage()
            .persistent()
            .set(&DataKey::Pool(pool_id), &pool);
        // #195 — record the market's protocol fee for pool-level reporting.
        env.storage()
            .persistent()
            .set(&DataKey::PoolSettlementProtocolFee(pool_id), &fee_amount);
        env.storage().persistent().extend_ttl(
            &DataKey::PoolSettlementProtocolFee(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        // #176 — persist the settlement source so it can be queried off-chain
        // without replaying event history.
        env.storage()
            .persistent()
            .set(&DataKey::PoolSettlementSource(pool_id), &source);
        env.storage().persistent().extend_ttl(
            &DataKey::PoolSettlementSource(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        // #189 — keep pool accessible for claim operations after settlement.
        env.storage().persistent().extend_ttl(
            &DataKey::Pool(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        env.storage().persistent().set(
            &DataKey::PoolSettlementTime(pool_id),
            &env.ledger().timestamp(),
        );
        env.storage().persistent().extend_ttl(
            &DataKey::PoolSettlementTime(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        // #1416 — Store the resolution deadline (settlement_time + dispute_window)
        // so `finalize_resolution` and `try_auto_finalize` can check whether the
        // dispute window has elapsed without re-reading the global config. Only
        // stored when a dispute window is active; pools settled directly to
        // `Settled` (window == 0) are immediately final and have no deadline.
        if dispute_window > 0 {
            let resolution_deadline = env
                .ledger()
                .timestamp()
                .saturating_add(dispute_window);
            env.storage().persistent().set(
                &DataKey::PoolResolutionDeadline(pool_id),
                &resolution_deadline,
            );
            env.storage().persistent().extend_ttl(
                &DataKey::PoolResolutionDeadline(pool_id),
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
        }

        // #176 — emit enriched settlement event including source metadata.
        emit_settle_pool(
            env,
            pool_id,
            SettlePoolEvent {
                caller: caller.clone(),
                winning_outcome,
                winning_side_total,
                total_pool_volume,
                fee_amount,
                source: source.clone(),
            },
        );
        emit_market_lifecycle(
            env,
            pool_id,
            if dispute_window == 0 { "settled" } else { "resolution_pending" },
            Some(previous_status),
            pool.status.clone(),
            Some(caller.clone()),
        );
        Ok(())
    }

    /// Settle an expired pool by declaring the winning outcome.
    ///
    /// When the configured dispute window is **zero** (`set_dispute_window(0)`),
    /// the resolution is immediately final: the pool transitions directly from
    /// `Open` to `Settled(winning_outcome)` and winners may claim right away.
    ///
    /// When the dispute window is **positive**, the pool transitions from `Open`
    /// to `ResolutionPending(winning_outcome)`, a non-final state that opens a
    /// time-bounded dispute window. The resolution becomes final (`Settled`)
    /// once the dispute window elapses without a challenge — either via
    /// [`finalize_resolution`](Self::finalize_resolution) or automatically when
    /// a winner attempts to claim. During the window any authorised party may
    /// challenge via [`dispute_pool`](Self::dispute_pool).
    ///
    /// Fixes the market's protocol fee (computed as `floor(bps × total volume)`),
    /// records the settlement source, stores the resolution deadline (when a
    /// window is active), and emits a `settle_pool` event. After finalization,
    /// winners call [`claim_winnings`](Self::claim_winnings). The caller must be
    /// the pool creator or a delegated settler assigned via
    /// [`assign_settler`](Self::assign_settler).
    ///
    /// # Arguments
    /// * `caller` – must authorize the call and be the creator or delegated settler.
    /// * `pool_id` – pool to settle; must exist, be `Open`, and have expired.
    /// * `winning_outcome` – zero-based index of the winning outcome; must be in range.
    ///
    /// # Errors
    /// * `ContractPaused` – the contract is globally paused.
    /// * `PoolNotFound` – pool does not exist.
    /// * `Unauthorized` – caller is neither creator nor delegated settler.
    /// * `PoolAlreadySettled` – pool is not in `Open` status.
    /// * `MarketStillOpen` – the pool's close time (`expiry`) has not been reached.
    /// * `InvalidOutcome` – `winning_outcome` is out of range.
    /// * `PoolTotalOverflow` – overflow while summing pool totals.
    ///
    /// # Events
    /// Emits a `settle_pool` event with caller, winning outcome, winning-side
    /// total, total pool volume, fee amount, and settlement source.
    pub fn settle_pool(
        env: Env,
        caller: Address,
        pool_id: u32,
        winning_outcome: u32,
    ) -> Result<(), ContractError> {
        if !Self::is_initialized(&env) {
            panic_with_error!(&env, ContractError::NotInitialized);
        }
        caller.require_auth();
        Self::settle_single_pool(&env, &caller, pool_id, winning_outcome)
    }

    /// Submit an oracle result under the existing settlement authority rules.
    /// A pool has one settlement. Its accepted round and reporter are recorded
    /// in the same invocation as settlement, including during a dispute window.
    pub fn submit_oracle_report(
        env: Env,
        reporter: Address,
        pool_id: u32,
        round: u64,
        winning_outcome: u32,
    ) -> Result<(), ContractError> {
        reporter.require_auth();
        let store = env.storage().persistent();
        let key = DataKey::OracleReport(pool_id);
        if let Some((accepted_round, accepted_reporter)) = store.get::<_, (u64, Address)>(&key) {
            if accepted_round == round && accepted_reporter == reporter {
                return Err(ContractError::DuplicateOracleReport);
            }
            return Err(ContractError::PoolAlreadySettled);
        }
        Self::settle_single_pool(&env, &reporter, pool_id, winning_outcome)?;
        store.set(&key, &(round, reporter));
        store.extend_ttl(&key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);
        Ok(())
    }

    /// #351 — Batch settle multiple expired pools in a single call.
    ///
    /// Accepts up to 20 `(pool_id, winning_outcome)` pairs. Each pool is
    /// validated independently — a failure for one pool does not block others.
    /// Only callers authorized to settle each respective pool may do so.
    ///
    /// Returns a `Vec<SettleResult>` with one entry per requested pool
    /// indicating whether settlement succeeded.
    pub fn settle_pools(
        env: Env,
        caller: Address,
        pools: Vec<PoolSettleRequest>,
    ) -> SettleBatchResult {
        caller.require_auth();
        if !Self::is_initialized(&env) {
            panic_with_error!(&env, ContractError::NotInitialized);
        }
        if Self::is_paused(env.clone()) {
            panic_with_error!(&env, ContractError::ContractPaused);
        }
        let mut results = Vec::new(&env);
        let mut seen_pool_ids: Vec<u32> = Vec::new(&env);
        let total = pools.len();
        let truncated = total > MAX_BATCH_OPERATIONS;
        let cap = core::cmp::min(total, MAX_BATCH_OPERATIONS);
        for req in pools.iter().take(cap as usize) {
            if seen_pool_ids.contains(req.pool_id) {
                results.push_back(SettleResult {
                    pool_id: req.pool_id,
                    success: false,
                    error_code: ContractError::DuplicateSettlementRequest as u32,
                });
                continue;
            }
            seen_pool_ids.push_back(req.pool_id);
            match Self::settle_single_pool(&env, &caller, req.pool_id, req.winning_outcome) {
                Ok(()) => results.push_back(SettleResult {
                    pool_id: req.pool_id,
                    success: true,
                    error_code: 0,
                }),
                Err(e) => results.push_back(SettleResult {
                    pool_id: req.pool_id,
                    success: false,
                    error_code: e as u32,
                }),
            }
        }
        SettleBatchResult { results, truncated }
    }

    /// #1416 — Finalize a pending resolution, transitioning the pool from
    /// `ResolutionPending` to `Settled` after the dispute window has elapsed.
    ///
    /// Callable by **anyone** — no authorization required. The function verifies
    /// that the pool is in `ResolutionPending` status and that the dispute window
    /// deadline has passed. If a challenge was recorded (the pool is `Disputed`),
    /// finalization is rejected.
    ///
    /// This is the explicit entry point for finalization. Claims also
    /// auto-finalize expired pending resolutions via [`try_auto_finalize`](Self::try_auto_finalize),
    /// so calling this function is only necessary when no winner is ready to claim.
    ///
    /// # Arguments
    /// * `pool_id` – pool to finalize.
    ///
    /// # Errors
    /// * `PoolNotFound` – pool does not exist.
    /// * `ResolutionNotPending` – pool is not in `ResolutionPending` status.
    /// * `ResolutionNotFinal` – dispute window has not yet elapsed.
    ///
    /// # Events
    /// Emits `resolution_finalized` with `auto = false`.
    pub fn finalize_resolution(env: Env, pool_id: u32) -> Result<(), ContractError> {
        Self::finalize_resolution_internal(&env, pool_id, None, false)
    }

    /// #1416 — Internal finalization logic shared by the public
    /// `finalize_resolution` entry point and the auto-finalize claim path.
    ///
    /// * `finalizer` – `Some(address)` when triggered by an explicit call,
    ///   `None` when auto-triggered by a claim path.
    /// * `auto` – `true` when triggered by a claim, `false` for explicit calls.
    fn finalize_resolution_internal(
        env: &Env,
        pool_id: u32,
        finalizer: Option<Address>,
        auto: bool,
    ) -> Result<(), ContractError> {
        let mut pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        let winning_outcome = match pool.status {
            PoolStatus::ResolutionPending(o) => o,
            _ => return Err(ContractError::ResolutionNotPending),
        };

        let deadline = env
            .storage()
            .persistent()
            .get::<_, u64>(&DataKey::PoolResolutionDeadline(pool_id))
            .ok_or(ContractError::ResolutionNotPending)?;

        if env.ledger().timestamp() < deadline {
            return Err(ContractError::ResolutionNotFinal);
        }

        let previous_status = pool.status.clone();
        pool.status = PoolStatus::Settled(winning_outcome);
        env.storage()
            .persistent()
            .set(&DataKey::Pool(pool_id), &pool);
        env.storage().persistent().extend_ttl(
            &DataKey::Pool(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        emit_resolution_finalized(env, pool_id, winning_outcome, finalizer.clone(), auto);
        emit_market_lifecycle(
            env,
            pool_id,
            "resolution_finalized",
            Some(previous_status),
            pool.status.clone(),
            finalizer,
        );
        Ok(())
    }

    /// #1416 — Auto-finalize a pending resolution if the dispute window has
    /// elapsed. Called by both claim paths (`claim_winnings_internal` and
    /// `claim_multi_asset_winnings`) before reading the pool, so that claims
    /// against an expired `ResolutionPending` pool proceed without requiring
    /// a separate `finalize_resolution` transaction.
    ///
    /// If the pool is `ResolutionPending` and the deadline has passed, the pool
    /// is finalized to `Settled` in storage. If the deadline has not passed,
    /// returns `ResolutionNotFinal`. If the pool is in any other status, this
    /// is a no-op.
    fn try_auto_finalize(env: &Env, pool_id: u32) -> Result<(), ContractError> {
        let pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        if !matches!(pool.status, PoolStatus::ResolutionPending(_)) {
            return Ok(());
        }

        Self::finalize_resolution_internal(env, pool_id, None, true)
    }

    /// #176 — Return the settlement source for a pool, or `None` if not yet settled.
    pub fn get_settlement_source(env: Env, pool_id: u32) -> Option<SettlementSource> {
        env.storage()
            .persistent()
            .get(&DataKey::PoolSettlementSource(pool_id))
    }

    /// Mark a pool as void. Only the creator may call this before the pool is
    /// settled or already voided. Once voided, users call `claim_refund` to
    /// recover their original stakes in full.
    pub fn void_pool(env: Env, caller: Address, pool_id: u32) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_not_paused(&env)?;

        let mut pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        if caller != pool.creator {
            return Err(ContractError::Unauthorized);
        }

        match pool.status {
            PoolStatus::Open => {}
            PoolStatus::Voided => return Err(ContractError::PoolAlreadyVoided),
            PoolStatus::Cancelled => return Err(ContractError::PoolIsCancelled),
            _ => return Err(ContractError::PoolCannotBeVoided),
        }

        let previous_status = pool.status.clone();
        pool.status = PoolStatus::Voided;
        env.storage()
            .persistent()
            .set(&DataKey::Pool(pool_id), &pool);
        // #189 — voided pool must stay accessible for refund claims.
        env.storage().persistent().extend_ttl(
            &DataKey::Pool(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        emit_void_pool(&env, pool_id, caller.clone());
        emit_market_lifecycle(
            &env,
            pool_id,
            "voided",
            Some(previous_status),
            pool.status.clone(),
            Some(caller.clone()),
        );
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "void_pool"),
            audit_log::AdminActionDetail::VoidPool(audit_log::AuditVoidPool { pool_id }),
        );
        Ok(())
    }

    /// Refund a user's original stake from a voided or cancelled pool. No fee is taken.
    /// The bet entry is removed after the refund to prevent double-claims.
    pub fn claim_refund(env: Env, user: Address, pool_id: u32) -> Result<i128, ContractError> {
        user.require_auth();
        Self::require_not_paused(&env)?;

        // #618 — Multi-asset pools require per-token refund logic.
        if env
            .storage()
            .persistent()
            .get::<_, bool>(&DataKey::PoolIsMultiAsset(pool_id))
            .unwrap_or(false)
        {
            return Err(ContractError::MultiAssetClaimRequired);
        }

        let pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        // Refunds are allowed only for voided or cancelled pools.
        if pool.status != PoolStatus::Voided && pool.status != PoolStatus::Cancelled {
            return Err(ContractError::PoolNotSettled);
        }

        let user_bet = env
            .storage()
            .persistent()
            .get::<_, UserBet>(&DataKey::UserBet(pool_id, user.clone()))
            .ok_or(ContractError::NoBetFound)?;

        let previous_status = pool.status.clone();
        let refund = user_bet.total_bet;
        if refund == 0 {
            return Err(ContractError::NothingToRefund);
        }

        let token_address = env
            .storage()
            .persistent()
            .get::<_, Address>(&DataKey::Token)
            .ok_or(ContractError::NotInitialized)?;
        let token_client = token::Client::new(&env, &token_address);

        token_client.transfer(&env.current_contract_address(), &user, &refund);

        env.storage()
            .persistent()
            .remove(&DataKey::UserBet(pool_id, user.clone()));
        env.storage()
            .persistent()
            .remove(&DataKey::UserOutcomeBets(pool_id, user.clone()));

        // #705 — Reduce user exposure when refund is claimed.
        Self::reduce_user_exposure(&env, &user, pool_id, refund);

        emit_claim_refund(&env, pool_id, user.clone(), refund);

        // Record refund in user claim history for analytics.
        Self::append_claim_history(
            &env,
            &user,
            UserClaimEntry {
                pool_id,
                amount: refund,
                fee: 0,
                timestamp: env.ledger().timestamp(),
                winning_outcome: 0,
                status: UserClaimStatus::Refunded,
            },
        );

        Ok(refund)
    }

    /// #412 — Claim a refund from an expired but unsettled pool.
    ///
    /// When a pool's expiry timestamp has passed and the creator never called
    /// `settle_pool`, user funds would otherwise be stuck. This function lets
    /// any bettor reclaim their original stake in full — no protocol fee is
    /// deducted (fees only apply to winning payouts).
    ///
    /// # Conditions
    /// * Pool must exist.
    /// * Pool status must be `Open` (not already settled, voided, cancelled, etc.).
    /// * Current ledger timestamp must be strictly greater than `pool.expiry`.
    /// * Caller must have an active bet record in the pool.
    ///
    /// # Post-conditions
    /// * The user's bet record is removed — double-claim is impossible.
    /// * The full `total_bet` amount is transferred back to the user.
    /// * A `claim_expired` event is emitted.
    ///
    /// # Errors
    /// * `PoolNotFound` — pool ID does not exist.
    /// * `PoolNotOpen` — pool is already settled, voided, cancelled, or frozen.
    /// * `PoolNotExpired` — pool expiry has not yet passed.
    /// * `NoBetFound` — caller has no bet in this pool.
    /// * `NothingToRefund` — bet record exists but total_bet is zero.
    pub fn claim_expired(env: Env, user: Address, pool_id: u32) -> Result<i128, ContractError> {
        user.require_auth();
        if !Self::is_initialized(&env) {
            panic_with_error!(&env, ContractError::NotInitialized);
        }
        Self::require_not_paused(&env)?;

        // #618 — Multi-asset pools require per-token refund logic.
        if env
            .storage()
            .persistent()
            .get::<_, bool>(&DataKey::PoolIsMultiAsset(pool_id))
            .unwrap_or(false)
        {
            return Err(ContractError::MultiAssetClaimRequired);
        }

        let mut pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        // #1231 — Settlement and expiry refund are mutually exclusive by status.
        //
        // `settle_pool` requires `Open` and `claim_expired` used to run in the
        // very same ledger second it became legal, so a loser could refund at
        // `expiry + 1` and the creator could still settle afterwards. The refund
        // moved tokens out without touching the outcome totals settlement reads,
        // so the winner's payout was computed from a stale (larger) total and
        // reverted with a bare shortfall.
        //
        // Both halves are fixed here: the first expiry refund closes settlement
        // by moving the pool to `Voided` (already meaning "every participant may
        // claim a full refund"), and the refund now decrements the same
        // `PoolOutcomeTotals` / `total_a` / `total_b` that `cancel_bet` and
        // settlement use. `Voided` is accepted below so the remaining losers can
        // still be refunded; a pool only reaches that state after expiry has
        // passed, so this cannot be used to short-circuit a live pool.
        if pool.status != PoolStatus::Open && pool.status != PoolStatus::Voided {
            return Err(ContractError::PoolNotOpen);
        }

        // Pool must have actually expired. Checked for `Voided` too, so an
        // expiry refund cannot be used to drain a pool that is still open.
        // #1408 — use the same predicate as refund_expired_pool: expiry +
        // GRACE_PERIOD_SECS, so a pool is consistently refundable through
        // both entrypoints at exactly the same time.
        if env.ledger().timestamp() < pool.expiry + GRACE_PERIOD_SECS {
            return Err(ContractError::PoolNotExpired);
        }

        let user_bet = env
            .storage()
            .persistent()
            .get::<_, UserBet>(&DataKey::UserBet(pool_id, user.clone()))
            .ok_or(ContractError::NoBetFound)?;

        let refund = user_bet.total_bet;
        if refund == 0 {
            return Err(ContractError::NothingToRefund);
        }

        // #1231 — Mirror `cancel_bet`: the refunded stake has to leave the
        // outcome totals, or settlement later reads a total the contract no
        // longer holds. The refund closes the user's whole position, so every
        // outcome they staked on is debited in full from `PoolOutcomeTotals`,
        // with `total_a`/`total_b` mirrored for the first two outcomes.
        //
        // `read_user_outcome_bets` carries the legacy fallback (positions
        // recorded before per-outcome tracking fall back to `amount_a`/
        // `amount_b`), so older pools are debited correctly too.
        let outcomes = Self::read_outcomes(&env, pool_id, &pool);
        let mut outcome_bets = Self::read_user_outcome_bets(&env, pool_id, user.clone(), &user_bet);
        while outcome_bets.len() < outcomes.len() {
            outcome_bets.push_back(0);
        }
        let mut totals = Self::read_outcome_totals(&env, pool_id, &pool);
        for i in 0..outcome_bets.len() {
            let outcome = i as u32;
            let staked = outcome_bets.get(i).unwrap_or(0);
            if staked <= 0 {
                continue;
            }
            let current = totals.get(i).ok_or(ContractError::InvalidOutcome)?;
            totals.set(
                i,
                current
                    .checked_sub(staked)
                    .ok_or(ContractError::InvalidBetAmount)?,
            );
            if outcome == 0 {
                pool.total_a = pool
                    .total_a
                    .checked_sub(staked)
                    .ok_or(ContractError::InvalidBetAmount)?;
            } else if outcome == 1 {
                pool.total_b = pool
                    .total_b
                    .checked_sub(staked)
                    .ok_or(ContractError::InvalidBetAmount)?;
            }
        }

        // #1231 — Close settlement before the money moves. `settle_pool` only
        // accepts `Open`, so flipping to `Voided` here makes the two paths
        // mutually exclusive: once any bettor is expiry-refunded, the market
        // can no longer be resolved and every remaining participant is refunded
        // in full rather than one side being paid from totals the contract no
        // longer holds.
        let previous_status = pool.status.clone();
        if pool.status == PoolStatus::Open {
            pool.status = PoolStatus::Voided;
        }

        // Persist the decremented pool and outcome totals so settlement and
        // subsequent refunds both read the post-refund figures.
        env.storage()
            .persistent()
            .set(&DataKey::Pool(pool_id), &pool);
        env.storage().persistent().extend_ttl(
            &DataKey::Pool(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        env.storage()
            .persistent()
            .set(&DataKey::PoolOutcomeTotals(pool_id), &totals);
        env.storage().persistent().extend_ttl(
            &DataKey::PoolOutcomeTotals(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        // Transfer original stake back — no fee deducted.
        let token_address = env
            .storage()
            .persistent()
            .get::<_, Address>(&DataKey::Token)
            .ok_or(ContractError::NotInitialized)?;
        let token_client = token::Client::new(&env, &token_address);
        token_client.transfer(&env.current_contract_address(), &user, &refund);

        // Remove bet record to prevent double-claim.
        env.storage()
            .persistent()
            .remove(&DataKey::UserBet(pool_id, user.clone()));
        env.storage()
            .persistent()
            .remove(&DataKey::UserOutcomeBets(pool_id, user.clone()));

        // #705 — Reduce user exposure when expired claim is processed.
        Self::reduce_user_exposure(&env, &user, pool_id, refund);

        // Record refund in user claim history for analytics consistency with claim_refund.
        Self::append_claim_history(
            &env,
            &user,
            UserClaimEntry {
                pool_id,
                amount: refund,
                fee: 0,
                timestamp: env.ledger().timestamp(),
                winning_outcome: 0,
                status: UserClaimStatus::Refunded,
            },
        );

        if matches!(previous_status, PoolStatus::Open) {
            emit_market_lifecycle(
                &env,
                pool_id,
                "expired_refund_started",
                Some(previous_status),
                pool.status.clone(),
                Some(user.clone()),
            );
        }
        emit_claim_expired(&env, pool_id, user, refund);

        Ok(refund)
    }

    /// #1257 — Maximum number of bettors refunded per `refund_expired_pool`
    /// call.  Keeping this well below the Soroban per-transaction resource
    /// budget ensures the sweep never exceeds the budget even on a popular pool.
    /// Callers repeat the call (passing the same `pool_id`) until the function
    /// returns `Ok(())` and the pool's `PoolExpiredRefundCursor` key is absent,
    /// indicating all bettors have been processed.
    const REFUND_EXPIRED_BATCH_SIZE: u32 = 25;

    pub fn refund_expired_pool(env: Env, pool_id: u32) -> Result<(), ContractError> {
        if !Self::is_initialized(&env) {
            panic_with_error!(&env, ContractError::NotInitialized);
        }
        Self::require_not_paused(&env)?;

        // #646 — Multi-asset pools hold user stakes in various alternative
        // tokens (PoolTokenDeposit entries), not the base token.  Refunding
        // via DataKey::Token would drain the wrong balance and leave alt-token
        // funds permanently locked.  Callers must use the multi-asset refund
        // path instead.
        if env
            .storage()
            .persistent()
            .get::<_, bool>(&DataKey::PoolIsMultiAsset(pool_id))
            .unwrap_or(false)
        {
            return Err(ContractError::MultiAssetClaimRequired);
        }

        let mut pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        // #1257 — Allow re-entry when a previous batch left the pool in
        // Cancelled state (sweep in progress).  Only reject truly terminal or
        // wrong-state pools.
        match pool.status {
            PoolStatus::Open => {
                // First call: validate expiry and transition to Cancelled.
                if env.ledger().timestamp() < pool.expiry + GRACE_PERIOD_SECS {
                    return Err(ContractError::PoolNotExpiredGracePeriod);
                }
                let previous_status = pool.status.clone();
                pool.status = PoolStatus::Cancelled;
                env.storage()
                    .persistent()
                    .set(&DataKey::Pool(pool_id), &pool);
                env.storage().persistent().extend_ttl(
                    &DataKey::Pool(pool_id),
                    POOL_BUMP_THRESHOLD,
                    POOL_BUMP_TARGET,
                );
                emit_market_lifecycle(
                    &env,
                    pool_id,
                    "expired_refund_sweep_started",
                    Some(previous_status),
                    pool.status.clone(),
                    None,
                );
            }
            PoolStatus::Cancelled => {
                // Continuation call: cursor must still be present (i.e. sweep
                // is in progress).  If no cursor exists the sweep already
                // completed and there is nothing more to do.
                let cursor_present = env
                    .storage()
                    .persistent()
                    .has(&DataKey::PoolExpiredRefundCursor(pool_id));
                if !cursor_present {
                    return Err(ContractError::PoolIsCancelled);
                }
            }
            _ => return Err(ContractError::PoolNotOpen),
        }

        let bettors = env
            .storage()
            .persistent()
            .get::<_, Vec<Address>>(&DataKey::PoolBettors(pool_id))
            .unwrap_or_else(|| Vec::new(&env));

        // #1257 — Read resume cursor; default to 0 on the first call.
        let start: u32 = env
            .storage()
            .persistent()
            .get(&DataKey::PoolExpiredRefundCursor(pool_id))
            .unwrap_or(0);

        let total_bettors = bettors.len();
        let end = core::cmp::min(start + Self::REFUND_EXPIRED_BATCH_SIZE, total_bettors);

        let mut total_refunded: i128 = 0;
        let token_address = env
            .storage()
            .persistent()
            .get::<_, Address>(&DataKey::Token)
            .ok_or(ContractError::NotInitialized)?;
        let token_client = token::Client::new(&env, &token_address);

        for idx in start..end {
            let bettor = bettors.get(idx).unwrap();
            if let Some(user_bet) = env
                .storage()
                .persistent()
                .get::<_, UserBet>(&DataKey::UserBet(pool_id, bettor.clone()))
            {
                let refund = user_bet.total_bet;
                if refund > 0 {
                    token_client.transfer(&env.current_contract_address(), &bettor, &refund);
                    Self::reduce_user_exposure(&env, &bettor, pool_id, refund);
                    total_refunded = total_refunded.checked_add(refund).unwrap_or(total_refunded);
                }
                env.storage()
                    .persistent()
                    .remove(&DataKey::UserBet(pool_id, bettor.clone()));
                env.storage()
                    .persistent()
                    .remove(&DataKey::UserOutcomeBets(pool_id, bettor.clone()));
            }
        }

        // #1257 — Advance or clear the cursor depending on whether more
        // bettors remain.
        if end < total_bettors {
            env.storage()
                .persistent()
                .set(&DataKey::PoolExpiredRefundCursor(pool_id), &end);
        } else {
            // Sweep complete — remove cursor so callers know the pool is fully
            // refunded.
            env.storage()
                .persistent()
                .remove(&DataKey::PoolExpiredRefundCursor(pool_id));
        }

        emit_refund_expired_pool(&env, pool_id, PoolRefundedEvent { total_refunded });

        Ok(())
    }

    /// Claim winnings from a settled pool.
    ///
    /// # Atomicity note (#200)
    /// Soroban transactions are fully atomic: if any step panics the entire
    /// transaction is rolled back, so treasury state and token balances can
    /// never diverge due to a partial execution. The ordering below is
    /// nevertheless chosen to be defensively correct in isolation:
    ///
    ///   1. All reads and validations (no mutations yet).
    ///   2. Token transfer to the winner — if this fails, no state has changed.
    ///   3. Update the per-pool payout state (#158) so reconciliation holds.
    ///   4. Treasury ledger update — fee credited *once* per pool, plus the
    ///      payout-rounding dust on the final claim.
    ///   5. Remove the bet record — prevents any future duplicate-claim attempt.
    ///   6. Emit events — always last so they reflect final committed state.
    ///
    /// # Payout rounding policy (#158)
    /// Per-claim payout is computed via integer floor division:
    ///
    /// ```text
    /// winnings = floor(user_winning_bet * net_pool_balance / pool_winning_total)
    /// ```
    ///
    /// where `net_pool_balance = total_pool_balance - fee` and
    /// `fee = floor(total_pool_balance * 2 / 100)`. Because every claim rounds
    /// down, the sum of winner payouts can be up to `n_winners - 1` token
    /// units below `net_pool_balance`. That residual ("payout dust") is
    /// **swept to the treasury** on the claim that brings the cumulative
    /// claimed winning stake up to `pool_winning_total` (i.e. the final
    /// winner). The 2 % protocol fee is credited to the treasury only on the
    /// **first** claim. After every winner has claimed:
    ///
    /// ```text
    /// total_pool_balance == fee + payout_dust + sum(payouts)
    /// contract_balance_attributable_to_pool == fee + payout_dust
    ///                                       == treasury_credit_for_pool
    /// ```
    ///
    /// See `web/docs/PAYOUT_ROUNDING.md` for indexer / UI guidance.
    pub fn claim_winnings(env: Env, user: Address, pool_id: u32) -> Result<i128, ContractError> {
        if !Self::is_initialized(&env) {
            panic_with_error!(&env, ContractError::NotInitialized);
        }
        Self::require_claim_auth(&env, &user)?;
        Self::claim_winnings_internal(&env, user, pool_id)
    }

    fn claim_winnings_internal(
        env: &Env,
        user: Address,
        pool_id: u32,
    ) -> Result<i128, ContractError> {
        Self::require_not_paused(env)?;

        // #481 — Multi-asset pools must use claim_multi_asset_winnings.
        if env
            .storage()
            .persistent()
            .get::<_, bool>(&DataKey::PoolIsMultiAsset(pool_id))
            .unwrap_or(false)
        {
            return Err(ContractError::MultiAssetClaimRequired);
        }

        // #1416 — Auto-finalize an expired ResolutionPending pool before
        // proceeding with the claim. If the dispute window has not elapsed,
        // this returns ResolutionNotFinal, blocking the claim.
        Self::try_auto_finalize(env, pool_id)?;

        let pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        let winning_outcome = Self::claim_winning_outcome(&pool)?;

        let user_bet = env
            .storage()
            .persistent()
            .get::<_, UserBet>(&DataKey::UserBet(pool_id, user.clone()))
            .ok_or(ContractError::NoBetFound)?;

        let user_winning_bet =
            Self::claim_user_winning_stake(env, pool_id, user.clone(), &user_bet, winning_outcome)?;

        let totals = Self::read_outcome_totals(env, pool_id, &pool);
        let pool_winning_total = totals
            .get(winning_outcome)
            .ok_or(ContractError::InvalidOutcome)?;
        if pool_winning_total == 0 {
            return Err(ContractError::NoWinningBets);
        }
        let total_pool_balance = Self::sum_totals(&totals)?;
        if total_pool_balance == 0 {
            return Ok(0);
        }

        let fee_bps = Self::pool_effective_fee_bps(env, pool_id);
        let fee = Self::calc_protocol_fee(total_pool_balance, fee_bps)
            .ok_or(ContractError::PoolTotalOverflow)?;
        let net_pool_balance = total_pool_balance
            .checked_sub(fee)
            .ok_or(ContractError::PoolTotalOverflow)?;

        // Use shared payout helper (compute_winnings delegates to calc helpers)
        let winnings = Self::compute_winnings(
            user_winning_bet,
            total_pool_balance,
            pool_winning_total,
            fee_bps,
        )
        .ok_or(ContractError::PoolTotalOverflow)?;

        // #158 — load (or default) the per-pool payout state and figure out
        // (a) whether this is the first claim (so we credit the fee), and
        // (b) whether this is the final claim (so we sweep payout dust).
        // Decide both *before* any mutation so the math is straightforward.
        let mut payout_state: PoolPayoutState = env
            .storage()
            .persistent()
            .get(&DataKey::PoolPayoutState(pool_id))
            .unwrap_or_default();

        let is_first_claim = !payout_state.fee_credited;
        let new_claimed_winning_stake = payout_state
            .claimed_winning_stake
            .checked_add(user_winning_bet)
            .ok_or(ContractError::PoolTotalOverflow)?;
        let new_paid_out = payout_state
            .paid_out
            .checked_add(winnings)
            .ok_or(ContractError::PoolTotalOverflow)?;
        let is_final_claim = new_claimed_winning_stake == pool_winning_total;

        // The dust is the residual of the floor-division payouts. By
        // construction it is non-negative and strictly less than `n_winners`
        // token units. It is swept to the treasury exclusively on the final
        // claim so reconciliation `total_pool_balance == fee + dust + sum(payouts)`
        // holds the moment the last winner withdraws.
        let payout_dust: i128 = if is_final_claim {
            net_pool_balance
                .checked_sub(new_paid_out)
                .filter(|remaining| *remaining >= 0)
                .ok_or(ContractError::PoolTotalOverflow)?
        } else {
            0
        };

        // Step 2: update all state BEFORE the external token transfer
        // (checks-effects-interactions pattern). If the transfer below panics,
        // the transaction reverts — but because state was mutated first the bet
        // record is already gone, preventing any retry that could double-claim.

        // #1274 — Split the settlement fee between the LP reward pool and the
        // treasury according to LpFeeAllocationBps.  Only the fee itself is
        // subject to the split; payout dust is always swept to the treasury
        // because it is a tiny floor-division residual, not a protocol fee.
        //
        // The LP share is only diverted when the pool actually has LP shares;
        // if nobody has deposited liquidity the full fee falls back to the
        // treasury so it is never stranded.
        let lp_fee_share: i128 = if is_first_claim && fee > 0 {
            let alloc_bps: u32 = env
                .storage()
                .persistent()
                .get(&DataKey::LpFeeAllocationBps)
                .unwrap_or(0);
            let total_shares: i128 = env
                .storage()
                .persistent()
                .get(&DataKey::LpTotalShares(pool_id))
                .unwrap_or(0);
            if alloc_bps > 0 && total_shares > 0 {
                // lp_fee_share = floor(fee * alloc_bps / 10_000)
                fee.checked_mul(alloc_bps as i128)
                    .and_then(|v| v.checked_div(10_000))
                    .ok_or(ContractError::PoolTotalOverflow)?
            } else {
                0
            }
        } else {
            0
        };

        // Divert the LP share into the fee-per-share accumulator for this pool,
        // matching the arithmetic used by distribute_lp_rewards.
        if lp_fee_share > 0 {
            let total_shares: i128 = env
                .storage()
                .persistent()
                .get(&DataKey::LpTotalShares(pool_id))
                .unwrap_or(0);
            // total_shares > 0 is guaranteed by the guard above, but re-check
            // to keep the arithmetic sound if state somehow diverged.
            if total_shares > 0 {
                let scaled = lp_fee_share
                    .checked_mul(LP_PRECISION)
                    .ok_or(ContractError::PoolTotalOverflow)?;
                let prior_dust: i128 = env
                    .storage()
                    .persistent()
                    .get(&DataKey::LpRewardDust(pool_id))
                    .unwrap_or(0);
                let total_scaled = scaled
                    .checked_add(prior_dust)
                    .ok_or(ContractError::PoolTotalOverflow)?;
                let fps_delta = total_scaled / total_shares;
                let new_lp_dust = total_scaled % total_shares;
                let current_fps: i128 = env
                    .storage()
                    .persistent()
                    .get(&DataKey::LpFeePerShare(pool_id))
                    .unwrap_or(0);
                let new_fps = current_fps
                    .checked_add(fps_delta)
                    .ok_or(ContractError::PoolTotalOverflow)?;
                let reward_pool: i128 = env
                    .storage()
                    .persistent()
                    .get(&DataKey::LpRewardPool(pool_id))
                    .unwrap_or(0);
                let new_reward_pool = reward_pool
                    .checked_add(lp_fee_share)
                    .ok_or(ContractError::PoolTotalOverflow)?;
                env.storage()
                    .persistent()
                    .set(&DataKey::LpFeePerShare(pool_id), &new_fps);
                env.storage()
                    .persistent()
                    .set(&DataKey::LpRewardPool(pool_id), &new_reward_pool);
                env.storage()
                    .persistent()
                    .set(&DataKey::LpRewardDust(pool_id), &new_lp_dust);
                env.storage().persistent().extend_ttl(
                    &DataKey::LpFeePerShare(pool_id),
                    POOL_BUMP_THRESHOLD,
                    POOL_BUMP_TARGET,
                );
                env.storage().persistent().extend_ttl(
                    &DataKey::LpRewardPool(pool_id),
                    POOL_BUMP_THRESHOLD,
                    POOL_BUMP_TARGET,
                );
                env.storage().persistent().extend_ttl(
                    &DataKey::LpRewardDust(pool_id),
                    POOL_BUMP_THRESHOLD,
                    POOL_BUMP_TARGET,
                );
            }
        }

        // Credit the treasury ledger: (fee - lp_fee_share) on the first claim,
        // plus payout dust on the final claim.
        let treasury_fee_portion = fee
            .checked_sub(lp_fee_share)
            .ok_or(ContractError::TreasuryOverflow)?;
        let treasury_delta_requested = if is_first_claim {
            treasury_fee_portion
                .checked_add(payout_dust)
                .ok_or(ContractError::TreasuryOverflow)?
        } else {
            payout_dust
        };
        // #1706 — clamp cumulative market-level accrual to the configured cap.
        let treasury_delta = clamp_market_fee_credit(env, pool_id, treasury_delta_requested);
        if treasury_delta > 0 {
            let current_treasury: i128 = env
                .storage()
                .persistent()
                .get(&DataKey::Treasury)
                .unwrap_or(0);
            let next_treasury = current_treasury
                .checked_add(treasury_delta)
                .ok_or(ContractError::TreasuryOverflow)?;
            env.storage()
                .persistent()
                .set(&DataKey::Treasury, &next_treasury);

            let main_token_opt: Option<Address> = env.storage().persistent().get(&DataKey::Token);
            if let Some(mt) = main_token_opt {
                let prev_tok: i128 = env
                    .storage()
                    .persistent()
                    .get(&DataKey::TreasuryToken(mt.clone()))
                    .unwrap_or(0);
                let next_tok = prev_tok
                    .checked_add(treasury_delta)
                    .ok_or(ContractError::TreasuryOverflow)?;
                env.storage()
                    .persistent()
                    .set(&DataKey::TreasuryToken(mt), &next_tok);
            }

            // #195 — per-pool attribution must move in lockstep with aggregate Treasury.
            let credit_key = DataKey::PoolTreasuryCredited(pool_id);
            let prev_pool_credit: i128 = env.storage().persistent().get(&credit_key).unwrap_or(0);
            let next_pool_credit = prev_pool_credit
                .checked_add(treasury_delta)
                .ok_or(ContractError::TreasuryOverflow)?;
            env.storage()
                .persistent()
                .set(&credit_key, &next_pool_credit);
            env.storage().persistent().extend_ttl(
                &credit_key,
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
        }

        payout_state.claimed_winning_stake = new_claimed_winning_stake;
        payout_state.paid_out = new_paid_out;
        if is_first_claim {
            payout_state.fee_credited = true;
        }
        let payout_key = DataKey::PoolPayoutState(pool_id);
        env.storage().persistent().set(&payout_key, &payout_state);
        env.storage()
            .persistent()
            .extend_ttl(&payout_key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);

        // Remove the bet record to prevent duplicate claims — must happen
        // before the external transfer so a re-entrant or retried call cannot
        // find the bet record and claim a second time.
        env.storage()
            .persistent()
            .remove(&DataKey::UserBet(pool_id, user.clone()));
        env.storage()
            .persistent()
            .remove(&DataKey::UserOutcomeBets(pool_id, user.clone()));

        // #705 — Reduce user exposure when winnings are claimed.
        Self::reduce_user_exposure(env, &user, pool_id, user_winning_bet);

        // Step 3: transfer tokens to the winner AFTER all state has been committed.
        // If the transfer panics the transaction reverts, but the bet record is
        // already removed so the invariant holds — no double-claim is possible.
        let token_address = env
            .storage()
            .persistent()
            .get::<_, Address>(&DataKey::Token)
            .ok_or(ContractError::NotInitialized)?;
        let token_client = token::Client::new(env, &token_address);
        // #1231 — Surface a shortfall as a typed error before transferring.
        // Check the balance before making the external transfer.
        let available = token_client.balance(&env.current_contract_address());
        if available < winnings {
            return Err(ContractError::BalanceShortfall);
        }
        token_client.transfer(&env.current_contract_address(), &user, &winnings);

        // Step 4: emit events in final committed state.
        let analytics_user = user.clone();
        emit_claim_winnings(
            env,
            pool_id,
            user,
            ClaimEvent {
                amount: winnings,
                fee_amount: fee,
                winning_outcome,
                total_pool_size: total_pool_balance,
            },
        );

        // Step 5: update user analytics.
        let total_key = DataKey::UserTotalClaimed(analytics_user.clone());
        let prev_total: i128 = env.storage().persistent().get(&total_key).unwrap_or(0);
        let next_total = prev_total
            .checked_add(winnings)
            .ok_or(ContractError::PoolTotalOverflow)?;
        env.storage().persistent().set(&total_key, &next_total);

        Self::append_claim_history(
            &env,
            &analytics_user,
            UserClaimEntry {
                pool_id,
                amount: winnings,
                fee,
                timestamp: env.ledger().timestamp(),
                winning_outcome,
                status: UserClaimStatus::Paid,
            },
        );
        env.storage()
            .persistent()
            .extend_ttl(&total_key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);

        Ok(winnings)
    }

    /// Register a delayed winner claim to be executed at or after `claim_at`.
    ///
    /// Records a pending `ScheduledClaim` so a keeper can later settle the
    /// payout on the user's behalf via
    /// [`execute_scheduled_claims`](Self::execute_scheduled_claims). At most one
    /// pending scheduled claim may exist per `(pool_id, user)`. This only
    /// registers intent; eligibility (pool settled, winning side) is enforced at
    /// execution time.
    ///
    /// # Arguments
    /// * `user` – the claimant; must authorize the call.
    /// * `pool_id` – pool to claim from; must exist and contain the user's bet.
    /// * `claim_at` – future timestamp at which the claim becomes executable.
    ///
    /// # Returns
    /// The new scheduled-claim `id`.
    ///
    /// # Errors
    /// * `DurationTooShort` – `claim_at` is not in the future.
    /// * `RateLimitExceeded` – a pending scheduled claim already exists for this
    ///   `(pool_id, user)`.
    /// * `PoolNotFound` – pool does not exist.
    /// * `NoBetFound` – the user has no bet in the pool.
    ///
    /// # Events
    /// Emits a `claim_scheduled` event with the new id and `claim_at`.
    pub fn schedule_claim(
        env: Env,
        user: Address,
        pool_id: u32,
        claim_at: u64,
    ) -> Result<u32, ContractError> {
        user.require_auth();
        let now = env.ledger().timestamp();
        if claim_at <= now {
            return Err(ContractError::DurationTooShort);
        }
        if env
            .storage()
            .persistent()
            .has(&DataKey::ScheduledClaimByUserPool(pool_id, user.clone()))
        {
            return Err(ContractError::RateLimitExceeded);
        }
        env.storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;
        env.storage()
            .persistent()
            .get::<_, UserBet>(&DataKey::UserBet(pool_id, user.clone()))
            .ok_or(ContractError::NoBetFound)?;

        let id = env
            .storage()
            .persistent()
            .get::<_, u32>(&DataKey::ScheduledClaimCounter)
            .unwrap_or(1);
        let entry = ScheduledClaim {
            id,
            pool_id,
            user: user.clone(),
            claim_at,
            status: ScheduledClaimStatus::Pending,
        };
        env.storage()
            .persistent()
            .set(&DataKey::ScheduledClaim(id), &entry);
        env.storage().persistent().set(
            &DataKey::ScheduledClaimByUserPool(pool_id, user.clone()),
            &id,
        );
        env.storage()
            .persistent()
            .set(&DataKey::ScheduledClaimCounter, &(id + 1));
        emit_claim_scheduled(&env, pool_id, user.clone(), id, claim_at);
        // Record a pending history entry so frontends/off-chain bots can
        // distinguish scheduled claims from completed payouts.
        Self::append_claim_history(
            &env,
            &user,
            UserClaimEntry {
                pool_id,
                amount: 0,
                fee: 0,
                timestamp: env.ledger().timestamp(),
                winning_outcome: 0,
                status: UserClaimStatus::Pending,
            },
        );

        Ok(id)
    }

    /// Cancel a pending scheduled claim previously created by `schedule_claim`.
    ///
    /// Only the owning user may cancel, and only while the claim is still
    /// `Pending`. The entry is marked `Cancelled` and its per-user/pool index is
    /// freed so a new claim can be scheduled.
    ///
    /// # Arguments
    /// * `user` – owner of the scheduled claim; must authorize the call.
    /// * `scheduled_claim_id` – id returned by
    ///   [`schedule_claim`](Self::schedule_claim).
    ///
    /// # Errors
    /// * `NoBetFound` – no such scheduled claim, or it is not owned by `user`,
    ///   or it is not in `Pending` status.
    ///
    /// # Events
    /// Emits a `scheduled_claim_cancelled` event.
    pub fn cancel_scheduled_claim(
        env: Env,
        user: Address,
        scheduled_claim_id: u32,
    ) -> Result<(), ContractError> {
        user.require_auth();
        let mut entry: ScheduledClaim = env
            .storage()
            .persistent()
            .get(&DataKey::ScheduledClaim(scheduled_claim_id))
            .ok_or(ContractError::NoBetFound)?;
        if entry.user != user || entry.status != ScheduledClaimStatus::Pending {
            return Err(ContractError::NoBetFound);
        }
        entry.status = ScheduledClaimStatus::Cancelled;
        env.storage()
            .persistent()
            .set(&DataKey::ScheduledClaim(scheduled_claim_id), &entry);
        env.storage()
            .persistent()
            .remove(&DataKey::ScheduledClaimByUserPool(
                entry.pool_id,
                entry.user.clone(),
            ));
        emit_scheduled_claim_cancelled(&env, entry.pool_id, entry.user, scheduled_claim_id);
        Ok(())
    }

    /// Execute all due pending scheduled claims, paying out each winner.
    ///
    /// Permissionless keeper entry point. Scans scheduled claims in id order and,
    /// for every `Pending` entry whose `claim_at` has passed, attempts the winner
    /// payout (same logic as [`claim_winnings`](Self::claim_winnings)). If a claim
    /// succeeds, marks the entry `Executed`, emits `scheduled_claim_executed`, and
    /// adds it to the returned results. If an individual claim cannot execute (e.g.
    /// pool is frozen, unsettled, or already claimed), that claim is skipped and
    /// left pending for future retry so other valid scheduled claims in the batch
    /// continue executing without aborting the transaction. Processing is capped at
    /// `SCHEDULED_CLAIM_EXECUTION_CAP` entries per call so the transaction stays within
    /// resource limits.
    ///
    /// # Returns
    /// A `Vec<ClaimAllEntry>` of the `(pool_id, amount)` payouts performed this
    /// call (possibly empty).
    ///
    /// # Errors
    /// * `ScheduledClaimNotDue` – no claim was executed but at least one pending claim
    ///   exists that is not yet due (signals "nothing to do yet").
    ///
    /// # Events
    /// Emits a `scheduled_claim_executed` event per payout.
    pub fn execute_scheduled_claims(env: Env) -> Result<Vec<ClaimAllEntry>, ContractError> {
        let now = env.ledger().timestamp();
        let next_id = env
            .storage()
            .persistent()
            .get::<_, u32>(&DataKey::ScheduledClaimCounter)
            .unwrap_or(1);
        let mut results = Vec::new(&env);
        let mut saw_not_yet_due = false;
        let mut id = 1u32;
        let mut scanned = 0u32;
        while id < next_id
            && results.len() < SCHEDULED_CLAIM_EXECUTION_CAP
            && scanned < SCHEDULED_CLAIM_SCAN_CAP
        {
            scanned += 1;
            let key = DataKey::ScheduledClaim(id);
            if let Some(mut entry) = env.storage().persistent().get::<_, ScheduledClaim>(&key) {
                if entry.status == ScheduledClaimStatus::Pending {
                    if entry.claim_at <= now {
                        match Self::claim_winnings_internal(&env, entry.user.clone(), entry.pool_id)
                        {
                            Ok(amount) => {
                                entry.status = ScheduledClaimStatus::Executed;
                                env.storage().persistent().set(&key, &entry);
                                env.storage().persistent().remove(
                                    &DataKey::ScheduledClaimByUserPool(
                                        entry.pool_id,
                                        entry.user.clone(),
                                    ),
                                );
                                emit_scheduled_claim_executed(
                                    &env,
                                    entry.pool_id,
                                    entry.user,
                                    id,
                                    amount,
                                );
                                results.push_back(ClaimAllEntry {
                                    pool_id: entry.pool_id,
                                    amount,
                                    error_code: 0,
                                });
                            }
                            Err(e @ (ContractError::PoolTotalOverflow | ContractError::TreasuryOverflow)) => {
                                return Err(e);
                            }
                            Err(_) => {
                                // If this individual claim temporarily fails (e.g. pool is frozen or unsettled),
                                // skip it so subsequent scheduled claims can still execute.
                            }
                        }
                    } else {
                        // Claim exists but its scheduled time has not arrived yet.
                        saw_not_yet_due = true;
                    }
                }
            }
            id += 1;
        }
        // Only surface ScheduledClaimNotDue when there are pending claims that haven't
        // reached their scheduled time yet and nothing was executed. Claims that are due
        // but fail for business reasons (unsettled pool, frozen, etc.) are silently skipped.
        if results.is_empty() && saw_not_yet_due {
            return Err(ContractError::ScheduledClaimNotDue);
        }
        Ok(results)
    }

    /// Return pending scheduled claims with ids in `[start_id, start_id + count)`.
    /// Non-pending (cancelled/executed) entries are skipped. Read-only.
    ///
    /// # Arguments
    /// * `start_id` – first scheduled-claim id to inspect.
    /// * `count` – number of ids to scan; capped at 100 per call.
    ///
    /// # Returns
    /// A `Vec<ScheduledClaim>` of matching pending entries.
    pub fn get_scheduled_claims(env: Env, start_id: u32, count: u32) -> Vec<ScheduledClaim> {
        let mut claims = Vec::new(&env);
        let next_id = env
            .storage()
            .persistent()
            .get::<_, u32>(&DataKey::ScheduledClaimCounter)
            .unwrap_or(1);
        let effective_count = if count > 100 { 100 } else { count };
        for offset in 0..effective_count {
            let id = start_id + offset;
            if id >= next_id {
                break;
            }
            if let Some(entry) = env
                .storage()
                .persistent()
                .get::<_, ScheduledClaim>(&DataKey::ScheduledClaim(id))
            {
                if entry.status == ScheduledClaimStatus::Pending {
                    claims.push_back(entry);
                }
            }
        }
        claims
    }

    /// #194 — Claim winnings from multiple settled pools in a single transaction.
    ///
    /// Delegates each pool to `claim_winnings_internal` so that all safety
    /// invariants, CEI ordering, analytics updates (UserTotalClaimed /
    /// UserClaimHistory), fee/dust accounting, and single-/multi-asset payout
    /// handling are kept in their canonical paths. Pools that are ineligible
    /// (not settled, no winning bet, or already claimed) are recorded as
    /// skipped errors so a partial batch never reverts the whole transaction.
    ///
    /// Returns a vec of `ClaimAllEntry` (pool_id + amount transferred) for every
    /// pool from which tokens were actually sent. An empty vec means nothing was
    /// claimable. The list is capped at 20 pool IDs per call to bound compute costs.
    pub fn claim_all_winnings(env: Env, user: Address, pool_ids: Vec<u32>) -> ClaimBatchResult {
        user.require_auth();
        // #1600 — A batch must not report per-pool "skipped" results while the
        // contract is paused; individual claim errors are swallowed into the
        // result, so the pause check has to run at the batch boundary.
        if Self::is_paused(env.clone()) {
            panic_with_error!(&env, ContractError::ContractPaused);
        }

        let mut results = Vec::new(&env);
        let total = pool_ids.len();
        let truncated = total > MAX_BATCH_OPERATIONS;
        let cap = core::cmp::min(total, MAX_BATCH_OPERATIONS);

        for i in 0..cap {
            let pool_id = match pool_ids.get(i) {
                Some(id) => id,
                None => continue,
            };

            let is_multi_asset = env
                .storage()
                .persistent()
                .get::<_, bool>(&DataKey::PoolIsMultiAsset(pool_id))
                .unwrap_or(false);

            let result = if is_multi_asset {
                Self::claim_multi_asset_winnings(env.clone(), user.clone(), pool_id)
                    .map(|claim| claim.total_normalized)
            } else {
                Self::claim_winnings_internal(&env, user.clone(), pool_id)
            };

            match result {
                Ok(amount) => {
                    results.push_back(ClaimAllEntry {
                        pool_id,
                        amount,
                        error_code: 0,
                    });
                }
                // An arithmetic failure may follow a transfer. Abort the invocation
                // so this batch cannot commit a partially applied claim.
                Err(e @ (ContractError::PoolTotalOverflow | ContractError::TreasuryOverflow)) => {
                    panic_with_error!(&env, e);
                }
                Err(e) => {
                    results.push_back(ClaimAllEntry {
                        pool_id,
                        amount: 0,
                        error_code: e as u32,
                    });
                }
            }
        }

        ClaimBatchResult { results, truncated }
    }

    /// #158 — Return the per-pool payout-tracking state, or `None` if the
    /// pool has not yet had any winners claim. Useful for indexers and UI
    /// previews that want to display pending dust or check whether the
    /// protocol fee has been credited yet.
    pub fn get_pool_payout_state(env: Env, pool_id: u32) -> Option<PoolPayoutState> {
        env.storage()
            .persistent()
            .get(&DataKey::PoolPayoutState(pool_id))
    }

    /// #195 — Return per-pool protocol fee (fixed at settlement) and cumulative
    /// treasury credits from this pool (fee + payout dust), for analytics and audits.
    ///
    /// For multi-asset pools, includes both collected fees (already credited to Treasury)
    /// and pending fees (awaiting collection via collect_multi_asset_fees).
    pub fn get_pool_protocol_revenue(env: Env, pool_id: u32) -> PoolProtocolRevenue {
        let fee_key = DataKey::PoolSettlementProtocolFee(pool_id);
        let credit_key = DataKey::PoolTreasuryCredited(pool_id);
        if env.storage().persistent().has(&fee_key) {
            env.storage()
                .persistent()
                .extend_ttl(&fee_key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);
        }
        if env.storage().persistent().has(&credit_key) {
            env.storage().persistent().extend_ttl(
                &credit_key,
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
        }
        let settlement_protocol_fee: i128 = env.storage().persistent().get(&fee_key).unwrap_or(0);
        let mut treasury_credited: i128 = env.storage().persistent().get(&credit_key).unwrap_or(0);

        // Include pending multi-asset fees (not yet collected).
        if let Some(allowed) = env
            .storage()
            .persistent()
            .get::<_, Vec<Address>>(&DataKey::PoolAllowedTokens(pool_id))
        {
            let mut pending_normalized: i128 = 0;
            for i in 0..allowed.len() {
                let tok = match allowed.get(i) {
                    Some(t) => t,
                    None => break,
                };
                let fee_t: i128 = env
                    .storage()
                    .persistent()
                    .get(&DataKey::PoolTokenFeePending(pool_id, tok.clone()))
                    .unwrap_or(0);
                if fee_t > 0 {
                    let exchange_rate: i128 = env
                        .storage()
                        .persistent()
                        .get(&DataKey::PoolTokenFeePendingRate(pool_id, tok.clone()))
                        .or_else(|| {
                            env.storage()
                                .persistent()
                                .get(&DataKey::TokenExchangeRate(tok))
                        })
                        .unwrap_or(10_000);
                    // #1751 — guard arithmetic overflow in payout/fee normalization.
                    let normalized_fee = fee_t
                        .checked_mul(exchange_rate)
                        .and_then(|v| v.checked_div(10_000))
                        .unwrap_or(0);
                    pending_normalized = pending_normalized.saturating_add(normalized_fee);
                }
            }
            treasury_credited += pending_normalized;
        }

        PoolProtocolRevenue {
            settlement_protocol_fee,
            treasury_credited,
        }
    }

    /// Return the cumulative total winnings claimed by a user across all pools.
    ///
    /// This is incremented on every successful `claim_winnings`,
    /// `claim_all_winnings`, `execute_scheduled_claims`, and
    /// `claim_multi_asset_winnings` call.
    pub fn get_total_user_claims(env: Env, user: Address) -> i128 {
        env.storage()
            .persistent()
            .get::<_, i128>(&DataKey::UserTotalClaimed(user))
            .unwrap_or(0)
    }

    /// Return a paginated slice of a user's claim history.
    ///
    /// Entries are ordered oldest-first (FIFO). The history is capped at the
    /// `MAX_USER_CLAIM_HISTORY` most recent claims per user; older entries are
    /// dropped automatically. This retention limit means users who claim from
    /// more pools than the cap will lose visibility into their oldest claims.
    /// Use pagination to retrieve all available entries.
    ///
    /// # Arguments
    /// * `user`         – the claimant address
    /// * `start_cursor` – absolute sequence offset to start from (for pagination)
    /// * `limit`        – maximum entries to return (capped at 20)
    ///
    /// # Notes
    /// #1414 — `start_cursor` is a stable *absolute* offset into the user's
    /// claim history (0 = the first entry ever recorded), not a raw storage
    /// index. Entries dropped by the retention cap shift every storage index,
    /// so paging by index would skip or repeat entries between calls. The
    /// monotonic `UserClaimHistorySeq` counter lets this method translate the
    /// absolute cursor into the correct storage index, so advancing
    /// `start_cursor` by the number of returned entries never skips a record.
    ///
    /// To retrieve all available history, call this function repeatedly with
    /// `start_cursor` advanced by the size of the previous page until fewer
    /// than `limit` entries are returned.
    pub fn get_user_claim_history(
        env: Env,
        user: Address,
        start_cursor: u32,
        limit: u32,
    ) -> Vec<UserClaimEntry> {
        let history: Vec<UserClaimEntry> = env
            .storage()
            .persistent()
            .get(&DataKey::UserClaimHistory(user.clone()))
            .unwrap_or_else(|| Vec::new(&env));

        let effective_limit = if limit > 20 { 20 } else { limit };
        let mut result = Vec::new(&env);
        let len: u32 = history.len();
        if effective_limit == 0 || len == 0 {
            return result;
        }

        // Translate the absolute cursor into a stable storage index. `seq` is
        // the number of entries ever appended; `len` is how many remain after
        // trimming, so `dropped` entries have been discarded from the front.
        let seq: u64 = env
            .storage()
            .persistent()
            .get(&DataKey::UserClaimHistorySeq(user.clone()))
            .unwrap_or(len as u64);
        let dropped = seq.saturating_sub(len as u64);
        let abs_cursor = core::cmp::max(start_cursor as u64, dropped);
        if abs_cursor >= seq {
            return result;
        }
        let mut start = (abs_cursor - dropped) as u32;
        if start >= len {
            return result;
        }
        let mut end = start + effective_limit;
        if end > len {
            end = len;
        }
        while start < end {
            result.push_back(history.get(start).unwrap());
            start += 1;
        }
        result
    }

    /// #1414 — Append an entry to a user's claim history.
    ///
    /// Trims the retained history to `MAX_USER_CLAIM_HISTORY` entries (dropping
    /// the oldest) and bumps the monotonic `UserClaimHistorySeq` counter that
    /// records how many entries have ever been appended. Keeping this in one
    /// place ensures the retained vector and the counter can never drift apart.
    fn append_claim_history(env: &Env, user: &Address, entry: UserClaimEntry) {
        let history_key = DataKey::UserClaimHistory(user.clone());
        let mut history: Vec<UserClaimEntry> = env
            .storage()
            .persistent()
            .get(&history_key)
            .unwrap_or_else(|| Vec::new(env));
        history.push_back(entry);
        while history.len() > MAX_USER_CLAIM_HISTORY {
            history.remove(0);
        }
        env.storage().persistent().set(&history_key, &history);
        env.storage()
            .persistent()
            .extend_ttl(&history_key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);

        let seq_key = DataKey::UserClaimHistorySeq(user.clone());
        // A user with no counter yet (pre-upgrade data) is assumed to have
        // appended exactly the entries still retained, so existing relative
        // cursors keep working until the next trim.
        let seq: u64 = env
            .storage()
            .persistent()
            .get(&seq_key)
            .unwrap_or(history.len() as u64 - 1);
        env.storage().persistent().set(&seq_key, &(seq + 1));
        env.storage()
            .persistent()
            .extend_ttl(&seq_key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);
    }

    /// Return the current treasury balance (credited fees only).
    ///
    /// Note: This returns only fees that have been collected via claim_winnings
    /// (for single-asset pools) or collect_multi_asset_fees (for multi-asset pools).
    /// Pending multi-asset fees awaiting collection are not included here, but can
    /// be viewed per-pool via get_pool_protocol_revenue.
    pub fn get_treasury_balance(env: Env) -> i128 {
        env.storage()
            .persistent()
            .get(&DataKey::Treasury)
            .unwrap_or(0)
    }

    /// #164 — Return the amount currently withdrawable from the treasury.
    ///
    /// This is the single source of truth for withdrawal eligibility. The
    /// frontend should call this method instead of reimplementing the
    /// validation logic from `withdraw_treasury`. If future versions introduce
    /// reserved balances or per-pool accounting rules, this method will be
    /// updated in lockstep with `withdraw_treasury` so callers remain correct
    /// without any off-chain changes.
    ///
    /// A withdrawal of any amount `a` where `0 < a <= get_withdrawable_treasury()`
    /// is guaranteed to pass the balance check in `withdraw_treasury`.
    pub fn get_withdrawable_treasury(env: Env) -> i128 {
        let main_token: Option<Address> = env.storage().persistent().get(&DataKey::Token);
        if let Some(ref mt) = main_token {
            let main_bal: i128 = env
                .storage()
                .persistent()
                .get(&DataKey::TreasuryToken(mt.clone()))
                .unwrap_or(0);
            let total_treasury: i128 = env
                .storage()
                .persistent()
                .get(&DataKey::Treasury)
                .unwrap_or(0);
            core::cmp::min(main_bal, total_treasury)
        } else {
            env.storage()
                .persistent()
                .get::<_, i128>(&DataKey::Treasury)
                .unwrap_or(0)
        }
    }

    /// Return the current treasury recipient / admin address, or `None` if the
    /// contract has not been initialized. Read-only.
    pub fn get_treasury_recipient(env: Env) -> Option<Address> {
        env.storage().persistent().get(&DataKey::TreasuryRecipient)
    }

    /// Configure a rate limit on treasury withdrawals. Only the treasury
    /// recipient may call this.
    ///
    /// A limit of `max_withdrawal_per_window` tokens may be withdrawn per rolling
    /// `withdrawal_window_secs` window. Pass `0`/`0` to remove the limit. Setting
    /// a new limit resets any in-progress withdrawal window.
    ///
    /// # Arguments
    /// * `caller` – must authorize the call and be the treasury recipient.
    /// * `max_withdrawal_per_window` – cap per window; must be `>= 0`.
    /// * `withdrawal_window_secs` – window length in seconds.
    ///
    /// # Errors
    /// * `Unauthorized` – caller is not the treasury recipient.
    /// * `InvalidRateLimitConfig` – the amount/window pair is inconsistent
    ///   (one is zero while the other is non-zero, or the amount is negative).
    ///
    /// # Events
    /// Emits a `treasury_withdraw_limit_set` event with the new limit and window.
    pub fn set_treasury_withdraw_limit(
        env: Env,
        caller: Address,
        max_withdrawal_per_window: i128,
        withdrawal_window_secs: u64,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;
        if max_withdrawal_per_window < 0
            || (max_withdrawal_per_window == 0 && withdrawal_window_secs > 0)
            || (max_withdrawal_per_window > 0 && withdrawal_window_secs == 0)
        {
            return Err(ContractError::InvalidRateLimitConfig);
        }
        let before_max: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::TreasuryWithdrawalMaxPerWindow)
            .unwrap_or(0);
        let before_window: u64 = env
            .storage()
            .persistent()
            .get(&DataKey::TreasuryWithdrawalWindowSecs)
            .unwrap_or(0);
        env.storage().persistent().set(
            &DataKey::TreasuryWithdrawalMaxPerWindow,
            &max_withdrawal_per_window,
        );
        env.storage().persistent().set(
            &DataKey::TreasuryWithdrawalWindowSecs,
            &withdrawal_window_secs,
        );
        env.storage()
            .persistent()
            .remove(&DataKey::TreasuryWithdrawalState);
        emit_treasury_withdraw_limit_set(&env, max_withdrawal_per_window, withdrawal_window_secs);
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "set_treasury_withdraw_limit"),
            audit_log::AdminActionDetail::SetTreasuryWithdrawLimit(audit_log::AuditSetTreasuryWithdrawLimit {
                before_max,
                before_window_secs: before_window,
                after_max: max_withdrawal_per_window,
                after_window_secs: withdrawal_window_secs,
            }),
        );
        Ok(())
    }

    /// Return the configured treasury withdrawal rate limit. Both fields are 0
    /// when no limit is set. Read-only.
    pub fn get_treasury_withdraw_limit(env: Env) -> TreasuryWithdrawalRateLimitConfig {
        TreasuryWithdrawalRateLimitConfig {
            max_withdrawal_per_window: env
                .storage()
                .persistent()
                .get::<_, i128>(&DataKey::TreasuryWithdrawalMaxPerWindow)
                .unwrap_or(0),
            withdrawal_window_secs: env
                .storage()
                .persistent()
                .get::<_, u64>(&DataKey::TreasuryWithdrawalWindowSecs)
                .unwrap_or(0),
        }
    }

    /// Rotate the treasury recipient address. Only callable by the current treasury recipient.
    /// Emits an event with both old and new addresses for audit trail.
    pub fn rotate_treasury_recipient(
        env: Env,
        caller: Address,
        new_recipient: Address,
    ) -> Result<(), ContractError> {
        caller.require_auth();

        let current_recipient: Address = env
            .storage()
            .persistent()
            .get(&DataKey::TreasuryRecipient)
            .ok_or(ContractError::NotInitialized)?;

        if caller != current_recipient {
            return Err(ContractError::Unauthorized);
        }

        env.storage()
            .persistent()
            .set(&DataKey::TreasuryRecipient, &new_recipient);

        emit_treasury_recipient_rotated(&env, current_recipient.clone(), new_recipient.clone());
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "rotate_treasury_recipient"),
            audit_log::AdminActionDetail::RotateTreasuryRecipient(audit_log::AuditRotateTreasuryRecipient {
                old_recipient: current_recipient,
                new_recipient,
            }),
        );
        Ok(())
    }

    /// Withdraw `amount` tokens from the accrued treasury to the treasury
    /// recipient. Only the treasury recipient may call this.
    ///
    /// Decrements the on-chain treasury ledger and transfers the tokens out,
    /// subject to any configured withdrawal rate limit
    /// (see [`set_treasury_withdraw_limit`](Self::set_treasury_withdraw_limit)).
    ///
    /// # Arguments
    /// * `caller` – must authorize the call and be the treasury recipient.
    /// * `amount` – tokens to withdraw; must be `> 0` and `<=` the current
    ///   treasury balance (see
    ///   [`get_withdrawable_treasury`](Self::get_withdrawable_treasury)).
    ///
    /// # Errors
    /// * `NotInitialized` – contract not initialized.
    /// * `Unauthorized` – caller is not the treasury recipient.
    /// * `InvalidWithdrawalAmount` – `amount <= 0`.
    /// * `InsufficientTreasuryBalance` – `amount` exceeds the treasury balance.
    /// * `RateLimitExceeded` – the withdrawal would breach the configured
    ///   per-window limit.
    ///
    /// # Events
    /// Emits a `treasury_withdrawn` event.
    pub fn withdraw_treasury(env: Env, caller: Address, amount: i128) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;

        let treasury_recipient = caller.clone();

        if amount <= 0 {
            return Err(ContractError::InvalidWithdrawalAmount);
        }

        let token_address = env
            .storage()
            .persistent()
            .get::<_, Address>(&DataKey::Token)
            .ok_or(ContractError::NotInitialized)?;

        let current_treasury: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::Treasury)
            .unwrap_or(0);

        let current_main_treasury: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::TreasuryToken(token_address.clone()))
            .unwrap_or(0);

        if amount > current_treasury || amount > current_main_treasury {
            return Err(ContractError::InsufficientTreasuryBalance);
        }

        Self::record_treasury_withdrawal_rate_limit(&env, amount)?;

        // #1027 — re-read treasury after rate-limit check to close TOCTOU race.
        let current_treasury: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::Treasury)
            .unwrap_or(0);

        let current_main_treasury: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::TreasuryToken(token_address.clone()))
            .unwrap_or(0);

        if amount > current_treasury || amount > current_main_treasury {
            return Err(ContractError::InsufficientTreasuryBalance);
        }

        let token_client = token::Client::new(&env, &token_address);

        // #1402 — snapshot the contract's balance before the transfer so we
        // can verify the exact amount moved. SEP-41 `transfer` panics on
        // failure, but fee-on-transfer or no-op tokens can silently move less
        // than requested, causing the ledger to drift from the real balance.
        let balance_before: i128 = token_client.balance(&env.current_contract_address());

        token_client.transfer(
            &env.current_contract_address(),
            &treasury_recipient,
            &amount,
        );

        let balance_after: i128 = token_client.balance(&env.current_contract_address());
        let actually_moved = balance_before.checked_sub(balance_after).unwrap_or(0);
        if actually_moved != amount {
            return Err(ContractError::TransferBalanceMismatch);
        }

        env.storage()
            .persistent()
            .set(&DataKey::Treasury, &(current_treasury - amount));
        env.storage().persistent().set(
            &DataKey::TreasuryToken(token_address),
            &(current_main_treasury - amount),
        );

        emit_treasury_withdrawn(&env, caller.clone(), treasury_recipient, amount);
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "withdraw_treasury"),
            audit_log::AdminActionDetail::WithdrawTreasury(audit_log::AuditWithdrawTreasury { amount }),
        );
        Ok(())
    }

    /// Set (or replace) the freeze admin address. Only callable by the treasury recipient.
    pub fn set_freeze_admin(
        env: Env,
        caller: Address,
        freeze_admin: Address,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;

        let old_freeze_admin: Option<Address> =
            env.storage().persistent().get(&DataKey::FreezeAdmin);
        env.storage()
            .persistent()
            .set(&DataKey::FreezeAdmin, &freeze_admin);

        emit_freeze_admin_set(&env, old_freeze_admin.clone(), freeze_admin.clone());
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "set_freeze_admin"),
            audit_log::AdminActionDetail::SetFreezeAdmin(audit_log::AuditSetFreezeAdmin {
                old_freeze_admin,
                new_freeze_admin: freeze_admin,
            }),
        );
        Ok(())
    }

    /// #632 — Set (or replace) the contract admin address.
    ///
    /// The admin role is a dedicated privileged account separate from the
    /// treasury recipient and freeze admin. Only the treasury recipient may
    /// assign the admin. The admin address is used by `require_admin` for any
    /// operation that needs a contract-level admin check.
    pub fn set_admin(env: Env, caller: Address, admin: Address) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;

        let old_admin: Option<Address> = env.storage().persistent().get(&DataKey::Admin);
        env.storage().persistent().set(&DataKey::Admin, &admin);

        emit_admin_set(&env, old_admin.clone(), admin.clone());
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "set_admin"),
            audit_log::AdminActionDetail::SetAdmin(audit_log::AuditSetAdmin { old_admin, new_admin: admin }),
        );
        Ok(())
    }

    /// #1400 — Stage a new admin address for a two-step ownership transfer.
    ///
    /// The treasury recipient calls this to propose `new_admin`. The change
    /// does **not** take effect until `new_admin` calls `accept_admin`. This
    /// prevents a mistyped address from permanently locking the contract.
    ///
    /// # Errors
    /// * `Unauthorized` – caller is not the treasury recipient.
    pub fn propose_admin(
        env: Env,
        caller: Address,
        new_admin: Address,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;

        env.storage()
            .persistent()
            .set(&DataKey::PendingAdmin, &new_admin);

        emit_admin_proposed(&env, caller.clone(), new_admin.clone());
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "propose_admin"),
            audit_log::AdminActionDetail::ProposeAdmin(audit_log::AuditProposeAdmin { proposed: new_admin }),
        );
        Ok(())
    }

    /// #1400 — Accept a pending two-step admin transfer.
    ///
    /// Only the address previously staged by `propose_admin` may call this.
    /// On success the pending entry is cleared and the caller becomes the
    /// new admin. Emits `admin_set`.
    ///
    /// # Errors
    /// * `NoPendingAdminTransfer` – no transfer is currently staged.
    /// * `Unauthorized` – caller is not the pending admin.
    pub fn accept_admin(env: Env, caller: Address) -> Result<(), ContractError> {
        caller.require_auth();

        let pending: Address = env
            .storage()
            .persistent()
            .get(&DataKey::PendingAdmin)
            .ok_or(ContractError::NoPendingAdminTransfer)?;

        if pending != caller {
            return Err(ContractError::Unauthorized);
        }

        let old_admin: Option<Address> = env.storage().persistent().get(&DataKey::Admin);
        env.storage().persistent().set(&DataKey::Admin, &caller);
        env.storage().persistent().remove(&DataKey::PendingAdmin);

        emit_admin_set(&env, old_admin.clone(), caller.clone());
        audit_log::append(
            &env,
            caller.clone(),
            Symbol::new(&env, "accept_admin"),
            audit_log::AdminActionDetail::AcceptAdmin(audit_log::AuditAcceptAdmin { old_admin, new_admin: caller }),
        );
        Ok(())
    }

    /// #1400 — Return the pending admin address staged by `propose_admin`, if any.
    pub fn get_pending_admin(env: Env) -> Option<Address> {
        env.storage().persistent().get(&DataKey::PendingAdmin)
    }

    /// #632 — Return the current contract admin address, if one has been set.
    pub fn get_admin(env: Env) -> Option<Address> {
        env.storage().persistent().get(&DataKey::Admin)
    }

    /// Return the current freeze admin address, if one has been set.
    pub fn get_freeze_admin(env: Env) -> Option<Address> {
        env.storage().persistent().get(&DataKey::FreezeAdmin)
    }

    /// Freeze a pool, blocking new bets and claim payouts.
    /// Callable only by the freeze admin.
    pub fn freeze_pool(env: Env, caller: Address, pool_id: u32) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_freeze_admin(&env, &caller)?;

        let mut pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        if pool.status == PoolStatus::Frozen {
            return Err(ContractError::PoolIsFrozen);
        }
        if pool.status == PoolStatus::Disputed {
            return Err(ContractError::PoolIsDisputed);
        }

        let previous_status = pool.status.clone();
        pool.status = PoolStatus::Frozen;
        env.storage()
            .persistent()
            .set(&DataKey::Pool(pool_id), &pool);
        env.storage().persistent().extend_ttl(
            &DataKey::Pool(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        emit_pool_frozen(&env, pool_id, caller.clone());
        emit_market_paused(&env, pool_id, caller.clone(), env.ledger().timestamp());
        emit_market_lifecycle(
            &env,
            pool_id,
            "frozen",
            Some(previous_status),
            pool.status.clone(),
            Some(caller.clone()),
        );
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "freeze_pool"),
            audit_log::AdminActionDetail::FreezePool(audit_log::AuditFreezePool { pool_id }),
        );
        Ok(())
    }

    pub fn get_dispute_window(env: Env) -> u64 {
        env.storage()
            .persistent()
            .get(&DataKey::DisputeWindow)
            .unwrap_or(0)
    }

    /// #1407 — Return the outcome index that was under dispute when the pool
    /// was marked Disputed, or `None` if the pool has never been disputed.
    pub fn get_disputed_outcome(env: Env, pool_id: u32) -> Option<u32> {
        env.storage()
            .persistent()
            .get(&DataKey::PoolDisputedOutcome(pool_id))
    }

    /// #1416 — Return all recorded challenges against a pool's pending
    /// resolution, or an empty vector if none have been recorded.
    pub fn get_pool_challenges(env: Env, pool_id: u32) -> Vec<Challenge> {
        env.storage()
            .persistent()
            .get(&DataKey::PoolChallenges(pool_id))
            .unwrap_or_else(|| Vec::new(&env))
    }

    /// #1416 — Return the resolution deadline (ledger timestamp) after which a
    /// `ResolutionPending` pool can be finalized, or `None` if the pool has not
    /// been settled.
    pub fn get_resolution_deadline(env: Env, pool_id: u32) -> Option<u64> {
        env.storage()
            .persistent()
            .get(&DataKey::PoolResolutionDeadline(pool_id))
    }

    /// #1416 — Configure the contract-wide dispute window in seconds.
    ///
    /// When set to **0** (the default if never configured), pool resolutions
    /// are immediately final — `settle_pool` transitions directly to `Settled`
    /// and winners may claim right away (no dispute window).
    ///
    /// When set to a **positive** value, `settle_pool` transitions to
    /// `ResolutionPending` and the resolution is not final until the window
    /// elapses without a challenge. During the window, authorised parties may
    /// call `dispute_pool` to challenge the resolution. After the window,
    /// `finalize_resolution` (or an auto-finalize on claim) transitions the
    /// pool to `Settled`.
    ///
    /// Only the freeze admin may call this. The value applies to all future
    /// `settle_pool` calls. Emits `dispute_window_set`.
    pub fn set_dispute_window(
        env: Env,
        caller: Address,
        window_secs: u64,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_freeze_admin(&env, &caller)?;
        let before: u64 = env
            .storage()
            .persistent()
            .get(&DataKey::DisputeWindow)
            .unwrap_or(0);
        env.storage()
            .persistent()
            .set(&DataKey::DisputeWindow, &window_secs);
        emit_dispute_window_set(&env, window_secs);
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "set_dispute_window"),
            audit_log::AdminActionDetail::SetDisputeWindow(audit_log::AuditSetDisputeWindow { before, after: window_secs }),
        );
        Ok(())
    }

    /// Mark a settled or resolution-pending pool as disputed, blocking claim
    /// payouts pending review. Callable only by the freeze admin.
    ///
    /// #1416 — When the pool is in `ResolutionPending` status, the dispute is
    /// recorded as a **challenge** against the pending resolution. The
    /// challenger address and timestamp are appended to `PoolChallenges` and a
    /// `resolution_challenged` event is emitted alongside the legacy
    /// `pool_disputed` event.
    pub fn dispute_pool(env: Env, caller: Address, pool_id: u32) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_freeze_admin(&env, &caller)?;

        let mut pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        if pool.status == PoolStatus::Frozen {
            return Err(ContractError::PoolIsFrozen);
        }

        if !matches!(pool.status, PoolStatus::Settled(_) | PoolStatus::ResolutionPending(_)) {
            return Err(ContractError::PoolMustBeSettledToDispute);
        }

        if pool.status == PoolStatus::Disputed {
            return Err(ContractError::PoolIsDisputed);
        }

        let previous_status = pool.status.clone();
        let settlement_time = env
            .storage()
            .persistent()
            .get::<_, u64>(&DataKey::PoolSettlementTime(pool_id))
            .unwrap_or(0);

        if settlement_time > 0 {
            let dispute_window = env
                .storage()
                .persistent()
                .get::<_, u64>(&DataKey::DisputeWindow)
                .unwrap_or(0);

            if env.ledger().timestamp() > settlement_time + dispute_window {
                return Err(ContractError::DisputeWindowExpired);
            }
        }

        env.storage()
            .persistent()
            .set(&DataKey::PoolPreDisputeStatus(pool_id), &pool.status);

        // #1407 — Extract and persist the outcome that is being disputed so the
        // UI, indexers, and resolvers can identify which resolution is under
        // review without having to reconstruct it from the pre-dispute status.
        // #1416 — Now also handles ResolutionPending pools.
        let disputed_outcome: u32 = match pool.status {
            PoolStatus::Settled(o) | PoolStatus::ResolutionPending(o) => o,
            _ => 0,
        };
        env.storage()
            .persistent()
            .set(&DataKey::PoolDisputedOutcome(pool_id), &disputed_outcome);
        env.storage().persistent().extend_ttl(
            &DataKey::PoolDisputedOutcome(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        // #1416 — Record the challenge if this is a ResolutionPending pool.
        let was_resolution_pending = matches!(pool.status, PoolStatus::ResolutionPending(_));
        if was_resolution_pending {
            let timestamp = env.ledger().timestamp();
            let mut challenges: Vec<Challenge> = env
                .storage()
                .persistent()
                .get(&DataKey::PoolChallenges(pool_id))
                .unwrap_or_else(|| Vec::new(&env));
            challenges.push_back(Challenge {
                challenger: caller.clone(),
                timestamp,
                disputed_outcome,
            });
            env.storage()
                .persistent()
                .set(&DataKey::PoolChallenges(pool_id), &challenges);
            env.storage().persistent().extend_ttl(
                &DataKey::PoolChallenges(pool_id),
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
            emit_resolution_challenged(&env, pool_id, caller.clone(), disputed_outcome, timestamp);
        }

        pool.status = PoolStatus::Disputed;
        env.storage()
            .persistent()
            .set(&DataKey::Pool(pool_id), &pool);
        env.storage().persistent().extend_ttl(
            &DataKey::Pool(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        emit_pool_disputed(&env, pool_id, caller.clone(), disputed_outcome);
        emit_market_lifecycle(
            &env,
            pool_id,
            "disputed",
            Some(previous_status),
            pool.status.clone(),
            Some(caller.clone()),
        );
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "dispute_pool"),
            audit_log::AdminActionDetail::DisputePool(audit_log::AuditDisputePool { pool_id }),
        );
        Ok(())
    }

    /// Unfreeze a frozen or disputed pool, restoring it to Open status.
    /// Callable only by the freeze admin.
    pub fn unfreeze_pool(env: Env, caller: Address, pool_id: u32) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_freeze_admin(&env, &caller)?;

        let mut pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        if pool.status != PoolStatus::Frozen && pool.status != PoolStatus::Disputed {
            return Err(ContractError::PoolNotFrozenOrDisputed);
        }
        let previous_status = pool.status.clone();

        if pool.status == PoolStatus::Disputed {
            let pre_status = env
                .storage()
                .persistent()
                .get::<_, PoolStatus>(&DataKey::PoolPreDisputeStatus(pool_id))
                .unwrap_or(PoolStatus::Open);
            pool.status = pre_status;
            env.storage()
                .persistent()
                .remove(&DataKey::PoolPreDisputeStatus(pool_id));
        } else {
            pool.status = PoolStatus::Open;
        }

        // #1309 — Read the cooling deadline before clearing it so the event can
        // report whether this freeze was a cooling lock or a manual freeze.
        let had_cooling_deadline = env
            .storage()
            .persistent()
            .get::<_, u64>(&DataKey::PoolCoolingUntil(pool_id))
            .is_some();

        env.storage()
            .persistent()
            .remove(&DataKey::PoolCoolingUntil(pool_id));
        env.storage()
            .persistent()
            .set(&DataKey::Pool(pool_id), &pool);
        env.storage().persistent().extend_ttl(
            &DataKey::Pool(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        // #1309 — tagged Admin so consumers can distinguish this from a bettor's
        // bet auto-thawing a pool whose cooling period had elapsed.
        emit_pool_unfrozen(
            &env,
            pool_id,
            caller.clone(),
            UnfreezeTrigger::Admin,
            had_cooling_deadline,
        );
        emit_market_lifecycle(
            &env,
            pool_id,
            "unfrozen",
            Some(previous_status),
            pool.status.clone(),
            Some(caller.clone()),
        );
        // #1449 — emit MarketUnpaused domain event for market resumption
        emit_market_unpaused(&env, pool_id, caller.clone(), env.ledger().timestamp());
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "unfreeze_pool"),
            audit_log::AdminActionDetail::UnfreezePool(audit_log::AuditUnfreezePool { pool_id }),
        );
        Ok(())
    }

    /// #1449 — Pause a market, blocking new bets and claim payouts.
    /// Alias for [`freeze_pool`](Self::freeze_pool). Callable only by the freeze admin.
    /// Emits `MarketPaused` (and `pool_frozen`).
    pub fn pause_market(env: Env, caller: Address, market_id: u32) -> Result<(), ContractError> {
        Self::freeze_pool(env, caller, market_id)
    }

    /// #1449 — Unpause a market, restoring it to Open status.
    /// Alias for [`unfreeze_pool`](Self::unfreeze_pool). Callable only by the freeze admin.
    /// Emits `MarketUnpaused` (and `pool_unfrozen`).
    pub fn unpause_market(env: Env, caller: Address, market_id: u32) -> Result<(), ContractError> {
        Self::unfreeze_pool(env, caller, market_id)
    }

    /// Treasury admin override for automatic cooling locks.
    ///
    /// Only lifts a pool's *automatic* large-bet cooling freeze (the one set
    /// alongside a `PoolCoolingUntil` entry). A pool manually frozen via
    /// `freeze_pool` has no `PoolCoolingUntil` entry and must be unfrozen by
    /// the freeze admin through `unfreeze_pool` — this call must not be able
    /// to bypass that by unfreezing it via the treasury-recipient role.
    pub fn override_pool_cooling(
        env: Env,
        caller: Address,
        pool_id: u32,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        // #1620 — Admin flows that mutate market state are blocked while paused.
        Self::require_not_paused(&env)?;
        Self::require_treasury_recipient(&env, &caller)?;

        let mut pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        if env
            .storage()
            .persistent()
            .get::<_, u64>(&DataKey::PoolCoolingUntil(pool_id))
            .is_none()
        {
            return Err(ContractError::PoolCoolingNotActive);
        }

        if pool.status == PoolStatus::Frozen {
            let previous_status = pool.status.clone();
            pool.status = PoolStatus::Open;
            env.storage()
                .persistent()
                .set(&DataKey::Pool(pool_id), &pool);
            env.storage().persistent().extend_ttl(
                &DataKey::Pool(pool_id),
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
            emit_market_lifecycle(
                &env,
                pool_id,
                "cooling_overridden",
                Some(previous_status),
                pool.status.clone(),
                Some(caller.clone()),
            );
        }
        env.storage()
            .persistent()
            .remove(&DataKey::PoolCoolingUntil(pool_id));

        emit_pool_cooling_overridden(&env, pool_id, caller.clone());
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "override_pool_cooling"),
            audit_log::AdminActionDetail::OverridePoolCooling(audit_log::AuditOverridePoolCooling { pool_id }),
        );
        Ok(())
    }

    /// Return pool data and extend its TTL on every read so active pools stay
    /// accessible throughout their lifecycle. (#189)
    /// #1234 — Build a lender budget plan.
    ///
    /// Read-only: derives a capital allocation across eligible pools from the
    /// lender's current exposure. Previously the planner was compiled out of
    /// every non-test build, so this was not callable at all.
    pub fn budget_plan(
        env: Env,
        lender: Address,
        total_budget: i128,
        strategy: AllocationStrategy,
        risk_tolerance: RiskTolerance,
        reserve_pct: u32,
    ) -> Result<BudgetPlan, ContractError> {
        if !Self::is_initialized(&env) {
            panic_with_error!(&env, ContractError::NotInitialized);
        }
        // Read-only helper: no pause gate so read access remains consistent
        // across query endpoints during an incident pause.
        BudgetPlanner::create_plan(
            &env,
            &lender,
            total_budget,
            strategy,
            risk_tolerance,
            reserve_pct,
        )
    }

    /// #1234 — Current portfolio performance for a lender.
    ///
    /// Read-only, like `budget_plan`; kept alongside it so the planner's
    /// metrics are reachable from a real build too.
    pub fn lender_portfolio_metrics(
        env: Env,
        lender: Address,
    ) -> Result<PortfolioMetrics, ContractError> {
        if !Self::is_initialized(&env) {
            panic_with_error!(&env, ContractError::NotInitialized);
        }
        // Read-only helper: no pause gate so read access remains consistent
        // across query endpoints during an incident pause.
        BudgetPlanner::get_portfolio_metrics(&env, &lender)
    }

    /// #1411 — Return `Result<Option<Pool>, ContractError>` so callers can
    /// distinguish "contract not initialized" from "pool does not exist".
    /// Previously used `panic_with_error!` which produced an opaque host trap.
    pub fn get_pool(env: Env, pool_id: u32) -> Result<Option<Pool>, ContractError> {
        if !Self::is_initialized(&env) {
            return Err(ContractError::NotInitialized);
        }
        let pool: Option<Pool> = env.storage().persistent().get(&DataKey::Pool(pool_id));
        if pool.is_some() {
            env.storage().persistent().extend_ttl(
                &DataKey::Pool(pool_id),
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
        }
        Ok(pool)
    }

    /// #679 — Return the immutable metadata (name, description) for a pool.
    /// Named `get_pool_info` to avoid collision with the existing
    /// `get_pool_metadata` (which returns the off-chain metadata URI).
    pub fn get_pool_info(env: Env, pool_id: u32) -> Option<PoolInfo> {
        let pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))?;
        Some(PoolInfo {
            name: pool.title,
            description: pool.description,
        })
    }

    /// #680 — Return the leaderboard for a pool, ordered by total bet descending.
    ///
    /// Supports cursor-based pagination: pass `cursor` as the last seen user address
    /// (or `None` to start from the top). `limit` is capped at 50 entries per call.
    ///
    /// Each entry includes the user address, total bet amount, and whether winnings
    /// have been claimed (for settled pools).
    ///
    /// #1176 — A `cursor` that is not present in the entry list is rejected with
    /// `ContractError::InvalidLeaderboardCursor` instead of falling back to page 1,
    /// which would otherwise hand the caller duplicated rows under a new page number.
    pub fn get_leaderboard(
        env: Env,
        pool_id: u32,
        limit: u32,
        cursor: Option<Address>,
    ) -> Result<Vec<PoolLeaderboardEntry>, ContractError> {
        let effective_limit = if limit > 50 { 50 } else { limit };
        let mut all_entries = Vec::new(&env);

        let bettors: Vec<Address> = env
            .storage()
            .persistent()
            .get(&DataKey::PoolBettors(pool_id))
            .unwrap_or_else(|| Vec::new(&env));

        // Collect all bet entries with total_bet amounts
        for i in 0..bettors.len() {
            let user = bettors.get(i).unwrap();

            if let Some(bet) = env
                .storage()
                .persistent()
                .get::<_, UserBet>(&DataKey::UserBet(pool_id, user.clone()))
            {
                all_entries.push_back(PoolLeaderboardEntry {
                    user,
                    total_bet: bet.total_bet,
                    winnings_claimed: false,
                });
            }
        }

        // Sort by total_bet descending using a more efficient selection sort.
        // For small to medium lists this is acceptable; for very large lists consider
        // maintaining a sorted index at bet-time or using heap-based top-K selection.
        let n = all_entries.len();
        for i in 0..n {
            let mut max_idx = i;
            for j in (i + 1)..n {
                let entry_max = all_entries.get(max_idx).unwrap();
                let entry_j = all_entries.get(j).unwrap();

                let should_swap = if entry_j.total_bet > entry_max.total_bet {
                    true
                } else if entry_j.total_bet == entry_max.total_bet {
                    entry_j.user < entry_max.user
                } else {
                    false
                };

                if should_swap {
                    max_idx = j;
                }
            }

            if max_idx != i {
                let entry_i = all_entries.get(i).unwrap();
                let entry_max = all_entries.get(max_idx).unwrap();
                all_entries.set(i, entry_max);
                all_entries.set(max_idx, entry_i);
            }
        }

        // Determine start index after cursor (if specified).
        let mut start_index: u32 = 0;
        if let Some(ref cursor_addr) = cursor {
            let mut cursor_found = false;
            for i in 0..all_entries.len() {
                if all_entries.get(i).unwrap().user == *cursor_addr {
                    start_index = i + 1;
                    cursor_found = true;
                    break;
                }
            }
            // #1176 — Never silently restart from page 1 for an unknown cursor:
            // surface the mistake to the caller so it can re-read the first page.
            if !cursor_found {
                return Err(ContractError::InvalidLeaderboardCursor);
            }
        }

        // Slice up to effective_limit entries and fetch claim status only for returned entries
        let mut limited = Vec::new(&env);
        let end_index = core::cmp::min(start_index + effective_limit, all_entries.len());
        for i in start_index..end_index {
            let mut entry = all_entries.get(i).unwrap();
            entry.winnings_claimed = matches!(
                Self::get_claim_status(env.clone(), pool_id, entry.user.clone()),
                ClaimStatus::AlreadyClaimed
            );
            limited.push_back(entry);
        }
        Ok(limited)
    }

    /// #635 — Return the template ID used to create this pool, if any.
    ///
    /// Returns `Some(template_id)` when the pool was created via
    /// `create_pool_from_template`, or `None` for pools created directly.
    /// This provides an on-chain way for frontends to determine template
    /// association without off-chain indexing.
    pub fn get_pool_template_id(env: Env, pool_id: u32) -> Option<u32> {
        let pool: Option<Pool> = env.storage().persistent().get(&DataKey::Pool(pool_id));
        pool?.template_id
    }

    /// Return the per-pool bet limits (min/max) used by `place_bet`.
    ///
    /// When min/max were never explicitly set by the admin, returns defaults.
    pub fn get_pool_bet_limits(env: Env, pool_id: u32) -> Option<PoolBetLimits> {
        let pool_exists: Option<Pool> = env.storage().persistent().get(&DataKey::Pool(pool_id));
        pool_exists.as_ref()?;

        let min_bet: i128 = env
            .storage()
            .persistent()
            .get::<_, i128>(&DataKey::PoolMinBet(pool_id))
            .unwrap_or(DEFAULT_MIN_BET_STROOPS);
        let max_bet: i128 = env
            .storage()
            .persistent()
            .get::<_, i128>(&DataKey::PoolMaxBet(pool_id))
            .unwrap_or(DEFAULT_MAX_BET_STROOPS);

        // Keep bet limit entries alive while the pool is being queried.
        // Note: legacy pools may not have explicit entries set yet, so guard
        // against missing keys.
        if env
            .storage()
            .persistent()
            .has(&DataKey::PoolMinBet(pool_id))
        {
            env.storage().persistent().extend_ttl(
                &DataKey::PoolMinBet(pool_id),
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
        }
        if env
            .storage()
            .persistent()
            .has(&DataKey::PoolMaxBet(pool_id))
        {
            env.storage().persistent().extend_ttl(
                &DataKey::PoolMaxBet(pool_id),
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
        }

        Some(PoolBetLimits { min_bet, max_bet })
    }

    /// Return the next pool ID to be assigned (i.e. one past the highest
    /// existing pool ID). Since IDs start at 1, this also equals
    /// `number_of_pools + 1`. Read-only.
    pub fn get_pool_count(env: Env) -> u32 {
        if !Self::is_initialized(&env) {
            panic_with_error!(&env, ContractError::NotInitialized);
        }
        env.storage()
            .persistent()
            .get(&DataKey::PoolCounter)
            .unwrap_or(0)
    }

    /// Get a batch of pools for pagination-friendly listing.
    /// Returns pools in deterministic ascending pool-ID order from `start_id`
    /// up to `count` pools (or fewer if some don't exist).
    pub fn get_pools_batch(env: Env, start_id: u32, count: u32) -> Vec<Option<Pool>> {
        let mut pools = Vec::new(&env);
        let pool_count = Self::get_pool_count(env.clone());

        // Early return if start_id is beyond the pool count to prevent overflow
        if start_id > pool_count {
            return pools;
        }

        let effective_count = if count > 100 { 100 } else { count };

        for i in 0..effective_count {
            let pool_id = start_id + i;
            if pool_id > pool_count {
                break;
            }
            let pool = env.storage().persistent().get(&DataKey::Pool(pool_id));
            pools.push_back(pool);
        }

        pools
    }

    /// #411 — Return a paginated slice of pools in insertion order.
    ///
    /// Callable by anyone (no auth required). Pools are returned in deterministic
    /// ascending pool-ID order (which matches insertion order since IDs are sequential).
    /// `start` is the 1-based pool ID to begin from; `limit` is capped at 20
    /// to bound ledger reads. Returns an empty vec when `start > pool_count`.
    pub fn list_pools(env: Env, start: u32, limit: u32) -> Vec<Pool> {
        let effective_limit = if limit > 20 { 20 } else { limit };
        let pool_count = Self::get_pool_count(env.clone());

        if start > pool_count || effective_limit == 0 {
            return Vec::new(&env);
        }

        let end = (start + effective_limit).min(pool_count + 1);
        let mut result = Vec::new(&env);
        for pool_id in start..end {
            if let Some(pool) = env
                .storage()
                .persistent()
                .get::<_, Pool>(&DataKey::Pool(pool_id))
            {
                env.storage().persistent().extend_ttl(
                    &DataKey::Pool(pool_id),
                    POOL_BUMP_THRESHOLD,
                    POOL_BUMP_TARGET,
                );
                result.push_back(pool);
            }
        }
        result
    }

    /// Return every outcome of a pool with its index, label, and current staked
    /// total. Returns an empty vector if the pool does not exist. Read-only.
    pub fn get_pool_outcomes(env: Env, pool_id: u32) -> Vec<PoolOutcome> {
        let mut result = Vec::new(&env);
        if let Some(pool) = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
        {
            let outcomes = Self::read_outcomes(&env, pool_id, &pool);
            let totals = Self::read_outcome_totals(&env, pool_id, &pool);
            for i in 0..outcomes.len() {
                result.push_back(PoolOutcome {
                    index: i,
                    label: outcomes.get(i).unwrap(),
                    total: totals.get(i).unwrap_or(0),
                });
            }
        }
        result
    }

    /// Return the off-chain metadata URI associated with a pool, or `None` if
    /// none is set. Read-only.
    pub fn get_pool_metadata(env: Env, pool_id: u32) -> Option<String> {
        env.storage()
            .persistent()
            .get(&DataKey::PoolMetadata(pool_id))
    }

    /// Set or clear a pool's off-chain metadata URI. Only the pool creator may
    /// call this.
    ///
    /// Passing `Some(uri)` stores/overwrites the metadata; passing `None`
    /// removes it.
    ///
    /// # Arguments
    /// * `creator` – must authorize the call and be the pool creator.
    /// * `pool_id` – the pool to update.
    /// * `metadata_uri` – `Some(uri)` to set (must use `https://`, `ipfs://`, or
    ///   `ar://` and be within length limits), or `None` to clear.
    ///
    /// # Errors
    /// * `PoolNotFound` – pool does not exist.
    /// * `Unauthorized` – caller is not the pool creator.
    /// * `InvalidOutcome` / `DescriptionTooLong` – the URI fails validation.
    ///
    /// # Events
    /// Emits `pool_metadata_set` when a URI is stored, or `pool_metadata_cleared`
    /// when it is removed.
    pub fn set_pool_metadata(
        env: Env,
        creator: Address,
        pool_id: u32,
        metadata_uri: Option<String>,
    ) -> Result<(), ContractError> {
        creator.require_auth();
        let pool: Pool = env
            .storage()
            .persistent()
            .get(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;
        if creator != pool.creator {
            return Err(ContractError::Unauthorized);
        }
        Self::validate_metadata_uri(&metadata_uri)?;
        match metadata_uri {
            Some(uri) => {
                env.storage()
                    .persistent()
                    .set(&DataKey::PoolMetadata(pool_id), &uri);
                emit_pool_metadata_set(&env, pool_id, uri);
            }
            None => {
                env.storage()
                    .persistent()
                    .remove(&DataKey::PoolMetadata(pool_id));
                emit_pool_metadata_cleared(&env, pool_id, creator);
            }
        }
        Ok(())
    }

    /// #721 — Read the extended metadata for a pool. Returns `None` when no
    /// extended metadata has been stored for the given pool.
    pub fn get_pool_ext_metadata(env: Env, pool_id: u32) -> Option<PoolExtendedMetadata> {
        env.storage()
            .persistent()
            .get(&DataKey::PoolExtMetadata(pool_id))
    }

    /// #721 — Write extended metadata for a pool. Only the pool creator may
    /// call this function. The record is immutable once the first bet has been
    /// placed on any outcome (per `read_outcome_totals`).
    pub fn set_pool_ext_metadata(
        env: Env,
        creator: Address,
        pool_id: u32,
        metadata: PoolExtendedMetadata,
    ) -> Result<(), ContractError> {
        creator.require_auth();
        let pool: Pool = env
            .storage()
            .persistent()
            .get(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;
        if creator != pool.creator {
            return Err(ContractError::Unauthorized);
        }
        // Lock metadata once any bet has been placed on any outcome. The
        // legacy total_a/total_b mirrors only cover outcomes 0 and 1, so read
        // the authoritative per-outcome totals instead.
        let totals = Self::read_outcome_totals(&env, pool_id, &pool);
        if totals.iter().any(|t| t > 0) {
            return Err(ContractError::PoolAlreadySettled);
        }
        if let Some(ref rc) = metadata.resolution_criteria {
            if rc.len() > MAX_RESOLUTION_CRITERIA_LENGTH {
                return Err(ContractError::DescriptionTooLong);
            }
        }
        if let Some(ref links) = metadata.external_links {
            if links.len() > MAX_EXTERNAL_LINKS_LENGTH {
                return Err(ContractError::DescriptionTooLong);
            }
            // #1745 — Bound every metadata pointer individually, not just the
            // concatenated blob. The field is documented as at most five
            // pipe-separated URLs of at most 500 bytes each; without this
            // per-entry check a caller could store fewer, oversized pointers
            // (or empty ones) that downstream consumers parsing the field entry
            // by entry would read past their documented bounds.
            let raw_len = links.len() as usize;
            let mut raw = vec![0u8; raw_len];
            links.copy_into_slice(&mut raw);
            if raw_len == 0 {
                return Err(ContractError::DescriptionTooLong);
            }
            let mut pointers: u32 = 1;
            let mut current_len: u32 = 0;
            for byte in raw.iter() {
                if *byte == b'|' {
                    if current_len == 0 {
                        return Err(ContractError::DescriptionTooLong);
                    }
                    pointers = pointers
                        .checked_add(1)
                        .ok_or(ContractError::DescriptionTooLong)?;
                    if pointers > MAX_EXTERNAL_LINK_POINTERS {
                        return Err(ContractError::DescriptionTooLong);
                    }
                    current_len = 0;
                } else {
                    current_len = current_len
                        .checked_add(1)
                        .ok_or(ContractError::DescriptionTooLong)?;
                    if current_len > MAX_METADATA_POINTER_LENGTH {
                        return Err(ContractError::DescriptionTooLong);
                    }
                }
            }
            if current_len == 0 {
                return Err(ContractError::DescriptionTooLong);
            }
        }
        if let Some(ref img) = metadata.cover_image {
            if img.len() > MAX_COVER_IMAGE_URL_LENGTH {
                return Err(ContractError::DescriptionTooLong);
            }
        }
        env.storage()
            .persistent()
            .set(&DataKey::PoolExtMetadata(pool_id), &metadata);
        env.storage().persistent().extend_ttl(
            &DataKey::PoolExtMetadata(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        emit_pool_ext_metadata_set(&env, pool_id, creator);
        Ok(())
    }

    pub fn set_pool_category(
        env: Env,
        caller: Address,
        pool_id: u32,
        category: PoolCategory,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        let pool: Pool = env
            .storage()
            .persistent()
            .get(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;
        let admin: Option<Address> = env.storage().persistent().get(&DataKey::Admin);
        if caller != pool.creator && Some(&caller) != admin.as_ref() {
            return Err(ContractError::Unauthorized);
        }
        env.storage()
            .persistent()
            .set(&DataKey::PoolCategory(pool_id), &category);
        Ok(())
    }

    pub fn get_pool_category(env: Env, pool_id: u32) -> Option<PoolCategory> {
        env.storage()
            .persistent()
            .get(&DataKey::PoolCategory(pool_id))
    }

    pub fn set_pool_tags(
        env: Env,
        caller: Address,
        pool_id: u32,
        tags: Vec<String>,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        let pool: Pool = env
            .storage()
            .persistent()
            .get(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;
        let admin: Option<Address> = env.storage().persistent().get(&DataKey::Admin);
        if caller != pool.creator && Some(&caller) != admin.as_ref() {
            return Err(ContractError::Unauthorized);
        }
        if tags.len() > 10 {
            return Err(ContractError::DescriptionTooLong);
        }
        for i in 0..tags.len() {
            if tags.get(i).unwrap().len() > 32 {
                return Err(ContractError::DescriptionTooLong);
            }
        }
        env.storage()
            .persistent()
            .set(&DataKey::PoolTags(pool_id), &tags);
        Ok(())
    }

    pub fn get_pool_tags(env: Env, pool_id: u32) -> Vec<String> {
        env.storage()
            .persistent()
            .get(&DataKey::PoolTags(pool_id))
            .unwrap_or_else(|| Vec::new(&env))
    }

    pub fn create_pool_template(
        env: Env,
        caller: Address,
        title: String,
        description: String,
        outcomes: Vec<String>,
        duration: u64,
        metadata_uri: Option<String>,
        is_public: bool,
    ) -> Result<u32, ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;
        if title.len() > MAX_TITLE_LENGTH {
            return Err(ContractError::TitleTooLong);
        }
        Self::validate_non_empty_string(
            &title,
            ContractError::TitleEmpty,
            ContractError::StringWhitespaceOnly,
        )?;
        if description.len() > MAX_DESCRIPTION_LENGTH {
            return Err(ContractError::DescriptionTooLong);
        }
        Self::validate_non_empty_string(
            &description,
            ContractError::DescriptionEmpty,
            ContractError::StringWhitespaceOnly,
        )?;
        Self::validate_outcomes(&env, &outcomes)?;
        Self::validate_metadata_uri(&metadata_uri)?;
        if duration < MIN_POOL_DURATION_SECS {
            return Err(ContractError::DurationTooShort);
        }
        if duration == 0 || duration > MAX_POOL_DURATION_SECS {
            return Err(ContractError::DurationTooLong);
        }

        let template_id = env
            .storage()
            .persistent()
            .get::<_, u32>(&DataKey::PoolTemplateCounter)
            .unwrap_or(1);
        let template = PoolTemplate {
            id: template_id,
            title,
            description,
            outcomes,
            duration,
            metadata_uri,
            is_public,
        };
        env.storage()
            .persistent()
            .set(&DataKey::PoolTemplate(template_id), &template);
        env.storage()
            .persistent()
            .set(&DataKey::PoolTemplateCounter, &(template_id + 1));
        emit_pool_template_created(&env, template_id, template.title);
        Ok(template_id)
    }

    /// Overwrite an existing pool template with new field values. Only the
    /// treasury recipient (admin) may call this.
    ///
    /// The template's `id` is preserved regardless of the `id` field on the
    /// passed `template`. All fields are re-validated as on creation.
    ///
    /// # Arguments
    /// * `caller` – must authorize the call and be the treasury recipient.
    /// * `template_id` – id of the template to update; must already exist.
    /// * `template` – new template contents (its `id` field is ignored).
    ///
    /// # Errors
    /// * `Unauthorized` – caller is not the treasury recipient.
    /// * `PoolNotFound` – no template with `template_id` exists.
    /// * The field-validation errors of
    ///   [`create_pool_template`](Self::create_pool_template).
    ///
    /// # Events
    /// Emits a `pool_template_updated` event.
    pub fn update_pool_template(
        env: Env,
        caller: Address,
        template_id: u32,
        template: PoolTemplate,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;
        if !env
            .storage()
            .persistent()
            .has(&DataKey::PoolTemplate(template_id))
        {
            return Err(ContractError::PoolNotFound);
        }
        if template.title.len() > MAX_TITLE_LENGTH {
            return Err(ContractError::TitleTooLong);
        }
        Self::validate_non_empty_string(
            &template.title,
            ContractError::TitleEmpty,
            ContractError::StringWhitespaceOnly,
        )?;
        if template.description.len() > MAX_DESCRIPTION_LENGTH {
            return Err(ContractError::DescriptionTooLong);
        }
        Self::validate_non_empty_string(
            &template.description,
            ContractError::DescriptionEmpty,
            ContractError::StringWhitespaceOnly,
        )?;
        Self::validate_outcomes(&env, &template.outcomes)?;
        Self::validate_metadata_uri(&template.metadata_uri)?;
        if template.duration < MIN_POOL_DURATION_SECS {
            return Err(ContractError::DurationTooShort);
        }
        if template.duration == 0 || template.duration > MAX_POOL_DURATION_SECS {
            return Err(ContractError::DurationTooLong);
        }
        let saved = PoolTemplate {
            id: template_id,
            title: template.title,
            description: template.description,
            outcomes: template.outcomes,
            duration: template.duration,
            metadata_uri: template.metadata_uri,
            is_public: template.is_public,
        };
        env.storage()
            .persistent()
            .set(&DataKey::PoolTemplate(template_id), &saved);
        emit_pool_template_updated(&env, template_id, saved.title);
        Ok(())
    }

    /// Delete a pool template. Only the treasury recipient (admin) may call this.
    ///
    /// Templates referenced by existing pools cannot be deleted and return
    /// `ContractError::TemplateInUse`.
    ///
    /// # Arguments
    /// * `caller` – must authorize the call and be the treasury recipient.
    /// * `template_id` – id of the template to remove; must exist.
    ///
    /// # Errors
    /// * `Unauthorized` – caller is not the treasury recipient.
    /// * `PoolNotFound` – no template with `template_id` exists.
    /// * `TemplateInUse` – template is currently referenced by one or more pools.
    ///
    /// # Events
    /// Emits a `pool_template_deleted` event.
    pub fn delete_pool_template(
        env: Env,
        caller: Address,
        template_id: u32,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;
        if !env
            .storage()
            .persistent()
            .has(&DataKey::PoolTemplate(template_id))
        {
            return Err(ContractError::PoolNotFound);
        }
        let usage_count: u32 = env
            .storage()
            .persistent()
            .get::<_, u32>(&DataKey::TemplateUsageCount(template_id))
            .unwrap_or(0);
        if usage_count > 0 {
            return Err(ContractError::TemplateInUse);
        }
        env.storage()
            .persistent()
            .remove(&DataKey::PoolTemplate(template_id));
        emit_pool_template_deleted(&env, template_id);
        Ok(())
    }

    /// Return all stored pool templates (up to 50). Callable by anyone.
    /// Read-only.
    pub fn get_templates(env: Env) -> Vec<PoolTemplate> {
        let mut templates = Vec::new(&env);
        let next_id = env
            .storage()
            .persistent()
            .get::<_, u32>(&DataKey::PoolTemplateCounter)
            .unwrap_or(1);
        let mut id = 1u32;
        while id < next_id && templates.len() < 50 {
            if let Some(template) = env
                .storage()
                .persistent()
                .get::<_, PoolTemplate>(&DataKey::PoolTemplate(id))
            {
                templates.push_back(template);
            }
            id += 1;
        }
        templates
    }

    /// Return public pool templates (up to 50). Callable by anyone.
    /// Read-only.
    pub fn get_public_templates(env: Env) -> Vec<PoolTemplate> {
        let next_id = env
            .storage()
            .persistent()
            .get::<_, u32>(&DataKey::PoolTemplateCounter)
            .unwrap_or(1);
        let mut public_templates = Vec::new(&env);
        let mut id = 1u32;
        while id < next_id && public_templates.len() < 50 {
            if let Some(t) = env
                .storage()
                .persistent()
                .get::<_, PoolTemplate>(&DataKey::PoolTemplate(id))
            {
                if t.is_public {
                    public_templates.push_back(t);
                }
            }
            id += 1;
        }
        public_templates
    }

    /// Create an open pool from a stored template, applying optional overrides.
    ///
    /// Each field of `overrides` that is `Some` replaces the corresponding
    /// template value; `None` fields fall back to the template. The resulting
    /// pool is created exactly as by [`create_pool`](Self::create_pool)
    /// (immediate open, fee charged, validation applied, `create_pool` event
    /// emitted).
    ///
    /// # Arguments
    /// * `creator` – pool creator; must authorize the call and pay any creation fee.
    /// * `template_id` – id of the template to instantiate; must exist.
    /// * `overrides` – per-field overrides; any `Some` field replaces the template's.
    ///
    /// # Returns
    /// The newly assigned `pool_id`.
    ///
    /// # Errors
    /// * `PoolNotFound` – no template with `template_id` exists.
    /// * The field-validation errors of [`create_pool`](Self::create_pool).
    ///
    /// # Events
    /// Emits both a `create_pool` event and a `pool_created_from_template` event
    /// linking the template and the new pool.
    pub fn create_pool_from_template(
        env: Env,
        creator: Address,
        template_id: u32,
        amount: i128,
        overrides: PoolTemplateOverrides,
    ) -> Result<u32, ContractError> {
        creator.require_auth();
        let template: PoolTemplate = env
            .storage()
            .persistent()
            .get(&DataKey::PoolTemplate(template_id))
            .ok_or(ContractError::PoolNotFound)?;
        let title = overrides.title.unwrap_or(template.title);
        let description = overrides.description.unwrap_or(template.description);
        let outcomes = overrides.outcomes.unwrap_or(template.outcomes);
        let duration = overrides.duration.unwrap_or(template.duration);
        let metadata_uri = overrides.metadata_uri.or(template.metadata_uri);
        Self::validate_outcomes(&env, &outcomes)?;
        Self::collect_creator_deposit(&env, &creator, amount)?;
        let pool_id = Self::create_pool_internal(
            &env,
            creator,
            title,
            description,
            outcomes,
            duration,
            metadata_uri,
            env.ledger().timestamp(),
            PoolStatus::Open,
            DEFAULT_TWAP_PERIOD_SECS,
            Some(template_id),
            None,
        )?;

        let usage_key = DataKey::TemplateUsageCount(template_id);
        let usage_count: u32 = env.storage().persistent().get(&usage_key).unwrap_or(0);
        let new_usage = usage_count
            .checked_add(1)
            .ok_or(ContractError::PoolTotalOverflow)?;
        env.storage().persistent().set(&usage_key, &new_usage);
        env.storage()
            .persistent()
            .extend_ttl(&usage_key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);

        emit_pool_created_from_template(&env, template_id, pool_id);
        Ok(pool_id)
    }

    /// #172 — Scan a bounded range of pools and return all positions the user
    /// holds within that range.
    ///
    /// The scan checks pools `[start_id, start_id + count)` and returns a
    /// `UserPoolPosition` entry for each pool where the user has an active bet
    /// record. Claimed positions are not included because the bet record is
    /// removed after a successful claim.
    ///
    /// The result is capped at 100 pools per call to bound compute costs.
    /// Callers should paginate with successive `start_id` values to walk the
    /// full pool space.
    ///
    /// # Arguments
    /// * `user`     – the address whose positions are queried
    /// * `start_id` – first pool ID to scan (inclusive)
    /// * `count`    – number of pool IDs to scan; capped at 100
    ///
    /// # Returns
    /// A `Vec<UserPoolPosition>` containing one entry per pool where `user` has
    /// an unclaimed position. The entries appear in ascending `pool_id` order.
    /// An empty vec means the user has no open positions in the scanned range.
    pub fn get_user_pools(
        env: Env,
        user: Address,
        start_id: u32,
        count: u32,
    ) -> Vec<UserPoolPosition> {
        let mut result = Vec::new(&env);
        let pool_count = Self::get_pool_count(env.clone());

        // Early return if start_id is beyond the pool count to prevent overflow
        if start_id > pool_count {
            return result;
        }

        let effective_count = if count > 100 { 100 } else { count };

        for i in 0..effective_count {
            let pool_id = start_id + i;
            if pool_id > pool_count {
                break;
            }
            let key = DataKey::UserBet(pool_id, user.clone());
            if let Some(bet) = env.storage().persistent().get::<_, UserBet>(&key) {
                // #1053 — Only extend TTL if remaining lifetime is below threshold.
                // This avoids metered write amplification from dashboard polling; reads
                // now trigger writes only when the entry is approaching expiration.
                env.storage()
                    .persistent()
                    .extend_ttl(&key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);
                result.push_back(UserPoolPosition {
                    pool_id,
                    amount_a: bet.amount_a,
                    amount_b: bet.amount_b,
                    total_bet: bet.total_bet,
                });
            }
        }

        result
    }

    fn is_initialized(env: &Env) -> bool {
        env.storage().persistent().has(&DataKey::Token)
    }

    fn get_pool_counter(env: &Env) -> u32 {
        env.storage()
            .persistent()
            .get(&DataKey::PoolCounter)
            .unwrap_or(0)
    }

    fn require_not_paused(env: &Env) -> Result<(), ContractError> {
        if env
            .storage()
            .persistent()
            .get::<_, bool>(&DataKey::Paused)
            .unwrap_or(false)
        {
            return Err(ContractError::ContractPaused);
        }
        Ok(())
    }

    fn require_freeze_admin(env: &Env, caller: &Address) -> Result<(), ContractError> {
        let freeze_admin: Address = env
            .storage()
            .persistent()
            .get(&DataKey::FreezeAdmin)
            .ok_or(ContractError::FreezeAdminNotSet)?;
        if caller != &freeze_admin {
            return Err(ContractError::Unauthorized);
        }
        Ok(())
    }

    #[allow(dead_code)]
    fn require_admin(env: &Env, caller: &Address) -> Result<(), ContractError> {
        let admin: Address = env
            .storage()
            .persistent()
            .get(&DataKey::Admin)
            .ok_or(ContractError::NotInitialized)?;
        if caller != &admin {
            return Err(ContractError::Unauthorized);
        }
        Ok(())
    }

    fn require_treasury_recipient(env: &Env, caller: &Address) -> Result<(), ContractError> {
        let treasury_recipient: Address = env
            .storage()
            .persistent()
            .get(&DataKey::TreasuryRecipient)
            .ok_or(ContractError::NotInitialized)?;
        if caller != &treasury_recipient {
            return Err(ContractError::Unauthorized);
        }
        Ok(())
    }

    fn require_admin_or_treasury_recipient(
        env: &Env,
        caller: &Address,
    ) -> Result<(), ContractError> {
        let treasury = env
            .storage()
            .persistent()
            .get::<_, Address>(&DataKey::TreasuryRecipient);
        let admin = env
            .storage()
            .persistent()
            .get::<_, Address>(&DataKey::Admin);
        if treasury.is_none() && admin.is_none() {
            return Err(ContractError::NotInitialized);
        }
        let is_treasury = treasury.map(|addr| &addr == caller).unwrap_or(false);
        let is_admin = admin.map(|addr| &addr == caller).unwrap_or(false);
        if !is_treasury && !is_admin {
            return Err(ContractError::Unauthorized);
        }
        Ok(())
    }

    fn record_treasury_withdrawal_rate_limit(env: &Env, amount: i128) -> Result<(), ContractError> {
        let max_per_window: i128 = env
            .storage()
            .persistent()
            .get::<_, i128>(&DataKey::TreasuryWithdrawalMaxPerWindow)
            .unwrap_or(0);
        let window_secs: u64 = env
            .storage()
            .persistent()
            .get::<_, u64>(&DataKey::TreasuryWithdrawalWindowSecs)
            .unwrap_or(0);
        if max_per_window == 0 || window_secs == 0 {
            return Ok(());
        }

        let now = env.ledger().timestamp();
        let mut state = env
            .storage()
            .persistent()
            .get::<_, TreasuryWithdrawalRateLimitState>(&DataKey::TreasuryWithdrawalState)
            .unwrap_or(TreasuryWithdrawalRateLimitState {
                window_start: now,
                used: 0,
            });
        if now.saturating_sub(state.window_start) >= window_secs {
            state.window_start = now;
            state.used = 0;
        }
        let next_used = state
            .used
            .checked_add(amount)
            .ok_or(ContractError::RateLimitExceeded)?;
        if next_used > max_per_window {
            return Err(ContractError::RateLimitExceeded);
        }
        state.used = next_used;
        env.storage()
            .persistent()
            .set(&DataKey::TreasuryWithdrawalState, &state);
        Ok(())
    }

    /// #350 — Pause or unpause the contract. Only an authorized admin or treasury recipient may call this.
    /// While paused, sensitive operations (place_bet, settle_pool, settle_pools, settle_mirror_from_source,
    /// claim_winnings, claim_refund, void_pool) are blocked. #1620 — Admin flows that mutate market
    /// state (assign_settler, override_pool_cooling, distribute_lp_rewards, create_pool_mirror,
    /// cancel_pool_mirror) are blocked too. Treasury withdrawals, config setters and key rotation
    /// remain operational.
    ///
    /// Emits `contract_paused` or `contract_unpaused` with `event_version()` in the
    /// topic tuple so indexers can filter by version like every other event.
    pub fn set_paused(env: Env, caller: Address, paused: bool) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_admin_or_treasury_recipient(&env, &caller)?;
        env.storage().persistent().set(&DataKey::Paused, &paused);

        if paused {
            emit_contract_paused(&env, caller.clone());
        } else {
            emit_contract_unpaused(&env, caller.clone());
        }
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "set_paused"),
            audit_log::AdminActionDetail::SetPaused(audit_log::AuditSetPaused { paused }),
        );
        Ok(())
    }

    /// #456 — Pause the contract. Convenience wrapper around [`set_paused`](Self::set_paused).
    /// Only an authorized admin or treasury recipient may call this.
    /// Emits `contract_paused` and `PoolPaused` events.
    pub fn pause_contract(env: Env, caller: Address) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_admin_or_treasury_recipient(&env, &caller)?;
        env.storage().persistent().set(&DataKey::Paused, &true);
        emit_contract_paused(&env, caller.clone());
        emit_pool_paused(&env, caller.clone());
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "pause_contract"),
            audit_log::AdminActionDetail::SetPaused(audit_log::AuditSetPaused { paused: true }),
        );
        Ok(())
    }

    /// #456 — Unpause the contract. Convenience wrapper around [`set_paused`](Self::set_paused).
    /// Only an authorized admin or treasury recipient may call this.
    /// Emits `contract_unpaused` and `PoolUnpaused` events.
    pub fn unpause_contract(env: Env, caller: Address) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_admin_or_treasury_recipient(&env, &caller)?;
        env.storage().persistent().set(&DataKey::Paused, &false);
        emit_contract_unpaused(&env, caller.clone());
        emit_pool_unpaused(&env, caller.clone());
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "unpause_contract"),
            audit_log::AdminActionDetail::SetPaused(audit_log::AuditSetPaused { paused: false }),
        );
        Ok(())
    }

    /// Return whether the contract is currently paused.
    pub fn is_paused(env: Env) -> bool {
        env.storage()
            .persistent()
            .get::<_, bool>(&DataKey::Paused)
            .unwrap_or(false)
    }

    /// Return the user's bet record and extend its TTL on every read. (#189)
    pub fn get_user_bet(env: Env, pool_id: u32, user: Address) -> Option<UserBet> {
        if !Self::is_initialized(&env) {
            panic_with_error!(&env, ContractError::NotInitialized);
        }
        let key = DataKey::UserBet(pool_id, user);
        let bet: Option<UserBet> = env.storage().persistent().get(&key);
        if bet.is_some() {
            env.storage()
                .persistent()
                .extend_ttl(&key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);
        }
        bet
    }

    /// Return the claim status for `user` in `pool_id`.
    ///
    /// | Pool state  | Bet record present?        | Result            |
    /// |-------------|----------------------------|-------------------|
    /// | Any         | No                         | NeverBet or AlreadyClaimed* |
    /// | Open        | Yes                        | NotEligible (not yet settleable) |
    /// | Settled(w)  | Yes, bet on winning side   | Claimable         |
    /// | Settled(w)  | Yes, bet on losing side    | NotEligible       |
    /// | Voided      | Yes                        | RefundClaimable   |
    /// | Cancelled   | Yes                        | RefundClaimable   |
    /// | Any         | No (was removed by claim)  | AlreadyClaimed**  |
    ///
    /// */**  Once a claim is made the bet record is deleted, so the method
    /// returns `AlreadyClaimed` when the pool is settled/voided but no record
    /// exists — distinguishing it from `NeverBet` (pool still open/cancelled).
    pub fn get_claim_status(env: Env, pool_id: u32, user: Address) -> ClaimStatus {
        let pool = match env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
        {
            Some(p) => p,
            None => return ClaimStatus::NeverBet,
        };

        let bet: Option<UserBet> = env
            .storage()
            .persistent()
            .get(&DataKey::UserBet(pool_id, user.clone()));

        match pool.status {
            PoolStatus::Cancelled => match bet {
                Some(_) => ClaimStatus::RefundClaimable,
                None => ClaimStatus::AlreadyClaimed,
            },
            PoolStatus::Voided => match bet {
                Some(_) => ClaimStatus::RefundClaimable,
                None => ClaimStatus::AlreadyClaimed,
            },
            PoolStatus::Settled(winning_outcome) | PoolStatus::ResolutionPending(winning_outcome) => {
                match bet {
                    None => ClaimStatus::AlreadyClaimed,
                    Some(b) => {
                        let outcome_bets = Self::read_user_outcome_bets(&env, pool_id, user, &b);
                        let winning_stake = outcome_bets.get(winning_outcome).unwrap_or(0);
                        if winning_stake > 0 {
                            ClaimStatus::Claimable
                        } else {
                            ClaimStatus::NotEligible
                        }
                    }
                }
            }
            _ => match bet {
                Some(_) => ClaimStatus::NotEligible,
                None => ClaimStatus::NeverBet,
            },
        }
    }

    /// #1056 — Batched portfolio query: returns one `UserPoolSnapshot` per pool
    /// where the user has an active bet position, an LP stake, or both.
    ///
    /// Replaces the N-call fan-out (`get_lp_position` + `get_pending_lp_rewards`
    /// + `get_claim_status` + `get_pool_info` per pool) used by the dashboard
    /// with a single contract call, cutting per-pool read costs and RPC
    /// round-trips. Pools with neither a bet nor an LP stake are skipped, so
    /// the returned `Vec` may contain fewer entries than `count`.
    ///
    /// # Arguments
    /// - `user`     – the account whose positions are being queried
    /// - `start_id` – first pool ID to inspect (inclusive)
    /// - `count`    – maximum number of pool IDs to scan (capped at 50)
    pub fn get_user_portfolio(
        env: Env,
        user: Address,
        start_id: u32,
        count: u32,
    ) -> Vec<UserPoolSnapshot> {
        let mut result = Vec::new(&env);
        let pool_count = Self::get_pool_count(env.clone());

        if start_id > pool_count {
            return result;
        }

        // Cap at 50 to bound read-budget consumption.
        let effective_count = if count > 50 { 50 } else { count };

        for i in 0..effective_count {
            let pool_id = start_id + i;
            if pool_id > pool_count {
                break;
            }

            let bet_key = DataKey::UserBet(pool_id, user.clone());
            let maybe_bet: Option<UserBet> = env.storage().persistent().get::<_, UserBet>(&bet_key);

            let lp_position: LpPosition = env
                .storage()
                .persistent()
                .get(&DataKey::LpPosition(pool_id, user.clone()))
                .unwrap_or(LpPosition {
                    shares: 0,
                    reward_debt: 0,
                    unpaid_reward_debt: 0,
                });

            // Skip pools where the user has neither a bet nor an LP stake.
            if maybe_bet.is_none() && lp_position.shares == 0 {
                continue;
            }

            let (amount_a, amount_b, total_bet) = match &maybe_bet {
                Some(b) => (b.amount_a, b.amount_b, b.total_bet),
                None => (0, 0, 0),
            };

            // Pending LP rewards (mirrors get_pending_lp_rewards logic).
            // #1258 — propagate arithmetic errors via rewards_unavailable so
            // the UI can distinguish "zero rewards" from "computation failed".
            let (pending_rewards, rewards_unavailable) = if lp_position.shares > 0 {
                let fee_per_share: i128 = env
                    .storage()
                    .persistent()
                    .get(&DataKey::LpFeePerShare(pool_id))
                    .unwrap_or(0);
                match Self::pending_lp_rewards(&env, pool_id, &user, &lp_position, fee_per_share) {
                    Ok((raw, _, _)) => {
                        if raw < 0 {
                            (0, false)
                        } else {
                            (raw, false)
                        }
                    }
                    Err(_) => (0, true),
                }
            } else {
                (0, false)
            };

            // Claim status (mirrors get_claim_status logic).
            let claim_status = Self::get_claim_status(env.clone(), pool_id, user.clone());

            result.push_back(UserPoolSnapshot {
                pool_id,
                amount_a,
                amount_b,
                total_bet,
                lp_shares: lp_position.shares,
                pending_rewards,
                rewards_unavailable,
                claim_status,
            });
        }

        result
    }

    /// #159 — Read-only payout preview for a user in a given pool.
    ///
    /// Returns a `ClaimPreview` that the frontend can use to display the
    /// claimable amount or explain why nothing is claimable, without
    /// reimplementing payout logic off-chain.
    ///
    /// The `Claimable(amount)` value is computed with the same formula used by
    /// `claim_winnings`, so the preview is always exact for settled pools.
    ///
    /// | Pool status          | Bet record          | Result              |
    /// |----------------------|---------------------|---------------------|
    /// | Open / Frozen /      | any                 | Unclaimable         |
    /// | Disputed             |                     |                     |
    /// | Cancelled            | absent / claimed    | NeverBet            |
    /// | Cancelled            | present             | Claimable(total_bet)|
    /// | Voided               | absent / claimed    | NeverBet            |
    /// | Voided               | present             | Claimable(total_bet)|
    /// | Settled(w)           | absent / claimed    | NeverBet            |
    /// | Settled(w)           | losing side only    | NotEligible         |
    /// | Settled(w)           | winning side > 0    | Claimable(amount)   |
    pub fn preview_claimable_amount(env: Env, pool_id: u32, user: Address) -> ClaimPreview {
        let pool = match env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
        {
            Some(p) => p,
            None => return ClaimPreview::Unclaimable,
        };

        let winning_outcome = match pool.status {
            PoolStatus::Settled(outcome) | PoolStatus::ResolutionPending(outcome) => outcome,
            PoolStatus::Voided | PoolStatus::Cancelled => {
                // For voided/cancelled pools, return the user's total bet as refund
                let bet: UserBet = match env
                    .storage()
                    .persistent()
                    .get(&DataKey::UserBet(pool_id, user))
                {
                    Some(b) => b,
                    None => return ClaimPreview::NeverBet,
                };
                return ClaimPreview::Claimable(bet.total_bet);
            }
            _ => return ClaimPreview::Unclaimable,
        };

        let bet: UserBet = match env
            .storage()
            .persistent()
            .get(&DataKey::UserBet(pool_id, user.clone()))
        {
            Some(b) => b,
            None => return ClaimPreview::NeverBet,
        };

        let outcome_bets = Self::read_user_outcome_bets(&env, pool_id, user, &bet);
        let user_winning_bet = outcome_bets.get(winning_outcome).unwrap_or(0);

        if user_winning_bet == 0 {
            return ClaimPreview::NotEligible;
        }

        let totals = Self::read_outcome_totals(&env, pool_id, &pool);
        // #1259 — guard against an out-of-range winning_outcome stored in the
        // pool's settled status.  settle_mirror_from_source already rejects
        // this, but preview_claimable_amount must not panic on it.
        let pool_winning_total = match totals.get(winning_outcome) {
            Some(t) => t,
            None => return ClaimPreview::Unclaimable,
        };
        if pool_winning_total == 0 {
            return ClaimPreview::Unclaimable;
        }
        let total_pool_balance = match Self::sum_totals(&totals) {
            Ok(total) => total,
            // #1260 — overflow is NOT the same as "unclaimable": the user holds
            // a winning bet and claim_winnings would propagate this as an error.
            // Return ArithmeticError so the UI knows to show "unavailable" rather
            // than "nothing to claim".
            Err(_) => return ClaimPreview::ArithmeticError,
        };
        if total_pool_balance == 0 {
            // Pool balance should never reach zero for a settled pool with a
            // winning position, but if it does the payout is genuinely zero.
            return ClaimPreview::Unclaimable;
        }
        let fee_bps = Self::pool_effective_fee_bps(&env, pool_id);

        // #1030 — use shared payout calculation
        match Self::compute_winnings(
            user_winning_bet,
            total_pool_balance,
            pool_winning_total,
            fee_bps,
        ) {
            Some(amount) => ClaimPreview::Claimable(amount),
            None => ClaimPreview::Unclaimable,
        }
    }

    /// Return the number of unique participants who have placed at least one
    /// bet in the pool, or 0 if the pool does not exist. Read-only.
    pub fn get_participant_count(env: Env, pool_id: u32) -> u32 {
        env.storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .map(|p| p.participant_count)
            .unwrap_or(0)
    }

    /// Return the cumulative betting volume for a single pool.
    ///
    /// This is the lifetime sum of every `place_bet` amount on the pool and is
    /// not reduced by settlement or claims. Returns 0 for unknown pools.
    pub fn get_pool_volume(env: Env, pool_id: u32) -> i128 {
        env.storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .map(|p| p.cumulative_volume)
            .unwrap_or(0)
    }

    /// Return the contract-wide cumulative betting volume across all pools.
    ///
    /// Incremented by every `place_bet` and never decremented, providing an
    /// on-chain total-volume figure for frontends without an off-chain indexer.
    pub fn get_total_contract_volume(env: Env) -> i128 {
        env.storage()
            .persistent()
            .get::<_, i128>(&DataKey::TotalContractVolume)
            .unwrap_or(0)
    }

    /// Return the contract-wide cumulative betting volume across all pools.
    ///
    /// Public alias for `get_total_contract_volume` so frontends that call
    /// `get_total_volume` have a stable entry point. Both functions read the
    /// same `DataKey::TotalContractVolume` accumulator, which is incremented
    /// by every `place_bet` and never decremented.
    pub fn get_total_volume(env: Env) -> i128 {
        env.storage()
            .persistent()
            .get::<_, i128>(&DataKey::TotalContractVolume)
            .unwrap_or(0)
    }

    // ── #420 Referral tracking ────────────────────────────────────────────────

    /// Set the referral fee in basis points. 0 disables referrals.
    /// Only callable by the treasury recipient. Max 1000 bps (10%).
    pub fn set_referral_bps(env: Env, caller: Address, bps: u32) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;
        if bps > PROTOCOL_FEE_MAX_BPS {
            return Err(ContractError::FeeOutOfBounds);
        }
        let old_bps: u32 = env
            .storage()
            .persistent()
            .get(&DataKey::ReferralBps)
            .unwrap_or(0);
        env.storage().persistent().set(&DataKey::ReferralBps, &bps);
        emit_referral_bps_set(&env, caller.clone(), old_bps, bps);
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "set_referral_bps"),
            audit_log::AdminActionDetail::SetReferralBps(audit_log::AuditSetReferralBps { before: old_bps, after: bps }),
        );
        Ok(())
    }

    /// Return the current referral fee in basis points (0 = disabled).
    pub fn get_referral_bps(env: Env) -> u32 {
        env.storage()
            .persistent()
            .get::<_, u32>(&DataKey::ReferralBps)
            .unwrap_or(0)
    }

    /// Place a bet with an optional referrer. When referral_bps > 0 and a
    /// referrer is provided, `referral_bps` of the bet amount is credited to
    /// the referrer's claimable balance. Self-referral is rejected.
    pub fn place_bet_with_referral(
        env: Env,
        user: Address,
        pool_id: u32,
        outcome: u32,
        amount: i128,
        referrer: Address,
    ) -> Result<(), ContractError> {
        if user == referrer {
            return Err(ContractError::SelfReferral);
        }

        // Security: disallow the contract itself being used as a referrer.
        if referrer == env.current_contract_address() {
            return Err(ContractError::InvalidReferrer);
        }

        let bps = Self::get_referral_bps(env.clone());

        // Delegate to place_bet (which handles all pool/bet validation).
        Self::place_bet(
            env.clone(),
            user,
            pool_id,
            outcome,
            amount,
            Some(referrer.clone()),
        )?;

        // Credit referral reward if bps > 0.
        if bps > 0 {
            let reward = amount
                .checked_mul(bps as i128)
                .ok_or(ContractError::TreasuryOverflow)?
                / 10_000;
            if reward > 0 {
                let key = DataKey::ReferralBalance(referrer.clone());
                let current: i128 = env.storage().persistent().get(&key).unwrap_or(0);
                let next = current
                    .checked_add(reward)
                    .ok_or(ContractError::TreasuryOverflow)?;
                env.storage().persistent().set(&key, &next);
                env.storage()
                    .persistent()
                    .extend_ttl(&key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);

                // #1271 — Track the aggregate outstanding referral liability so
                // rescue_tokens can exclude it from rescueable balance.
                let pending_key = DataKey::TotalPendingReferralRewards;
                let pending: i128 = env
                    .storage()
                    .persistent()
                    .get::<_, i128>(&pending_key)
                    .unwrap_or(0);
                let next_pending = pending
                    .checked_add(reward)
                    .ok_or(ContractError::TreasuryOverflow)?;
                env.storage().persistent().set(&pending_key, &next_pending);

                let total: i128 = env
                    .storage()
                    .persistent()
                    .get::<_, i128>(&DataKey::TotalReferralVolume)
                    .unwrap_or(0)
                    .checked_add(amount)
                    .ok_or(ContractError::TreasuryOverflow)?;
                env.storage()
                    .persistent()
                    .set(&DataKey::TotalReferralVolume, &total);
            }
        }
        Ok(())
    }

    /// Claim all accumulated referral rewards for the caller.
    /// Transfers the balance from the contract to the referrer and resets it.
    pub fn claim_referral_rewards(env: Env, referrer: Address) -> Result<i128, ContractError> {
        referrer.require_auth();
        let key = DataKey::ReferralBalance(referrer.clone());
        let balance: i128 = env.storage().persistent().get(&key).unwrap_or(0);
        if balance == 0 {
            return Err(ContractError::NoReferralRewards);
        }

        let token_address = env
            .storage()
            .persistent()
            .get::<_, Address>(&DataKey::Token)
            .ok_or(ContractError::NotInitialized)?;
        let token_client = token::Client::new(&env, &token_address);
        token_client.transfer(&env.current_contract_address(), &referrer, &balance);

        // #1271 — Reduce the aggregate pending liability to match the payout.
        let pending_key = DataKey::TotalPendingReferralRewards;
        let pending: i128 = env
            .storage()
            .persistent()
            .get::<_, i128>(&pending_key)
            .unwrap_or(0);
        env.storage()
            .persistent()
            .set(&pending_key, &pending.saturating_sub(balance));

        env.storage().persistent().remove(&key);

        emit_referral_reward_claimed(
            &env,
            ReferralRewardClaimedEvent {
                referrer,
                amount: balance,
            },
        );
        Ok(balance)
    }

    /// Return the pending referral reward balance for `referrer`.
    pub fn get_referrer_balance(env: Env, referrer: Address) -> i128 {
        env.storage()
            .persistent()
            .get::<_, i128>(&DataKey::ReferralBalance(referrer))
            .unwrap_or(0)
    }

    /// Return the contract-wide cumulative volume of referred bets.
    pub fn get_total_referral_volume(env: Env) -> i128 {
        env.storage()
            .persistent()
            .get::<_, i128>(&DataKey::TotalReferralVolume)
            .unwrap_or(0)
    }

    // ── #396 Webhook management ───────────────────────────────────────────────

    /// Register (or update) an off-chain webhook subscription.
    ///
    /// Only callable by the treasury recipient. The `url` must start with
    /// `https://` and be at most 512 bytes long. A maximum of 10 webhooks may
    /// be registered per contract. If a webhook with the same URL already
    /// exists its event-type list is replaced in-place (does not count toward
    /// the cap). Emits a `webhook_registered` event on success.
    pub fn register_webhook(
        env: Env,
        caller: Address,
        url: String,
        event_types: Vec<WebhookEventType>,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;

        if event_types.len() > MAX_WEBHOOK_EVENT_TYPES {
            return Err(ContractError::TooManyWebhookEventTypes);
        }
        for i in 0..event_types.len() {
            let event_type = event_types
                .get(i)
                .ok_or(ContractError::DuplicateWebhookEventType)?;
            for j in 0..i {
                if event_types.get(j) == Some(event_type.clone()) {
                    return Err(ContractError::DuplicateWebhookEventType);
                }
            }
        }

        // URL must be HTTPS and within the length cap.
        if url.len() > MAX_WEBHOOK_URL_LENGTH || !Self::string_starts_with(&url, b"https://") {
            return Err(ContractError::InvalidWebhookUrl);
        }

        // #1050 — Validate URL has a host after the scheme.
        // A valid HTTPS URL must have at least "https://a" (10+ bytes) and contain
        // a character after "https://" that is not a colon or slash.
        if url.len() < 10 {
            return Err(ContractError::InvalidWebhookUrl);
        }
        let url_len = url.len() as usize;
        let mut url_bytes = vec![0u8; url_len];
        url.copy_into_slice(&mut url_bytes);
        let after_scheme = &url_bytes[8..]; // skip "https://"
        if after_scheme.is_empty() || after_scheme[0] == b':' || after_scheme[0] == b'/' {
            return Err(ContractError::InvalidWebhookUrl);
        }
        // Ensure the URL contains valid ASCII/UTF-8 hostname characters after scheme.
        // Reject control characters and non-printable bytes.
        for &byte in after_scheme.iter().take(after_scheme.len().min(64)) {
            if !(0x20..=0x7E).contains(&byte) {
                return Err(ContractError::InvalidWebhookUrl);
            }
        }

        let mut webhooks: Vec<Webhook> = env
            .storage()
            .persistent()
            .get(&DataKey::Webhooks)
            .unwrap_or_else(|| Vec::new(&env));

        // Check for an existing entry with the same URL; replace it in-place.
        let mut replaced = false;
        let mut i = 0u32;
        while i < webhooks.len() {
            let existing = webhooks.get(i).unwrap();
            if existing.url == url {
                webhooks.set(
                    i,
                    Webhook {
                        url: url.clone(),
                        event_types: event_types.clone(),
                    },
                );
                replaced = true;
                break;
            }
            i += 1;
        }

        // No existing entry — enforce the 10-webhook cap before inserting.
        if !replaced {
            if webhooks.len() >= MAX_WEBHOOKS {
                return Err(ContractError::WebhookLimitReached);
            }
            webhooks.push_back(Webhook {
                url: url.clone(),
                event_types: event_types.clone(),
            });
        }

        env.storage()
            .persistent()
            .set(&DataKey::Webhooks, &webhooks);
        env.storage().persistent().extend_ttl(
            &DataKey::Webhooks,
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        emit_webhook_registered(&env, url, event_types.len());
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "register_webhook"),
            audit_log::AdminActionDetail::RegisterWebhook(audit_log::AuditRegisterWebhook {
                url_redacted: audit_log::redacted(&env),
            }),
        );
        Ok(())
    }

    /// Remove a previously registered webhook by its URL.
    ///
    /// Only callable by the treasury recipient. Returns `WebhookNotFound` when
    /// no entry matches. Emits a `webhook_unregistered` event on success.
    pub fn unregister_webhook(env: Env, caller: Address, url: String) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;

        let mut webhooks: Vec<Webhook> = env
            .storage()
            .persistent()
            .get(&DataKey::Webhooks)
            .unwrap_or_else(|| Vec::new(&env));

        let mut found_index: Option<u32> = None;
        let mut i = 0u32;
        while i < webhooks.len() {
            if webhooks.get(i).unwrap().url == url {
                found_index = Some(i);
                break;
            }
            i += 1;
        }

        let idx = found_index.ok_or(ContractError::WebhookNotFound)?;
        webhooks.remove(idx);

        if webhooks.is_empty() {
            env.storage().persistent().remove(&DataKey::Webhooks);
        } else {
            env.storage()
                .persistent()
                .set(&DataKey::Webhooks, &webhooks);
            env.storage().persistent().extend_ttl(
                &DataKey::Webhooks,
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
        }

        emit_webhook_unregistered(&env, url);
        Ok(())
    }

    /// Return all currently registered webhooks.
    ///
    /// Returns an empty `Vec` when no webhooks have been registered.
    pub fn get_webhooks(env: Env) -> Vec<Webhook> {
        env.storage()
            .persistent()
            .get(&DataKey::Webhooks)
            .unwrap_or_else(|| Vec::new(&env))
    }

    // ── #481 Multi-Asset Pool Functions ──────────────────────────────────────

    /// Set the exchange rate for a token relative to the base token.
    ///
    /// Rate convention: `rate_bps` represents how many base-token units equal
    /// one unit of `token`, scaled by 10_000.
    /// Example: `rate_bps = 5_000` → 1 alt-token = 0.5 base tokens.
    ///
    /// Only callable by the treasury recipient. Must be set before `token` can
    /// appear in any multi-asset pool's allowed-token list.
    pub fn set_token_exchange_rate(
        env: Env,
        caller: Address,
        token: Address,
        rate_bps: i128,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;

        if rate_bps <= 0 {
            return Err(ContractError::FeeOutOfBounds);
        }

        // #1051 — Clamp rate_bps to a sane range (1_000 to 1_000_000) to prevent
        // accidental or malicious extreme rate changes that would break multi-asset
        // bet normalization and payouts.
        const MIN_RATE_BPS: i128 = 1_000; // 0.1x (10%)
        const MAX_RATE_BPS: i128 = 1_000_000; // 100x (10,000%)
        if !(MIN_RATE_BPS..=MAX_RATE_BPS).contains(&rate_bps) {
            return Err(ContractError::FeeOutOfBounds);
        }

        let old_rate: Option<i128> = env
            .storage()
            .persistent()
            .get(&DataKey::TokenExchangeRate(token.clone()));
        env.storage()
            .persistent()
            .set(&DataKey::TokenExchangeRate(token.clone()), &rate_bps);

        emit_token_rate_set(&env, token, old_rate, rate_bps);
        Ok(())
    }

    /// Return the exchange rate (in bps) for `token`, or `None` if not set.
    pub fn get_token_exchange_rate(env: Env, token: Address) -> Option<i128> {
        env.storage()
            .persistent()
            .get(&DataKey::TokenExchangeRate(token))
    }

    /// Create a multi-asset prediction pool that accepts bets in any of the
    /// specified token addresses.
    ///
    /// All tokens in `allowed_tokens` must already have an exchange rate set via
    /// `set_token_exchange_rate`. The list must be non-empty and contain no
    /// duplicate addresses. Pool creation fees apply as normal.
    pub fn create_multi_asset_pool(
        env: Env,
        creator: Address,
        title: String,
        description: String,
        outcomes: Vec<String>,
        duration: u64,
        allowed_tokens: Vec<Address>,
        metadata_uri: Option<String>,
        amount: i128,
        deposit_deadline: Option<u64>,
    ) -> Result<u32, ContractError> {
        creator.require_auth();

        if allowed_tokens.is_empty() {
            return Err(ContractError::UnsupportedToken);
        }
        if allowed_tokens.len() > MAX_ALLOWED_TOKENS {
            return Err(ContractError::TooManyAllowedTokens);
        }

        // Dedup check and exchange-rate presence check.
        let mut seen: Vec<Address> = Vec::new(&env);
        for i in 0..allowed_tokens.len() {
            let tok = allowed_tokens.get(i).ok_or(ContractError::PoolNotFound)?;
            for j in 0..seen.len() {
                if seen.get(j).ok_or(ContractError::PoolNotFound)? == tok {
                    return Err(ContractError::DuplicateToken);
                }
            }
            if Self::get_token_exchange_rate(env.clone(), tok.clone()).unwrap_or(0) <= 0 {
                return Err(ContractError::UnsupportedToken);
            }
            seen.push_back(tok);
        }

        Self::collect_creator_deposit(&env, &creator, amount)?;
        let pool_id = Self::create_pool_internal(
            &env,
            creator,
            title,
            description,
            outcomes,
            duration,
            metadata_uri,
            env.ledger().timestamp(),
            PoolStatus::Open,
            DEFAULT_TWAP_PERIOD_SECS,
            None,
            deposit_deadline,
        )?;
        env.storage()
            .persistent()
            .set(&DataKey::PoolAllowedTokens(pool_id), &allowed_tokens);
        env.storage().persistent().extend_ttl(
            &DataKey::PoolAllowedTokens(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        env.storage()
            .persistent()
            .set(&DataKey::PoolIsMultiAsset(pool_id), &true);
        env.storage().persistent().extend_ttl(
            &DataKey::PoolIsMultiAsset(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        Ok(pool_id)
    }

    /// Return the list of allowed token addresses for a multi-asset pool, or
    /// `None` for single-asset pools.
    pub fn get_pool_allowed_tokens(env: Env, pool_id: u32) -> Option<Vec<Address>> {
        env.storage()
            .persistent()
            .get(&DataKey::PoolAllowedTokens(pool_id))
    }

    /// Set per-pool, per-token bet limits for a multi-asset pool.
    ///
    /// Both limits are denominated in **base-token units** and are compared
    /// against the bet amount after it has been normalised with the token's
    /// exchange rate — not against the raw amount of `token` (#1251).
    ///
    /// `min_bet = 0` disables the lower bound; `max_bet = 0` disables the upper
    /// bound. Only callable by the treasury recipient.
    pub fn set_pool_token_bet_limits(
        env: Env,
        caller: Address,
        pool_id: u32,
        token: Address,
        min_bet: i128,
        max_bet: i128,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;

        if !env
            .storage()
            .persistent()
            .get::<_, bool>(&DataKey::PoolIsMultiAsset(pool_id))
            .unwrap_or(false)
        {
            return Err(ContractError::PoolNotFound);
        }

        let old_min: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::PoolTokenMinBet(pool_id, token.clone()))
            .unwrap_or(0);
        let old_max: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::PoolTokenMaxBet(pool_id, token.clone()))
            .unwrap_or(0);
        if min_bet > 0 {
            env.storage()
                .persistent()
                .set(&DataKey::PoolTokenMinBet(pool_id, token.clone()), &min_bet);
        }
        if max_bet > 0 {
            env.storage()
                .persistent()
                .set(&DataKey::PoolTokenMaxBet(pool_id, token.clone()), &max_bet);
        }
        emit_pool_token_bet_limits_set(&env, pool_id, token, old_min, old_max, min_bet, max_bet);
        Ok(())
    }

    /// Place a bet in a multi-asset pool using the specified `bet_token`.
    ///
    /// The bet amount is normalised to base-token units using the stored
    /// exchange rate before being recorded in pool totals and user positions.
    /// This keeps the odds and proportional-share logic identical to
    /// single-asset pools. The actual `bet_token` tokens are held in escrow.
    ///
    /// Referral events are emitted when a `referrer` is supplied, but no
    /// referral-fee token transfer occurs for multi-asset bets (the bet token
    /// type is ambiguous for the referrer).
    pub fn place_multi_asset_bet(
        env: Env,
        user: Address,
        pool_id: u32,
        outcome: u32,
        amount: i128,
        bet_token: Address,
        referrer: Option<Address>,
    ) -> Result<(), ContractError> {
        user.require_auth();
        Self::place_authorized_asset_bet(env, user, pool_id, outcome, amount, bet_token, referrer)
    }

    fn place_authorized_asset_bet(
        env: Env,
        user: Address,
        pool_id: u32,
        outcome: u32,
        amount: i128,
        bet_token: Address,
        referrer: Option<Address>,
    ) -> Result<(), ContractError> {
        Self::require_not_paused(&env)?;

        if amount <= 0 {
            return Err(ContractError::InvalidBetAmount);
        }

        // Validate referrer is not the user themselves.
        if let Some(ref ref_addr) = referrer {
            if ref_addr == &user {
                return Err(ContractError::SelfReferral);
            }
        }

        // Pool must be a multi-asset pool.
        if !env
            .storage()
            .persistent()
            .get::<_, bool>(&DataKey::PoolIsMultiAsset(pool_id))
            .unwrap_or(false)
        {
            return Err(ContractError::PoolNotFound);
        }

        // Validate bet_token is in the allowed list.
        let allowed: Vec<Address> = env
            .storage()
            .persistent()
            .get(&DataKey::PoolAllowedTokens(pool_id))
            .ok_or(ContractError::PoolNotFound)?;
        let mut token_allowed = false;
        for i in 0..allowed.len() {
            if allowed.get(i).ok_or(ContractError::PoolNotFound)? == bet_token {
                token_allowed = true;
                break;
            }
        }
        if !token_allowed {
            return Err(ContractError::UnsupportedToken);
        }

        // #1618 — Multi-asset bets must respect the same oracle freshness
        // window as `place_bet`; otherwise they bypass the stale-price guard.
        Self::check_oracle_freshness(&env, pool_id)?;

        // Fetch exchange rate.
        let rate_bps: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::TokenExchangeRate(bet_token.clone()))
            .ok_or(ContractError::ExchangeRateNotSet)?;

        // Normalise to base units. Use checked_mul to guard against overflow.
        let normalized = amount
            .checked_mul(rate_bps)
            .ok_or(ContractError::PoolTotalOverflow)?
            / 10_000;

        // #673 / #1251 — Enforce the contract-wide dust guard. MIN_BET_AMOUNT is
        // denominated in base-token units, so it must be compared against the
        // normalised amount: a raw foreign amount says nothing about its value
        // when the bet token has different decimals or a different price.
        if normalized < MIN_BET_AMOUNT {
            return Err(ContractError::BetBelowMinBet);
        }

        // #1251 — Per-token min/max limits are denominated in base-token units
        // and checked against the normalised amount, so operators configure
        // every token's limits on the same scale as the pool-wide limits.
        let min_bet: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::PoolTokenMinBet(pool_id, bet_token.clone()))
            .unwrap_or(0);
        if min_bet > 0 && normalized < min_bet {
            return Err(ContractError::BetBelowMinBet);
        }
        let max_bet: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::PoolTokenMaxBet(pool_id, bet_token.clone()))
            .unwrap_or(0);
        if max_bet > 0 && normalized > max_bet {
            return Err(ContractError::BetAboveMaxBet);
        }

        // #1404 — Enforce a cumulative per-user-per-token exposure cap to
        // prevent the same token from being submitted across multiple calls,
        // each individually within the per-call max, but exceeding it in
        // aggregate. Track the user's running normalised stake for this token
        // in this pool and reject if adding this bet would breach the limit.
        let user_token_key = DataKey::UserTokenExposure(pool_id, user.clone(), bet_token.clone());
        let prev_token_exposure: i128 =
            env.storage().persistent().get(&user_token_key).unwrap_or(0);
        let new_token_exposure = prev_token_exposure
            .checked_add(normalized)
            .ok_or(ContractError::PoolTotalOverflow)?;
        if max_bet > 0 && new_token_exposure > max_bet {
            return Err(ContractError::DuplicateToken);
        }

        // Enforce pool-wide bet limits (admin-configurable via set_pool_bet_limits).
        // Checked against the normalised amount so the same cap applies uniformly
        // across all accepted tokens, matching the behaviour of single-asset place_bet.
        let pool_min_bet: i128 = env
            .storage()
            .persistent()
            .get::<_, i128>(&DataKey::PoolMinBet(pool_id))
            .unwrap_or(DEFAULT_MIN_BET_STROOPS);
        let pool_max_bet: i128 = env
            .storage()
            .persistent()
            .get::<_, i128>(&DataKey::PoolMaxBet(pool_id))
            .unwrap_or(DEFAULT_MAX_BET_STROOPS);
        if pool_min_bet > 0 && normalized < pool_min_bet {
            return Err(ContractError::BetBelowMinBet);
        }
        // pool_max_bet == 0 => no maximum.
        if pool_max_bet > 0 && normalized > pool_max_bet {
            return Err(ContractError::BetAboveMaxBet);
        }

        // #705 — Enforce per-user betting limits and exposure caps.
        Self::check_user_exposure_limits(&env, &user, pool_id, normalized)?;

        Self::check_pool_position_cap(&env, &user, pool_id, normalized)?;

        // Load and validate pool.
        let mut pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        // #615 — Auto-thaw cooling period (same logic as single-asset place_bet).
        if pool.status == PoolStatus::Frozen {
            if let Some(cooling_until) = env
                .storage()
                .persistent()
                .get::<_, u64>(&DataKey::PoolCoolingUntil(pool_id))
            {
                if env.ledger().timestamp() >= cooling_until {
                    let previous_status = pool.status.clone();
                    pool.status = PoolStatus::Open;
                    env.storage()
                        .persistent()
                        .remove(&DataKey::PoolCoolingUntil(pool_id));
                    emit_pool_unfrozen(
                        &env,
                        pool_id,
                        user.clone(),
                        UnfreezeTrigger::AutoThaw,
                        true,
                    );
                    emit_market_lifecycle(
                        &env,
                        pool_id,
                        "auto_thawed",
                        Some(previous_status),
                        pool.status.clone(),
                        Some(user.clone()),
                    );
                } else {
                    return Err(ContractError::PoolIsFrozen);
                }
            }
        }

        if pool.status != PoolStatus::Open {
            return Err(ContractError::PoolNotOpen);
        }

        // The pool creator may not bet on their own multi-asset pool (mirrors
        // single-asset place_bet). Checked before the time windows.
        if user == pool.creator {
            return Err(ContractError::CreatorCannotBet);
        }

        if env.ledger().timestamp() >= pool.expiry {
            return Err(ContractError::PoolExpired);
        }

        // Enforce the optional custom deposit deadline. No-op when the pool used
        // the default (deposit_deadline == expiry).
        if pool.deposit_deadline < pool.expiry && env.ledger().timestamp() >= pool.deposit_deadline
        {
            return Err(ContractError::DepositDeadlinePassed);
        }

        let outcomes = Self::read_outcomes(&env, pool_id, &pool);
        if outcome >= outcomes.len() {
            return Err(ContractError::InvalidOutcome);
        }

        // #615 — Per-wallet rate limiting (mirrors single-asset place_bet).
        let max_bets_per_window: u32 = env
            .storage()
            .persistent()
            .get::<_, u32>(&DataKey::RateLimitMaxBetsPerWindow)
            .unwrap_or(0);
        let window_secs: u64 = env
            .storage()
            .persistent()
            .get::<_, u64>(&DataKey::RateLimitWindowSecs)
            .unwrap_or(0);
        if max_bets_per_window > 0 && window_secs > 0 {
            let now = env.ledger().timestamp();
            let key = DataKey::WalletRateLimit(user.clone());
            let mut rate_state = env
                .storage()
                .persistent()
                .get::<_, WalletRateLimitState>(&key)
                .unwrap_or(WalletRateLimitState {
                    window_start: now,
                    used: 0,
                });

            if now.saturating_sub(rate_state.window_start) >= window_secs {
                rate_state.window_start = now;
                rate_state.used = 0;
            }
            if rate_state.used >= max_bets_per_window {
                return Err(ContractError::RateLimitExceeded);
            }
            rate_state.used = rate_state
                .used
                .checked_add(1)
                .ok_or(ContractError::RateLimitExceeded)?;
            env.storage().persistent().set(&key, &rate_state);
            env.storage()
                .persistent()
                .extend_ttl(&key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);
        }

        // #1405 — Measure the balance delta around the transfer so that
        // fee-on-transfer tokens are recorded at the amount actually received,
        // not the amount requested. Contracts that deduct a fee on transfer
        // deliver less than `amount`; recording `amount` would overstate the
        // pool's holdings and cause later claims to fail with a short balance.
        let token_client = token::Client::new(&env, &bet_token);
        let balance_before: i128 = token_client.balance(&env.current_contract_address());

        // Transfer bet_token from user to contract.
        token_client.transfer(&user, env.current_contract_address(), &amount);

        let balance_after: i128 = token_client.balance(&env.current_contract_address());
        let received = balance_after
            .checked_sub(balance_before)
            .ok_or(ContractError::PoolTotalOverflow)?;

        // Track cumulative deposit per token using the actually-received amount.
        let deposit_key = DataKey::PoolTokenDeposit(pool_id, bet_token.clone());
        let prev_deposit: i128 = env.storage().persistent().get(&deposit_key).unwrap_or(0);
        let new_deposit = prev_deposit
            .checked_add(received)
            .ok_or(ContractError::PoolTotalOverflow)?;
        env.storage().persistent().set(&deposit_key, &new_deposit);
        env.storage()
            .persistent()
            .extend_ttl(&deposit_key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);

        // #1404 — Persist updated per-user-per-token exposure so future calls
        // see the correct cumulative stake and limits are correctly enforced.
        env.storage()
            .persistent()
            .set(&user_token_key, &new_token_exposure);
        env.storage().persistent().extend_ttl(
            &user_token_key,
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        // #1404 — Persist updated per-user-per-token exposure so future calls
        // see the correct cumulative stake and limits are correctly enforced.
        env.storage()
            .persistent()
            .set(&user_token_key, &new_token_exposure);
        env.storage().persistent().extend_ttl(
            &user_token_key,
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        // Update pool totals and user positions using the normalised amount
        // (same path as regular place_bet, so odds and claims work identically).
        let mut totals = Self::read_outcome_totals(&env, pool_id, &pool);
        let current_total = Self::sum_totals(&totals)?;
        let outcome_current = totals.get(outcome).unwrap_or(0);
        let outcome_new = outcome_current
            .checked_add(normalized)
            .ok_or(ContractError::PoolTotalOverflow)?;
        totals.set(outcome, outcome_new);
        let new_total = current_total
            .checked_add(normalized)
            .ok_or(ContractError::PoolTotalOverflow)?;

        // Load user_bet early to check for first-time bet.
        let _user_bet: UserBet = env
            .storage()
            .persistent()
            .get(&DataKey::UserBet(pool_id, user.clone()))
            .unwrap_or(UserBet {
                amount_a: 0,
                amount_b: 0,
                total_bet: 0,
            });

        // Update binary-pool fields for backward compat (odds display, TWAP).
        if outcome == 0 {
            pool.total_a = pool
                .total_a
                .checked_add(normalized)
                .ok_or(ContractError::PoolTotalOverflow)?;
        } else if outcome == 1 {
            pool.total_b = pool
                .total_b
                .checked_add(normalized)
                .ok_or(ContractError::PoolTotalOverflow)?;
        }
        let mut user_bet: UserBet = env
            .storage()
            .persistent()
            .get(&DataKey::UserBet(pool_id, user.clone()))
            .unwrap_or(UserBet {
                amount_a: 0,
                amount_b: 0,
                total_bet: 0,
            });

        let mut bettors = env
            .storage()
            .persistent()
            .get::<_, Vec<Address>>(&DataKey::PoolBettors(pool_id))
            .unwrap_or_else(|| Vec::new(&env));
        let already_registered = bettors.iter().any(|b| b == user);
        if !already_registered {
            pool.participant_count += 1;
            bettors.push_back(user.clone());
            env.storage()
                .persistent()
                .set(&DataKey::PoolBettors(pool_id), &bettors);
            env.storage().persistent().extend_ttl(
                &DataKey::PoolBettors(pool_id),
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
        }
        pool.cumulative_volume = pool
            .cumulative_volume
            .checked_add(normalized)
            .ok_or(ContractError::PoolTotalOverflow)?;

        env.storage()
            .persistent()
            .set(&DataKey::Pool(pool_id), &pool);
        env.storage().persistent().extend_ttl(
            &DataKey::Pool(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        env.storage()
            .persistent()
            .set(&DataKey::PoolOutcomeTotals(pool_id), &totals);
        if outcome == 0 {
            user_bet.amount_a = user_bet
                .amount_a
                .checked_add(normalized)
                .ok_or(ContractError::UserBetOverflow)?;
        } else if outcome == 1 {
            user_bet.amount_b = user_bet
                .amount_b
                .checked_add(normalized)
                .ok_or(ContractError::UserBetOverflow)?;
        }
        user_bet.total_bet = user_bet
            .total_bet
            .checked_add(normalized)
            .ok_or(ContractError::UserBetOverflow)?;
        env.storage()
            .persistent()
            .set(&DataKey::UserBet(pool_id, user.clone()), &user_bet);

        let mut outcome_bets: Vec<i128> = env
            .storage()
            .persistent()
            .get(&DataKey::UserOutcomeBets(pool_id, user.clone()))
            .unwrap_or_else(|| Vec::new(&env));
        while outcome_bets.len() < outcomes.len() {
            outcome_bets.push_back(0);
        }
        let cur = outcome_bets.get(outcome).unwrap_or(0);
        outcome_bets.set(
            outcome,
            cur.checked_add(normalized)
                .ok_or(ContractError::UserBetOverflow)?,
        );
        env.storage().persistent().set(
            &DataKey::UserOutcomeBets(pool_id, user.clone()),
            &outcome_bets,
        );

        env.storage().persistent().extend_ttl(
            &DataKey::UserBet(pool_id, user.clone()),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        env.storage().persistent().extend_ttl(
            &DataKey::UserOutcomeBets(pool_id, user.clone()),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        let total_contract_volume: i128 = env
            .storage()
            .persistent()
            .get::<_, i128>(&DataKey::TotalContractVolume)
            .unwrap_or(0)
            .checked_add(normalized)
            .ok_or(ContractError::PoolTotalOverflow)?;
        env.storage()
            .persistent()
            .set(&DataKey::TotalContractVolume, &total_contract_volume);

        emit_place_bet(
            &env,
            pool_id,
            user.clone(),
            BetEvent {
                outcome,
                amount: normalized,
                total_yes: pool.total_a,
                total_no: pool.total_b,
            },
        );

        // Referral event only — no token transfer for multi-asset referrals.
        if let Some(ref ref_addr) = referrer {
            if *ref_addr == user {
                return Err(ContractError::SelfReferral);
            }
            emit_referral_bet(
                &env,
                pool_id,
                ReferralBetEvent {
                    referrer: ref_addr.clone(),
                    pool_id,
                    outcome,
                    amount: normalized,
                },
            );
        }

        // #615 / #1036 — Max pool size enforcement (mirrors single-asset place_bet).
        let max_pool_size: i128 = env
            .storage()
            .persistent()
            .get::<_, i128>(&DataKey::PoolMaxPoolSize(pool_id))
            .or_else(|| {
                env.storage()
                    .persistent()
                    .get::<_, i128>(&DataKey::MaxPoolSize)
            })
            .unwrap_or(DEFAULT_MAX_POOL_SIZE_STROOPS);
        if max_pool_size > 0 && new_total > max_pool_size {
            return Err(ContractError::PoolSizeLimitExceeded);
        }

        if let Some(max_stake) = env
            .storage()
            .persistent()
            .get::<_, i128>(&DataKey::PoolMaxStake(pool_id))
        {
            if new_total > max_stake {
                return Err(ContractError::PoolMaxStakeExceeded);
            }
        }

        // #615 / #1036 — Large-pool cooling threshold (mirrors single-asset place_bet).
        let large_pool_threshold: i128 = env
            .storage()
            .persistent()
            .get::<_, i128>(&DataKey::PoolLargePoolThreshold(pool_id))
            .or_else(|| {
                env.storage()
                    .persistent()
                    .get::<_, i128>(&DataKey::LargePoolThreshold)
            })
            .unwrap_or(DEFAULT_LARGE_POOL_THRESHOLD_STROOPS);
        let cooling_period_secs: u64 = env
            .storage()
            .persistent()
            .get::<_, u64>(&DataKey::PoolLargePoolCoolingPeriod(pool_id))
            .or_else(|| {
                env.storage()
                    .persistent()
                    .get::<_, u64>(&DataKey::LargePoolCoolingPeriodSecs)
            })
            .unwrap_or(DEFAULT_LARGE_POOL_COOLING_PERIOD_SECS);
        if large_pool_threshold > 0
            && cooling_period_secs > 0
            && current_total < large_pool_threshold
            && new_total >= large_pool_threshold
            && pool.status == PoolStatus::Open
        {
            let cooling_until = env
                .ledger()
                .timestamp()
                .checked_add(cooling_period_secs)
                .ok_or(ContractError::ExpiryOverflow)?;
            let previous_status = pool.status.clone();
            pool.status = PoolStatus::Frozen;
            env.storage()
                .persistent()
                .set(&DataKey::Pool(pool_id), &pool);
            env.storage().persistent().extend_ttl(
                &DataKey::Pool(pool_id),
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
            env.storage()
                .persistent()
                .set(&DataKey::PoolCoolingUntil(pool_id), &cooling_until);
            env.storage().persistent().extend_ttl(
                &DataKey::PoolCoolingUntil(pool_id),
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
            emit_pool_cooling_started(&env, pool_id, cooling_until, new_total);
            emit_market_lifecycle(
                &env,
                pool_id,
                "cooling_frozen",
                Some(previous_status),
                pool.status.clone(),
                None,
            );
        }

        // #1404 — Update the pool-wide user exposure tracker and persist
        // daily/weekly loss state, mirroring single-asset place_bet. Without
        // these calls the per-pool exposure cap is never written back, so
        // repeated calls with the same or different tokens bypass the limit.
        Self::update_user_exposure(&env, &user, pool_id, normalized);
        Self::record_user_bet_limits_state(&env, &user, pool_id, normalized);

        Ok(())
    }

    /// Claim winnings from a settled multi-asset pool.
    ///
    /// The winner receives their proportional share of **every token** held in
    /// the pool. Proportion is computed using normalised (base-equivalent) stake
    /// amounts, so mixed-currency pools distribute all token balances fairly.
    ///
    /// Fee accounting: on the first claim the per-token fee is computed and
    /// stored in `PoolTokenFeePending`. The treasury recipient collects it via
    /// `collect_multi_asset_fees`.
    pub fn claim_multi_asset_winnings(
        env: Env,
        user: Address,
        pool_id: u32,
    ) -> Result<MultiAssetClaimResult, ContractError> {
        Self::require_claim_auth(&env, &user)?;

        // #1416 — Auto-finalize an expired ResolutionPending pool before
        // proceeding with the claim. If the dispute window has not elapsed,
        // this returns ResolutionNotFinal, blocking the claim.
        Self::try_auto_finalize(&env, pool_id)?;

        let pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        let winning_outcome = Self::claim_winning_outcome(&pool)?;

        let user_bet = env
            .storage()
            .persistent()
            .get::<_, UserBet>(&DataKey::UserBet(pool_id, user.clone()))
            .ok_or(ContractError::NoBetFound)?;

        let user_norm_winning = Self::claim_user_winning_stake(
            &env,
            pool_id,
            user.clone(),
            &user_bet,
            winning_outcome,
        )?;

        let totals = Self::read_outcome_totals(&env, pool_id, &pool);
        let total_norm_winning = totals.get(winning_outcome).unwrap_or(0);
        if total_norm_winning == 0 {
            return Err(ContractError::NoWinningBets);
        }

        let fee_bps = Self::pool_effective_fee_bps(&env, pool_id);

        let allowed: Vec<Address> = env
            .storage()
            .persistent()
            .get(&DataKey::PoolAllowedTokens(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        // Populate per-token fee on first claim using shared fee helper.
        let mut payout_state: PoolPayoutState = env
            .storage()
            .persistent()
            .get(&DataKey::PoolPayoutState(pool_id))
            .unwrap_or_default();

        let is_first_claim = !payout_state.fee_credited;
        if is_first_claim {
            for i in 0..allowed.len() {
                let tok = allowed.get(i).ok_or(ContractError::PoolNotFound)?;
                let deposit: i128 = env
                    .storage()
                    .persistent()
                    .get(&DataKey::PoolTokenDeposit(pool_id, tok.clone()))
                    .unwrap_or(0);
                let fee_t = Self::calc_protocol_fee(deposit, fee_bps)
                    .ok_or(ContractError::PoolTotalOverflow)?;
                if fee_t > 0 {
                    let rate: i128 = env
                        .storage()
                        .persistent()
                        .get(&DataKey::TokenExchangeRate(tok.clone()))
                        .unwrap_or(10_000);
                    env.storage()
                        .persistent()
                        .set(&DataKey::PoolTokenFeePending(pool_id, tok.clone()), &fee_t);
                    env.storage()
                        .persistent()
                        .set(&DataKey::PoolTokenFeePendingRate(pool_id, tok), &rate);
                }
            }
            payout_state.fee_credited = true;
        }

        // Payout: user receives proportional share of each token's net balance.
        // Uses shared payout helpers so single- and multi-asset math cannot diverge.
        let mut total_norm_paid: i128 = 0;
        let mut per_asset: Vec<AssetClaimEntry> = Vec::new(&env);
        for i in 0..allowed.len() {
            let tok = allowed.get(i).ok_or(ContractError::PoolNotFound)?;
            let deposit: i128 = env
                .storage()
                .persistent()
                .get(&DataKey::PoolTokenDeposit(pool_id, tok.clone()))
                .unwrap_or(0);
            let fee_t: i128 = env
                .storage()
                .persistent()
                .get(&DataKey::PoolTokenFeePending(pool_id, tok.clone()))
                .unwrap_or(0);
            let net_t = deposit.checked_sub(fee_t)
                .filter(|net| *net >= 0 && fee_t >= 0)
                .ok_or(ContractError::PoolTotalOverflow)?;
            let payout_t = Self::calc_payout_share(user_norm_winning, net_t, total_norm_winning)
                .ok_or(ContractError::PoolTotalOverflow)?;
            if payout_t > 0 {
                let actual_balance =
                    token::Client::new(&env, &tok).balance(&env.current_contract_address());
                if actual_balance < payout_t {
                    return Err(ContractError::BalanceShortfall);
                }
                token::Client::new(&env, &tok).transfer(
                    &env.current_contract_address(),
                    &user,
                    &payout_t,
                );
                // Record each token payout so the final-claim sweep can
                // calculate this pool's remaining dust without using the
                // contract-wide token balance.
                let paid_key = DataKey::PoolTokenPaidOut(pool_id, tok.clone());
                let paid_prev: i128 = env.storage().persistent().get(&paid_key).unwrap_or(0);
                let paid_next = paid_prev
                    .checked_add(payout_t)
                    .ok_or(ContractError::PoolTotalOverflow)?;
                env.storage().persistent().set(&paid_key, &paid_next);
                env.storage().persistent().extend_ttl(
                    &paid_key,
                    POOL_BUMP_THRESHOLD,
                    POOL_BUMP_TARGET,
                );
                total_norm_paid = total_norm_paid
                    .checked_add(payout_t)
                    .ok_or(ContractError::PoolTotalOverflow)?;
                per_asset.push_back(AssetClaimEntry {
                    token: tok.clone(),
                    amount: payout_t,
                });
            }
        }

        // Update payout state bookkeeping.
        let new_claimed = payout_state
            .claimed_winning_stake
            .checked_add(user_norm_winning)
            .ok_or(ContractError::PoolTotalOverflow)?;
        payout_state.claimed_winning_stake = new_claimed;
        payout_state.paid_out = payout_state
            .paid_out
            .checked_add(total_norm_paid)
            .ok_or(ContractError::PoolTotalOverflow)?;

        // #617 — Dust sweep: on the final claim, transfer remaining per-token
        // dust to the treasury recipient so funds are not permanently locked.
        let is_final_claim = new_claimed == total_norm_winning;
        if is_final_claim {
            let treasury_recipient: Address = env
                .storage()
                .persistent()
                .get(&DataKey::TreasuryRecipient)
                .ok_or(ContractError::NotInitialized)?;
            for i in 0..allowed.len() {
                let tok = allowed.get(i).ok_or(ContractError::PoolNotFound)?;
                let deposit: i128 = env
                    .storage()
                    .persistent()
                    .get(&DataKey::PoolTokenDeposit(pool_id, tok.clone()))
                    .unwrap_or(0);
                let fee_t: i128 = env
                    .storage()
                    .persistent()
                    .get(&DataKey::PoolTokenFeePending(pool_id, tok.clone()))
                    .unwrap_or(0);
                let net_t = deposit
                    .checked_sub(fee_t)
                    .ok_or(ContractError::PoolTotalOverflow)?;
                if net_t <= 0 {
                    continue;
                }
                // #1232 — The dust is this pool's own unspent remainder, never
                // the contract-wide balance. `net_t` is what the pool was
                // deposited and owes; `paid_t` is what it has already paid out
                // of it. The difference is bounded by the pool's own recorded
                // numbers, so the sweep cannot reach another pool's escrow,
                // unclaimed single-asset stakes, LP principal or treasury
                // reserve — all of which the contract balance also contained.
                let paid_t: i128 = env
                    .storage()
                    .persistent()
                    .get(&DataKey::PoolTokenPaidOut(pool_id, tok.clone()))
                    .unwrap_or(0);
                let dust = net_t.checked_sub(paid_t)
                    .filter(|remaining| *remaining >= 0 && paid_t >= 0)
                    .ok_or(ContractError::PoolTotalOverflow)?;
                // Only sweep what this pool's token balance can cover.
                let on_hand =
                    token::Client::new(&env, &tok).balance(&env.current_contract_address());
                let sweepable = dust.min(on_hand);
                let creditable = clamp_market_fee_credit(&env, pool_id, sweepable);
                if creditable > 0 {
                    token::Client::new(&env, &tok).transfer(
                        &env.current_contract_address(),
                        &treasury_recipient,
                        &creditable,
                    );
                    let credit_key = DataKey::PoolTreasuryCredited(pool_id);
                    let prev_credit: i128 =
                        env.storage().persistent().get(&credit_key).unwrap_or(0);
                    let next_credit = prev_credit
                        .checked_add(creditable)
                        .ok_or(ContractError::TreasuryOverflow)?;
                    env.storage().persistent().set(&credit_key, &next_credit);
                    env.storage().persistent().extend_ttl(
                        &credit_key,
                        POOL_BUMP_THRESHOLD,
                        POOL_BUMP_TARGET,
                    );
                    // Keep the pool's paid-out and deposit ledgers balanced
                    // after transferring its final-claim dust.
                    let paid_key = DataKey::PoolTokenPaidOut(pool_id, tok.clone());
                    let paid_after = paid_t
                        .checked_add(creditable)
                        .ok_or(ContractError::PoolTotalOverflow)?;
                    env.storage().persistent().set(&paid_key, &paid_after);
                    env.storage().persistent().extend_ttl(
                        &paid_key,
                        POOL_BUMP_THRESHOLD,
                        POOL_BUMP_TARGET,
                    );
                    let deposit_key = DataKey::PoolTokenDeposit(pool_id, tok.clone());
                    let deposit_after = deposit
                        .checked_sub(creditable)
                        .ok_or(ContractError::PoolTotalOverflow)?;
                    env.storage().persistent().set(&deposit_key, &deposit_after);
                    env.storage().persistent().extend_ttl(
                        &deposit_key,
                        POOL_BUMP_THRESHOLD,
                        POOL_BUMP_TARGET,
                    );
                }
            }
        }

        let payout_key = DataKey::PoolPayoutState(pool_id);
        env.storage().persistent().set(&payout_key, &payout_state);
        env.storage()
            .persistent()
            .extend_ttl(&payout_key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);

        // Remove user's bet records to prevent double-claim.
        env.storage()
            .persistent()
            .remove(&DataKey::UserBet(pool_id, user.clone()));
        env.storage()
            .persistent()
            .remove(&DataKey::UserOutcomeBets(pool_id, user.clone()));

        let analytics_user = user.clone();
        emit_claim_winnings(
            &env,
            pool_id,
            user,
            ClaimEvent {
                amount: total_norm_paid,
                fee_amount: 0,
                winning_outcome,
                total_pool_size: 0,
            },
        );

        let total_key = DataKey::UserTotalClaimed(analytics_user.clone());
        let prev_total: i128 = env.storage().persistent().get(&total_key).unwrap_or(0);
        let next_total = prev_total
            .checked_add(total_norm_paid)
            .ok_or(ContractError::PoolTotalOverflow)?;
        env.storage().persistent().set(&total_key, &next_total);

        Self::append_claim_history(
            &env,
            &analytics_user,
            UserClaimEntry {
                pool_id,
                amount: total_norm_paid,
                fee: 0,
                timestamp: env.ledger().timestamp(),
                winning_outcome,
                status: UserClaimStatus::Paid,
            },
        );
        env.storage()
            .persistent()
            .extend_ttl(&total_key, POOL_BUMP_THRESHOLD, POOL_BUMP_TARGET);

        Ok(MultiAssetClaimResult {
            total_normalized: total_norm_paid,
            per_asset,
        })
    }

    /// Rescue tokens accidentally sent directly to the contract address.
    ///
    /// Transfers `amount` of `token` from the contract balance to `to`.
    /// Only the treasury recipient (admin) may call this. Emits a
    /// `tokens_rescued` event on success.
    ///
    /// This is a best-effort safety valve: the admin is trusted to only
    /// rescue tokens that are not currently locked in active pools.
    ///
    /// # Errors
    /// * `Unauthorized` – caller is not the treasury recipient.
    /// * `InvalidWithdrawalAmount` – `amount <= 0`. A zero transfer is a
    ///   pointless cross-contract call, and a negative one is never a valid
    ///   rescue.
    pub fn rescue_tokens(
        env: Env,
        caller: Address,
        token: Address,
        to: Address,
        amount: i128,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;

        if amount <= 0 {
            return Err(ContractError::InvalidWithdrawalAmount);
        }

        // Prevent rescue from sweeping LP obligations, treasury reserves, or bettor escrow.
        let main_token: Option<Address> = env.storage().persistent().get(&DataKey::Token);
        let is_main_token = match main_token {
            Some(ref mt) => *mt == token,
            None => false,
        };

        let pool_count = Self::get_pool_count(env.clone());
        let mut total_liabilities: i128 = 0;

        if is_main_token {
            let current_treasury: i128 = env
                .storage()
                .persistent()
                .get(&DataKey::Treasury)
                .unwrap_or(0);
            total_liabilities = total_liabilities
                .checked_add(current_treasury)
                .ok_or(ContractError::PoolTotalOverflow)?;

            // #1271 — Outstanding referral rewards are funded from the contract
            // balance and must be excluded from rescueable funds.
            let pending_referral: i128 = env
                .storage()
                .persistent()
                .get::<_, i128>(&DataKey::TotalPendingReferralRewards)
                .unwrap_or(0);
            total_liabilities = total_liabilities
                .checked_add(pending_referral)
                .ok_or(ContractError::PoolTotalOverflow)?;
        }

        for pid in 1..=pool_count {
            if is_main_token {
                let lp_reward: i128 = env
                    .storage()
                    .persistent()
                    .get(&DataKey::LpRewardPool(pid))
                    .unwrap_or(0);
                let lp_liquidity: i128 = env
                    .storage()
                    .persistent()
                    .get(&DataKey::LpTotalLiquidity(pid))
                    .unwrap_or(0);
                total_liabilities = total_liabilities
                    .checked_add(lp_reward)
                    .ok_or(ContractError::PoolTotalOverflow)?
                    .checked_add(lp_liquidity)
                    .ok_or(ContractError::PoolTotalOverflow)?;
            }

            let is_multi_asset = env
                .storage()
                .persistent()
                .get::<_, bool>(&DataKey::PoolIsMultiAsset(pid))
                .unwrap_or(false);

            if is_multi_asset {
                let deposit: i128 = env
                    .storage()
                    .persistent()
                    .get(&DataKey::PoolTokenDeposit(pid, token.clone()))
                    .unwrap_or(0);
                let paid_out: i128 = env
                    .storage()
                    .persistent()
                    .get(&DataKey::PoolTokenPaidOut(pid, token.clone()))
                    .unwrap_or(0);
                let pool_liability = deposit.saturating_sub(paid_out);
                total_liabilities = total_liabilities
                    .checked_add(pool_liability)
                    .ok_or(ContractError::PoolTotalOverflow)?;
            } else if is_main_token {
                if let Some(pool) = env
                    .storage()
                    .persistent()
                    .get::<_, Pool>(&DataKey::Pool(pid))
                {
                    if pool.status != PoolStatus::Cancelled {
                        // #1272 — pool.total_a / pool.total_b only mirror
                        // outcomes 0 and 1; stakes on outcomes 2+ live solely
                        // in PoolOutcomeTotals. Use read_outcome_totals so
                        // every outcome's stake is counted as bettor liability.
                        let outcome_totals = Self::read_outcome_totals(&env, pid, &pool);
                        let total_bets = Self::sum_totals(&outcome_totals)
                            .map_err(|_| ContractError::PoolTotalOverflow)?;
                        let payout_state: PoolPayoutState = env
                            .storage()
                            .persistent()
                            .get(&DataKey::PoolPayoutState(pid))
                            .unwrap_or_default();
                        let remaining_escrow = total_bets.saturating_sub(payout_state.paid_out);
                        let fee_already_in_treasury = if payout_state.fee_credited {
                            let fee_bps = Self::pool_effective_fee_bps(&env, pid);
                            Self::calc_protocol_fee(total_bets, fee_bps).unwrap_or(0)
                        } else {
                            0
                        };
                        let bettor_liability =
                            remaining_escrow.saturating_sub(fee_already_in_treasury);
                        total_liabilities = total_liabilities
                            .checked_add(bettor_liability)
                            .ok_or(ContractError::PoolTotalOverflow)?;
                    } else if env
                        .storage()
                        .persistent()
                        .has(&DataKey::PoolExpiredRefundCursor(pid))
                    {
                        // A cancelled pool can still be mid-sweep. The cursor
                        // marks bettors whose refunds remain outstanding; they
                        // must stay reserved until the final batch clears it.
                        let bettors = env
                            .storage()
                            .persistent()
                            .get::<_, Vec<Address>>(&DataKey::PoolBettors(pid))
                            .unwrap_or_else(|| Vec::new(&env));
                        let start = env
                            .storage()
                            .persistent()
                            .get::<_, u32>(&DataKey::PoolExpiredRefundCursor(pid))
                            .unwrap_or(0);
                        let mut pending_refunds: i128 = 0;
                        for idx in start..bettors.len() {
                            if let Some(user_bet) =
                                env.storage()
                                    .persistent()
                                    .get::<_, UserBet>(&DataKey::UserBet(
                                        pid,
                                        bettors.get(idx).unwrap(),
                                    ))
                            {
                                pending_refunds = pending_refunds
                                    .checked_add(user_bet.total_bet)
                                    .ok_or(ContractError::PoolTotalOverflow)?;
                            }
                        }
                        total_liabilities = total_liabilities
                            .checked_add(pending_refunds)
                            .ok_or(ContractError::PoolTotalOverflow)?;
                    }
                }
            }
        }

        let contract_balance =
            token::Client::new(&env, &token).balance(&env.current_contract_address());
        let available = contract_balance
            .checked_sub(total_liabilities)
            .ok_or(ContractError::InsufficientTreasuryBalance)?;
        if amount > available {
            return Err(ContractError::InsufficientTreasuryBalance);
        }

        token::Client::new(&env, &token).transfer(&env.current_contract_address(), &to, &amount);

        emit_tokens_rescued(&env, token.clone(), to.clone(), amount);
        audit_log::append(
            &env,
            caller,
            Symbol::new(&env, "rescue_tokens"),
            audit_log::AdminActionDetail::RescueTokens(audit_log::AuditRescueTokens { token, to, amount }),
        );
        Ok(())
    }

    /// Transfer accumulated per-token fees to the treasury recipient.
    ///
    /// Call this after the first `claim_multi_asset_winnings` on a pool has
    /// run (which populates `PoolTokenFeePending`). Only the treasury recipient
    /// may call this.
    pub fn collect_multi_asset_fees(
        env: Env,
        caller: Address,
        pool_id: u32,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;

        let pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        // Only callable on settled pools.
        match pool.status {
            PoolStatus::Settled(_) => {}
            _ => return Err(ContractError::PoolNotSettled),
        }

        let treasury_recipient: Address = env
            .storage()
            .persistent()
            .get(&DataKey::TreasuryRecipient)
            .ok_or(ContractError::NotInitialized)?;

        let allowed: Vec<Address> = env
            .storage()
            .persistent()
            .get(&DataKey::PoolAllowedTokens(pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        // Compute total normalized fee value to credit to Treasury ledger.
        let mut total_normalized_fee: i128 = 0;

        for i in 0..allowed.len() {
            let tok = allowed.get(i).ok_or(ContractError::PoolNotFound)?;
            let fee_key = DataKey::PoolTokenFeePending(pool_id, tok.clone());
            let fee_t: i128 = env.storage().persistent().get(&fee_key).unwrap_or(0);
            if fee_t > 0 {
                // Transfer the token-denominated fee to the treasury recipient.
                token::Client::new(&env, &tok).transfer(
                    &env.current_contract_address(),
                    &treasury_recipient,
                    &fee_t,
                );

                // Convert fee to normalized (base-equivalent) amount for Treasury tracking,
                // using the snapshotted rate from fee accrual time.
                let rate_key = DataKey::PoolTokenFeePendingRate(pool_id, tok.clone());
                let exchange_rate: i128 = env
                    .storage()
                    .persistent()
                    .get(&rate_key)
                    .or_else(|| {
                        env.storage()
                            .persistent()
                            .get(&DataKey::TokenExchangeRate(tok.clone()))
                    })
                    .unwrap_or(10_000);
                let normalized_fee = fee_t
                    .checked_mul(exchange_rate)
                    .ok_or(ContractError::PoolTotalOverflow)?
                    / 10_000;

                total_normalized_fee = total_normalized_fee
                    .checked_add(normalized_fee)
                    .ok_or(ContractError::TreasuryOverflow)?;

                // Remove the pending fee record and snapshotted rate.
                env.storage().persistent().remove(&fee_key);
                env.storage().persistent().remove(&rate_key);
            }
        }

        // Credit the aggregate Treasury and per-pool attribution ledgers.
        if total_normalized_fee > 0 {
            let current_treasury: i128 = env
                .storage()
                .persistent()
                .get(&DataKey::Treasury)
                .unwrap_or(0);
            let next_treasury = current_treasury
                .checked_add(total_normalized_fee)
                .ok_or(ContractError::TreasuryOverflow)?;
            env.storage()
                .persistent()
                .set(&DataKey::Treasury, &next_treasury);

            let credit_key = DataKey::PoolTreasuryCredited(pool_id);
            let prev_pool_credit: i128 = env.storage().persistent().get(&credit_key).unwrap_or(0);
            let next_pool_credit = prev_pool_credit
                .checked_add(total_normalized_fee)
                .ok_or(ContractError::TreasuryOverflow)?;
            env.storage()
                .persistent()
                .set(&credit_key, &next_pool_credit);
            env.storage().persistent().extend_ttl(
                &credit_key,
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
        }

        Ok(())
    }

    // ── #716 — Cross-Chain Pool Mirroring ────────────────────────────────────

    pub fn set_bridge_timeout(
        env: Env,
        caller: Address,
        timeout_secs: u64,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;
        env.storage()
            .persistent()
            .set(&DataKey::BridgeTimeout, &timeout_secs);
        emit_bridge_timeout_set(&env, timeout_secs);
        Ok(())
    }

    pub fn set_cross_chain_dispute_window(
        env: Env,
        caller: Address,
        window_secs: u64,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;
        env.storage()
            .persistent()
            .set(&DataKey::CrossChainDisputeWindow, &window_secs);
        emit_cross_chain_dispute_window_set(&env, window_secs);
        Ok(())
    }

    pub fn create_pool_mirror(
        env: Env,
        caller: Address,
        source_pool_id: u32,
        source_chain: ChainId,
        target_chain: ChainId,
        bridge_contract: Address,
    ) -> Result<u32, ContractError> {
        caller.require_auth();
        // #1620 — Admin flows that mutate market state are blocked while paused.
        Self::require_not_paused(&env)?;
        Self::require_treasury_recipient(&env, &caller)?;
        let pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(source_pool_id))
            .ok_or(ContractError::PoolNotFound)?;
        // #1250 — Only a pool with a final outcome can be mirrored. An Open
        // pool is still taking bets, and a Voided/Cancelled/Disputed pool has
        // no outcome the target chain could safely settle against.
        Self::settled_source_outcome(&pool)?;
        if env
            .storage()
            .persistent()
            .has(&DataKey::PoolMirror(source_pool_id))
        {
            return Err(ContractError::MirrorAlreadyExists);
        }
        let unified_id: u32 = env
            .storage()
            .persistent()
            .get(&DataKey::UnifiedPoolCounter)
            .unwrap_or(0)
            + 1;
        let mirror = PoolMirrorConfig {
            source_pool_id,
            unified_pool_id: unified_id,
            source_chain: source_chain.clone(),
            target_chain: target_chain.clone(),
            bridge_contract,
            created_at: env.ledger().timestamp(),
            is_settled: false,
            winning_outcome: None,
        };
        env.storage()
            .persistent()
            .set(&DataKey::PoolMirror(source_pool_id), &mirror);
        env.storage()
            .persistent()
            .set(&DataKey::MirrorByUnifiedId(unified_id), &mirror);
        env.storage()
            .persistent()
            .set(&DataKey::UnifiedPoolCounter, &unified_id);
        env.storage().persistent().extend_ttl(
            &DataKey::PoolMirror(source_pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        env.storage().persistent().extend_ttl(
            &DataKey::MirrorByUnifiedId(unified_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        emit_mirror_created(
            &env,
            source_pool_id,
            MirrorCreatedEvent {
                source_pool_id,
                unified_pool_id: unified_id,
                source_chain,
                target_chain,
            },
        );
        Ok(unified_id)
    }

    /// #1097 — Cancel a pending pool mirror.
    ///
    /// Removes the mirror record so the pool can be mirrored again, and retires
    /// the `unified_pool_id` it was holding by dropping the reverse index. The
    /// counter itself is *not* rewound: unified ids stay monotonic so an id
    /// retired here can never be handed to a different pool later.
    ///
    /// Only an unsettled mirror can be cancelled. Once the bridge has settled
    /// it there is nothing left to withdraw, and `settle_mirror_from_source`
    /// needs the record to stay put.
    pub fn cancel_pool_mirror(
        env: Env,
        caller: Address,
        source_pool_id: u32,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        // #1620 — Admin flows that mutate market state are blocked while paused.
        Self::require_not_paused(&env)?;
        Self::require_treasury_recipient(&env, &caller)?;
        let mirror: PoolMirrorConfig = env
            .storage()
            .persistent()
            .get(&DataKey::PoolMirror(source_pool_id))
            .ok_or(ContractError::MirrorNotFound)?;
        if mirror.is_settled {
            return Err(ContractError::PoolAlreadySettled);
        }

        env.storage()
            .persistent()
            .remove(&DataKey::PoolMirror(source_pool_id));
        env.storage()
            .persistent()
            .remove(&DataKey::MirrorByUnifiedId(mirror.unified_pool_id));

        emit_mirror_cancelled(
            &env,
            source_pool_id,
            MirrorCancelledEvent {
                source_pool_id,
                unified_pool_id: mirror.unified_pool_id,
                target_chain: mirror.target_chain,
            },
        );
        Ok(())
    }

    pub fn settle_mirror_from_source(
        env: Env,
        caller: Address,
        source_pool_id: u32,
        winning_outcome: u32,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_not_paused(&env)?;
        Self::require_admin_or_treasury_recipient(&env, &caller)?;
        let mut mirror: PoolMirrorConfig = env
            .storage()
            .persistent()
            .get(&DataKey::PoolMirror(source_pool_id))
            .ok_or(ContractError::MirrorNotFound)?;
        if mirror.is_settled {
            return Err(ContractError::PoolAlreadySettled);
        }

        // #1052 — Validate winning_outcome is within the source pool's outcome set bounds.
        // Fetch the source pool to check its outcome count.
        let source_pool: Pool = env
            .storage()
            .persistent()
            .get(&DataKey::Pool(source_pool_id))
            .ok_or(ContractError::PoolNotFound)?;

        // Reject any outcome index >= num_outcomes to prevent settling to an
        // out-of-bounds outcome that would break payout calculations.
        // #1415 — Labels and per-outcome totals must describe the same set;
        // otherwise the index validated here and the one paid out could differ.
        let source_outcomes = Self::read_outcomes(&env, source_pool_id, &source_pool);
        let source_totals = Self::read_outcome_totals(&env, source_pool_id, &source_pool);
        if source_outcomes.len() != source_totals.len() || winning_outcome >= source_outcomes.len()
        {
            return Err(ContractError::InvalidOutcome);
        }

        // #1741 — A mirror settlement finalizes a market resolution, so it must
        // pass the same oracle freshness gate as every other resolution path.
        // The source pool may have settled long before the bridge delivers the
        // proof; without this check a stale feed could still finalize the
        // cross-chain resolution.
        Self::check_oracle_freshness(&env, source_pool_id)?;

        // #1250 — The mirror may only be settled to the outcome the source pool
        // actually settled to. Rejects a source that has not settled (or has
        // since been disputed) and any outcome that disagrees with it.
        if Self::settled_source_outcome(&source_pool)? != winning_outcome {
            return Err(ContractError::SourceSettlementNotVerified);
        }

        let timeout: u64 = env
            .storage()
            .persistent()
            .get(&DataKey::BridgeTimeout)
            .unwrap_or(86_400);
        let elapsed = env.ledger().timestamp().saturating_sub(mirror.created_at);
        if elapsed > timeout && timeout > 0 {
            return Err(ContractError::BridgeTimeoutExceeded);
        }
        mirror.is_settled = true;
        mirror.winning_outcome = Some(winning_outcome);
        env.storage()
            .persistent()
            .set(&DataKey::PoolMirror(source_pool_id), &mirror);
        env.storage()
            .persistent()
            .set(&DataKey::MirrorByUnifiedId(mirror.unified_pool_id), &mirror);
        emit_cross_chain_settled(
            &env,
            mirror.unified_pool_id,
            CrossChainSettlementEvent {
                unified_pool_id: mirror.unified_pool_id,
                winning_outcome,
                source_chain: mirror.source_chain,
            },
        );
        Ok(())
    }

    /// #1250 — The winning outcome of a source pool that has settled, or
    /// `SourceSettlementNotVerified` when the pool is in any other state.
    fn settled_source_outcome(pool: &Pool) -> Result<u32, ContractError> {
        match (&pool.status, pool.settled, pool.winning_outcome) {
            (PoolStatus::Settled(status_outcome), true, Some(outcome))
                if *status_outcome == outcome =>
            {
                Ok(outcome)
            }
            _ => Err(ContractError::SourceSettlementNotVerified),
        }
    }

    pub fn get_pool_mirror(env: Env, source_pool_id: u32) -> Option<PoolMirrorConfig> {
        env.storage()
            .persistent()
            .get(&DataKey::PoolMirror(source_pool_id))
    }

    pub fn get_mirror_by_unified_id(env: Env, unified_id: u32) -> Option<PoolMirrorConfig> {
        env.storage()
            .persistent()
            .get(&DataKey::MirrorByUnifiedId(unified_id))
    }

    pub fn get_bridge_timeout(env: Env) -> u64 {
        env.storage()
            .persistent()
            .get(&DataKey::BridgeTimeout)
            .unwrap_or(86_400)
    }

    pub fn get_cross_chain_dispute_window(env: Env) -> u64 {
        env.storage()
            .persistent()
            .get(&DataKey::CrossChainDisputeWindow)
            .unwrap_or(DISPUTE_WINDOW_SECS)
    }

    // ── #714 — Liquidity Provider Incentives ───────────────────────────────

    pub fn set_lp_fee_allocation(
        env: Env,
        caller: Address,
        fee_allocation_bps: u32,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;
        if fee_allocation_bps > 10_000 {
            return Err(ContractError::FeeOutOfBounds);
        }
        env.storage()
            .persistent()
            .set(&DataKey::LpFeeAllocationBps, &fee_allocation_bps);
        emit_lp_fee_allocation_set(&env, fee_allocation_bps);
        Ok(())
    }

    pub fn set_lp_stake_boost(
        env: Env,
        caller: Address,
        boost_bps: u32,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        Self::require_treasury_recipient(&env, &caller)?;
        if !(10_000..=50_000).contains(&boost_bps) {
            return Err(ContractError::FeeOutOfBounds);
        }
        env.storage()
            .persistent()
            .set(&DataKey::LpStakeBoostBps, &boost_bps);
        emit_lp_stake_boost_set(&env, boost_bps);
        Ok(())
    }

    fn pending_lp_rewards(
        env: &Env,
        pool_id: u32,
        user: &Address,
        position: &LpPosition,
        fee_per_share: i128,
    ) -> Result<(i128, i128, i128), ContractError> {
        if position.shares <= 0 {
            return Ok((0, 0, 0));
        }

        let current_base = position
            .shares
            .checked_mul(fee_per_share)
            .map(|scaled| scaled / LP_PRECISION)
            .and_then(|accrued| accrued.checked_sub(position.reward_debt))
            .ok_or(ContractError::PoolTotalOverflow)?;
        if current_base <= 0 && position.unpaid_reward_debt <= 0 {
            return Ok((0, 0, 0));
        }

        let unpaid = position.unpaid_reward_debt;
        let base_pending = current_base.checked_add(unpaid)
            .ok_or(ContractError::PoolTotalOverflow)?;

        let mut pending = base_pending;
        let now = env.ledger().timestamp();
        if let Some(stake) = env
            .storage()
            .persistent()
            .get::<_, LpStakeInfo>(&DataKey::LpStake(pool_id, user.clone()))
        {
            if now < stake.lock_until {
                // #1410 — accrue from pool creation, not from the individual stake
                // timestamp, so late LPs cannot share fees they never backed.
                let pool_created_at = env
                    .storage()
                    .persistent()
                    .get::<_, Pool>(&DataKey::Pool(pool_id))
                    .map(|p| p.created_at)
                    .unwrap_or(stake.staked_at);
                let elapsed = now.saturating_sub(pool_created_at);
                let lock_duration = stake.lock_until.saturating_sub(stake.staked_at);
                if lock_duration > 0 && elapsed >= MIN_POOL_DURATION_SECS {
                    let boost_bps: u32 = env
                        .storage()
                        .persistent()
                        .get(&DataKey::LpStakeBoostBps)
                        .unwrap_or(10_000);
                    let staked_fraction = stake
                        .shares
                        .checked_mul(10_000)
                        .ok_or(ContractError::PoolTotalOverflow)?
                        / position.shares;
                    let boost_portion = base_pending
                        .checked_mul(staked_fraction)
                        .ok_or(ContractError::PoolTotalOverflow)?
                        / 10_000;
                    // #1245 — scale boost linearly by elapsed time over lock duration
                    // so stakers cannot immediately claim full boosted rewards.
                    let elapsed_bps = (i128::from(elapsed) * 10_000 / i128::from(lock_duration)).min(10_000);
                    let effective_bps = i128::from(boost_bps) * elapsed_bps / 10_000;
                    let boosted = boost_portion
                        .checked_mul(effective_bps)
                        .ok_or(ContractError::PoolTotalOverflow)?
                        / 10_000;
                    pending = base_pending.checked_sub(boost_portion)
                        .and_then(|remaining| remaining.checked_add(boosted))
                        .ok_or(ContractError::PoolTotalOverflow)?;
                }
            }
        }

        Ok((pending.max(0), base_pending, unpaid))
    }

    fn lp_reward_debt_increment(
        actual_reward: i128,
        pending: i128,
        base_pending: i128,
    ) -> Result<i128, ContractError> {
        if actual_reward >= pending {
            return Ok(base_pending);
        }
        if pending == base_pending {
            return Ok(actual_reward);
        }

        actual_reward
            .checked_mul(base_pending)
            .and_then(|scaled| scaled.checked_add(pending - 1))
            .ok_or(ContractError::PoolTotalOverflow)
            .map(|scaled| scaled / pending)
    }

    pub fn deposit_liquidity(
        env: Env,
        user: Address,
        pool_id: u32,
        amount: i128,
    ) -> Result<i128, ContractError> {
        user.require_auth();
        Self::require_not_paused(&env)?;
        if amount <= 0 {
            return Err(ContractError::InvalidLpAmount);
        }
        let _pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;
        let token_address: Address = env
            .storage()
            .persistent()
            .get(&DataKey::Token)
            .ok_or(ContractError::NotInitialized)?;
        let token_client = token::Client::new(&env, &token_address);

        // #1597 — Record the amount actually received, not the requested
        // amount. A fee-on-transfer collateral token deducts part of every
        // transfer, so crediting `amount` would overstate the pool's holdings
        // and let LP withdrawals/claims claim tokens that never arrived.
        let balance_before: i128 = token_client.balance(&env.current_contract_address());
        token_client.transfer(&user, env.current_contract_address(), &amount);
        let balance_after: i128 = token_client.balance(&env.current_contract_address());
        let received = balance_after
            .checked_sub(balance_before)
            .ok_or(ContractError::PoolTotalOverflow)?;
        if received <= 0 {
            return Err(ContractError::InvalidLpAmount);
        }

        let total_liquidity: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::LpTotalLiquidity(pool_id))
            .unwrap_or(0);
        let total_shares: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::LpTotalShares(pool_id))
            .unwrap_or(0);
        let shares_to_mint = if total_shares == 0 || total_liquidity == 0 {
            received
        } else {
            received
                .checked_mul(total_shares)
                .ok_or(ContractError::PoolTotalOverflow)?
                / total_liquidity
        };
        if shares_to_mint <= 0 {
            return Err(ContractError::InvalidLpAmount);
        }

        let fee_per_share: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::LpFeePerShare(pool_id))
            .unwrap_or(0);
        let mut position: LpPosition = env
            .storage()
            .persistent()
            .get(&DataKey::LpPosition(pool_id, user.clone()))
            .unwrap_or(LpPosition {
                shares: 0,
                reward_debt: 0,
                unpaid_reward_debt: 0,
            });
        position.shares = position
            .shares
            .checked_add(shares_to_mint)
            .ok_or(ContractError::PoolTotalOverflow)?;
        position.reward_debt = position
            .shares
            .checked_mul(fee_per_share)
            .ok_or(ContractError::PoolTotalOverflow)?
            / LP_PRECISION;

        env.storage()
            .persistent()
            .set(&DataKey::LpPosition(pool_id, user.clone()), &position);
        env.storage().persistent().set(
            &DataKey::LpTotalShares(pool_id),
            &(total_shares
                .checked_add(shares_to_mint)
                .ok_or(ContractError::PoolTotalOverflow)?),
        );
        env.storage().persistent().set(
            &DataKey::LpTotalLiquidity(pool_id),
            &(total_liquidity
                .checked_add(received)
                .ok_or(ContractError::PoolTotalOverflow)?),
        );
        env.storage().persistent().extend_ttl(
            &DataKey::LpPosition(pool_id, user.clone()),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        env.storage().persistent().extend_ttl(
            &DataKey::LpTotalShares(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        env.storage().persistent().extend_ttl(
            &DataKey::LpTotalLiquidity(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        emit_lp_deposit(
            &env,
            pool_id,
            user.clone(),
            LpDepositEvent {
                user: user.clone(),
                pool_id,
                amount: received,
                shares_minted: shares_to_mint,
            },
        );
        Ok(shares_to_mint)
    }

    pub fn withdraw_liquidity(
        env: Env,
        user: Address,
        pool_id: u32,
        shares: i128,
    ) -> Result<i128, ContractError> {
        user.require_auth();
        Self::require_not_paused(&env)?;
        if shares <= 0 {
            return Err(ContractError::InvalidLpAmount);
        }
        let _pool = env
            .storage()
            .persistent()
            .get::<_, Pool>(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;
        let mut position: LpPosition = env
            .storage()
            .persistent()
            .get(&DataKey::LpPosition(pool_id, user.clone()))
            .ok_or(ContractError::InsufficientLpShares)?;
        if position.shares < shares {
            return Err(ContractError::InsufficientLpShares);
        }

        if let Some(stake) = env
            .storage()
            .persistent()
            .get::<_, LpStakeInfo>(&DataKey::LpStake(pool_id, user.clone()))
        {
            let unstaked = position.shares - stake.shares;
            if shares > unstaked {
                return Err(ContractError::LpStakeLocked);
            }
        }

        let total_liquidity: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::LpTotalLiquidity(pool_id))
            .unwrap_or(0);
        let total_shares: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::LpTotalShares(pool_id))
            .unwrap_or(0);
        if total_shares == 0 {
            return Err(ContractError::InsufficientLpShares);
        }
        let withdraw_amount = shares
            .checked_mul(total_liquidity)
            .ok_or(ContractError::PoolTotalOverflow)?
            / total_shares;
        if withdraw_amount <= 0 {
            return Err(ContractError::InvalidLpAmount);
        }

        let fee_per_share: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::LpFeePerShare(pool_id))
            .unwrap_or(0);
        let pending = position
            .shares
            .checked_mul(fee_per_share)
            .ok_or(ContractError::PoolTotalOverflow)?
            / LP_PRECISION
            - position.reward_debt
            + position.unpaid_reward_debt;
        if pending > 0 {
            let reward_pool: i128 = env
                .storage()
                .persistent()
                .get(&DataKey::LpRewardPool(pool_id))
                .unwrap_or(0);
            let actual_reward = if pending > reward_pool {
                reward_pool
            } else {
                pending
            };
            if actual_reward > 0 {
                let token_address: Address = env
                    .storage()
                    .persistent()
                    .get(&DataKey::Token)
                    .ok_or(ContractError::NotInitialized)?;
                token::Client::new(&env, &token_address).transfer(
                    &env.current_contract_address(),
                    &user,
                    &actual_reward,
                );
                env.storage().persistent().set(
                    &DataKey::LpRewardPool(pool_id),
                    &(reward_pool - actual_reward),
                );
            }
            // #1246 — carry forward any unpaid shortfall so it is not silently lost.
            position.unpaid_reward_debt = (pending - actual_reward).max(0);
        } else {
            position.unpaid_reward_debt = 0;
        }

        position.shares -= shares;
        position.reward_debt = position
            .shares
            .checked_mul(fee_per_share)
            .ok_or(ContractError::PoolTotalOverflow)?
            / LP_PRECISION;
        if position.shares == 0 {
            env.storage()
                .persistent()
                .remove(&DataKey::LpPosition(pool_id, user.clone()));
        } else {
            env.storage()
                .persistent()
                .set(&DataKey::LpPosition(pool_id, user.clone()), &position);
            env.storage().persistent().extend_ttl(
                &DataKey::LpPosition(pool_id, user.clone()),
                POOL_BUMP_THRESHOLD,
                POOL_BUMP_TARGET,
            );
        }
        env.storage()
            .persistent()
            .set(&DataKey::LpTotalShares(pool_id), &(total_shares - shares));
        env.storage().persistent().set(
            &DataKey::LpTotalLiquidity(pool_id),
            &(total_liquidity - withdraw_amount),
        );

        let token_address: Address = env
            .storage()
            .persistent()
            .get(&DataKey::Token)
            .ok_or(ContractError::NotInitialized)?;
        token::Client::new(&env, &token_address).transfer(
            &env.current_contract_address(),
            &user,
            &withdraw_amount,
        );

        emit_lp_withdraw(
            &env,
            pool_id,
            user.clone(),
            LpWithdrawEvent {
                user: user.clone(),
                pool_id,
                amount: withdraw_amount,
                shares_burned: shares,
            },
        );
        Ok(withdraw_amount)
    }

    pub fn claim_lp_rewards(env: Env, user: Address, pool_id: u32) -> Result<i128, ContractError> {
        user.require_auth();
        Self::require_not_paused(&env)?;

        // #1406 — Block LP reward payouts while a pool is frozen or disputed.
        // A pool frozen for investigation must not distribute funds until the
        // freeze is lifted; this mirrors the check in claim_winnings_internal.
        let pool: Pool = env
            .storage()
            .persistent()
            .get(&DataKey::Pool(pool_id))
            .ok_or(ContractError::PoolNotFound)?;
        if pool.status == PoolStatus::Frozen {
            return Err(ContractError::PoolIsFrozen);
        }
        if pool.status == PoolStatus::Disputed {
            return Err(ContractError::PoolIsDisputed);
        }
        let mut position: LpPosition = env
            .storage()
            .persistent()
            .get(&DataKey::LpPosition(pool_id, user.clone()))
            .ok_or(ContractError::NoLpRewards)?;
        let fee_per_share: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::LpFeePerShare(pool_id))
            .unwrap_or(0);
        let (pending, base_pending, prev_unpaid) =
            Self::pending_lp_rewards(&env, pool_id, &user, &position, fee_per_share)?;

        if pending <= 0 {
            return Err(ContractError::NoLpRewards);
        }
        let reward_pool: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::LpRewardPool(pool_id))
            .unwrap_or(0);
        let actual_reward = if pending > reward_pool {
            reward_pool
        } else {
            pending
        };
        if actual_reward <= 0 {
            return Err(ContractError::NoLpRewards);
        }

        let token_address: Address = env
            .storage()
            .persistent()
            .get(&DataKey::Token)
            .ok_or(ContractError::NotInitialized)?;
        token::Client::new(&env, &token_address).transfer(
            &env.current_contract_address(),
            &user,
            &actual_reward,
        );
        env.storage().persistent().set(
            &DataKey::LpRewardPool(pool_id),
            &(reward_pool - actual_reward),
        );
        // #1246 — carry forward unpaid shortfall so it is not silently lost.
        position.unpaid_reward_debt = (pending - actual_reward).max(0);
        // Convert the actual payout back into base fee-per-share debt space.
        // When boosted rewards are capped by pool balance, advancing debt by
        // the raw payout would erase too much of the user's residual claim.
        let full_debt = position
            .shares
            .checked_mul(fee_per_share)
            .ok_or(ContractError::PoolTotalOverflow)?
            / LP_PRECISION;
        let debt_increment = Self::lp_reward_debt_increment(actual_reward, pending, base_pending)?;
        position.reward_debt = position
            .reward_debt
            .checked_add(debt_increment)
            .ok_or(ContractError::PoolTotalOverflow)?
            .min(full_debt);
        env.storage()
            .persistent()
            .set(&DataKey::LpPosition(pool_id, user.clone()), &position);
        env.storage().persistent().extend_ttl(
            &DataKey::LpPosition(pool_id, user.clone()),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );

        emit_lp_reward_claimed(
            &env,
            pool_id,
            user.clone(),
            LpRewardClaimEvent {
                user,
                pool_id,
                amount: actual_reward,
            },
        );
        Ok(actual_reward)
    }

    pub fn stake_lp(
        env: Env,
        user: Address,
        pool_id: u32,
        shares: i128,
        duration_secs: u64,
    ) -> Result<(), ContractError> {
        user.require_auth();
        Self::require_not_paused(&env)?;
        if shares <= 0 {
            return Err(ContractError::InvalidLpAmount);
        }
        if duration_secs < MIN_POOL_DURATION_SECS {
            return Err(ContractError::DurationTooShort);
        }
        let position: LpPosition = env
            .storage()
            .persistent()
            .get(&DataKey::LpPosition(pool_id, user.clone()))
            .ok_or(ContractError::InsufficientLpShares)?;
        let existing_stake: Option<LpStakeInfo> = env
            .storage()
            .persistent()
            .get(&DataKey::LpStake(pool_id, user.clone()));
        let existing_staked = existing_stake.as_ref().map(|s| s.shares).unwrap_or(0);
        let existing_lock_until = existing_stake.as_ref().map(|s| s.lock_until).unwrap_or(0);
        if shares > position.shares - existing_staked {
            return Err(ContractError::InsufficientLpShares);
        }
        let new_lock_until = env
            .ledger()
            .timestamp()
            .checked_add(duration_secs)
            .ok_or(ContractError::ExpiryOverflow)?;
        let lock_until = new_lock_until.max(existing_lock_until);
        let new_staked = existing_staked
            .checked_add(shares)
            .ok_or(ContractError::PoolTotalOverflow)?;
        let stake = LpStakeInfo {
            shares: new_staked,
            lock_until,
            staked_at: existing_stake
                .as_ref()
                .map(|s| s.staked_at)
                .unwrap_or_else(|| env.ledger().timestamp()),
        };
        env.storage()
            .persistent()
            .set(&DataKey::LpStake(pool_id, user.clone()), &stake);
        env.storage().persistent().extend_ttl(
            &DataKey::LpStake(pool_id, user.clone()),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        emit_lp_staked(&env, pool_id, user, new_staked, lock_until);
        Ok(())
    }

    pub fn unstake_lp(env: Env, user: Address, pool_id: u32) -> Result<i128, ContractError> {
        user.require_auth();
        let stake: LpStakeInfo = env
            .storage()
            .persistent()
            .get(&DataKey::LpStake(pool_id, user.clone()))
            .ok_or(ContractError::NoLpStake)?;
        if env.ledger().timestamp() < stake.lock_until {
            return Err(ContractError::LpStakeLocked);
        }
        let released = stake.shares;
        env.storage()
            .persistent()
            .remove(&DataKey::LpStake(pool_id, user.clone()));
        emit_lp_unstaked(&env, pool_id, user, released);
        Ok(released)
    }

    pub fn get_lp_position(env: Env, pool_id: u32, user: Address) -> LpPosition {
        env.storage()
            .persistent()
            .get(&DataKey::LpPosition(pool_id, user.clone()))
            .unwrap_or(LpPosition {
                shares: 0,
                reward_debt: 0,
                unpaid_reward_debt: 0,
            })
    }

    pub fn get_pending_lp_rewards(env: Env, pool_id: u32, user: Address) -> i128 {
        // `user` is needed again below to compute the pending amount.
        let position: LpPosition = env
            .storage()
            .persistent()
            .get(&DataKey::LpPosition(pool_id, user.clone()))
            .unwrap_or(LpPosition {
                shares: 0,
                reward_debt: 0,
                unpaid_reward_debt: 0,
            });
        if position.shares == 0 {
            return 0;
        }
        let fee_per_share: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::LpFeePerShare(pool_id))
            .unwrap_or(0);
        let pending = Self::pending_lp_rewards(&env, pool_id, &user, &position, fee_per_share)
            .unwrap_or((0, 0, 0))
            .0;
        if pending < 0 {
            0
        } else {
            pending
        }
    }

    pub fn get_total_lp_liquidity(env: Env, pool_id: u32) -> i128 {
        env.storage()
            .persistent()
            .get(&DataKey::LpTotalLiquidity(pool_id))
            .unwrap_or(0)
    }

    pub fn get_total_lp_shares(env: Env, pool_id: u32) -> i128 {
        env.storage()
            .persistent()
            .get(&DataKey::LpTotalShares(pool_id))
            .unwrap_or(0)
    }

    pub fn get_lp_reward_config(env: Env) -> LpRewardConfig {
        LpRewardConfig {
            fee_allocation_bps: env
                .storage()
                .persistent()
                .get(&DataKey::LpFeeAllocationBps)
                .unwrap_or(0),
            stake_boost_bps: env
                .storage()
                .persistent()
                .get(&DataKey::LpStakeBoostBps)
                .unwrap_or(10_000),
        }
    }

    pub fn get_lp_stake(env: Env, pool_id: u32, user: Address) -> Option<LpStakeInfo> {
        env.storage()
            .persistent()
            .get(&DataKey::LpStake(pool_id, user))
    }

    pub fn distribute_lp_rewards(
        env: Env,
        caller: Address,
        pool_id: u32,
        amount: i128,
    ) -> Result<(), ContractError> {
        caller.require_auth();
        // #1620 — Admin flows that mutate market state are blocked while paused.
        Self::require_not_paused(&env)?;
        Self::require_treasury_recipient(&env, &caller)?;
        if amount <= 0 {
            return Err(ContractError::InvalidLpAmount);
        }
        let total_shares: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::LpTotalShares(pool_id))
            .unwrap_or(0);
        if total_shares == 0 {
            return Err(ContractError::InsufficientLpShares);
        }
        let token_address: Address = env
            .storage()
            .persistent()
            .get(&DataKey::Token)
            .ok_or(ContractError::NotInitialized)?;
        token::Client::new(&env, &token_address).transfer(
            &caller,
            env.current_contract_address(),
            &amount,
        );
        let scaled_amount = amount
            .checked_mul(LP_PRECISION)
            .ok_or(ContractError::PoolTotalOverflow)?;
        let dust: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::LpRewardDust(pool_id))
            .unwrap_or(0);
        let total_scaled = scaled_amount
            .checked_add(dust)
            .ok_or(ContractError::PoolTotalOverflow)?;
        let fee_per_share_delta = total_scaled / total_shares;
        let new_dust = total_scaled % total_shares;
        let current_fps: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::LpFeePerShare(pool_id))
            .unwrap_or(0);
        let new_fps = current_fps
            .checked_add(fee_per_share_delta)
            .ok_or(ContractError::PoolTotalOverflow)?;
        let reward_pool: i128 = env
            .storage()
            .persistent()
            .get(&DataKey::LpRewardPool(pool_id))
            .unwrap_or(0);
        let new_reward_pool = reward_pool
            .checked_add(amount)
            .ok_or(ContractError::PoolTotalOverflow)?;
        env.storage()
            .persistent()
            .set(&DataKey::LpFeePerShare(pool_id), &new_fps);
        env.storage()
            .persistent()
            .set(&DataKey::LpRewardPool(pool_id), &new_reward_pool);
        env.storage()
            .persistent()
            .set(&DataKey::LpRewardDust(pool_id), &new_dust);
        env.storage().persistent().extend_ttl(
            &DataKey::LpFeePerShare(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        env.storage().persistent().extend_ttl(
            &DataKey::LpRewardPool(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        env.storage().persistent().extend_ttl(
            &DataKey::LpRewardDust(pool_id),
            POOL_BUMP_THRESHOLD,
            POOL_BUMP_TARGET,
        );
        emit_lp_rewards_distributed(&env, pool_id, amount);
        Ok(())
    }

    /// #1444 — Internal staleness check. Returns `Ok(())` when the staleness
    /// check is disabled (threshold == 0). Returns `Err(StaleOraclePrice)`
    /// when the last `update_twap` exceeds the configured threshold.
    fn check_oracle_freshness(env: &Env, pool_id: u32) -> Result<(), ContractError> {
        let threshold: u64 = env
            .storage()
            .persistent()
            .get(&DataKey::StaleOracleThresholdSecs)
            .unwrap_or(DEFAULT_STALE_ORACLE_THRESHOLD_SECS);

        if threshold == 0 {
            return Ok(());
        }

        let last_updated: u64 = env
            .storage()
            .persistent()
            .get(&DataKey::OracleLastUpdated(pool_id))
            .unwrap_or(0);

        let now = env.ledger().timestamp();
        if last_updated == 0 || now.saturating_sub(last_updated) > threshold {
            return Err(ContractError::StaleOraclePrice);
        }

        Ok(())
    }
}
