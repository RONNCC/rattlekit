#!/bin/sh
# Copy the shared UI kit from the crate (where it is embedded) to the places
# that consume it: the repo root (ui/rattlekit.css, for app authors) and the
# docs site (docs/site/rattlekit.css, so the site styles itself with the kit).
# Run from anywhere; writes only when a copy differs.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
src="$root/crates/rattlekit/ui/rattlekit.css"
for dst in "$root/ui/rattlekit.css" "$root/docs/site/rattlekit.css"; do
  mkdir -p "$(dirname "$dst")"
  if ! cmp -s "$src" "$dst"; then
    cp "$src" "$dst"
    echo "synced $dst"
  fi
done
