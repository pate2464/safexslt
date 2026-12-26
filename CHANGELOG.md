# Changelog

What changed, in plain words. The format follows [Keep a Changelog](https://keepachangelog.com), the version numbers
[Semantic Versioning](https://semver.org). Before 1.0 the Rust interface can change with every minor version.

## 0.1.1 (2026-12-26)

Faster on Linux, and one more answer like libxslt's.

- The command takes 0.80 times as long as `xsltproc` with real-world stylesheets on Linux (0.85 before), and 0.79 on Windows as before
  ([figures](docs/guide/performance.md)).
- The C library takes 1.12 times as long as libxslt with real-world stylesheets on Linux (1.18 before). Small documents are copied faster too.
- `/.//.` as a selection finds only the document, as in libxslt. With `--fixed` it finds all nodes, and `.//.` includes the context node: that is
  correction 32.
- New: a build for the browser, with a [playground](https://pate2464.github.io/safexslt/) and a [guide](docs/guide/browser.md), and
  [a guide to the code](docs/guide/reading-the-code.md).

## 0.1.0 (2026-12-25)

The first release.

### The command and the crate
- XSLT 1.0 and XPath 1.0 with their own XML parser, HTML parser and serializer, without `unsafe` code and without C libraries.
- The EXSLT modules common, crypto, date, dynamic, functions, math, saxon, sets and strings.
- `sxsltproc`, which takes the options of `xsltproc`. It installs with pip and cargo, or as a single file.
- A Rust interface: compile a stylesheet once, run it from many threads, with messages and errors as values.
- Faster than `xsltproc`: 0.79 times its time with real-world stylesheets on Windows, 0.85 on Linux, about 0.75 on macOS ([figures](docs/guide/performance.md)).
- `--fixed` (`Mode::Fixed` in Rust) corrects 31 mistakes of libxslt that are copied otherwise.

### The C library
- Takes the place of `libxslt` 1.1.45 and `libexslt` 0.8.25 on Windows, Linux and macOS. The real `xsltproc` and the XSLT tests of PHP, lxml
  and xmlstarlet pass on it.
- A second package, `safexslt-fixed`, has the corrections as its default.

### Known problems
- The C library takes longer than libxslt, up to 2.5 times for tiny documents in a loop ([figures](docs/guide/performance.md)).
- Some internal functions of the C library do nothing ([the list](docs/guide/capi.md#known-limits)).
- The few places where the output differs are in [differences.md](docs/guide/differences.md).
