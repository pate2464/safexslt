//! Tests: axes.

use super::*;

// ---- attribute axis / order / proximity ------------------------------

#[test]
fn attribute_parse_order() {
    // oracle B1: `//@*` yields attributes in parse order
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    b.attr(r, "a", "1");
    b.attr(r, "b", "2");
    b.attr(r, "c", "3");
    let t = b.tree();
    assert_eq!(run(&t, "//@*", &no_ns()), ["@a[1]", "@b[2]", "@c[3]"]);
}

#[test]
fn attribute_axis_on_attribute_is_empty() {
    // oracle B8: an attribute has no attribute axis
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    b.attr(r, "a", "1");
    let t = b.tree();
    assert_eq!(run(&t, "//@a/@*", &no_ns()), Vec::<String>::new());
}

// ---- reverse axes / proximity position -------------------------------

#[test]
fn preceding_sibling_nearest_first() {
    // oracle C1-C4: reverse axis, [1] is the nearest preceding sibling.
    // The un-predicated result is re-sorted into document order by the
    // SORT op (C1 → a1, a2); the positional ones keep traversal order but
    // are single-node, so order is moot.
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a1 = b.el(r, "a");
    b.txt(a1, "1");
    let a2 = b.el(r, "a");
    b.txt(a2, "2");
    let bb = b.el(r, "b");
    b.txt(bb, "3");
    let t = b.tree();
    assert_eq!(
        run(&t, "/r/b/preceding-sibling::a", &no_ns()),
        ["a[1]", "a[2]"]
    );
    assert_eq!(run(&t, "/r/b/preceding-sibling::a[1]", &no_ns()), ["a[2]"]);
    assert_eq!(run(&t, "/r/b/preceding-sibling::a[2]", &no_ns()), ["a[1]"]);
    assert_eq!(
        run(&t, "/r/b/preceding-sibling::a[3]", &no_ns()),
        Vec::<String>::new()
    );
}

#[test]
fn ancestor_nearest_first() {
    // oracle C7/C8/C8b: ancestor::*[1] is the parent, [2] the grandparent.
    // `*` matches element nodes only, so the document node is never hit and
    // [3] is empty (C8b).
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let s = b.el(r, "s");
    b.el(s, "c");
    let t = b.tree();
    assert_eq!(run(&t, "/r/s/c/ancestor::*[1]", &no_ns()), ["s[]"]);
    assert_eq!(run(&t, "/r/s/c/ancestor::*[2]", &no_ns()), ["r[]"]);
    assert_eq!(
        run(&t, "/r/s/c/ancestor::*[3]", &no_ns()),
        Vec::<String>::new()
    );
}

#[test]
fn following_and_preceding_from_root_empty() {
    // oracle C14/C15: the document node has no following/preceding
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    b.el(r, "a");
    b.el(r, "b");
    let t = b.tree();
    assert_eq!(
        run(&t, "/following::node()", &no_ns()),
        Vec::<String>::new()
    );
    assert_eq!(
        run(&t, "/preceding::node()", &no_ns()),
        Vec::<String>::new()
    );
}

#[test]
fn compound_node_and_positional_predicate() {
    // oracle D5/D6: //a[b][2] → 2nd a having a b child
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a1 = b.el(r, "a");
    b.txt(a1, "1");
    b.el(a1, "b");
    let a2 = b.el(r, "a");
    b.txt(a2, "2");
    b.el(a2, "b");
    let a3 = b.el(r, "a");
    b.txt(a3, "3");
    let t = b.tree();
    assert_eq!(run(&t, "//a[b][2]", &no_ns()), ["a[2]"]);
    assert_eq!(run(&t, "//a[b][1]", &no_ns()), ["a[1]"]);
}

#[test]
fn simple_node_predicate_conjunction() {
    // oracle D6b: //a[b] → a's that have a b child
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a1 = b.el(r, "a");
    b.txt(a1, "1");
    b.el(a1, "b");
    let a2 = b.el(r, "a");
    b.txt(a2, "2");
    let a3 = b.el(r, "a");
    b.txt(a3, "3");
    b.el(a3, "b");
    let t = b.tree();
    assert_eq!(run(&t, "//a[b]", &no_ns()), ["a[1]", "a[3]"]);
}

// ---- namespace axis ---------------------------------------------------

#[test]
fn namespace_axis_order_xml_first_then_reversed_decls() {
    // oracle E12: [xml, e, d] — xml always first, declarations reversed
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a = b.el(r, "a");
    b.txt(a, "1");
    b.nsd(a, "d", "urn:d");
    b.nsd(a, "e", "urn:e");
    let t = b.tree();
    assert_eq!(
        run(&t, "//a/namespace::*", &no_ns()),
        ["ns[xml]", "ns[e]", "ns[d]"]
    );
}

#[test]
fn namespace_axis_inherited_declarations() {
    // oracle E1: declarations on an ancestor are in scope
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    b.nsd(r, "d", "urn:d");
    let a = b.el(r, "a");
    b.txt(a, "1");
    let t = b.tree();
    assert_eq!(run(&t, "//a/namespace::*", &no_ns()), ["ns[xml]", "ns[d]"]);
}

