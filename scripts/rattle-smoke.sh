#!/usr/bin/env bash
# Builds every Rattle app with the CLI and drives each one in a real window.
# Needs RATTLE_STAGE, a display (xvfb-run), xdotool, xclip, ImageMagick and
# `rattlekit` on PATH.
#
#   scripts/rattle-smoke.sh SCREENSHOT_FOLDER
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
shots=$(mkdir -p "${1:?usage: rattle-smoke.sh SCREENSHOT_FOLDER}" && cd "$1" && pwd)
work=$(mktemp -d)
export XDG_DATA_HOME=$work/data
# The library says what the page loaded and which commands arrived.
export RATTLEKIT_LOG=1
app=
name=

# What can still be learnt from a failed run: the app's output, its processes,
# where each of its threads is, and the screen.
diagnose() {
  echo "---- output of $name"
  cat "$work/$name.log" || true
  echo "---- processes"
  ps -ef --forest | grep -vE 'ps -ef|grep' | grep -iE "webkit|$name" || true
  if command -v gdb > /dev/null && kill -0 "$app" 2> /dev/null; then
    echo "---- threads"
    sudo -n gdb -p "$app" -batch -ex 'set pagination off' -ex 'thread apply all bt 14' 2>&1 | tail -80 || true
  fi
  # The log is the one thing that can be read from outside the runner.
  import -window root -resize 400x -quality 40 "$work/screen.jpg" || return 0
  echo "---- screen (base64 jpg)"
  base64 -w 200 "$work/screen.jpg"
  echo "---- end of screen"
}

fail() {
  echo "FAIL: $*" >&2
  [ -z "$name" ] || diagnose
  exit 1
}

# wait_for COMMAND..: retries for up to two minutes.
wait_for() {
  for _ in $(seq 240); do
    "$@" 2> /dev/null && return
    sleep 0.5
  done
  return 1
}

# start NAME PROJECT: builds the app, then runs it until `stop`.
start() {
  name=$1
  (cd "$2" && rattlekit build)
  local binary=$2/target/rattle/$1
  [ -x "$binary" ] || fail "$1: no executable at $binary"
  (cd "$2" && exec "$binary") > "$work/$1.log" 2>&1 &
  app=$!
  # On a machine with no desktop, opening the window can wait half a minute for
  # theme and accessibility services that never start.
  local started=$SECONDS
  wait_for grep -qE "page asked for /(index.html)?: 200" "$work/$1.log" || fail "$1: the page never loaded"
  echo "$1: the page loaded after $((SECONDS - started))s"
  sleep 3
  kill -0 "$app" 2> /dev/null || fail "$1 exited on start"
}

stop() {
  kill -0 "$app" 2> /dev/null || fail "the app stopped by itself"
  kill "$app"
  wait "$app" || true
}

shot() {
  import -window root "$shots/$1.png"
  echo "---- screen $1 (base64 jpg)"
  import -window root -crop 820x660+0+0 -resize 75% -quality 55 jpg:- | base64 -w 200
  echo "---- end of screen"
}

# A sharper picture of the whole window, for people rather than for the log.
picture() {
  echo "---- screen $1-full (base64 jpg)"
  import -window root -crop 1040x700+0+0 +repage -quality 85 jpg:- | base64 -w 200
  echo "---- end of screen"
}

# The page calls Rattle on load; the reply and event are logged.
start rattle-hello "$root/examples/rattle-hello"
shot hello
wait_for grep -q "replied + emitted tick" "$work/rattle-hello.log" || fail "rattle-hello: no IPC round trip"
stop

# Type an item, press Enter, and find it in the saved data. Then go through
# the clipboard both ways and through the save dialog.
start rattle-todo "$root/examples/rattle-todo"
xdotool mousemove 120 82 click 1
xdotool type --delay 30 "written by CI"
xdotool key Return
wait_for grep -q "written by CI" "$XDG_DATA_HOME/com.example.rattle-todo/store.json" || fail "rattle-todo: the item was not saved"
sleep 1
shot todo
printf 'from the clipboard' | xclip -selection clipboard -i > /dev/null 2>&1
xdotool key ctrl+shift+v
wait_for grep -q "from the clipboard" "$XDG_DATA_HOME/com.example.rattle-todo/store.json" || fail "rattle-todo: nothing was pasted"
copied() { xclip -selection clipboard -o | grep "\[ \] written by CI" > /dev/null; }
xdotool key ctrl+shift+c
wait_for copied || fail "rattle-todo: the list was not copied"
xdotool key ctrl+e
wait_for xdotool search --name "^Save file$" > /dev/null || fail "rattle-todo: no save dialog"
sleep 2
shot save-dialog
xdotool key ctrl+a
xdotool type --delay 30 "$work/export.txt"
xdotool key Return
wait_for grep -q "from the clipboard" "$work/export.txt" || fail "rattle-todo: the list was not exported"
stop

