//! `xsltComputeSortResult` (+Internal) — the sort-key computation the host's
//! sort road rides (xsltutils.c:1010-1169).
//!
//! WHERE THE EXPRESSION AND THE KEYS COME FROM. The host hands in an `xsl:sort`
//! node and a `ctxt->nodeList`. libxslt reads `sort->psvi` (its precomp) and
//! evaluates the `@select` per node; OUR engine compiles the sort into its own
//! `sorts` table at engine start, so the capi maps the host sort node through
//! the stylesheet registry's reverse table, evaluates the select per node with
//! [`TransformContext::host_sort_keys`], and stamps each answer into a libxml2
//! `_xmlXPathObject` built BY HAND (the host's XPath-module constructors are not
//! importable, and the engine's answer is what the host asked for).
//!
//! THE STATE flips follow the C exactly:
//! * a sort with no compiled form answers through the GENERIC handler with
//!   "xsl:sort : compilation failed" (xsltutils.c:1042-1046) — the same arm
//!   libxslt's `comp == NULL` reaches;
//! * a NULL or short nodeList (<= 1 node) answers NULL silently (:1051-1053);
//! * a node whose select fails to evaluate sets `state = XSLT_STATE_STOPPED` and
//!   answers NULL for that node (:1135-1137) — the loop goes on;
//! * the locale's collation (genSortKey) REPLACES the string key (:1113-1124).
//!   Only the INTERNAL takes a locale; the export always passes NULL (:1167-
//!   1168), so the collation road is dead on the export and live only for
//!   `xsltDefaultSortFunction` (a later task).
//!
//! WHAT IS NOT HERE:
//! * the comparator / shell sort that CONSUMES these keys — that is
//!   `xsltDoSortFunction` / `xsltDefaultSortFunction`;
//! * the error-context line libxslt's `xsltTransformError` prefixes to the
//!   "sort key is null" message (xsltutils.c:780) — a stderr-wording corner.

#![allow(non_snake_case)] // the params keep libxslt's C names (nodeList, ...)

use core::ffi::c_void;

use safexslt::runtime::{HostSortKey, TransformContext};
use safexslt::tree::NodeId;

use crate::apply::XSLT_STATE_STOPPED;
use crate::copyin::copy_in;
use crate::errhook::route_compile_lines;
use crate::libxml2::{
    XPATH_NUMBER, XPATH_STRING, XmlChar, XmlNode, XmlNodeSet, XmlXPathObject, xmlFree, xmlMalloc,
    xmlStrdup,
};
use crate::libxslt::XsltTransformContext;
use crate::stylesheet::{lookup_engine, stylesheet_arena_node};

/// The `genSortKey` callback shape (xsltutils.c:1115):
/// `xmlChar *(*)(void *locale, const xmlChar *string)`.
type GenSortKeyFn = unsafe extern "C" fn(*mut c_void, *const XmlChar) -> *mut XmlChar;

/// `xsltComputeSortResult` (xsltutils.c:1160-1169) — the export. libxslt reads
/// `comp->number` off `sort->psvi` and passes `locale = NULL`; our engine's
/// CompiledSort carries the data-type decision, so [`TransformContext::
/// host_sort_keys`] applies it and the export is the internal with a NULL
/// locale.
///
/// # Safety
///
/// `ctxt` is NULL or a live mirror [`crate::context::new_transform_context`]
/// handed back and not yet freed; `sort` is NULL or a live `xsl:sort` node of
/// the stylesheet's HOST document. On a non-NULL answer the result is an array
/// of libxml2-memory objects: the caller frees each with `xmlXPathFreeObject`
/// and the array itself with `xmlFree`.
pub unsafe fn compute_sort_result(ctxt: *mut c_void, sort: *mut c_void) -> *mut c_void {
    // xsltutils.c:1167-1168 — the export IS the internal with a NULL locale.
    // SAFETY: `ctxt`/`sort` are NULL or live per the contract above; the
    // internal's own guards run inside it.
    unsafe { compute_sort_result_internal(ctxt, sort, core::ptr::null_mut()) }
}

