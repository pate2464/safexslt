//! Unit tests of `matcher.rs`.

use super::*;
use crate::pattern::PatOp;
use crate::tree::{Document, NodeKind};
use safexslt_xpath::eval::{FnState, MAX_RECURSION_DEPTH, PatternStopSink, XsltFunction};
use safexslt_xpath::value::NodeRef;
use std::cell::RefCell;

/// A fixture holding every node kind the matcher tests, plus the ids each test
/// needs. Layout:
///
/// ```text
/// <doc isbn="111" id="d1">          <- no namespace, id registered
///   <p:book>                        <- ns urn:p
///     <p:isbn>222</p:isbn>          <- attr ns urn:p
///   </p:book>
///   hello<!--note--><?pi-target data?>
/// </doc>
/// < foo/>                           <- element whose name starts with a space
/// ```
struct Fixture {
    doc: Document,
    root: NodeId,
    docel: NodeId,
    isbn: NodeId,
    book: NodeId,
    isbn_p: NodeId,
    text: NodeId,
    comment: NodeId,
    pi: NodeId,
    spacey: NodeId,
}

fn fixture() -> Fixture {
    let mut doc = Document::new();
    let root = doc.root();
    let docel = doc.new_element(root, "doc");
    let isbn = doc.set_attribute(docel, "isbn", "111");
    let id_attr = doc.set_attribute(docel, "id", "d1");
    doc.add_id("d1", id_attr);
    let p = doc.add_namespace(docel, "p", "urn:p");
    let book = doc.new_element(docel, "book");
    doc.set_namespace(book, Some(p));
    let isbn_p = doc.set_attribute(book, "isbn", "222");
    doc.set_namespace(isbn_p, Some(p));
    let text = doc.push_text(docel, "hello");
    let comment = doc.push_comment(docel, "note");
    let pi = doc.push_pi(docel, "pi-target", Some("data"));
    let spacey = doc.new_element(root, " foo");
    Fixture {
        doc,
        root,
        docel,
        isbn,
        book,
        isbn_p,
        text,
        comment,
        pi,
        spacey,
    }
}

fn step(op: PatOp, value: Option<&str>, value2: Option<&str>) -> PatStep {
    PatStep {
        op,
        value: value.map(str::to_string),
        value2: value2.map(str::to_string),
        predicate: None,
        depth: 0,
    }
}

#[test]
fn root_op() {
    let f = fixture();
    // the document root matches
    assert_eq!(
        test_step_match(&f.doc, f.root, &step(PatOp::Root, None, None)),
        StepMatch::Yes
    );
    // a normal element does not
    assert_eq!(
        test_step_match(&f.doc, f.docel, &step(PatOp::Root, None, None)),
        StepMatch::No
    );
    // an element whose name starts with a space does (libxml2 edge case)
    assert_eq!(
        test_step_match(&f.doc, f.spacey, &step(PatOp::Root, None, None)),
        StepMatch::Yes
    );
    // non-elements do not
    assert_eq!(
        test_step_match(&f.doc, f.text, &step(PatOp::Root, None, None)),
        StepMatch::No
    );
    assert_eq!(
        test_step_match(&f.doc, f.isbn, &step(PatOp::Root, None, None)),
        StepMatch::No
    );
}

#[test]
fn elem_op() {
    let f = fixture();
    // value == NULL matches any element
    assert_eq!(
        test_step_match(&f.doc, f.docel, &step(PatOp::Elem, None, None)),
        StepMatch::Yes
    );
    assert_eq!(
        test_step_match(&f.doc, f.book, &step(PatOp::Elem, None, None)),
        StepMatch::Yes
    );
    // non-element never matches
    assert_eq!(
        test_step_match(&f.doc, f.root, &step(PatOp::Elem, None, None)),
        StepMatch::No
    );
    assert_eq!(
        test_step_match(&f.doc, f.text, &step(PatOp::Elem, Some("x"), None)),
        StepMatch::No
    );
    // name match, no namespace on either side
    assert_eq!(
        test_step_match(&f.doc, f.docel, &step(PatOp::Elem, Some("doc"), None)),
        StepMatch::Yes
    );
    // name mismatch
    assert_eq!(
        test_step_match(&f.doc, f.docel, &step(PatOp::Elem, Some("book"), None)),
        StepMatch::No
    );
    // unbound element + bound pattern (value2 set) → no
    assert_eq!(
        test_step_match(
            &f.doc,
            f.docel,
            &step(PatOp::Elem, Some("doc"), Some("urn:p"))
        ),
        StepMatch::No
    );
    // bound element + unbound pattern (value2 None) → no
    assert_eq!(
        test_step_match(&f.doc, f.book, &step(PatOp::Elem, Some("book"), None)),
        StepMatch::No
    );
    // bound element + matching URI → yes
    assert_eq!(
        test_step_match(
            &f.doc,
            f.book,
            &step(PatOp::Elem, Some("book"), Some("urn:p"))
        ),
        StepMatch::Yes
    );
    // bound element + wrong URI → no
    assert_eq!(
        test_step_match(
            &f.doc,
            f.book,
            &step(PatOp::Elem, Some("book"), Some("urn:x"))
        ),
        StepMatch::No
    );
}

#[test]
fn attr_op() {
    let f = fixture();
    // unbound attribute, unbound pattern
    assert_eq!(
        test_step_match(&f.doc, f.isbn, &step(PatOp::Attr, Some("isbn"), None)),
        StepMatch::Yes
    );
    // non-attribute never matches
    assert_eq!(
        test_step_match(&f.doc, f.docel, &step(PatOp::Attr, None, None)),
        StepMatch::No
    );
    // name mismatch
    assert_eq!(
        test_step_match(&f.doc, f.isbn, &step(PatOp::Attr, Some("nope"), None)),
        StepMatch::No
    );
    // unbound attribute + bound pattern → no
    assert_eq!(
        test_step_match(
            &f.doc,
            f.isbn,
            &step(PatOp::Attr, Some("isbn"), Some("urn:p"))
        ),
        StepMatch::No
    );
    // ATTR quirk (pattern.c:679): a namespace-bound attribute still matches an
    // unbound pattern (value2 None) because the `else if` arm is skipped.
    assert_eq!(
        test_step_match(&f.doc, f.isbn_p, &step(PatOp::Attr, Some("isbn"), None)),
        StepMatch::Yes
    );
    // bound attribute + matching URI → yes
    assert_eq!(
        test_step_match(
            &f.doc,
            f.isbn_p,
            &step(PatOp::Attr, Some("isbn"), Some("urn:p"))
        ),
        StepMatch::Yes
    );
    // bound attribute + wrong URI → no
    assert_eq!(
        test_step_match(
            &f.doc,
            f.isbn_p,
            &step(PatOp::Attr, Some("isbn"), Some("urn:x"))
        ),
        StepMatch::No
    );
}

#[test]
fn id_op() {
    let f = fixture();
    // registered ID on its carrying element
    assert_eq!(
        test_step_match(&f.doc, f.docel, &step(PatOp::Id, Some("d1"), None)),
        StepMatch::Yes
    );
    // same ID tested against a different element → parent mismatch → no
    assert_eq!(
        test_step_match(&f.doc, f.book, &step(PatOp::Id, Some("d1"), None)),
        StepMatch::No
    );
    // unregistered ID → no
    assert_eq!(
        test_step_match(&f.doc, f.docel, &step(PatOp::Id, Some("d99"), None)),
        StepMatch::No
    );
    // NULL value → no (xmlGetID returns NULL)
    assert_eq!(
        test_step_match(&f.doc, f.docel, &step(PatOp::Id, None, None)),
        StepMatch::No
    );
    // non-element → no
    assert_eq!(
        test_step_match(&f.doc, f.text, &step(PatOp::Id, Some("d1"), None)),
        StepMatch::No
    );
}

