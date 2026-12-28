#!/usr/bin/env bash
# For CI: puts the newest compiler an earlier run of this repository uploaded
# for $RATTLE_REV into STAGE_FOLDER, and says `found=true` if there was one.
# Only artifacts made by this repository's own branches count: a fork's pull
# request can upload an artifact too, and this one gets executed.
#
#   scripts/rattle-reuse.sh STAGE_FOLDER
set -euo pipefail

stage=${1:?usage: rattle-reuse.sh STAGE_FOLDER}
work=$(mktemp -d)
ids=$(gh api "repos/$GITHUB_REPOSITORY/actions/artifacts?name=rattle-compiler&per_page=50" --jq '
  [.artifacts[]
   | select(.expired | not)
   | select(.workflow_run.head_repository_id == .workflow_run.repository_id)]
  | sort_by(.created_at) | reverse | .[:5] | .[].id')

for id in $ids; do
  gh api "repos/$GITHUB_REPOSITORY/actions/artifacts/$id/zip" > "$work/artifact.zip" || continue
  rm -rf "$work/out" && mkdir -p "$work/out"
  unzip -q "$work/artifact.zip" -d "$work"
  tar -xzf "$work/rattle-compiler.tar.gz" -C "$work/out"
  if grep -qF "anthropics/rattle $RATTLE_REV," "$work/out/SOURCE"; then
    mkdir -p "$stage"
    cp -a "$work/out/." "$stage/"
    echo "found=true" >> "$GITHUB_OUTPUT"
    echo "reused artifact $id"
    exit 0
  fi
done
echo "no earlier compiler for $RATTLE_REV: building it"
