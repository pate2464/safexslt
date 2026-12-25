//! Unit tests for the sort-key computation. The parser/compile roads are banned
//! for the capi, so the stylesheet and input documents are assembled BY HAND with
//! libxml2's build functions (the xpatheval.rs shape); the REAL pin for the
//! layout would be a C case, but harness/ is protected, so these unit tests are
//! the pin.

use super::{compute_sort_result, compute_sort_result_internal};
use crate::apply::{XSLT_STATE_OK, XSLT_STATE_STOPPED};
use crate::context::{free_transform_context, new_transform_context};
use crate::libxml2::{
    XPATH_NUMBER, XPATH_STRING, XmlChar, XmlDoc, XmlNode, XmlNodeSet, XmlXPathObject, xmlAddChild,
    xmlDocSetRootElement, xmlFree, xmlFreeDoc, xmlMalloc, xmlNewDoc, xmlNewDocNode, xmlNewNs,
    xmlNewProp, xmlSetNs, xmlStrdup, xmlXPathFreeObject,
};
use crate::sortlocale::{default_free_locale, default_new_locale};
use crate::stylesheet::{free_stylesheet, parse_stylesheet_doc};
use core::ffi::{CStr, c_char, c_int, c_void};

fn cz(s: &CStr) -> *const XmlChar {
    s.as_ptr().cast::<XmlChar>()
}

/// A stylesheet `<xsl:stylesheet><xsl:template match="/"><xsl:for-each
/// select="/*"><xsl:sort .../></xsl:for-each></xsl:template></xsl:stylesheet>`
/// assembled by hand. Returns `(doc, sort_node, foreach_node)`; the caller keeps
/// the doc (`parse_stylesheet_doc` takes it on success). `foreach_node` is a
/// stylesheet node that is NOT a sort — the "comp == NULL" arm's input.
fn style_doc_with_sort(
    data_type: Option<&CStr>,
    select: Option<&CStr>,
) -> (*mut XmlDoc, *mut XmlNode, *mut XmlNode) {
    // SAFETY: we own the doc; parse_stylesheet_doc takes it on success.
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
        let templ = xmlNewDocNode(doc, xsl, cz(c"template"), core::ptr::null());
        assert!(!templ.is_null());
        assert!(!xmlNewProp(templ, cz(c"match"), cz(c"/")).is_null());
        let fe = xmlNewDocNode(doc, xsl, cz(c"for-each"), core::ptr::null());
        assert!(!fe.is_null());
        assert!(!xmlNewProp(fe, cz(c"select"), cz(c"/*")).is_null());
        let sort = xmlNewDocNode(doc, xsl, cz(c"sort"), core::ptr::null());
        assert!(!sort.is_null());
        if let Some(dt) = data_type {
            assert!(!xmlNewProp(sort, cz(c"data-type"), cz(dt)).is_null());
        }
        if let Some(sel) = select {
            assert!(!xmlNewProp(sort, cz(c"select"), cz(sel)).is_null());
        }
        assert!(!xmlAddChild(fe, sort).is_null());
        assert!(!xmlAddChild(templ, fe).is_null());
        assert!(!xmlAddChild(root, templ).is_null());
        xmlDocSetRootElement(doc, root);
        (*doc).URL = xmlStrdup(cz(c"style.xsl")) as *const XmlChar;
        (doc, sort, fe)
    }
}

/// An input `<r><item>…</item>…</r>` — the caller KEEPS it. Returns the doc and
/// the item node pointers (the nodes a nodeList would carry).
fn input_doc_with_items(items: &[&CStr]) -> (*mut XmlDoc, Vec<*mut XmlNode>) {
    // SAFETY: we own the doc; the caller frees it.
    unsafe {
        let doc = xmlNewDoc(cz(c"1.0"));
        assert!(!doc.is_null());
        let root = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"r"), core::ptr::null());
        assert!(!root.is_null());
        xmlDocSetRootElement(doc, root);
        let mut nodes = Vec::new();
        for item in items {
            let node = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"item"), cz(item));
            assert!(!node.is_null());
            assert!(!xmlAddChild(root, node).is_null());
            nodes.push(node);
        }
        (doc, nodes)
    }
}

/// A hand-built `_xmlNodeSet` over `nodes` — the shape libxslt's `ctxt->nodeList`
/// carries. The block is libxml2 memory; the caller frees `nodeTab` then the set.
fn build_node_list(nodes: &[*mut XmlNode]) -> *mut XmlNodeSet {
    // SAFETY: xmlMalloc is libxml2's allocator; the block is zeroed then filled.
    unsafe {
        let size = core::mem::size_of::<XmlNodeSet>();
        let raw = xmlMalloc(size);
        assert!(!raw.is_null());
        core::ptr::write_bytes(raw.cast::<u8>(), 0, size);
        let set = raw.cast::<XmlNodeSet>();
        let n = nodes.len();
        (*set).nodeNr = n as c_int;
        (*set).nodeMax = n as c_int;
        if n > 0 {
            let tab_size = core::mem::size_of_val(nodes);
            let tab_raw = xmlMalloc(tab_size);
            assert!(!tab_raw.is_null());
            let tab = tab_raw.cast::<*mut XmlNode>();
            core::ptr::copy_nonoverlapping(nodes.as_ptr(), tab, n);
            (*set).nodeTab = tab;
        }
        set
    }
}

