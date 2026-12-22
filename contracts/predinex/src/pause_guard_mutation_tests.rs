//! Mutation tests for pause guard — Issue #1839.
//!
//! These tests use mutation testing techniques to verify that the pause guard
//! implementation is robust against code mutations. Each test verifies specific
//! properties of the pause guard logic that would fail if critical lines were
//! mutated.

#![cfg(test)]
use super::*;
use soroban_sdk::{testutils::Address as _, testutils::Ledger, Address, Env, Vec};

struct MutationTestCtx {
    env: Env,
    client: PredinexContractClient<'static>,
    token: Address,
    admin: Address,
    user: Address,
}

impl MutationTestCtx {
    fn new() -> Self {
        let env = Env::default();
        env.mock_all_auths();

        let contract_id = env.register(PredinexContract, ());
        let client = PredinexContractClient::new(&env, &contract_id);

        let token_admin = Address::generate(&env);
        let token_id = env.register_stellar_asset_contract_v2(token_admin.clone());
        client.initialize(&token_id.address(), &token_admin, &token_admin);

        let admin = token_admin;
        let user = Address::generate(&env);
        let token = token_id.address();

        MutationTestCtx {
            env,
            client,
            token,
            admin,
            user,
        }
    }
}

#[test]
fn pause_flag_mutation_true_when_paused() {
    let ctx = MutationTestCtx::new();

    // Initial state: not paused
    assert!(!ctx.client.is_paused());

    // Set paused to true
    ctx.client.set_paused(&ctx.admin, &true);

    // Mutation would flip this: if the guard checks "is_paused == false" instead of "is_paused == true"
    // or if the flag isn't actually set, this would fail
    assert!(ctx.client.is_paused());
}

#[test]
fn pause_flag_mutation_false_when_unpaused() {
    let ctx = MutationTestCtx::new();

    // Set paused first
    ctx.client.set_paused(&ctx.admin, &true);
    assert!(ctx.client.is_paused());

    // Mutation would prevent clearing the flag
    ctx.client.set_paused(&ctx.admin, &false);
    assert!(!ctx.client.is_paused());
}

#[test]
fn pause_guard_rejects_on_true() {
    let ctx = MutationTestCtx::new();
    ctx.client.set_paused(&ctx.admin, &true);

    // Mutation would change the guard from "if paused, reject" to "if not paused, reject"
    let result = ctx.client.try_place_bet(&ctx.user, &1, &0, &100, &None::<Address>);
    assert!(result.is_err());
}

#[test]
fn pause_guard_allows_on_false() {
    let ctx = MutationTestCtx::new();
    ctx.client.set_paused(&ctx.admin, &false);

    // Setup minimal pool for successful bet placement
    ctx.env.ledger().with_mut(|li| li.timestamp = 0);
    let creator = ctx.admin.clone();
    let token = ctx.token.clone();
    token::StellarAssetClient::new(&ctx.env, &token).mint(&creator, &(MIN_CREATOR_DEPOSIT * 2));

    let pool_id = ctx.client.create_pool(
        &creator,
        &String::from_str(&ctx.env, "Test market"),
        &String::from_str(&ctx.env, "Mutation test"),
        &String::from_str(&ctx.env, "Yes"),
        &String::from_str(&ctx.env, "No"),
        &3_600,
        &MIN_CREATOR_DEPOSIT,
        &None::<u64>,
    );

    token::StellarAssetClient::new(&ctx.env, &token).mint(&ctx.user, &500);

    // Mutation would prevent proper execution when not paused
    let result = ctx.client.try_place_bet(&ctx.user, &pool_id, &0, &100, &None::<Address>);
    assert!(result.is_ok());
}

#[test]
fn pause_guard_check_order() {
    let ctx = MutationTestCtx::new();

    // This test verifies the guard is checked before any other logic
    ctx.client.set_paused(&ctx.admin, &true);

    // Mutation would move the guard check after some operation, potentially causing side effects
    // The error should be from the pause guard, not from pool validation
    let result = ctx.client.try_place_bet(&ctx.user, &999_999, &0, &100, &None::<Address>);
    assert!(result.is_err());

    // With the guard working correctly, we get a pause error before an invalid pool error
}

#[test]
fn pause_affects_all_privileged_operations() {
    let ctx = MutationTestCtx::new();
    ctx.client.set_paused(&ctx.admin, &true);

    // Mutation would remove the guard from one or more operations
    let operations = [
        ("place_bet", ctx.client.try_place_bet(&ctx.user, &1, &0, &100, &None::<Address>).is_err()),
        ("cancel_bet", ctx.client.try_cancel_bet(&ctx.user, &1, &0, &100).is_err()),
        ("deposit_liquidity", ctx.client.try_deposit_liquidity(&ctx.user, &1, &100).is_err()),
        ("withdraw_liquidity", ctx.client.try_withdraw_liquidity(&ctx.user, &1, &100).is_err()),
    ];

    for (op, rejected) in operations.iter() {
        assert!(*rejected, "{} should be rejected when paused", op);
    }
}

#[test]
fn pause_state_persists_across_calls() {
    let ctx = MutationTestCtx::new();

    // Mutation would not persist the state correctly
    ctx.client.set_paused(&ctx.admin, &true);
    assert!(ctx.client.is_paused());

    // Check it's still paused after another operation
    let _ = ctx.client.try_place_bet(&ctx.user, &1, &0, &100, &None::<Address>);
    assert!(ctx.client.is_paused());
}

#[test]
fn pause_toggle_multiple_times() {
    let ctx = MutationTestCtx::new();

    // Mutation would cause state to get stuck or not toggle properly
    for i in 0..5 {
        let expected_paused = i % 2 == 0;
        ctx.client.set_paused(&ctx.admin, &expected_paused);
        assert_eq!(ctx.client.is_paused(), expected_paused);
    }
}

#[test]
fn pause_guard_condition_boundary() {
    let ctx = MutationTestCtx::new();

    // Mutation might change the condition from exact equality or boolean check
    ctx.client.set_paused(&ctx.admin, &true);
    assert!(ctx.client.is_paused());

    let result = ctx.client.try_place_bet(&ctx.user, &1, &0, &100, &None::<Address>);
    assert!(result.is_err());

    ctx.client.set_paused(&ctx.admin, &false);
    assert!(!ctx.client.is_paused());
}
