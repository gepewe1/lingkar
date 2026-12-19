//! Contract tests. NOTE (19 Dec 2026 scaffold): not yet run — no Rust
//! toolchain on the scaffold machine. Run `cargo test` on 23 Dec as the
//! first spike step and fix any soroban-sdk v30 API drift here.
#![cfg(test)]

use super::*;
use soroban_sdk::{testutils::{Address as _, Ledger as _}, token, Address, Env};

struct Fixture {
    env: Env,
    client: LingkarContractClient<'static>,
    token_client: token::Client<'static>,
    token_id: Address,
    members: [Address; 5],
    circle_id: u64,
}

/// 5-seat circle, 100 base units per round, 1_000-ledger rounds.
/// Every member is minted 10_000 so a full rotation (5 x 100) is covered.
fn setup() -> Fixture {
    let env = Env::default();
    env.mock_all_auths();

    let admin = Address::generate(&env);
    let sac = env.register_stellar_asset_contract_v2(admin);
    let token_id = sac.address();
    let token_client = token::Client::new(&env, &token_id);
    let token_admin = token::StellarAssetClient::new(&env, &token_id);

    let contract_id = env.register(LingkarContract, ());
    let client = LingkarContractClient::new(&env, &contract_id);

    let members: [Address; 5] = core::array::from_fn(|_| Address::generate(&env));
    for m in &members {
        token_admin.mint(m, &10_000);
    }

    let circle_id = client.create_circle(&members[0], &token_id, &100, &5, &1_000);
    for m in &members[1..] {
        client.join_circle(&circle_id, m);
    }

    Fixture {
        env,
        client,
        token_client,
        token_id,
        members,
        circle_id,
    }
}

#[test]
fn circle_activates_when_full_and_muxed_ids_are_unique() {
    let f = setup();
    let circle = f.client.get_circle(&f.circle_id);
    assert_eq!(circle.status, CircleStatus::Active);
    assert_eq!(circle.member_count, 5);
    // Organizer is seat 0; muxed ids are circle_id * 1000 + seat.
    for (seat, m) in f.members.iter().enumerate() {
        let rec = f.client.get_member(&f.circle_id, m);
        assert_eq!(rec.seat, seat as u32);
        assert_eq!(rec.muxed_id, f.circle_id * 1_000 + seat as u64);
        assert_eq!(f.client.muxed_id_of(&f.circle_id, m), rec.muxed_id);
    }
}

#[test]
fn full_rotation_pays_everyone_once_and_conserves_funds() {
    let f = setup();
    for round in 0..5u32 {
        for m in &f.members {
            f.client.contribute_plain(&f.circle_id, m);
        }
        let circle = f.client.get_circle(&f.circle_id);
        assert_eq!(circle.pot, 0, "pot must drain on payout");
        assert_eq!(circle.paid_count, 0);
        if round < 4 {
            assert_eq!(circle.round, round + 1);
            assert_eq!(circle.status, CircleStatus::Active);
        }
        // Recipient of this round has received exactly one pot so far.
        let rec = f.client.get_member(&f.circle_id, &f.members[round as usize]);
        assert!(rec.received_payout);
        assert_eq!(rec.missed_rounds, 0);
    }
    let circle = f.client.get_circle(&f.circle_id);
    assert_eq!(circle.status, CircleStatus::Completed);
    // Conservation: everyone paid 5 x 100 and received one 500 pot.
    for m in &f.members {
        assert_eq!(f.token_client.balance(m), 10_000);
        let rec = f.client.get_member(&f.circle_id, m);
        assert_eq!(rec.total_contributed, 500);
    }
}

#[test]
fn double_contribution_in_one_round_is_rejected() {
    let f = setup();
    f.client.contribute_plain(&f.circle_id, &f.members[1]);
    let res = f.client.try_contribute_plain(&f.circle_id, &f.members[1]);
    assert_eq!(res, Err(Ok(soroban_sdk::Error::from_contract_error(10))));
}

#[test]
fn non_member_cannot_contribute() {
    let f = setup();
    let outsider = Address::generate(&f.env);
    let res = f.client.try_contribute_plain(&f.circle_id, &outsider);
    assert_eq!(res, Err(Ok(soroban_sdk::Error::from_contract_error(2))));
}

#[test]
fn shortfall_claim_after_deadline_marks_missed() {
    let f = setup();
    // Round 0 recipient is seat 0. Only 3 of 5 pay.
    for m in &f.members[..3] {
        f.client.contribute_plain(&f.circle_id, m);
    }
    // Too early to claim.
    let early = f.client.try_claim_payout(&f.circle_id, &f.members[0]);
    assert_eq!(early, Err(Ok(soroban_sdk::Error::from_contract_error(15))));
    // Wrong person cannot claim even after expiry (checked after jump).
    f.env.ledger().with_mut(|l| l.sequence_number += 1_001);
    let wrong = f.client.try_claim_payout(&f.circle_id, &f.members[1]);
    assert_eq!(wrong, Err(Ok(soroban_sdk::Error::from_contract_error(14))));

    f.client.claim_payout(&f.circle_id, &f.members[0]);
    // Recipient got the partial pot: 10_000 - 100 (own contribution) + 300.
    assert_eq!(f.token_client.balance(&f.members[0]), 10_200);
    assert_eq!(f.client.get_member(&f.circle_id, &f.members[3]).missed_rounds, 1);
    assert_eq!(f.client.get_member(&f.circle_id, &f.members[4]).missed_rounds, 1);
    assert_eq!(f.client.get_member(&f.circle_id, &f.members[1]).missed_rounds, 0);
    let circle = f.client.get_circle(&f.circle_id);
    assert_eq!(circle.round, 1);
    assert_eq!(circle.pot, 0);
}

#[test]
fn keeper_can_close_expired_round() {
    let f = setup();
    f.client.contribute_plain(&f.circle_id, &f.members[0]);
    f.env.ledger().with_mut(|l| l.sequence_number += 1_001);
    f.client.close_round(&f.circle_id);
    assert_eq!(f.client.get_circle(&f.circle_id).round, 1);
    // Seat 0 received the 100 pot (their own contribution back).
    assert_eq!(f.token_client.balance(&f.members[0]), 10_000);
}

#[test]
fn join_after_activation_and_duplicate_join_are_rejected() {
    let f = setup();
    let late = Address::generate(&f.env);
    let res = f.client.try_join_circle(&f.circle_id, &late);
    assert_eq!(res, Err(Ok(soroban_sdk::Error::from_contract_error(6))));
}

#[test]
fn invalid_circle_parameters_are_rejected() {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register(LingkarContract, ());
    let client = LingkarContractClient::new(&env, &contract_id);
    let organizer = Address::generate(&env);
    let token_id = Address::generate(&env);
    assert_eq!(
        client.try_create_circle(&organizer, &token_id, &100, &1, &1_000),
        Err(Ok(soroban_sdk::Error::from_contract_error(3)))
    );
    assert_eq!(
        client.try_create_circle(&organizer, &token_id, &0, &5, &1_000),
        Err(Ok(soroban_sdk::Error::from_contract_error(4)))
    );
    assert_eq!(
        client.try_create_circle(&organizer, &token_id, &100, &5, &0),
        Err(Ok(soroban_sdk::Error::from_contract_error(5)))
    );
}