#[test]
fn namespace_union_keeps_duplicates_per_collecting_element() {
    // libxml2 dedups namespace entries by (next, prefix) —
    // duplicates of the same declaration under DIFFERENT collecting
    // elements are kept (oracle E4/E5: two axes over two contexts → 4
    // entries). Our handles differ by owner, so the merge keeps both.
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    b.nsd(r, "d", "urn:d");
    b.el(r, "a");
    b.el(r, "c");
    let t = b.tree();
    assert_eq!(
        run(&t, "//a/namespace::d | //c/namespace::d", &no_ns()),
        ["ns[d]", "ns[d]"]
    );
}

// ---- node tests -------------------------------------------------------

#[test]
fn node_test_types() {
    // oracle H2/H7: self::node(), descendant-or-self::node()
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a = b.el(r, "a");
    b.txt(a, "1");
    let t = b.tree();
    assert_eq!(run(&t, "//a/self::node()", &no_ns()), ["a[1]"]);
    assert_eq!(
        run(&t, "/r/descendant-or-self::node()", &no_ns()),
        ["r[1]", "a[1]", "#text[1]"]
    );
}

#[test]
fn root_axis() {
    // oracle H3: `/` selects the document node
    let mut b = B::new();
    b.el(ROOT, "r");
    let t = b.tree();
    assert_eq!(run(&t, "/", &no_ns()), ["root"]);
}

// ---- union ------------------------------------------------------------

#[test]
fn union_type_error() {
    // oracle H9: a union operand that is not a node-set → error
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a = b.el(r, "a");
    b.txt(a, "1");
    let t = b.tree();
    assert_eq!(
        run_err(&t, "1 | //a", &no_ns()),
        EvalError::EngineInvalidType
    );
}

#[test]
fn union_of_steps_sorted() {
    // oracle H6: union of two steps is sorted into document order
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a1 = b.el(r, "a");
    let b1 = b.el(a1, "b");
    b.txt(b1, "1");
    let b2 = b.el(a1, "b");
    b.txt(b2, "2");
    let t = b.tree();
    assert_eq!(run(&t, "//a/b[1] | //a/b[2]", &no_ns()), ["b[1]", "b[2]"]);
}

#[test]
fn a_grouped_argument_charges_the_nested_sort_level() {
    // `'(' Expr ')'` is compiled through its own `xmlXPathCompileExpr(ctxt, 1)` (:10414-10417),
    // which pushes a nested `XPATH_OP_SORT` (:10950-10957) — one more compiled-op level than the
    // bare `a`. `concat((a) x N)` therefore trips one argument EARLIER than `concat(a x N)`: N + 5
    // = MAX at N = 995 (our probes measured the oracle at 995, and 996 before this fix).
    let t = path_tree();
    let no = no_ns();
    let ev = Evaluator::new(&t, &no);
    let ctx = Context::top(t.root());
    let limit = MAX_RECURSION_DEPTH;

    // 994 grouped arguments: deepest entry 994 + 5 = 999 < 1000.
    assert!(
        ev.eval(&paren_concat_call(limit - 6), &ctx).is_ok(),
        "{} grouped arguments must still evaluate",
        limit - 6
    );
    // 995 grouped arguments: deepest entry 995 + 5 = 1000 → reject.
    assert_eq!(
        ev.eval(&paren_concat_call(limit - 5), &ctx),
        Err(EvalError::RecursionLimit),
        "{} grouped arguments must trip the limit",
        limit - 5
    );
}

#[test]
fn dot_selects_the_context_node_like_the_explicit_step() {
    // Dropping the `.` step must not change the VALUE. libxml2
    // compiles `.` to the basis op alone, and that op IS the context node, so
    // every position of `.` behaves exactly like the explicit step it stands
    // for — only the compiled-op COUNT differs.
    let t = doc_tree();
    let no = no_ns();
    assert_eq!(run_str(&t, ".", &no), "123");
    assert_eq!(run_str(&t, ".", &no), run_str(&t, "self::node()", &no));
    for (dot, explicit) in [
        ("./a", "self::node()/child::a"),
        ("./a[1]", "self::node()/child::a[1]"),
        ("a/.", "child::a"),
        ("a/./b", "child::a/child::b"),
        (".//a", "//a"),
        (".//a/b", "//a/b"),
        ("/.", "/"),
    ] {
        assert_eq!(
            run_str(&t, dot, &no),
            run_str(&t, explicit, &no),
            "{dot} must evaluate like {explicit}"
        );
    }
}

#[test]
fn operators_in_predicates() {
    // checked against the real one: ([-1] is a unary expression → never equals
    // the proximity position → empty)
    let t = doc_tree();
    assert_eq!(run(&t, "//a[1 < 2]", &no_ns()), ["a[1]", "a[2]"]);
    assert_eq!(run(&t, "//a[-1]", &no_ns()), Vec::<String>::new());
    assert_eq!(run(&t, "//a[2 mod 2 = 0]", &no_ns()), ["a[1]", "a[2]"]);
    assert_eq!(run(&t, "//a[. = '2']", &no_ns()), ["a[2]"]);
}

