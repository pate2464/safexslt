# How to read this code

The code is large, but most of it is not needed to understand how it works. This page follows one small stylesheet from start to end;
keep the files open next to it. [ARCHITECTURE.md](../../ARCHITECTURE.md) is the full map, for looking things up afterwards.

## Know this first
**The code follows libxslt.** The output has to be the same byte for byte, also where libxslt is odd. So most functions are the Rust
version of one C function, and a comment names it: `transform.c:4521` is line 4521 of that file in libxslt 1.1.45. Files such as
`xpath.c`, `parser.c` and `HTMLtree.c` are from libxml2 2.11.9. When a piece of code looks strange, the reason is usually in that line of C.

**A few words come up everywhere:**

| Word | Meaning |
|---|---|
| "the C" | libxslt or libxml2 |
| "the judge" | the real `xsltproc` that our output is compared with |
| "probed" | found out by running the judge, not by reading its source |
| arena | a document is a list of nodes that refer to each other by number |
| fragment | a small document made during a run, such as the content of a variable |
| instruction | an element of XSLT inside a template, such as `xsl:value-of` |

**What you can skip.** `crates/safexslt-capi` and `crates/safexslt-exslt-capi` are only for C programs that use libxslt. The files
with `tables` in their name are data about encodings. Many comments in older files are longer than they should be; read the first
sentence and go on.

## Follow one stylesheet
```xml
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/list">
    <names><xsl:value-of select="item[2]"/></names>
  </xsl:template>
</xsl:stylesheet>
```

With `<list><item>a</item><item>b</item></list>` it gives `<names>b</names>`. This is the way it takes:

1. **Start:** `Compiler::compile` in [api.rs](../../crates/safexslt/src/api.rs) is what a Rust program calls. The command starts in
   `program` in [main.rs](../../crates/sxsltproc/src/main.rs). Both reach [pipeline.rs](../../crates/safexslt/src/pipeline.rs), which
   connects the steps below.
2. **Bytes become a tree.** `parse` in [parse/parser/entry.rs](../../crates/safexslt/src/parse/parser/entry.rs) reads XML. The answer is
   a `Document` from [tree.rs](../../crates/safexslt/src/tree.rs). Read the types `Document` and `Node` there: everything else uses them.
3. **The tree becomes a stylesheet.** `compile_at_with_diags` in [compile.rs](../../crates/safexslt/src/compile.rs) goes through the elements
   at the top. The pattern `/list` is compiled by `compile_pattern` in [pattern.rs](../../crates/safexslt/src/pattern.rs).
4. **The instruction is prepared.** `compile_value_of` in
   [runtime/instructions.rs](../../crates/safexslt/src/runtime/instructions.rs) reads the attributes of `xsl:value-of` once and compiles
   `item[2]`. The XPath parser is `parse` in [parser.rs](../../crates/safexslt-xpath/src/parser.rs) of the XPath crate; it makes an `Expr`.
5. **The run looks for a template.** `process_one_node` in [runtime/templates.rs](../../crates/safexslt/src/runtime/templates.rs) asks for the
   template of a node. For the document node there is none here, so the built-in rule goes on to its children, and `<list>` matches.
6. **The body runs.** `run_nodes` in [runtime/sequence.rs](../../crates/safexslt/src/runtime/sequence.rs) is the heart of the engine: it copies
   `<names>` to the result and hands `xsl:value-of` to `run_instruction`, a table from names to functions.
7. **The instruction runs.** `value_of` in [runtime/result_nodes.rs](../../crates/safexslt/src/runtime/result_nodes.rs) evaluates the `Expr` with
   the `Evaluator` in [eval.rs](../../crates/safexslt-xpath/src/eval.rs) and adds the text `b` to the result, which is a `Document` too.
8. **The result becomes bytes.** `save_result` in `pipeline.rs` picks the method, and `serialize_document` in
   [serialize.rs](../../crates/safexslt/src/serialize.rs) writes XML.

Every other instruction works like steps 4, 6 and 7: a `compile_...` function, a line in `run_instruction`, and a function that runs it.
Read `if_instruction` and `for_each` next; they are in `sequence.rs` as well.

## Try a change
The tests show what a function is for. These run in a few seconds once everything is built:

```sh
cargo test -p safexslt --lib value_of_outputs
```

Then change something on purpose, for example in `value_of`, and see which tests notice. [CONTRIBUTING.md](../../CONTRIBUTING.md) explains
how to compare your version with the real `xsltproc`.

## A good first change
Find a stylesheet whose output is different from `xsltproc`, and make a folder in `tests/cases/` from it. That alone is a useful pull
request. If something on this page is wrong or unclear, please open an issue: it was written for you.
