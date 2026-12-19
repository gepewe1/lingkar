//! Lingkar — arisan (rotating savings circle / ROSCA) on Stellar.
//!
//! One Soroban contract runs many arisan circles. Every seat of every circle
//! is assigned a unique muxed id, so each member gets their own muxed
//! contract deposit address (`W...`, Protocol 30 / CAP-84): the contract's
//! `C...` address paired with that member's u64 muxed id.
//!
//! Contribution flow (the muxed path):
//!   1. The client derives the member's `W...` deposit address from the
//!      contract id + the member's muxed id (see `frontend/muxed.js`).
//!   2. The member calls `contribute(circle_id, member, deposit_to)` where
//!      `deposit_to` is that `W...` address (a `MuxedAddress` argument).
//!   3. The contract verifies `deposit_to.address()` is itself and
//!      `deposit_to.id()` equals the member's assigned muxed id, then moves
//!      the fixed contribution with a SEP-41 token `transfer` to the muxed
//!      address. The token contract's transfer event therefore carries
//!      `to_muxed_id`, attributing the deposit to the exact seat on-chain —
//!      no memo, no contract-per-user, no off-chain bookkeeping to trust.
//!   4. When the pot is full the round pays out automatically to this
//!      round's recipient and the rotation advances. If the round deadline
//!      passes with a shortfall, the recipient can `claim_payout` (or anyone
//!      can `close_round`); unpaid members get a permanent missed-round mark
//!      visible to the whole circle.
//!
//! `contribute_plain` is the same accounting without the muxed destination,
//! for clients whose SDK cannot yet encode `W...` addresses. It is a
//! fallback, not the headline path.
//!
//! Honest status (19 Dec 2026 scaffold): written against soroban-sdk v30
//! (Protocol 30) but NOT yet compiled — the build machine had no Rust /
//! stellar-cli toolchain. First task on 23 Dec is the compile + testnet
//! spike. The state machine is mirrored in `frontend/simulator.js`, which
//! is unit-tested with `node --test` today.

#![no_std]

use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, panic_with_error, token,
    Address, Env, MuxedAddress,
};

#[cfg(test)]
mod test;

/// Seats per circle: an arisan needs at least 2 people; 50 keeps the
/// per-round member iteration bounded and cheap.
const MIN_SEATS: u32 = 2;
const MAX_SEATS: u32 = 50;

/// Muxed ids are `circle_id * MUXED_ID_STRIDE + seat`, unique per seat
/// across all circles run by this contract (seat < stride always).
const MUXED_ID_STRIDE: u64 = 1_000;

/// Persistent-storage TTL management: bump entries that fall below the
/// threshold up to roughly 29 days of ledgers (~5s per ledger).
const TTL_THRESHOLD: u32 = 100_000;
const TTL_EXTEND_TO: u32 = 500_000;

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    CircleNotFound = 1,
    MemberNotFound = 2,
    InvalidSeats = 3,
    InvalidContribution = 4,
    InvalidRoundDuration = 5,
    CircleNotOpen = 6,
    CircleNotActive = 7,
    CircleFull = 8,
    AlreadyMember = 9,
    AlreadyPaidThisRound = 10,
    WrongDepositAddress = 11,
    WrongMuxedId = 12,
    NotOrganizer = 13,
    NotRoundRecipient = 14,
    RoundNotExpired = 15,
    SeatNotFound = 16,
}

