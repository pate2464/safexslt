//! The XPATH_STREAMING gate that libxml2 2.11.9 applies BEFORE its hand
//! parser, and the normalization that makes its result observable in XSLT.
//!
//! ## What the C does
//!
//! `xmlXPathCtxtCompile` (xpath-2.11.9.c:14196-14254) FIRST calls
//! `xmlXPathTryStreamCompile` (:14038-14106):
//! * a body carrying `[`, `(` or `@` is never stream-compiled (:14050-14051);
//! * a `:` disqualifies it unless the context's namespace list is non-empty and
//!   the `:` is not `::` (:14063-14066) — **in libxslt `nsNr` is ALWAYS 0** at
//!   compile time (xslt.c:3692 `xsltGatherNamespaces` builds only `style->nsHash`;
//!   transform.c:673 assigns `cur->xpathCtxt->nsHash = style->nsHash`;
//!   `xmlXPathRegisterNs` writes `nsHash`, never `namespaces`/`nsNr`; keys.c:692
//!   sets `nsNr` only during key EVALUATION, and keys.c never calls
//!   `xmlXPathCtxtCompile`), so ANY `:` disqualifies;
//! * `xmlPatterncompile` must succeed AND `xmlPatternStreamable` must be 1
//!   (:14086-14090) — the port of that check lives in [`crate::xpointer`]
//!   ([`crate::xpointer::stream_compileable`]).
//!
//! When the gate passes, the comp is a STREAM comp whose steps come from the
//! PATTERN compiler, and `xmlXPathRunEval` (:13881-13913) evaluates it via
//! `xmlXPathRunStreamEval` (:13625-13850).
//!
//! ## Why normalization is safe (and what it is)
//!
//! Probes against the REAL xsltproc (dump.py/dump2.py plus v01-v31 and x01-x32 stylesheets) show
//! the stream evaluation equals the normal evaluation of the pattern's input with the trailing `|`
//! removed: `. |` → `[123]` == `.`, `//a |` → `[1]` == `//a`, `* |` == `*`, `a/b |` == `a/b`,
//! `a|b|` == `a|b`.
//!
//! For every ACCEPTED input the normalization is exactly `input.strip_suffix('|')`:
//! acceptance requires every alternative to be a complete simple path, so the
//! body is a hand-parseable union, and at most ONE trailing `|` can be
//! streamable (an empty MIDDLE alternative fails `xmlCompilePathPattern`, and
//! `xmlPatterncompile`'s loop never compiles a trailing empty one). When the
//! gate passes and there is no trailing `|`, the body parses normally anyway.
//!
//! ## Where libxslt compiles through this path
//!
//! Every expression libxslt compiles at parse time goes through
//! `xsltXPathCompileFlags` (xsltutils.c:2549-2593) → `xmlXPathCtxtCompile`:
//! preproc.c:752 (sort), :1188 (copy-of), :1248 (value-of), :1618
//! (apply-templates), :1697 (if), :1743 (when), :1789 (for-each), :1850
//! (variable), :1922 (param); attrvt.c:282 (AVT); keys.c:375-388 (key
//! pattern/use); libxslt pattern.c:346 (match-pattern PREDICATE text);
//! libexslt saxon.c:101 (saxon:expression), dynamic.c:140 (dyn:map);
//! templates.c:346; variables.c:841/1099/1560 (runtime fallbacks). Each of
//! those call sites in this crate uses [`compile`] / [`compile_located`].
//!
//! NOT switched (they are not `xmlXPathCtxtCompile` sites): the `document()`
//! XPointer path (runtime.rs `eval_body` — [`crate::xpointer`] applies the
//! gate itself), the synthesized `number({value})` (contains `(`, the gate is
//! a no-op), and matcher.rs's whole-pattern re-parse (libxslt's own pattern
//! compiler, not the XPath engine).

use safexslt_xpath::ast::Expr;
use safexslt_xpath::parser::{self, LocatedError};

use crate::xpointer::stream_compileable;

