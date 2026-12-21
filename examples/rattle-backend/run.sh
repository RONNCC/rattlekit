#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"

echo "NOTE: Linking stub/backend_stub.c (C test double, NOT compiled from Rattle)."
echo "See README.md for the Rattle toolchain blocker."
cargo run --manifest-path Cargo.toml -j4
