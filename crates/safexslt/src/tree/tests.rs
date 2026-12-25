//! Unit tests of `tree.rs`.

use super::*;
use crate::parse::parse;
use safexslt_xpath::eval::{
    Context, EvalError, Evaluator, FnResolver, FnState, MapResolver, PrefixResolver, VarResolver,
    XsltFunction,
};
use safexslt_xpath::value::Value;

/// Build:
/// `<doc id="d1" xmlns="urn:default" xmlns:x="urn:x"><!--c--><child x:a="1">text<b>more</b></child><?pi-target data?></doc>`
fn sample() -> Document {
    let mut doc = Document::new();
    let root = doc.root();
    let docel = doc.new_element(root, "doc");
    let def = doc.add_namespace(docel, "", "urn:default");
    let x = doc.add_namespace(docel, "x", "urn:x");
    doc.set_namespace(docel, Some(def));
    doc.set_attribute(docel, "id", "d1");
    doc.push_comment(docel, "c");
    let child = doc.new_element(docel, "child");
    doc.set_namespace(child, Some(def));
    // a namespace-bound attribute stores its local name ("a"), the prefix
    // comes from the binding (ns = x) — the libxml2 convention.
    let ax = doc.set_attribute(child, "a", "1");
    doc.set_namespace(ax, Some(x));
    doc.push_text(child, "text");
    let b = doc.new_element(child, "b");
    doc.set_namespace(b, Some(def));
    doc.push_text(b, "more");
    doc.push_pi(docel, "pi-target", Some("data"));
    doc
}

#[test]
fn unlink_detaches_a_child() {
    let mut doc = sample();
    let docel = doc.children(doc.root())[0];
    let comment = doc.children(docel)[0];
    assert_eq!(doc.get(comment).kind, NodeKind::Comment);
    doc.unlink(comment);
    assert_eq!(doc.parent(comment), None);
    // the node is gone from the children list and every walk
    assert!(doc.children(docel).iter().all(|&c| c != comment));
    assert!(doc.document_order().iter().all(|&c| c != comment));
    // unlinking an orphan is a no-op (no parent)
    doc.unlink(comment);
    assert_eq!(doc.children(docel).len(), 2);
}

#[test]
fn child_index_finds_the_position_in_place() {
    // The Tree override scans the arena's child slice without copying it —
    // the node-order comparison asks per comparison.
    let doc = sample();
    let root = doc.root();
    let docel = doc.children(root)[0];
    let comment = doc.children(docel)[0];
    let child = doc.children(docel)[1];
    assert_eq!(doc.child_index(docel, comment), Some(0));
    assert_eq!(doc.child_index(docel, child), Some(1));
    // an attribute lives in the property list, not the children
    let ax = doc.attributes(child)[0];
    assert_eq!(doc.child_index(child, ax), None);
    // a grandchild is not a child of the grandparent
    let b = doc.children(child)[1];
    assert_eq!(doc.child_index(docel, b), None);
    // the same answer through the trait object road
    let view = &doc as &dyn safexslt_xpath::eval::Tree;
    assert_eq!(view.child_index(docel, child), Some(1));
}

#[test]
fn positional_and_name_accessors_answer_in_place() {
    // The axis walks ask per step, where the trait defaults would copy the
    // whole children list (or clone the name String) every time.
    let doc = sample();
    let root = doc.root();
    let docel = doc.children(root)[0];
    let comment = doc.children(docel)[0];
    let child = doc.children(docel)[1];
    let pi = doc.children(docel)[2];
    let text = doc.children(child)[0];
    let b = doc.children(child)[1];
    assert_eq!(doc.first_child(docel), Some(comment));
    assert_eq!(doc.last_child(docel), Some(pi));
    assert_eq!(doc.first_child(text), None);
    assert_eq!(doc.last_child(text), None);
    assert!(doc.name_eq(child, "child"));
    assert!(doc.name_eq(b, "b"));
    assert!(!doc.name_eq(child, "b"));
    assert!(doc.name_eq(pi, "pi-target"));
    // text nodes carry no name; the default-ns declaration's name is ""
    assert!(doc.name_eq(text, ""));
    let def = doc.namespace_declarations(docel)[0];
    assert!(doc.name_eq(def, ""));
    // the same answers through the trait object road
    let view = &doc as &dyn safexslt_xpath::eval::Tree;
    assert_eq!(view.first_child(docel), Some(comment));
    assert_eq!(view.last_child(docel), Some(pi));
    assert!(view.name_eq(child, "child"));
    assert!(!view.name_eq(child, "child "));
}

#[test]
fn push_raw_appends_without_coalescing() {
    // copy-IN needs a builder that never merges: libxml2's PARSER
    // coalesces adjacent text (SAX2.c:2492) but its tree CONSTRUCTORS do not.
    let mut doc = Document::new();
    let docel = doc.new_element(doc.root(), "doc");
    let a = doc.push_raw(docel, NodeKind::Text, "", Some("one"));
    let b = doc.push_raw(docel, NodeKind::Text, "", Some("two"));
    assert_ne!(a, b);
    assert_eq!(doc.children(docel).len(), 2);
    assert_eq!(doc.get(a).value.as_deref(), Some("one"));
    assert_eq!(doc.get(b).value.as_deref(), Some("two"));
    // the ordinary builder DOES merge into the trailing text — the contrast
    let merged = doc.push_text(docel, "three");
    assert_eq!(merged, b);
    assert_eq!(doc.get(b).value.as_deref(), Some("twothree"));
    // the same builder reaches a CDATA node (kind Text + the cdata marker)
    let d = doc.push_raw(docel, NodeKind::Text, "", Some("raw"));
    doc.get_mut(d).cdata = true;
    assert_eq!(doc.children(docel).len(), 3);
    assert_eq!(doc.get(d).kind, NodeKind::Text);
    assert!(doc.get(d).cdata);
}

#[test]
fn structure_and_kinds() {
    let doc = sample();
    let root = doc.root();
    assert_eq!(doc.get(root).kind, NodeKind::Root);

    let docel = doc.children(root)[0];
    assert_eq!(doc.get(docel).kind, NodeKind::Element);
    assert_eq!(doc.get(docel).name, "doc");
    assert_eq!(doc.parent(docel), Some(root));

    // attributes hang off the element, not off children
    assert_eq!(doc.attributes(docel).len(), 1);
    let id = doc.attributes(docel)[0];
    assert_eq!(doc.get(id).kind, NodeKind::Attribute);
    assert_eq!(doc.get(id).name, "id");
    assert_eq!(doc.get(id).value.as_deref(), Some("d1"));
    assert_eq!(doc.parent(id), Some(docel));
    assert_eq!(doc.attribute(docel, "id"), Some(id));
    assert_eq!(doc.attribute(docel, "nope"), None);

    // two namespace declarations
    assert_eq!(doc.namespace_declarations(docel).len(), 2);
    for &ns in doc.namespace_declarations(docel) {
        assert_eq!(doc.get(ns).kind, NodeKind::Namespace);
        assert_eq!(doc.parent(ns), Some(docel));
    }

    // children: comment, child element, PI — in document order
    let kids = doc.children(docel);
    assert_eq!(kids.len(), 3);
    assert_eq!(doc.get(kids[0]).kind, NodeKind::Comment);
    assert_eq!(doc.get(kids[1]).kind, NodeKind::Element);
    assert_eq!(doc.get(kids[2]).kind, NodeKind::Pi);

    let child = kids[1];
    let child_kids = doc.children(child);
    assert_eq!(child_kids.len(), 2);
    assert_eq!(doc.get(child_kids[0]).kind, NodeKind::Text);
    assert_eq!(doc.get(child_kids[0]).value.as_deref(), Some("text"));
    assert_eq!(doc.get(child_kids[1]).name, "b");
    assert_eq!(doc.next_sibling(child_kids[0]), Some(child_kids[1]));
    assert_eq!(doc.next_sibling(child_kids[1]), None);
    assert_eq!(doc.first_child(child), Some(child_kids[0]));
}

#[test]
fn string_value() {
    let doc = sample();
    let root = doc.root();
    let docel = doc.children(root)[0];
    let child = doc.children(docel)[1];
    let b = doc.children(child)[1];

    assert_eq!(doc.string_value(root), "textmore");
    assert_eq!(doc.string_value(docel), "textmore");
    assert_eq!(doc.string_value(child), "textmore");
    assert_eq!(doc.string_value(b), "more");
    // comment and PI give their own content
    assert_eq!(doc.string_value(doc.children(docel)[0]), "c");
    assert_eq!(doc.string_value(doc.children(docel)[2]), "data");
    // attribute gives its value
    assert_eq!(doc.string_value(doc.attributes(docel)[0]), "d1");
    // namespace gives its href
    let ns = doc.namespace_declarations(docel)[0];
    assert_eq!(doc.string_value(ns), "urn:default");
}

