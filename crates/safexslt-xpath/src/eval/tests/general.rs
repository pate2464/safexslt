//! Tests: general.

use super::*;

#[test]
fn attribute_positional() {
    // oracle B2/B2b: `/r/@*[2]` and `//@*[2]` → 2nd attribute
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    b.attr(r, "a", "1");
    b.attr(r, "b", "2");
    b.attr(r, "c", "3");
    let t = b.tree();
    assert_eq!(run(&t, "/r/@*[2]", &no_ns()), ["@b[2]"]);
    assert_eq!(run(&t, "//@*[2]", &no_ns()), ["@b[2]"]);
}

#[test]
fn element_before_its_attribute() {
    // oracle B6: in document order an element precedes its attributes
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    b.attr(r, "a", "1");
    let t = b.tree();
    assert_eq!(run(&t, "//@* | /r", &no_ns()), ["r[]", "@a[1]"]);
}

#[test]
fn parent_dedup_across_contexts() {
    // oracle C12: //a/parent::node() over two a's → one r
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    b.el(r, "a");
    b.el(r, "a");
    let t = b.tree();
    assert_eq!(run(&t, "//a/parent::node()", &no_ns()), ["r[]"]);
}

#[test]
fn root_has_no_parent() {
    // oracle H1
    let mut b = B::new();
    b.el(ROOT, "r");
    let t = b.tree();
    assert_eq!(run(&t, "/parent::node()", &no_ns()), Vec::<String>::new());
}

// ---- positional predicates -------------------------------------------

#[test]
fn zero_and_fractional_positions_empty() {
    // oracle D1/D3: [0] and [1.5] select nothing. [0] is positional with a
    // max of 0 (no 1-based rank reaches it); [1.5] is not positional (it is
    // not an integer), so it is compared to the proximity position and never
    // matches. A negative position like [-1] parses as a unary-minus
    // expression, not a bare number, so it is not covered here.
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    for v in ["1", "2", "3"] {
        let a = b.el(r, "a");
        b.txt(a, v);
    }
    let t = b.tree();
    assert_eq!(run(&t, "/r/a[0]", &no_ns()), Vec::<String>::new());
    assert_eq!(run(&t, "/r/a[1.5]", &no_ns()), Vec::<String>::new());
}

#[test]
fn positional_is_per_context() {
    // oracle D4: //a/b[2] → the 2nd b under each a
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a1 = b.el(r, "a");
    let b1 = b.el(a1, "b");
    b.txt(b1, "1");
    let b2 = b.el(a1, "b");
    b.txt(b2, "2");
    let a2 = b.el(r, "a");
    let b3 = b.el(a2, "b");
    b.txt(b3, "3");
    let b4 = b.el(a2, "b");
    b.txt(b4, "4");
    let t = b.tree();
    assert_eq!(run(&t, "//a/b[2]", &no_ns()), ["b[2]", "b[4]"]);
}

#[test]
fn filter_positivity() {
    // checked against the real one: (//a)[2] → the 2nd a in document order
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a1 = b.el(r, "a");
    b.txt(a1, "1");
    let a2 = b.el(r, "a");
    b.txt(a2, "2");
    let t = b.tree();
    assert_eq!(run(&t, "(//a)[2]", &no_ns()), ["a[2]"]);
}

#[test]
fn child_of_text_is_empty() {
    // oracle H10
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    b.txt(r, "txt");
    let t = b.tree();
    assert_eq!(
        run(&t, "/r/text()/child::node()", &no_ns()),
        Vec::<String>::new()
    );
}

#[test]
fn self_of_attribute() {
    // oracle H11: an attribute's self::node() is itself
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    b.attr(r, "a", "1");
    let t = b.tree();
    assert_eq!(run(&t, "//@a/self::node()", &no_ns()), ["@a[1]"]);
}

#[test]
fn undefined_prefix_errors() {
    // oracle G6: a prefix not in the stylesheet → UndefinedPrefix
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a = b.el(r, "a");
    b.txt(a, "1");
    let t = b.tree();
    assert_eq!(
        run_err(&t, "//q:a", &no_ns()),
        EvalError::UndefinedPrefix("q".into())
    );
}

#[test]
fn xml_prefix_is_special_cased() {
    // oracle G7: the xml prefix needs no declaration
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let lang = b.attr(r, "lang", "en");
    b.bind(lang, NodeRef::primary(1)); // the predefined xml namespace node
    let t = b.tree();
    assert_eq!(run(&t, "//@xml:lang", &no_ns()), ["@lang[en]"]);
}

