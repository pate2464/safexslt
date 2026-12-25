//! Does a node match a pattern? The second half of libxslt's pattern.c.
//!
//! A pattern is compiled into a REVERSED list of steps (see [`crate::pattern`]), and the matcher walks
//! that list from the node upwards:
//!
//! * [`test_step_match`] is one step (`xsltTestStepMatch`, pattern.c:631-765);
//! * [`test_comp_match`] is the walk (`xsltTestCompMatch`, :936-1119) with its stack of ancestors to go
//!   back to, and [`test_comp_match_list`] the alternatives (:1131-1145);
//! * [`test_predicate_match`] is a predicate (`xsltTestPredicateMatch`, :779-922): the node's position
//!   among its siblings, then XPath. libxslt caches the position; it is counted again here, which
//!   nobody can see;
//! * [`test_comp_match_direct`] is for two predicates in a row (`xsltTestCompMatchDirect`, :523-619):
//!   the whole pattern is evaluated as an expression over the document.
//!
//! `key()` asks the [`KeyResolver`]; without one, or for an unknown key, the step does not match, as
//! in `xsltGetKey` (keys.c:464-475). Prefixes are resolved with the pattern's own
//! [`CompiledPattern::ns_scope`] (pattern.c:1895), wrapped by [`CompNs`]. Functions such as `key()` and
//! `generate-id()` come from the [`FnResolver`] the caller passes; without one they are unknown.
//!
//! Errors: a predicate that cannot be evaluated stops the whole run (templates.c:98), here the [`Err`]
//! of the `Result`. A failing direct evaluation only means "no match" (pattern.c:572-573,
//! [`MatchResult::Error`]), unless a registered function reported it through `xsltTransformError`
//! ([`EvalError::TransformError`]): that makes the run fail at its end (transform.c:6172-6175).
//!
//! Everything takes a [`Tree`] and not a `Document`, because a node of a result tree fragment is
//! matched in its own document. `id()` never matches there: a fragment has no table of ids.

use crate::pattern::{CompiledPattern, PatOp, PatStep};
use crate::tree::NodeId;
use safexslt_xpath::eval::{
    Context, EvalError, Evaluator, FnResolver, FnState, Kind, NsScope, PatternErrorSink,
    PrefixResolver, Tree, VarResolver, XsltFunction, is_position,
};
use safexslt_xpath::parser;
use safexslt_xpath::value::{NodeHashSet, Value};
use std::rc::Rc;
use std::sync::Arc;

/// The outcome of testing one compiled step against one node — libxslt returns
/// `1`/`0`/`-1` from `xsltTestStepMatch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepMatch {
    /// The node satisfies the step (`1`).
    Yes,
    /// The node does not satisfy the step (`0`).
    No,
    /// The step op is not a node test (End/Parent/Ancestor/Predicate) — libxslt
    /// reports "unexpected step op" and returns `-1` (pattern.c:757-761).
    Error,
}

/// Key-table access for keyed template matching — the transform-context
/// side of libxslt's `xsltGetKey`, `xsltGetSourceNodeFlags` and
/// `xsltComputeAllKeys`. [`crate::runtime::TransformContext`] implements it; the
/// lookup / matcher take `Option<&dyn KeyResolver>` so the no-context unit tests
/// keep working and a stylesheet without key machinery pays nothing.
pub trait KeyResolver {
    /// `xsltGetKey(ctxt, name, nameURI, value)` (keys.c:437-490) — the node list
    /// stored for the (name, nameURI) key at `value`; `Ok(None)` when the key is
    /// unknown. The tables are computed lazily on the first access (keys.c:459-462);
    /// a definition whose match/use evaluation fails propagates its Err (the
    /// XSLT_STATE_STOPPED equivalent). The KEY step below swallows that
    /// Err (libxslt's `xsltTestStepMatch` returns 0 on a NULL node set); the
    /// transform failure is surfaced by `compute_all_keys` / the `key()` function.
    fn get_key(
        &self,
        name: &str,
        name_uri: Option<&str>,
        value: &str,
    ) -> Result<Option<Vec<NodeId>>, EvalError>;

    /// `xsltGetSourceNodeFlags(node) & XSLT_SOURCE_NODE_HAS_KEY` (keys.c:842) — set while a key
    /// table is built, for every node whose `use` evaluation produced at least one string;
    /// `keyed_match` scans its templates only for those nodes (probed: the flag is not
    /// element-only).
    fn node_has_key(&self, node: NodeId) -> bool;

    /// `ctxt->hasTemplKeyPatterns` (transform.c:5729-5738 `xsltCountKeys`) — any
    /// stylesheet in the import chain carries a `keyMatch` template. (Imports
    /// collapse to one stylesheet in our model — so the registry alone
    /// answers it.)
    fn has_templ_key_patterns(&self) -> bool;

    /// `ctxt->document->nbKeysComputed < ctxt->nbKeys` (pattern.c:2466-2468) —
    /// key definitions still pending for the candidate's document.
    fn keys_pending(&self) -> bool;

    /// `xsltComputeAllKeys(ctxt, node)` (pattern.c:2232-2263) — compute every pending key
    /// definition for the candidate's document. The C always returns 0 (a definition failure is
    /// ignored at keys.c:601 and its STOPPED state unwinds at the next CHECK_STOPPED). Our
    /// Err-based model surfaces a DEFINITION-level failure HERE so the keyed-match lookup fails the
    /// transform; `Ok(true)` otherwise.
    fn compute_all_keys(&self, node: NodeId) -> Result<bool, EvalError>;
}

/// Test whether `node` satisfies the compiled step `step` (libxslt
/// `xsltTestStepMatch`, pattern.c:631-765), with NO key resolver — a KEY step
/// never matches (libxslt's `xsltGetKey` with no key tables returns NULL,
/// keys.c:464-475). Template matching and xsl:number pass the transform's
/// resolver through [`test_step_match_keys`].
pub fn test_step_match(tree: &dyn Tree, node: NodeId, step: &PatStep) -> StepMatch {
    test_step_match_keys(tree, node, step, None)
}

