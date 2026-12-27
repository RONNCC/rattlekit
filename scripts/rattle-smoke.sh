#!/usr/bin/env bash
# Builds every Rattle app with the CLI and drives each one in a real window.
# Needs RATTLE_STAGE, a display (xvfb-run), xdotool, ImageMagick and
# `rattlekit` on PATH.
#
#   scripts/rattle-smoke.sh SCREENSHOT_FOLDER
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
shots=$(mkdir -p "${1:?usage: rattle-smoke.sh SCREENSHOT_FOLDER}" && cd "$1" && pwd)
work=$(mktemp -d)
export XDG_DATA_HOME=$work/data
app=

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

# start NAME PROJECT: builds the app, then runs it until `stop`.
start() {
  (cd "$2" && rattlekit build)
  local binary=$2/target/rattle/$1
  [ -x "$binary" ] || fail "$1: no executable at $binary"
  (cd "$2" && exec "$binary") > "$work/$1.log" 2>&1 &
  app=$!
  sleep 5
  kill -0 "$app" 2> /dev/null || { cat "$work/$1.log"; fail "$1 exited on start"; }
}

stop() {
  kill -0 "$app" 2> /dev/null || fail "the app stopped by itself"
  kill "$app"
  wait "$app" || true
}

shot() {
  import -window root "$shots/$1.png"
}

# The page calls Rattle on load; the reply and event are logged.
start rattle-hello "$root/examples/rattle-hello"
shot hello
grep -q "replied + emitted tick" "$work/rattle-hello.log" || { cat "$work/rattle-hello.log"; fail "rattle-hello: no IPC round trip"; }
stop

# Type an item, press Enter, and find it in the saved data.
start rattle-todo "$root/examples/rattle-todo"
xdotool mousemove 120 82 click 1
xdotool type --delay 30 "written by CI"
xdotool key Return
sleep 2
shot todo
grep -q "written by CI" "$XDG_DATA_HOME/com.example.rattle-todo/store.json" || { cat "$work/rattle-todo.log"; fail "rattle-todo: the item was not saved"; }
stop

# What `rattlekit init` writes has to build and run.
rattlekit init "$work/fresh" --name fresh --ci
# Test this checkout's library, not the commit the template pins.
sed -i "s|^rattlekit = { git = [^}]*}|rattlekit = { path = \"$root/crates/rattlekit\", default-features = false }|" "$work/fresh/image/Cargo.toml"
start fresh "$work/fresh"
shot fresh
stop

echo "Rattle apps OK"
