# sxsltproc

A memory-safe replacement for `xsltproc`: XSLT 1.0 and EXSLT, written in Rust without C libraries. It takes the same options
and writes the same output, byte for byte.

```sh
sxsltproc style.xsl input.xml > output.html
```

## Install

```sh
pip install safexslt        # or: pipx install safexslt, uv tool install safexslt
cargo install sxsltproc
```

Ready-made programs for Windows, Linux and macOS are on the
[release page](https://github.com/pate2464/safexslt/releases).

## Exact or fixed

By default every answer is the one of libxslt 1.1.45, its mistakes included. `--fixed` gives the answers that the
specifications ask for instead. [What changes](https://github.com/pate2464/safexslt/blob/main/docs/guide/exact-and-fixed.md).

## From Python

```python
import subprocess, safexslt

html = subprocess.run([safexslt.program(), "style.xsl", "input.xml"], check=True, capture_output=True).stdout
```

## More

- [All options](https://github.com/pate2464/safexslt/blob/main/docs/guide/options.md)
- [Where it differs from libxslt](https://github.com/pate2464/safexslt/blob/main/docs/guide/differences.md)
- [The Rust library `safexslt`](https://docs.rs/safexslt) and
  [the C library](https://github.com/pate2464/safexslt/blob/main/docs/guide/capi.md)

MIT or Apache-2.0, your choice.