#[test]
fn document_order() {
    let doc = sample();
    let names: Vec<&str> = doc
        .document_order()
        .iter()
        .map(|&i| doc.get(i).name.as_str())
        .collect();
    // root, doc, comment, child, child's text, b, b's text, pi
    assert_eq!(
        names,
        vec!["", "doc", "", "child", "", "b", "", "pi-target"]
    );
}

#[test]
fn namespace_scopes() {
    let doc = sample();
    let root = doc.root();
    let docel = doc.children(root)[0];
    let child = doc.children(docel)[1];

    // declared on the element itself
    assert_eq!(doc.resolve_namespace(docel, "x"), Some("urn:x"));
    assert_eq!(doc.resolve_namespace(docel, ""), Some("urn:default"));
    // inherited by descendants
    assert_eq!(doc.resolve_namespace(child, "x"), Some("urn:x"));
    assert_eq!(doc.resolve_namespace(child, ""), Some("urn:default"));
    // unknown prefix
    assert_eq!(doc.resolve_namespace(child, "y"), None);
    // attribute node walks up to the element
    let ax = doc.attributes(child)[0];
    assert_eq!(doc.resolve_namespace(ax, "x"), Some("urn:x"));

    // nearest declaration wins
    let mut doc2 = Document::new();
    let a = doc2.new_element(doc2.root(), "a");
    doc2.add_namespace(a, "x", "urn:1");
    let b = doc2.new_element(a, "b");
    doc2.add_namespace(b, "x", "urn:2");
    assert_eq!(doc2.resolve_namespace(b, "x"), Some("urn:2"));
    assert_eq!(doc2.resolve_namespace(a, "x"), Some("urn:1"));
}

#[test]
fn move_namespace_relocates_decl_to_head_of_target() {
    // The decl-move (xslt.c:3586-3592) detaches the decl from
    // the source element and PREPENDS it to the root's list.
    let mut doc = Document::new();
    let root_el = doc.new_element(doc.root(), "root");
    let inner = doc.new_element(root_el, "inner");
    // root already has one decl; inner declares x.
    doc.add_namespace(root_el, "q", "urn:q");
    let x = doc.add_namespace(inner, "x", "urn:x");
    assert_eq!(doc.namespace_declarations(inner).len(), 1);

    doc.move_namespace(inner, root_el, x);

    // detached from the source, present on the target at the HEAD
    assert!(doc.namespace_declarations(inner).is_empty());
    let root_defs = doc.namespace_declarations(root_el);
    assert_eq!(root_defs.len(), 2);
    assert_eq!(root_defs[0], x); // prepended at the head
    // parent updated
    assert_eq!(doc.parent(x), Some(root_el));
    // prefix/href unchanged
    assert_eq!(doc.get(x).name, "x");
    assert_eq!(doc.get(x).value.as_deref(), Some("urn:x"));
    // scope now resolves x through the root
    assert_eq!(doc.resolve_namespace(inner, "x"), Some("urn:x"));
}

#[test]
fn namespace_uri() {
    let doc = sample();
    let root = doc.root();
    let docel = doc.children(root)[0];
    let child = doc.children(docel)[1];

    assert_eq!(doc.namespace_uri(docel), Some("urn:default"));
    assert_eq!(doc.namespace_uri(child), Some("urn:default"));
    let ax = doc.attributes(child)[0];
    assert_eq!(doc.namespace_uri(ax), Some("urn:x"));
    // root and text have no namespace
    assert_eq!(doc.namespace_uri(root), None);
    assert_eq!(doc.namespace_uri(doc.children(child)[0]), None);
}

#[test]
fn set_ns_attribute_dedups_by_name_and_href() {
    let mut doc = Document::new();
    let root = doc.root();
    let elem = doc.new_element(root, "r");
    let p = doc.add_namespace(elem, "p", "urn:u");
    let q = doc.add_namespace(elem, "q", "urn:u");
    let v = doc.add_namespace(elem, "v", "urn:v");

    // no duplicate yet -> creates a fresh attribute
    let a1 = doc.set_ns_attribute(elem, "x", "1", Some(p));
    assert_eq!(doc.get(a1).name, "x");
    assert_eq!(doc.get(a1).value.as_deref(), Some("1"));
    assert_eq!(doc.get(a1).ns, Some(p));
    assert_eq!(doc.attributes(elem).len(), 1);

    // same local name + same href -> UPDATED in place (value + binding),
    // no second attribute appended (xmlSetNsProp / xmlGetPropNodeInternal)
    let a2 = doc.set_ns_attribute(elem, "x", "2", Some(q));
    assert_eq!(a2, a1, "the duplicate must reuse the existing attribute");
    assert_eq!(doc.get(a1).value.as_deref(), Some("2"));
    assert_eq!(
        doc.get(a1).ns,
        Some(q),
        "the binding is reassigned to the LAST copy"
    );
    assert_eq!(doc.attributes(elem).len(), 1);

    // same local name + DIFFERENT href -> a fresh attribute
    let a3 = doc.set_ns_attribute(elem, "x", "3", Some(v));
    assert_ne!(a3, a1);
    assert_eq!(doc.attributes(elem).len(), 2);

    // ns-presence differs (None vs Some) -> a fresh attribute
    let a4 = doc.set_ns_attribute(elem, "x", "4", None);
    assert_ne!(a4, a1);
    assert_eq!(doc.attributes(elem).len(), 3);

    // a no-namespace duplicate -> updated in place
    let a5 = doc.set_ns_attribute(elem, "x", "5", None);
    assert_eq!(a5, a4);
    assert_eq!(doc.get(a4).value.as_deref(), Some("5"));
    assert_eq!(doc.attributes(elem).len(), 3);
}

#[test]
fn set_ns_attribute_opt_absent_value() {
    // xmlSetNsProp keeps `prop->children = NULL` when value ==
    // NULL in BOTH arms (tree.c:6573-6600) — xsltShallowCopyAttr feeds
    // xmlNodeListGetString(children) verbatim (transform.c:1180), so a
    // valueless source attribute stays valueless in the result.
    let mut doc = Document::new();
    let elem = doc.new_element(doc.root(), "r");

    // fresh creation with an ABSENT value -> no text child
    let a1 = doc.set_ns_attribute_opt(elem, "alt", None, None);
    assert_eq!(doc.get(a1).value, None);

    // a duplicate update with an ABSENT value CLEARS the old value
    let a2 = doc.set_ns_attribute_opt(elem, "alt", None, None);
    assert_eq!(a2, a1, "the duplicate must reuse the existing attribute");
    assert_eq!(doc.get(a1).value, None);
    assert_eq!(doc.attributes(elem).len(), 1);

    // and back to a present value
    let a3 = doc.set_ns_attribute_opt(elem, "alt", Some("x"), None);
    assert_eq!(a3, a1);
    assert_eq!(doc.get(a1).value.as_deref(), Some("x"));
}

#[test]
fn append_and_siblings() {
    let mut doc = Document::new();
    let r = doc.root();
    let a = doc.new_element(r, "a");
    let t = doc.push_text(a, "x");
    assert_eq!(doc.parent(t), Some(a));
    assert_eq!(doc.next_sibling(t), None);
    let b = doc.new_element(a, "b");
    assert_eq!(doc.next_sibling(t), Some(b));
    assert_eq!(doc.first_child(a), Some(t));
    assert_eq!(doc.children(a), &[t, b][..]);
}

#[test]
fn text_merging() {
    let mut doc = Document::new();
    let a = doc.new_element(doc.root(), "a");
    let t1 = doc.push_text(a, "hello ");
    // adjacent text coalesces into the same node (xmlSAX2Text).
    let t2 = doc.push_text(a, "world");
    assert_eq!(t1, t2);
    assert_eq!(doc.children(a).len(), 1);
    assert_eq!(doc.string_value(a), "hello world");
    // a non-text sibling blocks merging.
    doc.push_comment(a, "c");
    let t3 = doc.push_text(a, "!");
    assert_ne!(t1, t3);
    assert_eq!(doc.children(a).len(), 3);
    assert_eq!(doc.string_value(a), "hello world!");
}

