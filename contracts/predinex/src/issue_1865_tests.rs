//! #1865 — Contract-level regression coverage for the dispute path.
//!
//! Locks down the observable contract contract with off-chain indexers:
//! a successful dispute emits exactly one `pool_disputed` event (plus one
//! `resolution_challenged` event for pending resolutions), rejected attempts
//! emit no dispute events, and the unchallenged resolution path emits none.

#![cfg(test)]
extern crate std;

use super::*;
use soroban_sdk::{
    testutils::{Address as _, Events, Ledger},
    Address, Env, String, Symbol, Val,
};
use std::vec::Vec as StdVec;

const DISPUTE_WINDOW: u64 = 3_600;
const SETTLEMENT_TIME: u64 = 3_601;

struct DisputeFixture<'a> {
    env: Env,
    client: PredinexContractClient<'a>,
    admin: Address,
    freeze_admin: Address,
    bettor: Address,
    token: Address,
    pool_id: u32,
}

fn setup(window_secs: u64) -> DisputeFixture<'static> {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register(PredinexContract, ());
    let client: PredinexContractClient<'static> = PredinexContractClient::new(&env, &contract_id);
    let admin = Address::generate(&env);
    let freeze_admin = Address::generate(&env);
    let token_admin = Address::generate(&env);
    let token_id = env.register_stellar_asset_contract_v2(token_admin.clone());
    client.initialize(&token_id.address(), &admin, &admin);

    let creator = Address::generate(&env);
    token::StellarAssetClient::new(&env, &token_id.address())
        .mint(&creator, &(MIN_CREATOR_DEPOSIT * 10));
    let pool_id = client.create_pool(
        &creator,
        &String::from_str(&env, "Dispute regression pool"),
        &String::from_str(&env, "Structured dispute event checks"),
        &String::from_str(&env, "Yes"),
        &String::from_str(&env, "No"),
        &3_600,
        &MIN_CREATOR_DEPOSIT,
        &None::<u64>,
    );

    client.set_freeze_admin(&admin, &freeze_admin);
    client.set_dispute_window(&admin, &window_secs);

    let bettor = Address::generate(&env);
    token::StellarAssetClient::new(&env, &token_id.address()).mint(&bettor, &10_000);
    client.place_bet(&bettor, &pool_id, &0, &1_000, &None::<Address>);

    env.ledger().with_mut(|l| l.timestamp = SETTLEMENT_TIME);
    client.settle_pool(&admin, &pool_id, &0);

    DisputeFixture {
        env,
        client,
        admin,
        freeze_admin,
        bettor,
        token: token_id.address(),
        pool_id,
    }
}

fn xdr_topic_val(env: &Env, event: &soroban_sdk::xdr::ContractEvent, i: usize) -> Val {
    match &event.body {
        soroban_sdk::xdr::ContractEventBody::V0(v0) => <Val as soroban_sdk::TryFromVal<
            Env,
            soroban_sdk::xdr::ScVal,
        >>::try_from_val(env, &v0.topics[i])
        .unwrap(),
    }
}

fn xdr_data_val(env: &Env, event: &soroban_sdk::xdr::ContractEvent) -> Val {
    match &event.body {
        soroban_sdk::xdr::ContractEventBody::V0(v0) => <Val as soroban_sdk::TryFromVal<
            Env,
            soroban_sdk::xdr::ScVal,
        >>::try_from_val(env, &v0.data)
        .unwrap(),
    }
}

fn event_name(env: &Env, event: &soroban_sdk::xdr::ContractEvent) -> Option<Symbol> {
    match &event.body {
        soroban_sdk::xdr::ContractEventBody::V0(v0) if !v0.topics.is_empty() => {
            let val = <Val as soroban_sdk::TryFromVal<Env, soroban_sdk::xdr::ScVal>>::try_from_val(
                env, &v0.topics[0],
            )
            .ok()?;
            <Symbol as soroban_sdk::TryFromVal<Env, Val>>::try_from_val(env, &val).ok()
        }
        _ => None,
    }
}

/// All events from the most recent top-level invocation whose first topic is
/// `name`. The Soroban test host only retains the latest invocation's events.
fn events_named(env: &Env, name: &str) -> StdVec<soroban_sdk::xdr::ContractEvent> {
    let target = Symbol::new(env, name);
    let events = env.events().all();
    events
        .events()
        .iter()
        .filter(|event| event_name(env, event) == Some(target.clone()))
        .cloned()
        .collect()
}

