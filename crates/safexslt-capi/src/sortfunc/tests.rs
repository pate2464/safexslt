//! Unit tests for the sort dispatch + the shell sort over the HOST's node list.
//! The parser/compile roads are banned for the capi, so the stylesheet and input
//! documents are assembled BY HAND with libxml2's build functions (the
//! xpatheval.rs / sortresult shape); harness/ is protected, so these unit tests
//! are the pin.

use super::{default_sort_function, do_sort_function};
use crate::apply::{XSLT_STATE_OK, XSLT_STATE_STOPPED};
use crate::context::{free_transform_context, new_transform_context};
use crate::libxml2::{
    XmlChar, XmlDoc, XmlNode, XmlNodeSet, xmlAddChild, xmlDocSetRootElement, xmlFree, xmlFreeDoc,
    xmlMalloc, xmlNewDoc, xmlNewDocNode, xmlNewNs, xmlNewProp, xmlSetNs, xmlStrdup,
};
use crate::libxslt::XsltTransformContext;
use crate::stylesheet::{free_stylesheet, parse_stylesheet_doc};
use core::ffi::{CStr, c_int, c_void};

fn cz(s: &CStr) -> *const XmlChar {
    s.as_ptr().cast::<XmlChar>()
}

/// One `xsl:sort`'s attributes (None = the attribute is absent). The STATIC
/// shape reads `data-type`/`order`/`lang` off the compiled sort; `select`
/// defaults to "." (the node's string value) when absent.
struct SortSpec<'a> {
    data_type: Option<&'a CStr>,
    order: Option<&'a CStr>,
    lang: Option<&'a CStr>,
    select: Option<&'a CStr>,
}

impl<'a> SortSpec<'a> {
    fn new() -> Self {
        SortSpec {
            data_type: None,
            order: None,
            lang: None,
            select: None,
        }
    }
}