#[test]
fn fn_concat_and_string_predicates() {
    // oracle G1-G21
    let t = doc_tree();
    let n = &no_ns();
    assert_eq!(run_str(&t, "concat('a','b')", n), "ab");
    assert_eq!(run_str(&t, "concat('a','b','c')", n), "abc");
    assert_eq!(run_str(&t, "starts-with('foobar','foo')", n), "true");
    assert_eq!(run_str(&t, "starts-with('foobar','bar')", n), "false");
    assert_eq!(run_str(&t, "starts-with('foo','')", n), "true");
    assert_eq!(run_str(&t, "contains('foobar','oob')", n), "true");
    assert_eq!(run_str(&t, "contains('foo','')", n), "true");
    assert_eq!(run_str(&t, "substring-before('1999/04/01','/')", n), "1999");
    assert_eq!(run_str(&t, "substring-after('1999/04/01','/')", n), "04/01");
    assert_eq!(run_str(&t, "substring-before('abc','z')", n), "");
    assert_eq!(run_str(&t, "substring-after('abc','z')", n), "");
    assert_eq!(run_str(&t, "substring-before('abc','')", n), "");
    assert_eq!(run_str(&t, "substring-after('abc','')", n), "abc");
    assert_eq!(run_str(&t, "string(42)", n), "42");
    assert_eq!(run_str(&t, "string(true())", n), "true");
    // concat is variadic with a minimum of 2 (G3/G4)
    assert_eq!(run_err(&t, "concat()", n), EvalError::EngineInvalidArity);
    assert_eq!(run_err(&t, "concat('a')", n), EvalError::EngineInvalidArity);
    // string(node-set), string(empty set), string() no arg (G17-G19)
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a = b.el(r, "a");
    b.txt(a, "val");
    let t = b.tree();
    assert_eq!(run_str(&t, "string(//a)", &no_ns()), "val");
    assert_eq!(run_str(&t, "string(//zz)", &no_ns()), "");
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    b.txt(r, "ctx");
    let t = b.tree();
    assert_eq!(run_str(&t, "string()", &no_ns()), "ctx");
}

#[test]
fn fn_node_set_arguments_are_sorted() {
    // oracle N1-N3, U1-U3, S6, D4, G5 — function arguments are compiled
    // with sort=1, so a node-set argument is in document order
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a1 = b.el(r, "a");
    b.txt(a1, "A");
    let a2 = b.el(r, "a");
    b.txt(a2, "B");
    b.el(r, "b");
    let t = b.tree();
    let n = &no_ns();
    // the preceding axis yields reverse order; the arg is sorted
    assert_eq!(
        run_str(&t, "concat(//b/preceding-sibling::a, '|')", n),
        "A|"
    );
    assert_eq!(run_str(&t, "string(//b/preceding-sibling::a)", n), "A");
    assert_eq!(run_str(&t, "count(//b/preceding-sibling::a)", n), "2");
    // number()/sum() over a reverse-axis node-set
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let x1 = b.el(r, "x");
    b.txt(x1, "11");
    let x2 = b.el(r, "x");
    b.txt(x2, "22");
    b.el(r, "y");
    let t = b.tree();
    assert_eq!(run_str(&t, "number(//y/preceding-sibling::x)", n), "11");
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let x1 = b.el(r, "x");
    b.txt(x1, "1");
    let x2 = b.el(r, "x");
    b.txt(x2, "2");
    b.el(r, "y");
    let t = b.tree();
    assert_eq!(run_str(&t, "sum(//y/preceding-sibling::x)", n), "3");
    assert_eq!(
        run_str(&t, "boolean(//y/preceding-sibling::zz)", n),
        "false"
    );
    // substring over a node-set argument (S6)
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a = b.el(r, "a");
    b.txt(a, "xyz");
    let t = b.tree();
    assert_eq!(run_str(&t, "substring(//a,2)", &no_ns()), "yz");
}

#[test]
fn predicate_rebinds_only_the_xpath_context_node() {
    // libxslt hands a registered function TWO context nodes. A
    // predicate filter (`xmlXPathNodeSetFilter`, xpath.c:9571-9686) rebinds
    // ONLY `xpctxt->node` per candidate and restores it afterwards, so
    // `xslt_node` is the same for the whole evaluation.
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a1 = b.el(r, "a");
    b.txt(a1, "x");
    let a2 = b.el(r, "a");
    b.txt(a2, "y");
    let bb = b.el(r, "b");
    b.txt(bb, "z");
    let t = b.tree();
    let funcs = FnTable(vec![
        ("xnode".into(), None, Box::new(XsltNodeStrFn)),
        ("cnode".into(), None, Box::new(CtxNodeStrFn)),
    ]);
    let no = no_ns();
    let e = Evaluator {
        tree: &t,
        prefixes: &no,
        vars: None,
        funcs: Some(&funcs),
        log: None,
    };
    let ev = |expr: &str, ctx: Context| -> String {
        let parsed = parse(expr).unwrap_or_else(|err| panic!("parse {expr:?}: {err:?}"));
        match e.eval(&parsed, &ctx).unwrap() {
            Value::Str(s) => s,
            Value::Number(n) => n.to_string(),
            other => panic!("{expr:?} → {other:?}"),
        }
    };
    let top = Context::top(r);
    // No predicate: the two nodes are equal — libxslt installs
    // `xpctxt->node = tctxt->node` before every evaluation.
    assert_eq!(ev("string(xnode())", top), "xyz");
    assert_eq!(ev("string(cnode())", top), "xyz");
    // Inside a predicate `node` is the CANDIDATE ...
    assert_eq!(ev("count(//a[cnode()='y'])", top), "1");
    // ... while `xslt_node` stays the XSLT context node: `current()`
    // answers "xyz" here, never the candidate.
    assert_eq!(ev("count(//a[xnode()='xyz'])", top), "2");
    assert_eq!(ev("count(//a[xnode()='y'])", top), "0");
    // A NESTED predicate must not move `xslt_node`, and the inner filter's
    // candidate must not leak into the outer predicate's context.
    assert_eq!(ev("count(//a[cnode()='y'][//b[cnode()='z']])", top), "1");
    assert_eq!(ev("count(//a[cnode()='y'][xnode()='xyz'])", top), "1");
    assert_eq!(ev("count(//a[cnode()='y'][xnode()='y'])", top), "0");
    // The node a CALLER supplies becomes the `xslt_node` for the whole
    // evaluation — the for-each / sort / variable / match-pattern seam
    // (transform.c:5550, xsltutils.c:1078, pattern.c:911).
    let at_a1 = Context {
        node: a1,
        proximity_position: 1,
        context_size: 2,
    };
    // `xnode()` is TRUE FOR EVERY CANDIDATE here: it answers the caller's
    // node (a1), not the candidate — the whole point.
    assert_eq!(ev("count(//a[xnode()='x'])", at_a1), "2");
    assert_eq!(ev("count(//a[xnode()='y'])", at_a1), "0");
    // A match-pattern predicate passes the CANDIDATE as both nodes
    // (pattern.c:911 sets `ctxt->node = node` before
    // `xsltEvalXPathPredicate`), so `current()` there IS the candidate.
    assert_eq!(ev("count(//a[xnode()='x'][cnode()='x'])", at_a1), "1");
}