/// `xsltComputeSortResultInternal` (xsltutils.c:1022-1148) — the shared body.
/// The C's `number` parameter is absorbed into the engine's CompiledSort (the
/// data-type decision lives there), and `locale` is NULL on the export road; a
/// non-NULL locale triggers the genSortKey replacement (:1113-1124).
///
/// # Safety
///
/// `ctxt` is NULL or a live mirror; `sort` is NULL or a live `xsl:sort` node of
/// the stylesheet's HOST document; `locale` is NULL or a locale
/// [`crate::sortlocale::default_new_locale`] handed out. The answer (when
/// non-NULL) is an array of libxml2-memory objects the caller frees.
pub unsafe fn compute_sort_result_internal(
    ctxt: *mut c_void,
    sort: *mut c_void,
    locale: *mut c_void,
) -> *mut c_void {
    // The C dereferences both pointers (a crash); NULL is the safe divergence,
    // like the other exports' NULL-ctxt arms.
    if ctxt.is_null() || sort.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: `ctxt`/`sort` are live per the contract above; every field read
    // below belongs to a mirror the caller keeps for the whole call.
    unsafe {
        let ctxt = ctxt as *mut XsltTransformContext;
        let sort = sort as *mut XmlNode;
        // The host sort node -> the engine's node, through the stylesheet
        // registry's REVERSE table. A node the table does not carry is not a
        // stylesheet instruction — the safe divergence (the C would read its
        // psvi; no reachable caller hands one in).
        let sort_id = match stylesheet_arena_node((*ctxt).style, sort) {
            Some(id) => id,
            None => return core::ptr::null_mut(),
        };
        let list = (*ctxt).nodeList as *mut XmlNodeSet;
        let nodes = if list.is_null() || (*list).nodeNr <= 0 {
            Vec::new()
        } else {
            core::slice::from_raw_parts((*list).nodeTab, (*list).nodeNr as usize).to_vec()
        };
        // Called by a host's own sort function, the run itself has the variables the keys
        // may use, and nodes of any document.
        if let Some((ctx, node_ids, _)) = crate::hostsort::running(ctxt, &nodes) {
            return sort_keys(ctx, ctxt, sort, sort_id, &node_ids, locale);
        }
        // The INPUT document: `(*ctxt).document->doc` is the host's live doc.
        let host_doc = if (*ctxt).document.is_null() {
            core::ptr::null_mut()
        } else {
            (*(*ctxt).document).doc
        };
        let copied = if host_doc.is_null() {
            None
        } else {
            // SAFETY: `host_doc` is the host's live doc the caller owns;
            // copy_in only READS it.
            copy_in(host_doc)
        };
        let Some(copied) = copied else {
            return core::ptr::null_mut();
        };
        let engine = match lookup_engine((*ctxt).style) {
            Some(e) => e,
            None => return core::ptr::null_mut(),
        };
        // A node the copy does not carry is not in the input doc — the safe divergence
        // (every list node IS an input node).
        let node_ids = nodes.iter().map(|&node| copied.arena_node(node));
        let Some(node_ids) = node_ids.collect::<Option<Vec<_>>>() else {
            return core::ptr::null_mut();
        };
        let arena = copied.into_doc();
        let ctx = match TransformContext::new(&engine, &arena) {
            Ok(c) => c,
            Err(_) => return core::ptr::null_mut(),
        };
        sort_keys(&ctx, ctxt, sort, sort_id, &node_ids, locale)
    }
}

/// The keys themselves (xsltutils.c:1041-1148), one per node.
///
/// # Safety
///
/// As [`compute_sort_result_internal`]; `sort_id` and `node_ids` belong to `ctx`.
unsafe fn sort_keys(
    ctx: &TransformContext<'_>,
    ctxt: *mut XsltTransformContext,
    sort: *mut XmlNode,
    sort_id: NodeId,
    node_ids: &[NodeId],
    locale: *mut c_void,
) -> *mut c_void {
    // SAFETY: the contract above.
    unsafe {
        // xsltutils.c:1041-1046 — the comp guard: a sort with no compiled form
        // reports through the GENERIC handler (the C's `xsltGenericError`).
        if !ctx.has_compiled_sort(sort_id) {
            route_compile_lines(&["xsl:sort : compilation failed".to_string()]);
            return core::ptr::null_mut();
        }
        // xsltutils.c:1051-1053 — a NULL or short list answers NULL silently.
        if node_ids.len() <= 1 {
            return core::ptr::null_mut();
        }
        let len = node_ids.len();
        // xsltutils.c:1061-1066 — the results array: `len` object pointers.
        let arr_size = len * core::mem::size_of::<*mut XmlXPathObject>();
        let raw = xmlMalloc(arr_size);
        if raw.is_null() {
            route_compile_lines(&["xsltComputeSortResult: memory allocation failure".to_string()]);
            return core::ptr::null_mut();
        }
        let arr = raw.cast::<*mut XmlXPathObject>();
        // Every slot is assigned in the loop below (an object or NULL), exactly
        // as the C's `results[i]` always writes; no zero-fill is needed.
        // xsltutils.c:1164-1168: `comp->number` decides, which is the compiled sort's
        // static form unless a host's function stored something else there.
        let number = crate::hostsort::form_number(sort);
        let keys = ctx.host_sort_keys(sort_id, node_ids, number);
        let mut stopped = false;
        for (i, key) in keys.iter().enumerate() {
            match key {
                Some(HostSortKey::Num(value)) => {
                    // xsltutils.c:1101-1103 — the number road keeps the object.
                    *arr.add(i) = build_number_object(*value, i as core::ffi::c_int);
                }
                Some(HostSortKey::Str(text)) => {
                    // xsltutils.c:1112-1126 — the string road.
                    let obj = build_string_object(text, i as core::ffi::c_int);
                    if !obj.is_null() && !locale.is_null() {
                        // :1113-1124 — the locale REPLACES the string with the
                        // collation blob; a NULL blob reports and keeps the raw.
                        let str = (*obj).stringval;
                        let f: GenSortKeyFn =
                            std::mem::transmute::<usize, GenSortKeyFn>((*ctxt).genSortKey as usize);
                        let sort_key = crate::pump::on_host(|| f(locale, str));
                        if sort_key.is_null() {
                            report_sort_key_null(ctxt, sort);
                        } else {
                            (*obj).stringval = sort_key;
                            xmlFree(str.cast::<c_void>());
                        }
                    }
                    *arr.add(i) = obj;
                }
                // xsltutils.c:1135-1137 — a failing select answers NULL for this
                // node and raises STOPPED; the loop goes on.
                None => {
                    stopped = true;
                    *arr.add(i) = core::ptr::null_mut();
                }
            }
        }
        if stopped {
            // :1136 — the state is raised UNCONDITIONALLY to STOPPED.
            (*ctxt).state = XSLT_STATE_STOPPED;
        }
        arr.cast::<c_void>()
    }
}

