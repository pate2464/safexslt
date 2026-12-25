//! `xsl:strip-space` applied to the HOST's source document.
//!
//! libxslt strips the CALLER's doc IN PLACE: transform.c:6012-6013 runs
//! `xsltApplyStripSpaces(ctxt, xmlDocGetRootElement(doc))` on the very doc
//! `xsltApplyStylesheet` was handed, before the transform, so when the call
//! returns the host's tree has lost its ignorable blank text nodes
//! (source_doc.c:11-13 dumps it and counts its children after the run).
//!
//! Our road copies the host doc into the arena and the ENGINE strips that
//! copy (runtime.rs `apply_strip_spaces`, the same transform.c:5652 walk), so the
//! transform sees the stripped tree either way — but the HOST's own tree would
//! keep its whitespace. This module walks the host tree and removes the same
//! nodes, with libxml2's own `xmlUnlinkNode`/`xmlFreeNode` (already imported,
//! tree.h) so the host's allocator stays balanced (t.h:28-32's live-block count).
//!
//! The DECISION is not duplicated here: [`chain_needs_space_handling`] and
//! [`chain_elem_space_stripped`] (imports.c:322/349) live in safexslt and the
//! arena walk uses the same two functions, so the host tree and the arena tree
//! strip identically. The chain is built ONCE per apply and the walk is a flat
//! pre-order work stack — never recursion — so a deeply nested host doc cannot
//! overflow the caller's thread stack (this pass runs there; only the engine run
//! rides the deep-stack worker).
//!
//! `xsltCleanupSourceDoc` (transform.c:5764-5798, the task's other half) is a
//! faithful NO-OP here: libxslt calls it only `if (ctxt->sourceDocDirty)`
//! (:6198-6199), and that flag is set only by `xsltSetSourceNodeFlags`
//! (xsltutils.c:1959-1961) — which libxslt's key scan (keys.c:842) and
//! `generate-id()` (functions.c:798) call on nodes of the INITIAL context doc.
//! Our engine marks ARENA nodes and never writes `psvi`/`extra`/`properties` on a
//! host node (no such write exists outside the mirrors), so the flag stays 0 and
//! neither side cleans up. source_doc.c:12 confirms it: every node prints
//! `psvi 0 private 0` on both sides.

use core::ffi::{CStr, c_char};

use safexslt::compile::{Stylesheet, chain_elem_space_stripped, chain_needs_space_handling};

use crate::libxml2::{
    XML_ELEMENT_NODE, XML_TEXT_NODE, XmlChar, XmlDoc, XmlNode, xmlFreeNode,
    xmlNodeGetSpacePreserve, xmlUnlinkNode,
};
use crate::libxslt::XsltTransformContext;
use crate::stylesheet::lookup_engine;

/// transform.c:6012-6013 — strip the ignorable blank text nodes off the HOST's
/// document, in place, before the transform runs on it.
///
/// A no-op when no style in the import precedence carries a strip-space /
/// preserve-space declaration ([`chain_needs_space_handling`]), and when the doc
/// has no element (`xmlDocGetRootElement`, tree.c:8388-8399: the first element
/// child — a DTD, comment or PI child is skipped).
///
/// # Safety
///
/// `doc` is a live host document the caller owns for the whole call; the nodes
/// removed are libxml2-allocated and released through libxml2's own functions, so
/// the caller must not hold a pointer to one afterwards (libxslt's strip is just
/// as visible to it). `engine` is the compiled stylesheet the apply is running.
pub unsafe fn strip_source_doc(engine: &Stylesheet, doc: *mut XmlDoc) {
    if doc.is_null() {
        return;
    }
    let chain = engine.import_chain();
    if !chain_needs_space_handling(&chain) {
        return;
    }
    // SAFETY: `doc` is a live host document the caller owns for the whole call, so
    // every node it reaches is live and readable, and the nodes we remove are
    // released through libxml2's own functions (the contract above).
    unsafe {
        // xmlDocGetRootElement: the first ELEMENT child of the doc.
        let mut root: *mut XmlNode = core::ptr::null_mut();
        let mut cur = (*doc).children;
        while !cur.is_null() {
            if (*cur).type_ == XML_ELEMENT_NODE {
                root = cur;
                break;
            }
            cur = (*cur).next;
        }
        if root.is_null() {
            return;
        }
        // Pre-order work stack. libxslt's walk (transform.c:5652-5717) visits every
        // node in document order and strips the blank TEXT children of each element
        // `xsltFindElemSpaceHandling` marks; only elements can carry children in a
        // parsed tree (an entity ref has none — libxml2 keeps its name in
        // `content`), so visiting the elements alone is the same walk. Push the
        // element children in REVERSE so the stack pops them in document order.
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            if (*node).type_ != XML_ELEMENT_NODE {
                continue;
            }
            let name = node_name(node);
            let href = node_ns_href(node);
            if chain_elem_space_stripped(&chain, &name, href.as_deref()) && !is_kept(node) {
                remove_blank_text_children(node);
            }
            let mut kids: Vec<*mut XmlNode> = Vec::new();
            let mut kid = (*node).children;
            while !kid.is_null() {
                if (*kid).type_ == XML_ELEMENT_NODE {
                    kids.push(kid);
                }
                kid = (*kid).next;
            }
            stack.extend(kids.into_iter().rev());
        }
    }
}

