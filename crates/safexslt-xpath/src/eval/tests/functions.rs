//! Tests: functions.

use super::*;

#[test]
fn namespace_named_test_matches_prefix_only() {
    // oracle E6: namespace::d matches the d declaration, not xml or default
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a = b.el(r, "a");
    b.nsd(a, "d", "urn:d");
    let t = b.tree();
    assert_eq!(run(&t, "//a/namespace::d", &no_ns()), ["ns[d]"]);
}

#[test]
fn namespace_default_declaration_named_empty() {
    // oracle E7: an own default ns (prefix "") is present on the axis but
    // never matched by a named test
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a = b.el(r, "a");
    b.txt(a, "1");
    b.nsd(a, "", "");
    let t = b.tree();
    let all = run(&t, "//a/namespace::*", &no_ns());
    assert_eq!(all, ["ns[xml]", "ns[]"]);
    assert_eq!(run(&t, "//a/namespace::d", &no_ns()), Vec::<String>::new());
}

#[test]
fn namespace_parent_is_the_collecting_element() {
    // libxml2's node-set duplicate carries the COLLECTING element
    // in ns->next (xmlXPathNodeSetDupNs :2635) and the parent/ancestor
    // axes return it (:6399-6406, :6511-6519) — not the DECLARING element.
    // Oracle: general/bug-63 (copy-of ".." over namespace::*) and
    // REC/test-12.4-1 (generate-id). d is declared on r, collected under a.
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    b.nsd(r, "d", "urn:d");
    b.el(r, "a");
    let t = b.tree();
    assert_eq!(run(&t, "//a/namespace::d/..", &no_ns()), ["a[]"]);
    // The ancestor traversal starts at the collecting element (a), then
    // climbs (r); the public entry sorts the set into document order.
    assert_eq!(
        run(&t, "//a/namespace::d/ancestor::*", &no_ns()),
        ["r[]", "a[]"]
    );
}

#[test]
fn walks_from_a_namespace_node_start_at_the_collecting_element() {
    // xpath.c:8193-8200 and :8316-8324. The ancestors of that element don't precede it.
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    b.nsd(r, "d", "urn:d");
    let p = b.el(r, "p");
    b.el(p, "a");
    b.el(p, "b");
    b.el(p, "c");
    let t = b.tree();
    for prefix in ["d", "xml"] {
        let walk = |axis: &str| run(&t, &format!("//b/namespace::{prefix}/{axis}::*"), &no_ns());
        assert_eq!(walk("following"), ["c[]"], "{prefix}");
        assert_eq!(walk("preceding"), ["a[]"], "{prefix}");
    }
}

// ---- prefix resolution ------------------------------------------------

#[test]
fn prefixed_name_test_resolves_against_stylesheet() {
    // oracle G4: p declared in the stylesheet → //p:a matches
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let p = b.nsd(r, "p", "urn:p");
    let a = b.el(r, "a");
    b.txt(a, "1");
    b.bind(a, p);
    let t = b.tree();
    let pfx = MapResolver(BTreeMap::from([("p".to_string(), "urn:p".to_string())]));
    assert_eq!(run(&t, "//p:a", &pfx), ["a[1]"]);
}

#[test]
fn prefixed_name_test_uri_mismatch_empty() {
    // oracle G5: p → a different URI → no match
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let p = b.nsd(r, "p", "urn:p");
    let a = b.el(r, "a");
    b.txt(a, "1");
    b.bind(a, p);
    let t = b.tree();
    let pfx = MapResolver(BTreeMap::from([("p".to_string(), "urn:other".to_string())]));
    assert_eq!(run(&t, "//p:a", &pfx), Vec::<String>::new());
}

#[test]
fn path_concat_argument_chain_trips_two_earlier() {
    // The FIRST argument's whole compiled op graph is entered, not
    // just its SORT op. `a` compiles to SORT → COLLECT → NODE (:10950,
    // :11380, :10653), so with the ARG chain the deepest entry is
    // N + 2 + 2 = N + 4 — the oracle rejects a flat concat of PATH arguments
    // at 996, two earlier than the 998 of literals. an earlier version charged only the
    // SORT level (N + 3 → 997), which is the ±1 residual this task closes.
    let t = path_tree();
    let no = no_ns();
    let ev = Evaluator::new(&t, &no);
    let ctx = Context::top(t.root());
    let limit = MAX_RECURSION_DEPTH;

    // 995 path arguments: deepest entry 995 + 4 = 999 < 1000.
    assert!(
        ev.eval(&path_concat_call(limit - 5), &ctx).is_ok(),
        "{} path arguments must still evaluate",
        limit - 5
    );
    // 996 path arguments: deepest entry 996 + 4 = 1000 → reject.
    assert_eq!(
        ev.eval(&path_concat_call(limit - 4), &ctx),
        Err(EvalError::RecursionLimit),
        "{} path arguments must trip the limit",
        limit - 4
    );
}