/// A stub key resolver for the tests: one key "k" (no URI) holding
/// `docel` at value "v", plus a PREFIXED declaration ("p:k", urn:p) at the
/// same value — the KEY step must not find the latter (the value3-NULL
/// quirk).
struct StubKeys {
    lists: Vec<(String, Option<String>, String, Vec<NodeId>)>,
}

impl KeyResolver for StubKeys {
    fn get_key(
        &self,
        name: &str,
        name_uri: Option<&str>,
        value: &str,
    ) -> Result<Option<Vec<NodeId>>, EvalError> {
        Ok(self
            .lists
            .iter()
            .find(|(n, u, v, _)| n == name && u.as_deref() == name_uri && v == value)
            .map(|(_, _, _, list)| list.clone()))
    }
    fn node_has_key(&self, _node: NodeId) -> bool {
        false
    }
    fn has_templ_key_patterns(&self) -> bool {
        true
    }
    fn keys_pending(&self) -> bool {
        false
    }
    fn compute_all_keys(&self, _node: NodeId) -> Result<bool, EvalError> {
        Ok(true)
    }
}

#[test]
fn key_op_never_matches_without_keys() {
    let f = fixture();
    // no key resolver → xsltGetKey returns NULL → no match (keys.c:464-475)
    assert_eq!(
        test_step_match(&f.doc, f.docel, &step(PatOp::Key, Some("k"), Some("v"))),
        StepMatch::No
    );
}

#[test]
fn key_step_matches_through_resolver() {
    let f = fixture();
    let stub = StubKeys {
        lists: vec![
            ("k".into(), None, "v".into(), vec![f.docel]),
            // a prefixed declaration — the KEY step looks up ("p:k", NULL),
            // so it must NOT match (pattern.c:322 value3=NULL)
            (
                "p:k".into(),
                Some("urn:p".into()),
                "v".into(),
                vec![f.docel],
            ),
        ],
    };
    let in_key = step(PatOp::Key, Some("k"), Some("v"));
    assert_eq!(
        test_step_match_keys(&f.doc, f.docel, &in_key, Some(&stub)),
        StepMatch::Yes
    );
    // a node the key does not hold
    assert_eq!(
        test_step_match_keys(&f.doc, f.book, &in_key, Some(&stub)),
        StepMatch::No
    );
    // an unknown key name → None → No
    let unknown = step(PatOp::Key, Some("nope"), Some("v"));
    assert_eq!(
        test_step_match_keys(&f.doc, f.docel, &unknown, Some(&stub)),
        StepMatch::No
    );
    // the value3-NULL quirk: the prefixed name is looked up with URI NULL
    let prefixed = step(PatOp::Key, Some("p:k"), Some("v"));
    assert_eq!(
        test_step_match_keys(&f.doc, f.docel, &prefixed, Some(&stub)),
        StepMatch::No
    );
    // a missing value (value2 None) → NULL list → No (defensive)
    let novalue = step(PatOp::Key, Some("k"), None);
    assert_eq!(
        test_step_match_keys(&f.doc, f.docel, &novalue, Some(&stub)),
        StepMatch::No
    );
}

#[test]
fn key_step_mid_walk_matches_parent() {
    // P3/P3b shape: key('k','lookup')/span — the KEY step is tested against
    // the PARENT while walking the reversed step list. ONE document holds
    // both cases: standalone test Documents collide on NodeId (every doc is
    // DocId 0), so a second document's div would compare equal to the
    // first's in the stub's list.
    let doc = src("<r><div id='lookup'><span/></div><div id='other'><span/></div></r>");
    let stub = StubKeys {
        lists: vec![(
            "k".into(),
            None,
            "lookup".into(),
            vec![find_el(&doc, "div")],
        )],
    };
    let p = comp("key('k','lookup')/span");
    let spans = find_els(&doc, "span");
    assert_eq!(
        test_comp_match_keys(
            &doc,
            &p,
            spans[0],
            spans[0],
            None,
            None,
            1,
            1,
            None,
            Some(&stub),
            None
        )
        .unwrap(),
        MatchResult::Yes
    );
    // P3b: the second span's parent is not in the key
    assert_eq!(
        test_comp_match_keys(
            &doc,
            &p,
            spans[1],
            spans[1],
            None,
            None,
            1,
            1,
            None,
            Some(&stub),
            None
        )
        .unwrap(),
        MatchResult::No
    );
    // and without the resolver the same pattern never matches
    assert_eq!(
        test_comp_match(&doc, &p, spans[0], None, None, 1, 1, None).unwrap(),
        MatchResult::No
    );
}

// ======================================================================
// The function resolver in predicate / direct evaluation
// ======================================================================

/// Stub XSLT function objects for the tests — the same
/// field-per-function shape as the runtime's CtxtFns (a FnResolver lookup
/// hands back a REFERENCE, so the function objects are fields).
struct StubKeyFn {
    nodes: Vec<NodeId>,
}

impl XsltFunction for StubKeyFn {
    fn call(
        &self,
        _tree: &dyn Tree,
        _state: &FnState,
        _args: &[Value],
    ) -> Result<Value, EvalError> {
        Ok(Value::Nodes(self.nodes.clone()))
    }
}

struct StubGenIdFn {
    id: String,
}

impl XsltFunction for StubGenIdFn {
    fn call(
        &self,
        _tree: &dyn Tree,
        _state: &FnState,
        _args: &[Value],
    ) -> Result<Value, EvalError> {
        Ok(Value::Str(self.id.clone()))
    }
}

struct StubFns {
    key: StubKeyFn,
    genid: StubGenIdFn,
}

impl FnResolver for StubFns {
    fn lookup(&self, local: &str, ns_uri: Option<&str>) -> Option<&dyn XsltFunction> {
        if ns_uri.is_none() {
            match local {
                "key" => return Some(&self.key),
                "generate-id" => return Some(&self.genid),
                _ => {}
            }
        }
        None
    }
}

#[test]
fn predicate_functions_resolve_through_resolver() {
    // key()/generate-id() inside a match
    // PREDICATE resolve through the FnResolver — the oracle evaluates the
    // predicate through the transform's xpathCtxt (templates.c:80), whose
    // function hash carries the XSLT registrations. Without a resolver they
    // raise UnknownFunction; nowthat is a NON-match (the
    // walk continues, the STOPPED state travels through the PatternStopSink),
    // not an Err. Probe G3: the oracle still FAILS on an unknown function.
    let doc = src("<r><i n='1'/><i n='2'/></r>");
    let is = find_els(&doc, "i");
    let stub = StubFns {
        key: StubKeyFn { nodes: vec![is[0]] },
        genid: StubGenIdFn { id: "X".into() },
    };
    // P5 shape: key('k','1') as a bare predicate — the stub's node-set is
    // non-empty for EVERY candidate (the key does not depend on it), so
    // both i's match (oracle: PREDPRED).
    let p = comp("i[key('k','1')]");
    assert!(!p.direct);
    for node in &is {
        assert_eq!(
            test_comp_match_keys(
                &doc,
                &p,
                *node,
                *node,
                None,
                None,
                1,
                1,
                None,
                None,
                Some(&stub)
            )
            .unwrap(),
            MatchResult::Yes
        );
    }
    // G1 shape (bug-166): generate-id() inside the predicate — the stub
    // returns a constant, so the comparison is true for both candidates.
    let g = comp("i[generate-id()='X']");
    for node in &is {
        assert_eq!(
            test_comp_match_keys(
                &doc,
                &g,
                *node,
                *node,
                None,
                None,
                1,
                1,
                None,
                None,
                Some(&stub)
            )
            .unwrap(),
            MatchResult::Yes
        );
    }
    // without the resolver: UnknownFunction → a NON-match,
    // not an Err — the walk continues and the STOPPED state is raised
    // through the PatternStopSink, which this resolver-less call lacks.
    assert_eq!(
        test_comp_match_keys(&doc, &p, is[0], is[0], None, None, 1, 1, None, None, None).unwrap(),
        MatchResult::No
    );
}

