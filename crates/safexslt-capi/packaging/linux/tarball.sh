#!/usr/bin/env bash
# Make the Linux package: tarball.sh <folder with our two .so files> <output folder> [exact|fixed]
# exact (the default) or fixed is what the libraries were built for: the name and the README say it.
# One .tar.gz with a whole prefix (stage.sh says what is in it). Nothing is published.
set -euo pipefail
libraries=${1:?folder with libxslt.so.1 and libexslt.so.0}; out=${2:?output folder}; mode=${3:-exact}
here=$(cd "$(dirname "$0")" && pwd); root=$(cd "$here/../../../.." && pwd)
. "$here/version.sh"
version=$(safexslt_version "$root")
name=$(safexslt_name "$mode")-$version-linux-$(uname -m)
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
bash "$here/stage.sh" "$libraries" "$work/$name"
about_mode "$mode" >"$work/mode"
sed -e "s/@VERSION@/$version/" -e "/@MODE@/{r $work/mode" -e "d}" -e "s/@GLIBC@/$(glibc_needed "$work/$name"/lib/*.so.*)/" "$here/README.txt" >"$work/$name/README.txt"
# Fixed dates, order and owner: the same files always give the same tarball.
tar -C "$work" --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner -cf - "$name" | gzip -9n >"$out/$name.tar.gz"
echo "$out/$name.tar.gz"
