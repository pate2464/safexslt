//! Unit tests of `extensions.rs`.

use super::*;
use safexslt_xpath::eval::Kind;
use safexslt_xpath::value::{DocId, PRIMARY_DOC};
use std::collections::BTreeMap;

fn nodes() -> Value {
    Value::Nodes(vec![NodeRef {
        doc: 0,
        node: 7,
        ns_owner: None,
    }])
}

fn call(f: &ExtFunction, args: Vec<Value>) -> Result<Value, EvalError> {
    let state = FnState {
        node: NodeRef {
            doc: 0,
            node: 0,
            ns_owner: None,
        },
        xslt_node: NodeRef {
            doc: 0,
            node: 0,
            ns_owner: None,
        },
        proximity_position: 1,
        context_size: 1,
    };
    // A dummy tree is never touched by node-set; the fake ref is enough.
    f.call(&crate::tree::Document::new(), &state, &args)
}

/// A fake tree whose string values come from a fixed map — `set:distinct`
/// dedups on `Tree::string_value` (`xmlXPathCastNodeToString`, 2.11.9
/// xpath.c:5701), the only set function that touches the tree.
struct SvsTree {
    map: BTreeMap<NodeRef, String>,
}

impl Tree for SvsTree {
    fn doc_id(&self) -> DocId {
        PRIMARY_DOC
    }
    fn kind(&self, _n: NodeRef) -> Kind {
        Kind::Text
    }
    fn name(&self, _n: NodeRef) -> String {
        String::new()
    }
    fn in_tree_of(&self, _n: NodeRef, f: &mut dyn FnMut(&dyn Tree)) {
        f(self);
    }
    fn string_value(&self, n: NodeRef) -> String {
        self.map.get(&n).cloned().unwrap_or_default()
    }
    fn root(&self) -> NodeRef {
        NodeRef::new(0, 0)
    }
    fn xml_namespace(&self) -> NodeRef {
        NodeRef::new(0, 1)
    }
    fn parent(&self, _n: NodeRef) -> Option<NodeRef> {
        None
    }
    fn children(&self, _n: NodeRef) -> Vec<NodeRef> {
        Vec::new()
    }
    fn attributes(&self, _n: NodeRef) -> Vec<NodeRef> {
        Vec::new()
    }
    fn ns_defs(&self, _n: NodeRef) -> Vec<NodeRef> {
        Vec::new()
    }
    fn ns_binding(&self, _n: NodeRef) -> Option<NodeRef> {
        None
    }
    fn next_sibling(&self, _n: NodeRef) -> Option<NodeRef> {
        None
    }
}

fn call_with_tree(f: &ExtFunction, tree: &dyn Tree, args: Vec<Value>) -> Result<Value, EvalError> {
    let state = FnState {
        node: NodeRef::new(0, 0),
        xslt_node: NodeRef::new(0, 0),
        proximity_position: 1,
        context_size: 1,
    };
    f.call(tree, &state, &args)
}

/// Refs n1..n5 of document 0 (fake "a b c d e").
fn refs(ns: &[u32]) -> Vec<NodeRef> {
    ns.iter().map(|&n| NodeRef::new(0, n)).collect()
}

#[test]
fn builtins_register_node_set_under_three_namespaces() {
    let reg = ExtensionRegistry::with_builtins();
    for uri in [
        XSLT_LIBXSLT_NAMESPACE,
        XSLT_SAXON_NAMESPACE,
        XSLT_XT_NAMESPACE,
    ] {
        assert_eq!(
            reg.lookup_function(Some(uri), "node-set"),
            Some(&ExtFunction::NodeSet),
            "{uri}"
        );
    }
    // The Xalan Redirect URI and the XSLT namespace have no extras
    // registered in this step.
    assert_eq!(
        reg.lookup_function(Some(XSLT_XALAN_NAMESPACE), "node-set"),
        None
    );
    assert_eq!(reg.lookup_function(None, "node-set"), None);
}

#[test]
fn builtins_register_debug_element() {
    let reg = ExtensionRegistry::with_builtins();
    assert_eq!(
        reg.lookup_element(XSLT_LIBXSLT_NAMESPACE, "debug"),
        Some(ExtElement::Debug)
    );
    // `document` is NOT under the LIBXSLT namespace (extra.c registers it
    // under XT and XSLT only), and debug is never under other URIs.
    assert_eq!(reg.lookup_element(XSLT_LIBXSLT_NAMESPACE, "document"), None);
    assert_eq!(reg.lookup_element(XSLT_SAXON_NAMESPACE, "debug"), None);
    assert_eq!(reg.lookup_element("urn:ext", "debug"), None);
}

#[test]
fn builtins_register_document_elements() {
    // extra.c:181-196 — output@SAXON, write@XALAN, document@XT and
    // document@XSLT, all running xsltDocumentElem.
    let reg = ExtensionRegistry::with_builtins();
    assert_eq!(
        reg.lookup_element(XSLT_SAXON_NAMESPACE, "output"),
        Some(ExtElement::Document)
    );
    assert_eq!(
        reg.lookup_element(XSLT_XALAN_NAMESPACE, "write"),
        Some(ExtElement::Document)
    );
    assert_eq!(
        reg.lookup_element(XSLT_XT_NAMESPACE, "document"),
        Some(ExtElement::Document)
    );
    assert_eq!(
        reg.lookup_element(XSLT_NAMESPACE, "document"),
        Some(ExtElement::Document)
    );
    // Cross URIs miss — the registry key is (URI, name) exactly.
    assert_eq!(reg.lookup_element(XSLT_XT_NAMESPACE, "output"), None);
    assert_eq!(reg.lookup_element(XSLT_SAXON_NAMESPACE, "write"), None);
    assert_eq!(reg.lookup_element(XSLT_NAMESPACE, "output"), None);
    assert_eq!(reg.lookup_element("urn:ext", "document"), None);
}

#[test]
fn node_set_passes_node_sets_through() {
    let v = call(&ExtFunction::NodeSet, vec![nodes()]).unwrap();
    assert_eq!(v, nodes());
}

#[test]
fn node_set_retypes_rtf_to_node_set() {
    // extra.c:144-146 — XPATH_XSLT_TREE → XPATH_NODESET (probe 4:
    // count(node-set($rtf)) = 1 — the fragment root is one node).
    let rtf = Value::Rtf(vec![NodeRef {
        doc: 3,
        node: 0,
        ns_owner: None,
    }]);
    let v = call(&ExtFunction::NodeSet, vec![rtf]).unwrap();
    assert_eq!(
        v,
        Value::Nodes(vec![NodeRef {
            doc: 3,
            node: 0,
            ns_owner: None
        }])
    );
}

#[test]
fn node_set_rejects_non_node_set_args() {
    // extra.c:136-143 — XPATH_INVALID_TYPE (probe 5: APPLY-FAIL).
    assert!(matches!(
        call(&ExtFunction::NodeSet, vec![Value::Str("abc".into())]),
        Err(EvalError::InvalidType)
    ));
    assert!(matches!(
        call(&ExtFunction::NodeSet, vec![Value::Number(1.0)]),
        Err(EvalError::InvalidType)
    ));
    assert!(matches!(
        call(&ExtFunction::NodeSet, vec![Value::Bool(true)]),
        Err(EvalError::InvalidType)
    ));
}

#[test]
fn node_set_rejects_wrong_arity() {
    // extra.c:130-135 — XPATH_INVALID_ARITY (probes 7/12: APPLY-FAIL).
    assert!(matches!(
        call(&ExtFunction::NodeSet, vec![]),
        Err(EvalError::InvalidArity)
    ));
    assert!(matches!(
        call(&ExtFunction::NodeSet, vec![nodes(), nodes()]),
        Err(EvalError::InvalidArity)
    ));
}

#[test]
fn object_type_names_every_xpath_type() {
    // common.c:75-92 — the type name, not the value.
    assert_eq!(
        call(
            &ExtFunction::ExslObjectType,
            vec![Value::Str("fred".into())]
        )
        .unwrap(),
        Value::Str("string".into())
    );
    assert_eq!(
        call(&ExtFunction::ExslObjectType, vec![Value::Number(93.7)]).unwrap(),
        Value::Str("number".into())
    );
    assert_eq!(
        call(&ExtFunction::ExslObjectType, vec![Value::Bool(true)]).unwrap(),
        Value::Str("boolean".into())
    );
    assert_eq!(
        call(&ExtFunction::ExslObjectType, vec![nodes()]).unwrap(),
        Value::Str("node-set".into())
    );
    // common.c:88-90 — XPATH_XSLT_TREE is "RTF" (the tag), NOT "node-set".
    let rtf = Value::Rtf(vec![NodeRef {
        doc: 3,
        node: 0,
        ns_owner: None,
    }]);
    assert_eq!(
        call(&ExtFunction::ExslObjectType, vec![rtf]).unwrap(),
        Value::Str("RTF".into())
    );
}

#[test]
fn object_type_rejects_wrong_arity() {
    // common.c:68-71 — xmlXPathSetArityError.
    assert!(matches!(
        call(&ExtFunction::ExslObjectType, vec![]),
        Err(EvalError::EngineInvalidArity)
    ));
    assert!(matches!(
        call(
            &ExtFunction::ExslObjectType,
            vec![Value::Str("a".into()), nodes()]
        ),
        Err(EvalError::EngineInvalidArity)
    ));
}