#[test]
fn direct_path_functions_resolve_through_resolver() {
    // G4/G5: the DIRECT whole-document re-evaluation resolves registered
    // functions too (same xpathCtxt, pattern.c:565); an eval failure there
    // is MatchResult::Error (-1), NOT Err — the direct path never stops.
    let doc = src("<r><i/><i/></r>");
    let is = find_els(&doc, "i");
    let stub = StubFns {
        key: StubKeyFn { nodes: vec![is[0]] },
        genid: StubGenIdFn { id: "X".into() },
    };
    let p = comp("i[generate-id()][generate-id()]");
    assert!(p.direct);
    for node in &is {
        assert_eq!(
            test_comp_match_keys(
                &doc,
                &p,
                *node,
                *node,
                None,
                None,
                1,
                1,
                None,
                None,
                Some(&stub)
            )
            .unwrap(),
            MatchResult::Yes
        );
    }
    // without the resolver → Error (-1), not Err.
    for node in &is {
        assert_eq!(
            test_comp_match_keys(&doc, &p, *node, *node, None, None, 1, 1, None, None, None)
                .unwrap(),
            MatchResult::Error
        );
    }
}

/// A registered function that RAISES a configurable [`EvalError`] — this code
/// needs the DIRECT path to tell libxslt's `xsltTransformError` sites apart
/// from the XPath engine's own failures.
struct StubRaiseFn {
    msg: String,
    transform: bool,
}

impl XsltFunction for StubRaiseFn {
    fn call(
        &self,
        _tree: &dyn Tree,
        _state: &FnState,
        _args: &[Value],
    ) -> Result<Value, EvalError> {
        if self.transform {
            Err(EvalError::TransformError(self.msg.clone()))
        } else {
            Err(EvalError::InvalidArity)
        }
    }
}

struct StubRaiseFns {
    f: StubRaiseFn,
}

impl FnResolver for StubRaiseFns {
    fn lookup(&self, local: &str, ns_uri: Option<&str>) -> Option<&dyn XsltFunction> {
        if ns_uri.is_none() && local == "raise" {
            return Some(&self.f);
        }
        None
    }
}

#[test]
fn direct_path_transform_error_answers_minus_one_like_any_other_failure() {
    // (was `direct_path_transform_error_propagates`, which locked The marker): a registered
    // function's xsltTransformError sets ctxt->state = XSLT_STATE_ERROR (xsltutils.c:770-772), but
    // xsltTestCompMatchDirect answers -1 for ANY failed xmlXPathEval (pattern.c:572-576) and
    // xsltGetTemplate only stops on `== 1` (:2342-2350) — so `a[key()][1]` misses and the WALK goes
    // on, logging one pair PER CANDIDATE. Answers TWO pairs at rc 9 with empty stdout. The run
    // still fails, through the state (transform.c:6171-6175), which `apply_stylesheet_with_opts`'s
    // final arm reads — `runtime::current_with_an_argument_fails_the_transform` pins it.
    let doc = src("<r><i/></r>");
    let is = find_els(&doc, "i");
    let stub = StubRaiseFns {
        f: StubRaiseFn {
            msg: "boom".into(),
            transform: true,
        },
    };
    let p = comp("i[raise()][1]");
    assert!(p.direct);
    assert_eq!(
        test_comp_match_keys(
            &doc,
            &p,
            is[0],
            is[0],
            None,
            None,
            1,
            1,
            None,
            None,
            Some(&stub)
        )
        .unwrap(),
        MatchResult::Error
    );
}

/// A [`PatternErrorSink`] that RECORDS the pair instead of
/// logging it, so the matcher's half of the road can be pinned without a
/// transform.
struct StubSink {
    seen: RefCell<Vec<(String, NodeId)>>,
}

impl PatternErrorSink for StubSink {
    fn log_pattern_error(&self, text: &str, owner: NodeRef) -> EvalError {
        self.seen.borrow_mut().push((text.to_string(), owner));
        EvalError::TransformError(text.to_string())
    }
}

/// A resolver that answers NO function but installs [`StubSink`].
struct StubSinkFns {
    sink: StubSink,
}

impl FnResolver for StubSinkFns {
    fn lookup(&self, local: &str, ns_uri: Option<&str>) -> Option<&dyn XsltFunction> {
        let _ = (local, ns_uri);
        None
    }

    fn pattern_error_sink(&self) -> Option<&dyn PatternErrorSink> {
        Some(&self.sink)
    }
}

#[test]
fn a_direct_pattern_logs_currents_arity_with_the_pattern_owner() {
    // functions.c:1061-1065 raises through `xsltTransformError(tctxt, NULL, NULL, …)`, whose
    // context line falls back to `ctxt->inst` (xsltutils.c:700-701); `xsltTestCompMatch` pinned
    // `inst` to `comp->node` around the whole match (pattern.c:977-979), so the pair's context
    // element is the pattern's OWNER and not the instruction being walked. The judge answers
    // `runtime error: … element template`.
    //
    // The answer is now -1, not an `Err`: the walk goes on and
    // the pair is logged once PER CANDIDATE (pattern.c:572-576 +
    // transform.c:5070-5101). ONE call here is ONE candidate.
    let doc = src("<r><i/></r>");
    let is = find_els(&doc, "i");
    let p = comp("i[1][current(1)]");
    assert!(p.direct);
    let fns = StubSinkFns {
        sink: StubSink {
            seen: RefCell::new(Vec::new()),
        },
    };
    assert_eq!(
        test_comp_match_keys(
            &doc,
            &p,
            is[0],
            is[0],
            None,
            None,
            1,
            1,
            None,
            None,
            Some(&fns)
        )
        .unwrap(),
        MatchResult::Error
    );
    let seen = fns.sink.seen.borrow();
    assert_eq!(seen.len(), 1, "the arity line is logged once per candidate");
    assert_eq!(seen[0].0, "current() : function uses no argument");
    assert_eq!(seen[0].1, p.node, "the context element is comp->node");
}

#[test]
fn a_multi_candidate_direct_pattern_logs_one_pair_per_candidate() {
    // The count the walk's continuation answers: libxslt's `xsltApplyTemplates` per-node loop
    // (transform.c:5070-5101) has NO state check, so EVERY candidate re-evaluates the pattern and
    // logs its own pair. Nodes) answers THREE pairs. Here the resolver is asked once per call, so
    // three calls answer three lines — the same rule the runtime probe measures end to end.
    let doc = src("<r><a>1</a><a>2</a><a>3</a></r>");
    let els = find_els(&doc, "a");
    let r = find_el(&doc, "r");
    let p = comp("a[1][current(1)]");
    assert!(p.direct);
    let fns = StubSinkFns {
        sink: StubSink {
            seen: RefCell::new(Vec::new()),
        },
    };
    for a in els {
        assert_eq!(
            test_comp_match_keys(&doc, &p, a, r, None, None, 1, 1, None, None, Some(&fns)).unwrap(),
            MatchResult::Error
        );
    }
    assert_eq!(
        fns.sink.seen.borrow().len(),
        3,
        "one pair per candidate, not one per pattern"
    );
}