#[test]
fn cross_doc_equality_order_and_dedup() {
    let (primary, reg) = two_trees();
    let set = TreeSet::new(&primary, &reg);
    let pfx = no_ns();
    let e = Evaluator::new(&set, &pfx);
    // struct equality includes the doc: same index, different docs are
    // DIFFERENT nodes (libxml2 pointer identity) — merge keeps both.
    let mut out = vec![NodeRef::new(0, 2)];
    e.merge(&mut out, &[NodeRef::new(7, 2)], true);
    assert_eq!(out, vec![NodeRef::new(0, 2), NodeRef::new(7, 2)]);
    // xmlXPathCmpNodes: distinct documents → -2 (2.11.9 xpath.c:3368)
    assert_eq!(e.cmp_nodes(NodeRef::new(0, 2), NodeRef::new(7, 2)), -2);
    assert_eq!(e.cmp_nodes(NodeRef::new(7, 2), NodeRef::new(0, 2)), -2);
    // the shell sort swaps only on -1, so a -2 pair never moves: the
    // cross-doc order stays as given (undefined but stable, as libxml2).
    let mut s = vec![NodeRef::new(7, 2), NodeRef::new(0, 2)];
    e.sort(&mut s);
    assert_eq!(s, vec![NodeRef::new(7, 2), NodeRef::new(0, 2)]);
}

#[test]
fn cmp_nodes_orders_same_document_pairs() {
    // The pairs that settle the climb's early exits and the "who's first"
    // step (2.11.9 xpath.c:3307-3417), which now reads child positions
    // instead of copying the child list:
    //   r
    //   |- a1 (attr x="1")
    //   |  `- x1
    //   `- a2
    //      `- x2
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a1 = b.el(r, "a1");
    let ax = b.attr(a1, "x", "1");
    let x1 = b.el(a1, "x1");
    let a2 = b.el(r, "a2");
    let x2 = b.el(a2, "x2");
    let ns = b.nsd(a1, "p", "http://p");
    let ay = b.attr(a1, "y", "2");
    let t = b.tree();
    let pfx = no_ns();
    let e = Evaluator::new(&t, &pfx);
    // the same node compares 0
    assert_eq!(e.cmp_nodes(a1, a1), 0);
    // children keep parse order; cousins settle at the NCA's child list
    assert_eq!(e.cmp_nodes(a1, a2), 1);
    assert_eq!(e.cmp_nodes(a2, a1), -1);
    assert_eq!(e.cmp_nodes(x1, x2), 1);
    assert_eq!(e.cmp_nodes(x2, x1), -1);
    // an ancestor precedes its descendants (the climb's early exit)
    assert_eq!(e.cmp_nodes(r, a1), 1);
    assert_eq!(e.cmp_nodes(a1, x1), 1);
    assert_eq!(e.cmp_nodes(x1, a1), -1);
    // an element precedes its attributes; attributes keep parse order
    assert_eq!(e.cmp_nodes(a1, ax), 1);
    assert_eq!(e.cmp_nodes(ax, a1), -1);
    assert_eq!(e.cmp_nodes(ax, ay), 1);
    assert_eq!(e.cmp_nodes(ay, ax), -1);
    // a namespace node on either side always compares 1 — the shell sort
    // never moves it, so namespace entries keep traversal order
    assert_eq!(e.cmp_nodes(ns, a1), 1);
    assert_eq!(e.cmp_nodes(a1, ns), 1);
}

