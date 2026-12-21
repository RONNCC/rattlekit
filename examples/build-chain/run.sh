#!/usr/bin/env bash
# End-to-end build chain for a RattleKit app. Each stage is asserted; any failure
# exits non-zero with the stage name.
#
#   1. rattlekit CLI builds (cargo build -p rattlekit-cli)
#   2. example host builds (rattlekit-build build.rs, generate_context!/generate_handler!)
#   3. UI assets are embedded in the host binary (frontendDist compiled in)
#   4. host smoke-runs: it starts, stays up for N seconds, and is killed
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"
host="$here/host"
marker="build-chain-marker-7f3a"
cli_timeout="${RATTLEKIT_CLI_TIMEOUT:-5}"
smoke_seconds="${RATTLEKIT_SMOKE_SECONDS:-15}"

fail() {
    echo "FAIL $1: $2" >&2
    exit 1
}

pass() {
    echo "PASS $1: $2"
}

# Portable `timeout`: runs the command in the background, kills it after
# $1 seconds, and exits 124 when it had to kill it. GNU timeout is absent on
# stock macOS, so this uses only sleep and kill.
run_limited() {
    local seconds="$1"
    shift
    "$@" &
    local pid=$!
    ( sleep "$seconds"; kill -0 "$pid" 2>/dev/null && kill "$pid" ) &
    local watchdog=$!
    wait "$pid"
    local code=$?
    kill "$watchdog" 2>/dev/null
    wait "$watchdog" 2>/dev/null
    # 143 is SIGTERM: the watchdog killed it, so report GNU timeout's 124.
    [ "$code" -eq 143 ] && return 124
    return "$code"
}

# 1. CLI builds.
cargo build -p rattlekit-cli --manifest-path "$root/Cargo.toml" >/dev/null ||
    fail "cli" "cargo build -p rattlekit-cli failed"
cli="${CARGO_TARGET_DIR:-$root/target}/debug/rattlekit"
[ -x "$cli" ] || fail "cli" "rattlekit binary not found at $cli"
pass "cli" "rattlekit CLI built: $cli"

# 2. Host builds. RATTLEKIT_CONFIG points build.rs and generate_context! at the
#    app root config, as the rattlekit CLI does. The host shares the CLI's
#    CARGO_TARGET_DIR so both binaries land under the same target tree.
host_target="${CARGO_TARGET_DIR:-$host/target}"
RATTLEKIT_CONFIG="$here/rattlekit.json" cargo build --manifest-path "$host/Cargo.toml" >/dev/null ||
    fail "host" "cargo build of the example host failed"
host_bin="$host_target/debug/build-chain-host"
[ -x "$host_bin" ] || fail "host" "host binary not found at $host_bin"
pass "host" "host built: $host_bin"

# 3. UI assets embedded.
grep -aq "$marker" "$host_bin" ||
    fail "assets" "UI marker $marker not found in the host binary (frontendDist not embedded)"
pass "assets" "UI embedded (marker $marker found in host binary)"

# 4. Smoke run. The webview keeps the event loop alive, so being killed after
#    the limit (124) means it started and stayed up; any other exit is a crash.
RATTLEKIT_CONFIG="$here/rattlekit.json" run_limited "$smoke_seconds" "$host_bin" >/dev/null 2>&1
code=$?
[ "$code" -eq 124 ] || fail "smoke" "host exited with $code, expected the $smoke_seconds s limit (124)"
pass "smoke" "host ran $smoke_seconds s and was stopped by run_limited"

# The CLI is asserted end to end too: doctor exits 1 without `rattle` on PATH,
# but must never crash (exit codes above 1 would be a panic or bad usage).
RATTLEKIT_CONFIG="$here/rattlekit.json" run_limited "$cli_timeout" "$cli" doctor >/dev/null 2>&1
code=$?
[ "$code" -eq 0 ] || [ "$code" -eq 1 ] ||
    fail "cli-run" "rattlekit doctor exited with $code, expected 0 or 1 (no rattle toolchain)"
pass "cli-run" "rattlekit doctor ran (exit $code)"

echo "build chain OK"