#[test]
fn the_deepest_argument_not_the_first_lowers_the_threshold() {
    // arg_j's compiled form is entered at `d + (n - j) + 1`, so a
    // LATER argument sits one level shallower but keeps its own SORT /
    // COLLECT / NODE levels. A wide call therefore trips at the argument with
    // the deepest total, which is not always the first:
    //
    //   all literals   → N + 2                → trips at MAX - 2  (998)
    //   path first     → N + 4                → trips at MAX - 4  (996)
    //   literal, path  → N + 3 (the PATH wins)→ trips at MAX - 3  (997)
    //
    // Measured exactly those three on the oracle.
    let t = path_tree();
    let no = no_ns();
    let ev = Evaluator::new(&t, &no);
    let ctx = Context::top(t.root());
    let limit = MAX_RECURSION_DEPTH;

    // path first, literals after: trips at MAX - 4, ok at MAX - 5.
    assert!(
        ev.eval(&concat_path_first(limit - 5), &ctx).is_ok(),
        "path-first concat with {} arguments must evaluate",
        limit - 5
    );
    assert_eq!(
        ev.eval(&concat_path_first(limit - 4), &ctx),
        Err(EvalError::RecursionLimit),
        "path-first concat with {} arguments must trip the limit",
        limit - 4
    );

    // literal first, path second: the PATH at MAX - 3 is the deepest, so it
    // trips one argument earlier than an all-literal concat.
    assert!(
        ev.eval(&concat_literal_then_path(limit - 4), &ctx).is_ok(),
        "literal-then-path concat with {} arguments must evaluate",
        limit - 4
    );
    assert_eq!(
        ev.eval(&concat_literal_then_path(limit - 3), &ctx),
        Err(EvalError::RecursionLimit),
        "literal-then-path concat with {} arguments must trip the limit",
        limit - 3
    );
}

#[test]
fn a_dot_argument_is_one_level_shallower_than_a_path() {
    // libxml2's `xmlXPathCompStep` (:11265-11267) pushes NO op for `.`, so the argument's compiled
    // form is SORT → NODE (:10950 around the basis op :10653) and the deepest entry is N + 3 — the
    // same as a VARIABLE, one level SHALLOWER than a path (N + 4, because a path also pushes a
    // COLLECT :11380) and one shallower than `self::node()` written out. Measured the oracle at
    // 997; before this fix the parser expanded `.` to a `self::node()` step and we rejected 996.
    let t = path_tree();
    let no = no_ns();
    let ev = Evaluator::new(&t, &no);
    let ctx = Context::top(t.root());
    let limit = MAX_RECURSION_DEPTH;

    // 996 dot arguments: deepest entry 996 + 3 = 999 < 1000.
    assert!(
        ev.eval(&dot_concat_call(limit - 4), &ctx).is_ok(),
        "{} dot arguments must still evaluate",
        limit - 4
    );
    // 997 dot arguments: deepest entry 997 + 3 = 1000 → reject.
    assert_eq!(
        ev.eval(&dot_concat_call(limit - 3), &ctx),
        Err(EvalError::RecursionLimit),
        "{} dot arguments must trip the limit",
        limit - 3
    );
}

// ---- core function library ------------------------------------
//
// Every expectation is an oracle probe result, grouped by function family.

#[test]
fn fn_position_and_last() {
    // oracle A4/A5: the top-level context has proximity 1 and size 1
    let t = doc_tree();
    assert_eq!(run_str(&t, "position()", &no_ns()), "1");
    assert_eq!(run_str(&t, "last()", &no_ns()), "1");
    // oracle A6-A8: predicates read proximityPosition / contextSize
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    for _ in 0..3 {
        b.el(r, "a");
    }
    let t = b.tree();
    assert_eq!(run_str(&t, "count(//a[position()=2])", &no_ns()), "1");
    assert_eq!(run_str(&t, "count(//a[last()])", &no_ns()), "1");
    assert_eq!(run_str(&t, "count(//a[position()<3])", &no_ns()), "2");
    // direct proximity / context-size bookkeeping (State → function)
    let ctx = Context {
        node: ROOT,
        proximity_position: 4,
        context_size: 9,
    };
    assert_eq!(
        run_val_ctx(&t, "position()", &no_ns(), ctx),
        Value::Number(4.0)
    );
    assert_eq!(run_val_ctx(&t, "last()", &no_ns(), ctx), Value::Number(9.0));
}