#[test]
fn the_test_module_registers_a_function_and_an_element() {
    // `xsltRegisterTestModule` (extensions.c:2262-2277): the
    // FUNCTION (:2270) first, then the ELEMENT (:2273), both under
    // `XSLT_DEFAULT_URL` (xslt.h:39). Nothing else is registered under that
    // URI, and the URI is NOT the libxslt extras' namespace — `node-set` and
    // `debug` stay under `XSLT_LIBXSLT_NAMESPACE`.
    assert_eq!(XSLT_DEFAULT_URL, "http://xmlsoft.org/XSLT/");
    let reg = ExtensionRegistry::with_builtins();
    assert_eq!(
        reg.lookup_function(Some(XSLT_DEFAULT_URL), "test"),
        Some(&ExtFunction::Test)
    );
    assert_eq!(
        reg.lookup_element(XSLT_DEFAULT_URL, "test"),
        Some(ExtElement::Test)
    );
    assert_eq!(
        reg.lookup_function(Some(XSLT_DEFAULT_URL), "node-set"),
        None
    );
    assert_eq!(reg.lookup_element(XSLT_DEFAULT_URL, "debug"), None);
    assert_eq!(reg.lookup_element(XSLT_LIBXSLT_NAMESPACE, "test"), None);
    // `element-available('libxslt:test')` / `function-available(...)` are both TRUE — they read
    // this table.
}

#[test]
fn the_test_function_answers_its_only_argument() {
    // extensions.c:2008-2049 pushes NOTHING, so libxml2's stack check
    // (2.11.9 xpath.c:13197-13199, `valueNr != frame + 1`) decides: with ONE
    // argument the call answers that argument untouched — a STRING stays a
    // string (`test('SUCCESS')` → `SUCCESS`, probe s2.xsl) and a NODE-SET
    // stays a node-set (probe s7.xsl: copy-of prints its string value).
    assert_eq!(
        call(&ExtFunction::Test, vec![Value::Str("SUCCESS".into())]).unwrap(),
        Value::Str("SUCCESS".into())
    );
    assert_eq!(call(&ExtFunction::Test, vec![nodes()]).unwrap(), nodes());
    assert_eq!(
        call(&ExtFunction::Test, vec![Value::Bool(true)]).unwrap(),
        Value::Bool(true)
    );
}

#[test]
fn the_test_function_trips_the_stack_error_at_any_other_arity() {
    // Probed: `test()` and `test('A','B')` both answer "XPath error : Stack usage error" and fail
    // the transform (exit 10), because the leftover arguments make `valueNr != frame + 1`. This is
    // NOT `InvalidArity` — the C function checks no arity at all.
    assert!(matches!(
        call(&ExtFunction::Test, vec![]),
        Err(EvalError::StackError)
    ));
    assert!(matches!(
        call(
            &ExtFunction::Test,
            vec![Value::Str("A".into()), Value::Str("B".into())]
        ),
        Err(EvalError::StackError)
    ));
    assert!(matches!(
        call(&ExtFunction::Test, vec![Value::Str("a".into()), nodes()]),
        Err(EvalError::StackError)
    ));
}

#[test]
fn exsl_functions_module_registers_only_the_result_element() {
    // `exsltFuncRegister` (libexslt/functions.c:822-837): the
    // module's only ELEMENT is `result`; `function` goes through
    // `xsltRegisterExtModuleTopLevel` (:830) and is therefore NOT in the
    // element table, so `element-available('func:function')` is FALSE
    // (exslt/functions/function.6 pins exactly that). The module registers
    // no FUNCTION either — a `func:function` DEFINITION becomes callable at
    // transform time (`exsltFuncInit`, functions.c:141-172), which is
    // [`crate::compile::FuncDef`]'s job.
    let reg = ExtensionRegistry::with_builtins();
    assert_eq!(
        reg.lookup_element(EXSLT_FUNCTIONS_NAMESPACE, "result"),
        Some(ExtElement::FuncResult)
    );
    assert_eq!(
        reg.lookup_element(EXSLT_FUNCTIONS_NAMESPACE, "function"),
        None
    );
    assert_eq!(
        reg.lookup_element(EXSLT_FUNCTIONS_NAMESPACE, "jeni-tennison"),
        None
    );
    assert_eq!(
        reg.lookup_function(Some(EXSLT_FUNCTIONS_NAMESPACE), "total"),
        None
    );
    // The URI is libexslt/exslt.h:54's, and no other module uses it.
    assert_eq!(EXSLT_FUNCTIONS_NAMESPACE, "http://exslt.org/functions");
}

#[test]
fn exsl_common_module_registers_object_type_and_document() {
    let reg = ExtensionRegistry::with_builtins();
    assert_eq!(
        reg.lookup_function(Some(EXSLT_COMMON_NAMESPACE), "object-type"),
        Some(&ExtFunction::ExslObjectType)
    );
    // common.c:120-123 — the module's `document` element reuses the extras'
    // xsltDocumentElem callback.
    assert_eq!(
        reg.lookup_element(EXSLT_COMMON_NAMESPACE, "document"),
        Some(ExtElement::Document)
    );
    // The module registers NOTHING under the other URIs, and the libxslt
    // extras' `node-set` is NOT the common module's (different URI).
    assert_eq!(
        reg.lookup_function(Some(EXSLT_COMMON_NAMESPACE), "node-set"),
        None
    );
    assert_eq!(
        reg.lookup_element(XSLT_LIBXSLT_NAMESPACE, "object-type"),
        None
    );
    assert_eq!(reg.lookup_function(Some("urn:ext"), "object-type"), None);
}

#[test]
fn extras_static_is_the_builtins_table() {
    assert_eq!(
        extras().lookup_function(Some(XSLT_SAXON_NAMESPACE), "node-set"),
        Some(&ExtFunction::NodeSet)
    );
}

#[test]
fn fn_resolver_view_resolves_prefixed_calls() {
    let r = ExtrasFnResolver;
    assert!(r.lookup("node-set", Some(XSLT_XT_NAMESPACE)).is_some());
    // Unprefixed and unknown names miss (the core library handles them).
    assert!(r.lookup("node-set", None).is_none());
    assert!(r.lookup("count", Some(XSLT_SAXON_NAMESPACE)).is_none());
}

// ------------------------------------------------------------------
// The EXSLT sets module (libexslt/sets.c + libxml2 xpath.c).
// ------------------------------------------------------------------

#[test]
fn sets_module_registers_all_six_functions() {
    let reg = ExtensionRegistry::with_builtins();
    for (name, expected) in [
        ("difference", ExtFunction::ExslSetsDifference),
        ("intersection", ExtFunction::ExslSetsIntersection),
        ("distinct", ExtFunction::ExslSetsDistinct),
        ("has-same-node", ExtFunction::ExslSetsHasSameNode),
        ("leading", ExtFunction::ExslSetsLeading),
        ("trailing", ExtFunction::ExslSetsTrailing),
    ] {
        assert_eq!(
            reg.lookup_function(Some(EXSLT_SETS_NAMESPACE), name),
            Some(&expected),
            "{name}"
        );
    }
    // The module registers NOTHING under the other URIs, and no function
    // is reachable unprefixed (every entry carries a URI).
    assert_eq!(
        reg.lookup_function(Some(EXSLT_COMMON_NAMESPACE), "distinct"),
        None
    );
    assert_eq!(reg.lookup_function(None, "distinct"), None);
    assert_eq!(reg.lookup_element(EXSLT_SETS_NAMESPACE, "distinct"), None);
}

#[test]
fn sets_difference_is_nodes1_minus_nodes2_in_document_order() {
    // xpath.c:4409 — iterate nodes1, keep what nodes2 does not contain.
    let a = refs(&[1, 2, 3, 4]);
    let b = refs(&[2, 4]);
    let v = call(
        &ExtFunction::ExslSetsDifference,
        vec![Value::Nodes(a.clone()), Value::Nodes(b.clone())],
    )
    .unwrap();
    assert_eq!(v, Value::Nodes(refs(&[1, 3])));
    // An EMPTY second set returns the FIRST set itself (:4415-4416,
    // sets.c:42-43 skips the free when ret == arg1).
    let v = call(
        &ExtFunction::ExslSetsDifference,
        vec![Value::Nodes(a.clone()), Value::Nodes(vec![])],
    )
    .unwrap();
    assert_eq!(v, Value::Nodes(a));
    // An empty FIRST set yields an empty set (:4420-4421).
    let v = call(
        &ExtFunction::ExslSetsDifference,
        vec![Value::Nodes(vec![]), Value::Nodes(b)],
    )
    .unwrap();
    assert_eq!(v, Value::Nodes(vec![]));
}