# ChatApp as a demo: the composer has the cursor, so type and press Enter.
saved="$XDG_DATA_HOME/com.example.chatapp/store.json"
# A few earlier chats, so the pictures look like an app that has been used.
mkdir -p "$(dirname "$saved")"
python3 - "$saved" <<'PY'
import json, sys

titles = ["Draft a thank-you note", "Explain how tides work", "Plan a slow weekend"]
chats = [
    {"id": number, "title": title, "messages": [{"user": True, "text": title, "note": ""}]}
    for number, title in enumerate(titles, 1)
]
json.dump({"chats": chats}, open(sys.argv[1], "w"))
PY
unset ANTHROPIC_API_KEY ANTHROPIC_AUTH_TOKEN ANTHROPIC_BASE_URL CHATAPP_MODEL
start ChatApp "$root/examples/rattle-chatapp"
sleep 2
shot chatapp-empty
xdotool type --delay 30 "How does a chat app stream its replies?"
xdotool key Return
sleep 1.5
shot chatapp-streaming
wait_for grep -q "hello from ChatApp" "$saved" || fail "chatapp: the demo reply was not saved"
sleep 3
shot chatapp
picture chatapp
# A second message goes into the same chat, without clicking back into the box.
xdotool type --delay 30 "And a second question"
xdotool key Return
wait_for grep -q "Another canned one" "$saved" || fail "chatapp: no second reply"
# A new chat, stopped while its reply is still arriving.
xdotool key ctrl+n
sleep 1
xdotool type --delay 30 "Stop this one"
xdotool key Return
sleep 0.7
shot chatapp-stop-button
xdotool key Escape
wait_for grep -q '"note":"demo reply · stopped"' "$saved" || fail "chatapp: the reply was not stopped"
stop

# Then against a stand-in for the model's API, to drive the real request path.
rm -rf "$XDG_DATA_HOME/com.example.chatapp"
python3 "$root/scripts/stand-in-api.py" "$work/port" "$work/requests" &
api=$!
wait_for test -s "$work/port" || fail "the stand-in API did not start"
export ANTHROPIC_API_KEY=not-a-real-key ANTHROPIC_BASE_URL="http://127.0.0.1:$(cat "$work/port")"
start ChatApp "$root/examples/rattle-chatapp"
sleep 2
xdotool type --delay 30 "Say hello"
xdotool key Return
wait_for grep -q 'Hello from the \\"stand-in\\".' "$saved" || fail "chatapp: the streamed reply was not saved"
xdotool type --delay 30 "Again"
xdotool key Return
wait_for grep -q '"role": *"assistant"' "$work/requests" || fail "chatapp: the history was not sent back"
grep -q '"x-api-key": "not-a-real-key"' "$work/requests" || fail "chatapp: the key was not sent"
# An error from the API is shown, in its own words.
sleep 1
xdotool type --delay 30 "Refuse me"
xdotool key Return
wait_for grep -q "Could not get a reply: the stand-in says no" "$saved" || fail "chatapp: the error was not shown"
shot chatapp-connected
stop
kill "$api"
unset ANTHROPIC_API_KEY ANTHROPIC_BASE_URL
# Packaged, so it can be tried without the compiler; CI keeps the file.
(cd "$root/examples/rattle-chatapp" && rattlekit bundle)

# What `rattlekit init` writes has to build and run.
rattlekit init "$work/fresh" --name fresh --ci
# Test this checkout's library, not the commit the template pins.
sed -i "s|^rattlekit = { git = [^}]*}|rattlekit = { path = \"$root/crates/rattlekit\", default-features = false }|" "$work/fresh/image/Cargo.toml"
start fresh "$work/fresh"
wait_for grep -q 'command "rk_view"' "$work/fresh.log" || fail "fresh: the page never asked for its screen"
sleep 1
shot fresh
stop

# The package has to hold a working app. Installing it needs root, so only CI
# goes that far.
(cd "$work/fresh" && rattlekit bundle)
deb=("$work"/fresh/target/bundle/fresh_*.deb)
# grep reads the whole listing: with `pipefail`, `grep -q` leaving early fails
# the pipeline.
dpkg-deb -c "${deb[0]}" | grep "usr/bin/fresh$" > /dev/null || fail "fresh: no executable in the package"
if [ -n "${CI:-}" ]; then
  sudo -n apt-get install -y "${deb[0]}"
  name=installed
  (cd / && exec /usr/bin/fresh) > "$work/installed.log" 2>&1 &
  app=$!
  wait_for grep -q 'command "rk_view"' "$work/installed.log" || fail "the installed app never asked for its screen"
  stop
fi

echo "Rattle apps OK"
