#!/bin/sh
# Copy the shared UI kit from the crate (where it is embedded) to the places
# that consume it: the repo root (ui/rattlekit.css, for app authors), the
# docs site landing page (docs/site/landing/rattlekit.css, served as a static
# asset), and the docs pages' theme (docs/site/.vitepress/theme/tokens.css,
# generated so VitePress gets the tokens without the kit's element rules).
# Run from anywhere; writes only when a copy differs.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
src="$root/crates/rattlekit/ui/rattlekit.css"
for dst in "$root/ui/rattlekit.css" "$root/docs/site/landing/rattlekit.css"; do
  mkdir -p "$(dirname "$dst")"
  if ! cmp -s "$src" "$dst"; then
    cp "$src" "$dst"
    echo "synced $dst"
  fi
done
tokens="$root/docs/site/.vitepress/theme/tokens.css"
mkdir -p "$(dirname "$tokens")"
tmp=$(mktemp)
{
  echo "/* Generated from crates/rattlekit/ui/rattlekit.css by scripts/sync-ui.sh; do not edit. */"
  sed -n '/^:root {/,/^}/p' "$src"
  # VitePress switches theme with a `dark` class, not the media query, so the
  # dark tokens must key off that class for the toggle to reach them.
  awk '
    /^@media \(prefers-color-scheme: dark\) \{/ { media = 1; next }
    media && /^  :root \{/ { print "html.dark {"; next }
    media && /^  \}/ { print "}"; media = 0; next }
    media { sub(/^  /, ""); print }
  ' "$src"
} > "$tmp"
if ! cmp -s "$tmp" "$tokens"; then
  mv "$tmp" "$tokens"
  echo "synced $tokens"
else
  rm -f "$tmp"
fi