#[test]
fn grouped_expressions_evaluate_like_their_body() {
    // The parentheses are a COMPILER artefact, not a value operation: every
    // group must produce exactly what its body produces (the difftest corpus
    // is full of `(a) = 'x'`-style selects).
    let t = doc_tree();
    let no = no_ns();
    assert_eq!(run_str(&t, "(1+2)", &no), "3");
    assert_eq!(run_str(&t, "((1+2)*3)", &no), "9");
    assert_eq!(run_str(&t, "(-(1))", &no), "-1");
    assert_eq!(run_str(&t, "(count(//a))", &no), "2");
    // Every group produces exactly what its body produces, including when
    // the group is a FILTER target or a PATH basis.
    for (grouped, bare) in [
        ("(//a)", "//a"),
        ("((//a))", "//a"),
        ("(//a)[1]", "//a[1]"),
        ("((//a))[2]", "//a[2]"),
        ("(a|b)[1]", "a|b"),
        ("(a)//b", "a//b"),
        ("(a)/b", "a/b"),
        ("(//a)/b", "//a/b"),
        ("(-(1))", "-1"),
        ("(1)", "1"),
        ("('x')", "'x'"),
    ] {
        assert_eq!(
            run_str(&t, grouped, &no),
            run_str(&t, bare, &no),
            "{grouped} must evaluate like {bare}"
        );
    }
}

#[test]
fn arithmetic_basics() {
    // oracle A1-A5, A22-A25, A27, E12, E15 (true() written as (1 = 1))
    let t = doc_tree();
    assert_eq!(run_str(&t, "1 + 2", &no_ns()), "3");
    assert_eq!(run_str(&t, "3 - 5", &no_ns()), "-2");
    assert_eq!(run_str(&t, "2.5 * 4", &no_ns()), "10");
    assert_eq!(run_str(&t, "7 div 2", &no_ns()), "3.5");
    assert_eq!(run_str(&t, "7 mod 3", &no_ns()), "1");
    assert_eq!(run_str(&t, "1 + 2 * 3", &no_ns()), "7");
    assert_eq!(run_str(&t, "(1 + 2) * 3", &no_ns()), "9");
    assert_eq!(run_str(&t, "5.5 mod 2", &no_ns()), "1.5");
    assert_eq!(run_str(&t, "//a + '1'", &no_ns()), "2");
    assert_eq!(run_str(&t, "((1 + 2) * (4 - 1)) mod 5", &no_ns()), "4");
    assert_eq!(run_str(&t, "(1 = 1) + (1 = 1)", &no_ns()), "2");
}

#[test]
fn mod_sign_is_fmod() {
    // oracle A6-A8: C fmod — the remainder takes the dividend's sign
    let t = doc_tree();
    assert_eq!(run_str(&t, "-7 mod 3", &no_ns()), "-1");
    assert_eq!(run_str(&t, "7 mod -3", &no_ns()), "1");
    assert_eq!(run_str(&t, "-7 mod -3", &no_ns()), "-1");
}

#[test]
fn division_by_zero_and_overflow() {
    // oracle A9-A13, A24, A26, E13, E14
    let t = doc_tree();
    assert_eq!(run_str(&t, "1 div 0", &no_ns()), "Infinity");
    assert_eq!(run_str(&t, "-1 div 0", &no_ns()), "-Infinity");
    assert_eq!(run_str(&t, "0 div 0", &no_ns()), "NaN");
    assert_eq!(run_str(&t, "5 mod 0", &no_ns()), "NaN");
    assert_eq!(run_str(&t, "-5 mod 0", &no_ns()), "NaN");
    assert_eq!(run_str(&t, "1e308 * 10", &no_ns()), "Infinity");
    assert_eq!(run_str(&t, "0 - 'abc'", &no_ns()), "NaN");
    assert_eq!(run_str(&t, "5 mod (1 div 0)", &no_ns()), "5");
    assert_eq!(run_str(&t, "(1 div 0) mod 2", &no_ns()), "NaN");
}

