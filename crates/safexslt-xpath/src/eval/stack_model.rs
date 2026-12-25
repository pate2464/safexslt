//! How deep libxml2's compiled form of an expression would be, and what it leaves on its value stack: both decide when it reports an error (xpath.c).

use super::*;

/// `CHECK_ARITY(0)` (xpathInternals.h:279-282) for the four core functions that
/// take NO argument: `xmlXPathLastFunction`, `xmlXPathPositionFunction`,
/// `xmlXPathTrueFunction`, `xmlXPathFalseFunction`. A call that carries an
/// argument raises `XPATH_INVALID_ARITY`, which makes `xmlXPathEvalExpression`
/// return NULL — libxslt's `xsltValueOf` then reports "XPath evaluation returned
/// no result." and stops the transform (transform.c:4565-4569). The
/// oracle rejects `true(doc)` / `false(doc)` (xalan/booleanerr07-08),
/// `last(*,2)` (positionerr01), `position(b)` (positionerr02) and `last(a)`
/// (positionerr05).
///
/// The ARGUMENTS are evaluated BEFORE this check, the order libxml2 uses
/// (xpath-2.11.9.c:13140-13145 evaluates the argument step first, then checks the parameter count
/// and looks the function up, :13146-13186), so when an argument is itself broken the ARGUMENT's
/// raise is what surfaces and this one stays out. An earlier comment claimed here that "the
/// observable behaviour is the same" — that was WRONG, and the two orders do differ on stderr: f06
/// `//a[nosuchfn(//u:p)]`, f09 `nosuchfn(last(1,2))`, f10 `last(nosuchfn(//a))` ( (not ported), now
/// closed). The argument COUNT is all this needs, so it takes a `usize`:
/// [`Evaluator::eval_function_dispatch`] has already run the values.
pub(super) fn zero_arity(n: usize) -> Result<(), EvalError> {
    if n == 0 {
        Ok(())
    } else {
        Err(EvalError::EngineInvalidArity)
    }
}

/// The class [`Pushed`] gives one pushed value, against libxml2's
/// two tests: tail1 asks whether the top is a NODESET (:1372-1376) and the drain
/// loop skips a NODESET whose single node IS the context's document
/// (:1394-1396). An [`Value::Rtf`] is `XPATH_XSLT_TREE`, which is NOT
/// `XPATH_NODESET`, so the drain counts it whatever it holds (:1397-1398).
pub(super) fn pushed_class(value: &Value, doc: NodeRef) -> Pushed {
    match value {
        Value::Nodes(nodes) => nodes_class(nodes, doc),
        _ => Pushed::Scalar,
    }
}

/// The class of a node-set OBJECT already split out from its
/// value: an empty set counts (`nodeNr != 1`, :1394), and so does any set that
/// is not the document's own single node.
pub(super) fn nodes_class(nodes: &[NodeRef], doc: NodeRef) -> Pushed {
    if nodes.len() == 1 && nodes[0] == doc {
        Pushed::Doc
    } else {
        Pushed::Nodes
    }
}

// ---------------------------------------------------------------------------
// The compiled-op DEPTH model.
//
// CITATIONS: every bare `:NNNN` below is `xpath.c` — the libxml2 2.11.9 release the difftest ORACLE
// is built from, not `third_party/libxml2/xpath.c`, which is a different release with different
// line numbers. The thresholds pinned here were measured against that oracle.
// ---------------------------------------------------------------------------