#[test]
fn fn_zero_arity_rejects_arguments() {
    // libxml2's `CHECK_ARITY(0)` on the four zero-argument core
    // functions (xpath.c:6912 last, :6933 position, :7904 true, :7917 false).
    // An argument raises XPATH_INVALID_ARITY, `xmlXPathEvalExpression`
    // returns NULL, and libxslt stops the transform ("XPath evaluation
    // returned no result.", transform.c:4565-4569). The oracle rejects
    // exactly these: xalan/booleanerr07-08 (`true(doc)`, `false(doc)`) and
    // xalan/positionerr01-02-05 (`last(*,2)`, `position(b)`, `last(a)`).
    let t = doc_tree();
    assert_eq!(
        run_err(&t, "last(1)", &no_ns()),
        EvalError::EngineInvalidArity
    );
    assert_eq!(
        run_err(&t, "last(*,2)", &no_ns()),
        EvalError::EngineInvalidArity
    );
    assert_eq!(
        run_err(&t, "position(1)", &no_ns()),
        EvalError::EngineInvalidArity
    );
    assert_eq!(
        run_err(&t, "true(1)", &no_ns()),
        EvalError::EngineInvalidArity
    );
    assert_eq!(
        run_err(&t, "true('x')", &no_ns()),
        EvalError::EngineInvalidArity
    );
    assert_eq!(
        run_err(&t, "false(1)", &no_ns()),
        EvalError::EngineInvalidArity
    );
    assert_eq!(
        run_err(&t, "false(doc)", &no_ns()),
        EvalError::EngineInvalidArity
    );
    // the zero-argument forms still answer
    assert_eq!(run_str(&t, "last()", &no_ns()), "1");
    assert_eq!(run_str(&t, "position()", &no_ns()), "1");
    assert_eq!(run_str(&t, "true()", &no_ns()), "true");
    assert_eq!(run_str(&t, "false()", &no_ns()), "false");
    // inside a predicate the arity check fires the same way
    assert_eq!(
        run_err(&t, "//*[last(1)]", &no_ns()),
        EvalError::EngineInvalidArity
    );
}

/// libxml2's `XPATH_OP_FUNCTION` runs the ARGUMENT STEP
/// first (xpath-2.11.9.c:13140-13145, `if (ctxt->error != XPATH_EXPRESSION_OK)
/// break;`) and only THEN checks the parameter count (:13146-13159) and looks
/// the function up (:13181-13189), so a BROKEN argument's raise is the one
/// that surfaces. We used to check arity first and report the CALL's, and the
/// two unknown-name arms never evaluated the arguments at all.
///
/// Measured f06/f09/f10 and our probes g01-g12; pinned by `own/frag` and
/// `own/select`.
#[test]
fn a_broken_argument_raises_before_the_call_does() {
    let t = doc_tree();
    let n = &no_ns();
    // an UNKNOWN function whose argument is broken: the argument's raise.
    assert_eq!(
        run_err(&t, "nosuchfn(last(1,2))", n),
        EvalError::EngineInvalidArity
    );
    // the mirror: a ZERO-arity call whose argument is unknown.
    assert_eq!(
        run_err(&t, "last(nosuchfn(//a))", n),
        EvalError::UnknownFunction("nosuchfn".into())
    );
    // an arity check that used to fire before the argument was ever
    // evaluated: string() takes 0 or 1, translate() exactly 3, local-name()
    // 0 or 1.
    assert_eq!(
        run_err(&t, "string(nosuchfn(//a),1)", n),
        EvalError::UnknownFunction("nosuchfn".into())
    );
    assert_eq!(
        run_err(&t, "translate(last(1,2),1,2)", n),
        EvalError::EngineInvalidArity
    );
    assert_eq!(
        run_err(&t, "local-name(nosuchfn(//a),1)", n),
        EvalError::UnknownFunction("nosuchfn".into())
    );
    // ARITY OK with a broken argument: the argument is the ONLY raise.
    assert_eq!(
        run_err(&t, "count(nosuchfn(//a))", n),
        EvalError::UnknownFunction("nosuchfn".into())
    );
    assert_eq!(
        run_err(&t, "concat(nosuchfn(//a),1)", n),
        EvalError::UnknownFunction("nosuchfn".into())
    );
    // CONTROLS: a VALID argument leaves the call's own raise alone.
    assert_eq!(
        run_err(&t, "nosuchfn(count(//a))", n),
        EvalError::UnknownFunction("nosuchfn".into())
    );
    assert_eq!(run_err(&t, "last(1,2)", n), EvalError::EngineInvalidArity);
    assert_eq!(run_err(&t, "count(1)", n), EvalError::EngineInvalidType);
    // the predicate road answers the same way.
    assert_eq!(
        run_err(&t, "//a[nosuchfn(last(1,2))]", n),
        EvalError::EngineInvalidArity
    );
}

