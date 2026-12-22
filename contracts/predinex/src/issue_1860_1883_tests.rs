//! #1860 / #1883 — Focused tests for explicit `pool_disputed` event payload
//! and configurable per-pool maximum total stake cap.

#![cfg(test)]
extern crate std;

use super::*;
use soroban_sdk::{
    testutils::{Address as _, Events as _, Ledger as _},
    Address, Env, IntoVal, String as SString, Symbol, TryFromVal,
};

fn setup() -> (Env, PredinexContractClient<'static>, Address, Address) {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(admin.clone())
        .address();
    let contract_id = env.register(PredinexContract, ());
    let client: PredinexContractClient<'static> = PredinexContractClient::new(&env, &contract_id);
    client.initialize(&token, &admin, &admin);
    (env, client, token, admin)
}

fn mint_tokens(env: &Env, token: &Address, to: &Address, amount: i128) {
    soroban_sdk::token::StellarAssetClient::new(env, token).mint(to, &amount);
}

#[test]
fn test_max_stake_cap_enforced_and_unchanged_when_unset() {
    let (env, client, token, _admin) = setup();
    let creator = Address::generate(&env);
    let bettor_a = Address::generate(&env);
    let bettor_b = Address::generate(&env);

    mint_tokens(&env, &token, &creator, MIN_CREATOR_DEPOSIT * 10);
    mint_tokens(&env, &token, &bettor_a, 100_000_000);
    mint_tokens(&env, &token, &bettor_b, 100_000_000);

    let cap: i128 = 2_000_000;
    let capped_pool = client.create_pool_with_max_stake(
        &creator,
        &SString::from_str(&env, "Capped Market"),
        &SString::from_str(&env, "Desc"),
        &SString::from_str(&env, "Yes"),
        &SString::from_str(&env, "No"),
        &3600,
        &MIN_CREATOR_DEPOSIT,
        &None::<u64>,
        &Some(cap),
    );

    assert_eq!(client.get_pool_max_stake(&capped_pool), Some(cap));

    // Bet within cap succeeds
    client.place_bet(&bettor_a, &capped_pool, &0, &1_500_000, &None);
    let status = client.get_pool_stake_status(&capped_pool);
    assert_eq!(status.pool_id, capped_pool);
    assert_eq!(status.max_stake, Some(cap));
    assert!(status.current_total > 0 && status.current_total <= cap);

    // Bet exceeding cap fails with PoolMaxStakeExceeded
    let err = client.try_place_bet(&bettor_b, &capped_pool, &1, &1_000_000, &None);
    assert_eq!(err, Err(Ok(ContractError::PoolMaxStakeExceeded)));

    // Invalid cap (0 or negative) is rejected
    let invalid_err = client.try_set_pool_max_stake(&creator, &capped_pool, &Some(0));
    assert_eq!(invalid_err, Err(Ok(ContractError::InvalidMaxStake)));

    // Clearing the cap allows the bet to proceed
    client.set_pool_max_stake(&creator, &capped_pool, &None);
    assert_eq!(client.get_pool_max_stake(&capped_pool), None);
    client.place_bet(&bettor_b, &capped_pool, &1, &1_000_000, &None);

    // Pool created without cap remains uncapped
    let uncapped_pool = client.create_pool(
        &creator,
        &SString::from_str(&env, "Uncapped Market"),
        &SString::from_str(&env, "Desc"),
        &SString::from_str(&env, "Yes"),
        &SString::from_str(&env, "No"),
        &3600,
        &MIN_CREATOR_DEPOSIT,
        &None::<u64>,
    );
    assert_eq!(client.get_pool_max_stake(&uncapped_pool), None);
    client.place_bet(&bettor_a, &uncapped_pool, &0, &5_000_000, &None);
}

#[test]
fn test_pool_disputed_event_emitted_only_on_dispute() {
    let (env, client, token, admin) = setup();
    let creator = Address::generate(&env);
    let bettor_a = Address::generate(&env);
    let bettor_b = Address::generate(&env);
    let freeze_admin = Address::generate(&env);

    client.set_freeze_admin(&admin, &freeze_admin);
    mint_tokens(&env, &token, &creator, MIN_CREATOR_DEPOSIT * 10);
    mint_tokens(&env, &token, &bettor_a, 10_000_000);
    mint_tokens(&env, &token, &bettor_b, 10_000_000);

    let pool_id = client.create_pool(
        &creator,
        &SString::from_str(&env, "Dispute Event Market"),
        &SString::from_str(&env, "Desc"),
        &SString::from_str(&env, "Yes"),
        &SString::from_str(&env, "No"),
        &3600,
        &MIN_CREATOR_DEPOSIT,
        &None::<u64>,
    );

    client.place_bet(&bettor_a, &pool_id, &0, &1_000_000, &None);
    client.place_bet(&bettor_b, &pool_id, &1, &1_000_000, &None);

    // Advance past expiry and settle normally
    env.ledger().with_mut(|li| {
        li.timestamp += 3601;
        li.sequence_number = 42;
    });
    client.settle_pool(&creator, &pool_id, &0);

    let disputed_sym = Symbol::new(&env, "pool_disputed");
    let settled_events = env.events().all();
    let mut dispute_count_before = 0usize;
    for i in 0..settled_events.len() {
        let e = &settled_events[i];
        if e.1.first() == Some(disputed_sym.clone().into_val(&env)) {
            dispute_count_before += 1;
        }
    }
    assert_eq!(dispute_count_before, 0);

    // Dispute the settled pool and verify PoolDisputedEvent payload
    env.ledger().with_mut(|li| {
        li.timestamp += 10;
        li.sequence_number = 99;
    });
    let expected_ts = env.ledger().timestamp();
    client.dispute_pool(&freeze_admin, &pool_id);

    let events_after = env.events().all();
    let mut matching = std::vec::Vec::new();
    for i in 0..events_after.len() {
        let e = &events_after[i];
        if e.1.first() == Some(disputed_sym.clone().into_val(&env)) {
            matching.push(PoolDisputedEvent::try_from_val(&env, &e.2).unwrap());
        }
    }
    assert_eq!(matching.len(), 1);

    let payload = &matching[0];
    assert_eq!(payload.pool_id, pool_id);
    assert_eq!(payload.disputer, freeze_admin);
    assert_eq!(payload.disputed_outcome, 0);
    assert_eq!(payload.timestamp, expected_ts);
    assert_eq!(payload.ledger_sequence, 99);
}
