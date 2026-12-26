# Architecture

A map of the code. It says where things are and which rules hold everywhere. Details are in the module
headers. Keep it short (the gate allows 25 KB) and update it in the same change that moves or adds a module.

## The idea
safexslt reproduces the behaviour of libxslt 1.1.45 on libxml2 2.11.9, byte for byte. So the code follows the C sources closely: the
same steps in the same order, usually one Rust function per C function, with the C file and line in a comment. When you look for the
code of an `xslt...` or `xml...` function, search for that name in `crates/`.

## Crates
| Crate | Job | Depends on |
|---|---|---|
| `safexslt-xpath` | XPath 1.0: lexer, parser, evaluator, core functions. Knows nothing about XML files or XSLT | nothing |
| `safexslt` | Everything else: document tree, parsers, stylesheet compiler, runtime, EXSLT, serializer | `safexslt-xpath` |
| `sxsltproc` | The command-line tool, a port of `xsltproc.c` | `safexslt` |
| `safexslt-capi` | A C library with libxslt's interface (`libxslt.so.1`, `libxslt.dll`) | `safexslt`, the host's libxml2 |
| `safexslt-exslt-capi` | A C library with libexslt's interface (`exslt.dll`, the drop-in for the real `libexslt.dll`): the version variables, `exsltRegisterAll` and the per-module `exslt*Register` entry points. The common, crypto, dynamic, math, sets, strings, functions, saxon and dates-and-times modules are ported (`common.rs`: `node-set`, `object-type`, the `document` element; `crypto.rs`: the 5 crypto functions md4, md5, sha1, rc4_encrypt, rc4_decrypt — reference MD4/MD5/SHA1/RC4 primitives duplicated from the engine's `crypto.rs` (this crate may not depend on it), the Windows rc4 key is SHA1 over the zero-padded 128-byte key's first 16 bytes; `dynamic.rs`: `dyn:evaluate`/`dyn:map`, the one register entry point, the evaluation answered through libxslt's own `xsltXPathCompile` + `xsltEvalXPathStringNs`; `math.rs`: the 18 math functions, both register entry points; `sets.rs`: the 6 sets functions — difference/intersection/distinct/has-same-node/leading/trailing, both register entry points, the node-sets handed back as the host's own pointers via libxml2's node-set utilities; `strings.rs`: the 8 strings functions, both register entry points; `functions.rs`: `func:function`/`func:result`, the per-stylesheet module data, the select answered through the engine road (`hosteval.rs`) with a fallback to libxslt's own `xsltEvalXPathStringNs`; `hosteval.rs`: the eval-to-object mechanism — copy the host tree into a safexslt `Document`, evaluate the select with our engine, wrap the `Value` back into a libxml2 object (Windows only); `date.rs`/`date_fmt.rs`/`date_dur.rs`: the 25 dates-and-times functions — the date value, parse engine and the 19 non-duration functions (`date.rs`), the formatters (`date_fmt.rs`), and the duration machinery — `exsltDateDurVal`, parse/format, the calendar helpers, the four arithmetic pieces and the six duration functions (seconds, add, add-duration, sum, difference, duration) in the `date_dur.rs` sibling — both register entry points; `saxon.rs`: the 5 saxon functions — expression, eval, evaluate, line-number, systemId — with the per-transform compiled-expression cache (init/shutdown over an `xmlHash`), the external-object exchange via libxml2's own `xmlXPathWrapExternal`/`xmlXPathPopExternal`, and the compile/eval answered through libxslt's own `xsltXPathCompile` + `xsltEvalXPathStringNs`; `layout.rs` pins the struct mirrors the callbacks read). `exsltRegisterAll` calls `xsltInitGlobals` on our libxslt.dll | `safexslt`, `safexslt-xpath` (the engine evaluates the `func:result` select inside this library); imports `xslt*`/`xml*` from the host DLLs via raw-dylib, Windows only |

From crates.io come only pure-Rust crates: `chrono` and ICU4X.

## From files to output
```
stylesheet bytes --parse--> Document --compile--> Stylesheet --.
                                                               +--runtime--> result Document --serialize--> bytes
input bytes ------parse--> Document --(XInclude, strip-space)--'
```
1. **Parse** (`safexslt/src/parse/`): bytes to a `tree::Document`. `decode.rs` finds the encoding, `parser.rs` with `parser/`
   reads XML and DTDs, `html/` reads HTML.