/// The ARG step runs EXACTLY ONCE per call. libxml2 runs it once (:13140-13145), and a SECOND run
/// prints a second line for an argument that logs while it SUCCEEDS — libexslt's crypto key-length
/// arm is that shape (crypto.c:621-624 logs the pair, sets STOPPED and answers the empty string, so
/// the evaluation SUCCEEDS). K01/k03/ k04 measured the duplicate while [`Self::note_pushed`] still
/// re-evaluated through [`Self::pushed_args`]; the record now rides on the values
/// [`Self::eval_function`] already has.
#[test]
fn the_arguments_are_evaluated_exactly_once() {
    let t = doc_tree();
    let no = no_ns();
    let tally = Arc::new(AtomicUsize::new(0));
    let funcs = FnTable(vec![(
        "bump".into(),
        None,
        Box::new(CountFn(Arc::clone(&tally))),
    )]);
    let e = Evaluator {
        tree: &t,
        prefixes: &no,
        vars: None,
        funcs: Some(&funcs),
        log: None,
    };
    // A SUCCESSFUL call evaluates its argument once.
    let one = e
        .eval(&parse("bump()").unwrap(), &Context::top(t.root()))
        .unwrap();
    assert_eq!(one, Value::Number(1.0), "the registered function answered");
    assert_eq!(tally.load(Ordering::Relaxed), 1);
    // A FAILING call (unknown name) must NOT evaluate the argument twice —
    // the pushed record comes from the values already in hand.
    let err = e
        .eval(&parse("nosuchfn(bump())").unwrap(), &Context::top(t.root()))
        .unwrap_err();
    assert_eq!(tally.load(Ordering::Relaxed), 2, "one evaluation per call");
    assert_eq!(
        err.pushed(),
        [Pushed::Scalar],
        "the record rides on the evaluated value"
    );
    // A call whose ARGUMENT is broken evaluates it once and keeps its record.
    let broken = e
        .eval(
            &parse("last(nosuchfn(bump()))").unwrap(),
            &Context::top(t.root()),
        )
        .unwrap_err();
    assert_eq!(tally.load(Ordering::Relaxed), 3, "one evaluation per call");
    assert_eq!(broken.pushed(), [Pushed::Scalar]);
}

#[test]
fn fn_substring_rounding() {
    // oracle B1-B18, S1-S5 — libxml2's exact rounding (:9073)
    let t = doc_tree();
    let n = &no_ns();
    assert_eq!(run_str(&t, "substring('12345',1.5,2.6)", n), "234");
    assert_eq!(run_str(&t, "substring('12345',0,3)", n), "12");
    assert_eq!(run_str(&t, "substring('12345',0 div 0,3)", n), "");
    assert_eq!(run_str(&t, "substring('12345',1,0 div 0)", n), "");
    assert_eq!(run_str(&t, "substring('12345',-42,1 div 0)", n), "12345");
    assert_eq!(run_str(&t, "substring('12345',-1 div 0,1 div 0)", n), "");
    assert_eq!(run_str(&t, "substring('12345',2)", n), "2345");
    assert_eq!(run_str(&t, "substring('12345',2.5)", n), "345");
    assert_eq!(run_str(&t, "substring('12345',-1)", n), "12345");
    assert_eq!(run_str(&t, "substring('12345',0)", n), "12345");
    assert_eq!(run_str(&t, "substring('12345',1,0)", n), "");
    assert_eq!(run_str(&t, "substring('12345',1,-1)", n), "");
    assert_eq!(run_str(&t, "substring('12345',1.4,2.6)", n), "123");
    assert_eq!(run_str(&t, "substring('12345',2.4,1)", n), "2");
    assert_eq!(run_str(&t, "substring('12345',0.5,2)", n), "12");
    assert_eq!(run_str(&t, "substring('abcdef',2,100)", n), "bcdef");
    assert_eq!(run_str(&t, "substring('abcdef',1 div 0,2)", n), "");
    assert_eq!(run_str(&t, "substring('abcdef',2,1 div 0)", n), "bcdef");
    assert_eq!(run_str(&t, "substring('ab',5,2)", n), "");
    assert_eq!(run_str(&t, "substring('ab',2,2)", n), "b");
    assert_eq!(run_str(&t, "substring('',1,1)", n), "");
    assert_eq!(run_str(&t, "substring('ab',1,1)", n), "a");
    assert_eq!(run_str(&t, "substring('ab',2,5)", n), "b");
}