/// libxml2 evaluates a compiled select by walking its op graph one op at a time, and
/// `xmlXPathCompOpEval` checks and bumps `ctxt->context->depth` on EVERY op it enters
/// (`xpath.c:12944-12949`; 2.16 `xpath.c:10757-10761`), raising `XPATH_RECURSION_LIMIT_EXCEEDED`
/// when an op is entered with `depth >= XPATH_MAX_RECURSION_DEPTH` (:112-117 — 1000 on `_WIN32`,
/// the build the oracle runs).
///
/// That deepest entry is a property of the COMPILED EXPRESSION alone, not of the evaluation, so it
/// is computed from the AST up front instead of being threaded through the evaluator. an earlier
/// version charged one level per chained argument plus the SORT op (:10950) but NOT the argument
/// body's own ops, which left the ±1 residual on path arguments (not ported) (our probes measured
/// the oracle's exact threshold for 27 shapes; the model below reproduces all of them, see
/// `compiled_op_depth_matches_the_oracle_thresholds`).
///
/// The model follows the compiler's op graph and the two rewrites that change
/// its shape:
///
/// * `xmlXPathCompileExpr` (:10925) wraps a NON-literal body in its own
///   `XPATH_OP_SORT` (:10950-10957, skipped only when the body compiled to a
///   bare `XPATH_OP_VALUE`); `count()`'s arguments are compiled with `sort = 0`
///   (:10360-10364) and get none. It is called at exactly four sites — the top
///   level (:14214), a function-call argument (:10372), `'(' Expr ')'` (:10417)
///   and a predicate (:10996-10998) — so a binary operator's operands are NOT
///   wrapped and carry no SORT.
/// * `xmlXPathOptimizeExpression` (:14110) runs over the whole graph after
///   compiling (:14238) and folds a bare `descendant-or-self::node()` step into
///   its successor (:14121-14163), removing one `XPATH_OP_COLLECT` — that is why
///   `//a` costs the same as `a`, not one more.
///
/// Two evaluation shortcuts change the count and are modelled too:
///
/// * a step's predicates are NOT entered through `xmlXPathCompOpEval`:
///   `xmlXPathNodeCollectAndTest` hands the chain to `xmlXPathCompOpEvalPredicate`
///   (:11850), which bumps depth once per INNER predicate recursion
///   (:11867-11869) and filters through `xmlXPathNodeSetFilter` →
///   `xmlXPathCompOpEvalToBoolean` (:13535), which never bumps and SKIPS a
///   `XPATH_OP_SORT` (:13553-13561) and a bare value (:13548).
/// * a positional `[n]` last predicate is pulled out of the chain (:12137-12160):
///   with no inner predicate nothing at all is evaluated (:12152-12156).
///
/// Known approximation, unobservable except at the ~1000-argument limit:
/// XPointer `range-to` is not modelled. (The `()[1]` / `()[last()]` fast paths at
/// :13220-13296 DO change the op count, but not the depth — they `break` out of
/// the FILTER op rather than entering a deeper one, so [`compiled_op_depth`]
/// needs no change; they are modelled for their TYPE-CHECK effect, in
/// [`filter_bypasses_type_check`].) `.` pushes no op in libxml2 (`xmlXPathCompStep` :11265-11267)
/// and no `Step` here.
///
/// The deepest `depth` value any compiled op of `expr` is entered with, its own
/// compiled form (top level, `sort = 1` as `xmlXPathCtxtCompile` asks, :14214)
/// starting at 0. The limit fires when this reaches [`MAX_RECURSION_DEPTH`].
///
/// PUBLIC because the engine-start compile of every `select` computes it ONCE
/// and stores it on the compiled instruction (libxslt's compiled form carries
/// the depth implicitly — the op graph is fixed at compile — so our precomputed
/// field is that shape): the per-eval AST walk is then gone, and the runtime
/// hands the stored value to [`crate::eval::Evaluator::eval_with_depth`]. The
/// walk is a pure function of the AST, so a depth computed at engine start is
/// exactly the one `eval` would compute per call.
pub fn compiled_op_depth(expr: &Expr) -> usize {
    deepest(|walk| walk.whole(expr, true, 0))
}

