//! Unit tests of `xpointer.rs`.

use super::*;
use safexslt_xpath::value::NodeRef;
use std::collections::BTreeMap;

/// The fake tree, the shape our probes FRAG has: 1 = the document, 2 = `<test>`, 3 = `<doc
/// id="d1">`, 4 = `<p id="p1">`, 5 = `<title>`, 6 = `<p id="p2">`, 7 = `<other id="o1">`, 8 =
/// `<p>`'s TEXT child (the one child that does NOT count).
const KIDS: &[(u32, &[u32])] = &[(1, &[2]), (2, &[3, 7]), (3, &[4, 5, 6]), (4, &[8])];
const TEXT: &[u32] = &[8];
const IDS: &[(&str, u32)] = &[("d1", 3), ("p1", 4), ("p2", 6), ("o1", 7)];

fn ref_of(n: u32) -> NodeRef {
    NodeRef::new(3, n)
}

/// A fake evaluator AND tree: each body's answer is looked up in a table,
/// so a test states exactly what the XPath engine would have returned, and
/// the bare-name / child-sequence forms walk the fixed tree above. An
/// unknown body answers `Body::Error` (a failed evaluation). `ns` records
/// the `xmlns()` registrations (a map, so a re-registration overwrites —
/// the runtime's `XptrHost` shape).
struct Fake {
    table: Vec<(&'static str, Body)>,
    seen: Vec<String>,
    ns: BTreeMap<String, String>,
    /// What a FAILED body contributes to the sink. Empty by
    /// default (the runtime's `XptrHost` fills it from [`eval_raise`]).
    on_error: Vec<XptrRaise>,
}

impl Fake {
    fn new(table: Vec<(&'static str, Body)>) -> Self {
        Fake {
            table,
            seen: Vec::new(),
            ns: BTreeMap::new(),
            on_error: Vec::new(),
        }
    }
    fn call(&mut self, body: &str) -> Body {
        self.seen.push(body.to_string());
        self.table
            .iter()
            .find(|(b, _)| *b == body)
            .map_or(Body::Error, |(_, v)| v.clone())
    }
}

impl Host for Fake {
    fn eval_body(&mut self, body: &str, sink: &mut Vec<XptrRaise>) -> Body {
        let out = self.call(body);
        if matches!(out, Body::Error) {
            sink.extend(self.on_error.iter().cloned());
        }
        out
    }
    fn id(&mut self, name: &str) -> Option<NodeRef> {
        IDS.iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| ref_of(*v))
    }
    fn root(&mut self) -> NodeRef {
        ref_of(1)
    }
    fn nth_child(&mut self, node: NodeRef, no: i32) -> Option<NodeRef> {
        let n = node.node;
        let kids: Vec<NodeRef> = KIDS
            .iter()
            .find(|(k, _)| *k == n)
            .map_or(Vec::new(), |(_, c)| c.iter().map(|&x| ref_of(x)).collect());
        get_nth_child(&kids, no, |c| !TEXT.contains(&c.node))
    }
    fn register_ns(&mut self, prefix: &str, uri: &str) {
        self.ns.insert(prefix.to_string(), uri.to_string());
    }
}

/// `n` node refs in a fixed document — the scanner never looks at them.
fn nodes(n: usize) -> Vec<NodeRef> {
    (1..=n).map(|i| NodeRef::new(3, i as u32)).collect()
}

/// Run a fragment against a fixed answer table; return the bodies the
/// evaluator was asked about, plus how many nodes were selected.
fn run(frag: &str, table: Vec<(&'static str, Body)>) -> (Vec<String>, usize) {
    let mut fake = Fake::new(table);
    let out = eval_fragment(frag, &mut fake);
    (fake.seen, out.len())
}

/// The node numbers a fragment selects (0 = the document node).
fn picked(frag: &str) -> Vec<u32> {
    let mut fake = Fake::new(Vec::new());
    eval_fragment(frag, &mut fake)
        .into_iter()
        .map(|n| n.node)
        .collect()
}

/// One fragment through the whole cascade: how many nodes it
/// selected, the stderr lines it raised (each raise's rendered block) and the
/// bodies the evaluator was actually asked about.
fn probe(frag: &str, table: Vec<(&'static str, Body)>) -> (usize, Vec<Vec<String>>, Vec<String>) {
    let mut fake = Fake::new(table);
    let (nodes, sink, _) = eval_fragment_reported(frag, &mut fake);
    (
        nodes.len(),
        sink.iter().map(XptrRaise::lines).collect(),
        fake.seen,
    )
}

#[test]
fn skip_blanks_consumes_the_four_xml_blanks() {
    let s: Vec<char> = " \t\r\nx".chars().collect();
    let mut p = 0;
    skip_blanks(&s, &mut p);
    assert_eq!(p, 4);
    assert_eq!(s[p], 'x');
}

#[test]
fn parse_name_takes_a_name_and_stops_at_a_paren() {
    let s: Vec<char> = "xpointer(//p)".chars().collect();
    let mut p = 0;
    assert_eq!(parse_name(&s, &mut p).as_deref(), Some("xpointer"));
    assert_eq!(p, 8);
    assert_eq!(s[p], '(');
}

#[test]
fn parse_name_keeps_the_colon_and_rejects_a_non_name_start() {
    // flags 0 does NOT stop at ':' (parser.c:3089) — `x:pointer` is one name.
    let s: Vec<char> = "x:pointer(1)".chars().collect();
    let mut p = 0;
    assert_eq!(parse_name(&s, &mut p).as_deref(), Some("x:pointer"));
    // '/' is not a NameStartChar -> NULL -> XPATH_EXPR_ERROR.
    let s: Vec<char> = "/1/2".chars().collect();
    let mut p = 0;
    assert_eq!(parse_name(&s, &mut p), None);
    // A digit cannot start a name either.
    let s: Vec<char> = "1abc".chars().collect();
    let mut p = 0;
    assert_eq!(parse_name(&s, &mut p), None);
}

#[test]
fn extract_body_takes_the_balanced_span() {
    let s: Vec<char> = "(//p[1])tail".chars().collect();
    let mut p = 0;
    assert_eq!(extract_body(&s, &mut p).as_deref(), Some("//p[1]"));
    // The cursor stops just past the matching ')'.
    assert_eq!(p, 8);
}

#[test]
fn extract_body_counts_nested_parens() {
    let s: Vec<char> = "(//p[contains(.,'a')])".chars().collect();
    let mut p = 0;
    assert_eq!(
        extract_body(&s, &mut p).as_deref(),
        Some("//p[contains(.,'a')]")
    );
}

#[test]
fn extract_body_is_none_when_unterminated() {
    let s: Vec<char> = "(//p[1]".chars().collect();
    let mut p = 0;
    assert_eq!(extract_body(&s, &mut p), None);
    // An EMPTY body still terminates.
    let s: Vec<char> = "()".chars().collect();
    let mut p = 0;
    assert_eq!(extract_body(&s, &mut p).as_deref(), Some(""));
}

#[test]
fn extract_body_drops_a_caret_that_escapes_a_paren() {
    // `^)` writes a literal ')' and does NOT close the part (:989-993).
    let s: Vec<char> = "(a^)b)".chars().collect();
    let mut p = 0;
    assert_eq!(extract_body(&s, &mut p).as_deref(), Some("a)b"));
    // `^^` writes ONE caret.
    let s: Vec<char> = "(a^^b)".chars().collect();
    let mut p = 0;
    assert_eq!(extract_body(&s, &mut p).as_deref(), Some("a^b"));
    // A caret before anything else is written verbatim.
    let s: Vec<char> = "(a^b)".chars().collect();
    let mut p = 0;
    assert_eq!(extract_body(&s, &mut p).as_deref(), Some("a^b"));
}

#[test]
fn a_single_xpointer_part_selects_its_node_set() {
    let (seen, n) = run("xpointer(//p[1])", vec![("//p[1]", Body::Nodes(nodes(1)))]);
    assert_eq!(seen, vec!["//p[1]".to_string()]);
    assert_eq!(n, 1);
}

#[test]
fn xpath1_is_an_alias_for_xpointer() {
    let (seen, n) = run("xpath1(//p)", vec![("//p", Body::Nodes(nodes(2)))]);
    assert_eq!(seen, vec!["//p".to_string()]);
    assert_eq!(n, 2);
}

#[test]
fn an_empty_node_set_does_not_win() {
    let (seen, n) = run(
        "xpointer(//nope)",
        vec![("//nope", Body::Nodes(Vec::new()))],
    );
    assert_eq!(seen, vec!["//nope".to_string()]);
    assert_eq!(n, 0);
}

#[test]
fn a_scalar_body_lets_the_cascade_continue() {
    // probe5 c3/c4 and probe6 d6-d9: a number or a string first part does
    // not end the cascade.
    let (seen, n) = run(
        "xpointer(count(//p))xpointer(//p[1])",
        vec![
            ("count(//p)", Body::Other),
            ("//p[1]", Body::Nodes(nodes(1))),
        ],
    );
    assert_eq!(seen, vec!["count(//p)".to_string(), "//p[1]".to_string()]);
    assert_eq!(n, 1);
}

#[test]
fn an_unknown_scheme_lets_the_cascade_continue() {
    // probe5 c2 / probe2 B1: `bogus(1)` never reaches the evaluator.
    let (seen, n) = run(
        "bogus(1)xpointer(//p[1])",
        vec![("//p[1]", Body::Nodes(nodes(1)))],
    );
    assert_eq!(seen, vec!["//p[1]".to_string()]);
    assert_eq!(n, 1);
}

#[test]
fn a_syntax_error_stops_the_cascade() {
    // probe5 c5: the error is neither OK nor UNKNOWN_SCHEME, so
    // xpointer.c:1126-1128 returns and the fragment is empty.
    let (seen, n) = run(
        "xpointer(bad)xpointer(//p[1])",
        vec![("bad", Body::Error), ("//p[1]", Body::Nodes(nodes(1)))],
    );
    assert_eq!(seen, vec!["bad".to_string()]);
    assert_eq!(n, 0);
}

/// The EVAL half of the family. The judge's lines were asked of the real one (e01-e16, e21-e23),
/// `probe2.py` (f01-f05, f19-f20, f25) and `probe4.py` (h01-h14); every one of them matches byte
/// for byte after this change.
#[test]
fn eval_raise_maps_the_unbound_name_test_prefix() {
    // xpath-2.11.9.c:12010-12015 → ONE bare line, e01/e02/h07-h14.
    let raises = eval_raise(&EvalError::UndefinedPrefix("u".into()), "//u:p");
    assert_eq!(raises.len(), 1);
    assert_eq!(
        raises[0].lines(),
        vec!["XPath error : Undefined namespace prefix".to_string()]
    );
}

#[test]
fn eval_raise_maps_the_variable_and_function_misses() {
    // :13109-13113 (e16 `$x`, h02 `$xml:x`) and :13181-13189 (e13, f01, h03,
    // h06) — the unknown function prints its DEBUG line FIRST.
    let var = eval_raise(&EvalError::UndefinedVariable("x".into()), "$x");
    assert_eq!(
        var[0].lines(),
        vec!["XPath error : Undefined variable".to_string()]
    );
    let func = eval_raise(&EvalError::UnknownFunction("nosuchfn".into()), "nosuchfn()");
    assert_eq!(
        func.iter().flat_map(|r| r.lines()).collect::<Vec<_>>(),
        vec![
            "xmlXPathCompOpEval: function nosuchfn not found".to_string(),
            "XPath error : Unregistered function".to_string(),
        ]
    );
}

#[test]
fn eval_raise_maps_the_ref_prefix_to_a_debug_line_only() {
    // :13117-13127 (h01 `$u:x`) and :13170-13177 (f03 `u:f()`, f04 `t:f()`):
    // libxml2 sets `ctxt->error` WITHOUT raising, so NO `XPath error :` line
    // follows — the cascade still stops (e14's count is 0).
    let var = eval_raise(
        &EvalError::UndefinedRefPrefix(Box::new(("variable", "x".into(), "u".into()))),
        "$u:x",
    );
    assert_eq!(
        var[0].lines(),
        vec!["xmlXPathCompOpEval: variable x bound to undefined prefix u".to_string()]
    );
    let func = eval_raise(
        &EvalError::UndefinedRefPrefix(Box::new(("function", "f".into(), "u".into()))),
        "u:f()",
    );
    assert_eq!(
        func[0].lines(),
        vec!["xmlXPathCompOpEval: function f bound to undefined prefix u".to_string()]
    );
    assert!(var[0].bare && func[0].bare);
}

#[test]
fn eval_raise_maps_the_arity_and_type_raises() {
    // `CHECK_ARITY` / `CHECK_TYPE` / `XP_ERROR0` all raise through `xmlXPathErr`
    // (xpathInternals.h:256-266, :275-292), so the line is the message table's fixed text
    // (xpath.c:616-617). Measured a01-a15 and `probe2.py` t01-t03, q04/q05.
    let arity = eval_raise(&EvalError::InvalidArity, "last(1,2)");
    assert_eq!(
        arity[0].lines(),
        vec!["XPath error : Invalid number of arguments".to_string()]
    );
    assert!(arity[0].xpath && !arity[0].bare);
    let ty = eval_raise(&EvalError::InvalidType, "local-name(1)");
    assert_eq!(
        ty[0].lines(),
        vec!["XPath error : Invalid type".to_string()]
    );
    assert!(ty[0].xpath && !ty[0].bare);
}

#[test]
fn eval_raise_answers_the_two_tail_lines() {
    // The two `xmlXPtrEval` TAIL lines (xpointer-2.11.9.c: 1372-1407). Measured over every shape:
    // a01-a13 and b01-b04, `probe2.py` q01-q05 and p01-p05, and our probes f01-f16 for what those
    // left open.
    let tail = |code: EvalError, pushed: Vec<Pushed>| -> Vec<String> {
        eval_raise(&EvalError::StackLeft(Box::new((code, pushed))), "body")
            .iter()
            .map(|r| r.message.clone())
            .collect()
    };
    // `last(1,2)`: the top is a number → tail1, and both numbers are counted
    // → tail2 (probe1 a01, probe2 q01/q02). THREE lines.
    assert_eq!(
        tail(
            EvalError::InvalidArity,
            vec![Pushed::Scalar, Pushed::Scalar]
        ),
        vec![
            "Invalid number of arguments",
            "xmlXPtrEval: evaluation failed to return a node set",
            "xmlXPtrEval: object(s) left on the eval stack",
        ]
    );
    // `count(//a,//b)`: the top is a node-set, so the `else` branch's
    // valuePop (:1381) eats it and tail1 stays out; one item is left to
    // count → tail2 ONLY (probe1 a05/a08/a13).
    assert_eq!(
        tail(EvalError::InvalidArity, vec![Pushed::Nodes, Pushed::Nodes]),
        vec![
            "Invalid number of arguments",
            "xmlXPtrEval: object(s) left on the eval stack",
        ]
    );
    // `nosuchfn(//a)`: the ONE node-set is the top, the pop takes it and the
    // drain finds nothing → NEITHER (probe1 b03/b04). The DEBUG line still
    // precedes the raise (:13182-13185).
    assert_eq!(
        tail(
            EvalError::UnknownFunction("nosuchfn".into()),
            vec![Pushed::Nodes]
        ),
        vec![
            "xmlXPathCompOpEval: function nosuchfn not found",
            "Unregistered function",
        ]
    );
    // `last(/)`: the document's own single-node set — the drain SKIPS it
    // (:1394-1396) and the pop already took it → NEITHER (probe2 q03, f01).
    assert_eq!(
        tail(EvalError::InvalidArity, vec![Pushed::Doc]),
        vec!["Invalid number of arguments"]
    );
    // `not()`: no arguments at all → an EMPTY stack answers NEITHER
    // (probe1 a04/a07/a09, e04).
    assert_eq!(
        tail(EvalError::InvalidArity, Vec::new()),
        vec!["Invalid number of arguments"]
    );
    // the PREDICATE road: the pushed set sits ON TOP, so tail1 NEVER fires
    // whatever the argument's type (probe2 p01-p05, f12-f16).
    assert_eq!(
        tail(EvalError::InvalidArity, vec![Pushed::Scalar, Pushed::Nodes]),
        vec![
            "Invalid number of arguments",
            "xmlXPtrEval: object(s) left on the eval stack",
        ]
    );
}

/// [`compile_raise`] is the block `emit_eval_xpath_error` used to write, as a SINK entry: same
/// lines, same base and offset, so the cascade prints it in part order instead of on the spot.
/// Measured over the five bodies our probes f01-f05 reached.
#[test]
fn compile_raise_renders_the_block_the_compile_site_used_to_print() {
    for body in ["1+", "$", "()", "a[1", "1..2"] {
        let le = safexslt_xpath::parser::parse_located(body).unwrap_err();
        let raise = compile_raise(&le, body);
        assert!(raise.xpath && !raise.bare, "for {body:?}");
        assert_eq!(raise.base, body, "str1 is the BODY buffer (:1012)");
        assert_eq!(raise.pos, le.pos, "for {body:?}");
        assert_eq!(
            raise.lines(),
            safexslt_xpath::parser::libxml_error_block(body, &le),
            "for {body:?}"
        );
    }
    // The offset decides the dump block: `1+` stops on the body's NUL, so
    // `int1 == strlen(str1)` and only the message line survives.
    let le = safexslt_xpath::parser::parse_located("1+").unwrap_err();
    assert_eq!(
        compile_raise(&le, "1+").lines(),
        vec!["XPath error : Invalid expression"]
    );
    let le = safexslt_xpath::parser::parse_located("()").unwrap_err();
    assert_eq!(compile_raise(&le, "()").pos, 1);
}

#[test]
fn a_tail_line_is_a_parser_channel_line_with_no_dump_block() {
    // `xmlXPtrErr` raises on the `XML_FROM_XPOINTER` domain, whose channel is
    // `parser ` (error.c:350-352), and error.c:430's expression/caret block is
    // `XML_FROM_XPATH`-ONLY — so a long body adds NOTHING to the tails.
    let long = format!("last({})", "1,".repeat(60));
    let raises = eval_raise(
        &EvalError::StackLeft(Box::new((EvalError::InvalidArity, vec![Pushed::Scalar]))),
        &long,
    );
    assert_eq!(raises.len(), 3);
    assert_eq!(
        raises[1].lines(),
        vec!["parser error : xmlXPtrEval: evaluation failed to return a node set"]
    );
    assert_eq!(
        raises[2].lines(),
        vec!["parser error : xmlXPtrEval: object(s) left on the eval stack"]
    );
    assert!(!raises[1].xpath && !raises[1].bare);
}

#[test]
fn the_arity_raise_never_carries_a_dump_block() {
    // At EVAL time `ctxt->cur` sits on the body's NUL, so
    // `int1 == strlen(str1)` and error.c:430-442's block stays off at ANY
    // body length. probe1.py a01 (10 bytes) and a08 (17) both print one line.
    let long = format!("last({})", "1,".repeat(60));
    let raises = eval_raise(&EvalError::InvalidArity, &long);
    assert_eq!(raises[0].pos, long.len());
    assert_eq!(raises[0].lines().len(), 1);
}

#[test]
fn eval_raise_is_empty_for_the_unreachable_codes() {
    // `XPATH_STACK_ERROR` (:13197-13199) needs a REGISTERED function that
    // returns without popping its arguments; the XPointer context registers
    // none (module doc above, functions.c:154), so it cannot fire here.
    assert!(eval_raise(&EvalError::StackError, "x").is_empty());
    // A context with `vars`/`funcs` unset cannot raise these either.
    assert!(eval_raise(&EvalError::TransformError("x".into()), "x").is_empty());
    assert!(eval_raise(&EvalError::ExprError("x".into()), "x").is_empty());
}

#[test]
fn an_eval_raise_never_carries_a_dump_block() {
    // At EVAL time `ctxt->cur` sits on the body's NUL, so `int1 ==
    // strlen(str1)` and error.c:430-442's block is off — probe1.py e22 (a
    // 101-byte body) and e23 (204 bytes) both answer ONE line.
    let long = format!("{}u:p", "//".repeat(100));
    let raises = eval_raise(&EvalError::UndefinedPrefix("u".into()), &long);
    assert_eq!(raises[0].pos, long.len());
    assert_eq!(raises[0].lines().len(), 1);
}

#[test]
fn the_eval_raise_lands_in_part_order() {
    // probe1.py e08: `foo(bar)xpointer(//u:p)` prints the unsupported-scheme
    // line FIRST and the prefix line SECOND — the eval raise must go through
    // the cascade's OWN sink, not be printed by the host on the way.
    let mut fake = Fake::new(vec![("//u:p", Body::Error)]);
    fake.on_error
        .push(XptrRaise::eval_error("Undefined namespace prefix", "//u:p"));
    let (_, raises, _) = eval_fragment_reported("foo(bar)xpointer(//u:p)", &mut fake);
    assert_eq!(
        raises.iter().flat_map(|r| r.lines()).collect::<Vec<_>>(),
        vec![
            "parser error : unsupported scheme 'foo'".to_string(),
            "XPath error : Undefined namespace prefix".to_string(),
        ]
    );
    // e10/e12 — the eval raise STOPS the cascade, so a later part never runs.
    let mut fake2 = Fake::new(vec![
        ("//u:p", Body::Error),
        ("/root/a", Body::Nodes(nodes(1))),
    ]);
    fake2
        .on_error
        .push(XptrRaise::eval_error("Undefined namespace prefix", "//u:p"));
    let (nodes2, raises2, _) =
        eval_fragment_reported("xpointer(//u:p)xpointer(/root/a)", &mut fake2);
    assert!(nodes2.is_empty());
    assert_eq!(raises2.len(), 1);
    assert_eq!(fake2.seen, vec!["//u:p".to_string()]);
}

#[test]
fn an_unterminated_part_stops_the_cascade() {
    // probe5 c7 — XPTR_SYNTAX_ERROR (:999-1003).
    let (seen, n) = run("xpointer(//p[1]", vec![]);
    assert!(seen.is_empty());
    assert_eq!(n, 0);
}

#[test]
fn the_first_non_empty_part_wins() {
    // probe5 c9/c11, probe6 e1/e2.
    let (seen, n) = run(
        "xpointer(//title)xpointer(//p)",
        vec![
            ("//title", Body::Nodes(nodes(1))),
            ("//p", Body::Nodes(nodes(2))),
        ],
    );
    assert_eq!(seen, vec!["//title".to_string()]);
    assert_eq!(n, 1);
}

#[test]
fn stream_compileable_gates_on_the_three_filters() {
    // xpath-2.11.9.c:14050-14066 — '[', '(' and '@' disqualify a body, and so
    // does ANY ':'. The C's gate is `(ctxt == NULL) || (ctxt->nsNr == 0) ||
    // (tmp[1] == ':')`, and `nsNr` is ALWAYS 0 in the document() path:
    // `xmlXPathRegisterNs` (:5093-5122) writes to `ctxt->nsHash`, never to
    // `namespaces`/`nsNr`, and `xmlXPathNewContext` memsets both (:6103).
    assert!(!stream_compileable("//p[1]")); // '['
    assert!(!stream_compileable("count(//p)")); // '('
    assert!(!stream_compileable("@foo")); // '@'
    assert!(!stream_compileable("//t:p")); // a prefixed QName, bound or not
    assert!(!stream_compileable("//t:*")); // the namespace test
    assert!(!stream_compileable("//xml:p")); // `xml` is special in the
    //                                         EVALUATOR, not in the stream gate
    assert!(!stream_compileable("child::p")); // the verbose axis '::'
    assert!(!stream_compileable("a:b:c")); // any ':' at all disqualifies
    assert!(stream_compileable("//nope")); // a plain path stream-compiles
    assert!(stream_compileable("/test"));
    assert!(stream_compileable("."));
}

#[test]
fn pattern_compiles_accepts_complete_paths_and_rejects_the_rest() {
    // complete simple location paths
    assert!(pattern_compiles("//p"));
    assert!(pattern_compiles("/test"));
    assert!(pattern_compiles("doc"));
    assert!(pattern_compiles("doc/p"));
    assert!(pattern_compiles("//doc/p"));
    assert!(pattern_compiles("."));
    assert!(pattern_compiles("./p"));
    assert!(pattern_compiles("*"));
    assert!(pattern_compiles("// *"));
    // incomplete / malformed → not a path → not streamable
    assert!(!pattern_compiles("")); // empty
    assert!(!pattern_compiles("/")); // bare root
    assert!(!pattern_compiles("//")); // bare descendant
    assert!(!pattern_compiles("doc/")); // trailing slash
    assert!(!pattern_compiles(".//")); // incomplete .//
    assert!(!pattern_compiles("123")); // a number is not a path
    assert!(!pattern_compiles("'str'")); // a string literal is not a path
    assert!(!pattern_compiles("doc/p junk")); // trailing text
    assert!(!pattern_compiles("p*")); // a name followed by '*'
}

#[test]
fn a_union_stays_streamable_until_the_root_and_current_kinds_mix() {
    // pattern-2.11.9.c:2352-2415 — every '|' alternative is compiled on its own; only a MIXED
    // root/current set (:2395-2405) kills streamability. REACHABLE from a document() URI now(`%7C`
    // is a pchar and unescapes to `|`; see [`pattern_compiles`]) — oracle-verified V1-V9. An
    // earlier version treated the whole body as trailing text and said NOT streamable.
    //
    // in XPATH mode EVERY alternative carries a flag (NOTPATTERN includes XPATH, pattern.c:71-73 →
    // :1228 always true), so streamable means "all alternatives are the SAME kind": all start `/`
    // (ROOT) or all don't (CUR). Against the judge's libxml2.dll: `/a|b|`, `a|/b|`, `//a|b|` FAIL;
    // `//a|//b|`, `a|b|`, `x|a|b|` compile STREAM.
    assert!(pattern_compiles("foo|bar"));
    assert!(pattern_compiles("foo|bar|baz"));
    // root|root and cur|cur do not mix.
    assert!(pattern_compiles("/test|/doc"));
    assert!(pattern_compiles(".//p|.//doc"));
    assert!(pattern_compiles("//a|//b|"));
    assert!(pattern_compiles("x|a|b|"));
    // root against current DOES mix, in either order — a bare relative step
    // is CUR too, so `/test|doc` mixes (the old port said it did not).
    assert!(!pattern_compiles("/test|doc"));
    assert!(!pattern_compiles("doc|//p"));
    assert!(!pattern_compiles("/test|.//p"));
    assert!(!pattern_compiles(".//p|/test"));
    assert!(!pattern_compiles("doc|/test|.//p"));
    assert!(!pattern_compiles("//a|b|"));
    // A trailing '|' yields NO last alternative: the loop tests `*or != 0`
    // after `or++` (:2354, :2414), so `foo|` compiles as just `foo` and
    // `/test|` as just `/test`. probe12 V7-V9: the oracle answers `/test`,
    // an earlier split-on-'|' answered ''.
    assert!(pattern_compiles("foo|"));
    assert!(pattern_compiles("/test|"));
    assert!(pattern_compiles(".|"));
    assert!(pattern_compiles("/a|"));
    assert!(pattern_compiles("./a|"));
    assert!(pattern_compiles("a|.|"));
    // An EMPTY alternative in the MIDDLE or at the FRONT is still compiled,
    // and `xmlCompilePathPattern("")` fails (:1224-1305 → no step).
    assert!(!pattern_compiles("|foo"));
    assert!(!pattern_compiles("foo||bar"));
    assert!(!pattern_compiles("|"));
    assert!(!pattern_compiles("|a|"));
    // A failing alternative kills the whole pattern, mixed or not.
    assert!(!pattern_compiles("foo|123"));
    assert!(!pattern_compiles("foo|bar junk"));
    assert!(!pattern_compiles("1|2|"));
    assert!(!pattern_compiles("a[1]|b|"));
}

#[test]
fn the_trailing_blank_asymmetry_of_the_step_compiler() {
    // pattern.c:1049-1052 — a NAME step skips the blanks that FOLLOW it; the `.` (:1012-1019) and
    // bare `*` (:1038-1041) steps do NOT, and `xmlCompilePathPattern` has no skip between the step
    // loop and the trailing check (:1302). So a trailing blank survives only when the LAST step is
    // `.` or `*`. Against the judge: `*/*|`, `a/.|`, `a|b |`, `a| *|`, ` * |`, `a |b|` compile
    // STREAM; `*/* |`, `a/. |`, `a/. |`, `//|`, `a//|` FAIL.
    assert!(pattern_compiles("*/*|"));
    assert!(!pattern_compiles("*/* |"));
    assert!(pattern_compiles("a/.|"));
    assert!(!pattern_compiles("a/. |"));
    assert!(!pattern_compiles("a/ . |"));
    assert!(pattern_compiles("a|b |"));
    assert!(pattern_compiles("a| *|"));
    assert!(pattern_compiles(" * |"));
    assert!(pattern_compiles("a |b|"));
    assert!(!pattern_compiles("  |"));
    assert!(!pattern_compiles("//|"));
    assert!(!pattern_compiles("a//|"));
    assert!(!pattern_compiles("a|..|"));
    // //a//b | and .//a | compile (their last step is a NAME, which eats
    // the trailing blank).
    assert!(pattern_compiles("//a//b |"));
    assert!(pattern_compiles(".//a |"));
}

#[test]
fn a_prefixed_qname_never_triggers_the_anomaly() {
    // probe11 P2 — the correction. `#xmlns(t=urn:t)xpointer(//t:p)`
    // followed by `//p[1]`: `//t:p` is NOT stream-compiled (gate (b), nsNr ==
    // 0), so the stream flag is never set and the later part evaluates
    // normally → count 1. An earlier version counted the `xmlns()` registrations and
    // called `//t:p` streamable → the flag stuck → EMPTY. The oracle agrees
    // with the corrected rule (tests/cases/3b-pfx entry `b`).
    let (seen, n) = run(
        "xmlns(t=urn:t)xpointer(//t:p)xpointer(//p[1])",
        vec![
            ("//t:p", Body::Nodes(Vec::new())),
            ("//p[1]", Body::Nodes(nodes(1))),
        ],
    );
    // BOTH bodies are evaluated — the second one is not swallowed.
    assert_eq!(seen, vec!["//t:p".to_string(), "//p[1]".to_string()]);
    assert_eq!(n, 1);
}

#[test]
fn a_streamable_empty_part_makes_a_later_predicate_part_empty() {
    // The anomaly (probe10 A1): `//nope` stream-compiles to an
    // empty node-set, so `comp->stream` stays set and the later `//p[1]`
    // (which carries '[' → not stream-compiled) re-runs `//nope` instead of
    // evaluating itself → the fragment is EMPTY.
    let (seen, n) = run(
        "xpointer(//nope)xpointer(//p[1])",
        vec![
            ("//nope", Body::Nodes(Vec::new())),
            ("//p[1]", Body::Nodes(nodes(1))),
        ],
    );
    // `//p[1]` is NEVER evaluated — the cascade re-runs `//nope`.
    assert_eq!(seen, vec!["//nope".to_string()]);
    assert_eq!(n, 0);
}

#[test]
fn a_later_streamable_part_still_wins_after_an_empty_one() {
    // probe10 C2/B8: a later STREAMABLE part replaces the stream comp and
    // selects normally, so `//nope` + `/test` → `<test>`.
    let (seen, n) = run(
        "xpointer(//nope)xpointer(/test)",
        vec![
            ("//nope", Body::Nodes(Vec::new())),
            ("/test", Body::Nodes(nodes(1))),
        ],
    );
    assert_eq!(seen, vec!["//nope".to_string(), "/test".to_string()]);
    assert_eq!(n, 1);
}

#[test]
fn the_stream_road_compiles_a_later_body_and_reports_its_block() {
    // S01-s05. `//nope` sets `comp->stream`, so the later `1+` is not stream-compiled and the
    // anomaly would swallow it — but `xmlXPathEvalExpr` COMPILES it first
    // (xpath-2.11.9.c:14402-14416) and the failure raises through `xmlXPathErr` BEFORE
    // `CHECK_ERROR` returns. `ctxt->error` is then non-OK, so the cascade stops at
    // xpointer-2.11.9.c:1126-1128 and the THIRD part — which would otherwise win — never runs.
    let frag = "xpointer(//nope)xpointer(1+)xpointer(//p[1])";
    let (n, lines, seen) = probe(
        frag,
        vec![
            ("//nope", Body::Nodes(Vec::new())),
            ("//p[1]", Body::Nodes(nodes(1))),
        ],
    );
    assert_eq!(n, 0);
    // `1+` stops on the body's NUL, so `int1 == strlen(str1)` and the block
    // is the bare message line (error.c:430-442).
    assert_eq!(
        lines,
        vec![vec!["XPath error : Invalid expression".to_string()]]
    );
    // Only the STREAM part reached the evaluator; `1+` and `//p[1]` did not.
    assert_eq!(seen, vec!["//nope".to_string()]);
}

#[test]
fn the_stream_road_block_carries_the_body_as_its_dump() {
    // The base is the BODY buffer (`ctxt->base` was swapped to it at xpointer-2.11.9.c:1010) and
    // the offset is the compiler's stop offset, so `()` dumps the body and a caret under it. C03 —
    // byte-identical to the judge.
    let (n, lines, seen) = probe(
        "xpointer(//nope)xpointer(())",
        vec![("//nope", Body::Nodes(Vec::new()))],
    );
    assert_eq!(n, 0);
    assert_eq!(
        lines,
        vec![vec![
            "XPath error : Invalid expression".to_string(),
            "()".to_string(),
            " ^".to_string(),
        ]]
    );
    assert_eq!(seen, vec!["//nope".to_string()]);
}

#[test]
fn a_later_body_that_compiles_is_still_swallowed_by_the_stream() {
    // The CONTROL half : the compile SUCCEEDS, so `xmlXPathRunEval` (:14432) finds `comp->stream`
    // still set and re-runs the EARLIER pattern — no line is raised and the body is never handed to
    // the evaluator. K01/k04-k06.
    let (n, lines, seen) = probe(
        "xpointer(//nope)xpointer(//p[1])",
        vec![
            ("//nope", Body::Nodes(Vec::new())),
            ("//p[1]", Body::Nodes(nodes(1))),
        ],
    );
    assert_eq!(n, 0);
    assert!(lines.is_empty());
    assert_eq!(seen, vec!["//nope".to_string()]);
}

#[test]
fn an_empty_predicate_first_part_does_not_trigger_the_anomaly() {
    // The anomaly needs an EMPTY STREAMABLE part first. `//p[9]` carries '['
    // → not stream-compiled → the stream flag is never set → the later
    // `//p[1]` evaluates normally and wins.
    let (seen, n) = run(
        "xpointer(//p[9])xpointer(//p[1])",
        vec![
            ("//p[9]", Body::Nodes(Vec::new())),
            ("//p[1]", Body::Nodes(nodes(1))),
        ],
    );
    assert_eq!(seen, vec!["//p[9]".to_string(), "//p[1]".to_string()]);
    assert_eq!(n, 1);
}

#[test]
fn an_error_in_a_prefixed_part_stops_the_cascade() {
    // probe11 P5 (`<f>`): `#xmlns(t=urn:t)xpointer(//u:p)xpointer(/test)`
    // resolves to NOTHING. `u` is unbound, so libxml2's evaluation of the
    // part FAILS, and a failed part stops the cascade (xpointer.c:1126-1128)
    // — the later STREAMABLE `/test` never wins. The oracle agrees (count 0).
    let (seen, n) = run(
        "xmlns(t=urn:t)xpointer(//u:p)xpointer(/test)",
        vec![("//u:p", Body::Error), ("/test", Body::Nodes(nodes(1)))],
    );
    assert_eq!(seen, vec!["//u:p".to_string()]);
    assert_eq!(n, 0);
}

#[test]
fn trailing_text_after_a_full_part_is_ignored() {
    // probe3 A19 — "Short evaluation" (:1263-1266) skips the CUR != 0 check.
    let (seen, n) = run(
        "xpointer(//p[1])junk",
        vec![("//p[1]", Body::Nodes(nodes(1)))],
    );
    assert_eq!(seen, vec!["//p[1]".to_string()]);
    assert_eq!(n, 1);
}

#[test]
fn unknown_schemes_never_reach_the_evaluator() {
    // `id` is not a scheme; `bogus`, `XPOINTER` (case-sensitive) and
    // `x:pointer` (one NAME — flags 0 does not stop at ':') are unknown.
    // `xmlns` IS a scheme — the tests below cover it.
    for frag in ["id(p1)", "bogus(//p)", "XPOINTER(//p)", "x:pointer(//p)"] {
        let (seen, n) = run(frag, vec![]);
        assert!(seen.is_empty(), "{frag} reached the evaluator");
        assert_eq!(n, 0);
    }
}

// --- the BARE NAME (:1267-1270 → xmlXPathIdFunction, :1198-1203) ---

#[test]
fn a_bare_name_selects_the_element_with_that_id() {
    assert_eq!(picked("p1"), vec![4]);
    assert_eq!(picked("d1"), vec![3]);
    // probe8 A4/A5: an unregistered id and a name that is not an id.
    assert_eq!(picked("nothere"), Vec::<u32>::new());
    assert_eq!(picked("test"), Vec::<u32>::new());
}

#[test]
fn a_bare_name_followed_by_a_child_sequence_walks_down() {
    // probe8 B1-B3: `#d1/1`, `/2`, `/3` over <doc>'s element children.
    assert_eq!(picked("d1/1"), vec![4]);
    assert_eq!(picked("d1/2"), vec![5]);
    assert_eq!(picked("d1/3"), vec![6]);
    // B4: past the end. B6: <p id="p1"> has only a TEXT child, which does
    // not count.
    assert_eq!(picked("d1/4"), Vec::<u32>::new());
    assert_eq!(picked("p1/1"), Vec::<u32>::new());
    // B7: two steps.
    assert_eq!(picked("d1/1/1"), Vec::<u32>::new());
    // B8: an unresolved id leaves an EMPTY node-set, so every step is empty.
    assert_eq!(picked("nothere/1"), Vec::<u32>::new());
}

#[test]
fn a_child_step_needs_exactly_one_node_and_a_positive_index() {
    // `xmlXPtrGetChildNo` (:901): indx <= 0 or nodeNr != 1 → EMPTY.
    assert_eq!(picked("d1/0"), Vec::<u32>::new());
    assert_eq!(picked("d1/01"), vec![4]); // "01" is still 1
    assert_eq!(picked("d1/1/"), Vec::<u32>::new()); // trailing slash → 0
}

#[test]
fn a_child_sequence_from_the_document_node() {
    // probe8 C1-C6.
    assert_eq!(picked("/1"), vec![2]);
    assert_eq!(picked("/1/1"), vec![3]);
    assert_eq!(picked("/1/2"), vec![7]);
    assert_eq!(picked("/1/1/1"), vec![4]);
    assert_eq!(picked("/1/1/2"), vec![5]);
    assert_eq!(picked("/1/1/3"), vec![6]);
    // C7/C8: past the end.
    assert_eq!(picked("/1/1/4"), Vec::<u32>::new());
    assert_eq!(picked("/2"), Vec::<u32>::new());
}

#[test]
fn a_document_child_sequence_must_start_at_one() {
    // :1191-1195 — xmlXPtrErr(XML_XPTR_CHILDSEQ_START) sets ctxt->error and
    // xmlXPtrEval nulls the result at :1408-1411. probe9 G13: `#/01` counts
    // 0 even though index 1 was selected internally.
    assert_eq!(picked("/01"), Vec::<u32>::new());
    assert_eq!(picked("/2"), Vec::<u32>::new());
    assert_eq!(picked("/0"), Vec::<u32>::new());
    // C14: a sequence that STARTS with /1 carries no warning, so a later
    // `/01` is fine.
    assert_eq!(picked("/1/01/1"), vec![4]);
    // C12 `//1`: the second `/` has no digits → index 0 → empty anyway.
    assert_eq!(picked("//1"), Vec::<u32>::new());
}

#[test]
fn an_overflowing_child_index_falls_back_to_zero() {
    // :1211-1220 — INT_MAX overflow sets `child = 0`, and GetChildNo(0) is
    // an empty node-set (NOT an error), so the cascade may continue. The
    // sequence still has to START with `/1` or CHILDSEQ_START fires first.
    let (seen, n) = run(
        "element(/199999999999999999999)xpointer(//title)",
        vec![("//title", Body::Nodes(nodes(1)))],
    );
    assert_eq!(seen, vec!["//title".to_string()]);
    assert_eq!(n, 1);
}

#[test]
fn trailing_text_after_a_bare_name_or_child_sequence_is_an_error() {
    // :1271-1274 — the check the FullXPtr "Short evaluation" skips.
    assert_eq!(picked("p1junk"), Vec::<u32>::new());
    assert_eq!(picked("d1/1x"), Vec::<u32>::new());
    assert_eq!(picked("/1x"), Vec::<u32>::new());
    // Blanks are skipped first, so trailing blanks are fine.
    assert_eq!(picked("d1/1  "), vec![4]);
}

// --- the element() scheme (:1026-1047) ---

#[test]
fn element_of_a_child_sequence_walks_from_the_document_node() {
    // probe8 D1-D4.
    assert_eq!(picked("element(/1)"), vec![2]);
    assert_eq!(picked("element(/1/1)"), vec![3]);
    assert_eq!(picked("element(/1/1/1)"), vec![4]);
    assert_eq!(picked("element(/1/1/3)"), vec![6]);
    // Past the end → an empty node-set, and the cascade continues.
    let (seen, n) = run(
        "element(/1/9)xpointer(//title)",
        vec![("//title", Body::Nodes(nodes(1)))],
    );
    assert_eq!(seen, vec!["//title".to_string()]);
    assert_eq!(n, 1);
}

#[test]
fn element_of_a_bare_name_is_an_id_lookup() {
    // probe8 D6/D7/D8: `element(doc)` is an ID lookup for "doc" (no such
    // id → empty), `element(d1)` finds <doc>, `element(d1/1)` walks on.
    assert_eq!(picked("element(doc)"), Vec::<u32>::new());
    assert_eq!(picked("element(d1)"), vec![3]);
    assert_eq!(picked("element(d1/1)"), vec![4]);
}

#[test]
fn element_with_an_unparseable_body_stops_the_cascade() {
    // :1036-1041 — XP_ERROR(XPATH_EXPR_ERROR), which is neither OK nor
    // UNKNOWN_SCHEME, so the cascade returns and the fragment is empty.
    let (seen, n) = run(
        "element()xpointer(//title)",
        vec![("//title", Body::Nodes(nodes(1)))],
    );
    assert!(seen.is_empty());
    assert_eq!(n, 0);
    // `1` is not a NameStartChar.
    let (seen, n) = run(
        "element(1)xpointer(//title)",
        vec![("//title", Body::Nodes(nodes(1)))],
    );
    assert!(seen.is_empty());
    assert_eq!(n, 0);
}

#[test]
fn a_childseq_start_error_inside_a_part_stops_the_cascade() {
    // `element(/2)` warns CHILDSEQ_START, and FullXPtr (:1126-1128) treats
    // that as a syntax error even though it is not XPATH_EXPR_ERROR.
    let (seen, n) = run(
        "element(/2)xpointer(//title)",
        vec![("//title", Body::Nodes(nodes(1)))],
    );
    assert!(seen.is_empty());
    assert_eq!(n, 0);
    // A part that already WON is not reached, so its error never happens.
    let (seen, n) = run(
        "xpointer(//title)element(/2)",
        vec![("//title", Body::Nodes(nodes(1)))],
    );
    assert_eq!(seen, vec!["//title".to_string()]);
    assert_eq!(n, 1);
}

// --- the xmlns() scheme (:1048-1079, XPTR_XMLNS_SCHEME) ---

#[test]
fn parse_ncname_stops_at_a_colon_and_rejects_non_names() {
    // ':' is excluded from the first AND the continuation characters
    // (xpath-2.11.9.c:9876-9886, qualified=0) — unlike parse_name.
    let s: Vec<char> = "t:p=urn".chars().collect();
    let mut p = 0;
    assert_eq!(parse_ncname(&s, &mut p).as_deref(), Some("t"));
    assert_eq!(p, 1); // the scan stops AT the ':'
    // A digit cannot start one.
    let s: Vec<char> = "1t".chars().collect();
    let mut p = 0;
    assert_eq!(parse_ncname(&s, &mut p), None);
    // ':' cannot start one either (a Name could).
    let s: Vec<char> = ":t".chars().collect();
    let mut p = 0;
    assert_eq!(parse_ncname(&s, &mut p), None);
    // '_' starts one; 0xB7 continues it (an Extender in chvalid.h:153).
    let s: Vec<char> = "_t\u{B7}x".chars().collect();
    let mut p = 0;
    assert_eq!(parse_ncname(&s, &mut p).as_deref(), Some("_t\u{B7}x"));
    assert_eq!(p, 4);
}

#[test]
fn xmlns_registers_the_prefix_and_the_cascade_continues() {
    // probe8 E1: the registration is what makes the LATER body match —
    // `//t:p` is only reachable once `t` is bound.
    let mut fake = Fake::new(vec![("//t:p", Body::Nodes(nodes(1)))]);
    let out = eval_fragment("xmlns(t=urn:t)xpointer(//t:p)", &mut fake);
    assert_eq!(out.len(), 1);
    assert_eq!(fake.seen, vec!["//t:p".to_string()]);
    assert_eq!(fake.ns.get("t").map(String::as_str), Some("urn:t"));
}

#[test]
fn xmlns_alone_selects_nothing() {
    // probe8 E3 — the scheme pushes NOTHING on the value stack, so the
    // fragment is an EMPTY node-set.
    let (seen, n) = run("xmlns(t=urn:t)", vec![]);
    assert!(seen.is_empty());
    assert_eq!(n, 0);
}

#[test]
fn a_re_registration_overwrites() {
    // probe8 E10 — `xmlHashUpdateEntry`: the LAST registration wins.
    let mut fake = Fake::new(vec![("//t:p", Body::Nodes(nodes(1)))]);
    let out = eval_fragment("xmlns(t=urn:a)xmlns(t=urn:t)xpointer(//t:p)", &mut fake);
    assert_eq!(out.len(), 1);
    assert_eq!(fake.ns.get("t").map(String::as_str), Some("urn:t"));
}

#[test]
fn a_malformed_xmlns_body_stops_the_cascade() {
    // probe8 E5/E6/E8 + :1056-1077 — XPTR_SYNTAX_ERROR is neither OK nor
    // UNKNOWN_SCHEME, so the cascade returns and the next part is never
    // tried. (E7/E9's shapes also fail URI parsing upstream in the oracle —
    // The gap — but the C's own behaviour is the Stop.)
    for frag in [
        "xmlns(t)xpointer(//title)",          // no '=' (:1064-1071)
        "xmlns()xpointer(//title)",           // empty body: no NCName (:1056-1062)
        "xmlns(=urn:t)xpointer(//title)",     // '=' cannot start an NCName
        "xmlns(1x=urn:t)xpointer(//title)",   // a digit cannot either
        "xmlns(:t=urn:t)xpointer(//title)",   // nor ':'
        "xmlns( t = urn:t)xpointer(//title)", // NO SKIP_BLANKS before the NCName (:1055)
    ] {
        let (seen, n) = run(frag, vec![("//title", Body::Nodes(nodes(1)))]);
        assert!(seen.is_empty(), "{frag} reached the evaluator");
        assert_eq!(n, 0, "{frag} did not stop the cascade");
    }
}

#[test]
fn the_uri_is_everything_after_the_equals() {
    // :1072-1075 — the blanks after '=' are skipped, but the URI runs to
    // the END of the body: trailing blanks and text are part of it, and
    // there is no end-of-body check.
    let mut fake = Fake::new(Vec::new());
    eval_fragment("xmlns(t= urn:t )xpointer(/t:x)", &mut fake);
    // The body is "t= urn:t " — the URI is everything after the blanks
    // following '=', up to the END of the body (trailing blank included;
    // the closing ')' was consumed by the balanced-paren scan).
    assert_eq!(fake.ns.get("t").map(String::as_str), Some("urn:t "));
    // A second '=' stays inside the URI.
    let mut fake2 = Fake::new(Vec::new());
    eval_fragment("xmlns(t=a=b)xpointer(/t:x)", &mut fake2);
    assert_eq!(fake2.ns.get("t").map(String::as_str), Some("a=b"));
    // An empty URI registers the empty string — `xmlStrdup("")`, not NULL,
    // so `xmlXPathRegisterNs` succeeds (xpath-2.11.9.c:5108-5112).
    let mut fake3 = Fake::new(Vec::new());
    eval_fragment("xmlns(t=)xpointer(/t:x)", &mut fake3);
    assert_eq!(fake3.ns.get("t").map(String::as_str), Some(""));
}

#[test]
fn a_bare_xmlns_is_still_an_id_lookup() {
    // The scheme only exists INSIDE `xmlns(...)`; `#xmlns` is a BARE NAME
    // → an ID lookup for "xmlns" → empty here.
    assert_eq!(picked("xmlns"), Vec::<u32>::new());
    // As the tail of a cascade it has no '(' → XPATH_EXPR_ERROR (:963-966,
    // probe8 E11's shape) — the registration before it is inert.
    let (seen, n) = run("xmlns(t=urn:t)other", vec![]);
    assert!(seen.is_empty());
    assert_eq!(n, 0);
}

// --- xmlXPtrGetNthChild (:894-916) ---

#[test]
fn get_nth_child_counts_only_element_and_document_children() {
    let kids = [ref_of(4), ref_of(5), ref_of(6)];
    let counted = |n: NodeRef| n.node != 8;
    assert_eq!(get_nth_child(&kids, 1, counted), Some(ref_of(4)));
    assert_eq!(get_nth_child(&kids, 2, counted), Some(ref_of(5)));
    assert_eq!(get_nth_child(&kids, 3, counted), Some(ref_of(6)));
    // Past the end → NULL (:909-910).
    assert_eq!(get_nth_child(&kids, 4, counted), None);
    // A non-counting child is skipped without consuming an index.
    let mixed = [ref_of(8), ref_of(4), ref_of(5)];
    assert_eq!(get_nth_child(&mixed, 1, counted), Some(ref_of(4)));
    assert_eq!(get_nth_child(&[], 1, counted), None);
}

#[test]
fn get_nth_child_with_zero_returns_the_child_after_the_first() {
    // :903-913 — `i` starts at 0 and `i == no` can never fire for no == 0,
    // so the loop exits on `i > no` and hands back `cur->next`. Unreachable
    // from child_seq (GetChildNo rejects indx <= 0), but the walk keeps the
    // C's shape.
    let kids = [ref_of(4), ref_of(5)];
    let counted = |n: NodeRef| n.node != 8;
    assert_eq!(get_nth_child(&kids, 0, counted), Some(ref_of(5)));
    // With a single child the loop runs into `cur == NULL`.
    let one = [ref_of(4)];
    assert_eq!(get_nth_child(&one, 0, counted), None);
}

#[test]
fn a_fragment_with_leading_blanks_still_parses() {
    let (seen, n) = run(
        "  xpointer(//p[1])",
        vec![("//p[1]", Body::Nodes(nodes(1)))],
    );
    assert_eq!(seen, vec!["//p[1]".to_string()]);
    assert_eq!(n, 1);
}

#[test]
fn a_non_name_start_yields_an_empty_fragment() {
    // probe4 Q2c `.//p[1]` — '.' is not a NameStartChar, so
    // xmlXPathParseName returns NULL (:1260-1262).
    let (seen, n) = run(".//p[1]", vec![]);
    assert!(seen.is_empty());
    assert_eq!(n, 0);
}

// --- The raises the cascade makes on stderr ---

/// The stderr LINES a fragment raises, in order (the shape
/// [`crate::runtime::eval_xpointer`] prints).
fn lines(frag: &str, table: Vec<(&'static str, Body)>) -> Vec<Vec<String>> {
    let mut fake = Fake::new(table);
    let (_, sink, _) = eval_fragment_reported(frag, &mut fake);
    sink.iter().map(XptrRaise::lines).collect()
}

/// The same, as the raw raises — for the base/pos assertions.
fn raises(frag: &str, table: Vec<(&'static str, Body)>) -> Vec<XptrRaise> {
    let mut fake = Fake::new(table);
    eval_fragment_reported(frag, &mut fake).1
}

#[test]
fn an_unterminated_part_raises_a_bare_syntax_error_line() {
    // :999-1003 — the scan runs to the END of the fragment, so `int1 == strlen(str1)` and
    // error.c:430-442's dump never fires: the block is ONE line. Probes s01/s02/s03/s16.
    for frag in [
        "xpointer(/root/a[1]",
        "xpointer(/root/a/text()",
        "xpointer(",
        "xpointer(/root/a[1",
    ] {
        let r = raises(frag, vec![]);
        assert_eq!(r.len(), 1, "{frag}");
        assert!(r[0].xpath, "{frag}");
        assert_eq!(r[0].message, "Syntax error", "{frag}");
        assert_eq!(r[0].base, frag, "{frag}");
        assert_eq!(r[0].pos, frag.chars().count(), "{frag}");
        assert_eq!(
            lines(frag, vec![]),
            vec![vec!["XPath error : Syntax error"]]
        );
    }
}

#[test]
fn a_part_without_a_paren_raises_at_its_name_end_with_a_dump() {
    // :963-966 — reachable only from the SECOND part of a cascade, and there
    // `cur` is mid-fragment, so the dump block DOES fire. Probe e04's shape.
    let frag = "xpointer(/a) junk xpointer(/b)";
    let r = raises(frag, vec![("/a", Body::Nodes(Vec::new()))]);
    assert_eq!(r.len(), 1);
    assert!(r[0].xpath);
    assert_eq!(r[0].message, "Invalid expression");
    assert_eq!(r[0].base, frag);
    assert_eq!(r[0].pos, 17); // the blank that follows "junk"
    assert_eq!(
        lines(frag, vec![("/a", Body::Nodes(Vec::new()))]),
        vec![vec![
            "XPath error : Invalid expression".to_string(),
            frag.to_string(),
            format!("{}^", " ".repeat(17)),
        ]]
    );
}

#[test]
fn every_unknown_scheme_prints_its_own_parser_error_line() {
    // :1081-1082 — `xmlXPtrErr` has NO "only report the first error" guard
    // (2.11.9 xpointer.c:95-130), the cascade continues past it, and the
    // `XML_FROM_XPOINTER` channel is `parser ` with NO dump block.
    // Probe e06/e13.
    assert_eq!(
        lines("foo(x) bar(y)", vec![]),
        vec![
            vec!["parser error : unsupported scheme 'foo'"],
            vec!["parser error : unsupported scheme 'bar'"],
        ]
    );
    // An unknown scheme followed by an unterminated part: TWO lines, in order.
    let frag = "foo(x)xpointer(/root/a[1]";
    let r = raises(frag, vec![]);
    assert_eq!(r.len(), 2);
    assert!(!r[0].xpath && r[1].xpath);
    assert_eq!(lines(frag, vec![])[1], vec!["XPath error : Syntax error"]);
}

#[test]
fn a_child_sequence_that_does_not_start_at_one_warns() {
    // :1194-1195 — `parser error : warning: ChildSeq not starting by /1`, on
    // the `parser ` channel with no dump. Probe s13/e07.
    let r = raises("/2", vec![]);
    assert_eq!(r.len(), 1);
    assert!(!r[0].xpath);
    assert_eq!(r[0].message, "warning: ChildSeq not starting by /1");
    assert_eq!(
        lines("/2", vec![]),
        vec![vec!["parser error : warning: ChildSeq not starting by /1"]]
    );
    // `#/1/2` starts with `/1`, so no warning.
    assert!(lines("/1/2", vec![]).is_empty());
}

#[test]
fn a_missing_name_raises_invalid_expression_without_a_dump() {
    // :1260-1262 — `xmlXPathParseName` leaves `cur` where SKIP_BLANKS put it
    // (xpath.c:9829-9862 has no scan on failure), so an EMPTY fragment raises
    // at 0 of an EMPTY base and a blanks-only one at 2 of a 2-char base: in
    // both, `int1 == strlen(str1)` and the dump never fires. Probe s10/e14.
    for (frag, pos) in [("", 0), ("  ", 2)] {
        let r = raises(frag, vec![]);
        assert_eq!(r.len(), 1, "{frag:?}");
        assert_eq!(r[0].message, "Invalid expression");
        assert_eq!(r[0].base, frag);
        assert_eq!(r[0].pos, pos, "{frag:?}");
        assert_eq!(
            lines(frag, vec![]),
            vec![vec!["XPath error : Invalid expression"]]
        );
    }
}

#[test]
fn trailing_text_after_a_bare_name_dumps_the_fragment_and_a_caret() {
    // :1273-1274 — the raise is mid-fragment, so the dump block fires.
    // Probe e05 (`input.xml#aid junk`).
    let frag = "aid junk";
    let r = raises(frag, vec![]);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].pos, 4); // the blank after the ID
    assert_eq!(
        lines(frag, vec![]),
        vec![vec![
            "XPath error : Invalid expression".to_string(),
            "aid junk".to_string(),
            "    ^".to_string(),
        ]]
    );
}

#[test]
fn the_element_and_xmlns_arms_raise_at_the_part_end_not_the_body() {
    // The arms capture `oldBase`/`oldCur` (:1029/:1051/:1072) and RESTORE them
    // before the raise, so `str1` is the whole fragment and `int1` is the
    // offset just past this part's ')'. Probe e01/e02/e03/e09/e10: every one
    // of them ENDS the part at the fragment's end, so NO dump ever fires.
    for (frag, message) in [
        ("element(1)", "Invalid expression"),
        ("element()", "Invalid expression"),
        ("element(1/1)", "Invalid expression"),
        ("xmlns(t:p=urn:t)", "Syntax error"),
        ("xmlns()", "Syntax error"),
        ("xmlns(=urn:t)", "Syntax error"),
    ] {
        let r = raises(frag, vec![]);
        assert_eq!(r.len(), 1, "{frag}");
        assert_eq!(r[0].message, message, "{frag}");
        assert_eq!(r[0].base, frag, "{frag}");
        assert_eq!(r[0].pos, frag.chars().count(), "{frag}");
        assert_eq!(
            lines(frag, vec![]),
            vec![vec![format!("XPath error : {message}")]],
            "{frag}"
        );
    }
    // A part that ends BEFORE the fragment does dump — `xmlns(t)xpointer(/t:x)`
    // ends its part at offset 8 of a 22-char fragment (error.c:430-442).
    let frag = "xmlns(t)xpointer(/t:x)";
    let r = raises(frag, vec![]);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].message, "Syntax error");
    assert_eq!(r[0].pos, 8);
    assert_eq!(
        lines(frag, vec![]),
        vec![vec![
            "XPath error : Syntax error".to_string(),
            frag.to_string(),
            "        ^".to_string(),
        ]]
    );
}

#[test]
fn a_successful_fragment_raises_nothing() {
    // The control: a fragment that selects keeps stderr clean.
    assert!(lines("xpointer(//p[1])", vec![("//p[1]", Body::Nodes(nodes(1)))]).is_empty());
    // A registration alone is not a raise; only its '(' -less tail is (:963).
    assert!(raises("xmlns(t=urn:t)xpointer(/t:x)", vec![]).is_empty());
    let r = raises("xmlns(t=urn:t)other", vec![]);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].message, "Invalid expression");
    // "other" ends at the fragment's END (offset 19 of 19), so no dump fires.
    assert_eq!(r[0].pos, 19);
}