#[test]
fn fn_name_local_name_namespace_uri() {
    // oracle C1-C26, P1-P3
    // prefixed element and attribute (prefix resolved by the stylesheet)
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let p = b.nsd(r, "p", "urn:p");
    let e = b.el(r, "e");
    b.bind(e, p);
    let pa = b.attr(r, "a", "1");
    b.bind(pa, p);
    let t = b.tree();
    let pfx = MapResolver(BTreeMap::from([("p".to_string(), "urn:p".to_string())]));
    assert_eq!(run_str(&t, "name(//p:e)", &pfx), "p:e");
    assert_eq!(run_str(&t, "local-name(//p:e)", &pfx), "e");
    assert_eq!(run_str(&t, "namespace-uri(//p:e)", &pfx), "urn:p");
    assert_eq!(run_str(&t, "name(//@p:a)", &pfx), "p:a");
    assert_eq!(run_str(&t, "local-name(//@p:a)", &pfx), "a");
    // no-namespace element and attribute
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    b.el(r, "e");
    b.attr(r, "x", "1");
    let t = b.tree();
    assert_eq!(run_str(&t, "name(//e)", &no_ns()), "e");
    assert_eq!(run_str(&t, "namespace-uri(//e)", &no_ns()), "");
    assert_eq!(run_str(&t, "name(//@x)", &no_ns()), "x");
    assert_eq!(run_str(&t, "namespace-uri(//@x)", &no_ns()), "");
    // default-namespace element: name() carries NO prefix (C12)
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let d = b.nsd(r, "", "urn:d");
    let e = b.el(r, "e");
    b.bind(e, d);
    let t = b.tree();
    assert_eq!(run_str(&t, "name(//r/*)", &no_ns()), "e");
    assert_eq!(run_str(&t, "local-name(//r/*)", &no_ns()), "e");
    assert_eq!(run_str(&t, "namespace-uri(//r/*)", &no_ns()), "urn:d");
    // text / comment / root: name and local-name are "" (C15-C17, C25-C26)
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    b.txt(r, "hi");
    b.add(Kind::Comment, "", Some("c"), Some(r));
    let t = b.tree();
    assert_eq!(run_str(&t, "name(/r/text()[1])", &no_ns()), "");
    assert_eq!(run_str(&t, "local-name(/r/text()[1])", &no_ns()), "");
    assert_eq!(run_str(&t, "namespace-uri(/r/text()[1])", &no_ns()), "");
    assert_eq!(run_str(&t, "name(/r/comment()[1])", &no_ns()), "");
    assert_eq!(run_str(&t, "name(/)", &no_ns()), "");
    // PI: name / local-name are the target, namespace-uri "" (P1-P3)
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    b.add(Kind::Pi, "pi", Some("data"), Some(r));
    let t = b.tree();
    assert_eq!(
        run_str(&t, "name(/r/processing-instruction()[1])", &no_ns()),
        "pi"
    );
    assert_eq!(
        run_str(&t, "local-name(/r/processing-instruction()[1])", &no_ns()),
        "pi"
    );
    assert_eq!(
        run_str(
            &t,
            "namespace-uri(/r/processing-instruction()[1])",
            &no_ns()
        ),
        ""
    );
    // namespace node: name / local-name are the prefix (C21-C22)
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    b.nsd(r, "p", "urn:p");
    let t = b.tree();
    assert_eq!(run_str(&t, "name(//r/namespace::p)", &no_ns()), "p");
    assert_eq!(run_str(&t, "local-name(//r/namespace::p)", &no_ns()), "p");
    // empty set and 0-arg (context node = root) (C20, C23-C24)
    assert_eq!(run_str(&t, "name(//zz)", &no_ns()), "");
    assert_eq!(run_str(&t, "name()", &no_ns()), "");
    assert_eq!(run_str(&t, "local-name()", &no_ns()), "");
}

#[test]
fn fn_number_sum_count() {
    // oracle D1-D10
    let t = doc_tree();
    let n = &no_ns();
    assert_eq!(run_str(&t, "number('42abc')", n), "NaN");
    assert_eq!(run_str(&t, "number('')", n), "NaN");
    // D3: number() with the context node's string-value
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    b.txt(r, "3.5");
    let t = b.tree();
    assert_eq!(run_str(&t, "number()", &no_ns()), "3.5");
    // D5/D7: sum and count over a node-set
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    for v in ["1", "2", "3"] {
        let a = b.el(r, "a");
        b.txt(a, v);
    }
    let t = b.tree();
    assert_eq!(run_str(&t, "sum(//a)", &no_ns()), "6");
    assert_eq!(run_str(&t, "count(//a)", &no_ns()), "3");
    // D8/D9: a non-node-set argument is InvalidType
    assert_eq!(
        run_err(&t, "count('abc')", &no_ns()),
        EvalError::EngineInvalidType
    );
    assert_eq!(
        run_err(&t, "sum('abc')", &no_ns()),
        EvalError::EngineInvalidType
    );
}

#[test]
fn fn_id() {
    // oracle I1-I5 + the tokenization quirks of xmlXPathGetElementsByIds
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let e1 = b.el(r, "e");
    let e2 = b.el(r, "e");
    let e3 = b.el(r, "e");
    b.attr(e1, "id", "foo");
    b.attr(e2, "id", "bar");
    b.attr(e3, "id", "baz");
    b.id("foo", e1);
    b.id("bar", e2);
    b.id("baz", e3);
    let t = b.tree();
    let n = &no_ns();
    assert_eq!(run_str(&t, "count(id('foo'))", n), "1");
    assert_eq!(run_str(&t, "count(id('bar baz'))", n), "2");
    assert_eq!(run_str(&t, "count(id('nonexistent'))", n), "0");
    assert_eq!(run_str(&t, "count(id(''))", n), "0");
    // the first token keeps any LEADING blanks (ids base pointer quirk)
    assert_eq!(run_str(&t, "count(id('  foo'))", n), "0");
    assert_eq!(run_str(&t, "count(id(' foo bar '))", n), "1");
    assert_eq!(run_str(&t, "count(id('foo bar baz'))", n), "3");
    // node-set argument: id() per node's string-value
    assert_eq!(run_str(&t, "count(id(//e/@id))", n), "3");
    // arity
    assert_eq!(run_err(&t, "id('a','b')", n), EvalError::EngineInvalidArity);
}