#[test]
fn sets_intersection_keeps_common_nodes_in_first_order() {
    // xpath.c:4447 — iterate nodes1, keep what nodes2 contains.
    let a = refs(&[1, 2, 3, 4]);
    let b = refs(&[4, 2]);
    let v = call(
        &ExtFunction::ExslSetsIntersection,
        vec![Value::Nodes(a), Value::Nodes(b)],
    )
    .unwrap();
    // nodes1's order wins (2 before 4), not the second set's.
    assert_eq!(v, Value::Nodes(refs(&[2, 4])));
    // An empty operand yields an empty set (:4455-4460).
    let v = call(
        &ExtFunction::ExslSetsIntersection,
        vec![Value::Nodes(vec![]), Value::Nodes(refs(&[1]))],
    )
    .unwrap();
    assert_eq!(v, Value::Nodes(vec![]));
}

#[test]
fn sets_distinct_dedups_by_string_value_not_identity() {
    // xpath.c:4483 — the dedup key is xmlNodeGetContent (:5701): two
    // DIFFERENT nodes with the same string-value collapse to the first.
    let mut map = BTreeMap::new();
    map.insert(NodeRef::new(0, 1), "x".to_owned());
    map.insert(NodeRef::new(0, 2), "x".to_owned());
    map.insert(NodeRef::new(0, 3), "y".to_owned());
    let tree = SvsTree { map };
    let v = call_with_tree(
        &ExtFunction::ExslSetsDistinct,
        &tree,
        vec![Value::Nodes(refs(&[1, 2, 3]))],
    )
    .unwrap();
    // 1 and 2 share "x" → only 1 survives; 3 ("y") survives.
    assert_eq!(v, Value::Nodes(refs(&[1, 3])));
    // An empty input returns the input itself (:4489-4490).
    let v = call_with_tree(
        &ExtFunction::ExslSetsDistinct,
        &tree,
        vec![Value::Nodes(vec![])],
    )
    .unwrap();
    assert_eq!(v, Value::Nodes(vec![]));
}

#[test]
fn sets_has_same_node_is_true_only_on_a_shared_node() {
    // xpath.c:4554 — any shared node → true; an empty operand → false.
    let a = refs(&[1, 2]);
    let v = call(
        &ExtFunction::ExslSetsHasSameNode,
        vec![Value::Nodes(a.clone()), Value::Nodes(refs(&[2, 3]))],
    )
    .unwrap();
    assert_eq!(v, Value::Bool(true));
    let v = call(
        &ExtFunction::ExslSetsHasSameNode,
        vec![Value::Nodes(a.clone()), Value::Nodes(refs(&[3, 4]))],
    )
    .unwrap();
    assert_eq!(v, Value::Bool(false));
    let v = call(
        &ExtFunction::ExslSetsHasSameNode,
        vec![Value::Nodes(vec![]), Value::Nodes(refs(&[1]))],
    )
    .unwrap();
    assert_eq!(v, Value::Bool(false));
    // Namespace duplicates: same declaration + same collector are the same
    // handle in our model, so two evaluations of one axis share.
    let dup = NodeRef::new(0, 9).with_ns_owner(NodeRef::new(0, 1));
    let v = call(
        &ExtFunction::ExslSetsHasSameNode,
        vec![Value::Nodes(vec![dup]), Value::Nodes(vec![dup])],
    )
    .unwrap();
    assert_eq!(v, Value::Bool(true));
}

#[test]
fn sets_leading_returns_nodes_before_the_first_ref_of_arg2() {
    // sets.c:198-199 → xpath.c:4584 — iterate nodes1 until node.
    let all = refs(&[1, 2, 3, 4]);
    let v = call(
        &ExtFunction::ExslSetsLeading,
        vec![Value::Nodes(all.clone()), Value::Nodes(refs(&[3]))],
    )
    .unwrap();
    assert_eq!(v, Value::Nodes(refs(&[1, 2])));
    // An EMPTY arg2 returns arg1 itself (sets.c:191-197).
    let v = call(
        &ExtFunction::ExslSetsLeading,
        vec![Value::Nodes(all.clone()), Value::Nodes(vec![])],
    )
    .unwrap();
    assert_eq!(v, Value::Nodes(all));
    // node absent from nodes → EMPTY (xpath.c:4595-4597); node first →
    // EMPTY (the loop breaks immediately).
    let v = call(
        &ExtFunction::ExslSetsLeading,
        vec![Value::Nodes(refs(&[1, 2])), Value::Nodes(refs(&[9]))],
    )
    .unwrap();
    assert_eq!(v, Value::Nodes(vec![]));
    let v = call(
        &ExtFunction::ExslSetsLeading,
        vec![Value::Nodes(refs(&[1, 2])), Value::Nodes(refs(&[1]))],
    )
    .unwrap();
    assert_eq!(v, Value::Nodes(vec![]));
    // An empty nodes1 with a non-empty arg2 → empty (xpath.c:4595).
    let v = call(
        &ExtFunction::ExslSetsLeading,
        vec![Value::Nodes(vec![]), Value::Nodes(refs(&[1]))],
    )
    .unwrap();
    assert_eq!(v, Value::Nodes(vec![]));
}

#[test]
fn sets_trailing_returns_nodes_after_the_first_ref_of_arg2_in_doc_order() {
    // sets.c:243-244 → xpath.c:4690 — collect from the END backwards,
    // then sort (:4712, bug 413451) → document order.
    let doc = crate::parse::parser::parse(b"<a><b/><c/><d/><e/><f/><g/><h/><i/></a>").unwrap();
    let all = refs(&[1, 2, 3, 4]);
    let v = call_with_tree(
        &ExtFunction::ExslSetsTrailing,
        &doc,
        vec![Value::Nodes(all.clone()), Value::Nodes(refs(&[2]))],
    )
    .unwrap();
    assert_eq!(v, Value::Nodes(refs(&[3, 4])));
    // An EMPTY arg2 returns arg1 itself (sets.c:236-242).
    let v = call_with_tree(
        &ExtFunction::ExslSetsTrailing,
        &doc,
        vec![Value::Nodes(all.clone()), Value::Nodes(vec![])],
    )
    .unwrap();
    assert_eq!(v, Value::Nodes(all));
    // node absent / last → empty.
    let v = call_with_tree(
        &ExtFunction::ExslSetsTrailing,
        &doc,
        vec![Value::Nodes(refs(&[1, 2])), Value::Nodes(refs(&[9]))],
    )
    .unwrap();
    assert_eq!(v, Value::Nodes(vec![]));
    let v = call_with_tree(
        &ExtFunction::ExslSetsTrailing,
        &doc,
        vec![Value::Nodes(refs(&[1, 2])), Value::Nodes(refs(&[2]))],
    )
    .unwrap();
    assert_eq!(v, Value::Nodes(vec![]));
}

#[test]
fn sets_leading_and_trailing_never_find_a_namespace() {
    let doc = crate::parse::parser::parse(b"<a xmlns:p='u' xmlns:q='v'/>").unwrap();
    let owner = doc.first_child(doc.root()).unwrap();
    let of = |i: usize| doc.namespace_declarations(owner)[i].with_ns_owner(owner);
    let all = vec![of(1), of(0)];
    let ask = |f: &ExtFunction| {
        let args = vec![Value::Nodes(all.clone()), Value::Nodes(vec![of(1)])];
        call_with_tree(f, &doc, args).unwrap()
    };
    assert_eq!(
        ask(&ExtFunction::ExslSetsLeading),
        Value::Nodes(all.clone())
    );
    // Collected from the end, and the sorting leaves them so.
    assert_eq!(
        ask(&ExtFunction::ExslSetsTrailing),
        Value::Nodes(vec![of(0), of(1)])
    );
}

#[test]
fn sets_accept_rtf_args_as_the_one_fragment_root() {
    // xmlXPathStackIsNodeSet (xpathInternals.h:202-205) accepts
    // XPATH_XSLT_TREE; the C's nodesetval is the ONE container ref
    // (xmlXPathNewValueTree, variables.c:997).
    let rtf = Value::Rtf(vec![NodeRef::new(3, 0)]);
    // distinct: one node, never empty → kept.
    let v = call(&ExtFunction::ExslSetsDistinct, vec![rtf.clone()]).unwrap();
    assert_eq!(v, Value::Nodes(vec![NodeRef::new(3, 0)]));
    // difference against the SAME ref: the container IS in arg2 → empty.
    let v = call(
        &ExtFunction::ExslSetsDifference,
        vec![rtf.clone(), rtf.clone()],
    )
    .unwrap();
    assert_eq!(v, Value::Nodes(vec![]));
    // has-same-node against itself → true.
    let v = call(
        &ExtFunction::ExslSetsHasSameNode,
        vec![rtf.clone(), rtf.clone()],
    )
    .unwrap();
    assert_eq!(v, Value::Bool(true));
    // leading against itself: node = the container, first in arg1 → empty.
    let v = call(&ExtFunction::ExslSetsLeading, vec![rtf.clone(), rtf]).unwrap();
    assert_eq!(v, Value::Nodes(vec![]));
}

