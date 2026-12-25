# Sourced by the package scripts: what a package has to say about itself.

# The version in Cargo.toml.
safexslt_version() { sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$1/Cargo.toml"; }

# The name of the package with this default: exact or fixed.
safexslt_name() {
  case $1 in
    exact) echo safexslt ;;
    fixed) echo safexslt-fixed ;;
    *) echo "exact or fixed, not $1" >&2; return 1 ;;
  esac
}

# One paragraph of the README. The same text stands in windows/build.py.
about_mode() {
  if [ "$1" = fixed ]; then
    printf '%s\n' "Where libxslt 1.1.45 makes a mistake, this package gives the answer of the" \
      "specification. The environment variable SAFEXSLT_MODE=exact gives libxslt's."
  else
    printf '%s\n' "Every answer is libxslt 1.1.45's, its mistakes included. The environment" \
      "variable SAFEXSLT_MODE=fixed gives the answer of the specification instead."
  fi
}

# The oldest glibc that has every function these libraries use.
glibc_needed() { objdump -T "$@" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -Vu | tail -n 1; }