#[test]
fn fn_lang() {
    // oracle L1-L12 — the context node must be an element
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let lang = b.attr(r, "lang", "en");
    b.bind(lang, NodeRef::primary(1)); // the predefined xml namespace node
    let t = b.tree();
    let ctx = Context::top(r);
    let n = &no_ns();
    assert_eq!(run_val_ctx(&t, "lang('en')", n, ctx), Value::Bool(true));
    assert_eq!(run_val_ctx(&t, "lang('EN')", n, ctx), Value::Bool(true));
    assert_eq!(run_val_ctx(&t, "lang('e')", n, ctx), Value::Bool(false));
    assert_eq!(run_val_ctx(&t, "lang('')", n, ctx), Value::Bool(false));
    assert_eq!(run_val_ctx(&t, "lang('enx')", n, ctx), Value::Bool(false));
    // en-US: prefix match, remainder starts with '-'
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let lang = b.attr(r, "lang", "en-US");
    b.bind(lang, NodeRef::primary(1));
    let t = b.tree();
    let ctx = Context::top(r);
    assert_eq!(
        run_val_ctx(&t, "lang('en')", &no_ns(), ctx),
        Value::Bool(true)
    );
    assert_eq!(
        run_val_ctx(&t, "lang('en-US')", &no_ns(), ctx),
        Value::Bool(true)
    );
    assert_eq!(
        run_val_ctx(&t, "lang('fr')", &no_ns(), ctx),
        Value::Bool(false)
    );
    // inherited from an ancestor (L6)
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let lang = b.attr(r, "lang", "en");
    b.bind(lang, NodeRef::primary(1));
    let c = b.el(r, "c");
    let t = b.tree();
    assert_eq!(
        run_val_ctx(&t, "lang('en')", &no_ns(), Context::top(c)),
        Value::Bool(true)
    );
    // a plain (non-xml) `lang` attribute does NOT count (L11)
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    b.attr(r, "lang", "en");
    let t = b.tree();
    assert_eq!(
        run_val_ctx(&t, "lang('en')", &no_ns(), Context::top(r)),
        Value::Bool(false)
    );
    // xml:lang="" (L10) and no attribute at all (L9)
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let lang = b.attr(r, "lang", "");
    b.bind(lang, NodeRef::primary(1));
    let t = b.tree();
    assert_eq!(
        run_val_ctx(&t, "lang('en')", &no_ns(), Context::top(r)),
        Value::Bool(false)
    );
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let t = b.tree();
    assert_eq!(
        run_val_ctx(&t, "lang('en')", &no_ns(), Context::top(r)),
        Value::Bool(false)
    );
    // arity
    assert_eq!(
        run_err(&t, "lang()", &no_ns()),
        EvalError::EngineInvalidArity
    );
}

#[test]
fn fn_string_length_normalize_translate() {
    // oracle F1-F13, M1-M5
    let t = doc_tree();
    let n = &no_ns();
    assert_eq!(run_str(&t, "string-length('héllo')", n), "5");
    assert_eq!(run_str(&t, "string-length('')", n), "0");
    assert_eq!(run_str(&t, "normalize-space('  a   b  c  ')", n), "a b c");
    assert_eq!(run_str(&t, "normalize-space('')", n), "");
    assert_eq!(run_str(&t, "normalize-space('a\t\nb\r\nc')", n), "a b c");
    assert_eq!(run_str(&t, "translate('bar','abc','ABC')", n), "BAr");
    assert_eq!(run_str(&t, "translate('--aaa--','abc-','ABC')", n), "AAA");
    assert_eq!(run_str(&t, "translate('aaa','ab','X')", n), "XXX");
    assert_eq!(run_str(&t, "translate('abc','abc','')", n), "");
    assert_eq!(run_str(&t, "translate('aaa','aa','bb')", n), "bbb");
    // character (not byte) semantics for multi-byte text (M1-M5). Explicit
    // escapes avoid glyph ambiguity: 日=U+65E5 本=U+672C 語=U+8A9E é=U+00E9.
    assert_eq!(
        run_str(&t, "string-length('\u{65e5}\u{672c}\u{8a9e}')", n),
        "3"
    );
    assert_eq!(run_str(&t, "string-length('a\u{e9}\u{65e5}')", n), "3");
    assert_eq!(
        run_str(
            &t,
            "translate('\u{65e5}\u{672c}\u{8a9e}','\u{672c}','X')",
            n
        ),
        "\u{65e5}X\u{8a9e}"
    );
    // a full-width space is NOT normalized (M4)
    assert_eq!(
        run_str(&t, "normalize-space('a\u{3000}b')", n),
        "a\u{3000}b"
    );
    // 0-arg uses the context node's string-value (F2, F5)
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    b.txt(r, "  a   b  ");
    let t = b.tree();
    assert_eq!(run_str(&t, "string-length()", &no_ns()), "9");
    assert_eq!(run_str(&t, "normalize-space()", &no_ns()), "a b");
}