/// A [`PatternStopSink`] that RECORDS the failed predicate's
/// error instead of logging it, so the matcher's PREDICATE road can be pinned
/// without a transform.
struct StubStopSink {
    seen: RefCell<Vec<EvalError>>,
}

impl PatternStopSink for StubStopSink {
    fn note_pattern_stop(&self, err: &EvalError) {
        self.seen.borrow_mut().push(err.clone());
    }

    fn note_pattern_error(&self, _: &EvalError) {
        unreachable!("only a pattern evaluated as a whole reports this way");
    }
}

/// A resolver that answers NO function but installs [`StubStopSink`], so a
/// predicate whose evaluation fails reports through it.
struct StubStopFns {
    sink: StubStopSink,
}

impl FnResolver for StubStopFns {
    fn lookup(&self, local: &str, ns_uri: Option<&str>) -> Option<&dyn XsltFunction> {
        let _ = (local, ns_uri);
        None
    }

    fn pattern_stop_sink(&self) -> Option<&dyn PatternStopSink> {
        Some(&self.sink)
    }
}

#[test]
fn a_predicate_eval_failure_is_a_non_match_and_reports_through_the_stop_sink() {
    // templates.c:93-100: a NULL eval in a match PREDICATE sets `ctxt->state = XSLT_STATE_STOPPED`
    // and returns 0, so the predicate is a NON-match and the per-candidate walk CONTINUES;
    // libxml2's engine lines and the STOPPED state travel through the PatternStopSink, once per
    // candidate. Measures the pair count.
    let doc = src("<r><i n='1'/><i n='2'/></r>");
    let is = find_els(&doc, "i");
    let p = comp("i[nope()]");
    assert!(!p.direct);
    let fns = StubStopFns {
        sink: StubStopSink {
            seen: RefCell::new(Vec::new()),
        },
    };
    for node in &is {
        assert_eq!(
            test_comp_match_keys(
                &doc,
                &p,
                *node,
                *node,
                None,
                None,
                1,
                1,
                None,
                None,
                Some(&fns)
            )
            .unwrap(),
            MatchResult::No
        );
    }
    let seen = fns.sink.seen.borrow();
    assert_eq!(
        seen.len(),
        2,
        "one report per candidate, not one per pattern"
    );
    // the predicate is a FILTER, so the raise carries its stack record; the
    // CODE under it is the unknown function (unwrap_stack_left, eval.rs:797).
    assert!(matches!(
        seen[0].unwrap_stack_left(),
        EvalError::UnknownFunction(_)
    ));
}

#[test]
fn direct_path_other_eval_errors_stay_swallowed() {
    // The engine's own failures keep returning -1 and the walk CONTINUES
    // (pattern.c:572-576; probes D9-D13: unknown function, core arity, an
    // unbound prefix — all OK at the oracle, the template simply misses).
    let doc = src("<r><i/></r>");
    let is = find_els(&doc, "i");
    let stub = StubRaiseFns {
        f: StubRaiseFn {
            msg: "boom".into(),
            transform: false,
        },
    };
    let p = comp("i[raise()][1]");
    assert!(p.direct);
    assert_eq!(
        test_comp_match_keys(
            &doc,
            &p,
            is[0],
            is[0],
            None,
            None,
            1,
            1,
            None,
            None,
            Some(&stub)
        )
        .unwrap(),
        MatchResult::Error
    );
}

/// A resolver that registers no XSLT functions — the inner half of the pin tests ([`WalkPinnedFns`]
/// intercepts `current` before the
/// inner resolver is ever asked).
struct NoUserFns;

impl FnResolver for NoUserFns {
    fn lookup(&self, _local: &str, _ns_uri: Option<&str>) -> Option<&dyn XsltFunction> {
        None
    }
}

#[test]
fn direct_path_current_is_the_walk_node() {
    // xsltTestCompMatchDirect moves only
    // ctxt->xpathCtxt->node to the candidate (pattern.c:560-566), so
    // tctxt->node stays at the WALK's context node — the candidate's
    // PARENT in a default walk. Discriminator over <r><a>1</a><a>22</a></r>:
    // string-length(current())=3 holds only when current() is r ("122").
    let doc = src("<r><a>1</a><a>22</a></r>");
    let a = find_els(&doc, "a");
    let r = find_el(&doc, "r");
    let p = comp("a[1][string-length(current())=3]");
    assert!(p.direct);
    // a(1), walk node r → current() = "122" → the re-evaluation matches.
    assert_eq!(
        test_comp_match_keys(
            &doc,
            &p,
            a[0],
            r,
            None,
            None,
            1,
            1,
            None,
            None,
            Some(&NoUserFns)
        )
        .unwrap(),
        MatchResult::Yes
    );
    // a(2): position 2 fails the [1] predicate regardless of current().
    assert_eq!(
        test_comp_match_keys(
            &doc,
            &p,
            a[1],
            r,
            None,
            None,
            1,
            1,
            None,
            None,
            Some(&NoUserFns)
        )
        .unwrap(),
        MatchResult::No
    );
    // Control: walk node = the candidate itself → current() = "1" → no match.
    assert_eq!(
        test_comp_match_keys(
            &doc,
            &p,
            a[0],
            a[0],
            None,
            None,
            1,
            1,
            None,
            None,
            Some(&NoUserFns)
        )
        .unwrap(),
        MatchResult::No
    );
    // No resolver at all → current() raises UnknownFunction → Error (swallowed).
    assert_eq!(
        test_comp_match_keys(&doc, &p, a[0], r, None, None, 1, 1, None, None, None).unwrap(),
        MatchResult::Error
    );
}

#[test]
fn direct_path_current_with_an_argument_answers_minus_one() {
    // (was `…_fails_the_transform`, which locked the marker): WalkCurrentFn duplicates
    // CurrentFn's arity check
    // (functions.c:1061-1065), and `xsltTransformError` RAISES the state
    // (xsltutils.c:770-772) — but `xsltTestCompMatchDirect` still answers -1
    // (pattern.c:572-576) and `xsltGetTemplate` only stops on `== 1`
    // (:2342-2350), so the walk goes ON. The run fails through the STATE at
    // the end (transform.c:6171-6175), which
    // `runtime::current_with_an_argument_fails_the_transform` pins.
    let doc = src("<r><a/></r>");
    let a = find_els(&doc, "a");
    let r = find_el(&doc, "r");
    let p = comp("a[1][current(1)]");
    assert!(p.direct);
    assert_eq!(
        test_comp_match_keys(
            &doc,
            &p,
            a[0],
            r,
            None,
            None,
            1,
            1,
            None,
            None,
            Some(&NoUserFns)
        )
        .unwrap(),
        MatchResult::Error
    );
}

