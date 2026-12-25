#!/usr/bin/env bash
# Build our libxslt.so.1 and libexslt.so.0 the way the real ones are built: build-capi.sh <folder> [asan|fixed]
# fixed: the libraries of the second package, which correct the mistakes of libxslt by default.
# Every Linux command that loads our C library takes it from here, so all of them test the same files.
#
# cargo's own cdylib is not good enough: rustc hands the linker an anonymous version script, which can't be combined with
# libxslt.syms (GNU ld refuses, lld silently drops the versions). So cargo only makes a static library and gcc links it.
set -euo pipefail
out=${1:?folder}; kind=${2:-release}
root=$(cd "$(dirname "$0")/../.." && pwd); cd "$root"
prefix=${JUDGE_PREFIX:-/opt/judge}
export CARGO_TARGET_DIR=${CAPI_TARGET_DIR:-$HOME/target-capi} LIBRARY_PATH=$prefix/lib CARGO_INCREMENTAL=0
cargo=(cargo) lib=$CARGO_TARGET_DIR/release
if [ "$kind" = asan ]; then
  # --target keeps the instrumentation out of build scripts. The runtime comes from gcc's libasan.so, which the callers preload.
  triple=x86_64-unknown-linux-gnu; lib=$CARGO_TARGET_DIR/$triple/release
  export CARGO_BUILD_TARGET=$triple RUSTFLAGS="-Zsanitizer=address"
  cargo=(cargo +nightly)
fi
features=(); [ "$kind" != fixed ] || features=(--features fixed)
mkdir -p "$out"
link() {  # crate, library name, soname, version script, more linker arguments
  nice -n 10 "${cargo[@]}" rustc --release -q -p "$1" ${features[@]+"${features[@]}"} --crate-type staticlib
  gcc -shared -o "$out/.$3.$$" -Wl,--whole-archive "$lib/lib$2.a" -Wl,--no-whole-archive -Wl,--gc-sections \
    -Wl,--version-script="$4" -Wl,-soname,"$3" "${@:5}" -L"$prefix/lib" -lxml2 -lgcc_s -lm -lc
  mv "$out/.$3.$$" "$out/$3"
}
link safexslt-capi xslt libxslt.so.1 crates/safexslt-capi/libxslt.syms
# The real libexslt has no symbol versions; it exports exslt* and nothing else.
script=$(mktemp); trap 'rm -f "$script"' EXIT
echo '{ global: exslt*; local: *; };' >"$script"
link safexslt-exslt-capi exslt libexslt.so.0 "$script" "$out/libxslt.so.1"
