# Lingkar — design notes

## Why muxed contract addresses are the core, not a garnish

A pooled deposit contract normally attributes incoming payments with memos
(fragile, forgettable) or one contract/account per user (expensive, messy).
CAP-84 (Protocol 30) lets a contract address itself be muxed: one `C…`
contract, unlimited `W…` deposit addresses, each carrying a u64 id that
shows up in the token transfer event as `to_muxed_id`.

Lingkar makes that the contribution path itself: `contribute` takes the
member's `W…` address as a `MuxedAddress` argument, the contract verifies
`address() == itself && id() == member.muxed_id`, and the SEP-41 transfer
lands on the muxed address. Attribution is therefore produced by the token
contract's event in the same transaction that moves the money — an indexer
or judge can reconstruct who paid which round from events alone, without
trusting Lingkar's own bookkeeping.

Fallback honesty: JS SDK < 17.3.0 cannot parse `W…` addresses, so
`contribute_plain` keeps the same accounting with a plain destination.
It is labelled a fallback everywhere; the demo and the testnet seed run
should use the muxed path.

## Decisions

- **Rotation = join order; organizer is seat 0** and receives first, matching
  the common arisan host convention. No bidding/shuffle in v1.
- **Auto-payout when the pot fills** so funds never sit waiting on the
  recipient; **shortfall claim after deadline** so one missing member cannot
  freeze the circle. Keeper `close_round` prevents stalls.
- **Missed marks are public and permanent** (`missed_rounds` on the member
  record + `Payout.missed_count`). Social collateral is the enforcement
  mechanism arisan already runs on; a penalty fee is a possible extension,
  not v1.
- **Shortfall pays the partial pot** and advances. Carrying debt into later
  rounds complicates conservation; v1 keeps every round self-contained.
- **Seats capped at 50** to bound the per-round member iteration in
  `settle_round`.
- **Muxed id = circle_id × 1000 + seat**: unique across circles, human-
  readable in events (circle 3 seat 4 → 3004), far inside u64.
- **JS simulator mirrors the contract** so the demo and the rule tests run
  with zero toolchain; the Rust tests assert the same scenarios on-chain
  types. Divergence between the two is a bug.

## Open risks for the 23 Dec spike (in order)

1. Toolchain install size/time (Rust + wasm target + stellar-cli v30) —
   confirm sizes before installing; pivot gate end of 23 Dec per PLAN.md.
2. soroban-sdk v30 API drift in the scaffold (contractevent syntax,
   `register_stellar_asset_contract_v2`, token client `MuxedAddress`
   argument) — first `cargo test` will surface it.
3. Whether testnet is on Protocol 30 and accepts `W…` destinations in SAC
   `transfer` + as a `MuxedAddress` contract argument end-to-end.
4. JS SDK ≥ 17.3.0 encoding of the `W…` argument for the frontend/seed
   script; cross-check `frontend/muxed.js` output against the SDK.
5. Wasm target path in `scripts/deploy-testnet.sh`
   (`wasm32v1-none` vs `wasm32-unknown-unknown`) — verify from build output.