#[test]
fn unary_minus_parity() {
    // oracle A14-A18: -0 formats as "0"; --5 is the number cast (5),
    // ---5 flips the sign; a string operand is cast first
    let t = doc_tree();
    assert_eq!(run_str(&t, "-0", &no_ns()), "0");
    assert_eq!(run_str(&t, "--5", &no_ns()), "5");
    assert_eq!(run_str(&t, "---5", &no_ns()), "-5");
    assert_eq!(run_str(&t, "-'5'", &no_ns()), "-5");
    assert_eq!(run_str(&t, "-'abc'", &no_ns()), "NaN");
}

#[test]
fn arithmetic_over_node_sets() {
    // oracle A19-A21, A28: the FIRST node in document order (the cast
    // sorts the set — A20 is the discriminator: traversal order would
    // give a="2" → 2), NaN for a non-numeric string-value, NaN empty set
    let t = doc_tree();
    assert_eq!(run_str(&t, "//a + 0", &no_ns()), "1");
    assert_eq!(run_str(&t, "//b/preceding-sibling::a + 0", &no_ns()), "1");
    assert_eq!(run_str(&t, "//zz + 0", &no_ns()), "NaN");
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a = b.el(r, "a");
    b.txt(a, "x");
    let t2 = b.tree();
    assert_eq!(run_str(&t2, "//a + 1", &no_ns()), "NaN");
}

#[test]
fn boolean_logic() {
    // oracle D1-D4, D7-D13
    let t = doc_tree();
    assert_eq!(run_str(&t, "(1 = 1) and (1 != 1)", &no_ns()), "false");
    assert_eq!(run_str(&t, "(1 = 1) and (1 = 1)", &no_ns()), "true");
    assert_eq!(run_str(&t, "(1 = 1) or (1 != 1)", &no_ns()), "true");
    assert_eq!(run_str(&t, "(1 != 1) or (1 != 1)", &no_ns()), "false");
    assert_eq!(run_str(&t, "'x' and 0", &no_ns()), "false");
    assert_eq!(run_str(&t, "1 or 0 div 0", &no_ns()), "true");
    assert_eq!(run_str(&t, "1 < 2 and 3 > 2", &no_ns()), "true");
    assert_eq!(
        run_str(&t, "(1 = 1) or ((1 != 1) and (1 != 1))", &no_ns()),
        "true"
    );
    // node-set operands cast by non-emptiness (D7-D9)
    assert_eq!(run_str(&t, "//a and (1 != 1)", &no_ns()), "false");
    assert_eq!(run_str(&t, "//zz and (1 = 1)", &no_ns()), "false");
    assert_eq!(run_str(&t, "//zz or (1 = 1)", &no_ns()), "true");
}

#[test]
fn short_circuit_skips_evaluation() {
    // oracle D5/D6: the unevaluated arm would raise InvalidType (a union
    // of non-node-sets), so the result proves it was never evaluated
    let t = doc_tree();
    assert_eq!(run_str(&t, "(1 != 1) and (1 | 2)", &no_ns()), "false");
    assert_eq!(run_str(&t, "(1 = 1) or (1 | 2)", &no_ns()), "true");
}

#[test]
fn filter_on_non_node_set_errors() {
    // This test was changed used to pin `(1 + 2)[1]` as a rejection. That was wrong — measures the
    // judge answering `3` for it. The `CHECK_TYPE0(XPATH_NODESET)` at :13335 is reached only when
    // NEITHER positional fast path fires, so what stays a rejection is exactly the shapes whose
    // compiled `ch1` is NOT a SORT (a bare literal, an unprefixed call) or whose predicate is not
    // `[1]` / `last()`.
    let t = doc_tree();
    for expr in [
        "(1)[1]",            // bare NUMBER  → ch1 is a VALUE, not a SORT
        "('x')[1]",          // bare LITERAL → same
        "('xy')[2]",         // SORT-less target, and [2] is not [1]
        "(1 + 2)[0]",        // SORT target, but the predicate is not 1.0
        "(1 + 2)['1']",      // predicate VALUE with a STRING type
        "count(//a)[1]",     // bare call → ch1 is XPATH_OP_FUNCTION
        "((1))[1]",          // the group's body is a bare VALUE
        "(1 + 2)[(last())]", // pred SORT-of-SORT → not the last() shape
        "(1 + 2)[1][1]",     // second predicate → EvalFilterFirst re-checks
        "(1 + 2)[1][2]",
        "(1 + 2)[1][1][1]",
    ] {
        assert_eq!(
            run_err(&t, expr, &no_ns()),
            EvalError::EngineInvalidType,
            "{expr}"
        );
    }
}