/// [`test_step_match`] with the key-table resolver.
///
/// `step.value`/`step.value2` carry the step's name and namespace URI exactly as
/// [`crate::pattern::compile_pattern`] stores them: for Elem/Attr, `value` is the
/// local name and `value2` the namespace URI; for Ns, `value` is the URI; for
/// Id/Key, `value` is the literal.
///
/// `tree` is the dispatch view: libxslt reads the candidate's kind/name/
/// doc off `node` itself (`node->kind`, `node->ns->href`, `xmlGetID(node->doc)`),
/// so a fragment candidate is tested against its OWN document.
pub fn test_step_match_keys(
    tree: &dyn Tree,
    node: NodeId,
    step: &PatStep,
    keys: Option<&dyn KeyResolver>,
) -> StepMatch {
    let kind = tree.kind(node);
    match step.op {
        PatOp::Root => {
            if kind == Kind::Root {
                return StepMatch::Yes;
            }
            // libxslt also matches an element whose name starts with a space
            // (pattern.c:642) — a libxml2 edge case; reproduce it.
            if kind == Kind::Element && tree.name(node).starts_with(' ') {
                return StepMatch::Yes;
            }
            StepMatch::No
        }
        PatOp::Elem => {
            if kind != Kind::Element {
                return StepMatch::No;
            }
            let value = match &step.value {
                None => return StepMatch::Yes,
                Some(v) => v,
            };
            if !tree.name_eq(node, value) {
                return StepMatch::No;
            }
            // Namespace test (pattern.c:656-664): an unbound node must have an
            // unbound pattern; a bound node must match the pattern's URI.
            if tree.ns_binding(node).is_none() {
                if step.value2.is_some() {
                    return StepMatch::No;
                }
            } else if !step
                .value2
                .as_ref()
                .is_some_and(|v| tree.is_bound_to(node, v))
            {
                return StepMatch::No;
            }
            StepMatch::Yes
        }
        PatOp::Attr => {
            if kind != Kind::Attribute {
                return StepMatch::No;
            }
            if let Some(value) = &step.value {
                if !tree.name_eq(node, value) {
                    return StepMatch::No;
                }
            }
            // Namespace test (pattern.c:676-682) — differs from Elem: when the
            // attribute IS namespace-bound and the pattern has no URI, it still
            // matches (the `else if (step->value2 != NULL)` arm is skipped).
            if tree.ns_binding(node).is_none() {
                if step.value2.is_some() {
                    return StepMatch::No;
                }
            } else if let Some(v2) = &step.value2 {
                if !tree.is_bound_to(node, v2) {
                    return StepMatch::No;
                }
            }
            StepMatch::Yes
        }
        PatOp::Id => {
            if kind != Kind::Element {
                return StepMatch::No;
            }
            // pattern.c:691-693 — xmlGetID(node->doc, value), then the ID
            // attribute's parent must be `node`.
            match &step.value {
                None => StepMatch::No,
                Some(v) => {
                    // The function takes a list of ids, but libxslt looks for the whole text.
                    let is_named = |id: &str| tree.id_element_in(node, id) == Some(node);
                    if is_named(v)
                        || safexslt_xpath::mode::fixed() && v.split_ascii_whitespace().any(is_named)
                    {
                        StepMatch::Yes
                    } else {
                        StepMatch::No
                    }
                }
            }
        }
        PatOp::Key => {
            // pattern.c:696-709 — xsltGetKey(ctxt, value, value3, value2): the
            // name is the RAW literal and the name-URI is ALWAYS NULL (value3 is
            // never set — pattern.c:322 — and the compile side leaves the
            // "URGENT TODO: support namespace in keys" at :1400), so a PREFIXED
            // key name in a pattern looks up ("p:k", NULL) and never matches a
            // key declared name="p:k". NULL name / value → NULL list;
            // no resolver or an unknown key → None → no match.
            let Some(k) = keys else {
                return StepMatch::No;
            };
            let (Some(name), Some(value)) = (&step.value, &step.value2) else {
                return StepMatch::No;
            };
            // A key-init failure is swallowed HERE (libxslt's
            // xsltTestStepMatch returns 0 on a NULL node set, pattern.c:700-706);
            // the transform failure is surfaced by compute_all_keys / key().
            match k.get_key(name, None, value) {
                Ok(Some(list)) if list.contains(&node) => StepMatch::Yes,
                _ => StepMatch::No,
            }
        }
        PatOp::Ns => {
            if kind != Kind::Element {
                return StepMatch::No;
            }
            // Namespace test using `value` (the URI), not value2 (pattern.c:714-722).
            if tree.ns_binding(node).is_none() {
                if step.value.is_some() {
                    return StepMatch::No;
                }
            } else if !step
                .value
                .as_ref()
                .is_some_and(|v| tree.is_bound_to(node, v))
            {
                return StepMatch::No;
            }
            StepMatch::Yes
        }
        PatOp::All => {
            if kind != Kind::Element {
                return StepMatch::No;
            }
            StepMatch::Yes
        }
        PatOp::Pi => {
            if kind != Kind::Pi {
                return StepMatch::No;
            }
            if let Some(value) = &step.value {
                if !tree.name_eq(node, value) {
                    return StepMatch::No;
                }
            }
            StepMatch::Yes
        }
        PatOp::Comment => {
            if kind != Kind::Comment {
                return StepMatch::No;
            }
            StepMatch::Yes
        }
        PatOp::Text => {
            // CDATA is merged into Text by the parser, so one kind covers both.
            if kind != Kind::Text {
                return StepMatch::No;
            }
            StepMatch::Yes
        }
        PatOp::Node => {
            // element / CDATA / PI / comment / text (pattern.c:745-756); the
            // document root, attributes and namespace declarations do NOT match.
            match kind {
                Kind::Element | Kind::Text | Kind::Pi | Kind::Comment => StepMatch::Yes,
                _ => StepMatch::No,
            }
        }
        // Not node tests — xsltTestCompMatch handles these before reaching here.
        PatOp::End | PatOp::Parent | PatOp::Ancestor | PatOp::Predicate => StepMatch::Error,
    }
}

