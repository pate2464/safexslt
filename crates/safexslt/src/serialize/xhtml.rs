//! XHTML documents, recognised by their DOCTYPE (xmlsave.c, `xhtmlNodeDumpOutput`).

use super::*;

/// The XHTML namespace URI — `XHTML_NS_NAME` (2.11.9 xmlsave.c:33).
pub(super) const XHTML_NS_NAME: &str = "http://www.w3.org/1999/xhtml";

/// `xmlIsXHTML` (2.11.9 tree.c:8833): the six XHTML 1.0 ids, matched
/// EXACTLY (case-sensitive `xmlStrEqual`). A NULL id is skipped; both NULL is
/// -1, which `xmlNodeDumpOutput` turns into 0 — here that shape simply never
/// reaches this function (no DTD ⇒ no ids).
pub(super) fn is_xhtml_ids(public: Option<&str>, system: Option<&str>) -> bool {
    const PUBLIC: &[&str] = &[
        "-//W3C//DTD XHTML 1.0 Strict//EN",
        "-//W3C//DTD XHTML 1.0 Frameset//EN",
        "-//W3C//DTD XHTML 1.0 Transitional//EN",
    ];
    const SYSTEM: &[&str] = &[
        "http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd",
        "http://www.w3.org/TR/xhtml1/DTD/xhtml1-frameset.dtd",
        "http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd",
    ];
    if let Some(p) = public {
        if PUBLIC.contains(&p) {
            return true;
        }
    }
    if let Some(s) = system {
        if SYSTEM.contains(&s) {
            return true;
        }
    }
    false
}

/// `xhtmlNodeDumpOutput`'s ELEMENT arm (2.11.9 xmlsave.c:1435-1526). Every
/// non-element node kind dumps exactly as in the XML path, so [`dump_one_node`]
/// keeps those arms and delegates only elements here. The answer is the same as there.
///
/// The four differences from [`dump_node`]:
///
/// * an `html` element with NO namespace and NO declarations gains
///   ` xmlns="http://www.w3.org/1999/xhtml"` (A.3.1.1 3/, :1466-1473) — AFTER
///   the declarations, so a root that declares its own xmlns keeps exactly one;
/// * the attribute list goes through [`xhtml_attr_list`] (C.7/C.8 promotion,
///   empty boolean attributes);
/// * a top-level `html`'s `head` gets an injected Content-Type `<meta>`;
/// * an EMPTY element whose name is in the XHTML empty list AND which is not
///   in a prefixed non-XHTML namespace is written `<x />`, everything else is
///   written `<x></x>` (C.2/C.3, :1500-1526).
#[allow(clippy::too_many_arguments)]
pub(super) fn xhtml_element(
    doc: &Document,
    node: NodeId,
    root: NodeId,
    level: usize,
    format: bool,
    attr_raw: bool,
    charset: &str,
    out: &mut Vec<u8>,
) -> Option<bool> {
    let n = doc.get(node);
    if node != root && format {
        write_indent(out, level);
    }
    out.push(b'<');
    write_qname(doc, node, out);
    let nsdefs = doc.namespace_declarations(node);
    for &ns in nsdefs {
        write_ns_decl(doc, ns, out);
    }
    if n.name == "html" && n.ns.is_none() && nsdefs.is_empty() {
        push(out, " xmlns=\"");
        push(out, XHTML_NS_NAME);
        push(out, "\"");
    }
    xhtml_attr_list(doc, node, attr_raw, out);
    let addmeta = head_needs_meta(doc, node);
    if n.children.is_empty() {
        // `(cur->ns == NULL) || (cur->ns->prefix == NULL)` — an unprefixed
        // binding (no namespace, or the default namespace) counts.
        let unprefixed = match n.ns {
            None => true,
            Some(ns) => doc.get(ns).name.is_empty(),
        };
        if unprefixed && xhtml_is_empty(doc, node) && !addmeta {
            push(out, " />");
        } else {
            if addmeta {
                out.push(b'>');
                if format {
                    out.push(b'\n');
                    write_indent(out, level + 1);
                }
                push(out, &xhtml_meta(charset));
                if format {
                    out.push(b'\n');
                }
            } else {
                out.push(b'>');
            }
            push(out, "</");
            write_qname(doc, node, out);
            out.push(b'>');
        }
        None
    } else {
        out.push(b'>');
        if addmeta {
            if format {
                out.push(b'\n');
                write_indent(out, level + 1);
            }
            push(out, &xhtml_meta(charset));
        }
        // :1546-1556 — a DIRECT TEXT child unformats the subtree. NOTE the
        // XHTML arm does NOT list CDATA (unlike the XML path, :1019-1023) —
        // only XML_TEXT_NODE and XML_ENTITY_REF_NODE, and our tree has no
        // entity refs.
        let mut f = format;
        if format && n.children.iter().any(|&c| plain_text(doc, c)) {
            f = false;
        }
        if f {
            out.push(b'\n');
        }
        Some(f)
    }
}

/// The injected `<meta>` (`xhtmlNodeDumpOutput` :1512-1521 / :1540-1548).
pub(super) fn xhtml_meta(charset: &str) -> String {
    format!("<meta http-equiv=\"Content-Type\" content=\"text/html; charset={charset}\" />")
}