#[test]
fn filter_positional_fast_paths_skip_the_type_check() {
    // The `()[1]` (:13220) and `()[last()]` (:13265) fast paths break past the filter's CHECK_TYPE0
    // (:13335), so a SORT-wrapped target that is NOT a node-set is answered with its own value.
    // Oracle: every one of these is rc 0.
    let t = doc_tree();
    assert_eq!(run_str(&t, "(1 + 2)[1]", &no_ns()), "3");
    assert_eq!(run_str(&t, "(2 - 1)[1]", &no_ns()), "1");
    assert_eq!(run_str(&t, "(2 * 3)[1]", &no_ns()), "6");
    assert_eq!(run_str(&t, "(1 div 0)[1]", &no_ns()), "Infinity");
    assert_eq!(run_str(&t, "(-1)[1]", &no_ns()), "-1");
    assert_eq!(run_str(&t, "(count(//a))[1]", &no_ns()), "2");
    assert_eq!(run_str(&t, "(last())[1]", &no_ns()), "1");
    assert_eq!(run_str(&t, "(true())[1]", &no_ns()), "true");
    assert_eq!(run_str(&t, "((1 + 2))[1]", &no_ns()), "3");
    assert_eq!(run_str(&t, "(1 + 2)[(1)]", &no_ns()), "3");
    // [last()] on the same shapes (:13265)
    assert_eq!(run_str(&t, "(1 + 2)[last()]", &no_ns()), "3");
    assert_eq!(run_str(&t, "(count(//a))[last()]", &no_ns()), "2");
    // the nested route: EvalFirst(FILTER) → EvalFilterFirst (:12686/:12836),
    // whose own [last()] sub-check (:12849) is the way out of :12914
    assert_eq!(run_str(&t, "((1 + 2)[last()])[1]", &no_ns()), "3");
    // node-set targets are unchanged by the fast paths
    assert_eq!(run_str(&t, "(//a)[1]", &no_ns()), "1");
    assert_eq!(run_str(&t, "(//a)[last()]", &no_ns()), "2");
    assert_eq!(run_str(&t, "((//a)[last()])[1]", &no_ns()), "2");
}

#[test]
fn variable_resolution() {
    let t = doc_tree();
    let vars = VarTable(vec![
        (("x".into(), None), Value::Str("v".into())),
        (("y".into(), Some("urn:d".into())), Value::Number(2.0)),
    ]);
    let d = MapResolver(BTreeMap::from([("d".to_string(), "urn:d".to_string())]));
    let e = Evaluator {
        tree: &t,
        prefixes: &d,
        vars: Some(&vars),
        funcs: None,
        log: None,
    };
    // unprefixed reference resolves
    let expr = parse("$x").unwrap();
    assert_eq!(
        e.eval(&expr, &Context::top(ROOT)).unwrap(),
        Value::Str("v".into())
    );
    // prefixed reference resolves through the stylesheet namespace (:13117)
    let expr = parse("$d:y").unwrap();
    assert_eq!(
        e.eval(&expr, &Context::top(ROOT)).unwrap(),
        Value::Number(2.0)
    );
    // An unbound prefix on a VARIABLE reference is the DEBUG
    // line's error (:13117-13127), not the name-test road's raise.
    let expr = parse("$q:y").unwrap();
    assert_eq!(
        e.eval(&expr, &Context::top(ROOT)),
        Err(EvalError::UndefinedRefPrefix(Box::new((
            "variable",
            "y".into(),
            "q".into(),
        ))))
    );
    // no registered value → XPATH_UNDEF_VARIABLE_ERROR (:13113)
    let expr = parse("$z").unwrap();
    assert_eq!(
        e.eval(&expr, &Context::top(ROOT)),
        Err(EvalError::UndefinedVariable("z".into()))
    );
    // no resolver installed at all → same error (empty varHash)
    let e2 = Evaluator::new(&t, &d);
    let expr = parse("$x").unwrap();
    assert_eq!(
        e2.eval(&expr, &Context::top(ROOT)),
        Err(EvalError::UndefinedVariable("x".into()))
    );
}

