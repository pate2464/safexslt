#!/usr/bin/env bash
# Build the Linux judge, the real libxml2 2.11.9 + libxslt 1.1.45 (with iconv): build-judge.sh <prefix>
# libxslt is built with CMake, as on Windows: its configure script refuses this libxml2 version.
set -euo pipefail
prefix=${1:-/opt/judge}
if "$prefix/bin/xsltproc" --version 2>/dev/null | grep -q 'libxml 21109, libxslt 10145'; then exit 0; fi
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT; cd "$work"
curl -fsSLO https://download.gnome.org/sources/libxml2/2.11/libxml2-2.11.9.tar.xz
curl -fsSLO https://download.gnome.org/sources/libxslt/1.1/libxslt-1.1.45.tar.xz
sha256sum -c <<'S'
780157a1efdb57188ec474dca87acaee67a3a839c2525b2214d318228451809f  libxml2-2.11.9.tar.xz
9acfe68419c4d06a45c550321b3212762d92f41465062ca4ea19e632ee5d216e  libxslt-1.1.45.tar.xz
S
tar xf libxml2-2.11.9.tar.xz; tar xf libxslt-1.1.45.tar.xz
(cd libxml2-2.11.9 && ./configure --prefix="$prefix" --with-iconv --without-python --disable-static >/dev/null && make -j"${JOBS:-6}" >/dev/null && make install >/dev/null)
cmake -G Ninja -S libxslt-1.1.45 -B b -DCMAKE_BUILD_TYPE=RelWithDebInfo -DBUILD_SHARED_LIBS=ON -DCMAKE_INSTALL_PREFIX="$prefix" \
  -DCMAKE_PREFIX_PATH="$prefix" -DCMAKE_INSTALL_RPATH="$prefix/lib" -DLIBXSLT_WITH_PYTHON=OFF -DLIBXSLT_WITH_TESTS=OFF \
  -DLIBXSLT_WITH_PROGRAMS=ON -DLIBXSLT_WITH_CRYPTO=ON >/dev/null
cmake --build b -j "${JOBS:-6}" --target install >/dev/null
"$prefix/bin/xsltproc" --version
