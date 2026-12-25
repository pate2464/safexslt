//! The EMBEDDED stylesheet road — `xsltLoadStylesheetPI`.
//!
//! libxslt's `xsltLoadStylesheetPI` (xslt.c:6925-7061) locates the
//! `<?xml-stylesheet type="..." href="...">` PI in a document's PROLOG and loads
//! the REFERENCED stylesheet:
//!
//! * a **fragment-only** href (`#id`) takes the ID branch (xslt.c:6965-7034):
//!   `xmlGetID` finds the attribute, its PARENT element is copied into a fresh
//!   fake document (`xmlDocCopyNode`, extended=1), the in-scope namespaces ride
//!   onto the new root, and `xsltParseStylesheetDoc` compiles THAT. The original
//!   document is NOT modified — the subtree is COPIED, so the caller keeps it and
//!   can still transform with it (embedded.c applies the result to `d`).
//! * an **external** href resolves against the DOCUMENT node's base
//!   (`xmlNodeGetBase(doc, doc)` + `xmlBuildURI`) and goes through
//!   `xsltParseStylesheetFile` (xslt.c:7036-7058) — [`crate::stylesheet::
//!   parse_stylesheet_file`], already wired.
//!
//! Every failure arm answers NULL (the caller sees `st == NULL`). The error text
//! the C raises through `xsltTransformError` is stderr-only and unobservable here
//! (embedded.c silences it with `t_quiet`, and the difftest compares stdout + exit
//! code), so no `report` road is reproduced.
//!
//! The PI-content tokenizer (`xsltParseStylesheetPI`, xslt.c:6834-6908) is the
//! CLI front-end's, REUSED via [`safexslt::pipeline::parse_stylesheet_pi`] so the
//! two roads cannot drift; this module only walks the HOST doc's prolog (the C's
//! `doc->children` scan, xslt.c:6939-6948) and resolves the href.

use std::ffi::{CString, c_char};

use safexslt::pipeline::parse_stylesheet_pi;

use crate::libxml2::{
    XML_ELEMENT_NODE, XML_PI_NODE, XmlChar, XmlDoc, XmlNode, xmlAddChild, xmlBuildURI,
    xmlDocCopyNode, xmlFree, xmlFreeDoc, xmlGetID, xmlNewDoc, xmlNewNs, xmlNodeGetBase,
};
use crate::libxslt::XsltStylesheet;
use crate::stylesheet::{parse_stylesheet_doc, parse_stylesheet_file};

/// `xsltLoadStylesheetPI` (xslt.c:6925) — load the stylesheet a document's
/// `<?xml-stylesheet?>` PI references. Returns a NEW stylesheet mirror (registered,
/// [`crate::stylesheet`] owns it) or NULL when there is no usable PI.
///
/// # Safety
///
/// `doc` is a live libxml2 document the caller owns for the whole call. It
/// is NEVER taken: the fragment branch COPIES the named subtree into a private fake
/// document, and the external branch loads its own file, so the caller keeps `doc`
/// (embedded.c transforms with it and frees it). A non-NULL return means the
/// returned stylesheet owns a SEPARATE document; [`crate::stylesheet::
/// free_stylesheet`] releases it.
pub unsafe fn load_stylesheet_pi(doc: *mut XmlDoc) -> *mut XsltStylesheet {
    // xslt.c:6933-6934 — a NULL document answers NULL.
    if doc.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: the caller owns `doc` for the whole call; every field read below is
    // owned by the live document, and nothing here detaches or frees it.
    unsafe {
        // xslt.c:6939-6948 — walk the PROLOG (`doc->children` up to the FIRST
        // element node) and take the first `xml-stylesheet` PI whose content yields
        // an href. A PI that yields none does NOT stop the walk: the C only `break`s
        // on a non-NULL href, so a later good PI still wins.
        let mut child = (*doc).children;
        let mut href: Option<String> = None;
        while !child.is_null() && (*child).type_ != XML_ELEMENT_NODE {
            if (*child).type_ == XML_PI_NODE && is_xml_stylesheet((*child).name) {
                let content = (*child).content;
                if !content.is_null() {
                    // A PI is XML character data, so the bytes are valid UTF-8; the
                    // lossy conversion only matters for a malformed PI, whose href is
                    // discarded by the tokenizer anyway.
                    let text = std::ffi::CStr::from_ptr(content.cast::<c_char>()).to_string_lossy();
                    if let Some(found) = parse_stylesheet_pi(&text) {
                        href = Some(found);
                        break;
                    }
                }
            }
            child = (*child).next;
        }
        let Some(href) = href else {
            // xslt.c:6953/7065 — no usable PI: `ret` stays NULL. embedded.c's "none".
            return core::ptr::null_mut();
        };
        // xslt.c:6958-6964 — the C first checks `xmlParseURI(href) != NULL` and
        // answers NULL for an invalid reference. `xmlParseURI` is BANNED here
        //, and the check is redundant for the
        // NULL result: an invalid href neither starts with '#' nor resolves, so it
        // falls to the external road and fails there — the same NULL, stderr-only.
        if let Some(fragment) = href.strip_prefix('#') {
            // xslt.c:6965-7034 — the FRAGMENT-ONLY href. An href whose first
            // character is '#' has an empty relative-part, so xmlParseURI leaves
            // scheme/opaque/authority/server/user/path/query all NULL with only the
            // fragment set (xslt.c:6965-6968) — exactly the C's eight-NULL test. The
            // leading '#' is the fragment separator the C strips (:6975-6978), so the
            // id is everything after it.
            return load_from_id(doc, fragment);
        }
        // xslt.c:7036-7058 — the EXTERNAL href.
        load_external(doc, &href)
    }
}