/// libxml2 writes the unbound-reference line AT THE OP, before the
/// prefix lookup that fails (xpath.c:13119-13123 for `XPATH_OP_VARIABLE`,
/// :13172-13176 for `XPATH_OP_FUNCTION`, libxml2 2.11.9), so the resolver is
/// the sink and the hook fires BEFORE the raise. A resolver that does not
/// override [`PrefixResolver::unbound_reference`] stays SILENT — the default
/// is the XPointer context's shape, which registers no error handler.
#[test]
fn the_unbound_reference_hook_fires_before_the_raise() {
    use std::cell::RefCell;

    struct Sink(RefCell<Vec<(String, String, String)>>);

    impl PrefixResolver for Sink {
        fn lookup(&self, prefix: &str) -> Option<&str> {
            if prefix == "d" { Some("urn:d") } else { None }
        }
        fn unbound_reference(&self, kind: &str, name: &str, prefix: &str) {
            self.0
                .borrow_mut()
                .push((kind.to_string(), name.to_string(), prefix.to_string()));
        }
    }

    let t = doc_tree();
    let sink = Sink(RefCell::new(Vec::new()));
    let e = Evaluator {
        tree: &t,
        prefixes: &sink,
        vars: None,
        funcs: None,
        log: None,
    };
    // the VARIABLE road: kind "variable", the LOCAL part, the prefix (:13119)
    let expr = parse("$q:nope").unwrap();
    assert_eq!(
        e.eval(&expr, &Context::top(ROOT)),
        Err(EvalError::UndefinedRefPrefix(Box::new((
            "variable",
            "nope".into(),
            "q".into(),
        ))))
    );
    assert_eq!(
        sink.0.borrow().as_slice(),
        [("variable".to_string(), "nope".to_string(), "q".to_string())].as_slice(),
        "the hook ran before the raise, once"
    );
    // the FUNCTION road: kind "function" (:13172)
    let expr = parse("zz:nope()").unwrap();
    assert_eq!(
        e.eval(&expr, &Context::top(ROOT)),
        Err(EvalError::UndefinedRefPrefix(Box::new((
            "function",
            "nope".into(),
            "zz".into(),
        ))))
    );
    assert_eq!(sink.0.borrow().len(), 2, "the FUNCTION road logs too");
    assert_eq!(sink.0.borrow()[1].0, "function");
    // a BOUND prefix never fires it — the lookup succeeded
    let expr = parse("$d:nope").unwrap();
    assert_eq!(
        e.eval(&expr, &Context::top(ROOT)),
        Err(EvalError::UndefinedVariable("nope".into()))
    );
    assert_eq!(sink.0.borrow().len(), 2, "a bound prefix logs nothing");
    // the NAME-TEST road is a different line entirely (XP_ERROR0 at :12014,
    // `XPath error : Undefined namespace prefix`) — no reference hook.
    let expr = parse("q:a").unwrap();
    assert!(e.eval(&expr, &Context::top(ROOT)).is_err());
    assert_eq!(sink.0.borrow().len(), 2, "a name test does not fire it");
}

/// The default [`PrefixResolver::unbound_reference`] is a NO-OP,
/// so a resolver that does not override it (a match pattern's declarations,
/// the XPointer context's map) leaves the engine silent.
#[test]
fn the_default_unbound_reference_hook_is_silent() {
    let t = doc_tree();
    let d = MapResolver(BTreeMap::from([("d".to_string(), "urn:d".to_string())]));
    let e = Evaluator {
        tree: &t,
        prefixes: &d,
        vars: None,
        funcs: None,
        log: None,
    };
    let expr = parse("$q:nope").unwrap();
    assert_eq!(
        e.eval(&expr, &Context::top(ROOT)),
        Err(EvalError::UndefinedRefPrefix(Box::new((
            "variable",
            "nope".into(),
            "q".into(),
        ))))
    );
}