/// Free one hand-built key object: the C's `xmlXPathFreeObject` road (stringval
/// then the block). SAFETY: the block and its stringval came from libxml2's
/// allocator.
unsafe fn free_key(obj: *mut XmlXPathObject) {
    unsafe {
        if !obj.is_null() {
            xmlXPathFreeObject(obj);
        }
    }
}

/// The string road: `select` absent defaults to ".", so each key is the node's
/// string value, in nodeList order, with `index = i` (xsltutils.c:1100/1112).
#[test]
fn the_string_road_answers_keys_in_list_order() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: we own the docs, the style, the context and the list for the call.
    unsafe {
        let (sdoc, sort, _fe) = style_doc_with_sort(None, None);
        let style = parse_stylesheet_doc(sdoc);
        assert!(!style.is_null());
        let (input, items) = input_doc_with_items(&[c"banana", c"apple"]);
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        let list = build_node_list(&items);
        (*ctxt).nodeList = list.cast::<c_void>();
        let results = compute_sort_result(ctxt.cast::<c_void>(), sort.cast::<c_void>());
        assert!(!results.is_null(), "the string road must answer");
        let arr = results.cast::<*mut XmlXPathObject>();
        for (i, want) in [c"banana", c"apple"].iter().enumerate() {
            let obj = *arr.add(i);
            assert!(!obj.is_null());
            assert_eq!((*obj).type_, XPATH_STRING);
            assert_eq!(
                (*obj).index,
                i as c_int,
                "index = the original position (xsltutils.c:1100)"
            );
            let s = CStr::from_ptr((*obj).stringval.cast::<c_char>());
            assert_eq!(s.to_bytes(), want.to_bytes());
            free_key(obj);
        }
        xmlFree(results.cast::<c_void>());
        assert_eq!(
            (*ctxt).state,
            XSLT_STATE_OK,
            "a successful call keeps the state"
        );
        xmlFree((*list).nodeTab.cast::<c_void>());
        xmlFree(list.cast::<c_void>());
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}

/// The number road: `data-type="number"` parses the string-converted select
/// (xsltutils.c:1096-1097/1101-1103). The items are numeric text here.
#[test]
fn the_number_road_parses_the_string() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: we own the docs, the style, the context and the list for the call.
    unsafe {
        let (sdoc, sort, _fe) = style_doc_with_sort(Some(c"number"), None);
        let style = parse_stylesheet_doc(sdoc);
        assert!(!style.is_null());
        let (input, items) = input_doc_with_items(&[c"10", c"2"]);
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        let list = build_node_list(&items);
        (*ctxt).nodeList = list.cast::<c_void>();
        let results = compute_sort_result(ctxt.cast::<c_void>(), sort.cast::<c_void>());
        assert!(!results.is_null(), "the number road must answer");
        let arr = results.cast::<*mut XmlXPathObject>();
        for (i, want) in [10.0f64, 2.0].iter().enumerate() {
            let obj = *arr.add(i);
            assert!(!obj.is_null());
            assert_eq!((*obj).type_, XPATH_NUMBER);
            assert_eq!((*obj).floatval, *want);
            assert_eq!((*obj).index, i as c_int);
            free_key(obj);
        }
        xmlFree(results.cast::<c_void>());
        xmlFree((*list).nodeTab.cast::<c_void>());
        xmlFree(list.cast::<c_void>());
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}

/// The guards: a NULL context or NULL sort answers NULL (the C would crash — the
/// safe divergence); a NULL or short nodeList answers NULL silently
/// (xsltutils.c:1051-1053).
#[test]
fn the_guards_answer_null() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: NULL is exactly what the contract allows to be rejected.
    unsafe {
        assert!(compute_sort_result(core::ptr::null_mut(), core::ptr::null_mut()).is_null());
        let (sdoc, sort, _fe) = style_doc_with_sort(None, None);
        let style = parse_stylesheet_doc(sdoc);
        assert!(!style.is_null());
        let (input, items) = input_doc_with_items(&[c"x", c"y"]);
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        // A NULL sort answers NULL.
        assert!(compute_sort_result(ctxt.cast::<c_void>(), core::ptr::null_mut()).is_null());
        // A NULL nodeList answers NULL.
        (*ctxt).nodeList = core::ptr::null_mut();
        assert!(compute_sort_result(ctxt.cast::<c_void>(), sort.cast::<c_void>()).is_null());
        // A ONE-node list answers NULL (nodeNr <= 1).
        let list = build_node_list(&items[..1]);
        (*ctxt).nodeList = list.cast::<c_void>();
        assert!(compute_sort_result(ctxt.cast::<c_void>(), sort.cast::<c_void>()).is_null());
        xmlFree((*list).nodeTab.cast::<c_void>());
        xmlFree(list.cast::<c_void>());
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}

