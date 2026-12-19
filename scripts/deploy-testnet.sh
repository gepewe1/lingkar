#!/usr/bin/env bash
# Deploy Lingkar to Stellar testnet. FOR THE 23 DEC SPIKE — not run during
# the 19 Dec scaffold (no Rust / stellar-cli toolchain on that machine).
#
# Prerequisites (install sizes to confirm before installing):
#   - Rust toolchain + wasm32 target (rustup)
#   - stellar-cli v30.0.0 or newer (required to build soroban-sdk v30)
#   - A testnet identity funded via Friendbot (free, testnet only)
#
# Usage: STELLAR_IDENTITY=<identity-name> bash scripts/deploy-testnet.sh
set -euo pipefail
cd "$(dirname "$0")/.."

: "${STELLAR_IDENTITY:?set STELLAR_IDENTITY to a funded testnet identity name}"

echo "== toolchain =="
cargo --version
stellar --version

echo "== unit tests =="
cargo test

echo "== build wasm =="
stellar contract build

WASM="target/wasm32v1-none/release/lingkar.wasm"
echo "== deploy to testnet =="
CONTRACT_ID="$(stellar contract deploy \
  --wasm "$WASM" \
  --source "$STELLAR_IDENTITY" \
  --network testnet)"
echo "LINGKAR_CONTRACT_ID=$CONTRACT_ID"
echo "Next: record this id + deploy tx hash in README.md, then seed a demo"
echo "circle (create_circle + join_circle x4) and run one full round."