#[test]
fn text_merging_marker_aware() {
    // libxslt's result-tree text coalesces ONLY when the markers
    // match (transform.c:933-951: `target->last->name == cur->name`), so
    // marked and plain adjacent text stay separate nodes.
    let mut doc = Document::new();
    let a = doc.new_element(doc.root(), "a");
    // plain then plain: coalesce (push_text delegates with noenc=false).
    let t1 = doc.push_text(a, "hello ");
    let t2 = doc.push_text(a, "world");
    assert_eq!(t1, t2);
    assert!(!doc.get(t1).noenc);
    // marked then marked: coalesce into the marked node.
    let m1 = doc.push_text_marked(a, "<", true);
    let m2 = doc.push_text_marked(a, "&", true);
    assert_eq!(m1, m2);
    assert!(doc.get(m1).noenc);
    assert_eq!(doc.children(a).len(), 2);
    assert_eq!(doc.get(m1).value.as_deref(), Some("<&"));
    // plain after marked: no cross-marker merge -> separate node.
    let p1 = doc.push_text(a, ">");
    assert_ne!(m1, p1);
    assert!(!doc.get(p1).noenc);
    // marked after plain: likewise separate.
    let m3 = doc.push_text_marked(a, "!", true);
    assert_ne!(p1, m3);
    assert!(doc.get(m3).noenc);
    assert_eq!(doc.children(a).len(), 4);
    // string-value ignores the marker entirely.
    assert_eq!(doc.string_value(a), "hello world<&>!");
}

#[test]
fn pi_content_none_vs_empty() {
    let mut doc = Document::new();
    let a = doc.new_element(doc.root(), "a");
    let null_pi = doc.push_pi(a, "target", None);
    let empty_pi = doc.push_pi(a, "target", Some(""));
    // string-value is "" for both, but the raw content differs.
    assert_eq!(doc.string_value(null_pi), "");
    assert_eq!(doc.string_value(empty_pi), "");
    assert_eq!(doc.get(null_pi).value, None);
    assert_eq!(doc.get(empty_pi).value.as_deref(), Some(""));
}

#[test]
fn comment_content_none_vs_empty() {
    // push_comment_opt: None is libxml2's NULL-content comment (the
    // serializer writes NOTHING), Some("") yields `<!---->`. push_comment
    // delegates with Some(text).
    let mut doc = Document::new();
    let a = doc.new_element(doc.root(), "a");
    let null_c = doc.push_comment_opt(a, None);
    let empty_c = doc.push_comment_opt(a, Some(""));
    let text_c = doc.push_comment_opt(a, Some("x"));
    let plain_c = doc.push_comment(a, "x");
    assert_eq!(doc.get(null_c).value, None);
    assert_eq!(doc.get(empty_c).value.as_deref(), Some(""));
    assert_eq!(doc.get(text_c).value.as_deref(), Some("x"));
    // push_comment == push_comment_opt(Some(text)).
    assert_eq!(doc.get(plain_c).value.as_deref(), Some("x"));
    assert_eq!(doc.get(plain_c).kind, NodeKind::Comment);
    // string-value is "" for all (comments contribute nothing to a parent's
    // string-value, like PIs).
    assert_eq!(doc.string_value(null_c), "");
}

#[test]
fn xml_namespace_node() {
    let doc = Document::new();
    let id = doc.xml_namespace();
    let n = doc.get(id);
    assert_eq!(n.kind, NodeKind::Namespace);
    assert_eq!(n.name, "xml");
    assert_eq!(
        n.value.as_deref(),
        Some("http://www.w3.org/XML/1998/namespace")
    );
    assert_eq!(n.parent, None);
    // stable across calls, and not part of the document-order walk.
    assert_eq!(doc.xml_namespace(), id);
    assert!(!doc.document_order().contains(&id));
}

#[test]
fn namespace_decl_lookup() {
    let mut doc = Document::new();
    let a = doc.new_element(doc.root(), "a");
    let def = doc.add_namespace(a, "", "urn:d");
    let x = doc.add_namespace(a, "x", "urn:x");
    assert_eq!(doc.namespace_decl(a, "x"), Some(x));
    assert_eq!(doc.namespace_decl(a, ""), Some(def));
    assert_eq!(doc.namespace_decl(a, "y"), None);
    // an attribute node walks up to its element.
    let attr = doc.set_attribute(a, "p", "1");
    assert_eq!(doc.namespace_decl(attr, "x"), Some(x));
}

#[test]
fn id_table_first_wins() {
    let mut doc = Document::new();
    let a = doc.new_element(doc.root(), "a");
    let b = doc.new_element(doc.root(), "b");
    let attr1 = doc.set_attribute(a, "id", "x1");
    let attr2 = doc.set_attribute(b, "id", "x1");
    // First registration wins; a duplicate is only a warning (valid.c:2290).
    assert!(doc.add_id("x1", attr1));
    assert!(!doc.add_id("x1", attr2));
    assert_eq!(doc.get_id("x1"), Some(attr1));
    assert_eq!(doc.get_id("nope"), None);
}

#[test]
fn id_table_empty_value_never_registered() {
    let mut doc = Document::new();
    let a = doc.new_element(doc.root(), "a");
    let attr = doc.set_attribute(a, "id", "");
    // xmlAddIDInternal refuses value[0] == 0 (valid.c:2190).
    assert!(!doc.add_id("", attr));
    assert_eq!(doc.get_id(""), None);
}

#[test]
fn ref_table_accumulates() {
    let mut doc = Document::new();
    let a = doc.new_element(doc.root(), "a");
    let b = doc.new_element(doc.root(), "b");
    let attr1 = doc.set_attribute(a, "see", "x");
    let attr2 = doc.set_attribute(b, "see", "x");
    let attr3 = doc.set_attribute(b, "see", "y");
    // Unlike IDs, refs accumulate (and empty values are registered).
    doc.add_ref("x", attr1);
    doc.add_ref("x", attr2);
    doc.add_ref("y", attr3);
    doc.add_ref("", attr3);
    assert_eq!(doc.get_refs("x"), &[attr1, attr2][..]);
    assert_eq!(doc.get_refs("y"), &[attr3][..]);
    assert_eq!(doc.get_refs(""), &[attr3][..]);
    assert!(doc.get_refs("nope").is_empty());
}

#[test]
fn retag_moves_every_handle_to_the_new_document_id() {
    // A tree parsed for document() is built with PRIMARY_DOC and
    // then joins the fragment arena under a FRESH id. The handles stored at
    // parse time (parent / children) must follow, or `TreeSet::with`
    // (dispatch on `n.doc`) resolves them to the INPUT document — which is
    // exactly the infinite apply-templates recursion the retag fixes.
    let mut doc = Document::with_doc(PRIMARY_DOC);
    let page0 = doc.new_element(doc.root(), "page");
    let menu0 = doc.new_element(page0, "menu");
    assert_eq!(doc.parent(menu0), Some(NodeRef::new(PRIMARY_DOC, 2)));
    doc.retag(4);
    assert_eq!(doc.doc_id, 4);
    assert_eq!(Tree::doc_id(&doc), 4);
    assert_eq!(doc.root(), NodeRef::new(4, 0));
    // The handles captured BEFORE the retag still carry doc 0 — that is the
    // bug; after it they are 4/2 and 4/3.
    let page = NodeRef::new(4, 2);
    let menu = NodeRef::new(4, 3);
    assert_eq!(doc.parent(page), Some(NodeRef::new(4, 0)));
    assert_eq!(doc.parent(menu), Some(page));
    assert_eq!(doc.children(doc.root()).to_vec(), vec![page]);
    assert_eq!(doc.children(page).to_vec(), vec![menu]);
}

#[test]
fn node_set_base_writes_the_xml_base_attribute() {
    // xmlNodeSetBase (tree-2.11.9.c:5344-5395): the value goes
    // into the element's `xml:base` through xmlSetNsProp, bound to the
    // hidden `xml` namespace node.
    let mut doc = Document::new();
    let e = doc.new_element(doc.root(), "a");
    doc.node_set_base(e, "sub/a.xml");
    assert_eq!(doc.xml_base(e).as_deref(), Some("sub/a.xml"));
    // xmlSetNsProp DEDUPLICATES by (local name, namespace): a second call
    // UPDATES the attribute in place instead of appending a second one.
    doc.node_set_base(e, "other.xml");
    assert_eq!(doc.xml_base(e).as_deref(), Some("other.xml"));
    assert_eq!(doc.attributes(e).len(), 1);
    // An EMPTY value still stands.
    doc.node_set_base(e, "");
    assert_eq!(doc.xml_base(e).as_deref(), Some(""));
    // The walk resolves the attribute against the document URL, which is
    // what the XInclude fixup compares at :1584.
    doc.url = Some("file:/a/b.xml".to_string());
    assert_eq!(doc.node_base(e).as_deref(), Some("file:/a/b.xml"));
}

