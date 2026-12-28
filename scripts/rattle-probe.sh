#!/usr/bin/env bash
# Temporary: why does a Rattle app hang opening its window on the runner?
set -u
root=$(cd "$(dirname "$0")/.." && pwd)
export RATTLEKIT_LOG=1
echo "DBUS_SESSION_BUS_ADDRESS=${DBUS_SESSION_BUS_ADDRESS:-unset} XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-unset}"
(cd "$root/examples/rattle-hello" && rattlekit build > /dev/null)
(cd "$root/examples/hello/host" && RATTLEKIT_CONFIG=../rattlekit.json cargo build -q)
rattle=$root/examples/rattle-hello/target/rattle/rattle-hello
rust=$(find "$root/examples/hello/host/target/debug" -maxdepth 1 -type f -executable | head -1)

probe() {
  local label=$1 start=$SECONDS loaded=never
  shift
  "$@" > /tmp/probe.log 2>&1 &
  local pid=$!
  for _ in $(seq 40); do
    grep -q "page asked for /index.html" /tmp/probe.log && { loaded="after $((SECONDS - start))s"; break; }
    sleep 1
  done
  echo "== $label: page loaded $loaded; greet lines: $(grep -c -E 'command "greet"|message from window' /tmp/probe.log)"
  kill "$pid" 2> /dev/null
  wait "$pid" 2> /dev/null
}

probe "rust app" "$rust"
probe "rattle app" "$rattle"
probe "rattle app, no session bus" env DBUS_SESSION_BUS_ADDRESS=disabled: "$rattle"
probe "rattle app, private session bus" dbus-run-session -- "$rattle"
echo "== trace of the rattle app's main thread"
timeout 12 strace -tt -e trace=poll,ppoll,sendmsg,recvmsg,connect,restart_syscall -o /tmp/strace.txt "$rattle" > /dev/null 2>&1
wc -l /tmp/strace.txt
grep -vE "resource temporarily|EAGAIN" /tmp/strace.txt | cut -c1-220 | head -60
echo ...
tail -15 /tmp/strace.txt | cut -c1-220