#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CircleStatus {
    /// Accepting members; no money has moved yet.
    Open = 0,
    /// All seats filled; rounds are running.
    Active = 1,
    /// Every member has received the pot once.
    Completed = 2,
    /// Cancelled by the organizer before it filled.
    Cancelled = 3,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Circle {
    pub id: u64,
    pub organizer: Address,
    /// SEP-41 token contract used for contributions/payouts
    /// (e.g. the native XLM Stellar Asset Contract on testnet).
    pub token: Address,
    /// Fixed contribution per member per round, in token base units.
    pub contribution: i128,
    pub seats: u32,
    pub member_count: u32,
    /// Current round, 0-indexed. The recipient of round `r` is seat `r`,
    /// so the rotation order is the join order.
    pub round: u32,
    pub status: CircleStatus,
    /// Ledgers allowed per round before a shortfall close is permitted.
    pub round_duration_ledgers: u32,
    pub round_deadline_ledger: u32,
    /// Tokens currently held for the current round.
    pub pot: i128,
    pub paid_count: u32,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Member {
    pub address: Address,
    pub seat: u32,
    /// This seat's muxed id; the member's deposit address is the contract
    /// address muxed with this id (`W...`).
    pub muxed_id: u64,
    pub paid_current_round: bool,
    pub total_contributed: i128,
    /// Rounds this member failed to pay before the deadline. Public to the
    /// circle by design — social collateral is how arisan works.
    pub missed_rounds: u32,
    pub received_payout: bool,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
enum DataKey {
    NextCircleId,
    Circle(u64),
    Member(u64, Address),
    Seat(u64, u32),
}

#[contractevent]
pub struct CircleCreated {
    #[topic]
    pub circle_id: u64,
    pub organizer: Address,
    pub token: Address,
    pub contribution: i128,
    pub seats: u32,
}

#[contractevent]
pub struct MemberJoined {
    #[topic]
    pub circle_id: u64,
    pub member: Address,
    pub seat: u32,
    pub muxed_id: u64,
}

#[contractevent]
pub struct Contribution {
    #[topic]
    pub circle_id: u64,
    pub member: Address,
    pub seat: u32,
    pub muxed_id: u64,
    pub round: u32,
    pub amount: i128,
    /// True when paid to the member's `W...` muxed deposit address.
    pub via_muxed: bool,
}

#[contractevent]
pub struct Payout {
    #[topic]
    pub circle_id: u64,
    pub recipient: Address,
    pub seat: u32,
    pub round: u32,
    pub amount: i128,
    /// True when the round closed after its deadline with unpaid seats.
    pub shortfall: bool,
    pub missed_count: u32,
}

#[contract]
pub struct LingkarContract;

#[contractimpl]
impl LingkarContract {
    /// Create a circle. The organizer automatically takes seat 0 (and so
    /// receives the first pot — the usual arisan convention for the host).
    /// Returns the new circle id.
    pub fn create_circle(
        env: Env,
        organizer: Address,
        token: Address,
        contribution: i128,
        seats: u32,
        round_duration_ledgers: u32,
    ) -> u64 {
        organizer.require_auth();
        if !(MIN_SEATS..=MAX_SEATS).contains(&seats) {
            panic_with_error!(&env, Error::InvalidSeats);
        }
        if contribution <= 0 {
            panic_with_error!(&env, Error::InvalidContribution);
        }
        if round_duration_ledgers == 0 {
            panic_with_error!(&env, Error::InvalidRoundDuration);
        }

        let circle_id: u64 = env
            .storage()
            .instance()
            .get(&DataKey::NextCircleId)
            .unwrap_or(0);
        env.storage()
            .instance()
            .set(&DataKey::NextCircleId, &(circle_id + 1));

        let circle = Circle {
            id: circle_id,
            organizer: organizer.clone(),
            token: token.clone(),
            contribution,
            seats,
            member_count: 0,
            round: 0,
            status: CircleStatus::Open,
            round_duration_ledgers,
            round_deadline_ledger: 0,
            pot: 0,
            paid_count: 0,
        };
        save_circle(&env, &circle);
        add_member(&env, circle, organizer.clone());

        CircleCreated {
            circle_id,
            organizer,
            token,
            contribution,
            seats,
        }
        .publish(&env);
        circle_id
    }

    /// Join an open circle. Returns the member's muxed id — combine it with
    /// this contract's address to get the member's `W...` deposit address.
    /// The circle activates automatically when the last seat fills.
    pub fn join_circle(env: Env, circle_id: u64, member: Address) -> u64 {
        member.require_auth();
        let circle = load_circle(&env, circle_id);
        if circle.status != CircleStatus::Open {
            panic_with_error!(&env, Error::CircleNotOpen);
        }
        if circle.member_count >= circle.seats {
            panic_with_error!(&env, Error::CircleFull);
        }
        if env
            .storage()
            .persistent()
            .has(&DataKey::Member(circle_id, member.clone()))
        {
            panic_with_error!(&env, Error::AlreadyMember);
        }
        add_member(&env, circle, member)
    }

    /// Cancel a circle that has not filled yet. No funds are held while a
    /// circle is open, so there is nothing to refund.
    pub fn cancel_circle(env: Env, circle_id: u64, organizer: Address) {
        organizer.require_auth();
        let mut circle = load_circle(&env, circle_id);
        if circle.organizer != organizer {
            panic_with_error!(&env, Error::NotOrganizer);
        }
        if circle.status != CircleStatus::Open {
            panic_with_error!(&env, Error::CircleNotOpen);
        }
        circle.status = CircleStatus::Cancelled;
        save_circle(&env, &circle);
    }

    /// Contribute this round's fixed amount via the member's muxed deposit
    /// address. `deposit_to` must be this contract's address muxed with the
    /// member's assigned muxed id (their `W...` address).
    pub fn contribute(env: Env, circle_id: u64, member: Address, deposit_to: MuxedAddress) {
        member.require_auth();
        let (circle, member_rec) = load_active_member(&env, circle_id, &member);
        if deposit_to.address() != env.current_contract_address() {
            panic_with_error!(&env, Error::WrongDepositAddress);
        }
        if deposit_to.id() != Some(member_rec.muxed_id) {
            panic_with_error!(&env, Error::WrongMuxedId);
        }
        let token_client = token::Client::new(&env, &circle.token);
        token_client.transfer(&member, &deposit_to, &circle.contribution);
        record_contribution(&env, circle, member_rec, true);
    }

    /// Fallback contribution path for clients that cannot encode `W...`
    /// addresses yet: same accounting, plain contract destination.
    pub fn contribute_plain(env: Env, circle_id: u64, member: Address) {
        member.require_auth();
        let (circle, member_rec) = load_active_member(&env, circle_id, &member);
        let token_client = token::Client::new(&env, &circle.token);
        token_client.transfer(
            &member,
            &MuxedAddress::from(env.current_contract_address()),
            &circle.contribution,
        );
        record_contribution(&env, circle, member_rec, false);
    }

    /// The current round's recipient claims the pot after the round deadline
    /// has passed, even if some seats have not paid (shortfall). Unpaid
    /// members are marked as missed and the rotation advances.
    pub fn claim_payout(env: Env, circle_id: u64, member: Address) {
        member.require_auth();
        let circle = load_circle(&env, circle_id);
        if circle.status != CircleStatus::Active {
            panic_with_error!(&env, Error::CircleNotActive);
        }
        let recipient = seat_member(&env, circle_id, circle.round);
        if recipient != member {
            panic_with_error!(&env, Error::NotRoundRecipient);
        }
        if env.ledger().sequence() <= circle.round_deadline_ledger {
            panic_with_error!(&env, Error::RoundNotExpired);
        }
        settle_round(&env, circle, true);
    }

    /// Keeper path: anyone may close an expired round so a circle never
    /// stalls waiting for its recipient.
    pub fn close_round(env: Env, circle_id: u64) {
        let circle = load_circle(&env, circle_id);
        if circle.status != CircleStatus::Active {
            panic_with_error!(&env, Error::CircleNotActive);
        }
        if env.ledger().sequence() <= circle.round_deadline_ledger {
            panic_with_error!(&env, Error::RoundNotExpired);
        }
        settle_round(&env, circle, true);
    }

    // ---- Views -----------------------------------------------------------

    pub fn circle_count(env: Env) -> u64 {
        env.storage()
            .instance()
            .get(&DataKey::NextCircleId)
            .unwrap_or(0)
    }

    pub fn get_circle(env: Env, circle_id: u64) -> Circle {
        load_circle(&env, circle_id)
    }

    pub fn get_member(env: Env, circle_id: u64, member: Address) -> Member {
        load_member(&env, circle_id, &member)
    }

    pub fn get_seat_member(env: Env, circle_id: u64, seat: u32) -> Address {
        seat_member(&env, circle_id, seat)
    }

    /// The muxed id for a member's deposit address. The client encodes the
    /// `W...` strkey from (contract id, muxed id) — see frontend/muxed.js.
    pub fn muxed_id_of(env: Env, circle_id: u64, member: Address) -> u64 {
        load_member(&env, circle_id, &member).muxed_id
    }
}

// ---- Internals -----------------------------------------------------------

fn load_circle(env: &Env, circle_id: u64) -> Circle {
    env.storage()
        .persistent()
        .get(&DataKey::Circle(circle_id))
        .unwrap_or_else(|| panic_with_error!(env, Error::CircleNotFound))
}

fn save_circle(env: &Env, circle: &Circle) {
    let key = DataKey::Circle(circle.id);
    env.storage().persistent().set(&key, circle);
    env.storage()
        .persistent()
        .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);
}

fn load_member(env: &Env, circle_id: u64, member: &Address) -> Member {
    env.storage()
        .persistent()
        .get(&DataKey::Member(circle_id, member.clone()))
        .unwrap_or_else(|| panic_with_error!(env, Error::MemberNotFound))
}

fn save_member(env: &Env, circle_id: u64, member: &Member) {
    let key = DataKey::Member(circle_id, member.address.clone());
    env.storage().persistent().set(&key, member);
    env.storage()
        .persistent()
        .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);
}