#[test]
fn node_set_base_applies_path_to_uri() {
    // xmlNodeSetBase runs xmlPathToURI on the value (tree-2.11.9.c:5388). The filed "unreachable"
    // simplification was wrong: the fixup's RAW `xml:base` can carry a backslash, a space or a
    // drive path, and the judge transforms all of them. xmlPathToURI's tail is PLATFORM-SPLIT
    // (uri-2.11.9.c:2552-2568): on Windows the drive path becomes `file:/C:/sub`, on Linux it is
    // percent-escaped verbatim.
    let mut doc = Document::new();
    let e = doc.new_element(doc.root(), "a");
    if cfg!(windows) {
        doc.node_set_base(e, "C:\\sub");
        assert_eq!(doc.xml_base(e).as_deref(), Some("file:/C:/sub"));
        doc.node_set_base(e, "sub\\x");
        assert_eq!(doc.xml_base(e).as_deref(), Some("sub/x"));
    } else {
        doc.node_set_base(e, "C:\\sub");
        assert_eq!(doc.xml_base(e).as_deref(), Some("C%3A%5Csub"));
        doc.node_set_base(e, "sub\\x");
        assert_eq!(doc.xml_base(e).as_deref(), Some("sub%5Cx"));
    }
    doc.node_set_base(e, "a b");
    assert_eq!(doc.xml_base(e).as_deref(), Some("a%20b"));
    // A value that parses stands verbatim (a5-a7 controls).
    doc.node_set_base(e, "sub/");
    assert_eq!(doc.xml_base(e).as_deref(), Some("sub/"));
}

#[test]
fn node_base_falls_back_to_the_document_url() {
    // xmlNodeGetBase (libxml2 tree.c:4982): with no xml:base on
    // the ancestor chain the answer is `doc->URL`, and the document node
    // itself answers the same.
    let mut doc = Document::with_doc(PRIMARY_DOC);
    doc.url = Some("http://x.example/a/b.xml".to_string());
    let page = doc.new_element(doc.root(), "page");
    assert_eq!(
        doc.node_base(page).as_deref(),
        Some("http://x.example/a/b.xml")
    );
    assert_eq!(
        doc.node_base(doc.root()).as_deref(),
        Some("http://x.example/a/b.xml")
    );
    // No URL and no xml:base → None (libxslt returns NULL).
    let mut bare = Document::with_doc(PRIMARY_DOC);
    let e = bare.new_element(bare.root(), "page");
    assert_eq!(bare.node_base(e), None);
}

#[test]
fn node_base_keeps_the_escapes() {
    // `xmlBuildURI` unescapes and escapes again (uri.c:2142): `%5C` never becomes a separator.
    let mut doc = Document::with_doc(PRIMARY_DOC);
    doc.url = Some("input.xml".to_string());
    let inc = doc.new_element(doc.root(), "include");
    let xml = doc.xml_namespace();
    doc.set_ns_attribute(inc, "base", "sub%5Cx", Some(xml));
    assert_eq!(doc.node_base(inc).as_deref(), Some("sub%5Cx"));
    // An escape the serializer must re-emit: the raw byte survives as %E9.
    doc.set_ns_attribute(inc, "base", "sub/%E9x/", Some(xml));
    assert_eq!(doc.node_base(inc).as_deref(), Some("sub/%E9x/"));
    // :5466-5470 — a link that does not parse ends the walk with NULL.
    doc.set_ns_attribute(inc, "base", "a b", Some(xml));
    assert_eq!(doc.node_base(inc), None);
    // No attribute at all: the document URL.
    doc.set_ns_attribute_opt(inc, "base", None, Some(xml));
    assert_eq!(doc.node_base(inc).as_deref(), Some("input.xml"));
}

#[test]
fn with_doc_tags_every_node_with_the_documents_id() {
    // A fragment document carries its own id; every node it hands out
    // (root, the xml ns node, created nodes) is tagged with it, and the
    // Tree impl reports it (what TreeSet dispatches on).
    let mut doc = Document::with_doc(7);
    assert_eq!(doc.doc_id, 7);
    assert_eq!(Tree::doc_id(&doc), 7);
    assert_eq!(doc.root(), NodeRef::new(7, 0));
    assert_eq!(doc.xml_namespace(), NodeRef::new(7, 1));
    let r = doc.new_element(doc.root(), "r");
    assert_eq!(r, NodeRef::new(7, 2));
    let a = doc.set_attribute(r, "x", "1");
    assert_eq!(a, NodeRef::new(7, 3));
    // the primary document keeps id 0 — every existing handle unchanged
    let mut primary = Document::new();
    assert_eq!(primary.doc_id, PRIMARY_DOC);
    assert_eq!(primary.root(), NodeRef::primary(0));
    assert_eq!(
        primary.new_element(primary.root(), "r"),
        NodeRef::primary(2)
    );
}

#[test]
fn reset_restores_the_initial_empty_state() {
    // xsltReleaseRVT clears the tree (xmlFreeNodeList) and the ID
    // table (xmlFreeIDTable) before caching the container for reuse
    // (variables.c:369-377); reset is that step — the DocId is kept and the
    // arena shrinks back to the root + the hidden xml ns node.
    let mut doc = Document::with_doc(3);
    let r = doc.new_element(doc.root(), "r");
    let attr = doc.set_attribute(r, "id", "x1");
    doc.add_id("x1", attr);
    doc.add_ref("x1", attr);
    doc.push_text(r, "content");
    doc.reset();
    assert_eq!(doc.doc_id, 3);
    assert_eq!(doc.nodes.len(), 2);
    assert_eq!(doc.root(), NodeRef::new(3, 0));
    assert_eq!(doc.xml_namespace(), NodeRef::new(3, 1));
    assert!(doc.get_id("x1").is_none());
    assert!(doc.get_refs("x1").is_empty());
    // The reset document is fully usable — new nodes keep numbering on.
    let r2 = doc.new_element(doc.root(), "r2");
    assert_eq!(r2, NodeRef::new(3, 2));
}

// ---- XPath engine bridge ------------------------------------

fn xpath_eval(doc: &Document, expr: &str, pfx: &dyn PrefixResolver) -> Result<Value, EvalError> {
    let e = safexslt_xpath::parser::parse(expr).unwrap_or_else(|e| panic!("parse {expr:?}: {e:?}"));
    let ev = Evaluator::new(doc, pfx);
    ev.eval(&e, &Context::top(doc.root()))
}

fn xpath_str(doc: &Document, expr: &str, pfx: &dyn PrefixResolver) -> String {
    let v = xpath_eval(doc, expr, pfx).unwrap_or_else(|e| panic!("eval {expr:?}: {e:?}"));
    v.as_string(&|n: NodeRef| doc.string_value(n))
}

#[test]
fn document_is_an_xpath_tree() {
    let doc =
        parse(b"<r xmlns:d=\"urn:d\"><a x=\"1\">text</a><d:b>pref</d:b><!--c--></r>").unwrap();
    let no = MapResolver::default();
    let d = MapResolver(BTreeMap::from([("d".to_string(), "urn:d".to_string())]));
    // attribute + element navigation, string-value, core functions.
    // NOTE: an unprefixed name test matches only elements in NO namespace
    // (libxml2 quirk, eval.rs node_test :708) — so `//a` finds the
    // unprefixed <a> and never the <d:b>.
    assert_eq!(xpath_str(&doc, "//a/@x", &no), "1");
    assert_eq!(xpath_str(&doc, "string(//a)", &no), "text");
    assert_eq!(xpath_str(&doc, "count(//a)", &no), "1");
    assert_eq!(xpath_str(&doc, "count(//comment())", &no), "1");
    // reverse axis result re-sorted into document order:
    // d:b's preceding-sibling element is a, string-value "text"
    assert_eq!(xpath_str(&doc, "//d:b/preceding-sibling::*", &d), "text");
    // prefixed name test resolves through the stylesheet namespaces
    assert_eq!(xpath_str(&doc, "//d:b", &d), "pref");
    // undefined prefix → UndefinedPrefix
    assert_eq!(
        xpath_eval(&doc, "//zz:b", &d),
        Err(EvalError::UndefinedPrefix("zz".into()))
    );
    // namespace axis: the predefined xml node first, then declarations
    match xpath_eval(&doc, "//r/namespace::*", &d) {
        Ok(Value::Nodes(nodes)) => {
            assert_eq!(nodes.len(), 2);
            assert_eq!(
                doc.string_value(nodes[0]),
                "http://www.w3.org/XML/1998/namespace"
            );
            assert_eq!(doc.string_value(nodes[1]), "urn:d");
        }
        Ok(other) => panic!("expected node-set, got {other:?}"),
        Err(e) => panic!("eval: {e:?}"),
    }
}

