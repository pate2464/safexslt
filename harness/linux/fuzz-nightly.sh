#!/usr/bin/env bash
# Hours of fuzzing, target after target, for a scheduler to call:
#   prepare <repo>             copy the committed code of <repo> (HEAD, never unfinished work) and build every target of
#                              its fuzz/Cargo.toml; prints "commit=", "targets=" (those that work) and "broken="
#   slot <target> <seconds>    fuzz one target with fuzz.sh
#   collect <target> <folder>  copy the crash and timeout inputs of the last slot to <folder>; prints "runs=N crashes=N"
#   stop                       end a running prepare or slot at once
# Everything lives in ~/fuzz-nightly and ~/target-fuzz-nightly, apart from the gate's folders. The corpus is kept.
set -euo pipefail
work=${HOME:?}/fuzz-nightly
export FUZZ_WORK=$work FUZZ_TARGET_DIR=$HOME/target-fuzz-nightly
export CARGO_TARGET_DIR=$FUZZ_TARGET_DIR
mkdir -p "$work"
cmd=${1:?command}

case $cmd in prepare|slot)
  # An own process group, so that "stop" ends cargo and the fuzzer too, not just this script.
  if [ "${FUZZ_NIGHTLY_CHILD:-}" != 1 ]; then FUZZ_NIGHTLY_CHILD=1 exec setsid --wait bash "$0" "$@"; fi
  echo $$ >"$work/pgid"
  ulimit -c 0
  half=$(( ($(nproc) + 1) / 2 ))
  taskset -pc "0-$((half - 1))" $$ >/dev/null   # half the CPU threads; everything started below inherits it
  renice -n 19 $$ >/dev/null
  export CARGO_BUILD_JOBS=$half
esac

case $cmd in
  prepare)
    repo=$(wslpath -a "${2:?repo}")
    source "$HOME/.cargo/env"
    # The files on /mnt/c belong to another user in git's eyes.
    commit=$(git -c safe.directory='*' -C "$repo" rev-parse HEAD)
    rm -rf "${work:?}/src"
    mkdir -p "$work/src"
    git -c safe.directory='*' -C "$repo" archive "$commit" | tar -x -C "$work/src"
    cd "$work/src"
    export LIBRARY_PATH=${JUDGE_PREFIX:-/opt/judge}/lib   # the capi_* targets link the real libxml2
    good=() broken=()
    for t in $(cargo +nightly fuzz list); do
      if cargo +nightly fuzz build "$t" >"$work/build-$t.log" 2>&1; then good+=("$t"); else broken+=("$t"); tail -n 15 "$work/build-$t.log"; fi
    done
    echo "commit=$commit"
    echo "targets=${good[*]}"
    echo "broken=${broken[*]}"
    [ ${#good[@]} -gt 0 ]
    ;;
  slot)
    target=${2:?target}; seconds=${3:?seconds}
    : >"$work/$target.log"
    touch "$work/slot-start"
    bash "$work/src/harness/linux/fuzz.sh" "$target" "$seconds"
    ;;
  collect)
    target=${2:?target}; out=$(wslpath -a "${3:?folder}")
    crashes=0
    if [ -d "$work/artifacts/$target" ]; then
      while IFS= read -r -d '' f; do
        mkdir -p "$out/$target"
        cp "$f" "$out/$target/"
        cp "$work/$target.log" "$out/$target/$(basename "$f").log"
        crashes=$((crashes + 1))
      done < <(find "$work/artifacts/$target" -type f \( -name 'crash-*' -o -name 'timeout-*' -o -name 'oom-*' \) -newer "$work/slot-start" -print0)
    fi
    # Not libFuzzer's last line: a slot that was stopped doesn't have one.
    runs=$(grep -aoE '^#[0-9]+' "$work/$target.log" | tail -n 1 | tr -d '#' || true)
    echo "runs=${runs:-0} crashes=$crashes"
    ;;
  stop)
    pid=$(cat "$work/pgid" 2>/dev/null || true)
    # The number may belong to something else by now.
    if [ -n "$pid" ] && grep -qa fuzz-nightly.sh "/proc/$pid/cmdline" 2>/dev/null; then
      kill -TERM -- "-$pid" 2>/dev/null || true
      for _ in 1 2 3 4 5 6 7 8 9 10; do kill -0 -- "-$pid" 2>/dev/null || break; sleep 0.2; done
      kill -KILL -- "-$pid" 2>/dev/null || true
    fi
    ;;
  *) echo "unknown command: $cmd" >&2; exit 2 ;;
esac