/// A stylesheet `<xsl:stylesheet><xsl:template match="/"><xsl:for-each
/// select="/*">…sorts…</xsl:for-each></xsl:template></xsl:stylesheet>` assembled
/// by hand. Returns `(doc, sort_nodes)`; the caller keeps the doc
/// (`parse_stylesheet_doc` takes it on success).
fn style_doc_with_sorts(specs: &[SortSpec]) -> (*mut XmlDoc, Vec<*mut XmlNode>) {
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
        let mut sorts = Vec::new();
        for spec in specs {
            let sort = xmlNewDocNode(doc, xsl, cz(c"sort"), core::ptr::null());
            assert!(!sort.is_null());
            if let Some(dt) = spec.data_type {
                assert!(!xmlNewProp(sort, cz(c"data-type"), cz(dt)).is_null());
            }
            if let Some(o) = spec.order {
                assert!(!xmlNewProp(sort, cz(c"order"), cz(o)).is_null());
            }
            if let Some(l) = spec.lang {
                assert!(!xmlNewProp(sort, cz(c"lang"), cz(l)).is_null());
            }
            if let Some(sel) = spec.select {
                assert!(!xmlNewProp(sort, cz(c"select"), cz(sel)).is_null());
            }
            assert!(!xmlAddChild(fe, sort).is_null());
            sorts.push(sort);
        }
        assert!(!xmlAddChild(templ, fe).is_null());
        assert!(!xmlAddChild(root, templ).is_null());
        xmlDocSetRootElement(doc, root);
        (*doc).URL = xmlStrdup(cz(c"style.xsl")) as *const XmlChar;
        (doc, sorts)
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

/// Read the nodeList's current node pointers.
///
/// # Safety
///
/// `ctxt` is a live mirror with a nodeList the caller owns for the call.
unsafe fn list_nodes(ctxt: *mut XsltTransformContext) -> Vec<*mut XmlNode> {
    // SAFETY: `ctxt` is a live mirror; `nodeList`/`nodeTab` are live.
    unsafe {
        let list = (*ctxt).nodeList as *mut XmlNodeSet;
        let n = (*list).nodeNr as usize;
        let tab = (*list).nodeTab;
        (0..n).map(|i| *tab.add(i)).collect()
    }
}

/// Free a hand-built nodeList: `nodeTab` then the set.
///
/// # Safety
///
/// `list` came from [`build_node_list`]; its `nodeTab` is libxml2 memory.
unsafe fn free_node_list(list: *mut XmlNodeSet) {
    // SAFETY: `nodeTab` and the set are libxml2 memory.
    unsafe {
        xmlFree((*list).nodeTab.cast::<c_void>());
        xmlFree(list.cast::<c_void>());
    }
}

/// The string road: `select` absent defaults to ".", so each key is the node's
/// string value, and the list is reordered into ascending byte order
/// (xsltutils.c:1286-1414).
#[test]
fn the_string_road_sorts_the_list() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: we own the docs, the style, the context and the list for the call.
    unsafe {
        let (sdoc, sorts) = style_doc_with_sorts(&[SortSpec::new()]);
        let style = parse_stylesheet_doc(sdoc);
        assert!(!style.is_null());
        let (input, items) = input_doc_with_items(&[c"banana", c"apple"]);
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        let list = build_node_list(&items);
        (*ctxt).nodeList = list.cast::<c_void>();
        default_sort_function(
            ctxt.cast::<c_void>(),
            sorts.as_ptr().cast_mut().cast::<c_void>(),
            1,
        );
        let got = list_nodes(ctxt);
        assert_eq!(got, vec![items[1], items[0]], "apple before banana");
        assert_eq!(
            (*ctxt).state,
            XSLT_STATE_OK,
            "a successful sort keeps the state"
        );
        free_node_list(list);
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}

/// The number road: `data-type="number"` parses the string-converted select
/// (xsltutils.c:1096-1097). The items are numeric text here.
#[test]
fn the_number_road_sorts_the_list() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: we own the docs, the style, the context and the list for the call.
    unsafe {
        let spec = SortSpec {
            data_type: Some(c"number"),
            ..SortSpec::new()
        };
        let (sdoc, sorts) = style_doc_with_sorts(&[spec]);
        let style = parse_stylesheet_doc(sdoc);
        assert!(!style.is_null());
        let (input, items) = input_doc_with_items(&[c"10", c"2"]);
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        let list = build_node_list(&items);
        (*ctxt).nodeList = list.cast::<c_void>();
        default_sort_function(
            ctxt.cast::<c_void>(),
            sorts.as_ptr().cast_mut().cast::<c_void>(),
            1,
        );
        let got = list_nodes(ctxt);
        assert_eq!(got, vec![items[1], items[0]], "2 before 10");
        free_node_list(list);
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}

/// `order="descending"` reverses the comparison (xsltutils.c:1254).
#[test]
fn descending_reverses_the_order() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: we own the docs, the style, the context and the list for the call.
    unsafe {
        let spec = SortSpec {
            order: Some(c"descending"),
            ..SortSpec::new()
        };
        let (sdoc, sorts) = style_doc_with_sorts(&[spec]);
        let style = parse_stylesheet_doc(sdoc);
        assert!(!style.is_null());
        let (input, items) = input_doc_with_items(&[c"apple", c"banana"]);
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        let list = build_node_list(&items);
        (*ctxt).nodeList = list.cast::<c_void>();
        default_sort_function(
            ctxt.cast::<c_void>(),
            sorts.as_ptr().cast_mut().cast::<c_void>(),
            1,
        );
        let got = list_nodes(ctxt);
        assert_eq!(got, vec![items[1], items[0]], "banana before apple");
        free_node_list(list);
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}

/// Equal keys tie → the ORIGINAL position decides, NOT negated by `desc`
/// (xsltutils.c:1387-1389). Two items with the same text keep
/// document order.
#[test]
fn ties_keep_document_order() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: we own the docs, the style, the context and the list for the call.
    unsafe {
        let (sdoc, sorts) = style_doc_with_sorts(&[SortSpec::new()]);
        let style = parse_stylesheet_doc(sdoc);
        assert!(!style.is_null());
        let (input, items) = input_doc_with_items(&[c"same", c"same"]);
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        let list = build_node_list(&items);
        (*ctxt).nodeList = list.cast::<c_void>();
        default_sort_function(
            ctxt.cast::<c_void>(),
            sorts.as_ptr().cast_mut().cast::<c_void>(),
            1,
        );
        let got = list_nodes(ctxt);
        assert_eq!(got, vec![items[0], items[1]], "ties keep document order");
        free_node_list(list);
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}

/// A resolvable `lang` REPLACES the string key with the collation blob
/// (xsltutils.c:1112-1124). The blob compares FULL-BYTE, so 'a' collates before
/// 'B' even though byte order puts 'B' first — the reverse of the un-collated
/// road (the sortlocale test pins `'a' < 'B'` under the engine collation).
#[test]
fn lang_collation_reorders_the_list() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: we own the docs, the style, the context and the list for the call.
    unsafe {
        // WITHOUT lang: byte order, 'B' (0x42) before 'a' (0x61).
        let (sdoc, sorts) = style_doc_with_sorts(&[SortSpec::new()]);
        let style = parse_stylesheet_doc(sdoc);
        assert!(!style.is_null());
        let (input, items) = input_doc_with_items(&[c"B", c"a"]);
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        let list = build_node_list(&items);
        (*ctxt).nodeList = list.cast::<c_void>();
        default_sort_function(
            ctxt.cast::<c_void>(),
            sorts.as_ptr().cast_mut().cast::<c_void>(),
            1,
        );
        assert_eq!(
            list_nodes(ctxt),
            vec![items[0], items[1]],
            "byte order: B first"
        );
        free_node_list(list);
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
        // WITH lang="de": the collation blob, 'a' before 'B'.
        let spec = SortSpec {
            lang: Some(c"de"),
            ..SortSpec::new()
        };
        let (sdoc2, sorts2) = style_doc_with_sorts(&[spec]);
        let style2 = parse_stylesheet_doc(sdoc2);
        assert!(!style2.is_null());
        let (input2, items2) = input_doc_with_items(&[c"B", c"a"]);
        let ctxt2 = new_transform_context(style2, input2);
        assert!(!ctxt2.is_null());
        let list2 = build_node_list(&items2);
        (*ctxt2).nodeList = list2.cast::<c_void>();
        default_sort_function(
            ctxt2.cast::<c_void>(),
            sorts2.as_ptr().cast_mut().cast::<c_void>(),
            1,
        );
        assert_eq!(
            list_nodes(ctxt2),
            vec![items2[1], items2[0]],
            "collation: a first"
        );
        free_node_list(list2);
        free_transform_context(ctxt2);
        xmlFreeDoc(input2);
        free_stylesheet(style2);
    }
}

