# Installing sxsltproc

The packages are not on PyPI and crates.io yet: for now take a ready-made program, or build it with cargo from the repository.

## With pip (not yet)

```sh
pip install safexslt
```

This puts the program `sxsltproc` next to Python's other commands. `pipx install safexslt` and `uv tool install safexslt` do the same
without touching your other packages. There are wheels for Windows (x64), Linux (x86-64 and ARM64, glibc 2.17 or later) and macOS
(Intel and Apple silicon); elsewhere pip builds it from source, which needs Rust.

## With cargo

```sh
cargo install --git https://github.com/pate2464/safexslt sxsltproc
```

## Ready-made programs

The [releases](https://github.com/pate2464/safexslt/releases) have an archive for each system above. Unpack it and run
`sxsltproc`; it is a single file. `SHA256SUMS` holds the checksums.

## From source

You need [Rust](https://rustup.rs) 1.85 or newer (the C library 1.99) and nothing else. `sxsltproc` links no C library. The crates it uses
are pure Rust: `chrono` for time zones, ICU4X for the order of letters in `xsl:sort`, and `dlmalloc` for memory on Windows.

```sh
git clone https://github.com/pate2464/safexslt
cd safexslt
cargo build --release -p sxsltproc
```

The program is `target/release/sxsltproc` (`sxsltproc.exe` on Windows).

To put it on your `PATH` instead:

```sh
cargo install --path crates/sxsltproc
```

## Run it

```sh
sxsltproc style.xsl input.xml > output.html
```

The first argument is the stylesheet, every argument after it is a document to transform, and the
result goes to standard output unless `-o` names a file. [options.md](options.md) lists every option.

A stylesheet that `xsltproc` accepts should give the same bytes here. If it does not, please
[open an issue](https://github.com/pate2464/safexslt/issues) with the stylesheet, the input and the
command you ran — that is the most useful thing you can report.

## Platforms

Windows and Linux are exercised on every change: the project runs its unit tests and compares its
output with the real `xsltproc` on both. macOS runs the unit tests and the tests of the C library every
week, but not the comparison of the command with the real `xsltproc`.

## The C library

`crates/safexslt-capi` builds a library with libxslt's own interface (`libxslt.so.1`, `libxslt.dll`)
so a program written against libxslt can load it instead. The releases have a zip for Windows, and a
`.tar.gz` and a Debian package for Linux. [capi.md](capi.md) explains how to use and build it, and
[SECURITY.md](../../SECURITY.md) has its known limits.

## Building the tests

The unit tests are ordinary cargo tests:

```sh
cargo test --workspace --exclude safexslt-capi --exclude safexslt-exslt-capi
```

The C library's own tests are excluded because they load the host's libxml2, which a source checkout
does not carry. The comparison with the real `xsltproc` needs Python (the harness) and the reference
programs, which are also outside a checkout; [CONTRIBUTING.md](../../CONTRIBUTING.md) explains how to run
them.