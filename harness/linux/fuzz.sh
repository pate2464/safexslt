#!/usr/bin/env bash
# Fuzz one target for some seconds: fuzz.sh <target from fuzz/Cargo.toml> <seconds>
# The capi_* targets go through our C API and load the real libxml2 from /opt/judge.
# Seeds come from tests/cases. Crashing inputs are kept in ~/fuzz-work/artifacts/<target>/. Runs on the Linux copy.
set -euo pipefail
target=${1:?a target, see fuzz/Cargo.toml}; seconds=${2:-60}
root=$(cd "$(dirname "$0")/../.." && pwd)
source "$HOME/.cargo/env"
work=${FUZZ_WORK:-$HOME/fuzz-work}
export CARGO_TARGET_DIR=${FUZZ_TARGET_DIR:-$HOME/target-fuzz}
export LIBRARY_PATH=${JUDGE_PREFIX:-/opt/judge}/lib LD_LIBRARY_PATH=${JUDGE_PREFIX:-/opt/judge}/lib
mkdir -p "$work/corpus/$target" "$work/artifacts/$target" "$work/cwd"
python3 "$root/harness/linux/seeds.py" "$target" "$root/tests/cases" "$work/corpus/$target"
cd "$root"
cargo +nightly fuzz build "$target" >/dev/null 2>"$work/build-$target.log" || { tail -n 30 "$work/build-$target.log"; exit 1; }
bin=$CARGO_TARGET_DIR/x86_64-unknown-linux-gnu/release/$target
cd "$work/cwd"   # relative names in mutated documents resolve in an empty folder
set +e
nice -n 15 "$bin" -max_total_time="$seconds" -timeout=10 -rss_limit_mb=2048 -max_len=16384 -close_fd_mask=1 \
  -artifact_prefix="$work/artifacts/$target/" "$work/corpus/$target" >"$work/$target.log" 2>&1
rc=$?
echo "$target: exit $rc; $(grep -aE '^(stat::number_of_executed_units|Done|SUMMARY)' "$work/$target.log" | tail -n 1)"
grep -aE "panicked at|ERROR: |Test unit written" -A1 "$work/$target.log" | tail -n 8
exit $rc