#[test]
fn stream_walk_family_pins() {
    // The single ANY_NODE family: Some((from_root, prepend)).
    assert_eq!(stream_walk_family("//."), Some((true, false)));
    assert_eq!(stream_walk_family("//./."), Some((true, false)));
    assert_eq!(stream_walk_family(".//."), Some((false, false)));
    assert_eq!(stream_walk_family(".//.|."), Some((false, true)));
    assert_eq!(stream_walk_family("//.|//d"), Some((true, false)));
    assert_eq!(stream_walk_family(".//.|.//."), Some((false, false)));
    // Not the family: element-only, multi-step ANY, gate rejections, bare `.`.
    assert_eq!(stream_walk_family("//a"), None);
    assert_eq!(stream_walk_family("//a//."), None);
    assert_eq!(stream_walk_family("//a//b"), None);
    assert_eq!(stream_walk_family("//node()"), None);
    assert_eq!(stream_walk_family("."), None);
    assert_eq!(stream_walk_family("///."), None);
}

#[test]
fn multi_any_family_pins() {
    // Single-alternative multi-step ANY: true.
    assert!(multi_any_family("//a//."));
    assert!(multi_any_family("//a//b//."));
    assert!(multi_any_family("//a//.|"));
    assert!(multi_any_family(".//a//."));
    // Unions WITH a multi-step ANY branch: the whole pattern stream-compiles (same kind), so the
    // judge walks every alternative's nodes in document order together.
    assert!(multi_any_family("//a//.|//b//."));
    assert!(multi_any_family("//a//.|//e//."));
    assert!(multi_any_family("//a//.|//b")); // MultiAny + element-only
    assert!(multi_any_family("//a//.|//zz")); // second branch matches nothing
    assert!(multi_any_family("//b//.|//a//.")); // order of alternatives is free
    assert!(multi_any_family("//a//.|//a//.")); // duplicate branch
    assert!(multi_any_family("//a//.|//b//.|//e//.")); // three branches
    assert!(multi_any_family("//a//.|//e//.|")); // trailing pipe, two branches
    assert!(multi_any_family("//a//.| //b//.")); // blank before the branch
    assert!(multi_any_family(".//a//.|.//b//.")); // current-kind union
    assert!(multi_any_family(".//a//.|.")); // BareDot companion, same kind
    // Not the family: element-only, single-ANY, bare `.`, gate rejections,
    // Mixed-kind unions (both roads ext-sort identically), BareDot-led unions
    // with a ROOT multi-step (mixed kinds), and the single-ANY-led walks.
    assert!(!multi_any_family("//a"));
    assert!(!multi_any_family("//a//b"));
    assert!(!multi_any_family("//."));
    assert!(!multi_any_family("."));
    assert!(!multi_any_family("//node()"));
    assert!(!multi_any_family("///."));
    assert!(!multi_any_family("//.|//a//.")); // SingleAny-led: StreamWalk road
    assert!(!multi_any_family("//a//.|b//.")); // mixed kinds: ROOT + CUR
    assert!(!multi_any_family(".//a//.|//b//.")); // mixed kinds: CUR + ROOT
    assert!(!multi_any_family("|//a//.")); // empty leading alternative fails the gate
}