fn seat_member(env: &Env, circle_id: u64, seat: u32) -> Address {
    env.storage()
        .persistent()
        .get(&DataKey::Seat(circle_id, seat))
        .unwrap_or_else(|| panic_with_error!(env, Error::SeatNotFound))
}

/// Add a member at the next seat; activate the circle if it just filled.
/// Returns the new member's muxed id.
fn add_member(env: &Env, mut circle: Circle, member: Address) -> u64 {
    let seat = circle.member_count;
    let muxed_id = circle.id * MUXED_ID_STRIDE + seat as u64;
    let record = Member {
        address: member.clone(),
        seat,
        muxed_id,
        paid_current_round: false,
        total_contributed: 0,
        missed_rounds: 0,
        received_payout: false,
    };
    save_member(env, circle.id, &record);
    let seat_key = DataKey::Seat(circle.id, seat);
    env.storage().persistent().set(&seat_key, &member);
    env.storage()
        .persistent()
        .extend_ttl(&seat_key, TTL_THRESHOLD, TTL_EXTEND_TO);

    circle.member_count += 1;
    if circle.member_count == circle.seats {
        circle.status = CircleStatus::Active;
        circle.round = 0;
        circle.round_deadline_ledger =
            env.ledger().sequence() + circle.round_duration_ledgers;
    }
    let circle_id = circle.id;
    save_circle(env, &circle);

    MemberJoined {
        circle_id,
        member,
        seat,
        muxed_id,
    }
    .publish(env);
    muxed_id
}