fn assert_no_dispute_events(env: &Env) {
    assert!(
        events_named(env, "pool_disputed").is_empty(),
        "pool_disputed must not be emitted by this path"
    );
    assert!(
        events_named(env, "resolution_challenged").is_empty(),
        "resolution_challenged must not be emitted by this path"
    );
}

fn topic_u32(env: &Env, event: &soroban_sdk::xdr::ContractEvent, index: usize) -> u32 {
    soroban_sdk::TryFromVal::try_from_val(env, &xdr_topic_val(env, event, index)).unwrap()
}

fn count_lifecycle_actions(env: &Env, action: &str) -> usize {
    events_named(env, "market_lifecycle")
        .iter()
        .filter(|event| {
            let emitted: Symbol =
                soroban_sdk::TryFromVal::try_from_val(env, &xdr_topic_val(env, event, 3)).unwrap();
            emitted == Symbol::new(env, action)
        })
        .count()
}

#[test]
fn successful_dispute_emits_one_event_per_transition_with_pool_metadata() {
    let d = setup(DISPUTE_WINDOW);

    // Dispute a `ResolutionPending` pool inside its window.
    d.env.ledger().with_mut(|l| l.timestamp = SETTLEMENT_TIME + 100);
    d.client.dispute_pool(&d.freeze_admin, &d.pool_id);

    assert_eq!(
        d.client.get_pool(&d.pool_id).unwrap().status,
        PoolStatus::Disputed
    );

    let dispute_events = events_named(&d.env, "pool_disputed");
    assert_eq!(
        dispute_events.len(),
        1,
        "a transition into Disputed must emit pool_disputed exactly once"
    );
    let event = &dispute_events[0];
    let version: Symbol =
        soroban_sdk::TryFromVal::try_from_val(&d.env, &xdr_topic_val(&d.env, event, 1)).unwrap();
    assert_eq!(version, Symbol::new(&d.env, EVENT_SCHEMA_VERSION));
    assert_eq!(topic_u32(&d.env, event, 2), d.pool_id);

    let payload: soroban_sdk::Vec<Val> =
        soroban_sdk::TryFromVal::try_from_val(&d.env, &xdr_data_val(&d.env, event)).unwrap();
    let actor: Address =
        soroban_sdk::TryFromVal::try_from_val(&d.env, &payload.get(0).unwrap()).unwrap();
    let outcome: u32 =
        soroban_sdk::TryFromVal::try_from_val(&d.env, &payload.get(1).unwrap()).unwrap();
    assert_eq!(actor, d.freeze_admin);
    assert_eq!(outcome, 0);
    assert_eq!(d.client.get_disputed_outcome(&d.pool_id), Some(0));

    // A challenge against a pending resolution is a separate, single event and
    // must carry the same pool id and challenge metadata used by the runbook.
    let challenge_events = events_named(&d.env, "resolution_challenged");
    assert_eq!(challenge_events.len(), 1);
    let challenge_event = &challenge_events[0];
    assert_eq!(topic_u32(&d.env, challenge_event, 2), d.pool_id);
    let payload: ResolutionChallengedEvent =
        soroban_sdk::TryFromVal::try_from_val(&d.env, &xdr_data_val(&d.env, challenge_event))
            .unwrap();
    assert_eq!(payload.pool_id, d.pool_id);
    assert_eq!(payload.challenger, d.freeze_admin);
    assert_eq!(payload.disputed_outcome, 0);
    assert_eq!(payload.timestamp, SETTLEMENT_TIME + 100);

    assert_eq!(count_lifecycle_actions(&d.env, "disputed"), 1);
}

#[test]
fn duplicate_dispute_is_rejected_without_a_second_event() {
    let d = setup(DISPUTE_WINDOW);
    d.env.ledger().with_mut(|l| l.timestamp = SETTLEMENT_TIME + 100);
    d.client.dispute_pool(&d.freeze_admin, &d.pool_id);
    assert_eq!(events_named(&d.env, "pool_disputed").len(), 1);

    let duplicate = d.client.try_dispute_pool(&d.freeze_admin, &d.pool_id);
    assert_eq!(duplicate, Err(Ok(ContractError::PoolIsDisputed)));

    assert_no_dispute_events(&d.env);
    assert_eq!(count_lifecycle_actions(&d.env, "disputed"), 0);
    assert_eq!(
        d.client.get_pool(&d.pool_id).unwrap().status,
        PoolStatus::Disputed
    );
    assert_eq!(d.client.get_pool_challenges(&d.pool_id).len(), 1);
}

