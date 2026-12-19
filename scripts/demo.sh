#!/usr/bin/env bash
# One-command demo: run the unit tests, then serve the static UI.
# Requires only Node >= 18. No install step, no network, no wallet.
set -euo pipefail
cd "$(dirname "$0")/.."
node --test "tests/*.test.mjs"
exec node scripts/serve.mjs "${1:-8080}"
