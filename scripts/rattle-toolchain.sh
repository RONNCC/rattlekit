#!/usr/bin/env bash
# Builds Anthropic's Rattle compiler from source, up to stage 2: the first whole
# compiler, which is all a RattleKit app needs. Upstream's bootstrap.sh goes on
# to stage 5, which only makes the compiler itself faster.
#
#   scripts/rattle-toolchain.sh RATTLE_CHECKOUT 1|2
#
# Stage 1 takes hours and needs about 16 GiB of memory. It resumes where an
# earlier run stopped. The result of stage 2 is RATTLE_CHECKOUT/rattle/build.
set -euo pipefail

checkout=${1:?usage: rattle-toolchain.sh RATTLE_CHECKOUT 1|2}
stage=${2:?usage: rattle-toolchain.sh RATTLE_CHECKOUT 1|2}
cd "$checkout/rattle"
# shellcheck source=/dev/null
source bootstrap/steps.sh
export ANTT_CACHE_DIR=$PWD/build/stage1/antt-cache
mkdir -p build/stage1 build/stage2

(cd ../antt && rustup target add "$musl")
build_antt
generate_sources
bootstrap/mounts/generate.sh

case $stage in
  1) compile_with_antt build/stage1/bootstrap ;;
  2)
    compile_with_prover build/stage1/bootstrap build/stage2
    build_image
    link build/stage1/bootstrap build/stage2 rattle --image "$image"
    ;;
  *) echo "unknown stage: $stage" >&2; exit 2 ;;
esac