#[test]
fn sets_reject_non_node_set_args() {
    // xmlXPathSetTypeError → XPATH_INVALID_TYPE (xpath.c:2990-2993).
    for arg in [
        Value::Str("abc".into()),
        Value::Number(1.0),
        Value::Bool(true),
    ] {
        assert!(matches!(
            call(&ExtFunction::ExslSetsDistinct, vec![arg.clone()]),
            Err(EvalError::EngineInvalidType)
        ));
        assert!(matches!(
            call(
                &ExtFunction::ExslSetsDifference,
                vec![arg.clone(), Value::Nodes(vec![])]
            ),
            Err(EvalError::EngineInvalidType)
        ));
        assert!(matches!(
            call(
                &ExtFunction::ExslSetsHasSameNode,
                vec![Value::Nodes(vec![]), arg]
            ),
            Err(EvalError::EngineInvalidType)
        ));
    }
}

#[test]
fn sets_reject_wrong_arity() {
    // sets.c checks nargs BEFORE popping → XPATH_INVALID_ARITY.
    assert!(matches!(
        call(&ExtFunction::ExslSetsDistinct, vec![]),
        Err(EvalError::EngineInvalidArity)
    ));
    assert!(matches!(
        call(&ExtFunction::ExslSetsDistinct, vec![nodes(), nodes()]),
        Err(EvalError::EngineInvalidArity)
    ));
    for f in [
        &ExtFunction::ExslSetsDifference,
        &ExtFunction::ExslSetsIntersection,
        &ExtFunction::ExslSetsHasSameNode,
        &ExtFunction::ExslSetsLeading,
        &ExtFunction::ExslSetsTrailing,
    ] {
        assert!(matches!(
            call(f, vec![]),
            Err(EvalError::EngineInvalidArity)
        ));
        assert!(matches!(
            call(f, vec![nodes()]),
            Err(EvalError::EngineInvalidArity)
        ));
        assert!(matches!(
            call(f, vec![nodes(), nodes(), nodes()]),
            Err(EvalError::EngineInvalidArity)
        ));
    }
}

// ------------------------------------------------------------------
// The EXSLT math module's four NODE-SET functions
// (libexslt/math.c: min, max, highest, lowest).
// ------------------------------------------------------------------

/// A tree whose listed nodes carry the given string-values (numeric strings
/// so `node_number` = `xmlXPathCastNodeToNumber` parses them).
fn num_tree(values: &[(u32, &str)]) -> SvsTree {
    let mut map = BTreeMap::new();
    for &(n, v) in values {
        map.insert(NodeRef::new(0, n), v.to_owned());
    }
    SvsTree { map }
}

#[test]
fn math_module_registers_all_eighteen_functions() {
    let reg = ExtensionRegistry::with_builtins();
    // The C's registration order (math.c:1028-1083): the four node-set
    // functions first, then the fourteen scalar ones.
    for (name, expected) in [
        ("min", ExtFunction::ExslMathMin),
        ("max", ExtFunction::ExslMathMax),
        ("highest", ExtFunction::ExslMathHighest),
        ("lowest", ExtFunction::ExslMathLowest),
        ("constant", ExtFunction::ExslMathConstant),
        ("random", ExtFunction::ExslMathRandom),
        ("abs", ExtFunction::ExslMathAbs),
        ("sqrt", ExtFunction::ExslMathSqrt),
        ("power", ExtFunction::ExslMathPower),
        ("log", ExtFunction::ExslMathLog),
        ("sin", ExtFunction::ExslMathSin),
        ("cos", ExtFunction::ExslMathCos),
        ("tan", ExtFunction::ExslMathTan),
        ("asin", ExtFunction::ExslMathAsin),
        ("acos", ExtFunction::ExslMathAcos),
        ("atan", ExtFunction::ExslMathAtan),
        ("atan2", ExtFunction::ExslMathAtan2),
        ("exp", ExtFunction::ExslMathExp),
    ] {
        assert_eq!(
            reg.lookup_function(Some(EXSLT_MATH_NAMESPACE), name),
            Some(&expected),
            "{name}"
        );
    }
    // The URI is libexslt/exslt.h:42's, and no other module uses it.
    assert_eq!(EXSLT_MATH_NAMESPACE, "http://exslt.org/math");
    // Nothing is reachable unprefixed (every entry carries a URI).
    assert_eq!(reg.lookup_function(None, "min"), None);
    assert_eq!(reg.lookup_element(EXSLT_MATH_NAMESPACE, "min"), None);
}

#[test]
fn math_min_and_max_track_the_extreme_and_yield_nan_on_nan() {
    // 10, 20, 30 → min 10 (math.c:42 `cur < ret`), max 30 (:111 `cur > ret`).
    let tree = num_tree(&[(1, "10"), (2, "20"), (3, "30")]);
    let v = call_with_tree(
        &ExtFunction::ExslMathMin,
        &tree,
        vec![Value::Nodes(refs(&[1, 2, 3]))],
    )
    .unwrap();
    assert_eq!(v, Value::Number(10.0));
    let v = call_with_tree(
        &ExtFunction::ExslMathMax,
        &tree,
        vec![Value::Nodes(refs(&[1, 2, 3]))],
    )
    .unwrap();
    assert_eq!(v, Value::Number(30.0));
    // An empty set is NAN (:33-34, :102-103).
    let v = call_with_tree(&ExtFunction::ExslMathMin, &tree, vec![Value::Nodes(vec![])]).unwrap();
    assert!(matches!(v, Value::Number(x) if x.is_nan()));
    // ANY NAN node poisons the result (:40-41): node 2 is "abc" → NAN.
    let tree2 = num_tree(&[(1, "10"), (2, "abc"), (3, "30")]);
    let v = call_with_tree(
        &ExtFunction::ExslMathMax,
        &tree2,
        vec![Value::Nodes(refs(&[1, 2, 3]))],
    )
    .unwrap();
    assert!(matches!(v, Value::Number(x) if x.is_nan()));
    // A NAN FIRST node also yields NAN (:36-37): node 1 is "abc".
    let tree3 = num_tree(&[(1, "abc"), (2, "5")]);
    let v = call_with_tree(
        &ExtFunction::ExslMathMin,
        &tree3,
        vec![Value::Nodes(refs(&[1, 2]))],
    )
    .unwrap();
    assert!(matches!(v, Value::Number(x) if x.is_nan()));
}

#[test]
fn math_highest_collects_every_node_at_the_maximum() {
    // 10, 30, 30, 20 → the two 30s (nodes 2, 3); 20 and 10 are < 30, skipped
    // (math.c:185-193). AddUnique APPENDS, so both 30s accumulate.
    let tree = num_tree(&[(1, "10"), (2, "30"), (3, "30"), (4, "20")]);
    let v = call_with_tree(
        &ExtFunction::ExslMathHighest,
        &tree,
        vec![Value::Nodes(refs(&[1, 2, 3, 4]))],
    )
    .unwrap();
    assert_eq!(v, Value::Nodes(refs(&[2, 3])));
    // A strictly LARGER value empties the set and restarts (:187-191): 5, 10.
    let tree2 = num_tree(&[(1, "5"), (2, "10")]);
    let v = call_with_tree(
        &ExtFunction::ExslMathHighest,
        &tree2,
        vec![Value::Nodes(refs(&[1, 2]))],
    )
    .unwrap();
    assert_eq!(v, Value::Nodes(refs(&[2])));
    // ANY NAN empties the set (:181-183): 5, "abc".
    let tree3 = num_tree(&[(1, "5"), (2, "abc")]);
    let v = call_with_tree(
        &ExtFunction::ExslMathHighest,
        &tree3,
        vec![Value::Nodes(refs(&[1, 2]))],
    )
    .unwrap();
    assert_eq!(v, Value::Nodes(vec![]));
    // An empty input is an EMPTY set, NOT NAN (:170-171).
    let v = call_with_tree(
        &ExtFunction::ExslMathHighest,
        &tree,
        vec![Value::Nodes(vec![])],
    )
    .unwrap();
    assert_eq!(v, Value::Nodes(vec![]));
    // A NAN first node is also an empty set (:174-175).
    let tree4 = num_tree(&[(1, "abc")]);
    let v = call_with_tree(
        &ExtFunction::ExslMathHighest,
        &tree4,
        vec![Value::Nodes(refs(&[1]))],
    )
    .unwrap();
    assert_eq!(v, Value::Nodes(vec![]));
}

#[test]
fn math_lowest_collects_every_node_at_the_minimum() {
    // 30, 10, 10, 20 → the two 10s (nodes 2, 3) (math.c:265-273).
    let tree = num_tree(&[(1, "30"), (2, "10"), (3, "10"), (4, "20")]);
    let v = call_with_tree(
        &ExtFunction::ExslMathLowest,
        &tree,
        vec![Value::Nodes(refs(&[1, 2, 3, 4]))],
    )
    .unwrap();
    assert_eq!(v, Value::Nodes(refs(&[2, 3])));
    // A strictly SMALLER value empties and restarts (:267-271): 10, 5.
    let tree2 = num_tree(&[(1, "10"), (2, "5")]);
    let v = call_with_tree(
        &ExtFunction::ExslMathLowest,
        &tree2,
        vec![Value::Nodes(refs(&[1, 2]))],
    )
    .unwrap();
    assert_eq!(v, Value::Nodes(refs(&[2])));
}