/// Two levels: the first key ties, the second decides (xsltutils.c:1330-1386).
/// Items share the first character, so level 0 ties and level 1 (the full text)
/// orders them.
#[test]
fn the_second_level_breaks_the_tie() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: we own the docs, the style, the context and the list for the call.
    unsafe {
        let first = SortSpec {
            select: Some(c"substring(.,1,1)"),
            ..SortSpec::new()
        };
        let second = SortSpec::new(); // select "." — the full text.
        let (sdoc, sorts) = style_doc_with_sorts(&[first, second]);
        let style = parse_stylesheet_doc(sdoc);
        assert!(!style.is_null());
        // "ab" and "aa" tie at level 0 ("a"); level 1 orders "aa" < "ab". "bb"
        // sorts last at level 0.
        let (input, items) = input_doc_with_items(&[c"ab", c"aa", c"bb"]);
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        let list = build_node_list(&items);
        (*ctxt).nodeList = list.cast::<c_void>();
        default_sort_function(
            ctxt.cast::<c_void>(),
            sorts.as_ptr().cast_mut().cast::<c_void>(),
            2,
        );
        let got = list_nodes(ctxt);
        assert_eq!(
            got,
            vec![items[1], items[0], items[2]],
            "aa, ab, bb — the second level breaks the tie"
        );
        free_node_list(list);
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}

