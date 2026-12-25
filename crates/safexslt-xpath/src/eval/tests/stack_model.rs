//! Tests: stack model.

use super::*;

// ---- recursion guard --------------------------------------------------

#[test]
fn recursion_limit_is_enforced() {
    // Expression nesting deeper than MAX_RECURSION_DEPTH must error, not
    // loop. Built as nested unary negations directly (no parser recursion):
    // `body_entry` charges exactly one compiled-op level per `XPATH_OP_PLUS`
    // (:13007-13019), so N nestings reach N and the up-front check in
    // [`Evaluator::eval`] rejects them.
    //
    // The limit is 1000 (Windows) / 5000 (elsewhere), so the REAL
    // recursion is that deep and libtest's threads (2 MiB default) overflow
    // before the guard fires — the evaluation runs on a thread with a stack
    // sized for the limit instead.
    let work = || {
        let mut b = B::new();
        let r = b.el(ROOT, "r");
        let a = b.el(r, "a");
        b.txt(a, "1");
        let t = b.tree();
        let no = no_ns();
        let mut e = Expr::Number(1.0);
        for _ in 0..(MAX_RECURSION_DEPTH + 5) {
            e = Expr::Unary {
                expr: Box::new(e),
                negate: true,
            };
        }
        let ev = Evaluator::new(&t, &no);
        ev.eval(&e, &Context::top(t.root()))
    };
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(work)
        .expect("spawn the deep evaluation");
    assert_eq!(
        handle.join().expect("the deep evaluation must not panic"),
        Err(EvalError::RecursionLimit)
    );
}

#[test]
fn the_eval_road_reports_the_recursion_limit_to_the_sink() {
    // The C's depth check is `xmlXPathCompOpEval`'s OWN (2.11.9 :12944-12949) and raises through
    // `XP_ERROR0` → `xmlXPathErr` (:790-793), so the table line ("Recursion limit exceeded", :658)
    // is written AT THE RAISE — before the XSLT site's pair, and even when the site swallows the
    // NULL. MEASURED: a left-deep chain of 999 `1 + 1 + …` terms answers and 1000 fails, on ten
    // sites; `probe3.py` reports it once PER NODE on `xsl:sort`. The shape this was filed from
    // nested `concat(` PARENS, which libxml2's COMPILER charges 10 levels per (:9092-9098) — that
    // one dies at COMPILE time and never enters an op, which is why it looked silent.
    //
    // The up-front check means no deep Rust recursion happens here, so this
    // needs no big-stack thread (unlike `recursion_limit_is_enforced`).
    // A 1001-link AST is itself 1001 levels deep, so parsing it, evaluating
    // it and DROPPING it all recurse that far — the same reason
    // `recursion_limit_is_enforced` runs on a big-stack thread.
    let work = || {
        let mut b = B::new();
        let r = b.el(ROOT, "r");
        let a = b.el(r, "a");
        b.txt(a, "1");
        let t = b.tree();
        let no = no_ns();
        let chain = |n: usize| {
            let mut s = String::new();
            for i in 0..n {
                if i > 0 {
                    s.push_str(" + ");
                }
                s.push('1');
            }
            parse(&s).unwrap_or_else(|e| panic!("parse a {n}-term chain: {e:?}"))
        };
        let log = RecordingLog::default();
        let ev = Evaluator {
            tree: &t,
            prefixes: &no,
            vars: None,
            funcs: None,
            log: Some(&log),
        };
        // The chain sizes follow the PLATFORM limit (xpath.c:106-117: 1000 on
        // `_WIN32`, 5000 elsewhere): a chain of N `+` terms enters at depth N
        // (measured on Windows: 999 answers, 1000 trips), so MAX+1 trips the
        // guard and MAX-2 answers on BOTH platforms.
        // Over the limit: reported EXACTLY ONCE.
        let over = ev.eval(&chain(MAX_RECURSION_DEPTH + 1), &Context::top(t.root()));
        let seen = log.seen.borrow().clone();
        // Under it: NOTHING reported. This control is what stops
        // the report from spreading to every evaluation.
        log.seen.borrow_mut().clear();
        let under = ev.eval(&chain(MAX_RECURSION_DEPTH - 2), &Context::top(t.root()));
        let seen_under = log.seen.borrow().clone();
        // A road with NO sink stays silent (the XPointer context, and the
        // matcher's pattern road for now).
        let bare = Evaluator::new(&t, &no);
        let bare_over = bare.eval(&chain(MAX_RECURSION_DEPTH + 1), &Context::top(t.root()));
        (over, seen, under, seen_under, bare_over)
    };
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(work)
        .expect("spawn the deep evaluation");
    let (over, seen, under, seen_under, bare_over) =
        handle.join().expect("the deep evaluation must not panic");
    assert_eq!(over, Err(EvalError::RecursionLimit));
    assert_eq!(seen.as_slice(), [EvalError::RecursionLimit]);
    assert_eq!(
        under.unwrap(),
        Value::Number((MAX_RECURSION_DEPTH - 2) as f64)
    );
    assert!(seen_under.is_empty());
    assert_eq!(bare_over, Err(EvalError::RecursionLimit));
}

