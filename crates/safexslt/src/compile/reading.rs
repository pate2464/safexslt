//! Small helpers that read elements and attributes of a stylesheet the way libxslt does.

use super::*;

/// `xmlDocGetRootElement`: the first element child of the document node. A
/// well-formed document has exactly one, but the scan is defensive.
pub(super) fn stylesheet_root(doc: &Document) -> Result<NodeId, Error> {
    let root = doc.root();
    let first = doc
        .children(root)
        .iter()
        .copied()
        .find(|&c| doc.get(c).kind == NodeKind::Element);
    first.ok_or_else(|| Error::Stylesheet("empty stylesheet".into()))
}

/// `xsltParseStylesheetProcess` (xslt.c:6479): the root is a stylesheet when it
/// is an XSLT-namespace `stylesheet`/`transform`; anything else is a
/// literal-result stylesheet.
pub(super) fn root_kind(doc: &Document, root: NodeId) -> RootKind {
    if is_xslt_elem(doc, root)
        && (doc.get(root).name == "stylesheet" || doc.get(root).name == "transform")
    {
        RootKind::Stylesheet
    } else {
        RootKind::LiteralResult
    }
}

/// An element in the XSLT namespace (libxslt `IS_XSLT_ELEM`: the node's
/// namespace binding is the XSLT URI). An undefined prefix stores the full name
/// with `ns == None`, so it is not an XSLT element.
pub(crate) fn is_xslt_elem(doc: &Document, node: NodeId) -> bool {
    doc.get(node).kind == NodeKind::Element && doc.namespace_uri(node) == Some(XSLT_NS)
}

/// Read an attribute in the XSLT namespace by local name (`xmlGetNsProp(node,
/// local, XSLT_NAMESPACE)`).
pub(super) fn xslt_attr<'a>(doc: &'a Document, node: NodeId, local: &str) -> Option<&'a str> {
    doc.attributes(node)
        .iter()
        .copied()
        .find(|&a| doc.get(a).name == local && doc.namespace_uri(a) == Some(XSLT_NS))
        .and_then(|a| doc.get(a).value.as_deref())
}

/// Read an unprefixed, binding-less attribute by name — libxslt's
/// `xmlGetNsProp(node, name, NULL)` (no-namespace attributes only; a prefixed
/// or undefined-prefix name does not match). `pub(crate)`: the template
/// attribute parsing in [`crate::templates`] reads `@mode`/`@match`/
/// `@priority`/`@name` the same way (xslt.c:5424-5489).
pub(crate) fn plain_attr<'a>(doc: &'a Document, node: NodeId, name: &str) -> Option<&'a str> {
    doc.attributes(node)
        .iter()
        .copied()
        .find(|&a| doc.get(a).name == name && doc.get(a).ns.is_none())
        .and_then(|a| doc.get(a).value.as_deref())
}

/// `xmlGetProp(node, name)` (tree.c:6394 → `xmlHasProp`:6277): the FIRST
/// attribute whose name matches — the namespace binding is IGNORED (a
/// prefix-bound `f:href` matches a name-only "href" lookup: probes 5/7 round
/// 1). This is libxslt's `xsltGetNsProp` with a NULL ns (xsltutils.c:174-175
/// delegates to `xmlGetProp`) — NOT [`plain_attr`] (libxml2's
/// `xmlGetNsProp` with NULL = binding-less attributes only). Used by
/// xsltDocumentElem's static filename reads (preproc.c:574/647), the document
/// element's dynamic @href (transform.c:3450) and every serialization
/// attribute read with a NULL ns. The DTD-default fallback (`xmlHasProp`'s
/// intSubset/extSubset scan) is unreachable: DTDATTR defaults are merged into
/// the tree at parse time. An undefined-prefix attribute stores its full name
/// (parser.rs), so it does not match a bare local name — same as libxml2.
pub(crate) fn name_only_attr<'a>(doc: &'a Document, node: NodeId, name: &str) -> Option<&'a str> {
    if doc.get(node).kind != NodeKind::Element {
        return None;
    }
    doc.attributes(node)
        .iter()
        .copied()
        .find(|&a| doc.get(a).name == name)
        .and_then(|a| doc.get(a).value.as_deref())
}

/// `xsltGetCNsProp(style, node, name, XSLT_NAMESPACE)` (xsltutils.c:76): the
/// attribute matches when its name is equal AND either
/// * it carries no namespace binding while the ELEMENT is bound to
///   `namespace` (binding-less attributes on xsl elements DO match — this is
///   why [`plain_attr`], xmlGetNsProp semantics, is not enough here), or
/// * its binding's href equals `namespace`.
///
/// The DTD-default fallback (xsltutils.c:119-143) is unreachable: DTDATTR
/// defaults are merged into the tree at parse time. Used for the `xsl:`
/// instruction attributes libxslt reads this way — `@mode`, `@select`, and
/// the variable/param `@name`/`@select` (preproc.c:1273/1844).
pub(crate) fn cns_prop<'a>(
    doc: &'a Document,
    node: NodeId,
    name: &str,
    namespace: &str,
) -> Option<&'a str> {
    if doc.get(node).kind != NodeKind::Element {
        return None;
    }
    let node_href = doc.namespace_uri(node);
    for &a in doc.attributes(node) {
        let attr = doc.get(a);
        if attr.name != name {
            continue;
        }
        let matched = match attr.ns {
            None => node_href == Some(namespace),
            Some(ns) => doc.get(ns).value.as_deref() == Some(namespace),
        };
        if matched {
            return Some(attr.value.as_deref().unwrap_or(""));
        }
    }
    None
}

/// `xmlValidateQName(value, 0)` (tree.c:390) via `xmlScanName` with
/// XML_SCAN_NC (parser.c:3088): scan the prefix up to the first ':' (a valid
/// NCName), then the local part (a valid NCName); nothing may remain. Empty
/// strings, ":x", "xml:", "a:b:c" and trailing garbage are all invalid —
/// exactly what [`validate_ncname`] on each half reproduces.
pub(crate) fn validate_qname(v: &str) -> bool {
    match v.find(':') {
        None => validate_ncname(v),
        Some(idx) => validate_ncname(&v[..idx]) && validate_ncname(&v[idx + 1..]),
    }
}

/// `style->version` (xslt.c:1205, `xsltParseStylesheetOutput`): the LAST
/// `xsl:output/@version` wins, default "1.0". A literal-result stylesheet has
/// no `xsl:output`, so it stays "1.0".
pub(super) fn stylesheet_version(doc: &Document, top_level: &[(TopLevelKind, NodeId)]) -> String {
    let mut version = String::from("1.0");
    for &(k, n) in top_level {
        if k == TopLevelKind::Output {
            if let Some(v) = plain_attr(doc, n, "version") {
                version = v.to_string();
            }
        }
    }
    version
}

/// XML whitespace per libxslt's `IS_BLANK` (xslt.c:102): space, tab, LF, CR —
/// NOT Unicode spaces. `IS_BLANK_NODE` (xslt.c:108) is a text node whose
/// content is all blank.
pub(crate) fn is_blank(v: &str) -> bool {
    v.chars().all(|c| matches!(c, ' ' | '\t' | '\n' | '\r'))
}
