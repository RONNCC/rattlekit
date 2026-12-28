#!/usr/bin/env bash
# For CI, on a machine that has never had Rattle: the README's quick start after
# `cargo install`, with edits saved while `rattlekit dev` runs. Needs a display,
# ImageMagick, and GH_TOKEN for `rattlekit setup`.
#
#   scripts/rattle-quickstart.sh SCREENSHOT_FOLDER
set -euo pipefail

shots=$(mkdir -p "${1:?usage: rattle-quickstart.sh SCREENSHOT_FOLDER}" && cd "$1" && pwd)
export RATTLEKIT_LOG=1
unset RATTLE_STAGE
work=$(mktemp -d)
cd "$work"
log=$work/dev.log
dev=

step() { echo "== [${SECONDS}s] $*"; }

fail() {
  echo "FAIL: $*" >&2
  cat "$log" 2> /dev/null || true
  exit 1
}

# wait_for COUNT PATTERN: until the log of `dev` has COUNT lines matching
# PATTERN, for up to five minutes.
wait_for() {
  for _ in $(seq 600); do
    [ "$(grep -cE "$2" "$log" || true)" -ge "$1" ] && return
    kill -0 "$dev" 2> /dev/null || fail "rattlekit dev stopped"
    sleep 0.5
  done
  fail "never saw $1 of: $2"
}

step "rattlekit setup"
rattlekit setup
step "rattlekit init hello"
rattlekit init hello
cd hello

step "rattlekit dev"
rattlekit dev > "$log" 2>&1 &
dev=$!
trap 'kill "$dev" 2> /dev/null || true' EXIT
drawn='command "rk_view"'
wait_for 1 "$drawn"
step "the window has drawn the app"

sed -i 's|ui::heading("hello")|ui::heading("Edited while running")|' src/main.rt
wait_for 2 "$drawn"
step "rebuilt and reopened after a save"
sleep 2
import -window root -crop 820x360+0+0 +repage "$shots/quickstart.png"
echo "---- screen quickstart (base64 jpg)"
convert "$shots/quickstart.png" -quality 55 jpg:- | base64 -w 200
echo "---- end of screen"

cp src/main.rt "$work/good.rt"
echo 'fn broken(' >> src/main.rt
wait_for 1 "the last good build is still running"
pgrep -f "target/rattle/hello" > /dev/null || fail "a broken save closed the app"
cp "$work/good.rt" src/main.rt
wait_for 3 "$drawn"
step "kept running through a broken save, then recovered"

kill "$dev"
wait "$dev" || true
! pgrep -f "target/rattle/hello" > /dev/null || fail "the app outlived rattlekit dev"

step "rattlekit bundle"
rattlekit bundle
ls -l target/rattle/hello target/bundle/*.deb
wc -l src/main.rt
step "quick start OK"