/// The comp guard: a stylesheet node that is NOT an `xsl:sort` has no compiled
/// form, so the call reports "xsl:sort : compilation failed" through the GENERIC
/// handler and answers NULL (xsltutils.c:1041-1046). The `for-each` node stands
/// in for libxslt's `sort->psvi == NULL`.
#[test]
fn a_node_without_a_compiled_form_reports_and_answers_null() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: we own the docs, the style and the context for the call.
    unsafe {
        let (sdoc, _sort, fe) = style_doc_with_sort(None, None);
        let style = parse_stylesheet_doc(sdoc);
        assert!(!style.is_null());
        let (input, items) = input_doc_with_items(&[c"x", c"y"]);
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        let list = build_node_list(&items);
        (*ctxt).nodeList = list.cast::<c_void>();
        // The for-each node maps through the registry but carries no compiled
        // sort, so the comp guard fires.
        assert!(compute_sort_result(ctxt.cast::<c_void>(), fe.cast::<c_void>()).is_null());
        xmlFree((*list).nodeTab.cast::<c_void>());
        xmlFree(list.cast::<c_void>());
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}

/// The locale road (INTERNAL only): a non-NULL locale REPLACES the string key
/// with the engine's collation blob (xsltutils.c:1113-1124).
#[test]
fn the_locale_road_replaces_the_string_with_the_collation_key() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: we own the docs, the style, the context, the list and the locale.
    unsafe {
        let (sdoc, sort, _fe) = style_doc_with_sort(None, None);
        let style = parse_stylesheet_doc(sdoc);
        assert!(!style.is_null());
        // TWO items — the C's list guard answers NULL for nodeNr <= 1
        // (xsltutils.c:1052), so a single-node list never reaches the keys.
        let (input, items) = input_doc_with_items(&[c"apple", c"banana"]);
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        let list = build_node_list(&items);
        (*ctxt).nodeList = list.cast::<c_void>();
        let locale = default_new_locale(cz(c"de"), 0);
        assert!(!locale.is_null());
        let results =
            compute_sort_result_internal(ctxt.cast::<c_void>(), sort.cast::<c_void>(), locale);
        assert!(!results.is_null(), "the locale road must answer");
        let arr = results.cast::<*mut XmlXPathObject>();
        let obj = *arr.add(0);
        assert!(!obj.is_null());
        assert_eq!((*obj).type_, XPATH_STRING);
        // The stringval is the collation blob, NOT the raw "apple".
        let want = safexslt::collate::Collation::for_language("de")
            .unwrap()
            .sort_key("apple");
        let got = core::slice::from_raw_parts((*obj).stringval, want.len());
        assert_eq!(got, want.as_bytes(), "the engine's collation blob");
        assert_eq!(*(*obj).stringval.add(want.len()), 0, "NUL-terminated");
        free_key(obj);
        xmlFree(results.cast::<c_void>());
        default_free_locale(locale);
        xmlFree((*list).nodeTab.cast::<c_void>());
        xmlFree(list.cast::<c_void>());
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}

/// A node whose select FAILS to evaluate answers NULL for that node and raises
/// the mirror state to STOPPED (xsltutils.c:1135-1137). The select's prefix `p`
/// is never declared, so libxslt's node-test prefix RAISES at eval time
/// (eval.rs:458) — the compile succeeds, the evaluation fails.
#[test]
fn a_failing_select_stops_the_context_and_nulls_the_key() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: we own the docs, the style, the context and the list for the call.
    unsafe {
        let (sdoc, sort, _fe) = style_doc_with_sort(None, Some(c"p:x"));
        let style = parse_stylesheet_doc(sdoc);
        assert!(
            !style.is_null(),
            "an unbound select prefix compiles; it raises at EVAL"
        );
        let (input, items) = input_doc_with_items(&[c"x", c"y"]);
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        let list = build_node_list(&items);
        (*ctxt).nodeList = list.cast::<c_void>();
        let results = compute_sort_result(ctxt.cast::<c_void>(), sort.cast::<c_void>());
        assert!(!results.is_null(), "the results array is still allocated");
        let arr = results.cast::<*mut XmlXPathObject>();
        for i in 0..2 {
            assert!(
                (*arr.add(i)).is_null(),
                "the failing node's key is NULL (xsltutils.c:1137)"
            );
        }
        assert_eq!(
            (*ctxt).state,
            XSLT_STATE_STOPPED,
            "a failing select raises STOPPED (xsltutils.c:1136)"
        );
        xmlFree(results.cast::<c_void>());
        xmlFree((*list).nodeTab.cast::<c_void>());
        xmlFree(list.cast::<c_void>());
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}
