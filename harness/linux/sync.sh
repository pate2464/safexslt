#!/usr/bin/env bash
# Copy the working tree to a Linux-native folder (building on /mnt/c is very slow). Prints that folder.
set -euo pipefail
src=$(cd "$(dirname "$0")/../.." && pwd); dst=${SAFEXSLT_LINUX:-$HOME/safexslt-linux}
if [ "$src" != "$dst" ]; then
  mkdir -p "$dst"
  # Nearly all the time is looking at files over /mnt/c, so the folders with thousands of them are copied side by side.
  big=() pids=()
  for d in third_party/libxslt third_party/libxml2 third_party/xalan-test third_party/corpus tests docs; do
    [ -d "$src/$d" ] || continue  # not there: the last rsync removes the old copy
    big+=(--exclude="/$d"); mkdir -p "$dst/$d"
    rsync -a --delete --exclude='__pycache__' "$src/$d/" "$dst/$d/" & pids+=($!)
  done
  rsync -a --delete --exclude='/target*' --exclude=/.git --exclude=/harness/.venv --exclude='__pycache__' \
    --exclude=/reports/run --exclude=/third_party/capi --exclude=/third_party/release-src \
    --exclude=/fuzz/target "${big[@]}" "$src/" "$dst/" & pids+=($!)
  for p in "${pids[@]}"; do wait "$p"; done
fi
echo "$dst"
