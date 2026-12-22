//! #1744 / #1745 — Focused tests for market id collision guarding and
//! metadata pointer bounds.
//!
//! * #1744 — pool creation must refuse to hand out an id whose storage slot
//!   already holds a pool (regressed counter) instead of overwriting it.
//! * #1745 — `PoolExtendedMetadata::external_links` must bound every stored
//!   metadata pointer individually, matching the documented contract of at
//!   most five pointers of at most 500 bytes each.

#![cfg(test)]
extern crate std;
use super::*;
use soroban_sdk::{
    testutils::Address as _, testutils::Ledger, Address, Env, String as SString,
};

fn setup() -> (Env, PredinexContractClient<'static>, Address) {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let token_id = env.register_stellar_asset_contract_v2(admin.clone());
    let contract_id = env.register(PredinexContract, ());
    let client: PredinexContractClient<'static> = PredinexContractClient::new(&env, &contract_id);
    let admin = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(admin.clone())
        .address();
    client.initialize(&token, &admin, &admin);
    (env, client, token)
}

fn fund_creator(env: &Env, token: &Address, creator: &Address) {
    soroban_sdk::token::StellarAssetClient::new(env, token)
        .mint(creator, &(MIN_CREATOR_DEPOSIT * 10));
}

fn create_valid_pool(
    env: &Env,
    client: &PredinexContractClient,
    token: &Address,
) -> (Address, u32) {
    let creator = Address::generate(env);
    fund_creator(env, token, &creator);
    let pool_id = client.create_pool(
        &creator,
        &SString::from_str(env, "Market"),
        &SString::from_str(env, "Desc"),
        &SString::from_str(env, "Yes"),
        &SString::from_str(env, "No"),
        &3600,
        &MIN_CREATOR_DEPOSIT,
        &None::<u64>,
    );
    (creator, pool_id)
}

fn ext_metadata(env: &Env, external_links: Option<SString>) -> PoolExtendedMetadata {
    PoolExtendedMetadata {
        resolution_criteria: Some(SString::from_str(env, "criteria")),
        external_links,
        cover_image: Some(SString::from_str(env, "https://example.org/img.png")),
    }
}

// ── #1744 — duplicate market ids ──────────────────────────────────────────────

/// Creation still allocates sequential ids and stores each market once.
#[test]
fn sequential_market_ids_do_not_collide() {
    let (env, client, token) = setup();
    let (_, first) = create_valid_pool(&env, &client, &token);
    let (_, second) = create_valid_pool(&env, &client, &token);
    assert_eq!(first + 1, second);
    assert!(client.get_pool(&first).is_some());
    assert!(client.get_pool(&second).is_some());
}

/// A regressed counter must surface DuplicateMarketId, not overwrite the
/// market already stored under the id it tries to hand out.
#[test]
fn regressed_counter_does_not_overwrite_existing_market() {
    let (env, client, token) = setup();
    let (creator, pool_id) = create_valid_pool(&env, &client, &token);
    let before = client.get_pool(&pool_id).unwrap();

    // Force the collision the guard exists for: rewind the counter so the next
    // allocation targets the id of the market stored above.
    env.as_contract(&client.address, || {
        env.storage()
            .persistent()
            .set(&DataKey::PoolCounter, &(pool_id - 1));
    });

    let other = Address::generate(&env);
    fund_creator(&env, &token, &other);
    let result = client.try_create_pool(
        &other,
        &SString::from_str(&env, "Shadow market"),
        &SString::from_str(&env, "Desc"),
        &SString::from_str(&env, "Yes"),
        &SString::from_str(&env, "No"),
        &3600,
        &MIN_CREATOR_DEPOSIT,
        &None::<u64>,
    );
    assert_eq!(result, Err(Ok(ContractError::DuplicateMarketId)));

    let after = client.get_pool(&pool_id).unwrap();
    assert_eq!(after.creator, creator);
    assert_eq!(after.title, before.title);
}

// ── #1745 — metadata pointer bounds ──────────────────────────────────────────

