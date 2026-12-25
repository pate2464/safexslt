# safexslt

XSLT 1.0 and EXSLT for Rust, without `unsafe` code and without C libraries. It gives the same output as libxslt 1.1.45, byte for byte.

```rust
use safexslt::Compiler;

let style = Compiler::new().compile_file("style.xsl")?;
let output = style
    .run()
    .string_param("title", "Report")
    .transform_file("input.xml")?;
std::fs::write("report.html", output.bytes())?;
```

- Compile a stylesheet once, run it from many threads.
- Messages, warnings and errors are values; nothing is printed.
- A loader of your own decides which files a stylesheet may read. The network is never used by default.
- `Mode::Fixed` corrects the mistakes of libxslt. Without it they are copied.

The [guide](https://github.com/pate2464/safexslt/blob/main/docs/guide/rust.md) has more, also about stylesheets that you don't trust.
The command-line tool is [`sxsltproc`](https://crates.io/crates/sxsltproc).

MIT or Apache-2.0, your choice.