/// A NUMBER key object (xsltutils.c:1101-1103): `type = XPATH_NUMBER`,
/// `floatval`, `index = i`. Built BY HAND — xmlMalloc + zeroed — because the host's
/// XPath-object constructors are not importable; libxslt memsets the whole block
/// (xpath.c:4062).
///
/// # Safety
///
/// The block is libxml2 memory the caller frees with `xmlXPathFreeObject`.
unsafe fn build_number_object(value: f64, index: core::ffi::c_int) -> *mut XmlXPathObject {
    let size = core::mem::size_of::<XmlXPathObject>();
    // SAFETY: xmlMalloc is libxml2's allocator; a fresh block of the mirror's
    // own size, NULL on OOM.
    let raw = unsafe { xmlMalloc(size) };
    if raw.is_null() {
        return core::ptr::null_mut();
    }
    let obj = raw.cast::<XmlXPathObject>();
    // SAFETY: the block is freshly allocated with this struct's size, so every
    // byte is owned and writable; xpath.c:4062 memsets the whole block.
    unsafe {
        core::ptr::write_bytes(obj.cast::<u8>(), 0, size);
        (*obj).type_ = XPATH_NUMBER;
        (*obj).floatval = value;
        (*obj).index = index;
        obj
    }
}

/// A STRING key object (xsltutils.c:1112-1126): `type = XPATH_STRING`,
/// `stringval` (xmlStrdup), `index = i`. Built BY HAND.
///
/// # Safety
///
/// The block and its `stringval` are libxml2 memory the caller frees with
/// `xmlXPathFreeObject`.
unsafe fn build_string_object(text: &str, index: core::ffi::c_int) -> *mut XmlXPathObject {
    let size = core::mem::size_of::<XmlXPathObject>();
    // SAFETY: xmlMalloc is libxml2's allocator; a fresh block, NULL on OOM.
    let raw = unsafe { xmlMalloc(size) };
    if raw.is_null() {
        return core::ptr::null_mut();
    }
    let obj = raw.cast::<XmlXPathObject>();
    // SAFETY: the block is freshly allocated with this struct's size.
    unsafe {
        core::ptr::write_bytes(obj.cast::<u8>(), 0, size);
        (*obj).type_ = XPATH_STRING;
        // xmlStrdup stops at the first NUL (xpath.c:4104), so the block's string
        // is the text up to the first NUL. The Vec MUST carry its own NUL: an
        // unterminated pointer reads past the allocation (the globals.rs lesson).
        let mut bytes: Vec<u8> = text.bytes().take_while(|&b| b != 0).collect();
        bytes.push(0);
        let dup = xmlStrdup(bytes.as_ptr().cast::<XmlChar>());
        if dup.is_null() {
            // xpath.c:4105-4107 — the OOM arm frees the block, answers NULL.
            xmlFree(raw);
            return core::ptr::null_mut();
        }
        (*obj).stringval = dup;
        (*obj).index = index;
        obj
    }
}

/// The "sort key is null" report (xsltutils.c:1117-1119).
///
/// # Safety
///
/// `ctxt` is a live mirror; `sort` is a live node of the stylesheet's doc.
unsafe fn report_sort_key_null(ctxt: *mut XsltTransformContext, sort: *mut XmlNode) {
    // SAFETY: the contract above.
    unsafe {
        crate::errhook::transform_error(
            ctxt,
            core::ptr::null_mut(),
            sort,
            b"xsltComputeSortResult: sort key is null\n",
        );
    }
}

#[cfg(test)]
mod tests;
