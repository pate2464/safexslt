#!/usr/bin/env bash
# Make the Debian package: build.sh <folder with our two .so files> <output folder> [exact|fixed]
#
# Debian's libxslt1.1 stays installed, because other packages depend on it. Ours lie in a folder of their own that the
# loader searches first; removing the package gives every program the old library back. Nothing is published.
# exact (the default) or fixed is what the libraries were built for. The two packages replace each other.
set -euo pipefail
libraries=${1:?folder with libxslt.so.1 and libexslt.so.0}; out=${2:?output folder}; mode=${3:-exact}
here=$(cd "$(dirname "$0")" && pwd); root=$(cd "$here/../../../.." && pwd)
. "$here/../linux/version.sh"
name=$(safexslt_name "$mode"); other=$(safexslt_name "$([ "$mode" = fixed ] && echo exact || echo fixed)")
version=$(safexslt_version "$root"); arch=$(dpkg --print-architecture)
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
pkg=$work/pkg folder=/usr/lib/safexslt doc=/usr/share/doc/$name
umask 022
install -d "$pkg/DEBIAN" "$pkg$folder" "$pkg$doc" "$pkg/etc/ld.so.conf.d"
for so in libxslt.so.1 libexslt.so.0; do
  install -m 644 "$libraries/$so" "$pkg$folder/$so"
  strip --strip-unneeded "$pkg$folder/$so"
done
# The files here are read in the order of their names, and the first folder with a library wins.
echo "$folder" >"$pkg/etc/ld.so.conf.d/00-safexslt.conf"
{
  echo "safexslt: MIT or Apache-2.0, your choice."; echo
  cat "$root/NOTICE"; echo
  cat "$root/LICENSE-MIT"; echo
  echo "The Apache License 2.0 is in /usr/share/common-licenses/Apache-2.0."; echo
  cat "$here/../libxslt-Copyright.txt"
} >"$pkg$doc/copyright"

cat >"$pkg/DEBIAN/control" <<EOF
Package: $name
Version: $version
Architecture: $arch
Maintainer: The safexslt contributors
Section: libs
Priority: optional
Installed-Size: $(du -sk --exclude=DEBIAN "$pkg" | cut -f1)
Depends: libc6 (>= $(glibc_needed "$pkg$folder"/*.so.*)), libgcc-s1, libxml2 (>= 2.9.14)
Conflicts: $other
Replaces: $other
Description: memory-safe replacement for libxslt$([ "$mode" = fixed ] && echo ", mistakes corrected")
 libxslt.so.1 and libexslt.so.0, written in Rust. While this package is
 installed, every program that uses these libraries gets this version. The
 ones of the distribution stay in place and come back after removal.
 .
$(about_mode "$mode" | sed "s/^/ /")
EOF
echo /etc/ld.so.conf.d/00-safexslt.conf >"$pkg/DEBIAN/conffiles"
# ldconfig runs after installing and after removing.
echo "activate-noawait ldconfig" >"$pkg/DEBIAN/triggers"
(cd "$pkg" && find usr etc -type f -print0 | sort -z | xargs -0 md5sum) >"$pkg/DEBIAN/md5sums"
SOURCE_DATE_EPOCH=0 dpkg-deb --root-owner-group -Zxz --build "$pkg" "$out/${name}_${version}_$arch.deb" >/dev/null
echo "$out/${name}_${version}_$arch.deb"