#[test]
fn the_stored_depth_still_guards_the_recursion_limit() {
    // The engine-start compile computes `compiled_op_depth(select)` ONCE and
    // stores it on the compiled instruction; the runtime hands that stored
    // value to `eval_with_depth` instead of walking the AST per eval. This pins
    // the WIRING: the stored depth is exactly what the guard needs — over the
    // limit it raises (and reports once), under it the answer is unchanged. The
    // model itself is pinned by `compiled_op_depth_matches_the_oracle_thresholds`;
    // the walk is a pure function of the AST, so the engine-start value equals
    // the per-eval one.
    let work = || {
        let mut b = B::new();
        let r = b.el(ROOT, "r");
        let a = b.el(r, "a");
        b.txt(a, "1");
        let t = b.tree();
        let no = no_ns();
        let chain = |n: usize| {
            let mut s = String::new();
            for i in 0..n {
                if i > 0 {
                    s.push_str(" + ");
                }
                s.push('1');
            }
            parse(&s).unwrap_or_else(|e| panic!("parse a {n}-term chain: {e:?}"))
        };
        let log = RecordingLog::default();
        let ev = Evaluator {
            tree: &t,
            prefixes: &no,
            vars: None,
            funcs: None,
            log: Some(&log),
        };
        let ctx = Context::top(t.root());
        // The chain sizes follow the PLATFORM limit (xpath.c:106-117: 1000 on
        // `_WIN32`, 5000 elsewhere): a chain of N `+` terms enters at depth N
        // (measured on Windows: 999 answers, 1000 trips), so MAX+1 trips the
        // guard and MAX-2 answers on BOTH platforms.
        let over = chain(MAX_RECURSION_DEPTH + 1);
        let over_res = ev.eval_with_depth(&over, compiled_op_depth(&over), &ctx);
        let seen = log.seen.borrow().clone();
        log.seen.borrow_mut().clear();
        let under = chain(MAX_RECURSION_DEPTH - 2);
        let under_res = ev.eval_with_depth(&under, compiled_op_depth(&under), &ctx);
        let seen_under = log.seen.borrow().clone();
        (over_res, seen, under_res, seen_under)
    };
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(work)
        .expect("spawn the deep evaluation");
    let (over_res, seen, under_res, seen_under) =
        handle.join().expect("the deep evaluation must not panic");
    assert_eq!(over_res, Err(EvalError::RecursionLimit));
    assert_eq!(seen.as_slice(), [EvalError::RecursionLimit]);
    assert_eq!(
        under_res.unwrap(),
        Value::Number((MAX_RECURSION_DEPTH - 2) as f64)
    );
    assert!(seen_under.is_empty());
}