/// A node whose select FAILS to evaluate raises `state = STOPPED`
/// (xsltutils.c:1135-1137); the sort still runs, and a NULL key is GREATEST, so
/// an all-NULL level ties every node and keeps document order.
#[test]
fn a_failing_select_stops_the_context_and_keeps_document_order() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: we own the docs, the style, the context and the list for the call.
    unsafe {
        // The select's prefix `p` is never declared, so it compiles but RAISES at
        // eval time — every node's key is NULL.
        let spec = SortSpec {
            select: Some(c"p:x"),
            ..SortSpec::new()
        };
        let (sdoc, sorts) = style_doc_with_sorts(&[spec]);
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
        default_sort_function(
            ctxt.cast::<c_void>(),
            sorts.as_ptr().cast_mut().cast::<c_void>(),
            1,
        );
        assert_eq!(
            list_nodes(ctxt),
            vec![items[0], items[1]],
            "an all-NULL level keeps document order"
        );
        assert_eq!(
            (*ctxt).state,
            XSLT_STATE_STOPPED,
            "a failing select raises STOPPED (xsltutils.c:1136)"
        );
        free_node_list(list);
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}

/// The guards: a NULL context, NULL sorts, `nbsorts <= 0`, `nbsorts >= 15`, a
/// NULL `sorts[0]`, an unmapped `sorts[0]`, a NULL nodeList and a short nodeList
/// all answer WITHOUT sorting and leave the state alone (xsltutils.c:1200-1211).
#[test]
fn the_guards_answer_without_sorting() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: NULL is exactly what the contract allows to be rejected.
    unsafe {
        // NULL context / NULL sorts / nbsorts bounds.
        default_sort_function(core::ptr::null_mut(), core::ptr::null_mut(), 1);
        let (sdoc, sorts) = style_doc_with_sorts(&[SortSpec::new()]);
        let style = parse_stylesheet_doc(sdoc);
        assert!(!style.is_null());
        let (input, items) = input_doc_with_items(&[c"b", c"a"]);
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        let list = build_node_list(&items);
        (*ctxt).nodeList = list.cast::<c_void>();
        default_sort_function(ctxt.cast::<c_void>(), core::ptr::null_mut(), 1);
        default_sort_function(
            ctxt.cast::<c_void>(),
            sorts.as_ptr().cast_mut().cast::<c_void>(),
            0,
        );
        default_sort_function(
            ctxt.cast::<c_void>(),
            sorts.as_ptr().cast_mut().cast::<c_void>(),
            -1,
        );
        default_sort_function(
            ctxt.cast::<c_void>(),
            sorts.as_ptr().cast_mut().cast::<c_void>(),
            15,
        );
        assert_eq!(
            list_nodes(ctxt),
            vec![items[0], items[1]],
            "the guards do not sort"
        );
        // A NULL sorts[0].
        let null_sorts = [core::ptr::null_mut::<XmlNode>()];
        default_sort_function(
            ctxt.cast::<c_void>(),
            null_sorts.as_ptr().cast_mut().cast::<c_void>(),
            1,
        );
        assert_eq!(
            list_nodes(ctxt),
            vec![items[0], items[1]],
            "a NULL sorts[0] does not sort"
        );
        // A NULL nodeList.
        (*ctxt).nodeList = core::ptr::null_mut();
        default_sort_function(
            ctxt.cast::<c_void>(),
            sorts.as_ptr().cast_mut().cast::<c_void>(),
            1,
        );
        // A ONE-node list.
        let short = build_node_list(&items[..1]);
        (*ctxt).nodeList = short.cast::<c_void>();
        default_sort_function(
            ctxt.cast::<c_void>(),
            sorts.as_ptr().cast_mut().cast::<c_void>(),
            1,
        );
        assert_eq!((*ctxt).state, XSLT_STATE_OK, "the guards keep the state");
        free_node_list(short);
        free_node_list(list);
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}