/// The outcome of testing a whole compiled pattern against one node — libxslt
/// returns `1`/`0`/`-1` from `xsltTestCompMatch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchResult {
    /// The node matches (`1`).
    Yes,
    /// The node does not match (`0`).
    No,
    /// Evaluation failed without stopping the transform (`-1`) — only the
    /// direct whole-document path produces this (pattern.c:572-576).
    Error,
}

/// Control flow of one step-walk iteration, standing in for libxslt's
/// `goto found` / `goto rollback` / `goto exit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The step loop ran to the end (unreachable: END always terminates).
    Exhausted,
    /// `goto found` — the candidate matched.
    Found,
    /// `goto rollback` — pop a state and restart, or fail when the stack is empty.
    Rollback,
    /// `goto exit` with the direct-match result.
    Exit(MatchResult),
}

/// The mode / modeURI comparison (pattern.c:952-975). libxslt interns both mode
/// strings in the stylesheet dictionary and compares POINTERS; string equality is
/// the faithful stand-in. A None/non-None mismatch rejects.
fn mode_eq(applied: Option<&str>, comp_mode: Option<&str>) -> bool {
    match (applied, comp_mode) {
        (None, None) => true,
        (Some(a), Some(c)) => a == c,
        _ => false,
    }
}

/// The PARENT / ANCESTOR rollback guard (pattern.c:991-996 / :1034-1040): a
/// document, HTML-document or namespace-declaration node forces a rollback. Our tree
/// has no HTML document, so root + namespace cover it.
fn is_root_or_ns(tree: &dyn Tree, node: NodeId) -> bool {
    matches!(tree.kind(node), Kind::Root | Kind::Namespace)
}

/// The ANCESTOR named-walk namespace test (pattern.c:1056-1064) — ASYMMETRIC to
/// [`test_step_match`]'s Elem test: a namespace-BOUND node tested against an UNBOUND
/// pattern does NOT match and the walk keeps going upward (the `else if` arm's inner
/// test is false, so no `break`). Returns true only when the walk should stop here.
fn ancestor_ns_stop(tree: &dyn Tree, node: NodeId, value2: &Option<String>) -> bool {
    if tree.ns_binding(node).is_none() {
        // unbound node: stops only for an unbound pattern
        value2.is_none()
    } else {
        // bound node: stops only for a bound pattern with the same URI
        value2.as_ref().is_some_and(|v2| tree.is_bound_to(node, v2))
    }
}

/// Run `f` with the PATTERN's own namespace scope installed as the resolved-reference scope.
/// libxslt sets `xpathCtxt->namespaces = comp->nsList` right before the PREDICATE evaluation
/// (pattern.c:913 → templates.c:81-84) or the DIRECT re-evaluation (pattern.c:1082 →
/// pattern.c:563-566) and restores the caller's list afterwards, so a `key()` reference prefix
/// resolves against the element that OWNS the pattern — not the stylesheet-wide gathered table
/// (probed: the oracle uses the pattern owner's scope and fails the transform on an unbound
/// prefix). `funcs` None (the resolver-less wrappers) installs nothing.
///
/// `owner` is the element of the pattern, which the messages of its functions name.
fn with_pattern_scope<R>(
    funcs: Option<&dyn FnResolver>,
    scope: &NsScope,
    owner: NodeId,
    run: impl FnOnce() -> R,
) -> R {
    match funcs {
        Some(f) => {
            let old = f.swap_ns_scope(Some(Arc::clone(scope)));
            let old_inst = f.swap_inst(Some(owner));
            let res = run();
            f.swap_inst(old_inst);
            f.swap_ns_scope(old);
            res
        }
        None => run(),
    }
}

/// A [`PrefixResolver`] over a COMPILED PATTERN's OWN in-scope list —
/// libxslt's `comp->nsList` (`xmlGetNsList(doc, <the pattern's element>)`,
/// pattern.c:1895), which `xsltTestCompMatch` installs on
/// `xpathCtxt->namespaces` right before a PREDICATE (:913 → templates.c:81-84)
/// or a DIRECT re-evaluation (:1082 → pattern.c:563-566).
///
/// The gathered stylesheet table is NOT a fallback: `style->nsHash` is never
/// populated in libxslt 1.1.45 (`xsltGatherNamespaces` runs before
/// `style->doc` is set — xslt.c:6616 vs :6664), so the in-scope list is the
/// ONLY source. A prefix declared on a SIBLING template or on
/// the principal's root is therefore NOT in scope for a pattern declared
/// elsewhere: locked by `tests/cases/pattern-sib-decl/` (the oracle fails with
/// "Undefined namespace prefix" where the gathered table would answer) and
/// `tests/cases/pattern-sib-decl-direct/` (the DIRECT path swallows the engine
/// error, so the oracle outputs the default-rule result instead).
///
/// The resolver BORROWS the list: it only has to outlive the single
/// [`Evaluator`] built around one evaluation, so no `Arc` clone is needed (the
/// call-site twin [`crate::runtime::SiteNs`] clones because its scope lives in
/// a `RefCell`).
struct CompNs<'a> {
    scope: &'a NsScope,
}

impl PrefixResolver for CompNs<'_> {
    fn lookup(&self, prefix: &str) -> Option<&str> {
        // xmlGetNsList order: the innermost declaration comes first, so the
        // FIRST match wins (the same rule as [`crate::runtime::SiteNs`]).
        self.scope
            .iter()
            .find(|(p, _)| p == prefix)
            .map(|(_, uri)| uri.as_str())
    }
}