#[test]
fn fn_boolean_and_rounding() {
    // oracle H1-H21
    let t = doc_tree();
    let n = &no_ns();
    assert_eq!(run_str(&t, "boolean('')", n), "false");
    assert_eq!(run_str(&t, "boolean('x')", n), "true");
    assert_eq!(run_str(&t, "boolean(0)", n), "false");
    assert_eq!(run_str(&t, "boolean(1)", n), "true");
    assert_eq!(run_str(&t, "not(true())", n), "false");
    assert_eq!(run_str(&t, "not(false())", n), "true");
    assert_eq!(run_str(&t, "not(0)", n), "true");
    assert_eq!(run_str(&t, "true()", n), "true");
    assert_eq!(run_str(&t, "false()", n), "false");
    assert_eq!(run_str(&t, "floor(2.7)", n), "2");
    assert_eq!(run_str(&t, "floor(-2.7)", n), "-3");
    assert_eq!(run_str(&t, "ceiling(2.1)", n), "3");
    assert_eq!(run_str(&t, "ceiling(-2.1)", n), "-2");
    assert_eq!(run_str(&t, "round(2.5)", n), "3");
    assert_eq!(run_str(&t, "round(2.4)", n), "2");
    assert_eq!(run_str(&t, "round(-2.5)", n), "-2");
    assert_eq!(run_str(&t, "round(0.5)", n), "1");
    assert_eq!(run_str(&t, "round(-0.5)", n), "0");
    assert_eq!(run_str(&t, "round(0 div 0)", n), "NaN");
    assert_eq!(run_str(&t, "floor(1 div 0)", n), "Infinity");
    // floor over a node-set casts the first node (H19)
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a = b.el(r, "a");
    b.txt(a, "2.7");
    let t = b.tree();
    assert_eq!(run_str(&t, "floor(//a)", &no_ns()), "2");
}

#[test]
fn fn_arity_and_dispatch_errors() {
    let t = doc_tree();
    let n = &no_ns();
    // wrong arity → InvalidArity
    assert_eq!(
        run_err(&t, "count(//a, //a)", n),
        EvalError::EngineInvalidArity
    );
    assert_eq!(
        run_err(&t, "substring('ab')", n),
        EvalError::EngineInvalidArity
    );
    assert_eq!(
        run_err(&t, "substring('ab',1,1,1)", n),
        EvalError::EngineInvalidArity
    );
    assert_eq!(
        run_err(&t, "translate('a','b')", n),
        EvalError::EngineInvalidArity
    );
    assert_eq!(run_err(&t, "boolean()", n), EvalError::EngineInvalidArity);
    assert_eq!(run_err(&t, "not(1,2)", n), EvalError::EngineInvalidArity);
    assert_eq!(
        run_err(&t, "starts-with('a')", n),
        EvalError::EngineInvalidArity
    );
    // name-family functions require a node-set argument
    assert_eq!(
        run_err(&t, "local-name('abc')", n),
        EvalError::EngineInvalidType
    );
    assert_eq!(run_err(&t, "name(1,2)", n), EvalError::EngineInvalidArity);
    // unknown unprefixed function → XPATH_UNKNOWN_FUNC_ERROR (:13189)
    assert_eq!(
        run_err(&t, "nosuchfn()", n),
        EvalError::UnknownFunction("nosuchfn".into())
    );
    // prefixed extension with no FnResolver installed → also unknown
    let exsl = MapResolver(BTreeMap::from([(
        "exsl".to_string(),
        "http://exslt.org/common".to_string(),
    )]));
    assert_eq!(
        run_err(&t, "exsl:node-set(//a)", &exsl),
        EvalError::UnknownFunction("node-set".into())
    );
}