/// `xsltNeedElemSpaceHandling` (imports.c:321-335): does any stylesheet of the run say
/// something about whitespace?
///
/// # Safety
///
/// `ctxt` is NULL or a live transform context.
pub unsafe fn is_needed(ctxt: *mut XsltTransformContext) -> bool {
    // SAFETY: the contract above.
    let style = (!ctxt.is_null()).then(|| unsafe { lookup_engine((*ctxt).style) });
    style.flatten().is_some_and(|style| {
        let chain = style.import_chain();
        chain.iter().any(|style| style.space_rules.hash_present)
    })
}

/// `xsltFindElemSpaceHandling` (imports.c:348-385): is blank text in this element removed?
///
/// # Safety
///
/// Both pointers are NULL or live.
pub unsafe fn is_stripped(ctxt: *mut XsltTransformContext, node: *mut XmlNode) -> bool {
    if ctxt.is_null() || node.is_null() {
        return false;
    }
    // SAFETY: the contract above.
    unsafe {
        let Some(style) = lookup_engine((*ctxt).style) else {
            return false;
        };
        let href = node_ns_href(node);
        chain_elem_space_stripped(&style.import_chain(), &node_name(node), href.as_deref())
    }
}

/// Whether `xml:space` in the document keeps the blank text of this element (XSLT 3.4). libxslt forgets
/// to ask, so only the corrected mode does.
///
/// # Safety
///
/// `node` is live.
pub unsafe fn is_kept(node: *mut XmlNode) -> bool {
    // SAFETY: the contract above; it reads the attributes of the node and those around it.
    safexslt::is_fixed() && unsafe { xmlNodeGetSpacePreserve(node) } == 1
}

/// `node->name` as bytes (NULL → empty, which no declaration token can be).
///
/// # Safety
///
/// `node` is a live node of a host document.
unsafe fn node_name(node: *mut XmlNode) -> Vec<u8> {
    // SAFETY: the caller's contract — a live node of a host document.
    unsafe { c_bytes((*node).name) }
}

/// `node->ns->href` as bytes, or `None` when the element carries no namespace
/// binding (imports.c:357-366: an unbound element is looked up with a NULL
/// name2). A NULL `href` also answers `None` — libxslt would then look the name
/// up against NULL too, and its `"*"` fallback (imports.c:362-364) can never
/// match: a `"*"` token sets `stripAll` and is never ADDED to the hash
/// (xslt.c:1716-1717/1577-1578), so that branch is dead in the C as well.
///
/// # Safety
///
/// `node` is a live node of a host document.
unsafe fn node_ns_href(node: *mut XmlNode) -> Option<Vec<u8>> {
    // SAFETY: the caller's contract — a live node of a host document, so its
    // binding and the binding's href are live or NULL.
    unsafe {
        let ns = (*node).ns;
        if ns.is_null() {
            return None;
        }
        let href = (*ns).href;
        if href.is_null() {
            return None;
        }
        Some(c_bytes(href))
    }
}

