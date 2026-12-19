// In-browser / Node mirror of the Lingkar Soroban contract state machine.
//
// This exists for two reasons:
//   1. The static demo UI runs with zero toolchain and zero network —
//      judges can click through a full arisan rotation immediately.
//   2. The rules (rotation, double-pay refusal, shortfall claim, missed
//      marks, fund conservation) are unit-tested today with `node --test`,
//      before the Rust toolchain is installed for the on-chain build.
//
// It deliberately mirrors contracts/lingkar/src/lib.rs function-for-function
// (createCircle / joinCircle / contribute / claimPayout / closeRound /
// cancelCircle) and throws errors with the same names as the contract's
// Error enum. Amounts are integer base units (BigInt-safe via Number for
// demo sizes; the contract uses i128).

export const MIN_SEATS = 2;
export const MAX_SEATS = 50;
export const MUXED_ID_STRIDE = 1000;

export class LingkarError extends Error {
  constructor(code) {
    super(code);
    this.name = "LingkarError";
    this.code = code;
  }
}

function fail(code) {
  throw new LingkarError(code);
}

export class LingkarSim {
  constructor() {
    this.circles = new Map();
    this.nextCircleId = 0;
    this.ledger = 0; // simulated ledger sequence, advanced by the demo
    this.events = [];
  }

  advanceLedgers(n) {
    this.ledger += n;
  }

  createCircle({ organizer, token = "XLM-SAC", contribution, seats, roundDurationLedgers }) {
    if (!Number.isInteger(seats) || seats < MIN_SEATS || seats > MAX_SEATS) fail("InvalidSeats");
    if (!(contribution > 0)) fail("InvalidContribution");
    if (!(roundDurationLedgers > 0)) fail("InvalidRoundDuration");
    const id = this.nextCircleId++;
    const circle = {
      id,
      organizer,
      token,
      contribution,
      seats,
      members: [], // index = seat
      round: 0,
      status: "Open",
      roundDurationLedgers,
      roundDeadlineLedger: 0,
      pot: 0,
      paidCount: 0,
    };
    this.circles.set(id, circle);
    this.#addMember(circle, organizer);
    this.events.push({ type: "CircleCreated", circleId: id, organizer, seats, contribution });
    return id;
  }

  joinCircle(circleId, member) {
    const circle = this.#circle(circleId);
    if (circle.status !== "Open") fail("CircleNotOpen");
    if (circle.members.length >= circle.seats) fail("CircleFull");
    if (circle.members.some((m) => m.address === member)) fail("AlreadyMember");
    return this.#addMember(circle, member);
  }

  cancelCircle(circleId, organizer) {
    const circle = this.#circle(circleId);
    if (circle.organizer !== organizer) fail("NotOrganizer");
    if (circle.status !== "Open") fail("CircleNotOpen");
    circle.status = "Cancelled";
  }

  /** viaMuxed mirrors contribute() vs contribute_plain() on-chain. */
  contribute(circleId, member, { viaMuxed = true } = {}) {
    const circle = this.#circle(circleId);
    if (circle.status !== "Active") fail("CircleNotActive");
    const record = circle.members.find((m) => m.address === member);
    if (!record) fail("MemberNotFound");
    if (record.paidCurrentRound) fail("AlreadyPaidThisRound");
    record.paidCurrentRound = true;
    record.totalContributed += circle.contribution;
    record.balance -= circle.contribution;
    circle.pot += circle.contribution;
    circle.paidCount += 1;
    this.events.push({
      type: "Contribution",
      circleId,
      member,
      seat: record.seat,
      muxedId: record.muxedId,
      round: circle.round,
      amount: circle.contribution,
      viaMuxed,
    });
    if (circle.paidCount === circle.seats) this.#settle(circle, false);
  }

  claimPayout(circleId, member) {
    const circle = this.#circle(circleId);
    if (circle.status !== "Active") fail("CircleNotActive");
    if (circle.members[circle.round].address !== member) fail("NotRoundRecipient");
    if (this.ledger <= circle.roundDeadlineLedger) fail("RoundNotExpired");
    this.#settle(circle, true);
  }

  closeRound(circleId) {
    const circle = this.#circle(circleId);
    if (circle.status !== "Active") fail("CircleNotActive");
    if (this.ledger <= circle.roundDeadlineLedger) fail("RoundNotExpired");
    this.#settle(circle, true);
  }

  getCircle(circleId) {
    return this.#circle(circleId);
  }

  muxedIdOf(circleId, member) {
    const record = this.#circle(circleId).members.find((m) => m.address === member);
    if (!record) fail("MemberNotFound");
    return record.muxedId;
  }

  /** Demo helper: give a member a starting balance (Friendbot analogue). */
  fund(circleId, member, amount) {
    const record = this.#circle(circleId).members.find((m) => m.address === member);
    if (!record) fail("MemberNotFound");
    record.balance += amount;
  }

  #circle(circleId) {
    const circle = this.circles.get(circleId);
    if (!circle) fail("CircleNotFound");
    return circle;
  }

  #addMember(circle, member) {
    const seat = circle.members.length;
    const muxedId = circle.id * MUXED_ID_STRIDE + seat;
    circle.members.push({
      address: member,
      seat,
      muxedId,
      paidCurrentRound: false,
      totalContributed: 0,
      missedRounds: 0,
      receivedPayout: false,
      balance: 0,
    });
    this.events.push({ type: "MemberJoined", circleId: circle.id, member, seat, muxedId });
    if (circle.members.length === circle.seats) {
      circle.status = "Active";
      circle.round = 0;
      circle.roundDeadlineLedger = this.ledger + circle.roundDurationLedgers;
    }
    return muxedId;
  }

  #settle(circle, shortfall) {
    const recipient = circle.members[circle.round];
    const amount = circle.pot;
    let missedCount = 0;
    for (const record of circle.members) {
      if (!record.paidCurrentRound) {
        record.missedRounds += 1;
        missedCount += 1;
      }
      record.paidCurrentRound = false;
    }
    recipient.receivedPayout = true;
    recipient.balance += amount;
    this.events.push({
      type: "Payout",
      circleId: circle.id,
      recipient: recipient.address,
      seat: recipient.seat,
      round: circle.round,
      amount,
      shortfall,
      missedCount,
    });
    circle.pot = 0;
    circle.paidCount = 0;
    circle.round += 1;
    if (circle.round >= circle.seats) {
      circle.status = "Completed";
    } else {
      circle.roundDeadlineLedger = this.ledger + circle.roundDurationLedgers;
    }
  }
}