/// Did `expr` compile to a BARE `XPATH_OP_VALUE`? A Literal is
/// `xmlXPathNodeSetAddString` + `PUSH_EXPR(VALUE)` (:10870-10890) and a Number
/// `xmlXPathStringEvalNumber` + `PUSH_VALUE` (:10895-10920); a parenthesized
/// group's own compiled form is whatever its inner group compiled to
/// (:10414-10417), so `((1))` stays bare too. Everything else (a variable is
/// `XPATH_OP_VARIABLE`, :10285-10300; a path, a call, an operator) is not.
pub(super) fn compiled_to_bare_value(expr: &Expr) -> bool {
    match expr {
        Expr::Literal(_) | Expr::Number(_) => true,
        Expr::Grouped(inner) => compiled_to_bare_value(inner),
        _ => false,
    }
}

/// Does `xmlXPathCompileExpr` wrap `expr` in a SORT op (:10950-10957)? Only a
/// body that did NOT compile to a bare `XPATH_OP_VALUE`, and only with `sort = 1`
/// (`count()`'s arguments pass 0, :10360-10364).
pub(super) fn wrapped_in_sort(expr: &Expr, sort: bool) -> bool {
    sort && !compiled_to_bare_value(expr)
}

/// Does a FILTER's `ch1` point at a `XPATH_OP_SORT`?
///
/// `xmlXPathCompFilterExpr` (:10450) takes its target from
/// `xmlXPathCompPrimaryExpr` (:10411), which leaves a SORT behind ONLY for a
/// group: `'(' Expr ')'` runs `xmlXPathCompileExpr(ctxt, 1)` (:10417), and that
/// pushes a SORT around a body that is not a bare `XPATH_OP_VALUE`
/// (:10950-10957). A bare Number/Literal is already a VALUE, a Variable is
/// `XPATH_OP_VARIABLE` (:10280) and a call is `XPATH_OP_FUNCTION` (:10330) — no
/// wrapper, so none of them is a SORT and none reaches a fast path.
pub(super) fn filter_ch1_is_sort(target: &Expr) -> bool {
    matches!(target, Expr::Grouped(inner) if !compiled_to_bare_value(inner))
}

/// Is the predicate a `XPATH_OP_VALUE` holding the NUMBER 1.0 — the `()[1]`
/// test at :13240-13241? A Literal compiles to a VALUE too, but with a STRING
/// type, so it fails the type half. A group adds no op of its own when its body
/// is already a bare VALUE (:10950), so `[(1)]` counts.
pub(super) fn pred_is_number_one(expr: &Expr) -> bool {
    match expr {
        Expr::Number(n) => *n == 1.0,
        Expr::Grouped(inner) => pred_is_number_one(inner),
        _ => false,
    }
}

/// Is the predicate a `XPATH_OP_SORT` whose child is a bare, unprefixed,
/// arity-0 `XPATH_OP_FUNCTION` named "last" — the `()[last()]` test at
/// :13265-13276? Only a bare call produces that shape: `xmlXPathCompileExpr`
/// wraps the call in ONE sort (:10957), and a group around it would wrap a
/// second one, whose child is then a SORT, not the function.
pub(super) fn pred_is_bare_last(expr: &Expr) -> bool {
    match expr {
        Expr::Function { name, args } => {
            args.is_empty() && name.prefix.is_none() && name.local == "last"
        }
        _ => false,
    }
}

/// Would `xmlXPathCompOpEvalFirst` (:12570) over the SORT's child reach a
/// `CHECK_TYPE0(XPATH_NODESET)`? Every case but `XPATH_OP_FILTER` (:12686, under
/// `XP_OPTIMIZED_FILTER_FIRST`) falls through to `xmlXPathCompOpEval` (:12691)
/// and never type-checks; the FILTER case lands in `xmlXPathCompOpEvalFilterFirst`
/// (:12836), whose own `()[last()]` sub-check (:12849-12882) is the only way out
/// of its `CHECK_TYPE0` (:12914).
pub(super) fn eval_first_checks_type(body: &Expr) -> bool {
    match body {
        Expr::Grouped(inner) => eval_first_checks_type(inner),
        Expr::Filter { target, predicates } => {
            !(filter_ch1_is_sort(target)
                && matches!(predicates.as_slice(), [p] if pred_is_bare_last(p)))
        }
        _ => false,
    }
}