#[test]
fn document_id_table_feeds_id_function() {
    let no = MapResolver::default();
    // DTD-declared ID (registered at tree-build time)
    let doc =
        parse(b"<!DOCTYPE r [<!ATTLIST e id ID #IMPLIED>]>\n<r><e id=\"foo\">x</e></r>").unwrap();
    assert_eq!(xpath_str(&doc, "id('foo')", &no), "x");
    assert_eq!(xpath_str(&doc, "count(id('foo'))", &no), "1");
    assert_eq!(xpath_str(&doc, "count(id('nope'))", &no), "0");
    // xml:id registers without any DTD
    let doc2 = parse(b"<r xml:id=\"foo\"><e>bar</e></r>").unwrap();
    assert_eq!(xpath_str(&doc2, "id('foo')", &no), "bar");
}

#[test]
fn xslt_hooks_wire_into_the_document_evaluator() {
    // The this code hooks across the crate boundary: a registered function
    // (current()-style) and a variable resolver over a parsed document.
    struct CurrentFn;
    impl XsltFunction for CurrentFn {
        fn call(
            &self,
            _tree: &dyn Tree,
            state: &FnState,
            _args: &[Value],
        ) -> Result<Value, EvalError> {
            Ok(Value::Nodes(vec![state.node]))
        }
    }
    struct FnTable(Vec<(&'static str, Box<dyn XsltFunction>)>);
    impl FnResolver for FnTable {
        fn lookup(&self, local: &str, ns_uri: Option<&str>) -> Option<&dyn XsltFunction> {
            if ns_uri.is_some() {
                return None;
            }
            self.0
                .iter()
                .find(|(n, _)| *n == local)
                .map(|(_, f)| f.as_ref())
        }
    }
    struct Vars(Vec<(&'static str, Value)>);
    impl VarResolver for Vars {
        fn lookup(&self, name: &str, ns_uri: Option<&str>) -> Result<Option<Value>, EvalError> {
            if ns_uri.is_some() {
                return Ok(None);
            }
            Ok(self
                .0
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| v.clone()))
        }
    }

    let doc = parse(b"<r><a>1</a></r>").unwrap();
    let r = doc.children(doc.root())[0];
    let a = doc.children(r)[0];
    let no = MapResolver::default();
    let vars = Vars(vec![("v", Value::Str("val".into()))]);
    let funcs = FnTable(vec![("current", Box::new(CurrentFn))]);
    let ev = Evaluator {
        tree: &doc,
        prefixes: &no,
        vars: Some(&vars),
        funcs: Some(&funcs),
        log: None,
    };
    // variable resolves against the parsed document's context
    let e1 = safexslt_xpath::parser::parse("$v").unwrap();
    assert_eq!(
        ev.eval(&e1, &Context::top(doc.root())).unwrap(),
        Value::Str("val".into())
    );
    // current() returns the context node as a node-set
    let e2 = safexslt_xpath::parser::parse("name(current())").unwrap();
    let ctx = Context {
        node: a,
        proximity_position: 1,
        context_size: 1,
    };
    let v = ev.eval(&e2, &ctx).unwrap();
    assert_eq!(v.as_string(&|n: NodeRef| doc.string_value(n)), "a");
}

#[test]
fn replace_with_splices_children_into_the_node_slot() {
    // The xsl:text child-move primitive: the new children take `node`'s
    // slot in document order; `node` ends up detached and childless.
    let mut doc = Document::new();
    let root = doc.root();
    let a = doc.new_element(root, "a");
    let b = doc.new_element(root, "b");
    let c = doc.new_element(root, "c");
    // x and y are b's children — in the real move, new_children are
    // attached to `node` (xslt.c:5007-5014 unlinks each child of `node`
    // and re-inserts it before `node`).
    let x = doc.new_element(b, "x");
    let y = doc.new_element(b, "y");
    assert_eq!(doc.children(root), &[a, b, c][..]);
    assert_eq!(doc.children(b), &[x, y][..]);
    doc.replace_with(b, vec![x, y]);
    assert_eq!(doc.children(root), &[a, x, y, c][..]);
    assert_eq!(doc.parent(x), Some(root));
    assert_eq!(doc.parent(y), Some(root));
    assert_eq!(doc.parent(b), None);
    assert!(doc.children(b).is_empty());
    // The detached node is unreachable from every walk.
    assert!(!doc.document_order().contains(&b));
}

/// The reconciliation's re-ordering primitive. The ids keep their
/// places in the arena (nothing is minted or freed) and every child's parent
/// is reset, so a pulled-back node that was appended at the END lands where
/// the twin has it.
#[test]
fn set_children_puts_the_children_in_the_given_order() {
    let mut doc = Document::new();
    let root = doc.root();
    let o = doc.new_element(root, "o");
    // The engine appends `tail`; the reconciliation later pulls `data` back
    // under `o` — which APPENDS it after `tail`.
    let tail = doc.new_element(o, "tail");
    let data = doc.new_element(o, "data");
    assert_eq!(doc.children(o), &[tail, data][..]);
    let before = doc.nodes.len();
    // The twin's order: `data` first, then `tail`.
    doc.set_children(o, vec![data, tail]);
    assert_eq!(doc.children(o), &[data, tail][..]);
    assert_eq!(doc.parent(data), Some(o));
    assert_eq!(doc.parent(tail), Some(o));
    // NOTHING was minted: the same two ids, in a new order.
    assert_eq!(doc.nodes.len(), before);
    assert!(doc.document_order().contains(&data));
    assert!(doc.document_order().contains(&tail));
}

#[test]
fn node_content_distinguishes_null_and_empty_pi_content() {
    // `Tree::node_content` returns the RAW node
    // content — the parser's None (`<?none?>`, libxml2 NULL content) vs
    // Some("") (`<?blank ?>`) survives, which `string_value` conflates.
    // xsl:copy passes it to xmlNewDocPI verbatim (transform.c:3975).
    use safexslt_xpath::eval::Tree;
    let doc = parse(b"<a><?none?><?blank ?></a>").unwrap();
    let a = doc.children(doc.root())[0];
    let pis: Vec<_> = doc
        .children(a)
        .iter()
        .copied()
        .filter(|&c| doc.get(c).kind == NodeKind::Pi)
        .collect();
    assert_eq!(pis.len(), 2);
    assert_eq!(doc.get(pis[0]).name, "none");
    assert_eq!(Tree::node_content(&doc, pis[0]), None);
    assert_eq!(Tree::node_content(&doc, pis[1]), Some(String::new()));
    // string_value conflates both forms into "".
    assert_eq!(doc.string_value(pis[0]), "");
    assert_eq!(doc.string_value(pis[1]), "");
    // An element's raw content is None (libxml2 keeps node->content NULL
    // for elements); its string-value is the text-descendant concat.
    assert_eq!(Tree::node_content(&doc, a), None);
    assert_eq!(doc.string_value(a), "");
}

// ------------------------------------------------------------------
// push_text_result — the cdata-section branch.
// ------------------------------------------------------------------

#[test]
fn push_text_result_cdata_create_and_merge() {
    let mut doc = Document::new();
    let a = doc.new_element(doc.root(), "a");
    // First push into a childless element: a fresh CDATA node (Text kind,
    // cdata flag set, noenc false — xmlNewCDataBlock carries no name).
    let n1 = doc.push_text_result(a, "x", false, true, false);
    assert_eq!(doc.get(n1).kind, NodeKind::Text);
    assert!(doc.get(n1).cdata);
    assert!(!doc.get(n1).noenc);
    assert_eq!(doc.get(n1).value.as_deref(), Some("x"));
    // Second push: merges into the trailing CDATA sibling
    // (xsltAddTextString, transform.c:923-926).
    let n2 = doc.push_text_result(a, "y", false, true, false);
    assert_eq!(n2, n1);
    assert_eq!(doc.get(n1).value.as_deref(), Some("xy"));
    assert_eq!(doc.children(a).len(), 1);
    // Empty text still creates/merges (xsltCopyTextString has no empty
    // guard — xsl:number relies on this: `<![CDATA[]>`).
    doc.push_text_result(a, "", false, true, false);
    assert_eq!(doc.get(n1).value.as_deref(), Some("xy"));
}

#[test]
fn push_text_result_plain_and_marker_rules() {
    let mut doc = Document::new();
    let a = doc.new_element(doc.root(), "a");
    // Plain pushes merge on marker match (the simple rule).
    doc.push_text_result(a, "x", false, false, false);
    doc.push_text_result(a, "y", false, false, false);
    assert_eq!(doc.children(a).len(), 1);
    assert_eq!(doc.get(doc.children(a)[0]).value.as_deref(), Some("xy"));
    // A marked push stays a separate node.
    let m = doc.push_text_result(a, "<", true, false, false);
    assert_eq!(doc.children(a).len(), 2);
    assert!(doc.get(m).noenc);
    // A cdata push after plain/marked text creates a NEW CDATA node —
    // the merge branch requires a trailing CDATA sibling (:923-926).
    let c = doc.push_text_result(a, "raw", false, true, false);
    assert_eq!(doc.children(a).len(), 3);
    assert!(doc.get(c).cdata);
    // Plain and marked text NEVER merge into a CDATA sibling: the C
    // merge checks `name == xmlStringText` (:946-950) and a CDATA node
    // has no name — each push makes its own node.
    let p = doc.push_text_result(a, "tail", false, false, false);
    assert_eq!(doc.children(a).len(), 4);
    assert!(!doc.get(p).cdata);
    let mk = doc.push_text_result(a, "mk", true, false, false);
    assert_eq!(doc.children(a).len(), 5);
    assert!(!doc.get(mk).cdata);
    assert!(doc.get(mk).noenc);
    // push_text_marked keeps the same no-merge-into-CDATA rule.
    let q = doc.push_text_marked(a, "q", false);
    assert_eq!(doc.children(a).len(), 6);
    assert!(!doc.get(q).cdata);
}

#[test]
fn push_text_owned_matches_the_borrowed_rules() {
    let mut doc = Document::new();
    let a = doc.new_element(doc.root(), "a");
    // The owned buffer becomes the node's value; a second owned push merges
    // into it (same id), exactly like push_text.
    let n1 = doc.push_text_owned(a, "x".to_string());
    assert_eq!(doc.get(n1).kind, NodeKind::Text);
    assert_eq!(doc.get(n1).value.as_deref(), Some("x"));
    let n2 = doc.push_text_owned(a, "y".to_string());
    assert_eq!(n2, n1);
    assert_eq!(doc.get(n1).value.as_deref(), Some("xy"));
    assert_eq!(doc.children(a).len(), 1);
    // A marked owned push stays a separate node (the noenc marker rule).
    let m = doc.push_text_marked_owned(a, "<".to_string(), true);
    assert_eq!(doc.children(a).len(), 2);
    assert!(doc.get(m).noenc);
    // Plain text after marked text does NOT merge (the marker rule) — a new
    // node; the borrowed form still merges plain-with-plain (regression).
    let n3 = doc.push_text(a, "tail");
    assert_eq!(doc.children(a).len(), 3);
    assert_ne!(n3, n1);
    let n4 = doc.push_text(a, "!");
    assert_eq!(n4, n3);
    assert_eq!(doc.get(n3).value.as_deref(), Some("tail!"));
}

#[test]
fn prepend_element_inserts_as_the_first_child() {
    // htmlSetMetaEncoding's meta creation (HTMLtree.c:274-277)
    // — both branches (empty head → xmlAddChild, else xmlAddPrevSibling
    // on the first child) put the new node FIRST.
    let mut doc = Document::new();
    let head = doc.new_element(doc.root(), "head");
    // Empty parent → the prepend IS the only child.
    let m1 = doc.prepend_element(head, "meta");
    assert_eq!(doc.children(head), &[m1][..]);
    assert_eq!(doc.parent(m1), Some(head));
    assert_eq!(doc.get(m1).kind, NodeKind::Element);
    assert_eq!(doc.get(m1).name, "meta");
    // Non-empty parent → inserted BEFORE the existing first child (m1
    // stays where it was: [m2, m1, title]).
    let title = doc.new_element(head, "title");
    let m2 = doc.prepend_element(head, "meta");
    assert_eq!(doc.children(head), &[m2, m1, title][..]);
    assert_eq!(doc.parent(m2), Some(head));
    // Attributes and text still work on the prepended node.
    doc.set_attribute(m2, "http-equiv", "Content-Type");
    assert_eq!(doc.attributes(m2).len(), 1);
}

#[test]
fn docord_answers_the_arena_index_while_the_build_is_append_only() {
    // The parser appends in preorder (elements minted at the start tag), so
    // the arena index IS the docord number libxml2 stamps (xpath.c:3237).
    use safexslt_xpath::eval::Tree;
    let doc = parse(b"<a><b/></a>").unwrap();
    let root = doc.root();
    let a = doc.children(root)[0];
    let b = doc.children(a)[0];
    assert_eq!(Tree::docord(&doc, a), Some(a.node));
    assert_eq!(Tree::docord(&doc, b), Some(b.node));
    // An append-only fragment build (a result-tree slot) keeps it valid too.
    let mut rt = Document::with_doc(1);
    let rt_root = rt.root();
    let e1 = rt.new_element(rt_root, "e1");
    let e2 = rt.new_element(rt_root, "e2");
    assert_eq!(Tree::docord(&rt, e1), Some(e1.node));
    assert_eq!(Tree::docord(&rt, e2), Some(e2.node));
}

#[test]
fn docord_goes_when_a_road_reorders_or_inserts_out_of_place() {
    use safexslt_xpath::eval::Tree;
    // replace_with — XInclude's splice puts included copies (minted at the
    // END of the arena) into the middle of the child list.
    let mut doc = Document::new();
    let root = doc.root();
    let a = doc.new_element(root, "a");
    let b = doc.new_element(root, "b");
    let x = doc.new_element(b, "x");
    assert_eq!(Tree::docord(&doc, a), Some(a.node));
    doc.replace_with(b, vec![x]);
    assert_eq!(Tree::docord(&doc, a), None);
    // A reclaimed slot (reset) starts fresh: the stamp is valid again.
    doc.reset();
    let a2 = doc.new_element(doc.root(), "a2");
    assert_eq!(Tree::docord(&doc, a2), Some(a2.node));
    // set_children — the capi pull-back re-orders ids minted in any order.
    let mut doc2 = Document::new();
    let o = doc2.new_element(doc2.root(), "o");
    let t1 = doc2.new_element(o, "t1");
    let t2 = doc2.new_element(o, "t2");
    doc2.set_children(o, vec![t2, t1]);
    assert_eq!(Tree::docord(&doc2, o), None);
    // prepend_element — the HTML serializer's meta goes FIRST in the list
    // but LAST in the arena.
    let mut doc3 = Document::new();
    let head = doc3.new_element(doc3.root(), "head");
    doc3.prepend_element(head, "meta");
    assert_eq!(Tree::docord(&doc3, head), None);
    // append_child — re-parents a node whose index may precede its new
    // siblings.
    let mut doc4 = Document::new();
    let r = doc4.root();
    let p = doc4.new_element(r, "p");
    let _q = doc4.new_element(r, "q");
    let old = doc4.new_element(p, "old");
    doc4.append_child(r, old);
    assert_eq!(Tree::docord(&doc4, p), None);
}

// ------------------------------------------------------------------
// deep_copy_into — xmlStaticCopyNode extended=1 (tree.c:3860).
// ------------------------------------------------------------------

#[test]
fn deep_copy_into_copies_a_subtree_with_its_bindings() {
    let src = sample();
    let docel = src.children(src.root())[0];
    let child = src.children(docel)[1];
    let mut target = Document::new();
    let copy = src.deep_copy_into(child, &mut target);

    // the copy hangs under target's root
    assert_eq!(target.children(target.root()), &[copy][..]);
    assert_eq!(target.get(copy).kind, NodeKind::Element);
    assert_eq!(target.get(copy).name, "child");

    // the default-namespace binding: the declaration lives on docel in the
    // source, so the copy gets a fresh "" declaration at the top of the tree
    let def = target.get(copy).ns.expect("default ns binding");
    assert_eq!(target.get(def).name, "");
    assert_eq!(target.get(def).value.as_deref(), Some("urn:default"));
    assert_eq!(target.parent(def), Some(copy));

    // children: text, then <b>
    let kids = target.children(copy);
    assert_eq!(kids.len(), 2);
    assert_eq!(target.get(kids[0]).kind, NodeKind::Text);
    assert_eq!(target.get(kids[0]).value.as_deref(), Some("text"));
    let b = kids[1];
    assert_eq!(target.get(b).name, "b");
    // <b>'s binding is the same source declaration, found in the new scope
    assert_eq!(target.get(b).ns, Some(def));
    assert_eq!(
        target.get(target.children(b)[0]).value.as_deref(),
        Some("more")
    );

    // the x:a attribute: its declaration is on docel, out of the copied
    // subtree's scope, so it is re-declared on the copy
    let attrs = target.attributes(copy);
    assert_eq!(attrs.len(), 1);
    assert_eq!(target.get(attrs[0]).name, "a");
    assert_eq!(target.get(attrs[0]).value.as_deref(), Some("1"));
    let x = target.get(attrs[0]).ns.expect("x:a binding");
    assert_eq!(target.get(x).name, "x");
    assert_eq!(target.get(x).value.as_deref(), Some("urn:x"));
    assert_eq!(target.parent(x), Some(copy));
}

#[test]
fn entity_ref_node_string_value_and_copy() {
    // An EntityRef node is a leaf carrying its name (value None).
    // string-value is empty — value-of / collect_text never see it — and
    // deep_copy_into (the copy-of / document() path) carries it verbatim.
    let mut doc = Document::new();
    let root = doc.root();
    let r = doc.new_element(root, "r");
    doc.push_text(r, "a");
    let e = doc.push_entity_ref(r, "e");
    doc.push_text(r, "b");
    assert_eq!(doc.get(e).kind, NodeKind::EntityRef);
    assert_eq!(doc.get(e).name, "e");
    assert!(doc.get(e).value.is_none());
    assert_eq!(doc.string_value(e), "");
    assert_eq!(doc.string_value(r), "ab");
    // deep copy keeps the entity-ref node in place between the text runs
    let mut target = Document::new();
    let copy = doc.deep_copy_into(r, &mut target);
    let kids = target.children(copy);
    assert_eq!(kids.len(), 3);
    assert_eq!(target.get(kids[0]).kind, NodeKind::Text);
    assert_eq!(target.get(kids[0]).value.as_deref(), Some("a"));
    assert_eq!(target.get(kids[1]).kind, NodeKind::EntityRef);
    assert_eq!(target.get(kids[1]).name, "e");
    assert_eq!(target.get(kids[2]).kind, NodeKind::Text);
    assert_eq!(target.get(kids[2]).value.as_deref(), Some("b"));
}

#[test]
fn deep_copy_into_binds_xml_attributes_to_the_target_xml_namespace() {
    let src = parse(b"<r><e xml:id=\"x\">t</e></r>").unwrap();
    let r = src.children(src.root())[0];
    let e = src.children(r)[0];
    let src_attr = src.attributes(e)[0];
    // the parser binds xml:id to the document's hidden xml node
    assert_eq!(src.get(src_attr).ns, Some(src.xml_namespace()));

    let mut target = Document::new();
    let copy = src.deep_copy_into(e, &mut target);

    let attrs = target.attributes(copy);
    assert_eq!(attrs.len(), 1);
    assert_eq!(target.get(attrs[0]).name, "id");
    // bound to the target's OWN hidden xml node, never re-declared
    assert_eq!(target.get(attrs[0]).ns, Some(target.xml_namespace()));
    assert!(target.namespace_declarations(copy).is_empty());
    assert_eq!(
        target.get(target.children(copy)[0]).value.as_deref(),
        Some("t")
    );
}

#[test]
fn set_attribute_opt_keeps_an_absent_value_absent() {
    // The HTML reader builds attributes with NO value (a
    // valueless non-boolean attribute — SAX2.c:1352-1357 creates the text
    // child only when `value != NULL`). `None` must stay `None`, not "" —
    // the HTML serializer dumps the two differently (HTMLtree.c:687).
    let mut doc = Document::new();
    let root = doc.root();
    let e = doc.new_element(root, "e");
    let bare = doc.set_attribute_opt(e, "foo", None);
    let empty = doc.set_attribute(e, "bar", "");
    let valued = doc.set_attribute(e, "baz", "1");
    assert_eq!(doc.get(bare).value, None);
    assert_eq!(doc.get(empty).value.as_deref(), Some(""));
    assert_eq!(doc.get(valued).value.as_deref(), Some("1"));
    // Same name, same binding: appended in order, all owned by `e`.
    assert_eq!(doc.attributes(e), &[bare, empty, valued][..]);
    for a in [bare, empty, valued] {
        assert_eq!(doc.get(a).kind, NodeKind::Attribute);
        assert_eq!(doc.parent(a), Some(e));
    }
    // An explicit Some is the same as set_attribute.
    let again = doc.set_attribute_opt(e, "qux", Some("2"));
    assert_eq!(doc.get(again).value.as_deref(), Some("2"));
}

#[test]
fn set_attribute_owned_matches_the_borrowed_form() {
    // The parser's start-tag road MOVES the collected name and value into the
    // node (one allocation instead of two); the node must come out exactly as
    // the borrowed form builds it.
    let mut doc = Document::new();
    let root = doc.root();
    let e = doc.new_element(root, "e");
    let attr = doc.set_attribute_owned(e, "x".to_string(), Some("1".to_string()));
    assert_eq!(doc.get(attr).kind, NodeKind::Attribute);
    assert_eq!(doc.get(attr).name, "x");
    assert_eq!(doc.get(attr).value.as_deref(), Some("1"));
    assert_eq!(doc.get(attr).parent, Some(e));
    assert_eq!(doc.attributes(e), &[attr][..]);
    // An owned ABSENT value stays absent, like set_attribute_opt's None.
    let bare = doc.set_attribute_owned(e, "foo".to_string(), None);
    assert_eq!(doc.get(bare).value, None);
    assert_eq!(doc.attributes(e), &[attr, bare][..]);
}

#[test]
fn split_qname2_matches_libxml2() {
    // 2.11.9 tree.c:267 — unlike xmlSplitQName3, a trailing ':' DOES split.
    assert_eq!(split_qname2("href"), ("href".to_string(), None));
    assert_eq!(
        split_qname2("xi:href"),
        ("href".to_string(), Some("xi".to_string()))
    );
    assert_eq!(split_qname2(":href"), (":href".to_string(), None));
    assert_eq!(
        split_qname2("xi:"),
        ("".to_string(), Some("xi".to_string()))
    );
    assert_eq!(
        split_qname2("a:b:c"),
        ("b:c".to_string(), Some("a".to_string()))
    );
    assert_eq!(split_qname2(""), ("".to_string(), None));
}

#[test]
fn dtd_attr_default_gates_and_keys() {
    // xmlHasProp's DTD branch (2.11.9 tree.c:6794-6812).
    let mut doc = Document::new();
    doc.attr_defaults.insert(
        ("include".to_string(), "href".to_string(), None),
        Some("res.xml".to_string()),
    );
    // No DOCTYPE -> doc->intSubset == NULL -> the branch is never reached.
    assert_eq!(doc.dtd_attr_default("include", "href"), None);
    doc.has_int_subset = true;
    assert_eq!(
        doc.dtd_attr_default("include", "href").as_deref(),
        Some("res.xml")
    );
    // The element key is the element's LOCAL name (node->name), so an
    // ATTLIST that names the element WITH its prefix is a different key.
    assert_eq!(doc.dtd_attr_default("xi:include", "href"), None);
    // The attribute name is split (valid.c:3387): a prefixed declaration
    // does not answer an unprefixed lookup.
    doc.attr_defaults.insert(
        (
            "include".to_string(),
            "href".to_string(),
            Some("xi".to_string()),
        ),
        Some("p.xml".to_string()),
    );
    assert_eq!(
        doc.dtd_attr_default("include", "href").as_deref(),
        Some("res.xml")
    );
    // #IMPLIED / #REQUIRED store no value: the C's `defaultValue != NULL`
    // test fails, so the lookup answers nothing.
    doc.attr_defaults
        .insert(("doc".to_string(), "href".to_string(), None), None);
    assert_eq!(doc.dtd_attr_default("doc", "href"), None);
    assert_eq!(doc.dtd_attr_default("doc", ":href"), None);
    assert_eq!(doc.dtd_attr_default("missing", "href"), None);
}

#[test]
fn declare_attr_default_is_first_wins() {
    // The copy-IN setter: the FIRST declaration wins, and a
    // NO-value declaration (#IMPLIED/#REQUIRED) still blocks a later one —
    // exactly the parse road's rule (parser.rs:2213, valid.c:1682) and the
    // C's search-stop (tree.c:6302-6305: extSubset is consulted only when
    // the internal lookup found NO declaration at all).
    let mut doc = Document::new();
    doc.has_int_subset = true;
    doc.declare_attr_default("include".into(), "href".into(), None, Some("a.xml".into()));
    doc.declare_attr_default("include".into(), "href".into(), None, Some("b.xml".into()));
    assert_eq!(
        doc.dtd_attr_default("include", "href").as_deref(),
        Some("a.xml")
    );
    // a no-value declaration recorded first stops the search (None back)
    doc.declare_attr_default("doc".into(), "note".into(), None, None);
    doc.declare_attr_default("doc".into(), "note".into(), None, Some("x".into()));
    assert_eq!(doc.dtd_attr_default("doc", "note"), None);
    // the prefix is part of the key: a prefixed declaration does not shadow
    // the unprefixed one, and each is queried through its own split
    doc.declare_attr_default(
        "include".into(),
        "href".into(),
        Some("xi".into()),
        Some("p.xml".into()),
    );
    assert_eq!(
        doc.dtd_attr_default("include", "xi:href").as_deref(),
        Some("p.xml")
    );
    assert_eq!(
        doc.dtd_attr_default("include", "href").as_deref(),
        Some("a.xml")
    );
}

#[test]
fn tree_line_accessor_reads_the_stamped_line() {
    // The accessor `saxon:line-number` reads through.
    let doc = parse("<a>\n<b/>\n</a>".as_bytes()).unwrap();
    let a = doc.children(doc.root())[0];
    let b = doc.children(a)[0];
    assert_eq!(Tree::line(&doc, a), 1);
    assert_eq!(Tree::line(&doc, b), 2);
    // A node the tree builders make outside a parse has none (libxml2
    // zero-fills xmlNewDocNode), and so has the document node itself.
    let mut fresh = Document::new();
    let r = fresh.root();
    assert_eq!(Tree::line(&fresh, r), 0);
    let e = fresh.new_element(r, "x");
    assert_eq!(Tree::line(&fresh, e), 0);
}

#[test]
fn sibling_links_track_every_child_list_mutation() {
    // The links libxml2 keeps as `node->_next` / `node->_prev` (tree.c:3525-3528,
    // :3966-3970) are maintained at every child-list mutation site; the
    // sibling asks read them instead of scanning the list.
    let mut doc = Document::new();
    let r = doc.root();
    let p = doc.new_element(r, "p");
    let a = doc.new_element(p, "a");
    let b = doc.new_element(p, "b");
    let c = doc.new_element(p, "c");

    // push chains the new child behind the previous last one.
    assert_eq!(doc.get(a).sib_next, b.node);
    assert_eq!(doc.get(b).sib_prev, a.node);
    assert_eq!(doc.get(c).sib_prev, b.node);
    assert_eq!(doc.get(c).sib_next, NO_SIB);
    assert_eq!(doc.next_sibling(a), Some(b));
    assert_eq!(doc.prev_sibling(c), Some(b));
    assert_eq!(doc.prev_sibling(a), None);

    // unlink splices the links out and clears the detached node's own
    // (xmlUnlinkNode, tree.c:3966-3970).
    doc.unlink(b);
    assert_eq!(doc.next_sibling(a), Some(c));
    assert_eq!(doc.prev_sibling(c), Some(a));
    assert_eq!(doc.get(b).sib_next, NO_SIB);
    assert_eq!(doc.get(b).sib_prev, NO_SIB);

    // replace_with chains the inserted children between `node`'s
    // neighbours (the xsl:text child-move / XInclude splice).
    let x = doc.new_detached_text("x");
    let y = doc.new_detached_text("y");
    doc.replace_with(c, vec![x, y]);
    assert_eq!(doc.next_sibling(a), Some(x));
    assert_eq!(doc.prev_sibling(x), Some(a));
    assert_eq!(doc.next_sibling(x), Some(y));
    assert_eq!(doc.prev_sibling(y), Some(x));
    assert_eq!(doc.next_sibling(y), None);
    assert_eq!(doc.get(c).sib_next, NO_SIB);
    assert_eq!(doc.get(c).sib_prev, NO_SIB);

    // set_children re-links the whole list in the given order.
    doc.set_children(p, vec![y, a, x]);
    assert_eq!(doc.next_sibling(y), Some(a));
    assert_eq!(doc.prev_sibling(a), Some(y));
    assert_eq!(doc.next_sibling(a), Some(x));
    assert_eq!(doc.prev_sibling(x), Some(a));
    assert_eq!(doc.next_sibling(x), None);
    assert_eq!(doc.prev_sibling(y), None);

    // prepend_element links the new node ahead of the old first child.
    let m = doc.prepend_element(p, "meta");
    assert_eq!(doc.next_sibling(m), Some(y));
    assert_eq!(doc.prev_sibling(y), Some(m));
    assert_eq!(doc.prev_sibling(m), None);

    // append_child links the re-parented node behind the new last child.
    doc.append_child(p, b);
    assert_eq!(doc.next_sibling(x), Some(b));
    assert_eq!(doc.prev_sibling(b), Some(x));
    assert_eq!(doc.next_sibling(b), None);
}

#[test]
fn sibling_links_agree_with_position_scans() {
    // The links must answer exactly what the old position scan answered,
    // across a sequence of mutations: for every reachable node, compare
    // next_sibling / prev_sibling against a scan of the parent's list.
    let mut doc = Document::new();
    let r = doc.root();
    let p = doc.new_element(r, "p");
    let q = doc.new_element(r, "q");
    let kids: Vec<NodeId> = (0..5)
        .map(|i| doc.new_element(p, &format!("k{i}")))
        .collect();
    let check = |doc: &Document| {
        for node in doc.document_order() {
            let (next_scan, prev_scan) = match doc.parent(node) {
                Some(par) => {
                    let s = doc.children(par);
                    match s.iter().position(|&c| c == node) {
                        Some(pos) => (
                            s.get(pos + 1).copied(),
                            pos.checked_sub(1).and_then(|i| s.get(i).copied()),
                        ),
                        None => (None, None),
                    }
                }
                None => (None, None),
            };
            assert_eq!(doc.next_sibling(node), next_scan, "next at {}", node.node);
            assert_eq!(doc.prev_sibling(node), prev_scan, "prev at {}", node.node);
        }
    };
    check(&doc);
    doc.unlink(kids[2]);
    check(&doc);
    let x = doc.new_detached_text("x");
    doc.replace_with(kids[1], vec![x]);
    check(&doc);
    doc.set_children(p, vec![kids[4], kids[0], kids[3]]);
    check(&doc);
    doc.prepend_element(q, "meta");
    check(&doc);
    doc.append_child(p, kids[2]);
    check(&doc);
}

#[test]
fn replace_with_empty_list_joins_the_neighbours() {
    // An EMPTY replacement list (the XInclude empty fallback, the xsl:text
    // child-move with no children) removes `node` and leaves `prev` and
    // `next` siblings of EACH OTHER — they must link together, not to NO_SIB.
    let mut doc = Document::new();
    let r = doc.root();
    let p = doc.new_element(r, "p");
    let a = doc.new_element(p, "a");
    let mid = doc.new_element(p, "mid");
    let b = doc.new_element(p, "b");
    doc.replace_with(mid, vec![]);
    assert_eq!(doc.children(p), &[a, b][..]);
    assert_eq!(doc.next_sibling(a), Some(b));
    assert_eq!(doc.prev_sibling(b), Some(a));
    assert_eq!(doc.get(mid).sib_next, NO_SIB);
    assert_eq!(doc.get(mid).sib_prev, NO_SIB);

    // Removing the FIRST child: `next` becomes first (sib_prev NO_SIB) and
    // links to the one after it.
    let mut doc2 = Document::new();
    let r2 = doc2.root();
    let p2 = doc2.new_element(r2, "p");
    let x = doc2.new_element(p2, "x");
    let y = doc2.new_element(p2, "y");
    let z = doc2.new_element(p2, "z");
    doc2.replace_with(x, vec![]);
    assert_eq!(doc2.next_sibling(y), Some(z));
    assert_eq!(doc2.prev_sibling(z), Some(y));
    assert_eq!(doc2.prev_sibling(y), None);

    // Removing the LAST child: `prev` becomes last (sib_next NO_SIB).
    let mut doc3 = Document::new();
    let r3 = doc3.root();
    let p3 = doc3.new_element(r3, "p");
    let x3 = doc3.new_element(p3, "x");
    let y3 = doc3.new_element(p3, "y");
    doc3.replace_with(y3, vec![]);
    assert_eq!(doc3.next_sibling(x3), None);
    assert_eq!(doc3.prev_sibling(x3), None);
}

#[test]
fn retag_keeps_sibling_links_addressable_under_the_new_id() {
    // The links are ARENA indices, so retag never touches them; the reader
    // stamps them with the document's current id — the same id retag
    // stamped the handles with.
    let mut doc = Document::with_doc(PRIMARY_DOC);
    let p = doc.new_element(doc.root(), "p");
    let a = doc.new_element(p, "a");
    let b = doc.new_element(p, "b");
    doc.retag(4);
    assert_eq!(doc.next_sibling(a), Some(NodeRef::new(4, b.node)));
    assert_eq!(doc.prev_sibling(b), Some(NodeRef::new(4, a.node)));
}
