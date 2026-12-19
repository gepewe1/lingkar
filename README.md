# Lingkar — Arisan on Stellar

**Lingkar** runs *arisan* — the rotating savings circle (ROSCA) that tens of
millions of people in Indonesia and across Southeast Asia already run with
cash and a notebook — as a single Soroban smart contract on Stellar.

Every member of every circle gets their own **muxed contract deposit address
(`W…`, Protocol 30 / CAP-84)**: the one Lingkar contract address paired with
that member's unique u64 muxed id. Contributions are SEP-41 token transfers
to that `W…` address, so the token contract's own transfer event
(`to_muxed_id`) attributes each deposit to the exact seat, on-chain — no
memo, no contract-per-user, no trusted off-chain bookkeeping. The contract
enforces the rotation: fixed contribution per round, automatic payout to
this round's member when the pot fills, and a shortfall claim after the
round deadline that permanently marks who missed.

## How it works

1. **Create** — organizer creates a circle (token, fixed contribution, seats,
   round length in ledgers) and takes seat 0, receiving the first pot — the
   usual convention for the arisan host.
2. **Join** — members join until the circle fills, then it activates.
   Rotation order is join order: round *r* pays seat *r*. Each join returns
   the member's muxed id (`circle_id × 1000 + seat`); the client derives
   their `W…` deposit address from the contract id + muxed id
   ([`frontend/muxed.js`](frontend/muxed.js), dependency-free SEP-23 codec).
3. **Contribute** — `contribute(circle_id, member, deposit_to)` where
   `deposit_to` is the member's `W…` address. The contract verifies the
   muxed address points at itself with the member's exact muxed id, then
   transfers the fixed contribution to it. Double-payment in a round is
   rejected. (`contribute_plain` is the same accounting for clients whose
   SDK cannot encode `W…` yet.)
4. **Payout** — when the pot is full, it pays out automatically and the
   rotation advances. If the deadline passes with unpaid seats, the
   recipient can `claim_payout` (or anyone can `close_round` as keeper):
   the partial pot pays out, unpaid members get a public missed-round mark.
5. **Complete** — after every member has received once, the circle closes.
   Full history is verifiable from contract events and tx hashes.

## How to run (one command)

Requires only Node ≥ 18 — no install step, no network, no wallet:

```bash
bash scripts/demo.sh        # runs unit tests, then serves the demo UI
# open http://localhost:8080
```

The demo UI runs the exact contract state machine in the browser
([`frontend/simulator.js`](frontend/simulator.js) mirrors
[`contracts/lingkar/src/lib.rs`](contracts/lingkar/src/lib.rs)
function-for-function, including error names) and derives real `W…`
deposit addresses live. Click **Contribute** for each member to fill a pot
and watch the payout rotate; use **Advance past round deadline** + **Claim
payout** to see the shortfall path.

Run the tests alone:

```bash
node --test "tests/*.test.mjs"   # 13 tests: CAP-84 vector, rotation,
                                 # conservation, double-pay, shortfall…
```

## Contract

| Function | Who | What |
|---|---|---|
| `create_circle(organizer, token, contribution, seats, round_duration_ledgers) → u64` | organizer | New circle; organizer = seat 0 |
| `join_circle(circle_id, member) → u64` | member | Take next seat; returns muxed id; auto-activates when full |
| `cancel_circle(circle_id, organizer)` | organizer | Cancel before the circle fills (no funds held yet) |
| `contribute(circle_id, member, deposit_to: MuxedAddress)` | member | Pay via own `W…` deposit address |
| `contribute_plain(circle_id, member)` | member | Fallback for pre-`W…` SDKs |
| `claim_payout(circle_id, member)` | round recipient | Claim shortfall pot after deadline |
| `close_round(circle_id)` | anyone | Keeper close of an expired round |
| `get_circle` / `get_member` / `get_seat_member` / `muxed_id_of` / `circle_count` | anyone | Views |

Built with **soroban-sdk v30** (Protocol 30); building requires
**stellar-cli v30.0.0+**:

```bash
cargo test                              # contract unit tests
STELLAR_IDENTITY=<testnet-identity> bash scripts/deploy-testnet.sh
```

## Honest status

Built for Stellar Hacks: Full Orbit (submissions opened 14 Dec 2026;
deadline 30 Dec 03:00 WIB). **Deployed on Stellar testnet 19 Dec 2026:**

- **Contract ID:** `CB7V3SOJZQCNWREMCTI2I4C2MFYG7V65OBXNNTHAVX23JJG7XSNEQWAJ`
- Deploy tx: `9f21cc1f018e4b7d500628c7a65e7b6cef6244868dd3f9c2ed01c168cd46e084`
- Demo circle 0: 5 members, 1 XLM/round (native token SAC
  `CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC`).
  create_circle tx `69703e6ac5a77f1113cb5e3e9a2293408d305c4176de9f35e01457019afc83a5`;
  round 0 completed via `contribute_plain` (5 txs, pot paid to seat 0);
  round 1 completed via the muxed `contribute` path — each member paid to
  their own `W…` deposit address, e.g. seat 0
  `WB7V3SOJZQCNWREMCTI2I4C2MFYG7V65OBXNNTHAVX23JJG7XSNEQAAAAAAAAAAAACOLK`
  tx `39a614c886028997b712ee66895d06c2dc8d103835c210e5280fc91ccd6c54a1`,
  pot paid to seat 1. Verify any of these on a testnet explorer / RPC
  `getTransaction`.
- Verified: `cargo test` 8/8, Node tests 13/13 (incl. CAP-84 vector),
  `stellar contract build` wasm 14,011 bytes.
- The demo UI still runs the state machine locally in the browser
  (simulated balances) and derives real `W…` addresses from the deployed
  contract id; it does not yet sign testnet transactions from the browser.

Known design limits, stated plainly: rotation order is join order (no
bidding/shuffle variant yet); a shortfall round pays the partial pot rather
than carrying debt forward; missed marks are reputation only (no penalty
fee yet); one token per circle.

## Layout

```
contracts/lingkar/src/lib.rs    Soroban contract (arisan logic, muxed deposits)
contracts/lingkar/src/test.rs   Contract unit tests (cargo test)
frontend/index.html, app.js     Static demo UI (no build step)
frontend/simulator.js           JS mirror of the contract state machine
frontend/muxed.js               SEP-23 W… address codec (no dependencies)
tests/                          Node tests for simulator + codec
scripts/demo.sh                 One-command demo (tests + UI server)
scripts/deploy-testnet.sh       Testnet deploy (23 Dec spike)
docs/DESIGN.md                  Design notes and decision log
```

MIT licensed.
