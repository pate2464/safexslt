#!/usr/bin/env bash
# Lay out a prefix that a compiler and a program can use: stage.sh <folder with our two .so files> <prefix>
#
# The libraries come from harness/linux/build-capi.sh, which gives them the real names and symbol versions. The headers are
# those of libxslt 1.1.45 as its own build installs them; XSLT_HEADERS names another folder with libxslt/ and libexslt/.
set -euo pipefail
libraries=${1:?folder with libxslt.so.1 and libexslt.so.0}; prefix=${2:?prefix}
here=$(cd "$(dirname "$0")" && pwd); root=$(cd "$here/../../../.." && pwd)
headers=${XSLT_HEADERS:-$here/../../include}

install -d "$prefix"/{bin,lib/pkgconfig,include/libxslt,include/libexslt,share/doc/safexslt}
for so in libxslt.so.1 libexslt.so.0; do
  install -m 644 "$libraries/$so" "$prefix/lib/$so"
  strip --strip-unneeded "$prefix/lib/$so"
  ln -sf "$so" "$prefix/lib/${so%.*}"
done
install -m 644 "$headers"/libxslt/*.h "$prefix/include/libxslt/"
install -m 644 "$headers"/libexslt/*.h "$prefix/include/libexslt/"
[ -f "$prefix/include/libxslt/xsltconfig.h" ] || { echo "$headers does not hold the installed headers" >&2; exit 1; }

# pkg-config knows where the file lies, so the folder can be moved.
pc() {  # name, version, description, needs, library
  cat >"$prefix/lib/pkgconfig/$1.pc" <<EOF
prefix=\${pcfiledir}/../..
libdir=\${prefix}/lib
includedir=\${prefix}/include

Name: $1
Version: $2
Description: $3
Requires: $4
Cflags: -I\${includedir}
Libs: -L\${libdir} -l$5
EOF
}
pc libxslt 1.1.45 "XSLT library (safexslt)" libxml-2.0 xslt
pc libexslt 0.8.25 "EXSLT Extension library (safexslt)" "libxml-2.0, libxslt" exslt
install -m 755 "$here/xslt-config" "$prefix/bin/xslt-config"

install -m 644 "$root"/{LICENSE-MIT,LICENSE-APACHE,NOTICE} "$here/../libxslt-Copyright.txt" "$prefix/share/doc/safexslt/"