#[test]
fn invalid_dispute_attempts_are_rejected_without_events() {
    // Open pool: no resolution exists to challenge.
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register(PredinexContract, ());
    let client = PredinexContractClient::new(&env, &contract_id);
    let admin = Address::generate(&env);
    let freeze_admin = Address::generate(&env);
    let token_admin = Address::generate(&env);
    let token_id = env.register_stellar_asset_contract_v2(token_admin);
    client.initialize(&token_id.address(), &admin, &admin);
    let creator = Address::generate(&env);
    token::StellarAssetClient::new(&env, &token_id.address())
        .mint(&creator, &(MIN_CREATOR_DEPOSIT * 10));
    let open_pool = client.create_pool(
        &creator,
        &String::from_str(&env, "Still open"),
        &String::from_str(&env, "No settlement yet"),
        &String::from_str(&env, "Yes"),
        &String::from_str(&env, "No"),
        &3_600,
        &MIN_CREATOR_DEPOSIT,
        &None::<u64>,
    );
    client.set_freeze_admin(&admin, &freeze_admin);
    assert_eq!(
        client.try_dispute_pool(&freeze_admin, &open_pool),
        Err(Ok(ContractError::PoolMustBeSettledToDispute))
    );
    assert_no_dispute_events(&env);

    // Expired dispute window.
    let expired = setup(100);
    expired
        .env
        .ledger()
        .with_mut(|l| l.timestamp = SETTLEMENT_TIME + 101);
    assert_eq!(
        expired
            .client
            .try_dispute_pool(&expired.freeze_admin, &expired.pool_id),
        Err(Ok(ContractError::DisputeWindowExpired))
    );
    assert_no_dispute_events(&expired.env);

    // Frozen pools cannot be disputed until they are unfrozen.
    let frozen = setup(DISPUTE_WINDOW);
    frozen.client.freeze_pool(&frozen.admin, &frozen.pool_id);
    assert_eq!(
        frozen
            .client
            .try_dispute_pool(&frozen.freeze_admin, &frozen.pool_id),
        Err(Ok(ContractError::PoolIsFrozen))
    );
    assert_no_dispute_events(&frozen.env);

    // Only the configured freeze admin can open a dispute.
    let unauthorized = setup(DISPUTE_WINDOW);
    unauthorized
        .env
        .ledger()
        .with_mut(|l| l.timestamp = SETTLEMENT_TIME + 100);
    assert_eq!(
        unauthorized.client.try_dispute_pool(&unauthorized.admin, &unauthorized.pool_id),
        Err(Ok(ContractError::Unauthorized))
    );
    assert_no_dispute_events(&unauthorized.env);
}

#[test]
fn unchallenged_resolution_emits_no_dispute_events() {
    // Immediate settlement (zero dispute window) is a final resolution.
    let immediate = setup(0);
    assert_eq!(
        immediate.client.get_pool(&immediate.pool_id).unwrap().status,
        PoolStatus::Settled(0)
    );
    assert_no_dispute_events(&immediate.env);
    assert_eq!(count_lifecycle_actions(&immediate.env, "settled"), 1);

    // An unchallenged window that elapses finalizes without any dispute event.
    let finalized = setup(DISPUTE_WINDOW);
    finalized
        .env
        .ledger()
        .with_mut(|l| l.timestamp = SETTLEMENT_TIME + DISPUTE_WINDOW + 1);
    finalized.client.finalize_resolution(&finalized.pool_id);
    assert_eq!(
        finalized.client.get_pool(&finalized.pool_id).unwrap().status,
        PoolStatus::Settled(0)
    );
    assert_no_dispute_events(&finalized.env);

    // Winner claims remain possible on a normally resolved pool.
    let winnings = finalized.client.claim_winnings(&finalized.bettor, &finalized.pool_id);
    assert!(winnings > 0);
    assert_no_dispute_events(&finalized.env);
}
