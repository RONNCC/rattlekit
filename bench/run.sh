#!/usr/bin/env bash
# Build and measure RattleKit, Tauri 2 and Electron in one Linux container.
# Results: bench/out/results.md and results.json.
#   BASE=<image>       base image for bench/Dockerfile
#   JOBS=4             cargo build jobs
#   BUILD_RUNS=3       timed clean builds per app
#   MEMORY_RUNS=5      measured launches per app
#   DOCKER_ARGS=...    extra `docker run` arguments
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
image=rattlekit-bench
mkdir -p "$repo/bench/out"

docker build -t "$image" ${BASE:+--build-arg BASE="$BASE"} "$repo/bench"

commit=$(git -C "$repo" rev-parse --short HEAD 2>/dev/null || echo unknown)
# The checkout is mounted read-only and copied, so nothing is written to it
# besides bench/out. --shm-size: Chromium needs more than Docker's 64 MB.
# shellcheck disable=SC2086
docker run --rm --shm-size=1g ${DOCKER_ARGS:-} \
  -e JOBS="${JOBS:-4}" -e COMMIT="$commit" -e HOST_LOAD="$(uptime)" \
  -e BUILD_RUNS="${BUILD_RUNS:-3}" -e MEMORY_RUNS="${MEMORY_RUNS:-5}" \
  -v rattlekit-bench-cargo:/usr/local/cargo/registry \
  -v rattlekit-bench-npm:/root/.npm \
  -v "$repo:/src:ro" -v "$repo/bench/out:/out" "$image" bash -c '
    mkdir /work
    tar -C /src --exclude=target --exclude=node_modules --exclude=.git --exclude=out -cf - . | tar -C /work -xf -
    exec python3 /work/bench/measure.py'
