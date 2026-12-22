//! #1886 — Contract tests for pool stake cap enforcement and edge cases.
//!
//! Covers:
//! - Staking at exact remaining pool capacity (single-asset, multi-user,
//!   post-cancellation freed capacity, multi-asset, per-user position cap,
//!   and per-bet cap).
//! - Staking above the cap is rejected with explicit error-code assertions
//!   (`PoolSizeLimitExceeded = 46`, `ExposureLimitExceeded = 80`,
//!   `BetAboveMaxBet = 59`), leaving pool totals and balances untouched.
//! - Uncapped pool behavior (default `0` cap, explicit `0` disablement, and
//!   snapshot isolation across pools).
//! - Pool cap configuration validation (`set_circuit_breaker_config`,
//!   `set_pool_position_cap`, `set_pool_bet_limits`).

#![cfg(test)]

use super::*;
use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token, Address, Env, String, Vec as SorobanVec,
};

const UNIT: i128 = 1_000_000;

struct CapTestCtx<'a> {
    env: Env,
    client: PredinexContractClient<'a>,
    admin: Address,
    token_addr: Address,
    token_admin: token::StellarAssetClient<'a>,
    token_client: token::Client<'a>,
}

fn setup() -> CapTestCtx<'static> {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().with_mut(|li| li.timestamp = 1_700_000_000);

    let admin = Address::generate(&env);
    let token_asset = env.register_stellar_asset_contract_v2(admin.clone());
    let token_addr = token_asset.address();

    let contract_id = env.register(PredinexContract, ());
    let client: PredinexContractClient<'static> = PredinexContractClient::new(&env, &contract_id);
    client.initialize(&token_addr, &admin, &admin);
    // Keep fee at 0 so net staked totals match gross stake amounts cleanly
    // in exact-capacity assertions.
    client.set_protocol_fee(&admin, &0);

    let token_admin: token::StellarAssetClient<'static> =
        token::StellarAssetClient::new(&env, &token_addr);
    let token_client: token::Client<'static> = token::Client::new(&env, &token_addr);

    CapTestCtx {
        env,
        client,
        admin,
        token_addr,
        token_admin,
        token_client,
    }
}

fn create_pool(ctx: &CapTestCtx<'_>) -> u32 {
    let creator = Address::generate(&ctx.env);
    ctx.token_admin.mint(&creator, &(MIN_CREATOR_DEPOSIT * 2));
    ctx.client.create_pool(
        &creator,
        &String::from_str(&ctx.env, "Pool Stake Cap Market"),
        &String::from_str(&ctx.env, "Testing pool stake cap enforcement"),
        &String::from_str(&ctx.env, "Yes"),
        &String::from_str(&ctx.env, "No"),
        &3_600,
        &MIN_CREATOR_DEPOSIT,
        &None::<u64>,
    )
}

fn fund_user(ctx: &CapTestCtx<'_>, amount: i128) -> Address {
    let user = Address::generate(&ctx.env);
    ctx.token_admin.mint(&user, &amount);
    user
}

// ── Exact remaining capacity ─────────────────────────────────────────────────

#[test]
fn stake_accepted_at_exact_remaining_pool_capacity() {
    let ctx = setup();
    let cap = 5 * UNIT;
    ctx.client
        .set_circuit_breaker_config(&ctx.admin, &cap, &0, &0);

    let pool_id = create_pool(&ctx);
    let user_a = fund_user(&ctx, 10 * UNIT);
    let user_b = fund_user(&ctx, 10 * UNIT);

    // First stake leaves 2 * UNIT remaining capacity.
    let first_stake = 3 * UNIT;
    ctx.client
        .place_bet(&user_a, &pool_id, &0, &first_stake, &None::<Address>);

    let remaining = cap - first_stake;
    assert_eq!(remaining, 2 * UNIT);

    // Second stake consumes the exact remaining capacity.
    let res = ctx
        .client
        .try_place_bet(&user_b, &pool_id, &1, &remaining, &None::<Address>);
    assert_eq!(res, Ok(Ok(())));

    let pool = ctx.client.get_pool(&pool_id).unwrap();
    assert_eq!(pool.total_a, first_stake);
    assert_eq!(pool.total_b, remaining);
    assert_eq!(pool.total_a + pool.total_b, cap);
}

