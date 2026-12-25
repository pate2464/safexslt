#!/usr/bin/env bash
# soak.sh <php|python|docbook> <minutes> <Windows tree>: hours of work on our C library (harness/docker/soak.py says what is checked).
# Called by run.sh soak, which has built everything. It works on a snapshot and gives up run.sh's lock, so the gate can run meanwhile.
# Results: reports/run/soak/<date>-<kind>/ in the Windows tree.
set -euo pipefail
kind=${1:-}; minutes=${2:-}; src=${3:?}
case $kind in php|python|docbook) ;; *) echo "usage: soak php|python|docbook <minutes>" >&2; exit 2 ;; esac
[[ $minutes =~ ^[0-9]+$ ]] && [ "$minutes" -gt 0 ] || { echo "how many minutes?" >&2; exit 2; }
root=$(cd "$(dirname "$0")/../.." && pwd); image=${HOSTS_IMAGE:-safexslt-hosts}
work=$(mktemp -d "$HOME/soak-XXXXXX"); trap 'rm -rf "$work"' EXIT
mkdir -p "$work/repo/harness" "$work/repo/third_party" "$work/ours" "$work/out"
cp "$root"/third_party/capi/ours/*.so* "$work/ours/"
cp -r "$root/tests" "$work/repo/"
cp -r "$root/harness/capi" "$root/harness/corpus" "$root/harness/docker" "$work/repo/harness/"
cp -r "$root/third_party/corpus" "$work/repo/third_party/"
exec 9>&-   # run.sh's lock
set +e
docker run --rm --network none --cpus 4 --cpu-shares 256 --memory 4g -u "$(id -u):$(id -g)" -e HOME=/tmp -v "$work/ours:/ours:ro" -v "$work/repo:/repo:ro" \
  -v "$work/out:/out" --tmpfs /tmp:exec "$image" python3 -B /repo/harness/docker/soak.py "$kind" $((minutes * 60)) /repo
rc=$?
to=$src/reports/run/soak/$(date +%Y-%m-%d-%H%M)-$kind
mkdir -p "$to"; cp -r "$work/out/." "$to/"
echo "results: $to"
exit $rc