/// A sort node the registry does not carry (the for-each, which is not an
/// `xsl:sort`) has no compiled form — the C's `comp == NULL` arm — so the call
/// answers WITHOUT sorting (the safe divergence; the C would dereference).
#[test]
fn an_unmapped_sort_node_answers_without_sorting() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: we own the docs, the style and the context for the call.
    unsafe {
        // Build a stylesheet whose for-each node we hand in as the "sort".
        let (sdoc, _sorts) = style_doc_with_sorts(&[SortSpec::new()]);
        let style = parse_stylesheet_doc(sdoc);
        assert!(!style.is_null());
        let (input, items) = input_doc_with_items(&[c"b", c"a"]);
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        let list = build_node_list(&items);
        (*ctxt).nodeList = list.cast::<c_void>();
        // The for-each is not reachable here as a node; instead hand in a node
        // from a DIFFERENT document (unmapped through the style registry).
        let foreign = xmlNewDocNode(input, core::ptr::null_mut(), cz(c"item"), core::ptr::null());
        assert!(!foreign.is_null());
        let foreign_sorts = [foreign];
        default_sort_function(
            ctxt.cast::<c_void>(),
            foreign_sorts.as_ptr().cast_mut().cast::<c_void>(),
            1,
        );
        assert_eq!(
            list_nodes(ctxt),
            vec![items[0], items[1]],
            "an unmapped sort does not sort"
        );
        assert_eq!(
            (*ctxt).state,
            XSLT_STATE_OK,
            "an unmapped sort keeps the state"
        );
        xmlFree(foreign.cast::<c_void>());
        free_node_list(list);
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}

/// A marker sort callback the context carries: `xsltDoSortFunction` dispatches
/// to `ctxt->sortfunc` when it is set (xsltutils.c:1442-1443), so the marker
/// runs INSTEAD of the default. It swaps the first two entries — distinctive
/// from a key sort.
unsafe extern "C" fn marker_sort(ctxt: *mut c_void, _sorts: *mut c_void, _nbsorts: c_int) {
    // SAFETY: `ctxt` is a live mirror with a nodeList of at least two nodes.
    unsafe {
        let c = ctxt as *mut XsltTransformContext;
        let list = (*c).nodeList as *mut XmlNodeSet;
        let tab = (*list).nodeTab;
        let tmp = *tab;
        *tab = *tab.add(1);
        *tab.add(1) = tmp;
    }
}

/// The dispatch: a context handler wins over the global (xsltutils.c:1442-1453).
#[test]
fn the_dispatch_calls_the_context_handler() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: we own the docs, the style, the context and the list for the call.
    unsafe {
        let (sdoc, sorts) = style_doc_with_sorts(&[SortSpec::new()]);
        let style = parse_stylesheet_doc(sdoc);
        assert!(!style.is_null());
        let (input, items) = input_doc_with_items(&[c"cherry", c"apple", c"banana"]);
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        let list = build_node_list(&items);
        (*ctxt).nodeList = list.cast::<c_void>();
        (*ctxt).sortfunc = marker_sort as *const () as *mut c_void;
        do_sort_function(
            ctxt.cast::<c_void>(),
            sorts.as_ptr().cast_mut().cast::<c_void>(),
            1,
        );
        // The marker swapped the first two; the default sort would have produced
        // [apple, banana, cherry].
        assert_eq!(
            list_nodes(ctxt),
            vec![items[1], items[0], items[2]],
            "the context handler ran instead of the default"
        );
        (*ctxt).sortfunc = core::ptr::null_mut();
        free_node_list(list);
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}