#[test]
fn emit_ops_agrees_with_path_pattern() {
    fn emitted(s: &str) -> Option<Vec<PatOp>> {
        let chars: Vec<char> = s.chars().collect();
        let mut p = 0usize;
        emit_ops(&chars, &mut p)
    }
    // Accept + the exact steps the C compiler emits.
    assert_eq!(
        emitted("//.").unwrap(),
        vec![PatOp::Ancestor, PatOp::Elem(None)]
    );
    assert_eq!(
        emitted(".//.").unwrap(),
        vec![PatOp::Ancestor, PatOp::Elem(None)]
    );
    assert_eq!(
        emitted("//a").unwrap(),
        vec![PatOp::Ancestor, PatOp::Elem(Some("a".into()))]
    );
    assert_eq!(
        emitted("/a").unwrap(),
        vec![PatOp::Root, PatOp::Elem(Some("a".into()))]
    );
    assert_eq!(emitted("*").unwrap(), vec![PatOp::All]);
    assert_eq!(emitted(".").unwrap(), vec![PatOp::Elem(None)]);
    // Reject: incomplete paths, a non-name step, trailing text.
    for bad in ["", "/", "//", "foo/", ".//", "..", "1", "'s'"] {
        assert!(emitted(bad).is_none(), "emit_ops({bad:?}) must reject");
    }
    // The two ports must agree on acceptance across a battery.
    for s in [
        "//.", ".//.", "//a", "//a//b", "/a", "*", ".", "//./.", "a/b", "///.", "foo/", "//", "1",
        "..",
    ] {
        let c1: Vec<char> = s.chars().collect();
        let mut p1 = 0usize;
        let accepted = path_pattern(&c1, &mut p1);
        let c2: Vec<char> = s.chars().collect();
        let mut p2 = 0usize;
        let emitted = emit_ops(&c2, &mut p2).is_some();
        assert_eq!(
            accepted, emitted,
            "path_pattern and emit_ops disagree on {s:?}"
        );
    }
}