/// Five pointers within the per-pointer bound are accepted.
#[test]
fn five_bounded_metadata_pointers_accepted() {
    let (env, client, token) = setup();
    env.ledger().with_mut(|li| li.timestamp = 1_000);
    let (creator, pool_id) = create_valid_pool(&env, &client, &token);

    let pointer = std::format!("https://example.org/{}", "a".repeat(60));
    let joined = std::format!(
        "{}|{}|{}|{}|{}",
        pointer,
        pointer,
        pointer,
        pointer,
        pointer
    );
    let result = client.try_set_pool_ext_metadata(
        &creator,
        &pool_id,
        &ext_metadata(&env, Some(SString::from_str(&env, &joined))),
    );
    assert!(result.is_ok());
    assert!(
        client
            .get_pool_ext_metadata(&pool_id)
            .unwrap()
            .external_links
            .is_some()
    );
}

/// A single pointer longer than the per-pointer bound is rejected even though
/// the whole blob stays inside the aggregate length cap.
#[test]
fn oversized_metadata_pointer_rejected() {
    let (env, client, token) = setup();
    env.ledger().with_mut(|li| li.timestamp = 1_000);
    let (creator, pool_id) = create_valid_pool(&env, &client, &token);

    let oversized = std::format!("https://example.org/{}", "a".repeat(600));
    let result = client.try_set_pool_ext_metadata(
        &creator,
        &pool_id,
        &ext_metadata(&env, Some(SString::from_str(&env, &oversized))),
    );
    assert_eq!(result, Err(Ok(ContractError::DescriptionTooLong)));
    assert!(client.get_pool_ext_metadata(&pool_id).is_none());
}

/// More pointers than the documented maximum is rejected, even when each one
/// is individually short.
#[test]
fn too_many_metadata_pointers_rejected() {
    let (env, client, token) = setup();
    env.ledger().with_mut(|li| li.timestamp = 1_000);
    let (creator, pool_id) = create_valid_pool(&env, &client, &token);

    let joined = std::format!(
        "https://a.example|https://b.example|https://c.example|https://d.example|https://e.example|https://f.example"
    );
    let result = client.try_set_pool_ext_metadata(
        &creator,
        &pool_id,
        &ext_metadata(&env, Some(SString::from_str(&env, &joined))),
    );
    assert_eq!(result, Err(Ok(ContractError::DescriptionTooLong)));
}

/// Empty pointer entries (leading/trailing/duplicated separators) are rejected
/// so consumers never parse a zero-length reference.
#[test]
fn empty_metadata_pointer_entry_rejected() {
    let (env, client, token) = setup();
    env.ledger().with_mut(|li| li.timestamp = 1_000);
    let (creator, pool_id) = create_valid_pool(&env, &client, &token);

    for links in [
        "https://a.example|",
        "|https://a.example",
        "https://a.example||https://b.example",
    ] {
        let result = client.try_set_pool_ext_metadata(
            &creator,
            &pool_id,
            &ext_metadata(&env, Some(SString::from_str(&env, links))),
        );
        assert_eq!(result, Err(Ok(ContractError::DescriptionTooLong)));
    }
}

/// An empty `Some("")` pointer list carries no reference at all and is
/// rejected rather than stored as an empty pointer.
#[test]
fn empty_metadata_pointer_blob_rejected() {
    let (env, client, token) = setup();
    env.ledger().with_mut(|li| li.timestamp = 1_000);
    let (creator, pool_id) = create_valid_pool(&env, &client, &token);

    let result = client.try_set_pool_ext_metadata(
        &creator,
        &pool_id,
        &ext_metadata(&env, Some(SString::from_str(&env, ""))),
    );
    assert_eq!(result, Err(Ok(ContractError::DescriptionTooLong)));
}

/// `None` pointer lists remain valid; the bound applies only to stored
/// pointers, preserving existing compatible behaviour.
#[test]
fn absent_metadata_pointers_accepted() {
    let (env, client, token) = setup();
    env.ledger().with_mut(|li| li.timestamp = 1_000);
    let (creator, pool_id) = create_valid_pool(&env, &client, &token);

    let result = client.try_set_pool_ext_metadata(
        &creator,
        &pool_id,
        &ext_metadata(&env, None),
    );
    assert!(result.is_ok());
    assert!(
        client
            .get_pool_ext_metadata(&pool_id)
            .unwrap()
            .external_links
            .is_none()
    );
}