/// The `xmlXPathCompOpEvalLast` twin (:12711). It has NO `XPATH_OP_FILTER` case,
/// so a FILTER child falls to `default` (:12825) and is evaluated the CHECKED
/// way — i.e. it bypasses only if that inner filter's own fast paths fire.
pub(super) fn eval_last_checks_type(body: &Expr) -> bool {
    match body {
        Expr::Grouped(inner) => eval_last_checks_type(inner),
        Expr::Filter { target, predicates } => !filter_bypasses_type_check(target, predicates),
        _ => false,
    }
}

/// Does the FILTER op take one of its two positional fast paths, which
/// `break` BEFORE the `CHECK_TYPE0(XPATH_NODESET)` at :13335?
///
/// * `()[1]` (:13220) needs `ch1` a SORT (or a FILTER under
///   `XP_OPTIMIZED_FILTER_FIRST`, defined at :90) and `ch2` a VALUE 1.0, then
///   runs `xmlXPathCompOpEvalFirst` (:13244) and trims the node-set to its first
///   node (:13253-13258) — a non-node-set is left alone and ANSWERED.
/// * `()[last()]` (:13265) needs `ch1` a SORT and `ch2` the sort of a bare
///   `last()`, then `xmlXPathCompOpEvalLast` (:13279).
///
/// Only the FIRST predicate can reach them: after one predicate the op is a FILTER, whose
/// `EvalFirst` route lands in `EvalFilterFirst` and type-checks again unless its own sub-check
/// fires (see [`eval_first_checks_type`]). Measured: `(1 + 2)[1]` → 3, `(count(//a))[1]` → 3,
/// `(last())[1]` → 1, `((1 + 2)[last()])[1]` → 3, while `(1)[1]`, `count(//a)[1]`, `(1 + 2)[0]`,
/// `(1 + 2)[(last())]`, `((1 + 2)[1])[1]` and `(1 + 2)[1][1]` all still raise InvalidType.
pub(super) fn filter_bypasses_type_check(target: &Expr, predicates: &[Expr]) -> bool {
    let body = match target {
        Expr::Grouped(inner) if !compiled_to_bare_value(inner) => inner.as_ref(),
        _ => return false,
    };
    match predicates {
        [first] if pred_is_number_one(first) => !eval_first_checks_type(body),
        [first] if pred_is_bare_last(first) => !eval_last_checks_type(body),
        _ => false,
    }
}

/// A bare `descendant-or-self::node()` step with no predicate — the one
/// `xmlXPathOptimizeExpression` folds into its successor (:14127-14132).
pub(super) fn bare_descendant_or_self(step: &Step) -> bool {
    step.axis == Axis::DescendantOrSelf
        && step.test == NodeTest::Type(NodeType::Node)
        && step.predicates.is_empty()
}

/// Is step `i` folded away into step `i + 1`? Both COLLECTs must have no
/// predicate (:14123/:14130) and the successor's axis must be one the rewrite
/// knows (:14139-14162: child/descendant → descendant, self/descendant-or-self →
/// descendant-or-self; any other axis leaves the pair alone).
pub(super) fn step_folded_into_next(path: &Path, i: usize) -> bool {
    match path.steps.get(i + 1) {
        None => false,
        Some(next) => {
            bare_descendant_or_self(&path.steps[i])
                && next.predicates.is_empty()
                && matches!(
                    next.axis,
                    Axis::Child | Axis::Descendant | Axis::SelfAxis | Axis::DescendantOrSelf
                )
        }
    }
}

/// Walks the ops of a compiled expression and tells `seen` at which depth each one is entered. An op that is no
/// expression of its own (the start of a path) comes as None.
struct Walk<'w, 'e> {
    seen: &'w mut dyn FnMut(Option<&'e Expr>, usize),
}