/// The dispatch with NO context handler rides the GLOBAL sort function, which
/// starts at the default export (xsltutils.c:1430/1450-1452) — so the list is
/// sorted by the default. The lock serialises against sortlocale's global test.
#[test]
fn the_dispatch_without_a_handler_rides_the_global() {
    let _alone = crate::apply::tests::lock();
    let _guard = crate::sortlocale::SORT_FUNC_LOCK
        .lock()
        .expect("sort func lock");
    // SAFETY: we own the docs, the style, the context and the list; the global
    // is reset to the default under the lock.
    unsafe {
        crate::sortlocale::set_sort_func(core::ptr::null_mut());
        let (sdoc, sorts) = style_doc_with_sorts(&[SortSpec::new()]);
        let style = parse_stylesheet_doc(sdoc);
        assert!(!style.is_null());
        let (input, items) = input_doc_with_items(&[c"banana", c"apple"]);
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        let list = build_node_list(&items);
        (*ctxt).nodeList = list.cast::<c_void>();
        (*ctxt).sortfunc = core::ptr::null_mut();
        do_sort_function(
            ctxt.cast::<c_void>(),
            sorts.as_ptr().cast_mut().cast::<c_void>(),
            1,
        );
        assert_eq!(
            list_nodes(ctxt),
            vec![items[1], items[0]],
            "the global default sorted the list"
        );
        free_node_list(list);
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}

// ---------------------------------------------------------------------------
// The DYNAMIC road: a `{…}` attribute is re-read at RUN time through the AVT
// road (xsltutils.c:1213-1270's dynamic arm), and the per-sort decision is
// handed to the key computation (xsltutils.c:1276).
// ---------------------------------------------------------------------------

/// A dynamic `@data-type` (`{'number'}`) is re-read at run time, so the number
/// road sorts (xsltutils.c:1217-1236). "10"/"2" in BYTE order is "10" first; as
/// NUMBERS 2 is first — the dynamic value decides.
#[test]
fn the_dynamic_data_type_makes_the_number_road() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: we own the docs, the style, the context and the list for the call.
    unsafe {
        let spec = SortSpec {
            data_type: Some(c"{'number'}"),
            ..SortSpec::new()
        };
        let (sdoc, sorts) = style_doc_with_sorts(&[spec]);
        let style = parse_stylesheet_doc(sdoc);
        assert!(!style.is_null());
        let (input, items) = input_doc_with_items(&[c"10", c"2"]);
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        let list = build_node_list(&items);
        (*ctxt).nodeList = list.cast::<c_void>();
        default_sort_function(
            ctxt.cast::<c_void>(),
            sorts.as_ptr().cast_mut().cast::<c_void>(),
            1,
        );
        let got = list_nodes(ctxt);
        assert_eq!(
            got,
            vec![items[1], items[0]],
            "2 before 10 — the dynamic data-type made it a number road"
        );
        assert_eq!(
            (*ctxt).state,
            XSLT_STATE_OK,
            "a valid dynamic data-type keeps the state"
        );
        free_node_list(list);
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}

/// A dynamic `@order` (`{'descending'}`) is re-read at run time, so the list
/// descends (xsltutils.c:1237-1255).
#[test]
fn the_dynamic_order_descends() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: we own the docs, the style, the context and the list for the call.
    unsafe {
        let spec = SortSpec {
            order: Some(c"{'descending'}"),
            ..SortSpec::new()
        };
        let (sdoc, sorts) = style_doc_with_sorts(&[spec]);
        let style = parse_stylesheet_doc(sdoc);
        assert!(!style.is_null());
        let (input, items) = input_doc_with_items(&[c"apple", c"banana"]);
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        let list = build_node_list(&items);
        (*ctxt).nodeList = list.cast::<c_void>();
        default_sort_function(
            ctxt.cast::<c_void>(),
            sorts.as_ptr().cast_mut().cast::<c_void>(),
            1,
        );
        let got = list_nodes(ctxt);
        assert_eq!(got, vec![items[1], items[0]], "banana before apple");
        free_node_list(list);
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}

/// A dynamic `@lang` (`{'de'}`) is re-read at run time and its VALUE drives the
/// collation (xsltutils.c:1256-1269). 'a' collates before 'B' under the German
/// shape — the reverse of the un-collated byte order.
#[test]
fn the_dynamic_lang_drives_the_collation() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: we own the docs, the style, the context and the list for the call.
    unsafe {
        let spec = SortSpec {
            lang: Some(c"{'de'}"),
            ..SortSpec::new()
        };
        let (sdoc, sorts) = style_doc_with_sorts(&[spec]);
        let style = parse_stylesheet_doc(sdoc);
        assert!(!style.is_null());
        let (input, items) = input_doc_with_items(&[c"B", c"a"]);
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        let list = build_node_list(&items);
        (*ctxt).nodeList = list.cast::<c_void>();
        default_sort_function(
            ctxt.cast::<c_void>(),
            sorts.as_ptr().cast_mut().cast::<c_void>(),
            1,
        );
        let got = list_nodes(ctxt);
        assert_eq!(got, vec![items[1], items[0]], "collation: a before B");
        free_node_list(list);
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}

/// An INVALID dynamic value (`{'bogus'}`) raises the context state on the engine
/// side (xsltutils.c:1227-1230); the safe divergence answers WITHOUT sorting and
/// keeps the list in document order.
#[test]
fn an_invalid_dynamic_value_answers_without_sorting() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: we own the docs, the style, the context and the list for the call.
    unsafe {
        let spec = SortSpec {
            data_type: Some(c"{'bogus'}"),
            ..SortSpec::new()
        };
        let (sdoc, sorts) = style_doc_with_sorts(&[spec]);
        let style = parse_stylesheet_doc(sdoc);
        assert!(!style.is_null());
        let (input, items) = input_doc_with_items(&[c"b", c"a"]);
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        let list = build_node_list(&items);
        (*ctxt).nodeList = list.cast::<c_void>();
        default_sort_function(
            ctxt.cast::<c_void>(),
            sorts.as_ptr().cast_mut().cast::<c_void>(),
            1,
        );
        assert_eq!(
            list_nodes(ctxt),
            vec![items[0], items[1]],
            "the invalid dynamic value answers without sorting"
        );
        free_node_list(list);
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}

/// An UNMATCHED brace in a dynamic `@data-type` (templates.c:318-323) leaves the
/// AVT answering the LITERAL value, which is then an INVALID data-type — the
/// setup raises, and the safe divergence answers WITHOUT sorting. (An unmatched
/// `@lang` instead answers an unresolvable literal and still sorts; that nuance
/// is the engine's `do_sort` arm, pinned there.)
#[test]
fn an_unmatched_brace_answers_without_sorting() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: we own the docs, the style, the context and the list for the call.
    unsafe {
        // `{'bogus'` — the closing brace is missing, so the AVT answers the
        // literal `{'bogus'`, which is not a valid data-type.
        let spec = SortSpec {
            data_type: Some(c"{'bogus'"),
            ..SortSpec::new()
        };
        let (sdoc, sorts) = style_doc_with_sorts(&[spec]);
        let style = parse_stylesheet_doc(sdoc);
        assert!(!style.is_null());
        let (input, items) = input_doc_with_items(&[c"b", c"a"]);
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        let list = build_node_list(&items);
        (*ctxt).nodeList = list.cast::<c_void>();
        default_sort_function(
            ctxt.cast::<c_void>(),
            sorts.as_ptr().cast_mut().cast::<c_void>(),
            1,
        );
        assert_eq!(
            list_nodes(ctxt),
            vec![items[0], items[1]],
            "the unmatched brace answers without sorting"
        );
        free_node_list(list);
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}

/// The mirror's context node is mapped and handed to the AVT road. With the
/// mirror's `node` SET (the `avt_mapped` arm), a dynamic `@data-type` still
/// sorts — proving the mapped-node branch runs and the AVT evaluates at it.
#[test]
fn the_dynamic_attribute_honours_the_mirror_node() {
    let _guard = crate::apply::tests::lock();
    // SAFETY: we own the docs, the style, the context and the list for the call.
    unsafe {
        let spec = SortSpec {
            data_type: Some(c"{'number'}"),
            ..SortSpec::new()
        };
        let (sdoc, sorts) = style_doc_with_sorts(&[spec]);
        let style = parse_stylesheet_doc(sdoc);
        assert!(!style.is_null());
        let (input, items) = input_doc_with_items(&[c"10", c"2"]);
        let ctxt = new_transform_context(style, input);
        assert!(!ctxt.is_null());
        // Set the mirror's context node so the AVT road maps it (not NULL).
        (*ctxt).node = items[0];
        let list = build_node_list(&items);
        (*ctxt).nodeList = list.cast::<c_void>();
        default_sort_function(
            ctxt.cast::<c_void>(),
            sorts.as_ptr().cast_mut().cast::<c_void>(),
            1,
        );
        let got = list_nodes(ctxt);
        assert_eq!(got, vec![items[1], items[0]], "2 before 10");
        free_node_list(list);
        free_transform_context(ctxt);
        xmlFreeDoc(input);
        free_stylesheet(style);
    }
}
