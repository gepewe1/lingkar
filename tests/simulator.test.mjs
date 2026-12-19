import { test } from "node:test";
import assert from "node:assert/strict";
import { LingkarSim, LingkarError } from "../frontend/simulator.js";

const MEMBERS = ["Sari", "Budi", "Rina", "Agus", "Dewi"];

function setup({ contribution = 100, roundDurationLedgers = 1000 } = {}) {
  const sim = new LingkarSim();
  const circleId = sim.createCircle({
    organizer: MEMBERS[0],
    contribution,
    seats: MEMBERS.length,
    roundDurationLedgers,
  });
  for (const m of MEMBERS.slice(1)) sim.joinCircle(circleId, m);
  for (const m of MEMBERS) sim.fund(circleId, m, 10_000);
  return { sim, circleId };
}

function expectCode(fn, code) {
  assert.throws(fn, (err) => err instanceof LingkarError && err.code === code);
}

test("circle activates when full; muxed ids are unique per seat", () => {
  const { sim, circleId } = setup();
  const circle = sim.getCircle(circleId);
  assert.equal(circle.status, "Active");
  const ids = MEMBERS.map((m) => sim.muxedIdOf(circleId, m));
  assert.deepEqual(ids, [0, 1, 2, 3, 4]); // circle 0 * 1000 + seat
  assert.equal(new Set(ids).size, 5);
});

test("second circle gets a disjoint muxed id range", () => {
  const { sim } = setup();
  const id2 = sim.createCircle({
    organizer: "Sari",
    contribution: 50,
    seats: 2,
    roundDurationLedgers: 100,
  });
  sim.joinCircle(id2, "Budi");
  assert.equal(sim.muxedIdOf(id2, "Sari"), 1000);
  assert.equal(sim.muxedIdOf(id2, "Budi"), 1001);
});

test("full rotation pays everyone once and conserves funds", () => {
  const { sim, circleId } = setup();
  for (let round = 0; round < 5; round++) {
    for (const m of MEMBERS) sim.contribute(circleId, m);
    const circle = sim.getCircle(circleId);
    assert.equal(circle.pot, 0);
    assert.equal(circle.members[round].receivedPayout, true);
  }
  const circle = sim.getCircle(circleId);
  assert.equal(circle.status, "Completed");
  for (const m of circle.members) {
    assert.equal(m.balance, 10_000); // paid 5x100, received one 500 pot
    assert.equal(m.totalContributed, 500);
    assert.equal(m.missedRounds, 0);
  }
  const payouts = sim.events.filter((e) => e.type === "Payout");
  assert.equal(payouts.length, 5);
  assert.ok(payouts.every((p) => p.amount === 500 && !p.shortfall));
});

test("double contribution and non-member contribution are rejected", () => {
  const { sim, circleId } = setup();
  sim.contribute(circleId, "Budi");
  expectCode(() => sim.contribute(circleId, "Budi"), "AlreadyPaidThisRound");
  expectCode(() => sim.contribute(circleId, "Outsider"), "MemberNotFound");
});

test("shortfall claim after deadline marks missed members", () => {
  const { sim, circleId } = setup();
  for (const m of MEMBERS.slice(0, 3)) sim.contribute(circleId, m);
  expectCode(() => sim.claimPayout(circleId, "Sari"), "RoundNotExpired");
  sim.advanceLedgers(1001);
  expectCode(() => sim.claimPayout(circleId, "Budi"), "NotRoundRecipient");
  sim.claimPayout(circleId, "Sari");
  const circle = sim.getCircle(circleId);
  assert.equal(circle.round, 1);
  assert.equal(circle.pot, 0);
  assert.equal(circle.members[0].balance, 10_000 - 100 + 300);
  assert.equal(circle.members[3].missedRounds, 1);
  assert.equal(circle.members[4].missedRounds, 1);
  assert.equal(circle.members[1].missedRounds, 0);
  const payout = sim.events.find((e) => e.type === "Payout");
  assert.equal(payout.shortfall, true);
  assert.equal(payout.missedCount, 2);
});

test("keeper can close an expired round; early close is rejected", () => {
  const { sim, circleId } = setup();
  sim.contribute(circleId, "Sari");
  expectCode(() => sim.closeRound(circleId), "RoundNotExpired");
  sim.advanceLedgers(1001);
  sim.closeRound(circleId);
  assert.equal(sim.getCircle(circleId).round, 1);
  assert.equal(sim.getCircle(circleId).members[0].balance, 10_000);
});

test("join rules: duplicate, after activation, cancel", () => {
  const sim = new LingkarSim();
  const id = sim.createCircle({
    organizer: "Sari",
    contribution: 100,
    seats: 3,
    roundDurationLedgers: 100,
  });
  expectCode(() => sim.joinCircle(id, "Sari"), "AlreadyMember");
  sim.joinCircle(id, "Budi");
  expectCode(() => sim.cancelCircle(id, "Budi"), "NotOrganizer");
  sim.cancelCircle(id, "Sari");
  assert.equal(sim.getCircle(id).status, "Cancelled");
  expectCode(() => sim.joinCircle(id, "Rina"), "CircleNotOpen");

  const { sim: sim2, circleId } = setup();
  expectCode(() => sim2.joinCircle(circleId, "Late"), "CircleNotOpen");
});

test("invalid circle parameters are rejected", () => {
  const sim = new LingkarSim();
  expectCode(
    () => sim.createCircle({ organizer: "A", contribution: 100, seats: 1, roundDurationLedgers: 10 }),
    "InvalidSeats",
  );
  expectCode(
    () => sim.createCircle({ organizer: "A", contribution: 0, seats: 5, roundDurationLedgers: 10 }),
    "InvalidContribution",
  );
  expectCode(
    () => sim.createCircle({ organizer: "A", contribution: 100, seats: 5, roundDurationLedgers: 0 }),
    "InvalidRoundDuration",
  );
});