#[test]
fn ns_op() {
    let f = fixture();
    // unbound element + unbound pattern
    assert_eq!(
        test_step_match(&f.doc, f.docel, &step(PatOp::Ns, None, None)),
        StepMatch::Yes
    );
    // unbound element + bound pattern → no
    assert_eq!(
        test_step_match(&f.doc, f.docel, &step(PatOp::Ns, Some("urn:p"), None)),
        StepMatch::No
    );
    // bound element + unbound pattern → no
    assert_eq!(
        test_step_match(&f.doc, f.book, &step(PatOp::Ns, None, None)),
        StepMatch::No
    );
    // bound element + matching URI → yes
    assert_eq!(
        test_step_match(&f.doc, f.book, &step(PatOp::Ns, Some("urn:p"), None)),
        StepMatch::Yes
    );
    // bound element + wrong URI → no
    assert_eq!(
        test_step_match(&f.doc, f.book, &step(PatOp::Ns, Some("urn:x"), None)),
        StepMatch::No
    );
    // non-element → no
    assert_eq!(
        test_step_match(&f.doc, f.text, &step(PatOp::Ns, None, None)),
        StepMatch::No
    );
}

#[test]
fn all_op() {
    let f = fixture();
    assert_eq!(
        test_step_match(&f.doc, f.docel, &step(PatOp::All, None, None)),
        StepMatch::Yes
    );
    assert_eq!(
        test_step_match(&f.doc, f.root, &step(PatOp::All, None, None)),
        StepMatch::No
    );
    assert_eq!(
        test_step_match(&f.doc, f.isbn, &step(PatOp::All, None, None)),
        StepMatch::No
    );
    assert_eq!(
        test_step_match(&f.doc, f.text, &step(PatOp::All, None, None)),
        StepMatch::No
    );
}

#[test]
fn pi_op() {
    let f = fixture();
    // any PI
    assert_eq!(
        test_step_match(&f.doc, f.pi, &step(PatOp::Pi, None, None)),
        StepMatch::Yes
    );
    // matching target
    assert_eq!(
        test_step_match(&f.doc, f.pi, &step(PatOp::Pi, Some("pi-target"), None)),
        StepMatch::Yes
    );
    // wrong target
    assert_eq!(
        test_step_match(&f.doc, f.pi, &step(PatOp::Pi, Some("other"), None)),
        StepMatch::No
    );
    // non-PI
    assert_eq!(
        test_step_match(&f.doc, f.docel, &step(PatOp::Pi, None, None)),
        StepMatch::No
    );
}

#[test]
fn comment_and_text_ops() {
    let f = fixture();
    assert_eq!(
        test_step_match(&f.doc, f.comment, &step(PatOp::Comment, None, None)),
        StepMatch::Yes
    );
    assert_eq!(
        test_step_match(&f.doc, f.docel, &step(PatOp::Comment, None, None)),
        StepMatch::No
    );
    assert_eq!(
        test_step_match(&f.doc, f.text, &step(PatOp::Text, None, None)),
        StepMatch::Yes
    );
    assert_eq!(
        test_step_match(&f.doc, f.docel, &step(PatOp::Text, None, None)),
        StepMatch::No
    );
    assert_eq!(
        test_step_match(&f.doc, f.pi, &step(PatOp::Text, None, None)),
        StepMatch::No
    );
}

#[test]
fn node_op() {
    let f = fixture();
    // element, text, comment, PI all match node()
    assert_eq!(
        test_step_match(&f.doc, f.docel, &step(PatOp::Node, None, None)),
        StepMatch::Yes
    );
    assert_eq!(
        test_step_match(&f.doc, f.text, &step(PatOp::Node, None, None)),
        StepMatch::Yes
    );
    assert_eq!(
        test_step_match(&f.doc, f.comment, &step(PatOp::Node, None, None)),
        StepMatch::Yes
    );
    assert_eq!(
        test_step_match(&f.doc, f.pi, &step(PatOp::Node, None, None)),
        StepMatch::Yes
    );
    // root, attribute do NOT match node()
    assert_eq!(
        test_step_match(&f.doc, f.root, &step(PatOp::Node, None, None)),
        StepMatch::No
    );
    assert_eq!(
        test_step_match(&f.doc, f.isbn, &step(PatOp::Node, None, None)),
        StepMatch::No
    );
}

#[test]
fn non_node_test_ops_are_errors() {
    let f = fixture();
    for op in [PatOp::End, PatOp::Parent, PatOp::Ancestor, PatOp::Predicate] {
        assert_eq!(
            test_step_match(&f.doc, f.docel, &step(op, None, None)),
            StepMatch::Error,
            "op {op:?} should be an error at the step level"
        );
    }
}

// ======================================================================
// The multi-step walk: test_comp_match / _list / predicate / direct
// ======================================================================

/// A minimal stylesheet with an `xsl:template` element — the namespace-resolution
/// context `compile_pattern` needs. The pattern TEXT is compiled against this; the
/// SOURCE document being matched is a separate tree.
fn xsl_tmpl() -> (Document, NodeId) {
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="x"/>
</xsl:stylesheet>
"#;
    let doc = crate::parse::parse(xsl.as_bytes()).unwrap();
    let tmpl = doc
        .document_order()
        .iter()
        .copied()
        .find(|&n| {
            doc.get(n).kind == NodeKind::Element
                && doc.get(n).name == "template"
                && doc.namespace_uri(n) == Some("http://www.w3.org/1999/XSL/Transform")
        })
        .expect("xsl:template element");
    (doc, tmpl)
}

/// Compile a single-alternative pattern (must succeed with exactly one).
fn comp(pattern: &str) -> crate::pattern::CompiledPattern {
    let (doc, tmpl) = xsl_tmpl();
    crate::pattern::compile_pattern(pattern, &doc, tmpl, true, None)
        .unwrap()
        .expect("compiled")
        .into_iter()
        .next()
        .expect("one alternative")
}

/// [`comp`] against a stylesheet whose `xsl:template` element ALSO carries
/// `decl` as an extra namespace declaration — the pattern's `ns_scope` is
/// then the element's own in-scope list.
fn comp_with(pattern: &str, decl: &str) -> crate::pattern::CompiledPattern {
    let xsl = format!(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="x" {decl}/>
</xsl:stylesheet>
"#
    );
    let doc = crate::parse::parse(xsl.as_bytes()).unwrap();
    let tmpl = doc
        .document_order()
        .iter()
        .copied()
        .find(|&n| {
            doc.get(n).kind == NodeKind::Element
                && doc.get(n).name == "template"
                && doc.namespace_uri(n) == Some("http://www.w3.org/1999/XSL/Transform")
        })
        .expect("template element");
    crate::pattern::compile_pattern(pattern, &doc, tmpl, true, None)
        .unwrap()
        .expect("compiled")
        .into_iter()
        .next()
        .expect("one alternative")
}

/// Parse a SOURCE document to match against.
fn src(xml: &str) -> Document {
    crate::parse::parse(xml.as_bytes()).unwrap()
}

/// The first element with local name `name`, in document order.
fn find_el(doc: &Document, name: &str) -> NodeId {
    doc.document_order()
        .iter()
        .copied()
        .find(|&n| doc.get(n).kind == NodeKind::Element && doc.get(n).name == name)
        .expect("element present")
}

/// All elements with local name `name`, in document order.
fn find_els(doc: &Document, name: &str) -> Vec<NodeId> {
    doc.document_order()
        .iter()
        .copied()
        .filter(|&n| doc.get(n).kind == NodeKind::Element && doc.get(n).name == name)
        .collect()
}

/// The `nth` attribute (0-based) of `elem`, in document order.
fn attr_at(doc: &Document, elem: NodeId, n: usize) -> NodeId {
    doc.attributes(elem)[n]
}

