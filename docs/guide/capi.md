# The C library

A program that uses libxslt passes libxml2 documents in and expects libxml2 documents back.
`crates/safexslt-capi` builds a library with libxslt's own interface, so such a program can load
safexslt instead of libxslt without changing its code;
[differences.md](differences.md) lists the known differences.

## What it is

- It exports every name of libxslt 1.1.45's public headers (the export comparison against the real
  `libxslt.dll` passes: all 19 header groups). More than 250 functions are implemented.
- The XML and HTML parsing, the XPath engine and the serializer are all safexslt's own. The library
  only exchanges documents with the host through libxml2's structures.
- It calls libxml2 functions that allocate, build or free. It never calls libxml2's parsing, XPath or
  serializing functions.
- It is the only crate in the workspace that contains `unsafe` code, and only at that boundary.

## Build it

```sh
cargo build --release -p safexslt-capi
```

The output is `target/release/xslt.dll` on Windows, `libxslt.so` on Linux and `libxslt.dylib` on
macOS. On macOS the library carries the install name `@rpath/libxslt.dylib`, so a host adds its own
`-Wl,-rpath` entry to find it at run time.

## What you need

- **The host's libxml2.** The library imports libxml2's alloc/build/free functions by name, so
  `libxml2.dll` (Windows) or `libxml2` (Linux, macOS — link with `-lxml2`) must be present at run
  time. A program written against libxslt already has libxml2. The structure layouts are pinned
  against libxml2 2.11.9; other versions are not tested.
- **libxslt's headers.** They are in the packages and in `crates/safexslt-capi/include`, unchanged. The
  test programs in `harness/capi/tests/` (for example `basic.c`) are compiled and linked against the
  real libxslt and then run with our library swapped in — that is how the comparison works.

## Swap it in

On Windows, copy or rename the build output to `libxslt.dll` and put it where the loader finds it —
next to your program, or in a directory on the DLL search path. The test harness does exactly that:
it copies `target/release/xslt.dll` into a folder as `libxslt.dll`, keeps the real `libxml2.dll`
beside it, and runs the programs from that folder.

On Linux the build carries the real library's soname and symbol versions; the same suites run there, and
the test suites of PHP and Python hosts run on it. On macOS a weekly job runs the C suites.

## Exact or fixed
With the environment variable `SAFEXSLT_MODE=fixed` the library gives the answers that the specifications ask for where libxslt is
wrong. It is read once, at the first call. Without it they are the same as libxslt's, except in the [second package](#packages). [This page](exact-and-fixed.md) lists what changes.

## Packages

The scripts in `crates/safexslt-capi/packaging/` build the packages of the
[releases](https://github.com/pate2464/safexslt/releases). You can run them yourself:

| Package | Command | How it is tried |
|---|---|---|
| Windows zip | `python windows/build.py` | `windows/test.py`: DocBook with the real `xsltproc`, C programs built from the zip |
| Linux tarball | `linux/tarball.sh <libraries> <output>` | `harness/linux/run.sh package tarball`: C programs built with its `libxslt.pc` and `xslt-config`, the real `xsltproc` |
| Debian package | `deb/build.sh <libraries> <output>` | `run.sh package deb`: next to Ubuntu's libxslt, PHP, lxml and xmlstarlet use ours; after removal they use Ubuntu's again |
| Python wheel (lxml) | `harness/linux/run.sh package wheel` | the same command: lxml's own XSLT tests |

`<libraries>` is the folder that `harness/linux/build-capi.sh` fills.
**The second package** corrects the mistakes of libxslt by default. It is the same source, built with the cargo feature `fixed`: `--fixed` for the
Windows script, `fixed` as the last word of the other commands (`build-capi.sh <libraries> fixed`, `run.sh package deb fixed`). Its name is
`safexslt-fixed`; the two Debian packages replace each other. `SAFEXSLT_MODE=exact` or `fixed` still decides in both.

None of them contains libxml2: they use the one the program already has. libxml2 2.14 and later have another binary
interface and are not supported.

## How it is tested

| Suite | What it runs | Result (Windows) |
|---|---|---|
| `capi` | Small C programs that call the exports directly | 45 of 46 (the real library crashes in the other) |
| `capi-exports` | Every name of libxslt's public headers is exported | 19 of 19 |
| `capi-xsltproc` | The real `xsltproc` running on our library | 370 of 370 |
| `capi-libexslt` | The replacement for libexslt | 100 of 100 |

The real `xsltproc` (libxslt 1.1.45 + libxml2 2.11.9) compiled and linked as usual, running on our
library, passes all 370 of libxslt's own test programs.

## Known limits

- About 80 of the exported names are steps inside libxslt's own compiler and run (its header files list
  them because its source files share them). safexslt does this work differently, so they exist but do
  nothing and answer NULL or -1:
  - compiling: `xsltAddTemplate`, `xsltGetTemplate`, `xsltFindTemplate`, `xsltAddKey`, `xsltCompileAttr`,
    `xsltEvalAVT`, `xsltStylePreCompute`, `xsltNamespaceAlias`, `xsltRegisterExtPrefix`, every
    `xsltParseStylesheet…`/`xsltParseGlobal…` for a single declaration, and the functions that free one table;
  - running: the function of each instruction (`xsltIf`, `xsltForEach`, `xsltCopyOf`, …), `xsltDocumentElem`,
    `xsltApplyAttributeSet`, `xsltNumberFormat`, and the variable stack (`xsltAddStackElemList`,
    `xsltLocalVariablePush`);
  - `xsltXPathCompile` and `xsltXPathCompileFlags`: compile with libxml2's `xmlXPathCompile` or
    `xmlXPathCtxtCompile`; every function here takes the result;
  - `xsltPointerList…`, which the headers hide, and `xsltDebugDumpExtensions`, `xsltDebug`.
- A debugger's hooks (`xsltSetDebuggerCallbacks`) are kept, but a transformation does not call them.
- `xsltAttrListTemplateProcess` does not apply `xsl:use-attribute-sets`.
- Building this crate needs Rust 1.99 or later, because it defines variadic C functions.

See [SECURITY.md](../../SECURITY.md) for the security boundary and [differences.md](differences.md)
for the full list of places where we are not identical to libxslt.