impl<'e> Walk<'_, 'e> {
    /// `expr` with the SORT op that `sort` asks for, entered at `d`.
    fn whole(&mut self, expr: &'e Expr, sort: bool, d: usize) {
        match expr {
            // The XPATH_STREAMING road compiles NO ops at all (xpath.c:14091-14101), so it costs no depth.
            Expr::StreamWalk { .. } => (self.seen)(Some(expr), d),
            // Not a compiled op either, but its body IS evaluated the normal way.
            Expr::StreamDocOrder { inner } => self.whole(inner, sort, d),
            // the SORT op is entered at `d`, the body it wraps one level below
            _ => self.body(expr, d + usize::from(wrapped_in_sort(expr, sort))),
        }
    }

    /// The body itself: `expr`'s own op is entered at `d`, its children one level below.
    fn body(&mut self, expr: &'e Expr, d: usize) {
        match expr {
            // XPATH_OP_VALUE (:13098) and XPATH_OP_VARIABLE (:13103) have no compiled children.
            Expr::Literal(_) | Expr::Number(_) | Expr::Variable(_) | Expr::StreamWalk { .. } => {
                (self.seen)(Some(expr), d);
            }
            // `'(' Expr ')'` is compiled by its OWN `xmlXPathCompileExpr(ctxt, 1)` (:10414-10417), so the inner
            // expression gets the SORT wrapper; the group itself pushes nothing.
            Expr::Grouped(inner) => self.whole(inner, true, d),
            Expr::Function { name, args } => {
                (self.seen)(Some(expr), d);
                // :10367-10390: FUNCTION's ch1 is the LAST argument and every XPATH_OP_ARG chains to the previous one,
                // so argument j is entered at `d + (n - j) + 1`. The FIRST argument is deepest only when every
                // argument costs the same: `concat('t1',a,..)` trips at 997 arguments, `concat(a,..)` at 996 and an
                // all-literal one at 998.
                let sort = !(name.prefix.is_none() && name.local == "count");
                for (j, arg) in args.iter().enumerate() {
                    self.whole(arg, sort, d + (args.len() - j) + 1);
                }
            }
            // :12954-13030: every binary op enters ch1 and ch2 one level below. The operands are compiled by the
            // grammar recursion, NOT by xmlXPathCompileExpr, so they carry no SORT wrapper.
            Expr::Or(lhs, rhs)
            | Expr::And(lhs, rhs)
            | Expr::Union(lhs, rhs)
            | Expr::Equal { lhs, rhs, .. }
            | Expr::Relational { lhs, rhs, .. }
            | Expr::Additive { lhs, rhs, .. }
            | Expr::Multiplicative { lhs, rhs, .. } => {
                self.whole(lhs, false, d + 1);
                self.whole(rhs, false, d + 1);
            }
            // :10704-10730: unary minus is XPATH_OP_PLUS with ch1 = the operand.
            Expr::Unary { expr, .. } => self.whole(expr, false, d + 1),
            Expr::Path(path) => self.path(path, d, d + 1),
            Expr::Filter { target, predicates } => self.filter(target, predicates, d),
            Expr::StreamDocOrder { inner } => self.whole(inner, false, d),
        }
    }

    /// A location path: a chain of COLLECTs (:11380, one per step; `.` is no step and adds none, :11265-11267) that hangs off its start (:10651-10653). The last one is entered at
    /// `d`, and what belongs to it is one level below at `inner`.
    fn path(&mut self, path: &'e Path, d: usize, inner: usize) {
        let (mut d, mut inner) = (d, inner);
        for (i, step) in path.steps.iter().enumerate().rev() {
            if step_folded_into_next(path, i) {
                continue;
            }
            (self.seen)(None, d);
            self.predicates(&step.predicates, inner);
            d = inner;
            inner = d + 1;
        }
        match &path.basis {
            Basis::Root | Basis::Context => (self.seen)(None, d),
            // a FilterExpr is the FILTER op chain itself, entered the same way
            Basis::Expr(start) => self.whole(start, false, d),
        }
    }

    /// The predicates of a step, the last one evaluated at `d`.
    ///
    /// `xmlXPathCompOpEvalPredicate` (:11850) recurses down the chain, one level per INNER predicate (:11867), and
    /// filters at every level. A positional `[n]` in the last place is pulled out of the chain (:12145-12156).
    fn predicates(&mut self, predicates: &'e [Expr], d: usize) {
        let evaluated = match predicates {
            [inner @ .., Expr::Number(_)] => inner,
            all => all,
        };
        for (above, predicate) in evaluated.iter().rev().enumerate() {
            self.test(predicate, d + above);
        }
    }

    /// `expr` evaluated by `xmlXPathCompOpEvalToBoolean` (:13535), which NEVER counts itself: a bare value is already
    /// there (:13548), a SORT is skipped (:13553-13561), a COLLECT evaluates its ch1 at the same depth
    /// (:13562-13570), anything else goes the normal way (:13578-13584).
    fn test(&mut self, expr: &'e Expr, d: usize) {
        match expr {
            Expr::Path(path) => self.path(path, d, d),
            Expr::Grouped(inner) => self.test(inner, d),
            Expr::StreamDocOrder { inner } => self.test(inner, d),
            _ => self.body(expr, d),
        }
    }

    /// A FilterExpr: `xmlXPathCompFilterExpr` pushes one XPATH_OP_FILTER per predicate, chained ch1 to the previous
    /// FILTER and ch2 to the predicate's compiled form. The `()[1]` fast path (:13220-13260) is not modelled.
    fn filter(&mut self, target: &'e Expr, predicates: &'e [Expr], d: usize) {
        let k = predicates.len();
        (self.seen)(None, d);
        self.whole(target, false, d + k);
        for (j, predicate) in predicates.iter().enumerate() {
            // FILTER_{j+1} is entered `k - j - 1` levels below the top, its ch2 one level below that.
            self.test(predicate, d + (k - j));
        }
    }
}