#[test]
fn single_stake_equal_to_full_pool_cap_is_accepted() {
    let ctx = setup();
    let cap = 4 * UNIT;
    ctx.client
        .set_circuit_breaker_config(&ctx.admin, &cap, &0, &0);

    let pool_id = create_pool(&ctx);
    let user = fund_user(&ctx, cap * 2);

    let res = ctx
        .client
        .try_place_bet(&user, &pool_id, &0, &cap, &None::<Address>);
    assert_eq!(res, Ok(Ok(())));

    let pool = ctx.client.get_pool(&pool_id).unwrap();
    assert_eq!(pool.total_a, cap);
    assert_eq!(pool.total_b, 0);
}

#[test]
fn freed_capacity_after_cancel_allows_staking_up_to_exact_cap_again() {
    let ctx = setup();
    let cap = 4 * UNIT;
    ctx.client
        .set_circuit_breaker_config(&ctx.admin, &cap, &0, &0);

    let pool_id = create_pool(&ctx);
    let user_a = fund_user(&ctx, cap * 2);
    let user_b = fund_user(&ctx, cap * 2);

    // Fill the pool completely.
    ctx.client
        .place_bet(&user_a, &pool_id, &0, &cap, &None::<Address>);

    // Pool is full -> next stake is rejected.
    assert_eq!(
        ctx.client
            .try_place_bet(&user_b, &pool_id, &1, &UNIT, &None::<Address>),
        Err(Ok(ContractError::PoolSizeLimitExceeded))
    );

    // Cancel part of user_a's stake, freeing UNIT of capacity.
    ctx.client.cancel_bet(&user_a, &pool_id, &0, &UNIT);

    // Over freed capacity is still rejected.
    assert_eq!(
        ctx.client
            .try_place_bet(&user_b, &pool_id, &1, &(UNIT + 1), &None::<Address>),
        Err(Ok(ContractError::PoolSizeLimitExceeded))
    );

    // Exact freed remaining capacity is accepted.
    assert_eq!(
        ctx.client
            .try_place_bet(&user_b, &pool_id, &1, &UNIT, &None::<Address>),
        Ok(Ok(()))
    );

    let pool = ctx.client.get_pool(&pool_id).unwrap();
    assert_eq!(pool.total_a + pool.total_b, cap);
}

// ── Over-cap rejection & error codes ─────────────────────────────────────────

#[test]
fn stake_exceeding_remaining_pool_cap_by_one_stroop_rejected_with_error_code() {
    let ctx = setup();
    let cap = 3 * UNIT;
    ctx.client
        .set_circuit_breaker_config(&ctx.admin, &cap, &0, &0);

    let pool_id = create_pool(&ctx);
    let user_a = fund_user(&ctx, 10 * UNIT);
    let user_b = fund_user(&ctx, 10 * UNIT);

    ctx.client
        .place_bet(&user_a, &pool_id, &0, &(2 * UNIT), &None::<Address>);

    let balance_before = ctx.token_client.balance(&user_b);
    let over_cap = UNIT + 1;

    let res = ctx
        .client
        .try_place_bet(&user_b, &pool_id, &1, &over_cap, &None::<Address>);
    assert_eq!(res, Err(Ok(ContractError::PoolSizeLimitExceeded)));
    assert_eq!(ContractError::PoolSizeLimitExceeded as u32, 46);

    // Rejected stake must not mutate pool totals or user balance.
    let pool = ctx.client.get_pool(&pool_id).unwrap();
    assert_eq!(pool.total_a, 2 * UNIT);
    assert_eq!(pool.total_b, 0);
    assert_eq!(ctx.token_client.balance(&user_b), balance_before);
}

#[test]
fn stake_when_pool_already_at_exact_cap_is_rejected() {
    let ctx = setup();
    let cap = 2 * UNIT;
    ctx.client
        .set_circuit_breaker_config(&ctx.admin, &cap, &0, &0);

    let pool_id = create_pool(&ctx);
    let user_a = fund_user(&ctx, 10 * UNIT);
    let user_b = fund_user(&ctx, 10 * UNIT);

    ctx.client
        .place_bet(&user_a, &pool_id, &0, &cap, &None::<Address>);

    let res = ctx
        .client
        .try_place_bet(&user_b, &pool_id, &1, &MIN_BET_AMOUNT, &None::<Address>);
    assert_eq!(res, Err(Ok(ContractError::PoolSizeLimitExceeded)));
    assert_eq!(ContractError::PoolSizeLimitExceeded as u32, 46);
}

