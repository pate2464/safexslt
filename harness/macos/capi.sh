#!/usr/bin/env bash
# The macOS half of the C library's tests, for the weekly CI job: capi.sh [folder for failing cases]
# Builds the real libxml2 2.11.9 and libxslt 1.1.45 into $JUDGE_PREFIX (the job caches it), our two .dylib files and the C test
# programs, then compares the two libraries with harness/capi/run.py: the programs, the exports, and the real xsltproc.
set -euo pipefail
out=${1:-/tmp/capi-failures}
root=$(cd "$(dirname "$0")/../.." && pwd); cd "$root"
export JUDGE_PREFIX=${JUDGE_PREFIX:?a folder}
jobs=$(sysctl -n hw.ncpu)
brew list libgcrypt >/dev/null 2>&1 || brew install -q libgcrypt >/dev/null   # EXSLT crypto; the real library links it, also from the cache
export CPATH="$(brew --prefix)/include"   # gcrypt.h includes gpg-error.h, which Homebrew keeps in a folder of its own
if [ ! -x "$JUDGE_PREFIX/bin/xsltproc" ]; then
  work=$(mktemp -d)
  (
    cd "$work"
    curl -fsSLO https://download.gnome.org/sources/libxml2/2.11/libxml2-2.11.9.tar.xz
    curl -fsSLO https://download.gnome.org/sources/libxslt/1.1/libxslt-1.1.45.tar.xz
    shasum -a 256 -c - <<'S'
780157a1efdb57188ec474dca87acaee67a3a839c2525b2214d318228451809f  libxml2-2.11.9.tar.xz
9acfe68419c4d06a45c550321b3212762d92f41465062ca4ea19e632ee5d216e  libxslt-1.1.45.tar.xz
S
    tar xf libxml2-2.11.9.tar.xz; tar xf libxslt-1.1.45.tar.xz
    common=(-DCMAKE_BUILD_TYPE=RelWithDebInfo -DBUILD_SHARED_LIBS=ON "-DCMAKE_INSTALL_PREFIX=$JUDGE_PREFIX" "-DCMAKE_INSTALL_RPATH=$JUDGE_PREFIX/lib")
    cmake -S libxml2-2.11.9 -B x "${common[@]}" -DLIBXML2_WITH_ZLIB=OFF -DLIBXML2_WITH_LZMA=OFF -DLIBXML2_WITH_PYTHON=OFF -DLIBXML2_WITH_TESTS=OFF \
      -DLIBXML2_WITH_PROGRAMS=OFF >/dev/null
    cmake --build x -j "$jobs" --target install >/dev/null
    cmake -S libxslt-1.1.45 -B s "${common[@]}" "-DCMAKE_PREFIX_PATH=$JUDGE_PREFIX;$(brew --prefix libgcrypt);$(brew --prefix)" -DLIBXSLT_WITH_PYTHON=OFF \
      -DLIBXSLT_WITH_TESTS=OFF -DLIBXSLT_WITH_PROGRAMS=ON -DLIBXSLT_WITH_CRYPTO=ON >/dev/null
    cmake --build s -j "$jobs" --target install >/dev/null
  )
  rm -rf "$work"
fi
"$JUDGE_PREFIX/bin/xsltproc" --version | head -n 1
otool -D "$JUDGE_PREFIX"/lib/lib{xml2.2,xslt.1,exslt.0}.dylib | grep -v ':$'   # the real install names
ours=$root/third_party/capi/ours; mkdir -p "$ours"
target=${CARGO_TARGET_DIR:-target}/release
cargo rustc --release -q -p safexslt-capi --crate-type cdylib -- -L "native=$JUDGE_PREFIX/lib"
cp "$target/libxslt.dylib" "$ours/libxslt.1.dylib"     # the name that programs ask for; cargo can't produce it
ln -sf libxslt.1.dylib "$ours/libxslt.dylib"           # the name -lxslt asks for
cargo rustc --release -q -p safexslt-exslt-capi --crate-type cdylib -- -L "native=$ours" -L "native=$JUDGE_PREFIX/lib"
cp "$target/libexslt.dylib" "$ours/libexslt.0.dylib"
otool -L "$ours/libxslt.1.dylib" "$ours/libexslt.0.dylib"
python3 harness/capi/build.py
python3 harness/capi/run.py --out "$out" || { head -c 6000 "$out"/*; exit 1; }   # the log says what went wrong