2. **Compile** (`compile.rs` and `compile/`; the steps for one document are in `compile/passes.rs`): top-level elements, imports and includes, keys, decimal formats, output settings, attribute sets,
   the templates' inherited namespace lists (`compile/inherited.rs`, filled once at compile end), the import-chain resolution and the
   principal-document merge (`compile/merged.rs`: precedence chain, effective output, arena absorption; `compile/places.rs`: which file a node is from, for the order of messages).
   Templates and their patterns go through `pattern.rs` and `templates.rs`. The result is `compile::Stylesheet`.
3. **Compile the instructions** (`runtime/instructions.rs`, the `compile_...` functions): before a run starts, every instruction in a
   template body gets an entry in a table of its kind. The tables stay with the stylesheet (`runtime/compiled_bodies.rs`), so later runs don't compile them again.
4. **Run** (`runtime.rs` and `runtime/`): `TransformContext` evaluates global variables, then `process_one_node` starts at the document node.
   `lookup.rs` finds the template with `matcher.rs`, and `process_sequence` executes its body and builds the result `Document`.
5. **Serialize** (`serialize.rs`): XML, HTML, XHTML or text, including encoding and indentation.

`pipeline.rs` connects the steps. The API for Rust programs is `api.rs` (`Compiler`, `Xslt`, `Run`, `Output`); the tool
uses `prepare_stylesheet` and `transform_prepared` in `lib.rs`. Messages are printed through `stderr.rs` only. All of them run on a thread with a 64 MB stack (`run_on_deep_stack`), because deep
recursion must reach libxslt's own limits before the stack ends. `stack.rs` measures that stack's consumption (an anchor installed
in the worker's top frame), so a runaway recursion at a raised `--maxdepth` answers its depth-guard error instead of overflowing.

## Main types
| Type | Where | What it is |
|---|---|---|
| `Document`, `Node`, `NodeKind` | `safexslt/src/tree.rs` | A document as an arena: nodes sit in a vector and refer to each other by number. `tree/view.rs` is what XPath sees, `tree/names.rs` lists elements by name, `tree/copy.rs` copies inside a document |
| `NodeRef` (also called `NodeId`) | `safexslt-xpath/src/value.rs` | A node: document number plus node number. Small, copyable, never dangling |
| `Value` | `safexslt-xpath/src/value.rs` | An XPath result: node-set, string, number, boolean |
| `Expr` | `safexslt-xpath/src/ast.rs` | A compiled XPath expression |
| `Tree`, `FnResolver`, `VarResolver`, `PrefixResolver` | `safexslt-xpath/src/eval.rs` | How the evaluator asks its host for nodes, functions, variables and prefixes |
| `Evaluator`, `Context` | `safexslt-xpath/src/eval.rs` | Runs an `Expr` for a context node, position and size |
| `Stylesheet` | `safexslt/src/compile.rs` | A compiled stylesheet with its imports |
| `CompiledPattern`, `TemplateRegistry` | `pattern.rs`, `templates.rs` | Match patterns, and templates in priority order |
| `TransformContext` | `safexslt/src/runtime.rs` | The state of one run, libxslt's `xsltTransformContext` |
| `Error` | `safexslt/src/lib.rs` | What a failed step returns |

## Where do I find ...?
A big module is one file for the central type and a folder of the same name for its topics: `runtime.rs` and `runtime/sort.rs`. The files
in the folder add methods to the central type and see its private parts (`use super::*`). Tests are in `runtime/tests/`.

**XSLT instructions**, in `safexslt/src/runtime/`. An instruction has a compile half (`compile_...`, mostly in `instructions.rs`) and a run
half; `process_sequence` in `sequence.rs` calls it by name:

| Instruction | File |
|---|---|
| `apply-templates`, `apply-imports`, `call-template`, built-in rules | `templates.rs`; all end in `apply_xslt_template` |
| `for-each`, `if`, `choose`, `fallback` | `sequence.rs` |
| `sort` | `sort.rs` (`do_sort`); several keys: `levels.rs`; letters: `../collate.rs`, `collate/windows.rs` |
| `copy`, `copy-of`, literal result elements, their namespaces | `copying.rs` |
| `element`, `attribute`, `value-of`, `comment`, `processing-instruction`, `message`, `{...}` in attributes | `result_nodes.rs`; templates in attributes are parsed by `../attrvt.rs` |
| `variable`, `param`, `with-param` | `variables.rs`; global ones `globals.rs`; how long fragments live `fragments.rs` |
| `number` | `numbering.rs` collects, `../numbers.rs` formats |
| `key` | `keys.rs` |
| `document`, `exsl:document`, `saxon:output` | `output_documents.rs` |
| `attribute-set` | `attribute_sets.rs` |
| `func:function`, `func:result` | `func_elements.rs` |
| `strip-space`, `preserve-space` | rules in `../compile/space_rules.rs`, applied in `run.rs` |
| `output` | `../compile/output.rs`, `../pipeline.rs`, `../serialize.rs` |
| `import`, `include`; reading their files ahead | `../compile/imports.rs`, `ahead.rs` |

`runtime/errors.rs` decides what is printed when something fails, when a run stops and what it returns.

**Functions**

| Function | Where |
|---|---|
| XPath core (`count`, `substring`, `sum`, ...) | the `fn_...` methods in `safexslt-xpath/src/eval/functions.rs` |
| XPath axes, predicates, document order; comparisons; when libxml2 runs out of stack | `eval/axes.rs`, `eval/walk.rs`; `eval/compare.rs`; `eval/stack_model.rs`, `depth.rs` (across function calls); exact or fixed: `mode.rs` |
| Patterns libxml2 runs as a stream | `streampat.rs` |
| Node-set sort — the port of libxml2's `timsort.h` (`xmlXPathNodeSetSort` runs it; the comparator is not a total order, so the algorithm is observable) | `eval/timsort.rs`, called from `Evaluator::sort` in `eval/axes.rs` |
| XSLT's own (`current`, `generate-id`, `system-property`, ...) and the table of all functions, `CtxtFns` | `runtime/functions.rs` |
| `document()` | `runtime/document_function.rs` |
| `format-number` | `numbers.rs`, called from `runtime/functions.rs` |
| EXSLT math, sets, most of strings, `exsl:object-type` | `extensions.rs` (the `ExtFunction` table) |
| EXSLT dates and times | `exslt_date.rs`, registered in `extensions.rs` |
| EXSLT dynamic, saxon, crypto, `exsl:node-set`, `str:tokenize`, `str:split`, `str:replace` | `runtime/exslt_functions.rs`, because they need the running transform; the ciphers and hashes are in `crypto.rs` |

**Performance guard**

`work.rs` counts the engine's WORK per thread — candidate template patterns tested (the two
`lookup.rs` sites) and nodes processed (`process_one_node`) — in a debug build only, so a release
build pays nothing. Unit tests pin the counts for a small many-template stylesheet as ceilings: a
change that does more work fails them.