/// The PI target is `xml-stylesheet`, case-SENSITIVE (`xmlStrEqual`, xslt.c:6942) —
/// unlike the `type` VALUE, which the tokenizer matches case-insensitively.
fn is_xml_stylesheet(name: *const XmlChar) -> bool {
    if name.is_null() {
        return false;
    }
    // SAFETY: `name` is a NUL-terminated C string owned by the live PI node.
    unsafe { std::ffi::CStr::from_ptr(name.cast::<c_char>()).to_bytes() == b"xml-stylesheet" }
}

/// xslt.c:6969-7034 — the FRAGMENT-ONLY branch: copy the ID-carrying subtree into a
/// fake document and parse THAT as the stylesheet. The original document keeps its
/// subtree (the copy, not a move), so the caller still owns `doc`.
///
/// # Safety
///
/// `doc` is live and owned by the caller (never taken here). The fake document is
/// OURS: on a parse failure it is freed here; on success [`parse_stylesheet_doc`]
/// TAKES it and [`crate::stylesheet::free_stylesheet`] releases it.
unsafe fn load_from_id(doc: *mut XmlDoc, fragment: &str) -> *mut XsltStylesheet {
    // xslt.c:6975-6978 — xmlGetID(doc, fragment). load_stylesheet_pi already
    // stripped the leading '#', so `fragment` is the bare id; an EMPTY fragment
    // (`href="#"`) looks up "" and finds nothing, answering NULL exactly like the
    // C's `no ID  found` arm (:6979-6981).
    let Ok(id_c) = CString::new(fragment) else {
        return core::ptr::null_mut();
    };
    // SAFETY: `doc` is live and owned by the caller; xmlGetID only reads its ID
    // table (valid.c:2419). The fake doc and its copy are OURS — freed here on a
    // failure, taken by parse_stylesheet_doc on success.
    unsafe {
        let attr = xmlGetID(doc, id_c.as_ptr().cast::<XmlChar>());
        if attr.is_null() {
            // xslt.c:6979-6981 — no ID found: error + NULL.
            return core::ptr::null_mut();
        }
        // xslt.c:6996 — `subtree = ID->parent`: the ID-carrying ELEMENT is the
        // subtree's root. An attribute always has a parent element.
        let subtree = (*attr).parent;
        if subtree.is_null() {
            return core::ptr::null_mut();
        }
        // xslt.c:6997-6998 — the fake document. `xmlNewDoc(NULL)` leaves its dict
        // NULL; libxslt shares the original doc's dict (:7003-7004), but that is an
        // interning optimisation — the compile reads names off the arena, so the two
        // are byte-identical and the shortcut keeps the free road balanced (a NULL
        // dict is xmlFreeDoc's no-op, tree.c:1252).
        let fake = xmlNewDoc(core::ptr::null());
        if fake.is_null() {
            return core::ptr::null_mut();
        }
        // xslt.c:7011 — deep-copy the subtree (extended=1: properties, namespaces and
        // children) into the fake doc. The `xsl` prefix declared ON the subtree rides
        // with it (tree.c:4158-4159), so the copy stays a valid xsl:stylesheet.
        let newtree = xmlDocCopyNode(subtree, fake, 1);
        if newtree.is_null() {
            xmlFreeDoc(fake);
            return core::ptr::null_mut();
        }
        // xslt.c:7013 — `fake->URL = xmlNodeGetBase(doc, subtree->parent)`: the base at
        // the ID element's PARENT, so the stylesheet's own xsl:imports / xml:base
        // resolve against the PI document's location. The result is libxml2 memory the
        // fake doc now owns (xmlFreeDoc frees doc->URL, tree.c:967-968).
        let base = xmlNodeGetBase(doc, (*subtree).parent);
        (*fake).URL = base;
        // xslt.c:7024-7028 — the namespaces in scope of the embedded stylesheet ride
        // onto the new root: each ANCESTOR's binding, up to but not including the doc.
        // The C ignores xmlNewNs's result; a prefix already on the copy is left alone.
        let doc_node = doc.cast::<XmlNode>();
        let mut anc = (*subtree).parent;
        while !anc.is_null() && anc != doc_node {
            let mut ns = (*anc).ns;
            while !ns.is_null() {
                // xmlNewNs adds a declaration to `newtree` (tree.c:1560); href/prefix
                // are the ancestor's own strings, owned by the live original doc.
                xmlNewNs(newtree, (*ns).href, (*ns).prefix);
                ns = (*ns).next;
            }
            anc = (*anc).parent;
        }
        // xslt.c:7030 — hang the copy under the fake doc as its root.
        xmlAddChild(fake.cast::<XmlNode>(), newtree);
        // xslt.c:7031-7033 — parse the fake doc through the SAME road as
        // xsltParseStylesheetDoc; on failure free it and answer NULL, on success the
        // stylesheet TAKES it.
        let style = parse_stylesheet_doc(fake);
        if style.is_null() {
            xmlFreeDoc(fake);
        }
        style
    }
}