#[test]
fn rtf_value_rejects_where_node_set_is_required() {
    // Value::Rtf (XPATH_XSLT_TREE)
    // behaves like a node-set for casts / comparisons / count / id / name /
    // sum / predicates, but the NODESET-only operations — axis-step basis
    // (CHECK_TYPE0 :12005), filter (:13335), union (:13045) — reject it.
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a = b.el(r, "a");
    b.txt(a, "5");
    let t = b.tree();
    let vars = VarTable(vec![(("v".into(), None), Value::Rtf(vec![a]))]);
    let ev = Evaluator {
        tree: &t,
        prefixes: &no_ns(),
        vars: Some(&vars),
        funcs: None,
        log: None,
    };
    let eval = |expr: &str| ev.eval(&parse(expr).unwrap(), &Context::top(ROOT));
    // bare $v passes the RTF through (the entry sort skips it — the SORT
    // op :13348 takes XPATH_NODESET only; one node anyway)
    assert_eq!(eval("$v").unwrap(), Value::Rtf(vec![a]));
    // node-set semantics accepted
    assert_eq!(eval("count($v)").unwrap(), Value::Number(1.0));
    assert_eq!(eval("sum($v)").unwrap(), Value::Number(5.0));
    assert_eq!(eval("name($v)").unwrap(), Value::Str("a".into()));
    assert_eq!(eval("string($v)").unwrap(), Value::Str("5".into()));
    assert_eq!(eval("not($v)").unwrap(), Value::Bool(false));
    assert_eq!(eval("$v = 5").unwrap(), Value::Bool(true));
    // predicate operand: a non-empty RTF is true (:14007)
    assert_eq!(eval("//a[$v]").unwrap(), Value::Nodes(vec![a]));
    // NODESET-only operations reject
    assert_eq!(eval("$v//a"), Err(EvalError::EngineInvalidType));
    assert_eq!(eval("$v[1]"), Err(EvalError::EngineInvalidType));
    assert_eq!(code(eval("count($v|//a)")), EvalError::EngineInvalidType);
}

#[test]
fn tree_set_dispatches_by_doc() {
    let (primary, reg) = two_trees();
    let set = TreeSet::new(&primary, &reg);
    assert_eq!(set.doc_id(), PRIMARY_DOC);
    // node-argument methods dispatch: fragment nodes read the fragment.
    assert_eq!(set.string_value(NodeRef::new(7, 3)), "frag");
    assert_eq!(set.string_value(NodeRef::new(0, 3)), "primary");
    assert_eq!(set.kind(NodeRef::new(7, 2)), Kind::Element);
    assert_eq!(set.name(NodeRef::new(7, 2)), "f");
    assert_eq!(set.parent(NodeRef::new(7, 3)), Some(NodeRef::new(7, 2)));
    // no-argument methods delegate to the primary (recorded).
    assert_eq!(set.root(), NodeRef::new(0, 0));
    assert_eq!(set.xml_namespace(), NodeRef::new(0, 1));
}

#[test]
fn root_of_dispatches_like_libxml2_root_op() {
    let (primary, reg) = two_trees();
    let set = TreeSet::new(&primary, &reg);
    // libxml2 pushes `ctxt->context->doc` (xpath.c:8436): a fragment
    // context roots in the fragment, a primary context in the primary.
    assert_eq!(set.root_of(NodeRef::new(7, 0)), NodeRef::new(7, 0));
    assert_eq!(set.root_of(NodeRef::new(7, 3)), NodeRef::new(7, 0));
    assert_eq!(set.root_of(ROOT), NodeRef::new(0, 0));
}

#[test]
fn eval_from_fragment_context_walks_the_fragment() {
    let (primary, reg) = two_trees();
    let set = TreeSet::new(&primary, &reg);
    let pfx = no_ns();
    let e = Evaluator::new(&set, &pfx);
    // `/` + `descendant::f` from the fragment's document node: the ROOT op
    // dispatches (root_of) and every step reads the fragment tree.
    let expr = parse("//f").unwrap();
    assert_eq!(
        e.eval(&expr, &Context::top(NodeRef::new(7, 0))).unwrap(),
        Value::Nodes(vec![NodeRef::new(7, 2)])
    );
    // the string value of the found node resolves through the dispatch too
    let expr = parse("string(//f)").unwrap();
    assert_eq!(
        e.eval(&expr, &Context::top(NodeRef::new(7, 0))).unwrap(),
        Value::Str("frag".into())
    );
    // from the primary context the fragment is invisible (`//f` → empty)
    assert_eq!(
        e.eval(&parse("//f").unwrap(), &Context::top(ROOT)).unwrap(),
        Value::Nodes(vec![])
    );
}

#[test]
#[should_panic(expected = "unregistered doc 99")]
fn unknown_doc_is_a_caller_bug() {
    let (primary, reg) = two_trees();
    let set = TreeSet::new(&primary, &reg);
    // Invariant: every NodeRef doc must resolve; an unregistered id
    // panics rather than guessing (mirrors libxslt's valid doc pointer).
    // Closure-based dispatch: the panic comes from the registry.
    let _ = set.with(NodeRef::new(99, 0), |t| t.doc_id());
}