/// `xsltTestPredicateMatch` (pattern.c:779-922): recompute the sibling position of
/// `node` among the children of its parent that satisfy `sel`, evaluate the predicate
/// expression with `node` as the context node, and convert the result per
/// `xmlXPathEvalPredicate` (xpath.c:11589 — a NUMBER result is true iff it equals the
/// proximity position).
///
/// `context_size` / `proximity_position` are the caller's current XPath-context values
/// (libxslt's `xpathCtxt->contextSize` / `proximityPosition`, set by apply-templates);
/// when the recomputed position is 0 (an attribute candidate — attributes are not in
/// `children`) those stale values are used unchanged (pattern.c:894 / :915-918).
///
/// Returns `Ok(true)`/`Ok(false)` for a satisfied / unsatisfied predicate and
/// `Err(_)` when evaluation FAILS — libxslt sets `XSLT_STATE_STOPPED` there
/// (templates.c:98), so the caller halts the transform.
///
/// `vars` resolves `$var` references in the predicate: template matching
/// compiles its predicates with XML_XPATH_NOVAR (pattern.c:2080-2081 — a
/// `$var` there is a LOAD error), so its callers pass None; xsl:number's
/// count/from patterns allow variables (numbers.c:850) and pass the transform's
/// variable resolver (bug-214).
///
/// `funcs` resolves registered function calls: libxslt evaluates the
/// predicate through `ctxt->xpathCtxt` (templates.c:80), whose function hash
/// carries the XSLT registrations, so `key()` / `generate-id()` etc. inside a
/// predicate resolve; the runtime passes its `CtxtFns`, the resolver-less
/// wrappers None. `current()` IS reachable here: pattern.c:911
/// sets `ctxt->node` — libxslt's `tctxt->node` — to the CANDIDATE before the
/// eval and `xsltEvalXPathPredicate` copies it into `xpctxt->node`
/// (templates.c:80), so BOTH [`FnState`] nodes are the candidate and
/// [`CurrentFn`]'s `xslt_node` answers it (probe G2: `i[current()=.]` matches
/// every candidate). The predicate's own filtering still moves only
/// `xpctxt->node`, so a `current()` nested inside this predicate answers the
/// candidate too.
///
/// `comp.ns_scope` is [`CompiledPattern::ns_scope`] — the pattern's OWN in-scope list,
/// installed around the evaluation by [`with_pattern_scope`] AND used
/// as the evaluator's prefix resolver ([`CompNs`]): libxslt puts
/// `comp->nsList` on `xpathCtxt->namespaces` for the whole evaluation, so a
/// name-test or variable prefix inside the predicate resolves there.
#[allow(clippy::too_many_arguments)]
fn test_predicate_match_keys(
    tree: &dyn Tree,
    node: NodeId,
    step: &PatStep,
    sel: &PatStep,
    comp: &CompiledPattern,
    context_size: usize,
    proximity_position: usize,
    vars: Option<&dyn VarResolver>,
    keys: Option<&dyn KeyResolver>,
    funcs: Option<&dyn FnResolver>,
) -> Result<bool, EvalError> {
    // Defensive NULL checks (pattern.c:790-795): a predicate without compiled text or
    // without a preceding node test never matches.
    if step.value.is_none() {
        return Ok(false);
    }
    let expr = match &step.predicate {
        Some(e) => e,
        None => return Ok(false),
    };

    // Recompute contextSize / proximityPosition by walking the parent's children
    // (pattern.c:865-893). The runtime-extras cache (:815-864) is skipped: it only
    // short-circuits the same walk. `xsltTestStepMatch`'s -1 counts as truthy here
    // (the C `else if (xsltTestStepMatch(...))`), so Error is counted like Yes.
    let mut len = 0usize;
    let mut pos = 0usize;
    if let Some(parent) = tree.parent(node) {
        for sib in tree.children(parent) {
            if sib == node {
                len += 1;
                pos = len;
            } else if !matches!(test_step_match_keys(tree, sib, sel, keys), StepMatch::No) {
                len += 1;
            }
        }
    }

    // Evaluate with the candidate as the context node (pattern.c:910-913), using the
    // recomputed position when it is non-zero, else the caller's stale values.
    let eval_ctx = Context {
        node,
        proximity_position: if pos != 0 { pos } else { proximity_position },
        context_size: if pos != 0 { len } else { context_size },
    };
    let resolver = CompNs {
        scope: &comp.ns_scope,
    };
    let evaluator = Evaluator {
        tree,
        prefixes: &resolver,
        vars,
        funcs,
        // The failure below reports what libxml2 would have written on the way.
        log: None,
    };
    // The predicate's compiled-op recursion depth was computed ONCE when the
    // pattern compiled (`PatStep::depth` — the op graph is fixed at compile),
    // so the eval guards against the limit without walking the AST per
    // candidate (the C's compiled form carries the depth implicitly).
    let value = match with_pattern_scope(funcs, &comp.ns_scope, comp.node, || {
        evaluator.eval_with_depth(expr, step.depth, &eval_ctx)
    }) {
        Ok(v) => v,
        // templates.c:93-100: a NULL eval sets
        // `ctxt->state = XSLT_STATE_STOPPED` and returns 0, raising NO
        // `xsltTransformError` pair. libxml2's engine lines are written AT THE
        // RAISE (once per candidate), so the sink records them and raises the
        // state to STOPPED; the predicate is then a NON-match and the WALK goes
        // on — the per-candidate loop continues, one pair per candidate.
        Err(e) => {
            if let Some(sink) = funcs.and_then(|f| f.pattern_stop_sink()) {
                sink.note_pattern_stop(&e);
            }
            return Ok(false);
        }
    };

    // xmlXPathEvalPredicate (xpath.c:11589-11608; 2.11.9 :13955-13974 takes
    // XPATH_NODESET || XPATH_XSLT_TREE, :13962-13966).
    let m = match value {
        Value::Bool(b) => b,
        Value::Number(n) => is_position(n, eval_ctx.proximity_position),
        Value::Nodes(ns) | Value::Rtf(ns) => !ns.is_empty(),
        Value::Str(s) => !s.is_empty(),
        // :13956-13972 has no XPATH_USERS case either → `default: STRANGE`
        // (a no-op outside a debug build) and the function returns 0, exactly
        // like `Evaluator::evaluate_predicate_result`.
        Value::External(_) => false,
    };
    Ok(m)
}

