# Changelog

What changed, in plain words. The format follows [Keep a Changelog](https://keepachangelog.com), the version numbers
[Semantic Versioning](https://semver.org). Before 1.0 the Rust interface can change with every minor version.

## 0.1.0 (not released yet)

The first release.

### The command and the crate
- XSLT 1.0 and XPath 1.0 with their own XML parser, HTML parser and serializer, without `unsafe` code and without C libraries.
- The EXSLT modules common, crypto, date, dynamic, functions, math, saxon, sets and strings.
- `sxsltproc`, which takes the options of `xsltproc`. It installs with pip and cargo, or as a single file.
- A Rust interface: compile a stylesheet once, run it from many threads, with messages and errors as values.
- `--fixed` (`Mode::Fixed` in Rust) corrects 31 mistakes of libxslt that are copied otherwise.

### The C library
- Takes the place of `libxslt` 1.1.45 and `libexslt` 0.8.25 on Windows, Linux and macOS. The real `xsltproc` and the XSLT tests of PHP, lxml
  and xmlstarlet pass on it.
- A second package, `safexslt-fixed`, has the corrections as its default.

### Known problems
- The C library takes longer than libxslt, 1.9 to 3.3 times for tiny documents in a loop. The command is about as fast as `xsltproc`
  ([figures](docs/guide/performance.md)).
- Some internal functions of the C library do nothing ([the list](docs/guide/capi.md#known-limits)).
- The few places where the output differs are in [differences.md](docs/guide/differences.md).