#[test]
fn cmp_nodes_sibling_pairs_settle_on_child_positions() {
    // The sibling shortcut (libxml2's prev/next check, xpath.c:3328-3331,
    // generalized to ANY pair under the same parent): such pairs skip both
    // climbs and settle on child positions — including non-adjacent siblings
    // and mixed kinds, where libxml2's own adjacent-only check would fall
    // through to the climbs and end at the same child-order comparison.
    //   ROOT
    //   |- r
    //   |  |- t1 (text)
    //   |  |- a1 (attr x="1")
    //   |  |  `- x1
    //   |  `- a2
    //   |     `- x2
    //   `- r2
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let t1 = b.txt(r, "t1");
    let a1 = b.el(r, "a1");
    let ax = b.attr(a1, "x", "1");
    let x1 = b.el(a1, "x1");
    let a2 = b.el(r, "a2");
    let x2 = b.el(a2, "x2");
    let r2 = b.el(ROOT, "r2");
    let t = b.tree();
    let pfx = no_ns();
    let e = Evaluator::new(&t, &pfx);
    // adjacent siblings, mixed kinds
    assert_eq!(e.cmp_nodes(t1, a1), 1);
    assert_eq!(e.cmp_nodes(a1, t1), -1);
    assert_eq!(e.cmp_nodes(a1, a2), 1);
    assert_eq!(e.cmp_nodes(a2, a1), -1);
    // NON-adjacent siblings — libxml2's prev/next check misses these and
    // climbs; the shortcut must still answer child order
    assert_eq!(e.cmp_nodes(t1, a2), 1);
    assert_eq!(e.cmp_nodes(a2, t1), -1);
    // children of the document node
    assert_eq!(e.cmp_nodes(r, r2), 1);
    assert_eq!(e.cmp_nodes(r2, r), -1);
    // an attribute compares as its element: the mapped pair (a1, a2) is
    // siblings too, so the shortcut settles it as well
    assert_eq!(e.cmp_nodes(ax, a2), 1);
    assert_eq!(e.cmp_nodes(a2, ax), -1);
    // a cousin pair (different parents) misses the shortcut and climbs —
    // the answers are the ones the climbs gave before
    assert_eq!(e.cmp_nodes(x1, x2), 1);
    assert_eq!(e.cmp_nodes(x2, x1), -1);
}

#[test]
fn cmp_nodes_docord_shortcut_settles_element_pairs() {
    // libxml2's docord shortcut (xpath.c:3336-3349): two elements of the SAME
    // document, each stamped with its preorder number, settle without any
    // climb. The tree is built TOP-DOWN, so its arena indices ARE the preorder
    // numbers — the stamp safexslt's Document carries while every build road
    // appends in preorder.
    //   ROOT
    //   `- r
    //      |- a1 (attr x="1")
    //      |  `- x1
    //      |- a2
    //      |  `- x2
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a1 = b.el(r, "a1");
    let x1 = b.el(a1, "x1");
    let a2 = b.el(r, "a2");
    let x2 = b.el(a2, "x2");
    let ax = b.attr(a1, "x", "1");
    b.stamped();
    let t = b.tree();
    let pfx = no_ns();
    let e = Evaluator::new(&t, &pfx);
    // cousins settle on the arena indices — no climb, no child lists
    assert_eq!(e.cmp_nodes(a1, a2), 1);
    assert_eq!(e.cmp_nodes(a2, a1), -1);
    assert_eq!(e.cmp_nodes(x1, x2), 1);
    // an ancestor precedes its descendants (preorder: the ancestor is first)
    assert_eq!(e.cmp_nodes(r, a1), 1);
    assert_eq!(e.cmp_nodes(a1, x1), 1);
    assert_eq!(e.cmp_nodes(x1, a1), -1);
    // a descendant's subtree precedes a following cousin
    assert_eq!(e.cmp_nodes(x1, a2), 1);
    assert_eq!(e.cmp_nodes(a2, x1), -1);
    // an attribute compares as its element: the mapped pair settles too
    assert_eq!(e.cmp_nodes(ax, a2), 1);
    assert_eq!(e.cmp_nodes(a2, ax), -1);
    // the same node still compares 0
    assert_eq!(e.cmp_nodes(a1, a1), 0);
}

#[test]
fn cmp_nodes_docord_off_ignores_the_arena_layout() {
    // An UNSTAMPED tree answers None from `docord`: the arena indices — which
    // the builder may have laid out OUT of document order — are never compared,
    // and the climbs decide. Built out of order: a1 and a2 are siblings, but
    // x1 (a1's child) is minted AFTER a2, so the arena says a2 < x1 while
    // document order says x1 < a2 — the stamp must not fire here.
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a1 = b.el(r, "a1");
    let a2 = b.el(r, "a2");
    let x1 = b.el(a1, "x1");
    // NOT stamped — the builder default
    let t = b.tree();
    let pfx = no_ns();
    let e = Evaluator::new(&t, &pfx);
    // document order: x1 (under a1) precedes a2 — the climbs answer 1 even
    // though the arena indices (a2=4 < x1=5) would say -1
    assert_eq!(e.cmp_nodes(x1, a2), 1);
    assert_eq!(e.cmp_nodes(a2, x1), -1);
    // the sibling pair still settles on child positions
    assert_eq!(e.cmp_nodes(a1, a2), 1);
}