#[test]
fn referral_stake_over_pool_cap_is_rejected_with_pool_size_limit_exceeded() {
    let ctx = setup();
    let cap = 2 * UNIT;
    ctx.client
        .set_circuit_breaker_config(&ctx.admin, &cap, &0, &0);

    let pool_id = create_pool(&ctx);
    let user = fund_user(&ctx, 10 * UNIT);
    let referrer = Address::generate(&ctx.env);

    let res =
        ctx.client
            .try_place_bet_with_referral(&user, &pool_id, &0, &(cap + 1), &referrer);
    assert_eq!(res, Err(Ok(ContractError::PoolSizeLimitExceeded)));
    assert_eq!(ContractError::PoolSizeLimitExceeded as u32, 46);

    // Exact cap with referral succeeds.
    assert_eq!(
        ctx.client
            .try_place_bet_with_referral(&user, &pool_id, &0, &cap, &referrer),
        Ok(Ok(()))
    );
}

#[test]
fn multi_asset_pool_enforces_exact_and_over_cap() {
    let ctx = setup();
    let cap = 3 * UNIT;
    ctx.client
        .set_circuit_breaker_config(&ctx.admin, &cap, &0, &0);

    // Register a 1:1 allowed token alongside the base token.
    let alt_token_admin = Address::generate(&ctx.env);
    let alt_token = ctx
        .env
        .register_stellar_asset_contract_v2(alt_token_admin);
    let alt_addr = alt_token.address();
    ctx.client
        .set_token_exchange_rate(&ctx.admin, &ctx.token_addr, &10_000);
    ctx.client
        .set_token_exchange_rate(&ctx.admin, &alt_addr, &10_000);

    let creator = Address::generate(&ctx.env);
    ctx.token_admin.mint(&creator, &(MIN_CREATOR_DEPOSIT * 2));
    let mut outcomes = SorobanVec::new(&ctx.env);
    outcomes.push_back(String::from_str(&ctx.env, "Yes"));
    outcomes.push_back(String::from_str(&ctx.env, "No"));
    let mut allowed = SorobanVec::new(&ctx.env);
    allowed.push_back(ctx.token_addr.clone());
    allowed.push_back(alt_addr.clone());

    let pool_id = ctx.client.create_multi_asset_pool(
        &creator,
        &String::from_str(&ctx.env, "Multi-asset cap"),
        &String::from_str(&ctx.env, "Multi-asset cap test"),
        &outcomes,
        &3_600,
        &allowed,
        &None::<String>,
        &MIN_CREATOR_DEPOSIT,
        &None::<u64>,
    );

    let user_a = fund_user(&ctx, 10 * UNIT);
    let user_b = Address::generate(&ctx.env);
    token::StellarAssetClient::new(&ctx.env, &alt_addr).mint(&user_b, &(10 * UNIT));

    // Stake 2 * UNIT using base token, leaving 1 * UNIT.
    ctx.client.place_multi_asset_bet(
        &user_a,
        &pool_id,
        &0,
        &(2 * UNIT),
        &ctx.token_addr,
        &None::<Address>,
    );

    // Over remaining capacity with alt token is rejected.
    assert_eq!(
        ctx.client.try_place_multi_asset_bet(
            &user_b,
            &pool_id,
            &1,
            &(UNIT + 1),
            &alt_addr,
            &None::<Address>,
        ),
        Err(Ok(ContractError::PoolSizeLimitExceeded))
    );
    assert_eq!(ContractError::PoolSizeLimitExceeded as u32, 46);

    // Exact remaining capacity with alt token succeeds.
    assert_eq!(
        ctx.client.try_place_multi_asset_bet(
            &user_b,
            &pool_id,
            &1,
            &UNIT,
            &alt_addr,
            &None::<Address>,
        ),
        Ok(Ok(()))
    );
}