#[test]
fn single_element_step() {
    let doc = src("<r><foo/><bar/></r>");
    let p = comp("foo");
    // the foo element matches
    assert_eq!(
        test_comp_match(&doc, &p, find_el(&doc, "foo"), None, None, 1, 1, None).unwrap(),
        MatchResult::Yes
    );
    // a different element does not
    assert_eq!(
        test_comp_match(&doc, &p, find_el(&doc, "bar"), None, None, 1, 1, None).unwrap(),
        MatchResult::No
    );
    // the document root does not (not an element)
    assert_eq!(
        test_comp_match(&doc, &p, doc.root(), None, None, 1, 1, None).unwrap(),
        MatchResult::No
    );
}

#[test]
fn attribute_and_text_steps() {
    let doc = src("<r x=\"1\">hello</r>");
    let r = find_el(&doc, "r");
    // @x matches the attribute named x
    let px = comp("@x");
    let ax = attr_at(&doc, r, 0);
    assert_eq!(
        test_comp_match(&doc, &px, ax, None, None, 1, 1, None).unwrap(),
        MatchResult::Yes
    );
    // the element itself does not match @x
    assert_eq!(
        test_comp_match(&doc, &px, r, None, None, 1, 1, None).unwrap(),
        MatchResult::No
    );
    // text() matches the text node
    let pt = comp("text()");
    let text = doc
        .document_order()
        .iter()
        .copied()
        .find(|&n| doc.get(n).kind == NodeKind::Text);
    assert!(text.is_some());
    assert_eq!(
        test_comp_match(&doc, &pt, text.unwrap(), None, None, 1, 1, None).unwrap(),
        MatchResult::Yes
    );
    // but not the element
    assert_eq!(
        test_comp_match(&doc, &pt, r, None, None, 1, 1, None).unwrap(),
        MatchResult::No
    );
}

#[test]
fn position_predicates() {
    let doc = src("<r><a>1</a><a>2</a><a>3</a></r>");
    let a = find_els(&doc, "a");
    assert_eq!(a.len(), 3);

    // a[2] — bare number: true iff the number equals the proximity position
    let p2 = comp("a[2]");
    for (idx, node) in a.iter().enumerate() {
        let want = if idx == 1 {
            MatchResult::Yes
        } else {
            MatchResult::No
        };
        assert_eq!(
            test_comp_match(&doc, &p2, *node, None, None, 1, 1, None).unwrap(),
            want,
            "a[2] on child #{idx}"
        );
    }

    // a[position()=2] — explicit position()
    let pp = comp("a[position()=2]");
    for (idx, node) in a.iter().enumerate() {
        let want = if idx == 1 {
            MatchResult::Yes
        } else {
            MatchResult::No
        };
        assert_eq!(
            test_comp_match(&doc, &pp, *node, None, None, 1, 1, None).unwrap(),
            want,
            "a[position()=2] on child #{idx}"
        );
    }

    // a[last()] — last() is contextSize; true iff it equals the position
    let pl = comp("a[last()]");
    for (idx, node) in a.iter().enumerate() {
        let want = if idx == 2 {
            MatchResult::Yes
        } else {
            MatchResult::No
        };
        assert_eq!(
            test_comp_match(&doc, &pl, *node, None, None, 1, 1, None).unwrap(),
            want,
            "a[last()] on child #{idx}"
        );
    }

    // a[0] — never matches (no position is 0)
    let p0 = comp("a[0]");
    for node in &a {
        assert_eq!(
            test_comp_match(&doc, &p0, *node, None, None, 1, 1, None).unwrap(),
            MatchResult::No
        );
    }
}

#[test]
fn mixed_sibling_position_counts_only_matching() {
    // len counts every child; pos counts only those matching the node test.
    // <r><a/><b/><a/></r>: the 2nd `a` is at proximity 2 (of the a's) but the
    // children list has 3 entries, so contextSize = 3.
    let doc = src("<r><a/><b/><a/></r>");
    let a = find_els(&doc, "a");
    assert_eq!(a.len(), 2);
    // The `b` sibling is NOT counted, so the 2nd `a` sits at proximity 2 (of the
    // a's), not 3. a[2] matches it; a[3] would not.
    let p2 = comp("a[2]");
    assert_eq!(
        test_comp_match(&doc, &p2, a[1], None, None, 1, 1, None).unwrap(),
        MatchResult::Yes
    );
    // a[1] matches the FIRST a
    let p1 = comp("a[1]");
    assert_eq!(
        test_comp_match(&doc, &p1, a[0], None, None, 1, 1, None).unwrap(),
        MatchResult::Yes
    );
    // cross-checks: a[2] does NOT match the first a, a[1] does NOT match the 2nd
    assert_eq!(
        test_comp_match(&doc, &p2, a[0], None, None, 1, 1, None).unwrap(),
        MatchResult::No
    );
    assert_eq!(
        test_comp_match(&doc, &p1, a[1], None, None, 1, 1, None).unwrap(),
        MatchResult::No
    );
    // a[3] matches nothing (only 2 a's)
    let p3 = comp("a[3]");
    for node in &a {
        assert_eq!(
            test_comp_match(&doc, &p3, *node, None, None, 1, 1, None).unwrap(),
            MatchResult::No
        );
    }
}

#[test]
fn attribute_predicate_uses_stale_context() {
    // Attributes are not in the parent's children list, so the sibling-position
    // recomputation leaves pos == 0 and the predicate falls back to the caller's
    // stale contextSize / proximityPosition (transform.c:5081/5098 set those from
    // apply-templates). Probe s2/s3/s4 confirmed this.
    let doc = src("<r><a x=\"1\" y=\"2\"/></r>");
    let a = find_el(&doc, "a");
    let ax = attr_at(&doc, a, 0);
    let ay = attr_at(&doc, a, 1);

    // @*[2]: "2" == proximityPosition. With apply-templates over both attributes,
    // contextSize = 2 and proximityPosition is 1 for x, 2 for y.
    let p = comp("@*[2]");
    // x at stale proximity 1 → 2 != 1 → no match
    assert_eq!(
        test_comp_match(&doc, &p, ax, None, None, 2, 1, None).unwrap(),
        MatchResult::No
    );
    // y at stale proximity 2 → 2 == 2 → match
    assert_eq!(
        test_comp_match(&doc, &p, ay, None, None, 2, 2, None).unwrap(),
        MatchResult::Yes
    );

    // @*[last()]: last() = contextSize = 2; true iff 2 == proximityPosition.
    let pl = comp("@*[last()]");
    assert_eq!(
        test_comp_match(&doc, &pl, ax, None, None, 2, 1, None).unwrap(),
        MatchResult::No
    );
    assert_eq!(
        test_comp_match(&doc, &pl, ay, None, None, 2, 2, None).unwrap(),
        MatchResult::Yes
    );
}

#[test]
fn mode_filtering() {
    let doc = src("<r><foo/></r>");
    let foo = find_el(&doc, "foo");
    let mut p = comp("foo");
    p.mode = Some("m".to_string());

    // applied mode matches the pattern mode → walks and matches
    assert_eq!(
        test_comp_match(&doc, &p, foo, Some("m"), None, 1, 1, None).unwrap(),
        MatchResult::Yes
    );
    // applied mode None vs pattern mode Some → reject
    assert_eq!(
        test_comp_match(&doc, &p, foo, None, None, 1, 1, None).unwrap(),
        MatchResult::No
    );
    // different mode string → reject
    assert_eq!(
        test_comp_match(&doc, &p, foo, Some("other"), None, 1, 1, None).unwrap(),
        MatchResult::No
    );

    // modeURI filtering
    let mut q = comp("foo");
    q.mode_uri = Some("urn:m".to_string());
    assert_eq!(
        test_comp_match(&doc, &q, foo, None, Some("urn:m"), 1, 1, None).unwrap(),
        MatchResult::Yes
    );
    assert_eq!(
        test_comp_match(&doc, &q, foo, None, None, 1, 1, None).unwrap(),
        MatchResult::No
    );
    assert_eq!(
        test_comp_match(&doc, &q, foo, None, Some("urn:other"), 1, 1, None).unwrap(),
        MatchResult::No
    );
}