#[test]
fn math_node_set_functions_reject_bad_args() {
    let tree = num_tree(&[(1, "5")]);
    // The ONE split inside a shared helper: MIN's arity marker
    // is PLAIN because math.c:61-65 assigns `ctxt->error` directly (and logs
    // its own `math:min: invalid number of arguments`), while MAX
    // at math.c:129-132 goes through `xmlXPathSetArityError` and so is the
    // ENGINE twin. `is_max` is the marker; these two assertions pin it.
    assert!(matches!(
        call_with_tree(&ExtFunction::ExslMathMin, &tree, vec![]),
        Err(EvalError::InvalidArity)
    ));
    assert!(matches!(
        call_with_tree(
            &ExtFunction::ExslMathMax,
            &tree,
            vec![Value::Number(1.0), Value::Number(2.0)]
        ),
        Err(EvalError::EngineInvalidArity)
    ));
    // A non-node-set argument → XPATH_INVALID_TYPE through
    // `xmlXPathPopNodeSet` (xpath.c:2989 → `xmlXPathSetTypeError`), which
    // PRINTS, so it is the ENGINE twin for BOTH wrappers.
    assert!(matches!(
        call_with_tree(
            &ExtFunction::ExslMathMin,
            &tree,
            vec![Value::Str("5".to_owned())]
        ),
        Err(EvalError::EngineInvalidType)
    ));
    // An RTF (Value::Rtf) IS accepted — its one fragment root is the set
    // (xmlXPathStackIsNodeSet accepts XPATH_XSLT_TREE, math.c:73).
    let v = call_with_tree(
        &ExtFunction::ExslMathMin,
        &tree,
        vec![Value::Rtf(refs(&[1]))],
    )
    .unwrap();
    assert_eq!(v, Value::Number(5.0));
}

// ------------------------------------------------------------------
// The EXSLT math module's fourteen SCALAR functions
// (libexslt/math.c: constant, random, abs, sqrt, power, log, sin, cos,
//  tan, asin, acos, atan, atan2, exp).
// ------------------------------------------------------------------

fn nan() -> Value {
    Value::Number(f64::NAN)
}

/// NaN ≠ NaN under `f64`'s `PartialEq`, so a NaN result can't be compared
/// with `assert_eq`; this tests the NaN bit directly.
fn assert_nan(v: Value) {
    assert!(
        matches!(v, Value::Number(x) if x.is_nan()),
        "expected NaN, got {v:?}"
    );
}

#[test]
fn math_constant_truncates_the_seven_named_constants() {
    let tree = num_tree(&[]);
    // PI truncated to `precision` characters, then parsed (math.c:352-357).
    let pi = |p: f64| {
        call_with_tree(
            &ExtFunction::ExslMathConstant,
            &tree,
            vec![Value::Str("PI".into()), Value::Number(p)],
        )
        .unwrap()
    };
    assert_eq!(pi(1.0), Value::Number(3.0)); // "3" — exact
    assert_eq!(pi(2.0), Value::Number(3.0)); // "3." → 3 — exact
    // Fractional truncations: compare against `parse_number` of the expected
    // substring (parse_number's digit accumulation can differ from a literal
    // in the last ULP, so the substring — what the C actually parses — is the
    // right yardstick; the difftest's math6/math8 pin the exact values).
    assert_eq!(pi(3.0), Value::Number(parse_number("3.1"))); // "3.1"
    assert_eq!(pi(10.0), Value::Number(parse_number("3.14159265"))); // "3.14159265"
    // precision > the constant's length → the WHOLE string (:353-354 keeps len).
    assert_eq!(pi(52.0), Value::Number(parse_number(EXSLT_PI)));
    assert_eq!(pi(1e9), Value::Number(parse_number(EXSLT_PI)));
    // The other six names (math.c:359-408), note the C's typo "SQRRT2".
    let c = |name: &str, p: f64| {
        call_with_tree(
            &ExtFunction::ExslMathConstant,
            &tree,
            vec![Value::Str(name.into()), Value::Number(p)],
        )
        .unwrap()
    };
    assert_eq!(c("E", 3.0), Value::Number(parse_number("2.7"))); // "2.7"
    assert_eq!(c("SQRRT2", 3.0), Value::Number(parse_number("1.4"))); // "1.4"
    assert_eq!(c("LN2", 3.0), Value::Number(parse_number("0.6"))); // "0.6"
    assert_eq!(c("LN10", 5.0), Value::Number(parse_number("2.302"))); // "2.302"
    assert_eq!(c("LOG2E", 5.0), Value::Number(parse_number("1.442"))); // "1.442"
    assert_eq!(c("SQRT1_2", 5.0), Value::Number(parse_number("0.707"))); // "0.707"
    // An unknown name, a NAN precision, or a precision < 1 → NAN (:348-350).
    assert_nan(c("NOPE", 3.0));
    assert_nan(c("pi", 3.0)); // case-sensitive (xmlStrEqual)
    assert_nan(pi(0.0));
    assert_nan(pi(-5.0));
    assert_nan(pi(f64::NAN));
}

#[test]
fn math_random_is_in_zero_one_and_rejects_args() {
    let tree = num_tree(&[]);
    for _ in 0..5 {
        let v = call_with_tree(&ExtFunction::ExslMathRandom, &tree, vec![]).unwrap();
        match v {
            Value::Number(x) => assert!((0.0..=1.0).contains(&x), "random out of [0,1]: {x}"),
            other => panic!("random gave {other:?}"),
        }
    }
    // Arity: only zero arguments (math.c:477-480).
    assert!(matches!(
        call_with_tree(
            &ExtFunction::ExslMathRandom,
            &tree,
            vec![Value::Number(1.0)]
        ),
        Err(EvalError::EngineInvalidArity)
    ));
    assert!(matches!(
        call_with_tree(&ExtFunction::ExslMathRandom, &tree, vec![nan(), nan()]),
        Err(EvalError::EngineInvalidArity)
    ));
}

#[test]
fn math_unary_wrappers_compute_libm_and_propagate_nan() {
    let tree = num_tree(&[]);
    let u = |f: &ExtFunction, x: Value| call_with_tree(f, &tree, vec![x]).unwrap();
    // Exact values.
    assert_eq!(
        u(&ExtFunction::ExslMathAbs, Value::Number(-5.0)),
        Value::Number(5.0)
    );
    assert_eq!(
        u(&ExtFunction::ExslMathAbs, Value::Number(5.0)),
        Value::Number(5.0)
    );
    assert_eq!(
        u(&ExtFunction::ExslMathSqrt, Value::Number(4.0)),
        Value::Number(2.0)
    );
    assert_eq!(
        u(&ExtFunction::ExslMathSqrt, Value::Number(9.0)),
        Value::Number(3.0)
    );
    assert_eq!(
        u(&ExtFunction::ExslMathLog, Value::Number(1.0)),
        Value::Number(0.0)
    );
    assert_eq!(
        u(&ExtFunction::ExslMathExp, Value::Number(0.0)),
        Value::Number(1.0)
    );
    assert_eq!(
        u(&ExtFunction::ExslMathSin, Value::Number(0.0)),
        Value::Number(0.0)
    );
    assert_eq!(
        u(&ExtFunction::ExslMathCos, Value::Number(0.0)),
        Value::Number(1.0)
    );
    assert_eq!(
        u(&ExtFunction::ExslMathTan, Value::Number(0.0)),
        Value::Number(0.0)
    );
    assert_eq!(
        u(&ExtFunction::ExslMathAsin, Value::Number(0.0)),
        Value::Number(0.0)
    );
    assert_eq!(
        u(&ExtFunction::ExslMathAcos, Value::Number(1.0)),
        Value::Number(0.0)
    );
    assert_eq!(
        u(&ExtFunction::ExslMathAtan, Value::Number(0.0)),
        Value::Number(0.0)
    );
    // Out-of-domain libm results (the libm call itself, math.c's wrappers).
    assert_nan(u(&ExtFunction::ExslMathSqrt, Value::Number(-1.0)));
    assert_nan(u(&ExtFunction::ExslMathLog, Value::Number(-1.0)));
    assert_nan(u(&ExtFunction::ExslMathAsin, Value::Number(2.0)));
    // A NAN argument is NAN (math.c's `xmlXPathIsNaN` test).
    assert_nan(u(&ExtFunction::ExslMathAbs, nan()));
    assert_nan(u(&ExtFunction::ExslMathExp, nan()));
    // Plumbing for the transcendentals: the SAME f64 method the C calls.
    assert_eq!(
        u(&ExtFunction::ExslMathExp, Value::Number(2.0)),
        Value::Number(2.0f64.exp())
    );
    assert_eq!(
        u(&ExtFunction::ExslMathSin, Value::Number(1.0)),
        Value::Number(1.0f64.sin())
    );
    // Arity: exactly one argument.
    assert!(matches!(
        call_with_tree(&ExtFunction::ExslMathAbs, &tree, vec![]),
        Err(EvalError::EngineInvalidArity)
    ));
    assert!(matches!(
        call_with_tree(
            &ExtFunction::ExslMathSqrt,
            &tree,
            vec![Value::Number(4.0), Value::Number(9.0)]
        ),
        Err(EvalError::EngineInvalidArity)
    ));
}

