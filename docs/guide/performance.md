# Performance

The command `sxsltproc` is faster than `xsltproc`: with real-world stylesheets it takes 0.79 times as long on Windows, 0.80 times on
Linux and about 0.75 times on macOS. The C library is somewhat slower than libxslt, most of all when a program runs very many tiny transformations.

Measured on 2026-12-26 (macOS: 2026-12-25) on an AMD Ryzen 7 7800X3D that did nothing else, with Windows 11 and with Ubuntu 24.04 in WSL 2, against `xsltproc`
with libxslt 1.1.45 and libxml2 2.11.9. "Times" is our time divided by the original's: below 1 we are faster.
The macOS figures come from a virtual machine of GitHub (Apple silicon), which is not as quiet: take them as a rough guide.

## The command
Whole runs: start, compile the stylesheet, transform, write. Best of 7, the output of both programs is identical.

| What | Windows | Linux | macOS |
|---|---|---|---|
| All 46 cases, geometric mean | 0.84 | 0.90 | 0.74 |
| The 25 cases with real-world stylesheets, geometric mean | 0.79 | 0.80 | 0.75 |
| DocBook XSL, short documents (9 cases) | 0.76 to 0.86 | 0.78 to 0.86 | 0.51 to 0.91 |
| DocBook XSL, one long article (Windows 368 ms against 439 ms) | 0.84 | 0.85 | 0.92 |
| yelp-xsl (4 cases) | 0.54 to 0.75 | 0.48 to 0.74 | 0.75 to 0.85 |
| gtk-doc (3 cases) | 0.81 to 0.82 | 0.83 to 0.88 | 0.69 to 0.82 |
| AsciiDoc (8 cases) | 0.75 to 0.91 | 0.76 to 0.91 | 0.66 to 0.86 |
| libxslt's XSLTMark programs (20 cases) | 0.74 to 0.97 | 0.53 to 1.20 | 0.60 to 0.91 |
| A report with sums over 300 rows (1 case) | 0.85 | 1.10 | 0.81 |

Most XSLTMark programs finish in 5 to 6 ms on Windows and in 1 to 2 ms on Linux, and nearly all of that is the start of the process. On
Linux ours takes about 0.1 ms longer to start.

Part of the speed comes from a second processor: when a stylesheet includes many files, other threads read some of them ahead.

## The C library
The real `xsltproc` on our library and on libxslt, best of 5 on Windows and of 7 on Linux. "One transformation" leaves out loading the stylesheet.

| What | Windows, whole run | Windows, one transformation | Linux, whole run | Linux, one transformation |
|---|---|---|---|---|
| Real-world stylesheets (24 cases), geometric mean | 1.10 | 1.11 | 1.12 | 1.00 |
| the range | 0.84 to 1.20 | 0.76 to 1.39 | 0.62 to 1.25 | 0.40 to 1.49 |
| Small stylesheets (31 cases), geometric mean | 1.09 | 1.25 | 1.31 | 1.42 |
| the range | 0.88 to 1.25 | 0.38 to 2.33 | 0.78 to 1.57 | 0.27 to 2.75 |

On macOS whole real-world runs took 1.09 times as long, and one small transformation 1.9 times.

A program that keeps one stylesheet and transforms tiny documents in a loop sees the largest difference: nine such loops on Windows took
40 to 128 microseconds per document where libxslt needs 20 to 129, which is 1.0 to 2.2 times as long. The library has to copy each document out of libxml2's
structures and the result back into them.

## Measure it yourself
With the real `xsltproc` in `third_party/capi/bin` ([CONTRIBUTING.md](../../CONTRIBUTING.md) says how to get it):

```sh
cargo build --release --workspace
uv run --project harness python harness/speed.py --runs 7
uv run --project harness python harness/capi/speed.py --runs 5
```

Close other programs first. On a busy computer the same comparison came out about 8% better for us, which is why only quiet runs count.