#[test]
fn docord_dispatches_through_the_tree_set() {
    // Both trees stamped: the node's OWN document answers — the primary node
    // from the primary tree, the fragment's from the registry's tree.
    let mut pb = B::new();
    let pr = pb.el(ROOT, "r");
    let p2 = pb.el(pr, "p2");
    pb.stamped();
    let mut fb = B::with_doc(7);
    let f1 = fb.el(NodeRef::new(7, 0), "f1");
    let f2 = fb.el(NodeRef::new(7, 0), "f2");
    fb.stamped();
    let primary = pb.tree();
    let reg = Reg {
        trees: vec![fb.tree()],
    };
    let set = TreeSet::new(&primary, &reg);
    let pfx = no_ns();
    let e = Evaluator::new(&set, &pfx);
    // same-document pairs settle on each tree's own indices
    assert_eq!(e.cmp_nodes(pr, p2), 1);
    assert_eq!(e.cmp_nodes(p2, pr), -1);
    assert_eq!(e.cmp_nodes(f1, f2), 1);
    assert_eq!(e.cmp_nodes(f2, f1), -1);
    // cross-document pairs answer -2 BEFORE the stamp is consulted
    assert_eq!(e.cmp_nodes(pr, f1), -2);
    assert_eq!(e.cmp_nodes(f1, pr), -2);
}

#[test]
fn child_index_answers_positions_through_both_roads() {
    // The default road: FakeTree has no override, so the trait default
    // answers from `children()`.
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let c1 = b.el(r, "c1");
    let c2 = b.el(r, "c2");
    let ax = b.attr(r, "x", "1");
    let t = b.tree();
    assert_eq!(t.child_index(r, c1), Some(0));
    assert_eq!(t.child_index(r, c2), Some(1));
    // attributes live in the property list, not the children
    assert_eq!(t.child_index(r, ax), None);
    // TreeSet forwarding: the PRIMARY node answers from the primary tree,
    // the fragment's from the registry's tree (two_trees: doc 0 and doc 7,
    // node 2 = the element, node 3 = its text child).
    let (primary, reg) = two_trees();
    let set = TreeSet::new(&primary, &reg);
    assert_eq!(
        set.child_index(NodeRef::new(0, 2), NodeRef::new(0, 3)),
        Some(0)
    );
    assert_eq!(
        set.child_index(NodeRef::new(7, 2), NodeRef::new(7, 3)),
        Some(0)
    );
    // a non-child answers None, and the dispatch follows the PARENT
    assert_eq!(
        set.child_index(NodeRef::new(7, 0), NodeRef::new(0, 3)),
        None
    );
}

#[test]
fn positional_and_name_accessors_answer_on_both_roads() {
    // The default road: FakeTree has no override, so the trait defaults
    // answer from `children()` / `name()` — the same values the axis walks
    // used to copy out per step.
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let c1 = b.el(r, "c1");
    let c2 = b.el(r, "c2");
    let t = b.txt(r, "t");
    let ax = b.attr(r, "x", "1");
    let tree = b.tree();
    assert_eq!(tree.first_child(r), Some(c1));
    assert_eq!(tree.last_child(r), Some(t));
    assert_eq!(tree.first_child(c2), None);
    assert_eq!(tree.last_child(c2), None);
    // attributes live in the property list, not the children
    assert_ne!(tree.first_child(r), Some(ax));
    assert!(tree.name_eq(c1, "c1"));
    assert!(!tree.name_eq(c1, "c2"));
    assert!(tree.name_eq(ax, "x"));
    // TreeSet forwarding: the PRIMARY node answers from the primary tree,
    // the fragment's from the registry's tree (two_trees: doc 0 and doc 7,
    // node 2 = the element, node 3 = its text child).
    let (primary, reg) = two_trees();
    let set = TreeSet::new(&primary, &reg);
    assert_eq!(
        set.first_child(NodeRef::new(0, 0)),
        Some(NodeRef::new(0, 2))
    );
    assert_eq!(set.last_child(NodeRef::new(0, 0)), Some(NodeRef::new(0, 2)));
    assert_eq!(
        set.first_child(NodeRef::new(7, 2)),
        Some(NodeRef::new(7, 3))
    );
    assert_eq!(set.last_child(NodeRef::new(7, 2)), Some(NodeRef::new(7, 3)));
    assert!(set.name_eq(NodeRef::new(7, 2), "f"));
    assert!(!set.name_eq(NodeRef::new(0, 2), "f"));
}

#[test]
fn external_in_a_predicate_is_false() {
    // :13962-13972 / :14022-14024 — XPATH_USERS falls to `default: STRANGE`
    // (a no-op outside a debug build) and the function returns 0.
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    b.el(r, "a");
    let t = b.tree();
    let pfx = no_ns();
    let e = Evaluator::new(&t, &pfx);
    let ext = Value::External(Box::new(parse(".").unwrap()));
    assert!(!e.evaluate_predicate_result(&ext, 1));
}

// ---- cmp_nodes_ext: the node-set sort comparator ----------------------

#[test]
fn cmp_nodes_ext_helper_orders_comments_off_document_order() {
    // `<r><a><b><!--x--><d/></b><!--c--></a></r>` — `<!--c-->`'s helper is its
    // previous-sibling element `b` (precedence 3), and `b` PRECEDES `<d/>`, so
    // the sort places the comment BEFORE `<d/>`: not document order. This is
    // the divergence the fuzz sweep found — the real xsltproc emits
    // `<!--x--><!--c--><d/>` for `//ancestor-or-self::node()`.
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a = b.el(r, "a");
    let elem = b.el(a, "b");
    let cmt1 = b.add(Kind::Comment, "", Some("x"), Some(elem));
    let d = b.el(elem, "d");
    let cmt2 = b.add(Kind::Comment, "", Some("c"), Some(a));
    b.stamped();
    let t = b.tree();
    let pfx = no_ns();
    let e = Evaluator::new(&t, &pfx);
    // document order says `<d/>` first; the ext comparator flips it
    assert_eq!(e.cmp_nodes(cmt2, d), -1);
    assert_eq!(e.cmp_nodes_ext(cmt2, d), 1);
    assert_eq!(e.cmp_nodes_ext(d, cmt2), -1);
    // and the sort produces the judge's order
    let mut s = vec![d, cmt2];
    e.sort(&mut s);
    assert_eq!(s, vec![cmt2, d]);
    // `<!--x-->` takes helper `b` at precedence 2 (first child of `b`) vs
    // `<!--c-->` at precedence 3: the lower precedence number wins
    assert_eq!(e.cmp_nodes_ext(cmt1, cmt2), 1);
    assert_eq!(e.cmp_nodes_ext(cmt2, cmt1), -1);
}

