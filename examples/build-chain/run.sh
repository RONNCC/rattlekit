#!/usr/bin/env bash
# End-to-end build chain for a RattleKit app. Each stage is asserted; any failure
# exits non-zero with the stage name.
#
#   1. rattlekit CLI builds (cargo build -p rattlekit-cli)
#   2. example host builds (rattlekit-build build.rs, generate_context!/generate_handler!)
#   3. UI assets are embedded in the host binary (frontendDist compiled in)
#   4. host smoke-runs: timeout stops it (124), it does not crash
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"
host="$here/host"
marker="build-chain-marker-7f3a"
cli_timeout="${RATTLEKIT_CLI_TIMEOUT:-5}"

fail() {
    echo "FAIL $1: $2" >&2
    exit 1
}

pass() {
    echo "PASS $1: $2"
}

# 1. CLI builds.
cargo build -p rattlekit-cli --manifest-path "$root/Cargo.toml" >/dev/null ||
    fail "cli" "cargo build -p rattlekit-cli failed"
cli="${CARGO_TARGET_DIR:-$root/target}/debug/rattlekit"
[ -x "$cli" ] || fail "cli" "rattlekit binary not found at $cli"
pass "cli" "rattlekit CLI built: $cli"

# 2. Host builds. RATTLEKIT_CONFIG points build.rs and generate_context! at the
#    app root config, as the rattlekit CLI does.
RATTLEKIT_CONFIG="$here/rattlekit.json" cargo build --manifest-path "$host/Cargo.toml" >/dev/null ||
    fail "host" "cargo build of the example host failed"
host_bin="$host/target/debug/build-chain-host"
[ -x "$host_bin" ] || fail "host" "host binary not found at $host_bin"
pass "host" "host built: $host_bin"

# 3. UI assets embedded.
grep -aq "$marker" "$host_bin" ||
    fail "assets" "UI marker $marker not found in the host binary (frontendDist not embedded)"
pass "assets" "UI embedded (marker $marker found in host binary)"

# 4. Smoke run. The webview keeps the event loop alive, so timeout killing it
#    (124) means it started and stayed up; any other exit is a crash.
RATTLEKIT_CONFIG="$here/rattlekit.json" timeout 15 "$host_bin" >/dev/null 2>&1
code=$?
[ "$code" -eq 124 ] || fail "smoke" "host exited with $code, expected timeout (124)"
pass "smoke" "host ran 15s and was stopped by timeout"

# The CLI is asserted end to end too: doctor exits 1 without `rattle` on PATH,
# but must never crash (exit codes above 1 would be a panic or bad usage).
RATTLEKIT_CONFIG="$here/rattlekit.json" timeout "$cli_timeout" "$cli" doctor >/dev/null 2>&1
code=$?
[ "$code" -eq 0 ] || [ "$code" -eq 1 ] ||
    fail "cli-run" "rattlekit doctor exited with $code, expected 0 or 1 (no rattle toolchain)"
pass "cli-run" "rattlekit doctor ran (exit $code)"

echo "build chain OK"
