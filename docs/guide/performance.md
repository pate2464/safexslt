# Performance

`sxsltproc` is about as fast as `xsltproc`. The C library is somewhat slower than libxslt, most of all when a program runs very
many tiny transformations.

Measured on 2026-12-25 on Windows 11 with an AMD Ryzen 7 7800X3D that did nothing else, against `xsltproc` with libxslt 1.1.45 and
libxml2 2.11.9. "Times" is our time divided by the original's: below 1 we are faster. We have not measured Linux and macOS.

## The command
Whole runs: start, compile the stylesheet, transform, write. Best of 7, the output of both programs is identical.

| What | Times |
|---|---|
| All 46 cases, geometric mean | 0.99 |
| The 25 cases with real-world stylesheets, geometric mean | 1.02 |
| DocBook XSL, short documents (9 cases) | 1.01 to 1.10 |
| DocBook XSL, one long article (480 ms against 435 ms) | 1.10 |
| yelp-xsl (4 cases) | 0.70 to 0.91 |
| gtk-doc (3 cases) | 1.04 to 1.08 |
| AsciiDoc (8 cases) | 1.00 to 1.11 |
| libxslt's XSLTMark programs (20 cases) | 0.76 to 1.02 |
| A report with sums over 300 rows (1 case) | 1.11 |

Most XSLTMark programs finish in 5 to 6 ms, and nearly all of that is the start of the process. They say little about the engine.

## The C library
The real `xsltproc` on our library and on libxslt, best of 5. "One transformation" leaves out loading the stylesheet.

| What | Whole run | One transformation |
|---|---|---|
| Real-world stylesheets (23 cases), geometric mean | 1.14 | 1.20 |
| the range | 0.89 to 1.24 | 0.84 to 1.56 |
| Small stylesheets (31 cases), geometric mean | 1.10 | 1.48 |
| the range | 0.90 to 1.45 | 0.44 to 2.50 |

A program that keeps one stylesheet and transforms tiny documents in a loop sees the largest difference: 33 to 268 microseconds per
document where libxslt needs 10 to 117, which is 1.9 to 3.3 times as long. The library has to copy each document out of libxml2's
structures and the result back into them.

## Measure it yourself
On Windows, with the real `xsltproc` in `third_party/capi/bin` ([CONTRIBUTING.md](../../CONTRIBUTING.md) says how to get it):

```sh
cargo build --release --workspace
uv run --project harness python harness/speed.py --runs 7
uv run --project harness python harness/capi/speed.py --runs 5
```

Close other programs first. On a busy computer the same comparison came out about 8% better for us, which is why only quiet runs count.