/// xslt.c:7036-7058 — the EXTERNAL branch: resolve the href against the DOCUMENT
/// node's base and parse the file through [`parse_stylesheet_file`].
///
/// # Safety
///
/// `doc` is live and owned by the caller (never taken). The loaded stylesheet owns
/// its own internal host document (created inside `parse_stylesheet_file`), which
/// [`crate::stylesheet::free_stylesheet`] releases.
unsafe fn load_external(doc: *mut XmlDoc, href: &str) -> *mut XsltStylesheet {
    let Ok(href_c) = CString::new(href) else {
        return core::ptr::null_mut();
    };
    // xslt.c:7043 — `base = xmlNodeGetBase(doc, (xmlNodePtr) doc)`: the DOCUMENT
    // node's base. A doc node carries no xml:base, so the walk falls through to
    // doc->URL (tree.c:5062-5064) — the document's own URL.
    let base = unsafe { xmlNodeGetBase(doc, doc.cast::<XmlNode>()) };
    // xslt.c:7044 — `URL = xmlBuildURI(href, base)`.
    let url = unsafe { xmlBuildURI(href_c.as_ptr().cast::<XmlChar>(), base) };
    let style = if !url.is_null() {
        // xslt.c:7050 — parse the resolved URL; the string is freed right after.
        let loaded = unsafe { parse_stylesheet_file(url.cast::<XmlChar>()) };
        unsafe { xmlFree(url.cast::<core::ffi::c_void>()) };
        loaded
    } else {
        // xslt.c:7057 — xmlBuildURI answered NULL: parse the raw href instead.
        unsafe { parse_stylesheet_file(href_c.as_ptr().cast::<XmlChar>()) }
    };
    // xslt.c:7059-7060 — free the base.
    if !base.is_null() {
        unsafe { xmlFree(base.cast::<core::ffi::c_void>()) };
    }
    style
}