/// `current()` pinned to the WALK's context node — the DIRECT path's
/// seam. libxslt's `xsltTestCompMatchDirect` moves ONLY `xpathCtxt->node` to the
/// candidate (pattern.c:560-566) and leaves `tctxt->node` at the node the walk
/// started from, so a `current()` inside the re-evaluated pattern returns the
/// WALK's node — the candidate's PARENT in a default walk (probe6
/// `K-direct-len3-r`: `match="a[1][string-length(current())=3]"` matches with
/// current() = `r`, string-value "122"). The evaluator's context node here is
/// the CANDIDATE (the XPath semantics of the re-evaluation), so `CurrentFn`'s
/// `state.node` would answer the wrong node; this resolver wrapper intercepts
/// the unprefixed `current` lookup and returns the walk node instead. The arity
/// error mirrors [`crate::runtime::CurrentFn`] (functions.c:1061-1065 —
/// `xsltTransformError` on top of XPATH_INVALID_ARITY), so a `current(1)` inside
/// a direct pattern still FAILS the transform through the `TransformError`
/// propagation. The C raises it through `xsltTransformError`, whose
/// context line falls back to `ctxt->inst`, which `xsltTestCompMatch` pinned to
/// `comp->node` (pattern.c:977-979): the pair is logged through
/// [`PatternErrorSink`] with THAT owner, so the judge's
/// `runtime error: … element template` line is answered . A prefixed `current` (any ns) is
/// NOT intercepted — libxslt registers it unprefixed only (functions.c:1092), so
/// it stays UnknownFunction.
/// functions.c:1061-1065 — the arity line `current()` raises, WITHOUT the
/// trailing newline the C's format string carries.
const CURRENT_ARITY: &str = "current() : function uses no argument";

struct WalkCurrentFn<'a> {
    node: NodeId,
    /// `comp->node` — the element the pattern was compiled from (pattern.c:1894),
    /// which libxslt pins as `ctxt->inst` around the WHOLE of
    /// `xsltTestCompMatch` (:977-979). The arity line's context line names THAT
    /// element, not the instruction being walked.
    owner: NodeId,
    /// The transform's sink, so the pair reaches `DocFailures` and
    /// the state (`xsltTransformError` raises it, xsltutils.c:770-772). None —
    /// the library's own resolvers — keeps the RAW error, as before.
    sink: Option<&'a dyn PatternErrorSink>,
}

impl XsltFunction for WalkCurrentFn<'_> {
    fn call(&self, _tree: &dyn Tree, _state: &FnState, args: &[Value]) -> Result<Value, EvalError> {
        if !args.is_empty() {
            // functions.c:1061-1065 — xsltTransformError (state=ERROR → the
            // transform fails) on top of XPATH_INVALID_ARITY.
            return Err(match self.sink {
                Some(s) => s.log_pattern_error(CURRENT_ARITY, self.owner),
                None => EvalError::TransformError(CURRENT_ARITY.to_string()),
            });
        }
        Ok(Value::Nodes(vec![self.node]))
    }
}

/// The [`FnResolver`] wrapper [`WalkCurrentFn`] travels in: everything except
/// the unprefixed `current` lookup delegates to the inner (transform) resolver,
/// including the namespace-scope swap (the `with_pattern_scope` must keep
/// working on the wrapped resolver).
struct WalkPinnedFns<'a> {
    inner: &'a dyn FnResolver,
    current: WalkCurrentFn<'a>,
}

impl FnResolver for WalkPinnedFns<'_> {
    fn lookup(&self, local: &str, ns_uri: Option<&str>) -> Option<&dyn XsltFunction> {
        if local == "current" && ns_uri.is_none() {
            return Some(&self.current);
        }
        self.inner.lookup(local, ns_uri)
    }

    fn swap_ns_scope(&self, scope: Option<NsScope>) -> Option<NsScope> {
        self.inner.swap_ns_scope(scope)
    }

    fn swap_inst(&self, inst: Option<NodeId>) -> Option<NodeId> {
        self.inner.swap_inst(inst)
    }
}

/// What [`PatternNodes`] knows a pattern by. A compiled pattern stays where it is as long as a transform runs.
pub(crate) fn pattern_key(pattern: &CompiledPattern) -> usize {
    std::ptr::from_ref(pattern) as usize
}