/// [`compiled_op_depth`] of an expression whose answer is only asked for as true or false (`test`): libxml2 walks that
/// with `xmlXPathCompOpEvalToBoolean`, which does not count its first op.
pub fn compiled_test_depth(expr: &Expr) -> usize {
    deepest(|walk| walk.test(expr, 0))
}

/// The deepest entry that `go` meets.
fn deepest<'e>(go: impl FnOnce(&mut Walk<'_, 'e>)) -> usize {
    let mut most = 0;
    go(&mut Walk {
        seen: &mut |_, d| most = max(most, d),
    });
    most
}

/// The names of the variables that `expr` asks for.
pub fn variables_of(expr: &Expr) -> Vec<&QName> {
    let mut names = Vec::new();
    let mut walk = Walk {
        seen: &mut |expr, _| {
            if let Some(Expr::Variable(name)) = expr {
                names.push(name);
            }
        },
    };
    walk.whole(expr, true, 0);
    names
}

/// The depth at which the call with this `name` in `top` is entered. The name is found by its address.
pub(super) fn call_depth(top: &Expr, test: bool, name: &QName) -> usize {
    let mut found = 0;
    let mut walk = Walk {
        seen: &mut |expr, d| {
            if let Some(Expr::Function { name: here, .. }) = expr
                && core::ptr::eq(here, name)
            {
                found = d;
            }
        },
    };
    if test {
        walk.test(top, 0);
    } else {
        walk.whole(top, true, 0);
    }
    found
}

/// The positional value of a predicate: `xmlXPathIsPositionalPredicate` (:11880)
/// — a bare number literal whose floatval lies strictly inside `(INT_MIN,
/// INT_MAX)` and equals its truncation.
pub(super) fn positional_value(expr: &Expr) -> Option<i32> {
    if let Expr::Number(n) = expr {
        if *n > f64::from(i32::MIN) && *n < f64::from(i32::MAX) && *n == f64::from(*n as i32) {
            return Some(*n as i32);
        }
    }
    None
}

/// Clamp a positional max to a usize comparison value (negative/zero → 0, which
/// no 1-based rank reaches, so nothing is kept — matching libxml2's int range).
pub(super) fn pos_to_usize(n: i32) -> usize {
    if n <= 0 { 0 } else { n as usize }
}