#[test]
fn math_binary_wrappers_power_and_atan2() {
    let tree = num_tree(&[]);
    let b = |f: &ExtFunction, x: Value, y: Value| call_with_tree(f, &tree, vec![x, y]).unwrap();
    // power(base, exponent) — exact integer results (math14/power.1 shapes).
    assert_eq!(
        b(
            &ExtFunction::ExslMathPower,
            Value::Number(2.0),
            Value::Number(10.0)
        ),
        Value::Number(1024.0)
    );
    assert_eq!(
        b(
            &ExtFunction::ExslMathPower,
            Value::Number(3.0),
            Value::Number(5.0)
        ),
        Value::Number(243.0)
    );
    assert_eq!(
        b(
            &ExtFunction::ExslMathPower,
            Value::Number(2.0),
            Value::Number(0.0)
        ),
        Value::Number(1.0)
    );
    assert_eq!(
        b(
            &ExtFunction::ExslMathPower,
            Value::Number(0.0),
            Value::Number(0.0)
        ),
        Value::Number(1.0)
    ); // C99 pow(0,0) = 1
    // A negative base with a non-integer exponent is NAN (libm).
    assert_nan(b(
        &ExtFunction::ExslMathPower,
        Value::Number(-10.0),
        Value::Number(2.5),
    ));
    // NAN in either slot → NAN (math.c:596-597).
    assert_nan(b(&ExtFunction::ExslMathPower, nan(), Value::Number(2.0)));
    assert_nan(b(&ExtFunction::ExslMathPower, Value::Number(2.0), nan()));
    // atan2(y, x) — the first source argument is y (math.c:939-976).
    assert_eq!(
        b(
            &ExtFunction::ExslMathAtan2,
            Value::Number(0.0),
            Value::Number(1.0)
        ),
        Value::Number(0.0)
    );
    assert_eq!(
        b(
            &ExtFunction::ExslMathAtan2,
            Value::Number(1.0),
            Value::Number(0.0)
        ),
        Value::Number(std::f64::consts::FRAC_PI_2)
    );
    assert_eq!(
        b(
            &ExtFunction::ExslMathAtan2,
            Value::Number(1.0),
            Value::Number(1.0)
        ),
        Value::Number(std::f64::consts::FRAC_PI_4)
    );
    assert_nan(b(&ExtFunction::ExslMathAtan2, nan(), Value::Number(1.0)));
    // Arity: exactly two arguments.
    assert!(matches!(
        call_with_tree(&ExtFunction::ExslMathPower, &tree, vec![]),
        Err(EvalError::EngineInvalidArity)
    ));
    assert!(matches!(
        call_with_tree(&ExtFunction::ExslMathAtan2, &tree, vec![Value::Number(1.0)]),
        Err(EvalError::EngineInvalidArity)
    ));
    assert!(matches!(
        call_with_tree(
            &ExtFunction::ExslMathPower,
            &tree,
            vec![Value::Number(2.0), Value::Number(3.0), Value::Number(4.0)]
        ),
        Err(EvalError::EngineInvalidArity)
    ));
}

#[test]
fn math_scalar_functions_cast_number_arguments() {
    // xmlXPathPopNumber casts a non-number argument (xpath.c:2074 → :1930):
    // a string parses, a bool is 1/0, a node-set/RTF parses its FIRST node.
    let tree = num_tree(&[(1, "-5"), (2, "7")]);
    // A string argument.
    assert_eq!(
        call_with_tree(
            &ExtFunction::ExslMathAbs,
            &tree,
            vec![Value::Str("-5".into())]
        )
        .unwrap(),
        Value::Number(5.0)
    );
    // A bool argument: true → 1, false → 0.
    assert_eq!(
        call_with_tree(&ExtFunction::ExslMathAbs, &tree, vec![Value::Bool(true)]).unwrap(),
        Value::Number(1.0)
    );
    assert_eq!(
        call_with_tree(&ExtFunction::ExslMathAbs, &tree, vec![Value::Bool(false)]).unwrap(),
        Value::Number(0.0)
    );
    // A node-set argument: the first node's number (-5 → abs 5).
    assert_eq!(
        call_with_tree(
            &ExtFunction::ExslMathAbs,
            &tree,
            vec![Value::Nodes(refs(&[1]))]
        )
        .unwrap(),
        Value::Number(5.0)
    );
    // An RTF argument: its one fragment root (-5 → abs 5).
    assert_eq!(
        call_with_tree(
            &ExtFunction::ExslMathAbs,
            &tree,
            vec![Value::Rtf(refs(&[1]))]
        )
        .unwrap(),
        Value::Number(5.0)
    );
    // constant's name is popped as a STRING (xmlXPathPopString): a number
    // name casts to its string form, which is not a constant → NAN.
    assert_nan(
        call_with_tree(
            &ExtFunction::ExslMathConstant,
            &tree,
            vec![Value::Number(5.0), Value::Number(3.0)],
        )
        .unwrap(),
    );
}

// ------------------------------------------------------------------
// The EXSLT strings module's five PURE functions
// (libexslt/strings.c + libxml2 uri.c / xmlstring.c).
// ------------------------------------------------------------------

#[test]
fn strings_module_registers_the_five_pure_functions() {
    let reg = ExtensionRegistry::with_builtins();
    for (name, expected) in [
        ("encode-uri", ExtFunction::ExslStrEncodeUri),
        ("decode-uri", ExtFunction::ExslStrDecodeUri),
        ("padding", ExtFunction::ExslStrPadding),
        ("align", ExtFunction::ExslStrAlign),
        ("concat", ExtFunction::ExslStrConcat),
    ] {
        assert_eq!(
            reg.lookup_function(Some(EXSLT_STRINGS_NAMESPACE), name),
            Some(&expected),
            "{name}"
        );
    }
    // tokenize/split/replace BUILD a fragment, so they are NOT in the
    // static table — tokenize/split are hosted on `CtxtFns`, replace waits.
    for name in ["tokenize", "split", "replace"] {
        assert_eq!(
            reg.lookup_function(Some(EXSLT_STRINGS_NAMESPACE), name),
            None,
            "{name}"
        );
    }
    assert_eq!(reg.lookup_function(None, "encode-uri"), None);
    assert_eq!(
        reg.lookup_function(Some(EXSLT_SETS_NAMESPACE), "encode-uri"),
        None
    );
    assert_eq!(reg.lookup_element(EXSLT_STRINGS_NAMESPACE, "align"), None);
}

#[test]
fn uri_escape_passes_the_two_lists_and_uppercases_hex() {
    // uri.xsl's cases: alphanumerics and '@' always pass; the mark set
    // "-_.!~*'()" passes when escape_all is true.
    assert_eq!(uri_escape_str("abcXYZ019", b"-_.!~*'()"), "abcXYZ019");
    assert_eq!(uri_escape_str("-_.!~*'()", b"-_.!~*'()"), "-_.!~*'()");
    assert_eq!(uri_escape_str("@", b"-_.!~*'()"), "@");
    // Everything else is an UPPERCASE %XX per byte.
    assert_eq!(uri_escape_str("%", b"-_.!~*'()"), "%25");
    assert_eq!(uri_escape_str(" ", b"-_.!~*'()"), "%20");
    // escape_all=false adds ";/?:@&=+$,[]" (uri.xsl's `;/?:&=[]+$,`).
    let reserved = b"-_.!~*'();/?:@&=+$,[]";
    assert_eq!(uri_escape_str(";/?:&=[]+$,", reserved), ";/?:&=[]+$,");
    assert_eq!(
        uri_escape_str(";/?:&=[]+$,", b"-_.!~*'()"),
        "%3B%2F%3F%3A%26%3D%5B%5D%2B%24%2C"
    );
    // 👌 is FOUR bytes, each escaped (uri.xsl's expected `%F0%9F%91%8C`).
    assert_eq!(uri_escape_str("\u{1F44C}", reserved), "%F0%9F%91%8C");
}

#[test]
fn uri_unescape_needs_three_remaining_bytes() {
    assert_eq!(uri_unescape(b"a%20b"), b"a b");
    // A trailing "%4" has only TWO bytes left → copied literally.
    assert_eq!(uri_unescape(b"a%4"), b"a%4");
    assert_eq!(uri_unescape(b"%"), b"%");
    assert_eq!(uri_unescape(b"%4x"), b"%4x");
    // Lower- and upper-case digits both decode (:1653-1665).
    assert_eq!(uri_unescape(b"%c3%a9"), "é".as_bytes());
    assert_eq!(uri_unescape(b"%C3%A9"), "é".as_bytes());
    // A '%' whose next byte is not hex stays literal.
    assert_eq!(uri_unescape(b"100%zz"), b"100%zz");
}

#[test]
fn check_utf8_is_the_lenient_libxml2_rule() {
    assert!(check_utf8(b""));
    assert!(check_utf8(b"plain ascii"));
    assert!(check_utf8("é中\u{10000}".as_bytes()));
    // A truncated sequence fails (the C reads the NUL, which is not 10xxxxxx).
    assert!(!check_utf8(&[0xc3]));
    assert!(!check_utf8(&[0xe4, 0xb8]));
    assert!(!check_utf8(&[0xf0, 0x9f, 0x91]));
    // An unexpected lead byte fails.
    assert!(!check_utf8(&[0x80]));
    assert!(!check_utf8(&[0xc0, 0x41]));
    // …but an OVERLONG pair is accepted — libxml2 does not range-check.
    assert!(check_utf8(&[0xc0, 0xaf]));
}