/// `xsltTestCompMatchDirect` (pattern.c:523-619): for a consecutive-predicate pattern,
/// re-evaluate the whole pattern as an absolute XPath expression over the document and
/// test whether the ORIGINAL candidate is in the result node-set.
///
/// An eval failure returns [`MatchResult::Error`] (`-1`) WITHOUT stopping the walk
/// (pattern.c:572-576; oracle probe d1-undef), and SO DOES a registered function's
/// [`EvalError::TransformError`]: `xsltTransformError` sets `ctxt->state = XSLT_STATE_ERROR`
/// (xsltutils.c:770-772) and `xsltGetTemplate` only stops on `== 1` (pattern.c:2342-2350), so the
/// walk goes on and logs one pair PER CANDIDATE — the run fails at the END, through the state
/// (transform.c:6171-6175), which [`crate::runtime`]'s final arm reads. D9-D13's engine errors —
/// unknown function, core arity, an unbound prefix — behave the same way here: the template simply
/// misses. The nodes are kept for the next candidate of the document ([`PatternNodes`]).
/// `context_size` / `proximity_position` are passed through unchanged (the direct path never
/// touches them, :559-571); the expression is absolute so they do not affect the result.
///
/// `funcs` — the re-evaluation runs through the same `xpathCtxt`
/// (pattern.c:565 `xmlXPathEval(comp->pattern, ctxt->xpathCtxt)`), so registered
/// functions resolve inside the predicates too; None → they raise
/// UnknownFunction → [`MatchResult::Error`].
///
/// `walk_node` — the libxslt `tctxt->node` at match time: the node the
/// walk started from (the candidate's PARENT in a default walk, the candidate
/// itself under apply-templates, transform.c:5090). A `current()` inside the
/// re-evaluated pattern answers THIS node, not the candidate — pattern.c:560-566
/// moves only `xpathCtxt->node`; the pin travels through [`WalkPinnedFns`].
#[allow(clippy::too_many_arguments)]
fn test_comp_match_direct(
    tree: &dyn Tree,
    comp: &CompiledPattern,
    node: NodeId,
    walk_node: NodeId,
    context_size: usize,
    proximity_position: usize,
    vars: Option<&dyn VarResolver>,
    funcs: Option<&dyn FnResolver>,
) -> MatchResult {
    let store = funcs.and_then(|f| f.pattern_nodes());
    let id = pattern_key(comp);
    let answer = |nodes: &NodeHashSet| {
        if nodes.contains(&node) {
            MatchResult::Yes
        } else {
            MatchResult::No
        }
    };
    if let Some(nodes) = store.and_then(|s| s.kept(id, node.doc)) {
        return answer(&nodes);
    }
    // The pattern compiled at stylesheet load; re-parse it here (no cache). A parse
    // failure mirrors `xmlXPathEval` returning NULL → -1.
    let expr = match parser::parse_simple_path(&comp.pattern) {
        Ok(e) => e,
        Err(failure) => {
            crate::runtime::emit_xpath_block(
                &comp.pattern,
                failure.pos,
                parser::error_text(&failure),
            );
            return MatchResult::Error;
        }
    };
    let eval_ctx = Context {
        node,
        proximity_position,
        context_size,
    };
    // `current()` inside the re-evaluation answers `walk_node` (the
    // libxslt `tctxt->node` the walk started from), NOT the candidate — the C
    // moves only `xpathCtxt->node` (pattern.c:560-566). Without a resolver the
    // pin is moot (current() would raise UnknownFunction either way).
    let errors = funcs.and_then(|f| f.pattern_stop_sink());
    let pinned;
    let funcs: Option<&dyn FnResolver> = match funcs {
        Some(f) => {
            pinned = WalkPinnedFns {
                inner: f,
                // The arity line is logged through the transform's
                // sink with `comp->node` as the context element (pattern.c:979).
                current: WalkCurrentFn {
                    node: walk_node,
                    owner: comp.node,
                    sink: f.pattern_error_sink(),
                },
            };
            Some(&pinned)
        }
        None => None,
    };
    let resolver = CompNs {
        scope: &comp.ns_scope,
    };
    let evaluator = Evaluator {
        tree,
        prefixes: &resolver,
        vars,
        funcs,
        // The failure below reports what libxml2 would have written on the way.
        log: None,
    };
    let value = match with_pattern_scope(funcs, &comp.ns_scope, comp.node, || {
        evaluator.eval(&expr, &eval_ctx)
    }) {
        Ok(v) => v,
        // pattern.c:572-573 returns -1 for ANY failed `xmlXPathEval`, INCLUDING a registered
        // function's `xsltTransformError`, and `xsltGetTemplate`'s `while (list != NULL)` loop
        // (:2342-2350) only stops on `== 1`. The WALK that called it goes on too:
        // `xsltApplyTemplates`'s per-node loop (transform.c:5070-5101) has NO state check, so the
        // site logs ONE PAIR PER CANDIDATE (2 and 3 pairs for 2 and 3 candidates).
        //
        // The run STILL FAILS: `xsltTransformError` raised the state
        // (xsltutils.c:770-772) and `xsltApplyStylesheetInternal` nulls the result
        // for ANY state != OK (transform.c:6171-6175). That is now read at the END
        // of the run, in [`crate::runtime`]'s final arm — swallowing the `Err` here
        // without it would turn rc 9 into rc 0 WITH OUTPUT. The
        // marker (the `Err(TransformError)` propagation) is what this replaces.
        Err(e) => {
            if let Some(sink) = errors {
                sink.note_pattern_error(&e);
            }
            return MatchResult::Error;
        }
    };
    match value {
        Value::Nodes(ns) => {
            let nodes = Rc::new(ns.iter().copied().collect());
            // Not for the document node itself (pattern.c:580).
            if let Some(store) = store.filter(|_| tree.parent(node).is_some()) {
                store.keep(id, node.doc, &nodes);
            }
            answer(&nodes)
        }
        // A non-node-set result is -1 (pattern.c:574-576).
        _ => MatchResult::Error,
    }
}

