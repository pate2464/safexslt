# Using safexslt from Rust

```sh
cargo add safexslt --git https://github.com/pate2464/safexslt
```

Compile the stylesheet once, then run it as often as you like:

```rust
use safexslt::Compiler;

let style = Compiler::new().compile_file("style.xsl")?;
let output = style
    .run()
    .string_param("title", "Report")
    .transform_file("input.xml")?;
std::fs::write("report.html", output.bytes())?;
```

`compile` and `transform` take bytes instead of files. A compiled stylesheet (`Xslt`) can be used by several threads at the
same time, and cloning it is cheap.

## Messages and errors
Nothing is printed. The text of `xsl:message` and the warnings are in `Output::messages`, the warnings about the stylesheet in
`Xslt::warnings`. When there is no result you get a `Failure`: `kind()` says whether the stylesheet, the input or the run was at
fault, `messages()` has the same text that `xsltproc` prints, with files and lines.

## Files
| What | By default | To change it |
|---|---|---|
| Files that are read: `xsl:import`, `document()`, DTDs, external entities | from disk | `Compiler::loader` with a function that answers the bytes, or `None` |
| Files from the network | never | a loader that fetches them |
| Result documents besides the main one (`exsl:document`) | refused, the run fails | `Run::documents`: `Collect` gives them to you in memory, `Write` makes files |

When the stylesheet or the input comes from somebody you don't trust, set a loader that only answers what they may see
(`.loader(|_| None)` for nothing), leave the documents refused, and set values with `string_param`, not with `xpath_param`. A
stylesheet is a program: it can still run for a very long time, so limit the time of your process as well.

## Exact or fixed
`Compiler::mode(Mode::Fixed)` gives the answers that the specifications ask for where libxslt is wrong. Without it they are
the same as libxslt's. [This page](exact-and-fixed.md) lists what changes.

## More
The examples are in [`crates/safexslt/examples`](../../crates/safexslt/examples): a small command-line tool, one stylesheet in many
threads, and a run without any files. `cargo doc -p safexslt --open` shows every item with its description. What the
documentation doesn't show belongs to the engine and can change at any time.