**Reading and writing**

| Topic | Where |
|---|---|
| XML | `parse/parser.rs` and `parse/parser/`: `elements.rs`, `content.rs`, `errors.rs` (messages about malformed text), `doctype.rs`, `entities.rs`, `cut.rs` (text that runs out; `parse/conversion.rs`), `replacement.rs` (the content of an entity), `entry.rs` (options); DTD data in `parse/dtd.rs`, all declarations in order in `parse/subset.rs` |
| URIs; which file is opened; security checks | `parse/parser/uri.rs`; `open.rs`; `security.rs` |
| Line of a text; limits | `parse/parser/pieces.rs`, `huge.rs` |
| The time zone | `local_time.rs` |
| Encodings | `parse/decode.rs`, `parse/iso_tables.rs`; one byte: `parse/charset.rs`, `byte_sets.rs`, `tscii.rs`; more: `wide.rs`, `multi.rs`; ESC: `escapes.rs`; `utf7.rs` (and UTF-32); Japanese: `parse/sjis.rs`, `cp932_ext.rs`, `eucjp.rs`, `iso2022jp.rs`, `jis_tables.rs`; `safexslt-xpath/src/rawbytes.rs` |
| HTML | `parse/html/builder.rs` (tree) and `builder/` (`tags.rs`, `content.rs`, `input.rs`, `looks.rs`: text that runs out, `broken.rs`: failed conversions); `mod.rs` (small pieces), `errors.rs` (messages), `encoding.rs`, `tables.rs` |
| Writing XML, HTML, XHTML, text | `serialize.rs` and `serialize/`; output transcoding in `serialize/raw_bytes.rs` |
| Catalogs, `--path` | `parse/catalog.rs` with `parse/catalog/`, `parse/search.rs` |
| XInclude, XPointer | `xinclude.rs`, `xpointer.rs` |
| Command-line options | `sxsltproc/src/options.rs`; the run itself is in `sxsltproc/src/transform.rs`; the switches `verbose.rs`, `load_trace.rs`, `nonet.rs`, `rng.rs`, `profile.rs`, `timing.rs`, `debugdump.rs` |
| System error texts | `ioerr.rs` |