#[test]
fn ancestor_step() {
    // foo//bar → [Elem(bar), Ancestor, Elem(foo), End]
    let doc = src("<r><foo><bar/></foo></r>");
    let bar = find_el(&doc, "bar");
    let p = comp("foo//bar");
    // bar under foo matches
    assert_eq!(
        test_comp_match(&doc, &p, bar, None, None, 1, 1, None).unwrap(),
        MatchResult::Yes
    );

    // a bar NOT under any foo does not
    let doc2 = src("<r><bar/></r>");
    let bar2 = find_el(&doc2, "bar");
    assert_eq!(
        test_comp_match(&doc2, &p, bar2, None, None, 1, 1, None).unwrap(),
        MatchResult::No
    );

    // a deeper ancestor still matches: foo > mid > bar
    let doc3 = src("<r><foo><mid><bar/></mid></foo></r>");
    let bar3 = find_el(&doc3, "bar");
    assert_eq!(
        test_comp_match(&doc3, &p, bar3, None, None, 1, 1, None).unwrap(),
        MatchResult::Yes
    );
}

#[test]
fn absolute_parent_step() {
    // /foo → [Elem(foo), Parent, Root, End]
    let doc = src("<foo/>");
    let foo = find_el(&doc, "foo");
    let p = comp("/foo");
    assert_eq!(
        test_comp_match(&doc, &p, foo, None, None, 1, 1, None).unwrap(),
        MatchResult::Yes
    );
    // a foo nested deeper does NOT match /foo (its parent is not the root)
    let doc2 = src("<r><foo/></r>");
    let foo2 = find_el(&doc2, "foo");
    assert_eq!(
        test_comp_match(&doc2, &p, foo2, None, None, 1, 1, None).unwrap(),
        MatchResult::No
    );
}

#[test]
fn child_path_step() {
    // foo/bar → [Elem(bar), Parent, Elem(foo), End]
    let doc = src("<r><foo><bar/></foo><bar/></r>");
    let bars = find_els(&doc, "bar");
    assert_eq!(bars.len(), 2);
    let p = comp("foo/bar");
    // the bar inside foo matches
    let in_foo = bars[0];
    assert_eq!(
        test_comp_match(&doc, &p, in_foo, None, None, 1, 1, None).unwrap(),
        MatchResult::Yes
    );
    // the top-level bar (parent is r, not foo) does not
    let top = bars[1];
    assert_eq!(
        test_comp_match(&doc, &p, top, None, None, 1, 1, None).unwrap(),
        MatchResult::No
    );
}

#[test]
fn direct_consecutive_predicates() {
    // foo[1][1] → consecutive predicates → direct whole-document re-eval.
    let doc = src("<r><foo/><foo/></r>");
    let foos = find_els(&doc, "foo");
    let p = comp("foo[1][1]");
    assert!(p.direct, "foo[1][1] must compile to a direct pattern");
    // the FIRST foo is both 1st and 1st → in the node-set
    assert_eq!(
        test_comp_match(&doc, &p, foos[0], None, None, 1, 1, None).unwrap(),
        MatchResult::Yes
    );
    // the SECOND foo is not the 1st → not in the node-set
    assert_eq!(
        test_comp_match(&doc, &p, foos[1], None, None, 1, 1, None).unwrap(),
        MatchResult::No
    );

    // foo[1][2] → no foo is both 1st and 2nd → nothing matches
    let p2 = comp("foo[1][2]");
    assert!(p2.direct);
    for f in &foos {
        assert_eq!(
            test_comp_match(&doc, &p2, *f, None, None, 1, 1, None).unwrap(),
            MatchResult::No
        );
    }
}

#[test]
fn direct_eval_failure_is_error_not_stop() {
    // A direct pattern whose re-evaluation fails (undefined prefix) returns
    // MatchResult::Error (-1) WITHOUT stopping — probe d1-undef confirmed the
    // transform completes. Contrast the predicate path, which stops (Err).
    let doc = src("<r><a/><a/></r>");
    let a = find_els(&doc, "a");
    let p = comp("a[1][q:b]"); // consecutive predicates → direct
    assert!(p.direct);
    assert_eq!(
        test_comp_match(&doc, &p, a[0], None, None, 1, 1, None).unwrap(),
        MatchResult::Error
    );
}

#[test]
fn predicate_eval_failure_answers_no() {
    // A NON-direct predicate that fails to evaluate
    // (undefined prefix) is a NON-match: `test_comp_match` answers
    // MatchResult::No and the per-candidate walk CONTINUES. libxslt's
    // XSLT_STATE_STOPPED (templates.c:98) is raised through the xpath crate's
    // PatternStopSink — which this resolver-less call does not carry — NOT
    // returned as an Err. Contrast the DIRECT path, which answers
    // MatchResult::Error without stopping (`direct_eval_failure_is_error_not_stop`).
    let doc = src("<r><a/></r>");
    let a = find_el(&doc, "a");
    let p = comp("a[q:b]"); // single predicate → not direct
    assert!(!p.direct);
    assert_eq!(
        test_comp_match(&doc, &p, a, None, None, 1, 1, None).unwrap(),
        MatchResult::No
    );
}

#[test]
fn comp_match_list_first_yes_wins() {
    let doc = src("<r><foo/></r>");
    let foo = find_el(&doc, "foo");
    let p_foo = comp("foo");
    let p_bar = comp("bar");
    // foo is in the list → Yes
    assert_eq!(
        test_comp_match_list(&doc, foo, &[p_foo.clone(), p_bar.clone()], 1, 1, None).unwrap(),
        MatchResult::Yes
    );
    // neither matches → No
    let p_baz = comp("baz");
    assert_eq!(
        test_comp_match_list(&doc, foo, std::slice::from_ref(&p_baz), 1, 1, None).unwrap(),
        MatchResult::No
    );
    // the list passes mode = None internally: a mode-carrying pattern never
    // matches through the list (numbers.c callers pass NULL mode).
    let mut p_mode = comp("foo");
    p_mode.mode = Some("m".to_string());
    assert_eq!(
        test_comp_match_list(&doc, foo, &[p_mode], 1, 1, None).unwrap(),
        MatchResult::No
    );
}

// --- The pattern's own ns scope around a predicate eval -------

/// One logged [`FnResolver::swap_ns_scope`] argument, as owned pairs
/// (`None` = the restore call, which carries the caller's previous list).
type ScopeLog = Vec<Option<Vec<(String, String)>>>;

/// A resolver that logs every [`FnResolver::swap_ns_scope`] call, so the
/// install/restore pair can be checked without a whole transform.
struct ScopeSpy {
    key: StubKeyFn,
    log: std::cell::RefCell<ScopeLog>,
}

impl FnResolver for ScopeSpy {
    fn lookup(&self, local: &str, ns_uri: Option<&str>) -> Option<&dyn XsltFunction> {
        if ns_uri.is_none() && local == "key" {
            return Some(&self.key);
        }
        None
    }

