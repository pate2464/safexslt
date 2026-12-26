# The safexslt guide

Documentation for people who run `sxsltproc`, the command-line tool, for people who use the Rust crate, and for people who link the C library.

| Chapter | What it covers |
|---|---|
| [install.md](install.md) | installing `sxsltproc`, or building it from source |
| [options.md](options.md) | every command-line option, how arguments are read, and the exit codes |
| [rust.md](rust.md) | using the `safexslt` crate from a Rust program |
| [browser.md](browser.md) | using it from JavaScript, in a browser or in Node |
| [capi.md](capi.md) | linking the C library (`crates/safexslt-capi`) into a program that uses libxslt |
| [exact-and-fixed.md](exact-and-fixed.md) | the second mode, without the mistakes of libxslt |
| [performance.md](performance.md) | how fast it is, compared with libxslt |
| [differences.md](differences.md) | the places where we are not identical to libxslt |
| [reading-the-code.md](reading-the-code.md) | a first walk through the source, for people who want to change it |

## What this project is

`safexslt` is a memory-safe Rust reimplementation of libxslt (XSLT 1.0 and EXSLT) and of its
`xsltproc` command. The goal is the same output as libxslt, byte for byte, so a program can swap one
for the other. The XML parser, the HTML parser, the XPath engine and the serializer are all ours too:
no C library is linked.

It is a beta. See the [README](../../README.md) for what has been measured
and [SECURITY.md](../../SECURITY.md) for what is not safe yet.