/// Compile `input` the way libxml2 2.11.9's `xmlXPathCtxtCompile` does:
/// try the XPATH_STREAMING pattern compiler first; when it accepts, evaluate the
/// normalized body (the trailing `|` dropped) with the hand parser. Returns the
/// SAME [`LocatedError`] (kind + raise offset) the hand parser would produce for
/// a rejected input, so every diagnostic site keeps its exact stderr.
pub fn compile_located(input: &str) -> Result<Expr, LocatedError> {
    // The shortcut leaves out nodes, also the context node of `.//.`.
    if !safexslt_xpath::mode::fixed()
        && let Some(expr) = compile_shortcut(input)
    {
        return expr;
    }
    if stream_compileable(input) {
        let stripped = input.strip_suffix('|').unwrap_or(input);
        // Unreachable-in-theory guard: every accepted alternative is a
        // complete path, so the stripped body always parses. If it ever
        // did not, fall through to the ORIGINAL error so diagnostics never
        // depend on the normalization.
        if let Ok(expr) = parser::parse_simple_path(stripped) {
            return Ok(expr);
        }
    }
    parser::parse_located(input)
}

/// The answer for an expression that libxml2 evaluates as a pattern, where that is not what the usual way gives.
fn compile_shortcut(input: &str) -> Option<Result<Expr, LocatedError>> {
    if let Some(others) = beside_the_document(input) {
        // `//.` finds the document itself.
        if let Some((from_root, prepend)) = crate::xpointer::stream_walk_family(&others) {
            return Some(Ok(Expr::StreamWalk { from_root, prepend }));
        }
        let separator = if others.is_empty() { "" } else { "|" };
        let inner = parser::parse_located(&format!("/{separator}{others}"));
        return Some(inner.map(|inner| {
            if crate::xpointer::multi_any_family(&others) {
                Expr::StreamDocOrder {
                    inner: Box::new(inner),
                }
            } else {
                inner
            }
        }));
    }
    // The `//.`-shaped divergence family first: when every alternative
    // stream-compiles and one resolves to ANY node, the judge evaluates the
    // whole expression with `xmlXPathRunStreamEval` (xpath.c:13625-13850) — a
    // document-order tree walk, NOT the ext-sorted node-set the normal road
    // builds — so the result is the [`Expr::StreamWalk`] marker the evaluator
    // walks. Everything else keeps the normalization below.
    if let Some((from_root, prepend)) = crate::xpointer::stream_walk_family(input) {
        return Some(Ok(Expr::StreamWalk { from_root, prepend }));
    }
    // The MULTI-step ANY family (`//a//.`): the judge still walks in DOCUMENT
    // order, but the node set is the normal road's, so the body is parsed
    // normally and wrapped in the re-ordering marker.
    if crate::xpointer::multi_any_family(input) {
        let normalized = input.strip_suffix('|').unwrap_or(input);
        if let Ok(expr) = parser::parse_simple_path(normalized) {
            return Some(Ok(Expr::StreamDocOrder {
                inner: Box::new(expr),
            }));
        }
    }
    None
}

/// The other alternatives of an expression that has one like `/.//.`, which is the document alone.
///
/// A pattern of libxml2 that can match at depth 0 adds the document, and a path of dots after the first `/` has no step
/// for the nodes below it (xpath.c:13663-13680). XPath asks for all nodes.
fn beside_the_document(input: &str) -> Option<String> {
    if !input.contains("//") || !stream_compileable(input) {
        return None;
    }
    let dots = |alternative: &str| {
        let text: String = alternative.split_ascii_whitespace().collect();
        text.starts_with("/.") && text.chars().all(|c| c == '/' || c == '.')
    };
    let (paths, others): (Vec<&str>, Vec<&str>) = input
        .split('|')
        .filter(|alternative| !alternative.trim().is_empty())
        .partition(|alternative| dots(alternative));
    // One like `/.` has no steps at all, so the whole expression takes the usual way.
    let steps = !paths.is_empty() && paths.iter().all(|path| path.contains("//"));
    steps.then(|| others.join("|"))
}

