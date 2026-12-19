# AGENTS.md — Lingkar

Arisan (rotating savings circle) Soroban contract + static demo UI.
Stellar Hacks: Full Orbit entry; deadline 30 Dec 2026 03:00 WIB.

## Run

- Demo (tests + UI, Node ≥ 18 only): `bash scripts/demo.sh` → http://localhost:8080
- JS tests only: `node --test "tests/*.test.mjs"`
- Contract tests: `cargo test` (needs Rust; soroban-sdk v30)
- Testnet deploy: `STELLAR_IDENTITY=<name> bash scripts/deploy-testnet.sh`
  (needs stellar-cli v30.0.0+; testnet only, Friendbot funds, $0)

## Rules of the codebase

- `frontend/simulator.js` mirrors `contracts/lingkar/src/lib.rs`
  function-for-function, including error names. Change both together and
  keep both test suites green.
- Muxed ids are `circle_id * 1000 + seat`. The `W…` deposit address is
  derived client-side in `frontend/muxed.js` (SEP-23, version byte 0xb0).
  Never hand-roll address strings elsewhere.
- Honest-status rule: README must always state what is compiled/deployed/
  verified vs simulated. No contract id or tx hash goes in the README until
  it exists on testnet.
- No mainnet, no real funds, no paid services. Testnet only.