#[test]
fn function_resolver_dispatch() {
    let t = doc_tree();
    let no = no_ns();
    let funcs = FnTable(vec![
        ("current".into(), None, Box::new(CurrentFn)),
        ("pos".into(), None, Box::new(PosFn)),
        ("firststr".into(), None, Box::new(FirstStrFn)),
        ("exslp".into(), Some("urn:exsl".into()), Box::new(PosFn)),
        ("count".into(), None, Box::new(ShadowFn)),
    ]);
    let e = Evaluator {
        tree: &t,
        prefixes: &no,
        vars: None,
        funcs: Some(&funcs),
        log: None,
    };
    // current() → the context node as a node-set
    let expr = parse("current()").unwrap();
    assert_eq!(
        e.eval(&expr, &Context::top(ROOT)).unwrap(),
        Value::Nodes(vec![ROOT])
    );
    // FnState carries the proximity/context bookkeeping
    let expr = parse("pos()").unwrap();
    let ctx = Context {
        node: ROOT,
        proximity_position: 3,
        context_size: 7,
    };
    assert_eq!(e.eval(&expr, &ctx).unwrap(), Value::Str("3:7".into()));
    // args are evaluated and sorted into document order before the call
    // (//b/preceding-sibling::a traverses [a2, a1]; sorted → a1 first)
    let expr = parse("firststr(//b/preceding-sibling::a)").unwrap();
    assert_eq!(
        e.eval(&expr, &Context::top(ROOT)).unwrap(),
        Value::Str("1".into())
    );
    // the resolver takes priority over the built-in core function
    let expr = parse("count(//a)").unwrap();
    assert_eq!(
        e.eval(&expr, &Context::top(ROOT)).unwrap(),
        Value::Str("shadow".into())
    );
    // namespaced extension resolves by (local, URI)
    let exsl = MapResolver(BTreeMap::from([(
        "exsl".to_string(),
        "urn:exsl".to_string(),
    )]));
    let e2 = Evaluator {
        tree: &t,
        prefixes: &exsl,
        vars: None,
        funcs: Some(&funcs),
        log: None,
    };
    let expr = parse("exsl:exslp()").unwrap();
    assert_eq!(
        e2.eval(&expr, &Context::top(ROOT)).unwrap(),
        Value::Str("1:1".into())
    );
    // Prefixed with an undefined prefix → the DEBUG line's
    // error (:13170-13177), not the name-test road's raise.
    let expr = parse("zz:exslp()").unwrap();
    assert_eq!(
        e2.eval(&expr, &Context::top(ROOT)),
        Err(EvalError::UndefinedRefPrefix(Box::new((
            "function",
            "exslp".into(),
            "zz".into(),
        ))))
    );
    // a prefixed core name the resolver does not know is unknown — the
    // built-ins are unprefixed-only registrations
    let expr = parse("exsl:count()").unwrap();
    assert_eq!(
        code(e2.eval(&expr, &Context::top(ROOT))),
        EvalError::UnknownFunction("count".into())
    );
    // unprefixed unknown with a resolver installed → unknown
    let expr = parse("nosuch()").unwrap();
    assert_eq!(
        code(e2.eval(&expr, &Context::top(ROOT))),
        EvalError::UnknownFunction("nosuch".into())
    );
}

#[test]
fn count_args_keep_traversal_order_other_functions_sort() {
    // libxml2's compile-time rule (xpath.c:10359-10366): only the
    // UNPREFIXED `count` compiles its arguments with sort=0, so its
    // node-set argument keeps the TRAVERSAL order (the preceding axis
    // yields reverse order here). Every other function compiles with
    // sort=1 and document-order-sorts the argument. The exemption is
    // unobservable through count's own result (order-independent) — this
    // pins the WORK: the long-article benchmark's slowest global is
    // `count(//node())`, and sorting its 33 449-node argument was ~115 ms
    // of its 118 ms while libxml2 skips the sort entirely.
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a1 = b.el(r, "a");
    b.txt(a1, "A");
    let a2 = b.el(r, "a");
    b.txt(a2, "B");
    b.el(r, "b");
    let t = &b.tree();
    let path = parse("//b/preceding-sibling::a").unwrap();
    let args = [path];
    let pfx = no_ns();
    let ev = Evaluator::new(t, &pfx);
    let mut state = State {
        top: None,
        test: false,
        node: t.root(),
        xslt_node: t.root(),
        proximity_position: 1,
        context_size: 1,
    };
    let names = |v: &Value| match v {
        Value::Nodes(ns) => ns
            .iter()
            .map(|n| t.string_value(*n))
            .collect::<Vec<String>>(),
        _ => vec!["?".to_string()],
    };
    // count's road (sort = false): traversal order — B before A.
    let unsorted = ev.eval_args(&args, &mut state, false).unwrap();
    assert_eq!(names(&unsorted[0]), ["B", "A"]);
    // any other function (sort = true): document order — A before B.
    let sorted = ev.eval_args(&args, &mut state, true).unwrap();
    assert_eq!(names(&sorted[0]), ["A", "B"]);
}

#[test]
fn a_position_test_keeps_what_the_whole_predicate_keeps() {
    let t = doc_tree();
    let all: usize = run_str(&t, "count((//node())[true()])", &no_ns())
        .parse()
        .unwrap();
    assert!(all > 5);
    for op in ["<", "<=", ">", ">="] {
        for number in ["0", "1", "2", "2.5", "4", "1000"] {
            for (a, b) in [("position()", number), (number, "position()")] {
                // The second form is no plain comparison, so it is evaluated for each node.
                let short = format!("count((//node())[{a} {op} {b}])");
                let whole = format!("count((//node())[({a}) {op} ({b} + 0)])");
                let answer = run_str(&t, &short, &no_ns());
                assert_eq!(answer, run_str(&t, &whole, &no_ns()), "{short}");
            }
        }
    }
}