/// `xhtmlIsEmpty` (2.11.9 xmlsave.c:1243). The caller has already established
/// the node is an element with NO children; the remaining gates are the
/// namespace (an element in a non-XHTML namespace is never "empty") and the
/// name list — the C's first-letter `switch` is only an optimization over it.
pub(super) fn xhtml_is_empty(doc: &Document, node: NodeId) -> bool {
    let n = doc.get(node);
    if let Some(ns) = n.ns {
        if doc.get(ns).value.as_deref() != Some(XHTML_NS_NAME) {
            return false;
        }
    }
    matches!(
        n.name.as_str(),
        "area"
            | "br"
            | "base"
            | "basefont"
            | "col"
            | "frame"
            | "hr"
            | "img"
            | "input"
            | "isindex"
            | "link"
            | "meta"
            | "param"
    )
}

/// The `head`-meta scan (:1474-1500): a `head` whose parent is a TOP-LEVEL
/// `html` gets an injected Content-Type meta unless it already carries one.
/// The lookup is `xmlGetProp(tmp, "http-equiv")`, which goes through
/// `xmlHasProp` (2.11.9 tree.c:6778) and compares the LOCAL NAME ONLY — a
/// namespaced `m:http-equiv` counts too — then compares the value
/// case-insensitively.
pub(super) fn head_needs_meta(doc: &Document, node: NodeId) -> bool {
    if doc.get(node).name != "head" {
        return false;
    }
    let Some(parent) = doc.parent(node) else {
        return false;
    };
    if doc.get(parent).name != "html" {
        return false;
    }
    // `parent->parent == (xmlNodePtr) cur->doc` — the html must be a
    // top-level child of the result document.
    if doc.parent(parent) != Some(doc.root()) {
        return false;
    }
    for &child in doc.children(node) {
        let cn = doc.get(child);
        if cn.kind != NodeKind::Element || cn.name != "meta" {
            continue;
        }
        if let Some(v) = attr_by_local_name(doc, child, "http-equiv") {
            if v.eq_ignore_ascii_case("Content-Type") {
                return false;
            }
        }
    }
    true
}

/// An attribute's value by LOCAL NAME, ignoring its namespace — the
/// `xmlHasProp` rule (`xmlGetProp`, 2.11.9 tree.c:6857). The DTD-default
/// fallback is unreachable: `xmlCreateIntSubset` memsets the subset, so its
/// attribute table is NULL.
pub(super) fn attr_by_local_name(doc: &Document, elem: NodeId, name: &str) -> Option<String> {
    doc.attributes(elem)
        .iter()
        .copied()
        .find(|&a| doc.get(a).name == name)
        .map(|a| doc.get(a).value.clone().unwrap_or_default())
}

/// `xhtmlAttrListDumpOutput` (2.11.9 xmlsave.c:1308). Dumps every attribute,
/// tracking the four promoted ones, then applies C.8 (`name` → `id`) and C.7
/// (`lang` ⇄ `xml:lang`).
pub(super) fn xhtml_attr_list(doc: &Document, elem: NodeId, attr_raw: bool, out: &mut Vec<u8>) {
    let mut id: Option<NodeId> = None;
    let mut name: Option<NodeId> = None;
    let mut lang: Option<NodeId> = None;
    let mut xml_lang: Option<NodeId> = None;
    for &a in doc.attributes(elem) {
        let an = doc.get(a);
        let empty = an.value.as_deref().unwrap_or("").is_empty();
        if an.ns.is_none() && an.name == "id" {
            id = Some(a);
        } else if an.ns.is_none() && an.name == "name" {
            name = Some(a);
        } else if an.ns.is_none() && an.name == "lang" {
            lang = Some(a);
        } else if an.ns.is_some() && an.name == "lang" && qname_prefix(doc, a) == Some("xml") {
            xml_lang = Some(a);
        } else if an.ns.is_none() && empty && html_is_boolean_attr(&an.name) {
            // 2.11.9-only arm (:1334-1341): an EMPTY boolean attribute has its
            // value REPLACED BY ITS NAME in the tree, so it dumps as
            // `disabled="disabled"`. third_party 2.16.0 moved this into
            // `xmlAttrDumpOutput` as a bare name; the ORACLE is 2.11.9
            // (probe b01-b13: `disabled=""` → `disabled="disabled"`, while
            // `disabled="x"` keeps its value).
            out.push(b' ');
            write_qname(doc, a, out);
            push(out, "=\"");
            escape_attr(&an.name, out, attr_raw);
            push(out, "\"");
            continue;
        }
        write_attr(doc, a, attr_raw, out);
    }
    // C.8 — `name` becomes the `id` on the nine "named" elements.
    let named = matches!(
        doc.get(elem).name.as_str(),
        "a" | "p" | "div" | "img" | "map" | "applet" | "form" | "frame" | "iframe"
    );
    if let Some(promoted) = name.filter(|_| id.is_none() && named) {
        push(out, " id=\"");
        write_attr_value(doc, promoted, attr_raw, out);
        push(out, "\"");
    }
    // C.7 — `lang` and `xml:lang` mirror each other.
    match (lang, xml_lang) {
        (Some(l), None) => {
            push(out, " xml:lang=\"");
            write_attr_value(doc, l, attr_raw, out);
            push(out, "\"");
        }
        (None, Some(x)) => {
            push(out, " lang=\"");
            write_attr_value(doc, x, attr_raw, out);
            push(out, "\"");
        }
        _ => {}
    }
}