#[cfg(test)]
mod tests {
    // Explicit imports (no glob) so nothing collides with the parent's `use`.
    use crate::libxml2::{
        XmlChar, XmlDoc, XmlNode, xmlAddChild, xmlFreeDoc, xmlNewDoc, xmlNewDocNode, xmlNewDocPI,
        xmlStrdup,
    };

    use super::load_stylesheet_pi;

    fn cz(s: &std::ffi::CStr) -> *const XmlChar {
        s.as_ptr().cast::<XmlChar>()
    }

    /// A host document whose PROLOG carries one `<?xml-stylesheet?>` PI followed by
    /// a plain `<d/>` root, URL "e.xml". Built through libxml2's own constructors —
    /// its parser is banned for us — so the PI is assembled by hand
    /// and hung under the doc BEFORE the root (xsltLoadStylesheetPI's scan stops at
    /// the first element, xslt.c:6940).
    fn doc_with_pi(pi_content: &str) -> *mut XmlDoc {
        // SAFETY: we own the doc for the whole call and free it in the test; the PI
        // and root are our own allocations.
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            assert!(!doc.is_null());
            let content = std::ffi::CString::new(pi_content).unwrap();
            let pi = xmlNewDocPI(
                doc,
                cz(c"xml-stylesheet"),
                content.as_ptr().cast::<XmlChar>(),
            );
            assert!(!pi.is_null());
            let root = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"d"), core::ptr::null());
            assert!(!root.is_null());
            // xmlAddChild APPENDS, so PI first then root gives children = PI -> root.
            assert!(!xmlAddChild(doc.cast::<XmlNode>(), pi).is_null());
            assert!(!xmlAddChild(doc.cast::<XmlNode>(), root).is_null());
            let url = std::ffi::CString::new("e.xml").unwrap();
            (*doc).URL = xmlStrdup(url.as_ptr().cast::<XmlChar>());
            doc
        }
    }

    #[test]
    fn null_doc_answers_null() {
        let _guard = crate::apply::tests::lock();
        // xslt.c:6933-6934.
        // SAFETY: NULL is exactly what the contract allows to be rejected.
        assert!(unsafe { load_stylesheet_pi(core::ptr::null_mut()) }.is_null());
    }

    #[test]
    fn a_document_without_the_pi_answers_null() {
        let _guard = crate::apply::tests::lock();
        // embedded.c's "none" case: `<d/>` carries no xml-stylesheet PI, so the scan
        // reaches the element with no href and answers NULL (xslt.c:6953/7065).
        // SAFETY: we own the doc; load_stylesheet_pi never takes it.
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            assert!(!doc.is_null());
            let root = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"d"), core::ptr::null());
            assert!(!root.is_null());
            xmlAddChild(doc.cast::<XmlNode>(), root);
            assert!(load_stylesheet_pi(doc).is_null(), "no PI -> NULL");
            xmlFreeDoc(doc);
        }
    }

    #[test]
    fn a_fragment_href_with_no_id_answers_null() {
        let _guard = crate::apply::tests::lock();
        // xslt.c:6979-6981 — the PI names an id the doc never declared, so
        // xmlGetID answers NULL and load_from_id answers NULL. The doc has no DTD,
        // so NO id is registered and every fragment misses.
        // SAFETY: we own the doc; load_stylesheet_pi never takes it.
        unsafe {
            let doc = doc_with_pi("type='text/xml' href='#st'");
            assert!(load_stylesheet_pi(doc).is_null(), "unknown id -> NULL");
            xmlFreeDoc(doc);
        }
    }

    #[test]
    fn an_external_href_to_a_missing_file_answers_null() {
        let _guard = crate::apply::tests::lock();
        // xslt.c:7050 — the resolved file cannot be read, so
        // parse_stylesheet_file answers NULL and so does the whole road.
        // SAFETY: we own the doc; load_stylesheet_pi never takes it.
        unsafe {
            let doc = doc_with_pi("type='text/xsl' href='safexslt-no-such-m43j.xsl'");
            assert!(load_stylesheet_pi(doc).is_null(), "missing file -> NULL");
            xmlFreeDoc(doc);
        }
    }
}