## The C library
A program that uses libxslt passes libxml2 documents in and expects libxml2 documents back. The engine never touches those. For a run:
1. `copyin.rs` copies the host's document into a `Document` and remembers which host node belongs to which of ours (`later.rs`: tables made at first use).
2. `apply.rs` runs the engine that `stylesheet.rs` compiled; `apply/run.rs` has the hooks to the host and the thread.
3. `copyout.rs` builds a libxml2 result document, which the host owns and frees (`dtdout.rs`: the DTD of a loaded file; `dtdtext.rs`: its text). While a run calls back into the host, `seam.rs`
   keeps such a document up to date (through `safexslt/src/mirror.rs`).

| Topic | Where |
|---|---|
| The panic guard: the `ffi_guard!` macro (runs an export's body under `catch_unwind`, prints one line on stderr and answers the return type's failure value) + the `FfiFailure` trait + `ffi_failure()` | `guard.rs` (`#[macro_use]` in `lib.rs`, declared before `mod exports;`) |
| Exported functions | `exports.rs` (attributes.h..templates.h) and `exports/tail.rs` (transform.h..xsltutils.h, re-exported with `pub(crate) use tail::*`); each export's body runs inside `ffi_guard!`; the module of each topic holds the bodies (`context.rs`, `params.rs`, `save.rs`, `globals.rs`, `utils.rs`, ...) |
| Memory layout of libxml2's and libxslt's structures | `libxml2.rs`, `libxslt.rs`. Tests pin sizes and offsets |
| Symbol version script (Linux link only): `libxslt.syms` next to Cargo.toml — libxslt 1.1.45's own file, copied verbatim; `build.rs` passes `-Wl,--version-script` + `-Wl,-soname,libxslt.so.1` on Linux only (Windows emits nothing); `version_script.rs` (test-only) parses the copy and pins its 27 nodes / 249 symbols |
| macOS exported-symbol list (Apple link only): the same 249 public names of `libxslt.syms`, in Mach-O form (each with the leading `_` ld64 matches on), written to `OUT_DIR/exported-symbols.txt` and passed as `-Wl,-exported_symbols_list`, so the `.dylib` exports the real library's surface and hides the crate's internals; `exported_symbols.rs` (test-only) is the pure generator `build.rs` `include!`s |
| Functions and elements the host registers | `extreg.rs`, `extdata.rs` (the module callbacks: per-style `extInfos` + the context's init/shutdown across the IMPORT chain), `hostext.rs`, `hostfn.rs` (the ext-FUNCTION value exchange: argument/result ↔ libxml2 objects — a RESULT node of a document the run never saw is copied in and registered as a fragment (`foreign_result_node` → the engine's `register_foreign_document`); an ARGUMENT node of a `document()` fragment crosses through a copy of the fragment's own document (`fragment_document` + `copy_out`, one copy per DocId per call, freed after the call) — plus the CALL half — the two hook closures `apply.rs` installs and the FUNC-op protocol around the host callback) |
| Callback dispatch: the engine walk rides the deep-stack worker (kept between runs: `worker.rs`), but only the HOST-FUNCTION callback crosses to the CALLER's thread (as in libxslt; PHP checks its stack limit there); the worker end (`PumpEnd`, `Send+Sync`) sends a job and blocks on a per-dispatch ack, the caller end (`Pump`, a `Receiver` — never crosses) serves until `Done` then joins; a nested run builds its own pair; the spawn-failed fallback runs inline | `pump.rs`, `channel.rs` |
| Security callbacks | `secprefs.rs` |
| Result tree fragments that extension code makes | `rvt.rs` |
| Text and namespaces that extension code writes to the result | `fixup.rs` |
| Compiled forms of extension elements (`xsltElemPreComp`) | `precomp.rs` |
| One XPath expression (`compexpr.rs`: its text), attribute template; embedded stylesheet | `xpatheval.rs`, `avtex.rs`; `embedded.rs` |
| The running context, for callbacks that only get a pointer | `live.rs` |
| Attribute templates, debugger hooks, clock and other rarely called exports | `lesser.rs` |
| Variables, keys and XSLT functions for XPath that a host evaluates | `xsltfuncs.rs`, engine side `runtime/host_calls.rs`, `no_document.rs` |
| Error handlers: storage + the handler selection the engine's log sink runs | `errhook.rs` |
| C `printf` formatting for the variadic functions a host calls | `cprintf.rs` |
| Struct sizes and offsets, checked while compiling (generated from the real headers by `harness/capi/layouts.py`) | `layout_checks.rs` |
| The source-node flags and their cleanup (C names on macOS only) | `sourceflags.rs` |
| Sorting with a host's own function: the hook, the compiled form behind `psvi` | `hostsort.rs` |
| Reading and writing files through the host's libxml2 (entity loader, input and output callbacks, streams) | `hostio.rs` |
| Document loader: the library's own (`xsltDocDefaultLoader`), and the hooks for a host's (`document()`, import, include) | `loader.rs` |
| Document lists: `xsltNewDocument`/`xsltNewStyleDocument`/`xsltFindDocument`, the two LOAD roads and the two FREE roads — the `ctxt->docList` and `style->docList` mirrors | `documents.rs` |
| Number formatting: the host's `xsltDecimalFormatPtr` chain read field by field into the engine's `DecimalFormat` | `numbers.rs` |
| Pattern road: `xsltCompilePattern`/`xsltTestCompMatchList`/`xsltFreeCompMatchList` — the engine's `compile_pattern`/`test_comp_match_list` behind an opaque Rust Box list | `pattern.rs` |
| Sort/locale handlers: `xsltSetSortFunc`/`xsltSetCtxtSortFunc`/`xsltSetCtxtLocaleHandlers` + the creation-time locale defaults — the engine's `collate` shape (libxslt's internal `xsltNewLocale`/`xsltStrxfrm` are not importable) | `sortlocale.rs` |
| Sort-key computation: `xsltComputeSortResult` (+Internal) — the engine's `host_sort_keys` evaluates the `xsl:sort` select per node and the capi stamps each answer into a libxml2 `_xmlXPathObject` built BY HAND; the locale road replaces the string key with the engine's collation blob via `genSortKey` | `sortresult.rs` |
| Sort dispatch + shell sort: `xsltDoSortFunction`/`xsltDefaultSortFunction` — the dispatch (ctxt->sortfunc → global) + a shell sort over the host's `nodeList`; the per-sort setup (STATIC or the DYNAMIC `{…}` AVT re-read at the mirror's `node`) comes from the engine's `host_sort_setup`, the per-sort `number` rides `host_sort_keys`, and the collation blob compares FULL-BYTE | `sortfunc.rs` |
| The xpathCtxt lookup hooks: the bodies `xsltNewTransformContext` registers at creation (transform.c:671-673) — variables route through the globals table, functions through the context table (keyed via `extra`) + the module registry; `extra` links the XPath context to the transform context; the stylesheet's `nsHash` rides the context and is reset before the free road | `xpthooks.rs` |
| The repeated-build soak (test-only, `#[cfg(test)]`): re-parses and re-applies each corpus DocBook (html, xhtml) and yelp stylesheet through the C library and compares the serialized output round to round, so a cache that leaks or a generate-id that rides a freed address fails here | `capi_corpus.rs` |
| Profiling exports: `xsltSaveProfiling` / `xsltGetProfileInformation` read the rows a profiled run parked per context (`profrows.rs`, dropped on the free road) — the table re-formats them over libxml2's output buffer (no stdio, D-M9H17), the information builds the `<profile>` tree with `xmlSetProp`; tests in `apply/profile_info_tests.rs` (test-only) | `apply.rs`, `profrows.rs` |
| Nodes outside the input that a callback has processed (`xsltProcessOneNode`): their trees join the run, and callbacks get the host's own nodes back | `foreign.rs`, `template.rs` |
| The host's copies of documents that only the engine has | `frags.rs` |
| The end-of-run twin reconciliation (`Seam::flush`): a host node the seam knows NO PARENT of (the extension `process_children` insert — a foreign standalone element or a detached node) takes the STANDALONE arm — a detached arena node minted under the root, registered against its twin, unlinked — and the flush re-parents it into the twin tree; the STALE-POINTER guard (`twin_matches_arena`) pulls a twin the host rewrote or freed-and-reused FRESH instead of mapping it stale; tests in `apply/nested_ext_tests.rs` (test-only) | `seam.rs`, `apply.rs` |