#[test]
fn per_user_position_cap_and_per_bet_cap_assert_exact_error_codes() {
    let ctx = setup();
    let pool_id = create_pool(&ctx);

    let position_cap = 3 * UNIT;
    let max_single_bet = 2 * UNIT;
    ctx.client
        .set_pool_position_cap(&ctx.admin, &pool_id, &position_cap);
    ctx.client
        .set_pool_bet_limits(&ctx.admin, &pool_id, &UNIT, &max_single_bet);

    let user = fund_user(&ctx, 20 * UNIT);

    // Single bet over max_bet rejected with BetAboveMaxBet (59).
    assert_eq!(
        ctx.client.try_place_bet(
            &user,
            &pool_id,
            &0,
            &(max_single_bet + 1),
            &None::<Address>,
        ),
        Err(Ok(ContractError::BetAboveMaxBet))
    );
    assert_eq!(ContractError::BetAboveMaxBet as u32, 59);

    // First bet at max_single_bet leaves UNIT remaining in position cap.
    ctx.client
        .place_bet(&user, &pool_id, &0, &max_single_bet, &None::<Address>);

    // Cumulative bet exceeding position_cap rejected with ExposureLimitExceeded (80).
    assert_eq!(
        ctx.client
            .try_place_bet(&user, &pool_id, &1, &(UNIT + 1), &None::<Address>),
        Err(Ok(ContractError::ExposureLimitExceeded))
    );
    assert_eq!(ContractError::ExposureLimitExceeded as u32, 80);

    // Exact remaining position capacity succeeds.
    assert_eq!(
        ctx.client
            .try_place_bet(&user, &pool_id, &1, &UNIT, &None::<Address>),
        Ok(Ok(()))
    );
}

// ── Uncapped pool behavior ───────────────────────────────────────────────────

#[test]
fn uncapped_pool_default_accepts_large_cumulative_stakes() {
    let ctx = setup();
    let cfg = ctx.client.get_circuit_breaker_config();
    assert_eq!(cfg.max_pool_size, 0);

    let pool_id = create_pool(&ctx);
    assert_eq!(ctx.client.get_pool_position_cap(&pool_id), 0);

    let huge_stake = 1_000 * UNIT;
    let user_a = fund_user(&ctx, huge_stake);
    let user_b = fund_user(&ctx, huge_stake);

    ctx.client
        .place_bet(&user_a, &pool_id, &0, &huge_stake, &None::<Address>);
    ctx.client
        .place_bet(&user_b, &pool_id, &1, &huge_stake, &None::<Address>);

    let pool = ctx.client.get_pool(&pool_id).unwrap();
    assert_eq!(pool.total_a, huge_stake);
    assert_eq!(pool.total_b, huge_stake);
}

#[test]
fn setting_caps_to_zero_restores_uncapped_behavior() {
    let ctx = setup();

    // Start with a tight cap, create pool_capped (which snapshots the cap).
    let cap = 2 * UNIT;
    ctx.client
        .set_circuit_breaker_config(&ctx.admin, &cap, &0, &0);
    let pool_capped = create_pool(&ctx);

    // Disable global pool cap (0 = uncapped) and create a new pool.
    ctx.client
        .set_circuit_breaker_config(&ctx.admin, &0, &0, &0);
    let pool_uncapped = create_pool(&ctx);

    let user = fund_user(&ctx, 20 * UNIT);

    // Newly created pool under max_pool_size == 0 is uncapped.
    assert_eq!(
        ctx.client
            .try_place_bet(&user, &pool_uncapped, &0, &(10 * UNIT), &None::<Address>),
        Ok(Ok(()))
    );

    // Pool created while cap was active retains its snapshotted cap.
    assert_eq!(
        ctx.client
            .try_place_bet(&user, &pool_capped, &0, &(cap + 1), &None::<Address>),
        Err(Ok(ContractError::PoolSizeLimitExceeded))
    );

    // Position cap and per-bet max cap can also be set to 0 to uncap an existing pool.
    ctx.client
        .set_pool_position_cap(&ctx.admin, &pool_uncapped, &UNIT);
    ctx.client
        .set_pool_bet_limits(&ctx.admin, &pool_uncapped, &0, &UNIT);

    assert_eq!(
        ctx.client
            .try_place_bet(&user, &pool_uncapped, &0, &(2 * UNIT), &None::<Address>),
        Err(Ok(ContractError::BetAboveMaxBet))
    );

    // Clear both per-pool caps by setting them to 0.
    ctx.client
        .set_pool_position_cap(&ctx.admin, &pool_uncapped, &0);
    ctx.client
        .set_pool_bet_limits(&ctx.admin, &pool_uncapped, &0, &0);

    assert_eq!(
        ctx.client
            .try_place_bet(&user, &pool_uncapped, &0, &(5 * UNIT), &None::<Address>),
        Ok(Ok(()))
    );
}

// ── Cap configuration validation ─────────────────────────────────────────────