#[test]
fn concat_argument_chain_trips_the_depth_limit() {
    // libxml2 CHAINS a call's arguments (`XPATH_OP_ARG` with ch1 = the previous argument, :8613),
    // so evaluating N arguments descends N levels of the depth counter (:10757-10761, :11014-11022)
    // and the top-level SORT op (:9117) adds one more — the oracle rejects a flat concat at exactly
    // `MAX_RECURSION_DEPTH - 2` arguments. Measured 998 on this Windows build (limit 1000): N=997
    // goes through, N=998 makes `xsltValueOf` report "XPath evaluation returned no result."
    // (transform.c:4565-4569), which is what `xalan/string/string141` hits.
    let mut b = B::new();
    b.el(ROOT, "r");
    let t = b.tree();
    let no = no_ns();
    let ev = Evaluator::new(&t, &no);
    let ctx = Context::top(t.root());
    let limit = MAX_RECURSION_DEPTH;

    let n_ok = limit - 3;
    let mut expected = String::new();
    for i in 1..=n_ok {
        expected.push_str(&format!("t{i}"));
    }
    assert_eq!(
        ev.eval(&concat_call(n_ok), &ctx),
        Ok(Value::Str(expected)),
        "{n_ok} arguments must still evaluate"
    );
    assert_eq!(
        ev.eval(&concat_call(limit - 2), &ctx),
        Err(EvalError::RecursionLimit),
        "{} arguments must trip the limit",
        limit - 2
    );
}

/// Pin [`compiled_op_depth`] against the oracle's measured thresholds.
///
/// `concat(arg x N)` enters arg's compiled form at `N + 2` plus whatever the
/// argument's own op graph adds, and [`compiled_op_depth`] IS that "whatever"
/// (arg's own compiled form, entered at 0). The oracle rejects at the first
/// `N` where the entry reaches `XPATH_MAX_RECURSION_DEPTH` = 1000, so
/// `compiled_op_depth(arg) == 1000 - 2 - first_failing_N`. The numbers are
/// absolute — the limit only decides WHERE they bite — so the same assertion
/// holds on every platform.
#[test]
fn compiled_op_depth_matches_the_oracle_thresholds() {
    // (argument, the oracle's first-failing N) — Windows build (limit 1000).
    const CASES: &[(&str, usize)] = &[
        ("'x'", 998),
        ("1", 998),
        ("$v", 997),
        // `.` compiles to the BASIS op alone (:10653 + :11265-11267 —
        // `xmlXPathCompStep` pushes nothing), i.e. SORT → NODE, one level
        // shallower than every path. `self::node()` writes the same step
        // explicitly and DOES push a COLLECT (:11380) → SORT → COLLECT → NODE.
        (".", 997),
        ("self::node()", 996),
        ("./a", 996),
        ("a/.", 996),
        (".//a", 996),
        ("a", 996),
        ("..", 996),
        ("@a", 996),
        ("text()", 996),
        ("node()", 996),
        ("self::a", 996),
        ("/a", 996),
        ("//a", 996),
        ("a[1]", 996),
        ("a[1][2]", 996),
        ("-1", 996),
        ("1+1", 996),
        ("a/b", 995),
        ("//a/b", 995),
        ("a//b", 995),
        ("a=b", 995),
        ("a and b", 995),
        ("a or b", 995),
        ("a|b", 995),
        ("a[position()=1]", 995),
        ("count(a)", 994),
        ("not(a)", 993),
        ("concat(a,a)", 992),
        // The `'(' Expr ')'` group's own `xmlXPathCompileExpr(ctxt, 1)` SORT (:10414-10417,
        // :10950-10957).
        ("(a)", 995),
        ("((a))", 994),
        ("(1)", 998),
        ("('x')", 998),
        ("($v)", 996),
        ("(a/b)", 994),
        ("(a)[1]", 994),
        ("(a|b)[1]", 993),
        ("(a)[position()=1]", 994),
        ("(count(a))", 993),
        ("(-(a))", 993),
    ];
    for (expr, first_fail) in CASES {
        let parsed = parse(expr).unwrap_or_else(|e| panic!("parse {expr:?}: {e:?}"));
        assert_eq!(
            compiled_op_depth(&parsed),
            1000 - 2 - first_fail,
            "compiled-op depth of {expr:?}"
        );
    }
}