/// [`compile_located`] without the offset — the shape every non-diagnostic call
/// site uses (mirrors `parser::parse`).
pub fn compile(input: &str) -> Result<Expr, parser::ParseError> {
    compile_located(input).map_err(|le| le.kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use safexslt_xpath::parser::parse;

    #[test]
    fn a_path_of_dots_stops_at_the_document() {
        for (input, same) in [
            ("/.//.", "/"),
            ("/././/.", "/"),
            ("/.//./.", "/"),
            ("/.//.|", "/"),
            ("/.//.|/r", "/|/r"),
            ("//.|/.//.", "//."),
        ] {
            assert_eq!(compile(input).unwrap(), compile(same).unwrap(), "{input}");
        }
        let in_order = compile("/r//.|/.//.").unwrap();
        assert!(matches!(in_order, Expr::StreamDocOrder { .. }));
        for other in [
            "//.",
            "/r//.",
            "/.//b",
            "count(/.//.)",
            "/.//.[1]",
            "/.//.|/.",
        ] {
            assert_eq!(beside_the_document(other), None, "{other}");
        }
        let _mode = safexslt_xpath::mode::Mode::Fixed.enter();
        for (input, same) in [("/.//.", "(/.//.)"), (".//.", "(.//.)")] {
            let Expr::Grouped(same) = parse(same).unwrap() else {
                panic!("{same}")
            };
            assert_eq!(compile(input).unwrap(), *same);
        }
    }

    #[test]
    fn accepted_stream_forms_evaluate_like_the_normalized_body() {
        // Probes: the judge accepts these (exit 0) and the result equals the normal evaluation of
        // the body without the trailing `|`.
        assert_eq!(compile("a |").unwrap(), parse("a").unwrap());
        assert_eq!(compile("a|").unwrap(), parse("a").unwrap());
        assert_eq!(compile("a/b |").unwrap(), parse("a/b").unwrap());
        assert_eq!(compile("//a |").unwrap(), parse("//a").unwrap());
        assert_eq!(compile(". |").unwrap(), parse(".").unwrap());
        assert_eq!(compile("* |").unwrap(), parse("*").unwrap());
        assert_eq!(compile("a|b|").unwrap(), parse("a|b").unwrap());
        assert_eq!(compile("a|.|").unwrap(), parse("a|.").unwrap());
        assert_eq!(compile(" * |").unwrap(), parse(" * ").unwrap());
        assert_eq!(compile("a |b|").unwrap(), parse("a |b").unwrap());
        assert_eq!(compile("/a|").unwrap(), parse("/a").unwrap());
        assert_eq!(compile("./a|").unwrap(), parse("./a").unwrap());
        assert_eq!(compile("//a//b |").unwrap(), parse("//a//b").unwrap());
        assert_eq!(compile(".//a |").unwrap(), parse(".//a").unwrap());
        assert_eq!(compile("a/.|").unwrap(), parse("a/.").unwrap());
        assert_eq!(compile("*/*|").unwrap(), parse("*/*").unwrap());
        assert_eq!(compile("a|b |").unwrap(), parse("a|b ").unwrap());
    }

    #[test]
    fn rejected_forms_keep_the_hand_parser_error() {
        // The judge rejects all of these (exit 5 / stylesheet compile failure);
        // we must fail too, with the same error the hand parser raises.
        for bad in [
            "a | ", "a[1] |", "@ |", "/ |", "// |", "1 |", "text() |", "(1) |", "$x |", "'s' |",
            "node() |", "a[@x] |", "t:a |", "*/* |", "a/. |", "a/ . |", "a|/b|", "/a|b|", "//a|b|",
            "a|..|", "a||b|", "|", "  |", "a//|", "1|2|",
        ] {
            assert!(
                compile(bad).is_err(),
                "compile({bad:?}) must fail like the judge"
            );
            assert!(
                compile_located(bad).is_err(),
                "compile_located({bad:?}) must fail too"
            );
        }
    }

    #[test]
    fn normal_expressions_are_untouched() {
        // Regression guard: anything the gate does not accept (no trailing `|`,
        // or a gate rejection) compiles exactly as before.
        assert_eq!(compile("a").unwrap(), parse("a").unwrap());
        assert_eq!(compile("a|b").unwrap(), parse("a|b").unwrap());
        assert_eq!(compile("a + 1").unwrap(), parse("a + 1").unwrap());
        assert_eq!(compile("//a[1]").unwrap(), parse("//a[1]").unwrap());
        assert_eq!(compile("count(//a)").unwrap(), parse("count(//a)").unwrap());
        assert_eq!(compile(".").unwrap(), parse(".").unwrap());
        assert_eq!(compile("@x").unwrap(), parse("@x").unwrap());
        assert_eq!(compile("t:a").unwrap(), parse("t:a").unwrap());
    }

    #[test]
    fn located_errors_keep_the_original_offset() {
        // compile.rs:4386 (the variable/param site) prints libxml2's error block
        // anchored at the raise offset, so a rejected stream form must carry the
        // SAME LocatedError the hand parser produces for the ORIGINAL text.
        let direct = parser::parse_located("a | ").unwrap_err();
        let gated = compile_located("a | ").unwrap_err();
        assert_eq!(direct.kind, gated.kind);
        assert_eq!(direct.pos, gated.pos);
        let direct2 = parser::parse_located("//a|b|").unwrap_err();
        let gated2 = compile_located("//a|b|").unwrap_err();
        assert_eq!(direct2.kind, gated2.kind);
        assert_eq!(direct2.pos, gated2.pos);
    }

    #[test]
    fn dot_family_becomes_the_stream_walk_marker() {
        // Every alternative stream-compiles and at least one is the single
        // ANY_NODE step, so the judge evaluates with xmlXPathRunStreamEval — a
        // document-order tree walk, not the ext-sorted node-set.
        assert_eq!(
            compile("//.").unwrap(),
            Expr::StreamWalk {
                from_root: true,
                prepend: false
            }
        );
        assert_eq!(
            compile("//./.").unwrap(),
            Expr::StreamWalk {
                from_root: true,
                prepend: false
            }
        );
        assert_eq!(
            compile(".//.").unwrap(),
            Expr::StreamWalk {
                from_root: false,
                prepend: false
            }
        );
        assert_eq!(
            compile(".//.|.").unwrap(),
            Expr::StreamWalk {
                from_root: false,
                prepend: true
            }
        );
        assert_eq!(
            compile("//.|//d").unwrap(),
            Expr::StreamWalk {
                from_root: true,
                prepend: false
            }
        );
        assert_eq!(
            compile(".//.|.//.").unwrap(),
            Expr::StreamWalk {
                from_root: false,
                prepend: false
            }
        );
    }

    #[test]
    fn non_any_node_expressions_keep_the_normal_road() {
        // No single ANY_NODE alternative and no multi-step ANY branch (or the
        // gate rejects the body): the normal node-set already matches the judge,
        // so no marker is produced.
        for normal in ["//a", "//a//b", "//node()", ".", "///.", "//./x"] {
            if let Ok(expr) = compile(normal) {
                assert!(
                    !matches!(expr, Expr::StreamWalk { .. }),
                    "compile({normal:?}) must not become a stream walk"
                );
            }
        }
    }

    #[test]
    fn multi_any_expression_becomes_the_doc_order_marker() {
        // `//a//.` and friends take the stream road but are not the single-ANY
        // walk: the body is parsed normally and wrapped in the re-ordering marker.
        for multi in [
            "//a//.",
            "//a//b//.",
            "//a//.|",
            // Unions WITH a multi-step ANY branch join the same walk (the judge's stream eval
            // visits every alternative's nodes once, in document order): probes confirm the order.
            "//a//.|//b//.",
            "//a//.|//e//.",
            "//a//.|//b",
            ".//a//.|.//b//.",
            ".//a//.|.",
        ] {
            match compile(multi) {
                Ok(Expr::StreamDocOrder { inner }) => {
                    let bare = multi.strip_suffix('|').unwrap_or(multi);
                    assert_eq!(*inner, parse(bare).unwrap(), "marker body for {multi:?}");
                }
                Ok(other) => {
                    panic!("compile({multi:?}) must become a doc-order marker, got {other:?}");
                }
                Err(e) => panic!("compile({multi:?}) failed: {e:?}"),
            }
        }
        // Not this marker: a union led by `//.` is the single-ANY walk
        // (StreamWalk), and mixed-kind unions keep the normal road (the gate
        // rejects them, so both roads ext-sort identically).
        for normal in ["//.|//a//.", "//a//.|b//.", ".//a//.|//b//.", "//a|//b"] {
            if let Ok(expr) = compile(normal) {
                assert!(
                    !matches!(expr, Expr::StreamDocOrder { .. }),
                    "compile({normal:?}) must not become a doc-order marker"
                );
            }
        }
    }
}