#[test]
fn cmp_nodes_ext_same_helper_walks_backwards() {
    // `<r><a><b/><!--c1--><!--c2--></a></r>`: both comments take `b` as
    // helper at precedence 3, so the backwards walk (xpath.c:411-418)
    // settles them — `c1` is found before any element, `c2` is not.
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a = b.el(r, "a");
    let elem = b.el(a, "b");
    let c1 = b.add(Kind::Comment, "", Some("1"), Some(a));
    let c2 = b.add(Kind::Comment, "", Some("2"), Some(a));
    b.stamped();
    let t = b.tree();
    let pfx = no_ns();
    let e = Evaluator::new(&t, &pfx);
    assert_eq!(e.cmp_nodes_ext(c1, c2), 1);
    assert_eq!(e.cmp_nodes_ext(c2, c1), -1);
    // an element interrupts the run: comparing `elem` itself (prec 0) with
    // `c1` falls through to the document-order climb
    assert_eq!(e.cmp_nodes_ext(elem, c1), 1);
}

#[test]
fn cmp_nodes_ext_containment_climbs_to_the_containing_helper() {
    // `<r><a><b2><x>t</x></b2><!--c--></a></r>`: `t`'s helper is parent `x`
    // (prec 2), `<!--c-->`'s helper is previous sibling `b2` (prec 3) —
    // `b2` CONTAINS `x`, so node1's ancestors are climbed for node2's
    // helper (xpath.c:430-452) and the answer is the containment, not the
    // plain document-order fall-through.
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a = b.el(r, "a");
    let b2 = b.el(a, "b2");
    let x = b.el(b2, "x");
    let t = b.txt(x, "t");
    let c = b.add(Kind::Comment, "", Some("c"), Some(a));
    // a namespace node always compares 1 (the sort never moves it)
    let ns = b.nsd(r, "p", "http://p");
    b.stamped();
    let tree = b.tree();
    let pfx = no_ns();
    let e = Evaluator::new(&tree, &pfx);
    assert_eq!(e.cmp_nodes_ext(t, c), 1);
    assert_eq!(e.cmp_nodes_ext(c, t), -1);
    assert_eq!(e.cmp_nodes_ext(ns, t), 1);
    assert_eq!(e.cmp_nodes_ext(t, ns), 1);
    // the same node compares 0
    assert_eq!(e.cmp_nodes_ext(t, t), 0);
}

#[test]
fn cmp_nodes_ext_attributes_precede_text_of_the_same_owner() {
    // attribute: helper is the owner at precedence 1; a first-child text
    // takes its parent at precedence 2 — same helper, lower number wins.
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let ax = b.attr(r, "x", "1");
    let t = b.txt(r, "t");
    b.stamped();
    let tree = b.tree();
    let pfx = no_ns();
    let e = Evaluator::new(&tree, &pfx);
    assert_eq!(e.cmp_nodes_ext(ax, t), 1);
    assert_eq!(e.cmp_nodes_ext(t, ax), -1);
}

#[test]
fn cmp_nodes_ext_without_stamps_falls_back_to_document_order() {
    // The helper only anchors when it carries a document-order stamp; an
    // unstamped tree keeps the misc node itself (precedence 0) and answers
    // plain document order — the same as `cmp_nodes`.
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let elem = b.el(r, "b");
    let d = b.el(elem, "d");
    let cmt = b.add(Kind::Comment, "", Some("c"), Some(r));
    let t = b.tree();
    let pfx = no_ns();
    let e = Evaluator::new(&t, &pfx);
    // `cmt` follows `<d/>` in document order and stays there
    assert_eq!(e.cmp_nodes_ext(cmt, d), -1);
    assert_eq!(e.cmp_nodes_ext(d, cmt), 1);
}

#[test]
fn cmp_nodes_ext_cross_document_pairs_still_answer_minus_two() {
    // Elements skip the helper transform entirely, so a cross-document pair
    // reaches `cmp_nodes` and keeps the -2 the sort's no-swap rule relies on.
    let (primary, reg) = two_trees();
    let set = TreeSet::new(&primary, &reg);
    let pfx = no_ns();
    let e = Evaluator::new(&set, &pfx);
    assert_eq!(e.cmp_nodes_ext(NodeRef::new(0, 2), NodeRef::new(7, 2)), -2);
    assert_eq!(e.cmp_nodes_ext(NodeRef::new(7, 2), NodeRef::new(0, 2)), -2);
}