`libxml2.rs` also declares the libxml2 functions we call. Only functions that allocate, build or free are allowed. Parsing, XPath and
serializing are always ours; the gate checks the names.

The crate's `build.rs` (Apple targets only) gives the `.dylib` the real library's naming: the install name is the versioned
soname under `@rpath` (`@rpath/libxslt.1.dylib`) plus the libtool version numbers (`-compatibility_version`/`-current_version`),
so a macOS host can link against it and find it at run time. The choice is the pure `dylib_link_args` in `dylib_args.rs`
(test-only in the lib; `build.rs` `include!`s the same file so emitted and tested arguments cannot drift), following libtool's
`darwin` rule. Every other platform emits nothing, so the Windows and Linux outputs are unchanged. `safexslt-exslt-capi` carries
its own `build.rs`/`dylib_args.rs` in the same shape (`libexslt.0.dylib`). Cargo cannot version the output FILE name, so the
packaged dylib must be placed under the versioned name (noted under the macOS-run task).

Packages (zip, tarball, deb, wheel) are made by the scripts in `packaging/`; `docs/guide/capi.md` lists the commands.

## Rules that hold everywhere
1. **libxslt wins.** Where the XSLT or XPath specification and libxslt disagree, we do what libxslt does. The exceptions are crashes,
   memory errors and endless loops: those become normal errors.
