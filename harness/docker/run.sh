#!/usr/bin/env bash
# Things that run in the hosts image, on our libxslt.so.1 and libexslt.so.0. Called by harness/linux/run.sh:
#   run.sh [hosts.py arguments]                 the tests of PHP, lxml and xmlstarlet -> reports/run/hosts/hosts.json
#   run.sh package wheel|deb|tarball [fixed]    build a package and test it -> reports/run/hosts/package/
#   run.sh image                                build the image and nothing else
#   run.sh memcheck asan|valgrind [names]       the C test programs under a memory checker -> reports/run/hosts/memcheck/
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd); cd "$root"
image=${HOSTS_IMAGE:-safexslt-hosts}
log=$(mktemp)
docker build -q -f harness/docker/Dockerfile --target hosts -t "$image" harness >/dev/null 2>"$log" || { tail -n 40 "$log" >&2; rm -f "$log"; exit 1; }
rm -f "$log"
[ "${1:-}" != image ] || exit 0
lib=$root/third_party/capi/ours
case " $* " in
  *" asan "*) lib=$lib-asan; bash harness/linux/build-capi.sh "$lib" asan ;;
  " package "*" fixed ") lib=$lib-fixed; bash harness/linux/build-capi.sh "$lib" fixed ;;
  *) bash harness/linux/build-capi.sh "$lib" ;;
esac
script=hosts.py; user=(-u "$(id -u):$(id -g)" --tmpfs /tmp:exec)
if [ "${1:-}" = memcheck ]; then script=memcheck.py; set -- "$2" "$root" "${@:3}"; fi
if [ "${1:-}" = package ]; then
  case ${2:-} in wheel|tarball) ;; deb) user=(-u 0:0 -e "OWNER=$(id -u):$(id -g)") ;; *) echo "usage: package wheel|deb|tarball [fixed]" >&2; exit 2 ;; esac   # dpkg -i needs root
  script=package.py; set -- "$2" "$root" "${3:-exact}"
fi
out=$root/reports/run/hosts; mkdir -p "$out"
# SYS_PTRACE: AddressSanitizer's leak check stops the program's threads with ptrace.
cpus=${JOBS:-6}; [ "$cpus" -le "$(nproc)" ] || cpus=$(nproc)   # Docker refuses more than the machine has (GitHub's has 2)
docker run --rm --network none --cpus "$cpus" --memory 6g --cap-add SYS_PTRACE "${user[@]}" -e HOME=/tmp -e "JOBS=${JOBS:-6}" \
  -v "$lib:/ours:ro" -v "$root:$root:ro" -v "$root/harness/docker:/harness:ro" -v "$out:/out" \
  "$image" python3 -B "/harness/$script" "$@"