/// `xsltTestCompMatch` (pattern.c:936-1119): test whether `node` matches the compiled
/// pattern `comp`, walking the reversed step list from the candidate. `mode` /
/// `mode_uri` are the mode the template is being applied in (None = no mode); they are
/// compared against [`CompiledPattern::mode`] / [`CompiledPattern::mode_uri`].
/// A predicate / direct evaluation resolves its prefixes from
/// [`CompiledPattern::ns_scope`] (`comp->nsList`) — never from a
/// caller-supplied table ([`CompNs`]).
/// `context_size` / `proximity_position` are the caller's current XPath-context values
/// (used by the stale-position path and passed through the direct path).
///
/// Returns `Ok(MatchResult)` for the `1`/`0`/`-1` outcome and `Err(_)` when a predicate
/// evaluation fails — libxslt sets `XSLT_STATE_STOPPED` there (templates.c:98), so the
/// caller must halt the transform (it does NOT continue the walk / list).
// libxslt passes these through the transform context (`ctxt`, `comp->nsList`,
// `xpathCtxt->contextSize/proximityPosition`); split into explicit parameters here
// so that a pattern can be tested without a run.
#[allow(clippy::too_many_arguments)]
pub fn test_comp_match(
    tree: &dyn Tree,
    comp: &CompiledPattern,
    node: NodeId,
    mode: Option<&str>,
    mode_uri: Option<&str>,
    context_size: usize,
    proximity_position: usize,
    vars: Option<&dyn VarResolver>,
) -> Result<MatchResult, EvalError> {
    // No key resolver: a KEY step never matches (template matching
    // passes the transform's resolver via test_comp_match_keys). No function
    // resolver either (the runtime passes CtxtFns through the _keys
    // variant; registered functions inside a predicate raise UnknownFunction).
    // The walk_node pin is moot without a resolver — current() raises
    // UnknownFunction either way — so the candidate is passed.
    test_comp_match_keys(
        tree,
        comp,
        node,
        node,
        mode,
        mode_uri,
        context_size,
        proximity_position,
        vars,
        None,
        None,
    )
}

/// [`test_comp_match`] with the key-table resolver and the function
/// resolver: a KEY step consults [`KeyResolver::get_key`]
/// (pattern.c:696-709); a predicate / direct evaluation consults
/// [`FnResolver`] for `key()` / `generate-id()` etc. (templates.c:80,
/// pattern.c:565 — the same `xpathCtxt` as every other evaluation).
///
/// `walk_node` — the libxslt `tctxt->node` at match time, passed to
/// [`test_comp_match_direct`] only: a `current()` inside a DIRECT re-evaluation
/// answers it (pattern.c:560-566). The PREDICATE path needs no equivalent —
/// libxslt sets `tctxt->node` to the CANDIDATE around the predicate eval
/// (pattern.c:910-919), which the evaluator's context node already is.
#[allow(clippy::too_many_arguments)]
pub fn test_comp_match_keys(
    tree: &dyn Tree,
    comp: &CompiledPattern,
    node: NodeId,
    walk_node: NodeId,
    mode: Option<&str>,
    mode_uri: Option<&str>,
    context_size: usize,
    proximity_position: usize,
    vars: Option<&dyn VarResolver>,
    keys: Option<&dyn KeyResolver>,
    funcs: Option<&dyn FnResolver>,
) -> Result<MatchResult, EvalError> {
    // Mode / modeURI comparison (pattern.c:952-975) — before any walk.
    if !mode_eq(mode, comp.mode.as_deref()) || !mode_eq(mode_uri, comp.mode_uri.as_deref()) {
        return Ok(MatchResult::No);
    }

    // libxslt sets ctxt->inst = comp->node here (:977-979) so XPath functions like
    // current() see the template element; there is no transform context yet (this code
    // wires it), and no registered function reads inst during matching, so it is a
    // no-op here.

    let mut node = node;
    let match_node = node;
    let mut sel: Option<&PatStep> = None;
    let mut states: Vec<(usize, NodeId)> = Vec::new();
    let mut i = 0usize;

    'restart: loop {
        let mut outcome = Outcome::Exhausted;
        while i < comp.steps.len() {
            let step = &comp.steps[i];
            if step.op != PatOp::Predicate {
                sel = Some(step);
            }
            match step.op {
                PatOp::End => {
                    outcome = Outcome::Found;
                    break;
                }
                PatOp::Parent => {
                    // pattern.c:990-1017
                    if is_root_or_ns(tree, node) {
                        outcome = Outcome::Rollback;
                        break;
                    }
                    node = match tree.parent(node) {
                        Some(p) => p,
                        None => {
                            outcome = Outcome::Rollback;
                            break;
                        }
                    };
                    // A compiled PARENT step always carries value None, so these
                    // name / namespace checks are defensive (pattern.c:1001-1016).
                    if let Some(value) = &step.value {
                        if !tree.name_eq(node, value) || !parent_ns_ok(tree, node, &step.value2) {
                            outcome = Outcome::Rollback;
                            break;
                        }
                    }
                    i += 1; // the C `continue` → the for-loop's i++
                }
                PatOp::Ancestor => {
                    // pattern.c:1018-1071
                    let mut next = step;
                    if step.value.is_none() {
                        next = match comp.steps.get(i + 1) {
                            Some(s) => s,
                            None => {
                                outcome = Outcome::Rollback;
                                break;
                            }
                        };
                        if next.op == PatOp::Root {
                            outcome = Outcome::Found;
                            break;
                        }
                        if !matches!(
                            next.op,
                            PatOp::Elem | PatOp::All | PatOp::Ns | PatOp::Id | PatOp::Key
                        ) {
                            outcome = Outcome::Rollback;
                            break;
                        }
                    }
                    if is_root_or_ns(tree, node) {
                        outcome = Outcome::Rollback;
                        break;
                    }
                    node = match tree.parent(node) {
                        Some(p) => p,
                        None => {
                            outcome = Outcome::Rollback;
                            break;
                        }
                    };
                    if next.op != PatOp::Elem && next.op != PatOp::All {
                        // NS / ID / KEY ancestor: push (i, node) and let the NEXT step
                        // test the parent against it via the default case (:1042-1045).
                        // sel is NOT assigned here — the C has no `sel = step` on this
                        // path; the next iteration's top-of-loop sets it.
                        states.push((i, node));
                        i += 1;
                    } else {
                        // ELEM / ALL ancestor: advance past the peeked step (:1046-1047).
                        i += 1;
                        sel = Some(next);
                        if next.value.is_none() {
                            // value-less ancestor target (`*` / `node()`): any element
                            // parent works (:1048-1051).
                            states.push((i - 1, node));
                            i += 1;
                        } else {
                            // named-ancestor upward walk (:1052-1070)
                            let mut cur = node;
                            let mut found_anc = None;
                            loop {
                                let wanted = next.value.as_ref();
                                if tree.kind(cur) == Kind::Element
                                    && wanted.is_some_and(|name| tree.name_eq(cur, name))
                                    && ancestor_ns_stop(tree, cur, &next.value2)
                                {
                                    found_anc = Some(cur);
                                    break;
                                }
                                match tree.parent(cur) {
                                    Some(p) => cur = p,
                                    None => break,
                                }
                            }
                            match found_anc {
                                Some(a) => {
                                    node = a;
                                    states.push((i - 1, a));
                                    i += 1;
                                }
                                None => {
                                    outcome = Outcome::Rollback;
                                    break;
                                }
                            }
                        }
                    }
                }
                PatOp::Predicate => {
                    // pattern.c:1072-1090
                    if comp.direct {
                        // EVERY failure — an XPath-engine error AND a
                        // registered function's TransformError — answers -1 and the
                        // walk continues (pattern.c:572-576; the run still fails
                        // through the state, transform.c:6171-6175).
                        let r = test_comp_match_direct(
                            tree,
                            comp,
                            match_node,
                            walk_node,
                            context_size,
                            proximity_position,
                            vars,
                            funcs,
                        );
                        outcome = Outcome::Exit(r);
                        break;
                    }
                    let sel_step = match sel {
                        Some(s) => s,
                        // sel == NULL → xsltTestPredicateMatch returns 0 → rollback.
                        None => {
                            outcome = Outcome::Rollback;
                            break;
                        }
                    };
                    match test_predicate_match_keys(
                        tree,
                        node,
                        step,
                        sel_step,
                        comp,
                        context_size,
                        proximity_position,
                        vars,
                        keys,
                        funcs,
                    ) {
                        Ok(true) => {
                            i += 1; // the C `break` → the for-loop's i++
                        }
                        Ok(false) => {
                            outcome = Outcome::Rollback;
                            break;
                        }
                        Err(e) => return Err(e),
                    }
                }
                _ => {
                    // default node-test case (pattern.c:1091-1094): only Yes proceeds;
                    // No AND Error (-1) roll back.
                    if test_step_match_keys(tree, node, step, keys) != StepMatch::Yes {
                        outcome = Outcome::Rollback;
                        break;
                    }
                    i += 1; // the C `break` → the for-loop's i++
                }
            }
        }
        match outcome {
            Outcome::Found | Outcome::Exhausted => return Ok(MatchResult::Yes),
            Outcome::Exit(r) => return Ok(r),
            Outcome::Rollback => match states.pop() {
                Some((si, sn)) => {
                    i = si;
                    node = sn;
                    continue 'restart;
                }
                None => return Ok(MatchResult::No),
            },
        }
    }
}

