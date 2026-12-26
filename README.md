# safexslt

[![CI](https://github.com/pate2464/safexslt/actions/workflows/ci.yml/badge.svg)](https://github.com/pate2464/safexslt/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/pate2464/safexslt?color=bc4c00)](https://github.com/pate2464/safexslt/releases)
[![PyPI](https://img.shields.io/pypi/v/safexslt?color=3775a9)](https://pypi.org/project/safexslt/)
[![crates.io](https://img.shields.io/crates/v/safexslt?color=bc4c00)](https://crates.io/crates/safexslt)
[![docs.rs](https://img.shields.io/docsrs/safexslt)](https://docs.rs/safexslt)
[![Licence](https://img.shields.io/badge/licence-MIT%20or%20Apache--2.0-blue)](#licence)
[![Rust 1.85+](https://img.shields.io/badge/rust-1.85%2B-bc4c00?logo=rust)](docs/guide/install.md)
[![Stars](https://img.shields.io/github/stars/pate2464/safexslt?style=flat&logo=github)](https://github.com/pate2464/safexslt/stargazers)

**A memory-safe replacement for libxslt, written in Rust.** It runs XSLT 1.0 and EXSLT stylesheets and gives the same output as
libxslt 1.1.45, byte for byte: as the command `sxsltproc`, as a Rust crate, and as a C library that takes the place of `libxslt`.

**[Try it in your browser](https://pate2464.github.io/safexslt/)**, or run it without installing anything first:

```sh
uvx --from safexslt sxsltproc style.xsl input.xml
```

> **Status: beta.** Everything we compare with libxslt gives the same result on Windows and Linux: its own tests, Xalan's tests and
> real stylesheets (DocBook, yelp-xsl, gtk-doc, AsciiDoc). The C library passes the XSLT tests of PHP, lxml and xmlstarlet. It has not
> been used in production yet, so try it with your stylesheets first.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/speed-dark.svg">
  <img alt="Time compared with xsltproc on real-world stylesheets: 0.79 on Windows, 0.80 on Linux, about 0.75 on macOS" src="docs/assets/speed-light.svg">
</picture>

With real-world stylesheets the command takes 0.79 times as long as `xsltproc` on Windows, 0.80 times on Linux and about 0.75 times on
macOS. The C library is slower than libxslt: [all figures](docs/guide/performance.md).

## Why
libxslt sits behind `xsltproc`, PHP's XSL extension, Python's lxml, GNOME and many documentation toolchains. It is a C library with a
history of memory-corruption bugs and few people to look after it: its
[long-time maintainer stepped down in 2025](https://discourse.gnome.org/t/stepping-down-as-libxslt-maintainer/27615) before a new one
took over, and [Chrome is removing XSLT](https://developer.chrome.com/docs/web-platform/deprecating-xslt) for security reasons. The
stylesheets are still out there, and they need something safe to run on.

## How compatible is it?
Measured on 2026-12-25 against the real `xsltproc` (libxslt 1.1.45, libxml2 2.11.9). A case passes when the output is identical byte
for byte, or when both programs report an error.

| What | Windows | Linux |
|---|---|---|
| `sxsltproc`: libxslt's own tests, Xalan's tests and our own cases | 4233 of 4233 | 4233 of 4233 |
| `sxsltproc`: DocBook XSL, yelp-xsl, gtk-doc, AsciiDoc | 24 of 24 | 24 of 24 |
| C library: our test programs | 45 of 46 | 46 of 46 |
| C library: real `xsltproc` running on it | 370 of 370 | 370 of 370 |
| C library: replacement for libexslt | 100 of 100 | 100 of 100 |
| PHP's `ext/xsl` tests on our `libxslt.so` | – | 50 of 50 |
| lxml's XSLT tests on our `libxslt.so` | – | 306 of 306 |
| xmlstarlet's XSLT tests on our `libxslt.so` | – | 75 of 75 |

Two things to know when you read these numbers:
- The one C program that doesn't pass on Windows crashes in the real library there, so there is nothing to compare with.
- The C library takes 1.1 to 1.2 times as long as libxslt for whole runs, and more for tiny documents.

macOS runs the unit tests and the tests of the C library, but not the comparison of the command with the real `xsltproc`.
[Where it differs from libxslt](docs/guide/differences.md) lists what is known.

## Install
| What | How |
|---|---|
| The command `sxsltproc` | `pip install safexslt` (or `pipx`, `uv tool`), `cargo install sxsltproc`, or a ready-made program from the [releases](https://github.com/pate2464/safexslt/releases) |
| The Rust crate | `cargo add safexslt` |
| JavaScript, in browsers and Node | WebAssembly, built from this repository: see [the browser guide](docs/guide/browser.md) |
| The C library | a zip for Windows, a `.tar.gz` or `.deb` for Linux from the [releases](https://github.com/pate2464/safexslt/releases): see [the C library](docs/guide/capi.md) |

[Installing](docs/guide/install.md) has the details, also for building from source with Rust 1.85 or later.

## Use it
`sxsltproc` takes the same arguments as `xsltproc`:

```sh
sxsltproc style.xsl input.xml > output.html
```

From a Rust program, use the `safexslt` crate ([docs/guide/rust.md](docs/guide/rust.md)):

```rust
let style = safexslt::Compiler::new().compile_file("style.xsl")?;
let output = style.run().string_param("title", "Report").transform_file("input.xml")?;
```

By default the mistakes of libxslt are copied too, because existing stylesheets may depend on them. `--fixed` gives the answers that the
specifications ask for instead: [32 corrections](docs/guide/exact-and-fixed.md).

The [guide](docs/guide/README.md) covers every option, the Rust crate, the C library, and the places where the output is not identical.

If the output differs from `xsltproc`, please [open an issue](https://github.com/pate2464/safexslt/issues) with the stylesheet and
the input. That is the most useful thing you can do for the project.

## What "memory-safe" covers
- **The `sxsltproc` tool and the `safexslt` crates** are Rust, contain no `unsafe` code of their own and use no C libraries. That includes the
  XML and HTML parsers, XPath and the serializer. A few crates they use have some, such as `dlmalloc`, the allocator on Windows.
- **The C library (`safexslt-capi`)** has to exchange documents with the program that loads it, as libxml2 structures. It contains
  `unsafe` code at that boundary, and the host's C libxml2 is still in the process. It is safer than libxslt, not fully memory-safe.
  How to link it: [docs/guide/capi.md](docs/guide/capi.md); what does not work yet:
  [docs/guide/differences.md](docs/guide/differences.md).
- **Panics:** a bug that panics inside the C library is caught at the exported function, which answers NULL or -1. Running out of
  memory or stack still ends the host program.

See [SECURITY.md](SECURITY.md) for how to report a vulnerability.

## How it is tested
Every change has to pass formatting, clippy with warnings as errors, more than 4,000 unit tests, and the comparison with the real libxslt on
Windows and Linux, in which no case that passed before may fail. Besides that there are eight fuzz targets, random stylesheets that both
programs have to agree on, AddressSanitizer and Valgrind runs of the C library, and long runs with PHP and lxml that watch the memory.

## Repository
New to the code? [How to read this code](docs/guide/reading-the-code.md) follows one small stylesheet through it.
[ARCHITECTURE.md](ARCHITECTURE.md) is the full map.

| Path | What it is |
|---|---|
| `crates/safexslt-xpath` | XPath 1.0 engine |
| `crates/safexslt` | XML and HTML parsing, stylesheet compiler, runtime, serializer |
| `crates/sxsltproc` | The command-line tool |
| `crates/safexslt-capi` | The C library with libxslt's interface |
| `tests/cases` | Our own comparison cases |
| `harness`, `fuzz` | The comparison with libxslt, the gate, corpora, fuzzing |

## Contributing
Bug reports with a stylesheet, pull requests and tests are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence
[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), whichever you prefer. Credits are in [NOTICE](NOTICE).

## Stars
<a href="https://www.star-history.com/#pate2464/safexslt&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=pate2464/safexslt&type=Date&theme=dark">
    <img alt="Stars of this repository over time" src="https://api.star-history.com/svg?repos=pate2464/safexslt&type=Date" width="600">
  </picture>
</a>