2. **`unsafe` and C imports only in `safexslt-capi` and `safexslt-exslt-capi`.** All other crates are compiled with `unsafe_code = "deny"`.
   The exslt crate may import only `xslt*`/`safexslt*` names from our libxslt.dll — never libxslt's own XPath, parsing or serialising —
   and no other crate may depend on `safexslt-capi`.
3. **The judge is the real program,** not a memory of it: libxslt 1.1.45 with libxml2 **2.11.9**. Those sources are in
   `third_party/release-src/`. `third_party/libxml2` is a newer version (2.16) that differs in places, so cite 2.11.9.
4. **The same on every system.** Behaviour that differs between Windows and Linux does so because libxslt's does, behind `cfg(windows)`.
5. **No test-specific code.** Nothing may depend on the name or content of a test file.
6. **Global switches are explicit.** xsltproc's process-wide settings are thread-local here and are handed to the worker thread in
   `run_on_deep_stack`. A new switch must be added there too.

## Tests
| Test | Where | Runs |
|---|---|---|
| Unit tests | next to the code; for larger modules in `<module>/tests.rs` or `<module>/tests/` | `cargo test` |
| Comparison with the real xsltproc | `harness/difftest.py`; cases from libxslt, Xalan and `tests/cases/` | every commit, Windows and Linux |
| Real-world stylesheets | `harness/corpus/`, suites `corpus/...` | every commit |
| C library with the real `xsltproc` and small C programs | `harness/capi/` | every commit, Windows |
| PHP's and lxml's own tests on our library | `harness/docker/` | by hand |
| Random stylesheets compared with the real one | `harness/fuzzdiff.py` | by hand |
| Memory and threads of the C library | `crates/safexslt-capi/tests/` | every commit |
| Hours of work through PHP, Python and C | `tests/soak/` | by hand |
| Hostile bytes | `fuzz/`, eight targets, three through the C library | every night |

`harness/gate.py` decides whether a change may be committed. It runs everything marked "every commit" and refuses to lose a case that
passed before. The commands are in [CONTRIBUTING.md](CONTRIBUTING.md).

## How to add ...
- **an instruction:** a `compile_...` function and its table in `runtime/instructions.rs`, a branch in `process_sequence`, the run half in
  the file of its topic, a case in `tests/cases/`.
- **a function:** in `extensions.rs` if it only needs its arguments, in `CtxtFns` if it needs the running transform.
- **an option:** in `sxsltproc/src/options.rs`; if the engine needs it, pass it as a parameter rather than as a new global switch.
- **an exported C function:** in the module of its topic in `safexslt-capi`, with the C signature from `third_party/release-src/`.