#[test]
fn circuit_breaker_cap_configuration_validation() {
    let ctx = setup();
    let non_admin = Address::generate(&ctx.env);

    // Non-treasury caller rejected.
    assert_eq!(
        ctx.client
            .try_set_circuit_breaker_config(&non_admin, &1_000, &0, &0),
        Err(Ok(ContractError::Unauthorized))
    );

    // Negative max_pool_size rejected.
    assert_eq!(
        ctx.client
            .try_set_circuit_breaker_config(&ctx.admin, &-1, &0, &0),
        Err(Ok(ContractError::InvalidBetAmount))
    );

    // Negative large_pool_threshold rejected.
    assert_eq!(
        ctx.client
            .try_set_circuit_breaker_config(&ctx.admin, &0, &-1, &60),
        Err(Ok(ContractError::InvalidBetAmount))
    );

    // Positive threshold with zero cooling period rejected.
    assert_eq!(
        ctx.client
            .try_set_circuit_breaker_config(&ctx.admin, &1_000, &500, &0),
        Err(Ok(ContractError::InvalidCoolingPeriod))
    );

    // Non-zero max_pool_size smaller than large_pool_threshold rejected.
    assert_eq!(
        ctx.client
            .try_set_circuit_breaker_config(&ctx.admin, &500, &1_000, &60),
        Err(Ok(ContractError::InvalidBetAmount))
    );

    // Equal max_pool_size and threshold with non-zero cooling succeeds.
    assert_eq!(
        ctx.client
            .try_set_circuit_breaker_config(&ctx.admin, &1_000, &1_000, &60),
        Ok(Ok(()))
    );
    let cfg = ctx.client.get_circuit_breaker_config();
    assert_eq!(cfg.max_pool_size, 1_000);
    assert_eq!(cfg.large_pool_threshold, 1_000);
    assert_eq!(cfg.cooling_period_secs, 60);

    // Uncapped (0) max_pool_size with positive cooling threshold succeeds.
    assert_eq!(
        ctx.client
            .try_set_circuit_breaker_config(&ctx.admin, &0, &1_000, &60),
        Ok(Ok(()))
    );
    assert_eq!(ctx.client.get_circuit_breaker_config().max_pool_size, 0);
}

#[test]
fn pool_position_cap_and_bet_limits_configuration_validation() {
    let ctx = setup();
    let pool_id = create_pool(&ctx);
    let non_admin = Address::generate(&ctx.env);

    // set_pool_position_cap validation
    assert_eq!(
        ctx.client
            .try_set_pool_position_cap(&non_admin, &pool_id, &500),
        Err(Ok(ContractError::Unauthorized))
    );
    assert_eq!(
        ctx.client
            .try_set_pool_position_cap(&ctx.admin, &999, &500),
        Err(Ok(ContractError::PoolNotFound))
    );
    assert_eq!(
        ctx.client
            .try_set_pool_position_cap(&ctx.admin, &pool_id, &-5),
        Err(Ok(ContractError::InvalidBetAmount))
    );
    assert_eq!(
        ctx.client
            .try_set_pool_position_cap(&ctx.admin, &pool_id, &5_000_000),
        Ok(Ok(()))
    );
    assert_eq!(ctx.client.get_pool_position_cap(&pool_id), 5_000_000);

    // set_pool_bet_limits validation
    assert_eq!(
        ctx.client
            .try_set_pool_bet_limits(&non_admin, &pool_id, &0, &500),
        Err(Ok(ContractError::Unauthorized))
    );
    assert_eq!(
        ctx.client
            .try_set_pool_bet_limits(&ctx.admin, &999, &0, &500),
        Err(Ok(ContractError::PoolNotFound))
    );
    assert_eq!(
        ctx.client
            .try_set_pool_bet_limits(&ctx.admin, &pool_id, &-1, &500),
        Err(Ok(ContractError::InvalidBetAmount))
    );
    assert_eq!(
        ctx.client
            .try_set_pool_bet_limits(&ctx.admin, &pool_id, &0, &-1),
        Err(Ok(ContractError::InvalidBetAmount))
    );
    // max_bet > 0 must be >= min_bet
    assert_eq!(
        ctx.client
            .try_set_pool_bet_limits(&ctx.admin, &pool_id, &1_000, &500),
        Err(Ok(ContractError::InvalidBetAmount))
    );
    // max_bet == 0 (uncapped) is valid even when min_bet > 0
    assert_eq!(
        ctx.client
            .try_set_pool_bet_limits(&ctx.admin, &pool_id, &1_000, &0),
        Ok(Ok(()))
    );
    let limits = ctx.client.get_pool_bet_limits(&pool_id).unwrap();
    assert_eq!(limits.min_bet, 1_000);
    assert_eq!(limits.max_bet, 0);
}
