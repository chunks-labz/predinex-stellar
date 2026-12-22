//! Fee accounting invariants across betting, settlement, and winner claims.

use super::{Harness, DEFAULT_DEPOSIT, DEFAULT_DURATION};

const BET_FEE_BPS: u32 = 200;
const SETTLEMENT_FEE_BPS: i128 = 200;

fn circulating(h: &Harness) -> i128 {
    let mut total = h.contract_balance();
    for actor in &h.actors {
        total += h.token.balance(actor);
    }
    total + h.token.balance(&h.admin)
}

/// Bet fees are removed from gross bets before stake accounting; settlement
/// fees and integer payout dust reconcile after the final winner claims.
#[test]
fn fees_preserve_conservation_and_custody_through_claims() {
    let h = Harness::new(4);
    let creator = h.actors[0].clone();
    let winner_a = h.actors[1].clone();
    let winner_b = h.actors[2].clone();
    let loser = h.actors[3].clone();
    let baseline = circulating(&h);
    let admin_before = h.token.balance(&h.admin);

    h.client.set_fee_config(&h.admin, &BET_FEE_BPS, &h.admin);
    let pool_id = h.create_pool(&creator, DEFAULT_DEPOSIT);
    h.check_invariants(1, "fee-accounting/created");

    let gross_winner_a = 5_000_001i128;
    let gross_winner_b = 5_000_003i128;
    let gross_loser = 4_000_007i128;
    let fee_winner_a = gross_winner_a * BET_FEE_BPS as i128 / 10_000;
    let fee_winner_b = gross_winner_b * BET_FEE_BPS as i128 / 10_000;
    let fee_loser = gross_loser * BET_FEE_BPS as i128 / 10_000;
    let net_winner_a = gross_winner_a - fee_winner_a;
    let net_winner_b = gross_winner_b - fee_winner_b;
    let net_loser = gross_loser - fee_loser;
    let total_bet_fees = fee_winner_a + fee_winner_b + fee_loser;

    h.client
        .place_bet(&winner_a, &pool_id, &0, &gross_winner_a, &None);
    h.check_invariants(1, "fee-accounting/bet-a");
    assert_eq!(circulating(&h), baseline);

    h.client
        .place_bet(&winner_b, &pool_id, &0, &gross_winner_b, &None);
    h.check_invariants(1, "fee-accounting/bet-b");
    assert_eq!(circulating(&h), baseline);

    h.client
        .place_bet(&loser, &pool_id, &1, &gross_loser, &None);
    h.check_invariants(1, "fee-accounting/bet-loser");
    assert_eq!(circulating(&h), baseline);

    let pool = h.client.get_pool(&pool_id).unwrap();
    assert_eq!(pool.total_a, net_winner_a + net_winner_b);
    assert_eq!(pool.total_b, net_loser);
    assert_eq!(h.token.balance(&h.admin) - admin_before, total_bet_fees);

    h.client
        .set_protocol_fee(&h.admin, &(SETTLEMENT_FEE_BPS as u32));
    h.advance(DEFAULT_DURATION + 1);
    h.client.settle_pool(&h.admin, &pool_id, &0);
    h.check_invariants(1, "fee-accounting/settled");
    assert_eq!(circulating(&h), baseline);

    let total_pool = net_winner_a + net_winner_b + net_loser;
    let winning_total = net_winner_a + net_winner_b;
    let settlement_fee = total_pool * SETTLEMENT_FEE_BPS / 10_000;
    let net_pool = total_pool - settlement_fee;
    let payout_a = net_winner_a * net_pool / winning_total;
    let payout_b = net_winner_b * net_pool / winning_total;
    let payout_dust = net_pool - payout_a - payout_b;

    assert!(h.client.claim_winnings(&winner_b, &pool_id) > 0);
    h.check_invariants(1, "fee-accounting/first-claim");
    assert_eq!(circulating(&h), baseline);

    assert!(h.client.claim_winnings(&winner_a, &pool_id) > 0);
    h.check_invariants(1, "fee-accounting/final-claim");
    assert_eq!(circulating(&h), baseline);

    assert_eq!(
        h.client.get_treasury_balance(),
        total_bet_fees + settlement_fee + payout_dust
    );
    assert_eq!(
        payout_a + payout_b + settlement_fee + payout_dust,
        total_pool
    );
}