#[test]
fn cmp_nodes_ext_axes111_shape_helper_ancestor_inverts_pairs() {
    // The axes111 shape: a text node whose helper element is an ANCESTOR of
    // the node it is compared against lands BEFORE that node through the
    // stamp fast path (xpath.c:462-474) — consistently inverted from document
    // order, and together with the document-order answers it forms a cycle.
    // The comparator is therefore not a total order and the sort ALGORITHM is
    // observable (xalan axes111).
    let mut b = B::new();
    let far = b.el(ROOT, "far-north");
    b.txt(far, "\n  ");
    let north = b.el(far, "north");
    b.txt(north, "\n  ");
    let near = b.el(north, "near-north");
    b.txt(near, "\n    ");
    let center = b.el(near, "center");
    b.attr(center, "a1", "1");
    b.attr(center, "a2", "2");
    b.attr(center, "a3", "3");
    let t1 = b.txt(near, "t1");
    let ne = b.el(near, "near-east");
    let t2 = b.txt(near, "t2");
    let east = b.el(near, "east");
    b.txt(near, "t3");
    let fe = b.el(near, "far-east");
    b.txt(near, "t4");
    let t5 = b.txt(north, "t5");
    let t6 = b.txt(far, "t6");
    b.el(far, "nne1");
    b.txt(far, "t7");
    b.el(far, "nne2");
    b.txt(far, "t8");
    b.stamped();
    let tree = b.tree();
    let pfx = no_ns();
    let e = Evaluator::new(&tree, &pfx);

    // T5's helper is near-north and T6's is north — both ANCESTORS of
    // near-east/east/far-east, so the stamp comparison puts the texts BEFORE
    // all three elements, in both directions.
    assert_eq!(e.cmp_nodes_ext(t5, ne), 1);
    assert_eq!(e.cmp_nodes_ext(ne, t5), -1);
    assert_eq!(e.cmp_nodes_ext(t5, east), 1);
    assert_eq!(e.cmp_nodes_ext(east, t5), -1);
    assert_eq!(e.cmp_nodes_ext(t5, fe), 1);
    assert_eq!(e.cmp_nodes_ext(fe, t5), -1);
    assert_eq!(e.cmp_nodes_ext(t6, ne), 1);
    assert_eq!(e.cmp_nodes_ext(ne, t6), -1);
    assert_eq!(e.cmp_nodes_ext(t6, east), 1);
    assert_eq!(e.cmp_nodes_ext(east, t6), -1);
    assert_eq!(e.cmp_nodes_ext(t6, fe), 1);
    assert_eq!(e.cmp_nodes_ext(fe, t6), -1);
    // The cycle: T5 < near-east (inverted), near-east < T2 and T2 < T5
    // (document order) — T5 < near-east < T2 < T5.
    assert_eq!(e.cmp_nodes_ext(ne, t2), 1);
    assert_eq!(e.cmp_nodes_ext(t2, t5), 1);
    // A text whose helper precedes the other node in document order keeps
    // document order through the same stamp fast path (center < near-east).
    assert_eq!(e.cmp_nodes_ext(t1, ne), 1);
    assert_eq!(e.cmp_nodes_ext(ne, t1), -1);

    // End-to-end: the engine's sort (timsort, xpath.c:3464) puts the 13-node
    // following set in the order the real xsltproc prints for axes111.
    let got = run(&tree, "//center/@*/following::node()", &pfx);
    assert_eq!(
        got,
        vec![
            "#text[t1]",
            "near-east[]",
            "#text[t2]",
            "east[]",
            "#text[t3]",
            "far-east[]",
            "#text[t4]",
            "#text[t5]",
            "#text[t6]",
            "nne1[]",
            "#text[t7]",
            "nne2[]",
            "#text[t8]",
        ]
    );
}

#[test]
fn node_set_order_node_test_over_text_and_pi_tree() {
    // The fuzz-case shape: `//node()` over a tree mixing text and PI nodes with
    // elements. The folded collect (descendant::node() from the root) feeds the
    // sort a preorder set; every adjacent pair compares ascending under the ext
    // comparator, so the sort leaves it — document order, as the real xsltproc
    // prints. Without the compiler fold the successor collect saw one context
    // per preorder node and the sort scrambled the set (c5 landed after its own
    // children), which the old total-order comparator had hidden.
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let bb = b.el(r, "b");
    let a = b.el(bb, "a");
    b.txt(a, "t");
    let c5 = b.el(a, "c");
    let c6 = b.el(c5, "c");
    b.txt(c6, "eet");
    b.add(Kind::Pi, "pi", Some("d"), Some(c5));
    b.el(a, "c");
    b.txt(a, "\n");
    b.txt(bb, "\n");
    let c12 = b.el(r, "c");
    b.add(Kind::Pi, "pi", Some("d"), Some(c12));
    let a14 = b.el(r, "a");
    b.txt(a14, " 7 \n");
    b.stamped();
    let tree = b.tree();
    let pfx = no_ns();
    let got = run(&tree, "//node()", &pfx);
    assert_eq!(
        got,
        vec![
            "r[teetd\n\nd 7 \n]",
            "b[teetd\n\n]",
            "a[teetd\n]",
            "#text[t]",
            "c[eetd]",
            "c[eet]",
            "#text[eet]",
            "pi[pi]",
            "c[]",
            "#text[\n]",
            "#text[\n]",
            "c[d]",
            "pi[pi]",
            "a[ 7 \n]",
            "#text[ 7 \n]",
        ]
    );
}