    fn swap_ns_scope(&self, scope: Option<NsScope>) -> Option<NsScope> {
        self.log.borrow_mut().push(scope.map(|s| {
            s.iter()
                .map(|(p, href)| (p.clone(), href.clone()))
                .collect()
        }));
        None
    }
}

#[test]
fn with_pattern_scope_installs_then_restores() {
    // templates.c:81-84 / pattern.c:563-566 — `comp->nsList` goes in before
    // the predicate eval and the caller's list comes back out after it.
    let doc = src("<r><i n='1'/></r>");
    let spy = ScopeSpy {
        key: StubKeyFn {
            nodes: find_els(&doc, "i"),
        },
        log: std::cell::RefCell::new(Vec::new()),
    };
    let scope: NsScope = Arc::from(vec![("p".to_string(), "urn:site".to_string())]);
    assert_eq!(
        with_pattern_scope(Some(&spy), &scope, NodeId::primary(0), || 7),
        7
    );
    assert_eq!(
        *spy.log.borrow(),
        vec![Some(vec![("p".to_string(), "urn:site".to_string())]), None,]
    );
}

#[test]
fn without_a_resolver_the_scope_is_not_installed() {
    // The resolver-less wrappers pass None: nothing is
    // swapped, so the resolver keeps whatever scope the caller had.
    let scope: NsScope = Arc::from(vec![("p".to_string(), "urn:site".to_string())]);
    assert_eq!(
        with_pattern_scope(None, &scope, NodeId::primary(0), || 3),
        3
    );
}

/// A predicate's prefix resolves against the PATTERN's OWN
/// in-scope list (`comp->nsList`, pattern.c:1895) — there is no
/// caller-supplied table any more, because libxslt's `nsHash` fallback is
/// dead code. A prefix declared on a SIBLING template (never an
/// ancestor of the pattern's element) is therefore unbound: the oracle
/// fails the run. Locked by `tests/cases/pattern-sib-decl/`.
#[test]
fn predicate_prefix_resolves_from_the_patterns_own_scope() {
    let doc = src(r#"<r><a><b xmlns="urn:my">B</b></a></r>"#);
    let a = find_el(&doc, "a");
    // Declared on the OWNING element → in scope → the predicate matches.
    let p = comp_with("a[my:b]", r#"xmlns:my="urn:my""#);
    assert_eq!(
        test_comp_match(&doc, &p, a, None, None, 1, 1, None).unwrap(),
        MatchResult::Yes
    );
    // Not declared on the pattern's element → unbound → the predicate fails
    // to EVALUATE. Nowthat is a NON-match (the walk
    // continues), and libxslt's XSLT_STATE_STOPPED (templates.c:96-99) is
    // raised through the PatternStopSink — which this resolver-less call does
    // not carry — so the matcher answers No, not Err.
    let q = comp_with("a[my:b]", "");
    assert_eq!(
        test_comp_match(&doc, &q, a, None, None, 1, 1, None).unwrap(),
        MatchResult::No
    );
}

/// The DIRECT path SWALLOWS the very same unbound-prefix engine error —
/// `xsltTestCompMatchDirect` returns -1 without touching the state
/// (pattern.c:568-571), so the transform carries on and prints the
/// built-in rules' result. Locked by `tests/cases/pattern-sib-decl-direct/`
/// (the oracle succeeds with `<out>C</out>` where the predicate path fails).
#[test]
fn direct_path_swallows_an_unbound_prefix() {
    let doc = src(r#"<r><a><b xmlns="urn:my">B</b></a></r>"#);
    let a = find_el(&doc, "a");
    let p = comp_with("a[my:b][1]", "");
    assert_eq!(
        test_comp_match(&doc, &p, a, None, None, 1, 1, None).unwrap(),
        MatchResult::Error
    );
    // In scope → the re-evaluation matches the candidate.
    let q = comp_with("a[my:b][1]", r#"xmlns:my="urn:my""#);
    assert_eq!(
        test_comp_match(&doc, &q, a, None, None, 1, 1, None).unwrap(),
        MatchResult::Yes
    );
}

/// [`CompNs`] answers from the list only, innermost declaration first —
/// the same rule as [`crate::runtime::SiteNs`], and the `xml` prefix is
/// special-cased by the evaluator before it ever gets here.
#[test]
fn comp_ns_reads_the_list_and_nothing_else() {
    let scope: NsScope = Arc::from(vec![
        ("p".to_string(), "urn:inner".to_string()),
        ("q".to_string(), "urn:q".to_string()),
    ]);
    let ns = CompNs { scope: &scope };
    assert_eq!(ns.lookup("p"), Some("urn:inner"));
    assert_eq!(ns.lookup("q"), Some("urn:q"));
    assert_eq!(ns.lookup("z"), None, "an undeclared prefix stays unbound");
    // An EMPTY list (a pattern element with no declarations) answers
    // nothing — libxslt's `xmlGetNsList` of such a node is an empty list.
    let empty: NsScope = Arc::from([]);
    assert_eq!(CompNs { scope: &empty }.lookup("p"), None);
}

/// The predicate walk guards against the recursion limit with the depth
/// STORED on the step — computed once when the pattern compiled, because
/// the op graph is fixed at compile — not by walking the AST per candidate.
/// A step whose stored depth reaches the limit fails the eval BEFORE the
/// expression runs; the failure is swallowed into a NON-match
/// (templates.c:93-100 — the predicate is false, the walk goes on), so the
/// candidate does not match. If the walk ever recomputed the depth per
/// candidate (ignoring the stored value), the faked-depth arm below would
/// answer `Yes` instead of `No`.
#[test]
fn the_predicate_walk_uses_the_stored_depth() {
    let doc = src("<r><foo>1</foo></r>");
    let foo = find_el(&doc, "foo");
    let mut p = comp("foo[1]");
    // True depth: the predicate evaluates (position 1 == proximity 1).
    assert_eq!(
        test_comp_match(&doc, &p, foo, None, None, 1, 1, None).unwrap(),
        MatchResult::Yes
    );
    // A stored depth at the limit: RecursionLimit before the eval, swallowed
    // into a non-match → the candidate does not match.
    p.steps[1].depth = MAX_RECURSION_DEPTH;
    assert_eq!(
        test_comp_match(&doc, &p, foo, None, None, 1, 1, None).unwrap(),
        MatchResult::No
    );
}

#[test]
fn scopes_are_shared_until_an_element_declares_something() {
    let text = br#"<r xmlns:a="urn:a"><b/><c xmlns:a="urn:c"><d/></c><e/></r>"#;
    let doc = crate::parse::parser::parse(text).unwrap();
    let root = doc.children(doc.root())[0];
    let kids = doc.children(root).to_vec();
    let mut cache = crate::pattern::ScopeCache::default();
    let mut uri = |node| cache.of(&doc, node)[0].1.clone();
    assert_eq!(uri(kids[0]), "urn:a");
    assert_eq!(uri(doc.children(kids[1])[0]), "urn:c");
    assert_eq!(uri(kids[2]), "urn:a");
    assert!(cache.of(&doc, doc.root()).is_empty());
}

#[test]
fn the_node_before_is_the_last_one_inside_the_sibling() {
    let doc = crate::parse::parser::parse(b"<r><a><b/>t</a><c/></r>").unwrap();
    let mut names = Vec::new();
    let mut node = doc.children(doc.children(doc.root())[0]).last().copied();
    while let Some(n) = node {
        names.push(Tree::name(&doc, n));
        node = Tree::node_before(&doc, n);
    }
    assert_eq!(names, ["c", "", "b", "a", "r", ""]);
}