#[test]
fn encode_uri_answers_the_escaped_string() {
    assert_eq!(
        call(
            &ExtFunction::ExslStrEncodeUri,
            vec![Value::Str("a b".into()), Value::Bool(true)]
        )
        .unwrap(),
        Value::Str("a%20b".into())
    );
    // An empty string answers the empty string (:261-268).
    assert_eq!(
        call(
            &ExtFunction::ExslStrEncodeUri,
            vec![Value::Str(String::new()), Value::Bool(true)]
        )
        .unwrap(),
        empty_string()
    );
    // A node-set argument takes its string value (uri.xsl passes `.`).
    let mut doc = crate::tree::Document::new();
    let root = doc.root();
    let text = doc.push_text(root, "a b");
    assert_eq!(
        call_with_tree(
            &ExtFunction::ExslStrEncodeUri,
            &doc,
            vec![Value::Nodes(vec![text]), Value::Bool(true)]
        )
        .unwrap(),
        Value::Str("a%20b".into())
    );
}

#[test]
fn encode_uri_rejects_a_non_utf8_encoding_and_wrong_arity() {
    // :244-254 — the early return leaves the arguments on the XPath stack,
    // so libxml2 raises XPATH_STACK_ERROR and the run FAILS (oracle-probed).
    for bad in ["utf-8", "Utf-8", "iso-8859-1", "UTF-32", ""] {
        assert!(
            matches!(
                call(
                    &ExtFunction::ExslStrEncodeUri,
                    vec![
                        Value::Str("a".into()),
                        Value::Bool(true),
                        Value::Str(bad.into())
                    ]
                ),
                Err(EvalError::StackError)
            ),
            "{bad}"
        );
    }
    assert!(matches!(
        call(&ExtFunction::ExslStrEncodeUri, vec![Value::Str("a".into())]),
        Err(EvalError::EngineInvalidArity)
    ));
    assert!(matches!(
        call(
            &ExtFunction::ExslStrEncodeUri,
            vec![
                Value::Str("a".into()),
                Value::Bool(true),
                Value::Str("UTF-8".into()),
                Value::Bool(false)
            ]
        ),
        Err(EvalError::EngineInvalidArity)
    ));
}

#[test]
fn decode_uri_reverses_the_escape_and_drops_invalid_utf8() {
    // strings5's oracle output: a_^_é_中_𐀄.
    assert_eq!(
        call(
            &ExtFunction::ExslStrDecodeUri,
            vec![Value::Str("a_%5E_%C3%A9_%E4%B8%AD_%F0%90%80%84".into())]
        )
        .unwrap(),
        Value::Str("a_^_é_中_\u{10004}".into())
    );
    // An unescaped byte that is not valid UTF-8 throws the WHOLE result away
    // (:319-326).
    assert_eq!(
        call(
            &ExtFunction::ExslStrDecodeUri,
            vec![Value::Str("%FF".into())]
        )
        .unwrap(),
        empty_string()
    );
    assert_eq!(
        call(
            &ExtFunction::ExslStrDecodeUri,
            vec![Value::Str(String::new())]
        )
        .unwrap(),
        empty_string()
    );
    assert!(matches!(
        call(&ExtFunction::ExslStrDecodeUri, vec![]),
        Err(EvalError::EngineInvalidArity)
    ));
    assert!(matches!(
        call(
            &ExtFunction::ExslStrDecodeUri,
            vec![Value::Str("a".into()), Value::Str("a".into())]
        ),
        Err(EvalError::StackError)
    ));
}

#[test]
fn padding_repeats_the_string_to_the_character_count() {
    // padding.1's cases: the default is one space, and the count is in
    // CHARACTERS while the append is in whole strings (:398-405).
    assert_eq!(
        call(&ExtFunction::ExslStrPadding, vec![Value::Number(5.0)]).unwrap(),
        Value::Str("     ".into())
    );
    assert_eq!(
        call(
            &ExtFunction::ExslStrPadding,
            vec![Value::Number(8.0), Value::Str("-".into())]
        )
        .unwrap(),
        Value::Str("--------".into())
    );
    assert_eq!(
        call(
            &ExtFunction::ExslStrPadding,
            vec![Value::Number(10.0), Value::Str("abc".into())]
        )
        .unwrap(),
        Value::Str("abcabcabca".into())
    );
    // ÄÖÜ are 3/2/2 bytes but ONE character each: length 6 → 6 chars.
    assert_eq!(
        call(
            &ExtFunction::ExslStrPadding,
            vec![Value::Number(6.0), Value::Str("ÄÖÜ".into())]
        )
        .unwrap(),
        Value::Str("ÄÖÜÄÖÜ".into())
    );
    // An empty padding string takes the one-space default (:361-372).
    assert_eq!(
        call(
            &ExtFunction::ExslStrPadding,
            vec![Value::Number(3.0), Value::Str(String::new())]
        )
        .unwrap(),
        Value::Str("   ".into())
    );
}

#[test]
fn padding_clamps_the_count_and_answers_empty_for_zero() {
    // :375-388 — NaN/negative → 0, >= 100000 → 100000, number <= 0 → empty.
    for n in [f64::NAN, -1.0, 0.0, -0.5] {
        assert_eq!(
            call(&ExtFunction::ExslStrPadding, vec![Value::Number(n)]).unwrap(),
            empty_string(),
            "{n}"
        );
    }
    // The cap: 100000 spaces, not an endless loop.
    let big = call(
        &ExtFunction::ExslStrPadding,
        vec![Value::Number(1.0e9), Value::Str("ab".into())],
    )
    .unwrap();
    assert_eq!(big, Value::Str("ab".repeat(50000)));
    // A fractional count truncates toward zero (:381).
    assert_eq!(
        call(&ExtFunction::ExslStrPadding, vec![Value::Number(2.9)]).unwrap(),
        Value::Str("  ".into())
    );
    assert!(matches!(
        call(&ExtFunction::ExslStrPadding, vec![]),
        Err(EvalError::EngineInvalidArity)
    ));
    assert!(matches!(
        call(
            &ExtFunction::ExslStrPadding,
            vec![
                Value::Number(1.0),
                Value::Str("a".into()),
                Value::Number(1.0)
            ]
        ),
        Err(EvalError::EngineInvalidArity)
    ));
}

#[test]
fn align_uses_character_counts_for_every_arm() {
    // align.1's five cases.
    let cases = [
        ("déja vu", "–––––––––––––", Some("left"), "déja vu––––––"),
        ("déja vu", "–––––––––––––", Some("center"), "–––déja vu–––"),
        ("déja vu", "–––––––––––––", Some("right"), "––––––déja vu"),
        ("déja vu", "––––", Some("left"), "déja"),
        ("déja vu", "–––––––", Some("left"), "déja vu"),
    ];
    for (s, padding, alignment, expected) in cases {
        let mut args = vec![Value::Str(s.into()), Value::Str(padding.into())];
        if let Some(a) = alignment {
            args.push(Value::Str(a.into()));
        }
        assert_eq!(
            call(&ExtFunction::ExslStrAlign, args).unwrap(),
            Value::Str(expected.into())
        );
    }
}

#[test]
fn align_default_justification_is_left_and_odd_gaps_go_right() {
    // :474-480 — anything but "right"/"center" (including a NULL alignment)
    // keeps the string and appends the padding tail from character str_l on,
    // so the result is always `padding_l` characters long.
    assert_eq!(
        call(
            &ExtFunction::ExslStrAlign,
            vec![Value::Str("ab".into()), Value::Str("xyzwv".into())]
        )
        .unwrap(),
        Value::Str("abzwv".into())
    );
    // An unrecognised alignment behaves the same as the NULL one.
    assert_eq!(
        call(
            &ExtFunction::ExslStrAlign,
            vec![
                Value::Str("ab".into()),
                Value::Str("xyzwv".into()),
                Value::Str("sideways".into())
            ]
        )
        .unwrap(),
        Value::Str("abzwv".into())
    );
    // center with a 3-character gap: left = 3/2 = 1, so 2 characters go RIGHT.
    assert_eq!(
        call(
            &ExtFunction::ExslStrAlign,
            vec![
                Value::Str("ab".into()),
                Value::Str("xyzws".into()),
                Value::Str("center".into())
            ]
        )
        .unwrap(),
        Value::Str("xabws".into())
    );
    // strings1's empty-padding shape: a longer string truncates to zero.
    assert_eq!(
        call(
            &ExtFunction::ExslStrAlign,
            vec![
                Value::Str("name".into()),
                Value::Str(String::new()),
                Value::Str("right".into())
            ]
        )
        .unwrap(),
        empty_string()
    );
    assert!(matches!(
        call(&ExtFunction::ExslStrAlign, vec![Value::Str("a".into())]),
        Err(EvalError::EngineInvalidArity)
    ));
}