fn load_active_member(env: &Env, circle_id: u64, member: &Address) -> (Circle, Member) {
    let circle = load_circle(env, circle_id);
    if circle.status != CircleStatus::Active {
        panic_with_error!(env, Error::CircleNotActive);
    }
    let record = load_member(env, circle_id, member);
    if record.paid_current_round {
        panic_with_error!(env, Error::AlreadyPaidThisRound);
    }
    (circle, record)
}

fn record_contribution(env: &Env, mut circle: Circle, mut member: Member, via_muxed: bool) {
    member.paid_current_round = true;
    member.total_contributed += circle.contribution;
    save_member(env, circle.id, &member);

    circle.pot += circle.contribution;
    circle.paid_count += 1;

    Contribution {
        circle_id: circle.id,
        member: member.address.clone(),
        seat: member.seat,
        muxed_id: member.muxed_id,
        round: circle.round,
        amount: circle.contribution,
        via_muxed,
    }
    .publish(env);

    if circle.paid_count == circle.seats {
        settle_round(env, circle, false);
    } else {
        save_circle(env, &circle);
    }
}

/// Pay the pot to this round's recipient, mark missed seats on a shortfall,
/// reset per-round flags, and advance (or complete) the rotation.
fn settle_round(env: &Env, mut circle: Circle, shortfall: bool) {
    let recipient = seat_member(env, circle.id, circle.round);
    let amount = circle.pot;
    let mut missed_count: u32 = 0;

    for seat in 0..circle.seats {
        let addr = seat_member(env, circle.id, seat);
        let mut record = load_member(env, circle.id, &addr);
        if !record.paid_current_round {
            record.missed_rounds += 1;
            missed_count += 1;
        }
        record.paid_current_round = false;
        if addr == recipient {
            record.received_payout = true;
        }
        save_member(env, circle.id, &record);
    }

    if amount > 0 {
        let token_client = token::Client::new(env, &circle.token);
        token_client.transfer(
            &env.current_contract_address(),
            &MuxedAddress::from(recipient.clone()),
            &amount,
        );
    }

    Payout {
        circle_id: circle.id,
        recipient,
        seat: circle.round,
        round: circle.round,
        amount,
        shortfall,
        missed_count,
    }
    .publish(env);

    circle.pot = 0;
    circle.paid_count = 0;
    circle.round += 1;
    if circle.round >= circle.seats {
        circle.status = CircleStatus::Completed;
    } else {
        circle.round_deadline_ledger =
            env.ledger().sequence() + circle.round_duration_ledgers;
    }
    save_circle(env, &circle);
}
