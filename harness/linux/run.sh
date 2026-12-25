#!/usr/bin/env bash
# The Linux leg. From Windows, in the repo folder:  wsl -d Ubuntu-24.04 -- bash harness/linux/run.sh <command>
#   build | test [cargo test args] | difftest [difftest.py args] | fuzz <target> <seconds> | fuzzdiff [fuzzdiff.py args]
#   real [xsltproc args] | gate-linux
#   speed | speed-capi [speed.py args]   how long the command and the C library take, compared with the real ones
#   profile [xsltproc args]             CPU time, page faults, system calls and the busiest functions of one run
# Our C library, in place of the real libxslt.so.1 and libexslt.so.0:
#   capi [--case capi/basic]      the C test programs and the real xsltproc, compared with the real libraries
#   symbols                       exported names, symbol versions, SONAME and needed libraries (nm, readelf)
#   asan | valgrind [names]       the same programs with a memory checker: what is reported for ours and not for the real one
#   hosts [php|lxml|xmlstarlet] [--test <part of a name>] [--tool asan|valgrind] [--only-xslt]
#   package wheel|deb|tarball [fixed]  build a package from crates/safexslt-capi/packaging/ and test it in a container
#   soak php|python|docbook <minutes>   hours of work: crashes, wrong answers, growing memory -> reports/run/soak/
# It syncs the working tree to a Linux copy first. Reports come back to reports/run/linux/ in the Windows tree.
set -euo pipefail
src=$(cd "$(dirname "$0")/../.." && pwd)
# One run at a time: two of them would overwrite each other's files in the Linux copy.
exec 9>"${SAFEXSLT_LOCK:-$HOME/.safexslt-linux.lock}"
flock -w 2000 9 || { echo "another harness/linux/run.sh has been running for over 33 minutes" >&2; exit 1; }
started=$(date +%s.%N)
# Standard input is for the command (`real style.xsl - < input.xml`), not for the preparations.
exec 8<&0 </dev/null
dst=$(bash "$src/harness/linux/sync.sh")
export SYNC_SECONDS=$(python3 -c "import time; print(round(time.time() - $started, 1))")
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$HOME/target-linux} JUDGE_PREFIX=${JUDGE_PREFIX:-/opt/judge} JOBS=${JOBS:-$(python3 "$src/harness/threads.py")}
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-$JOBS} RUST_TEST_THREADS=${RUST_TEST_THREADS:-$JOBS}
ulimit -c 0
cmd=${1:?command}; shift
exec <&8 8<&-
back() {
  [ "$src" = "$dst" ] && return 0
  mkdir -p "$src/reports/run/linux"
  [ -d "$dst/reports/run" ] && rsync -a --delete "$dst/reports/run/" "$src/reports/run/linux/"
}
trap back EXIT
cd "$dst"
ours=$dst/third_party/capi/ours
build_capi() { bash harness/linux/build-capi.sh "$ours" && python3 harness/capi/build.py; }
build() { nice -n 10 cargo build --release -q -p sxsltproc; }
case $cmd in
  build) build ;;
  test) nice -n 10 cargo test --workspace --exclude safexslt-capi "$@" ;;
  difftest) build; nice -n 10 python3 harness/difftest.py --jobs "$JOBS" "$@" ;;
  fuzzdiff) build; nice -n 10 python3 harness/fuzzdiff.py "$@" ;;
  fuzz) bash harness/linux/fuzz.sh "$@" ;;
  real) cd "$src"; "$JUDGE_PREFIX/bin/xsltproc" "$@" ;;
  speed) build; python3 harness/speed.py "$@" ;;
  profile) build; python3 harness/linux/profile.py "$@" ;;
  speed-capi) build_capi; python3 harness/capi/speed.py "$@" ;;
  capi) build_capi; python3 harness/capi/run.py "$@" ;;
  symbols) build_capi; python3 harness/linux/symbols.py "$ours" "$JUDGE_PREFIX/lib" ;;
  asan|valgrind) build_capi; bash harness/docker/run.sh memcheck "$cmd" "$@" ;;
  soak)
    build_capi; bash harness/docker/run.sh image
    trap - EXIT   # hours later this copy belongs to someone else
    exec nice -n 15 bash harness/linux/soak.sh "${1:-}" "${2:-}" "$src" ;;
  package) bash harness/docker/run.sh package "$@" ;;
  hosts) bash harness/docker/run.sh "$@" ;;
  gate-linux) nice -n 10 python3 harness/linux/gate_linux.py "$@" ;;
  *) echo "unknown command: $cmd" >&2; exit 2 ;;
esac