#[test]
fn concat_joins_node_string_values_and_takes_an_rtf() {
    let tree = SvsTree {
        map: BTreeMap::from([
            (NodeRef::new(0, 1), "foo".to_string()),
            (NodeRef::new(0, 2), "bar".to_string()),
            (NodeRef::new(0, 3), "baz".to_string()),
        ]),
    };
    let joined = call_with_tree(
        &ExtFunction::ExslStrConcat,
        &tree,
        vec![Value::Nodes(refs(&[1, 2, 3]))],
    )
    .unwrap();
    assert_eq!(joined, Value::Str("foobarbaz".into()));
    // :517-521 — an empty node-set answers the empty string.
    assert_eq!(
        call_with_tree(
            &ExtFunction::ExslStrConcat,
            &tree,
            vec![Value::Nodes(vec![])]
        )
        .unwrap(),
        empty_string()
    );
    // :510 — xmlXPathStackIsNodeSet accepts XPATH_XSLT_TREE too.
    assert_eq!(
        call_with_tree(
            &ExtFunction::ExslStrConcat,
            &tree,
            vec![Value::Rtf(refs(&[1]))]
        )
        .unwrap(),
        Value::Str("foo".into())
    );
    // Anything else is XPATH_INVALID_TYPE (:511).
    assert!(matches!(
        call_with_tree(
            &ExtFunction::ExslStrConcat,
            &tree,
            vec![Value::Str("a".into())]
        ),
        Err(EvalError::EngineInvalidType)
    ));
    assert!(matches!(
        call_with_tree(&ExtFunction::ExslStrConcat, &tree, vec![]),
        Err(EvalError::EngineInvalidArity)
    ));
    assert!(matches!(
        call_with_tree(
            &ExtFunction::ExslStrConcat,
            &tree,
            vec![Value::Nodes(vec![]), Value::Nodes(vec![])]
        ),
        Err(EvalError::EngineInvalidArity)
    ));
}

/// One table over the WHOLE static module table, so a site
/// that keeps the plain twin by mistake (or one that flips by mistake) fails
/// here instead of hiding in a per-function test. The rule is the C's own:
/// `xmlXPathSetArityError` / `xmlXPathSetTypeError` / `xmlXPathPopNodeSet`
/// PRINT, so they are the ENGINE twins; a direct `ctxt->error = ...` prints
/// nothing and stays plain. The last two rows are the PLAIN controls —
/// libxslt's own `node-set` (extra.c:133/141) and libexslt's `math:min`
/// (math.c:62-64) — and they are what keeps the flip from spreading.
#[test]
fn the_static_table_markers_follow_the_c_macros() {
    let tree = num_tree(&[(1, "5")]);
    // (function, args, tree-needed, expected variant)
    let shapes: &[(&ExtFunction, Vec<Value>, bool)] = &[
        // common.c:69 — `ex:object-type` arity.
        (&ExtFunction::ExslObjectType, vec![], false),
        (&ExtFunction::ExslObjectType, vec![nodes(), nodes()], false),
        // sets.c:26/61/98/140/174/219 — arity, then xpath.c:2989 — type.
        (&ExtFunction::ExslSetsDifference, vec![], false),
        (&ExtFunction::ExslSetsIntersection, vec![nodes()], false),
        (
            &ExtFunction::ExslSetsDistinct,
            vec![nodes(), nodes()],
            false,
        ),
        (&ExtFunction::ExslSetsHasSameNode, vec![], false),
        (&ExtFunction::ExslSetsLeading, vec![nodes()], false),
        (&ExtFunction::ExslSetsTrailing, vec![nodes()], false),
        (
            &ExtFunction::ExslSetsDistinct,
            vec![Value::Str("a".into())],
            false,
        ),
        (
            &ExtFunction::ExslSetsDifference,
            vec![Value::Number(1.0), nodes()],
            false,
        ),
        // strings.c:240/290/349/427/506 — arity; :511 — type.
        (&ExtFunction::ExslStrEncodeUri, vec![], false),
        (&ExtFunction::ExslStrDecodeUri, vec![], false),
        (&ExtFunction::ExslStrPadding, vec![], false),
        (
            &ExtFunction::ExslStrAlign,
            vec![Value::Str("a".into())],
            false,
        ),
        (&ExtFunction::ExslStrConcat, vec![], false),
        (
            &ExtFunction::ExslStrConcat,
            vec![Value::Str("a".into())],
            false,
        ),
        // math.c:131/211/292/433/481 + the ten scalar wrappers.
        (
            &ExtFunction::ExslMathMax,
            vec![Value::Number(1.0), Value::Number(2.0)],
            true,
        ),
        (&ExtFunction::ExslMathHighest, vec![], true),
        (
            &ExtFunction::ExslMathLowest,
            vec![Value::Number(1.0), Value::Number(2.0)],
            true,
        ),
        (&ExtFunction::ExslMathConstant, vec![], true),
        (&ExtFunction::ExslMathRandom, vec![Value::Number(1.0)], true),
        (&ExtFunction::ExslMathAbs, vec![], true),
        (&ExtFunction::ExslMathPower, vec![Value::Number(1.0)], true),
        (
            &ExtFunction::ExslMathExp,
            vec![Value::Number(1.0), Value::Number(2.0)],
            true,
        ),
        // date.c:3150/3174/3213/3253/3287 + the X_IN_Y macro at :3315.
        (
            &ExtFunction::ExslDateDateTime,
            vec![Value::Number(1.0)],
            false,
        ),
        (
            &ExtFunction::ExslDateDate,
            vec![Value::Number(1.0), Value::Number(2.0)],
            false,
        ),
        (
            &ExtFunction::ExslTime,
            vec![Value::Number(1.0), Value::Number(2.0)],
            false,
        ),
        (
            &ExtFunction::ExslDateYear,
            vec![Value::Number(1.0), Value::Number(2.0)],
            false,
        ),
        (
            &ExtFunction::ExslDateDayName,
            vec![Value::Number(1.0), Value::Number(2.0)],
            false,
        ),
        // date.c:3620/3657/3694/3732/3588 — the six arithmetic arms.
        (&ExtFunction::ExslDateAdd, vec![Value::Number(1.0)], false),
        (
            &ExtFunction::ExslDateAddDuration,
            vec![Value::Number(1.0)],
            false,
        ),
        (
            &ExtFunction::ExslDateDifference,
            vec![Value::Number(1.0)],
            false,
        ),
        (
            &ExtFunction::ExslDateDuration,
            vec![Value::Number(1.0), Value::Number(2.0)],
            false,
        ),
        (
            &ExtFunction::ExslDateSeconds,
            vec![Value::Number(1.0), Value::Number(2.0)],
            false,
        ),
        // date.c:2849 arity + :2862 `xmlXPathPopNodeSet` type.
        (&ExtFunction::ExslDateSum, vec![], false),
        (&ExtFunction::ExslDateSum, vec![Value::Number(1.0)], false),
    ];
    for (f, args, needs_tree) in shapes {
        let got = if *needs_tree {
            call_with_tree(f, &tree, args.clone())
        } else {
            call(f, args.clone())
        };
        // Every row above is a PRINTING road, so the code is one of the two
        // ENGINE twins — and which one is decided by the C's macro.
        match got {
            Err(EvalError::EngineInvalidArity) | Err(EvalError::EngineInvalidType) => {}
            other => panic!(
                "{f:?} with {} arg(s) raised {other:?}, expected an ENGINE twin",
                args.len()
            ),
        }
    }

    // The TWO controls stay PLAIN. `math:min` is the one inside a shared
    // helper, so it is the row that would break if `is_max` were dropped.
    assert!(matches!(
        call(&ExtFunction::NodeSet, vec![]),
        Err(EvalError::InvalidArity)
    ));
    assert!(matches!(
        call(&ExtFunction::NodeSet, vec![Value::Str("a".into())]),
        Err(EvalError::InvalidType)
    ));
    assert!(matches!(
        call_with_tree(&ExtFunction::ExslMathMin, &tree, vec![]),
        Err(EvalError::InvalidArity)
    ));
}

#[test]
fn utf8_helpers_count_characters_not_bytes() {
    // xmlUTF8Strsize / xmlUTF8Strndup (xmlstring.c:945/979).
    assert_eq!(utf8_size("ÄÖÜ", 1), 2);
    assert_eq!(utf8_size("ÄÖÜ", 3), 6);
    assert_eq!(utf8_size("ÄÖÜ", 9), 6); // clamped to the whole string
    assert_eq!(utf8_size("abc", 0), 0);
    assert_eq!(utf8_strndup("déja vu", 4), "déja");
    assert_eq!(utf8_strndup("ab", 5), "ab");
}

#[test]
fn constants_with_a_number_of_digits() {
    assert_eq!(constant_with_digits(EXSLT_PI, 1.0), 3.0);
    assert_eq!(constant_with_digits(EXSLT_LN10, 3.9), 2.3);
    assert_eq!(constant_with_digits(EXSLT_PI, 5.0).to_string(), "3.1416");
    assert_eq!(constant_with_digits(EXSLT_LN2, 3.0), 0.693);
    assert_eq!(constant_with_digits(EXSLT_PI, 1e300), std::f64::consts::PI);
}
