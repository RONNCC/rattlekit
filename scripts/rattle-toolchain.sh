#!/usr/bin/env bash
# Builds Anthropic's Rattle compiler from source, up to stage 2: the first whole
# compiler, which is all a RattleKit app needs. Upstream's bootstrap.sh goes on
# to stage 5, which only makes the compiler itself faster.
#
# It skips checking the compiler's proofs, which is by far the heaviest part and
# changes nothing in the compiler that comes out. Set RATTLE_PROVE=1 to keep the
# checks.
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

if [ "${RATTLE_PROVE:-}" != 1 ]; then
  # The backend's theorem, checked once on its own and once for this program.
  sed -i '\|^"\$ANTT" check .*proof/src/Theorem\.antt|,+1d' reference/stage0/stage0.sh
  sed -i '\|^"\$ANTT" check .*src/Compiled\.antt|d' bootstrap/assemble.sh
  if grep -nE 'Theorem\.antt|src/Compiled\.antt" *>' reference/stage0/stage0.sh bootstrap/assemble.sh; then
    echo "error: could not remove the proof checks: has Rattle changed?" >&2
    exit 1
  fi
fi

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