/// `xsltTestCompMatchList` (pattern.c:1131-1145): test whether `node` matches ANY
/// pattern in the list. libxslt's callers (numbers.c:588/634/690, xsl:number)
/// pass a NULL mode / modeURI, so only mode-less patterns match; the first `1` wins,
/// else `0`. An eval failure propagates as `Err` (XSLT_STATE_STOPPED).
///
/// `vars` — xsl:number's count/from patterns allow variable references
/// (numbers.c:850, bug-214); the runtime passes the transform's resolver there.
pub fn test_comp_match_list(
    tree: &dyn Tree,
    node: NodeId,
    comps: &[CompiledPattern],
    context_size: usize,
    proximity_position: usize,
    vars: Option<&dyn VarResolver>,
) -> Result<MatchResult, EvalError> {
    // No key resolver: a KEY step never matches (xsl:number's level
    // walks pass the transform's resolver via test_comp_match_list_keys). No
    // function resolver either (the runtime passes CtxtFns through
    // the _keys variant). The walk_node pin is moot without a
    // resolver, so the candidate is passed.
    test_comp_match_list_keys(
        tree,
        node,
        node,
        comps,
        context_size,
        proximity_position,
        vars,
        None,
        None,
    )
}

/// [`test_comp_match_list`] with the key-table resolver and the
/// function resolver. `walk_node` — xsl:number's level walks
/// pass the number's CONTEXT node there (numbers.c never moves `tctxt->node`,
/// so a `current()` inside a count/from DIRECT pattern answers it).
#[allow(clippy::too_many_arguments)]
pub fn test_comp_match_list_keys(
    tree: &dyn Tree,
    node: NodeId,
    walk_node: NodeId,
    comps: &[CompiledPattern],
    context_size: usize,
    proximity_position: usize,
    vars: Option<&dyn VarResolver>,
    keys: Option<&dyn KeyResolver>,
    funcs: Option<&dyn FnResolver>,
) -> Result<MatchResult, EvalError> {
    for comp in comps {
        let r = test_comp_match_keys(
            tree,
            comp,
            node,
            walk_node,
            None,
            None,
            context_size,
            proximity_position,
            vars,
            keys,
            funcs,
        )?;
        if r == MatchResult::Yes {
            return Ok(MatchResult::Yes);
        }
    }
    Ok(MatchResult::No)
}

/// The PARENT step's namespace test (pattern.c:1007-1016) — the STANDARD (symmetric)
/// test, unlike [`ancestor_ns_stop`]: an unbound node needs an unbound pattern and a
/// bound node needs a bound pattern with the same URI. Dead for compiled patterns
/// (PARENT always carries value None), ported for fidelity.
fn parent_ns_ok(tree: &dyn Tree, node: NodeId, value2: &Option<String>) -> bool {
    if tree.ns_binding(node).is_none() {
        value2.is_none()
    } else {
        value2.as_ref().is_some_and(|v2| tree.is_bound_to(node, v2))
    }
}

#[cfg(test)]
mod tests;