/// The ORIGIN marker is what tells the transform's sink WHICH
/// road raised (`xmlXPathErr` vs a direct `ctxt->error = …`), so it has to
/// survive every wrapper on the way out. [`note_pushed`] puts the record
/// OUTSIDE the marker (`StackLeft(EngineInvalidArity)`), which is the shape
/// the sink peels; a raise that never passes through a call carries no
/// record at all.
#[test]
fn the_engine_marker_survives_the_pushed_record() {
    let t = doc_tree();
    let n = &no_ns();
    let ev = Evaluator::new(&t, n);
    let err = ev
        .eval(&parse("concat('a')").unwrap(), &Context::top(t.root()))
        .unwrap_err();
    assert!(
        matches!(err, EvalError::StackLeft(_)),
        "expected the pushed record, got {err:?}"
    );
    assert!(
        matches!(err.unwrap_stack_left(), EvalError::EngineInvalidArity),
        "expected the engine marker under the record, got {err:?}"
    );
    assert_eq!(err.pushed(), [Pushed::Scalar]);
    // The union operand's CHECK_TYPE0 (:13049) is not a call, so it carries
    // the marker and NO record.
    let union = ev
        .eval(&parse("1 | //a").unwrap(), &Context::top(t.root()))
        .unwrap_err();
    assert!(
        matches!(union, EvalError::EngineInvalidType),
        "expected a bare engine marker, got {union:?}"
    );
    assert!(union.pushed().is_empty());
}

/// The values libxml2 leaves PUSHED when a call fails, which is what `xmlXPtrEval`'s two TAIL lines
/// are computed from. Every row here is measured a01-a13 and b01-b04, `probe2.py` q01-q05 and
/// p01-p05, our probes f01-f16.
#[test]
fn a_failed_call_records_the_values_it_left_pushed() {
    let t = doc_tree();
    let n = &no_ns();
    // TOP-LEVEL: every argument is pushed, FIRST DEEPEST (:13140-13145).
    // `last(1,2)` → BOTH tail lines: the top is a number and both count.
    assert_eq!(
        run_pushed(&t, "last(1,2)", n),
        vec![Pushed::Scalar, Pushed::Scalar]
    );
    // `count(//a,//b)` → tail2 ONLY: the top is a node-set, so the `else`
    // branch's valuePop eats it before the drain counts (a05/a08/a13).
    assert_eq!(
        run_pushed(&t, "count(//a,//b)", n),
        vec![Pushed::Nodes, Pushed::Nodes]
    );
    // zero arguments → an EMPTY record → NEITHER line (a04/a07/a09).
    assert_eq!(run_pushed(&t, "not()", n), Vec::new());
    // `last(/)` → the document's own single-node set, which the drain SKIPS
    // (:1394-1396) → NEITHER (q03, f01/f02).
    assert_eq!(run_pushed(&t, "last(/)", n), vec![Pushed::Doc]);
    // an argument that SUCCEEDS contributes its own type (q01/q02).
    assert_eq!(run_pushed(&t, "last(count(//a))", n), vec![Pushed::Scalar]);
    // CHECK_TYPE raises BEFORE its valuePop (:8516-8519), so the argument is
    // still pushed (q04, t01-t03).
    assert_eq!(run_pushed(&t, "count(1)", n), vec![Pushed::Scalar]);
    // An unknown function is the same shape — :13181-13189 raises AFTER the
    // ARG steps ran (b02/b03/b04).
    assert_eq!(run_pushed(&t, "nosuchfn(//a)", n), vec![Pushed::Nodes]);

    // PREDICATE road, STEP: `error:` hands over an EMPTY node-set
    // (:12517-12531), so the top is ALWAYS a node-set and tail1 never fires
    // (p01-p05, f01-f03).
    assert_eq!(
        run_pushed(&t, "//a[last(1)]", n),
        vec![Pushed::Scalar, Pushed::Nodes]
    );
    assert_eq!(
        run_pushed(&t, "//a[last(/)]", n),
        vec![Pushed::Doc, Pushed::Nodes]
    );
    // PREDICATE road, FILTER: the TARGET is pushed back (:13341) — `(//a)` is
    // a TWO-node set here, so it counts (f12-f14).
    assert_eq!(
        run_pushed(&t, "(//a)[last(1)]", n),
        vec![Pushed::Scalar, Pushed::Nodes]
    );
    // A nested failing call contributes the INNER call's record: :13143-13144
    // breaks the FUNCTION step as soon as the error is set (f07-f10).
    assert_eq!(
        run_pushed(&t, "last(last(1,2))", n),
        vec![Pushed::Scalar, Pushed::Scalar]
    );
    // A predicate whose error is NOT a function-call raise keeps NO record —
    // libxml2's stack then holds only the pushed set, which answers nothing
    // (f04/f05: the judge prints the raise and NOTHING else).
    assert_eq!(run_pushed(&t, "//a[//u:p]", n), Vec::new());
}