/// `xmlUnlinkNode` + `xmlFreeNode` on every ignorable blank TEXT child of `node`
/// (transform.c:5664-5680 — `IS_BLANK_NODE` is `type == XML_TEXT_NODE &&
/// xsltIsBlank(content)`, xslt.c:108-109/259-269: a NULL content counts as blank,
/// and a CDATA section is NOT one). The `next` pointer is read BEFORE the free,
/// exactly as the C advances `cur` before it unlinks `delete`.
///
/// # Safety
///
/// `node` is a live element of a host document; its children are libxml2-allocated.
unsafe fn remove_blank_text_children(node: *mut XmlNode) {
    // SAFETY: the caller's contract — a live element whose children are
    // libxml2-allocated, so unlinking and freeing each blank one through
    // libxml2's own functions is sound and balanced.
    unsafe {
        let mut cur = (*node).children;
        while !cur.is_null() {
            let next = (*cur).next;
            if (*cur).type_ == XML_TEXT_NODE && is_blank_content((*cur).content) {
                xmlUnlinkNode(cur);
                xmlFreeNode(cur);
            }
            cur = next;
        }
    }
}

/// `xsltIsBlank` (xslt.c:259-269) over a libxml2 string: NULL is blank, and every
/// byte must be one of `IS_BLANK`'s four (xslt.c:102-103).
///
/// # Safety
///
/// `content` is NULL or a live NUL-terminated libxml2 string.
unsafe fn is_blank_content(content: *mut XmlChar) -> bool {
    if content.is_null() {
        return true;
    }
    // SAFETY: the caller's contract — a NUL-terminated libxml2 string.
    unsafe { CStr::from_ptr(content.cast::<c_char>()) }
        .to_bytes()
        .iter()
        .all(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r'))
}

/// A libxml2 NUL-terminated string as bytes (NULL → empty).
///
/// # Safety
///
/// `p` is NULL or a live NUL-terminated libxml2 string.
unsafe fn c_bytes(p: *const XmlChar) -> Vec<u8> {
    if p.is_null() {
        return Vec::new();
    }
    // SAFETY: the caller's contract — a NUL-terminated libxml2 string.
    unsafe { CStr::from_ptr(p.cast::<c_char>()) }
        .to_bytes()
        .to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::tests::lock;
    use core::ffi::{CStr, c_int};
    use std::sync::Arc;

    // The host trees and the stylesheet these tests build come from libxml2's own
    // constructors — its parser is banned for us.
    use crate::libxml2::{
        xmlAddChild, xmlDocSetRootElement, xmlFreeDoc, xmlNewDoc, xmlNewDocComment, xmlNewDocNode,
        xmlNewDocText, xmlNewNs, xmlNewProp, xmlSetNs,
    };
    use crate::libxslt::XsltStylesheet;
    use crate::stylesheet::{free_stylesheet, lookup_engine, parse_stylesheet_doc};

    fn cz(s: &CStr) -> *const XmlChar {
        s.as_ptr() as *const XmlChar
    }

    /// A parsed stylesheet whose root carries ONE top-level child (the
    /// declaration's name and its attributes) — what a host's
    /// `xsltParseStylesheetDoc` hands us.
    ///
    /// # Safety
    ///
    /// The doc is owned by the caller until [`parse_stylesheet_doc`] takes it; `free_stylesheet`
    /// owns it from then on.
    unsafe fn style_with(body: &CStr, attrs: &[(&CStr, &CStr)]) -> *mut XsltStylesheet {
        // SAFETY: we own the doc for the whole call and hand it to the parse.
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            assert!(!doc.is_null());
            let root = xmlNewDocNode(
                doc,
                core::ptr::null_mut(),
                cz(c"stylesheet"),
                core::ptr::null(),
            );
            assert!(!root.is_null());
            let xsl = xmlNewNs(
                root,
                cz(c"http://www.w3.org/1999/XSL/Transform"),
                cz(c"xsl"),
            );
            assert!(!xsl.is_null());
            xmlSetNs(root, xsl);
            assert!(!xmlNewProp(root, cz(c"version"), cz(c"1.0")).is_null());
            xmlDocSetRootElement(doc, root);
            let kid = xmlNewDocNode(doc, xsl, cz(body), core::ptr::null());
            assert!(!kid.is_null());
            for &(name, value) in attrs {
                // libxslt reads `@elements` with xmlGetNsProp(..., NULL)
                // (xslt.c:1697), so the UNBOUND attribute is what a parse leaves.
                assert!(!xmlNewProp(kid, cz(name), cz(value)).is_null());
            }
            assert!(!xmlAddChild(root, kid).is_null());
            parse_stylesheet_doc(doc)
        }
    }

    /// The engine a parsed stylesheet carries (the registry's `Arc`).
    ///
    /// # Safety
    ///
    /// `style` came from [`parse_stylesheet_doc`] and is still live.
    fn engine_of(style: *mut XsltStylesheet) -> Arc<Stylesheet> {
        // SAFETY: `style` is a live pointer a parse handed back; the registry
        // lookup is the documented road (stylesheet.rs:168).
        lookup_engine(style).expect("a parsed stylesheet is registered")
    }

    /// An empty host doc `<r/>`; the caller owns it until it frees it.
    ///
    /// # Safety
    ///
    /// The caller owns the doc until it frees it.
    unsafe fn host_doc() -> (*mut XmlDoc, *mut XmlNode) {
        // SAFETY: we own both for the whole call.
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            assert!(!doc.is_null());
            let root = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"r"), core::ptr::null());
            assert!(!root.is_null());
            xmlDocSetRootElement(doc, root);
            (doc, root)
        }
    }

    /// A blank-text child of `parent`, then `name` with one text child of its own.
    ///
    /// # Safety
    ///
    /// `doc`/`parent` are live nodes of a host document under construction.
    unsafe fn add_child_with_text(
        doc: *mut XmlDoc,
        parent: *mut XmlNode,
        name: &CStr,
        text: &CStr,
    ) -> *mut XmlNode {
        // SAFETY: the caller's contract.
        unsafe {
            let kid = xmlNewDocNode(doc, core::ptr::null_mut(), cz(name), core::ptr::null());
            assert!(!kid.is_null());
            assert!(!xmlAddChild(kid, xmlNewDocText(doc, cz(text))).is_null());
            assert!(!xmlAddChild(parent, kid).is_null());
            kid
        }
    }

    /// The children of `node` as `(type, name-or-content)`, in order.
    ///
    /// # Safety
    ///
    /// `node` is a live node of a host document.
    unsafe fn child_summary(node: *mut XmlNode) -> Vec<(c_int, String)> {
        // SAFETY: the caller's contract.
        unsafe {
            let mut out = Vec::new();
            let mut cur = (*node).children;
            while !cur.is_null() {
                let text = if (*cur).type_ == XML_TEXT_NODE {
                    (*cur).content
                } else {
                    (*cur).name
                };
                out.push((
                    (*cur).type_,
                    String::from_utf8_lossy(&c_bytes(text)).into_owned(),
                ));
                cur = (*cur).next;
            }
            out
        }
    }

    #[test]
    fn strip_removes_every_ignorable_blank_text_node() {
        // source_doc.c:8/11 — `xsl:strip-space elements="*"` leaves the host's doc
        // `<r><i>a</i><j/></r>`: every whitespace-only text child is gone, the real
        // text and the elements stay (transform.c:6012-6013 + 5652-5717).
        let _guard = lock();
        // SAFETY: we own the stylesheet and the host doc; both are freed below.
        unsafe {
            let style = style_with(c"strip-space", &[(c"elements", c"*")]);
            assert!(!style.is_null());
            let engine = engine_of(style);

            // <r>\n <i>a</i>\n <j> </j>
            let (doc, root) = host_doc();
            xmlAddChild(root, xmlNewDocText(doc, cz(c"\n ")));
            let i = add_child_with_text(doc, root, c"i", c"a");
            xmlAddChild(root, xmlNewDocText(doc, cz(c"\n ")));
            let j = add_child_with_text(doc, root, c"j", c" ");

            strip_source_doc(&engine, doc);

            assert_eq!(
                child_summary(root),
                vec![
                    (XML_ELEMENT_NODE, "i".to_string()),
                    (XML_ELEMENT_NODE, "j".to_string())
                ]
            );
            assert_eq!(child_summary(i), vec![(XML_TEXT_NODE, "a".to_string())]);
            assert_eq!(child_summary(j), Vec::<(c_int, String)>::new());
            xmlFreeDoc(doc);
            free_stylesheet(style);
        }
    }

    #[test]
    fn only_the_declared_elements_strip() {
        // imports.c:349-378 — `elements="i"` matches ONE name: `r` and `j` keep
        // their whitespace (no entry, `stripAll` 0 → the chain is exhausted →
        // preserve), `i` loses its blank child.
        let _guard = lock();
        // SAFETY: we own the stylesheet and the host doc.
        unsafe {
            let style = style_with(c"strip-space", &[(c"elements", c"i")]);
            assert!(!style.is_null());
            let engine = engine_of(style);

            let (doc, root) = host_doc();
            xmlAddChild(root, xmlNewDocText(doc, cz(c"\n")));
            let i = add_child_with_text(doc, root, c"i", c"\n ");
            xmlAddChild(root, xmlNewDocText(doc, cz(c" ")));
            let j = add_child_with_text(doc, root, c"j", c"\n ");

            strip_source_doc(&engine, doc);

            assert_eq!(
                child_summary(root),
                vec![
                    (XML_TEXT_NODE, "\n".to_string()),
                    (XML_ELEMENT_NODE, "i".to_string()),
                    (XML_TEXT_NODE, " ".to_string()),
                    (XML_ELEMENT_NODE, "j".to_string()),
                ]
            );
            assert_eq!(child_summary(i), Vec::<(c_int, String)>::new());
            assert_eq!(child_summary(j), vec![(XML_TEXT_NODE, "\n ".to_string())]);
            xmlFreeDoc(doc);
            free_stylesheet(style);
        }
    }

    #[test]
    fn preserve_space_and_a_bare_stylesheet_strip_nothing() {
        // imports.c:375-378 — `preserve-space elements="*"` sets `stripAll = -1`,
        // which OPENS the gate (the hash exists) but preserves every node; and a
        // stylesheet with no declaration at all never walks.
        let _guard = lock();
        // SAFETY: we own both stylesheets and both host docs.
        unsafe {
            let preserve = style_with(c"preserve-space", &[(c"elements", c"*")]);
            assert!(!preserve.is_null());
            let engine = engine_of(preserve);
            let (doc, root) = host_doc();
            xmlAddChild(root, xmlNewDocText(doc, cz(c"\n ")));
            let i = add_child_with_text(doc, root, c"i", c" ");
            strip_source_doc(&engine, doc);
            assert_eq!(
                child_summary(root),
                vec![
                    (XML_TEXT_NODE, "\n ".to_string()),
                    (XML_ELEMENT_NODE, "i".to_string())
                ]
            );
            assert_eq!(child_summary(i), vec![(XML_TEXT_NODE, " ".to_string())]);
            xmlFreeDoc(doc);
            free_stylesheet(preserve);

            // no declaration: the gate closes and the walk never runs.
            let bare = style_with(c"template", &[(c"match", c"/")]);
            assert!(!bare.is_null());
            let engine = engine_of(bare);
            let (doc, root) = host_doc();
            xmlAddChild(root, xmlNewDocText(doc, cz(c"\n ")));
            strip_source_doc(&engine, doc);
            assert_eq!(
                child_summary(root),
                vec![(XML_TEXT_NODE, "\n ".to_string())]
            );
            xmlFreeDoc(doc);
            free_stylesheet(bare);
        }
    }

    #[test]
    fn a_null_doc_and_a_doc_without_an_element_are_no_ops() {
        // transform.c:6013 hands the walk `xmlDocGetRootElement(doc)`, which is
        // NULL for an empty doc and for one whose first children are not elements
        // (a DTD, a comment, a PI) — nothing to strip, nothing to crash on.
        let _guard = lock();
        // SAFETY: we own the stylesheet and the docs.
        unsafe {
            let style = style_with(c"strip-space", &[(c"elements", c"*")]);
            assert!(!style.is_null());
            let engine = engine_of(style);

            strip_source_doc(&engine, core::ptr::null_mut());

            let doc = xmlNewDoc(cz(c"1.0"));
            assert!(!doc.is_null());
            let comment = xmlNewDocComment(doc, cz(c"c"));
            // libxslt casts an xmlDoc to an xmlNode all over (tree.h:553 — the
            // doc's first fields ARE a _xmlNode's), so hanging the comment off the
            // document node is the same thing.
            assert!(!xmlAddChild(doc.cast::<XmlNode>(), comment).is_null());
            strip_source_doc(&engine, doc);
            // the comment is untouched, and no element was ever found to walk
            let kids = child_summary(doc.cast::<XmlNode>());
            assert_eq!(kids.len(), 1);
            assert_eq!(kids[0].0, crate::libxml2::XML_COMMENT_NODE);
            xmlFreeDoc(doc);
            free_stylesheet(style);
        }
    }
}
