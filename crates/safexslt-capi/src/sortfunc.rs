//! `xsltDoSortFunction` + `xsltDefaultSortFunction` (xsltutils.c:1171-1454) —
//! the dispatch and the shell sort the HOST's C ABI rides.
//!
//! WHERE THE KEYS COME FROM. The host hands in an array of `xsl:sort` nodes and
//! `ctxt->nodeList`. libxslt reads `sort->psvi` (its precomp) and evaluates the
//! `@select` per node; OUR engine compiles the sort into its own `sorts` table,
//! so the capi maps every sort node through the stylesheet registry's reverse
//! table and computes the keys with [`TransformContext::host_sort_keys`] (the
//! [`crate::sortresult`] shape). The shell sort then reorders the HOST's
//! `nodeList->nodeTab` IN PLACE — the list is the observable state.
//!
//! WHAT THIS PORTS:
//! * :1200-1206 — the guards: `nbsorts <= 0 || nbsorts >= XSLT_MAX_SORT` and a
//!   NULL `sorts[0]` answer WITHOUT sorting;
//! * :1209-1211 — a NULL or short (<= 1) nodeList answers WITHOUT sorting,
//!   BEFORE the per-sort setup;
//! * :1213-1270 — the per-sort setup, STATIC-or-DYNAMIC ([`TransformContext::
//!   host_sort_setup`]): the STATIC arm reads `comp->number`/`comp->descending`/
//!   `comp->lang`; a `{…}` attribute is re-read at run time through the AVT road
//!   at the mirror's `node` (`ctxt->node`, templates.c:149). The per-sort
//!   `number` is handed to [`TransformContext::host_sort_keys`] (the C passes
//!   `number[0]` to `xsltComputeSortResultInternal`, xsltutils.c:1276);
//! * :1074-1139 — the keys per level; a node whose select fails sets
//!   `state = XSLT_STATE_STOPPED` (:1135-1137) and the sort STILL runs;
//! * :1112-1124 — a resolvable `lang` REPLACES the string key with the
//!   collation blob. The blob carries EMBEDDED NULs, so the comparator below
//!   compares FULL-BYTE (engine semantics) — the mirror's `genSortKey`
//!   handler is NOT consulted here: its answer is a C string whose length is not
//!   recoverable, and the default handler produces exactly the engine's blob
//!   (recorded divergence).
//! * :1286-1414 — the shell sort is [`sorted_order`], shared with the engine's own sort.
//!
//! RECORDED DIVERGENCES (all crash shapes or unreachable in reachable C):
//! * a NULL or unmapped `sorts[j]`, or one without a compiled form, answers
//!   WITHOUT sorting — the C dereferences `sort->psvi` (crash);

use core::ffi::{c_int, c_void};

use safexslt::runtime::{HostSortKey, TransformContext, sorted_order};
use safexslt::tree::NodeId;

use crate::apply::XSLT_STATE_STOPPED;
use crate::copyin::copy_in;
use crate::libxml2::{XmlNode, XmlNodeSet};
use crate::libxslt::XsltTransformContext;
use crate::stylesheet::{lookup_engine, stylesheet_arena_node};

/// `XSLT_MAX_SORT` (xsltInternals.h:208) — `nbsorts >= 15` answers WITHOUT
/// sorting (xsltutils.c:1200-1202; probe 28: exactly 15 sorts keep document
/// order and the transform SUCCEEDS).
const MAX_SORT: c_int = 15;

/// The sort callback shape (xsltutils.c:1171/1442-1453):
/// `void (*)(xsltTransformContextPtr ctxt, xmlNodePtr *sorts, int nbsorts)`.
type SortFn = unsafe extern "C" fn(*mut c_void, *mut c_void, c_int);

/// `xsltDoSortFunction` (xsltutils.c:1442-1454) — the dispatch: the context's
/// sort handler when set, else the GLOBAL one (which starts at the default sort
/// export, xsltutils.c:1430).
///
/// # Safety
///
/// `ctxt` is NULL or a live mirror [`crate::context::new_transform_context`]
/// handed back and not yet freed; `sorts` is NULL or an array of `nbsorts` live
/// `xsl:sort` nodes of the stylesheet's HOST document; `nbsorts` is the count.
/// A stored handler is a live sort callback the caller owns.
pub unsafe fn do_sort_function(ctxt: *mut c_void, sorts: *mut c_void, nbsorts: c_int) {
    // The C has NO NULL-context guard (it dereferences `ctxt->sortfunc` at
    // :1443); NULL is the safe divergence, like the other exports.
    if ctxt.is_null() {
        return;
    }
    // SAFETY: `ctxt` is a live mirror; `sortfunc` is a pointer field (offset
    // 288), and a stored handler is a live sort callback the caller owns. The
    // call passes the three arguments verbatim (xsltutils.c:1442-1453).
    unsafe {
        let handler = (*ctxt.cast::<XsltTransformContext>()).sortfunc;
        if !handler.is_null() {
            let f: SortFn = std::mem::transmute::<usize, SortFn>(handler as usize);
            crate::pump::on_host(|| f(ctxt, sorts, nbsorts));
        } else {
            // The global starts at the default sort export or holds a handler
            // xsltSetSortFunc stored (xsltutils.c:1430/1450-1452).
            let global = crate::sortlocale::global_sort_func();
            if !global.is_null() {
                let f: SortFn = std::mem::transmute::<usize, SortFn>(global as usize);
                crate::pump::on_host(|| f(ctxt, sorts, nbsorts));
            }
        }
    }
}

/// `xsltDefaultSortFunction` (xsltutils.c:1171-1427) — reorder the HOST's
/// `ctxt->nodeList` IN PLACE by the compiled sorts.
///
/// # Safety
///
/// `ctxt` is NULL or a live mirror [`crate::context::new_transform_context`]
/// handed back and not yet freed; `sorts` is NULL or an array of `nbsorts` live
/// `xsl:sort` nodes of the stylesheet's HOST document; `nbsorts` is the count.
/// The list nodes are live input-document nodes the caller owns for the call.
pub unsafe fn default_sort_function(ctxt: *mut c_void, sorts: *mut c_void, nbsorts: c_int) {
    // xsltutils.c:1200-1204 — the guards.
    if ctxt.is_null() || sorts.is_null() || nbsorts <= 0 || nbsorts >= MAX_SORT {
        return;
    }
    // SAFETY: `ctxt`/`sorts` are live per the contract; every field read below
    // belongs to a mirror the caller keeps for the whole call.
    unsafe {
        let ctxt = ctxt as *mut XsltTransformContext;
        let sorts_arr = sorts as *mut *mut XmlNode;
        // :1205-1206 — a NULL `sorts[0]` answers without sorting.
        if (*sorts_arr).is_null() {
            return;
        }
        // :1209-1211 — a NULL or short nodeList answers WITHOUT sorting, before
        // the per-sort setup (so the attributes are never evaluated).
        let list = (*ctxt).nodeList as *mut XmlNodeSet;
        if list.is_null() || (*list).nodeNr <= 1 {
            return;
        }
        let nodes = core::slice::from_raw_parts((*list).nodeTab, (*list).nodeNr as usize).to_vec();
        let sort_nodes = core::slice::from_raw_parts(sorts_arr, nbsorts as usize);
        // Map every sort node through the stylesheet registry's reverse table
        // (the C reads `sorts[j]->psvi`). A NULL or unmapped entry is the
        // `comp == NULL` arm — the C would dereference it (crash); answering
        // without sorting is the safe divergence.
        let sort_ids = sort_nodes
            .iter()
            .map(|&node| stylesheet_arena_node((*ctxt).style, node))
            .collect::<Option<Vec<_>>>();
        let Some(sort_ids) = sort_ids else {
            return;
        };
        // Called by a host's own sort function, the run itself has the variables the keys
        // may use, and nodes of any document.
        if let Some((ctx, node_ids, at)) = crate::hostsort::running(ctxt, &nodes) {
            sort_list(ctx, ctxt, &sort_ids, &node_ids, at, &nodes);
            return;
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
            return;
        };
        let engine = match lookup_engine((*ctxt).style) {
            Some(e) => e,
            None => return,
        };
        // A node the copy does not carry is not in the input doc — the safe divergence.
        let node_ids = nodes.iter().map(|&node| copied.arena_node(node));
        let Some(node_ids) = node_ids.collect::<Option<Vec<_>>>() else {
            return;
        };
        // The mirror's context node for the DYNAMIC AVT road: the AVT is
        // evaluated at `ctxt->node` (templates.c:149), so map it through the
        // copy-IN's reverse table BEFORE the doc is handed to the engine. NULL
        // or unmapped → the engine context's own node (the root), the safe
        // divergence — a host that never set `node` still sorts a constant AVT.
        let avt_mapped = if (*ctxt).node.is_null() {
            None
        } else {
            // SAFETY: `(*ctxt).node` is a live input node the caller owns.
            copied.arena_node((*ctxt).node)
        };
        let arena = copied.into_doc();
        let ctx = match TransformContext::new(&engine, &arena) {
            Ok(c) => c,
            Err(_) => return,
        };
        // The AVT context node: the mapped `ctxt->node`, else the engine's root.
        let avt_node = avt_mapped.unwrap_or_else(|| ctx.node.get());
        sort_list(&ctx, ctxt, &sort_ids, &node_ids, avt_node, &nodes);
    }
}

/// The sorting itself (xsltutils.c:1213-1414): the settings of `sort_ids`, the keys of
/// `node_ids`, and `nodes` put into `ctxt->nodeList` in the new order.
///
/// # Safety
///
/// `ctxt` is live, and its `nodeList` holds as many nodes as `nodes`.
unsafe fn sort_list(
    ctx: &TransformContext<'_>,
    ctxt: *mut XsltTransformContext,
    sort_ids: &[NodeId],
    node_ids: &[NodeId],
    avt_node: NodeId,
    nodes: &[*mut XmlNode],
) {
    let n = sort_ids.len();
    let len = nodes.len();
    // SAFETY: the contract above.
    unsafe {
        let tab = (*(*ctxt).nodeList.cast::<XmlNodeSet>()).nodeTab;
        // :1213-1270 — the per-sort setup, STATIC-or-DYNAMIC
        // ([`TransformContext::host_sort_setup`]). A `{…}` attribute is re-read
        // at run time through the AVT road. A node without a compiled form is
        // the C's `comp == NULL` (it would dereference; the safe divergence
        // answers without sorting); a failing AVT or an invalid dynamic value
        // raises the context state on the engine side — the safe divergence
        // answers without sorting too.
        let mut number = Vec::with_capacity(n);
        let mut desc = Vec::with_capacity(n);
        let mut collations = Vec::with_capacity(n);
        for &id in sort_ids {
            match ctx.host_sort_setup(id, avt_node) {
                Some(Ok(s)) => {
                    number.push(s.number);
                    desc.push(s.descending);
                    collations.push(s.collation());
                }
                _ => return,
            }
        }
        // :1074-1139 — the keys. A resolvable `lang` REPLACES the string key with the
        // engine's collation blob (the default `genSortKey` shape, xsltutils.c:1112-1124).
        // xsltutils.c:1276 — the sort function hands the per-sort `number` to the key
        // computation. A node whose select fails raises STOPPED (:1135-1137); the sort
        // still runs.
        let mut stopped = false;
        let order = sorted_order(len, &desc, |j, order| {
            let listed: Vec<NodeId> = order.iter().map(|&place| node_ids[place]).collect();
            let mut keys = ctx.host_sort_keys(sort_ids[j], &listed, Some(number[j]));
            if let Some(collation) = &collations[j] {
                for key in keys.iter_mut() {
                    if let Some(HostSortKey::Str(text)) = key {
                        *text = collation.sort_key(text);
                    }
                }
            }
            stopped |= keys.iter().any(|k| k.is_none());
            Ok::<_, core::convert::Infallible>(keys)
        });
        let Ok(order) = order;
        if stopped {
            (*ctxt).state = XSLT_STATE_STOPPED;
        }
        // :1398-1408 — the C swaps the list along with the key arrays; applying
        // the final order to `nodeTab` gives the same permutation.
        for (pos, &src) in order.iter().enumerate() {
            // `tab` is an array of `nodeNr` live node pointers; `order` is a
            // permutation of 0..len, so every write lands in bounds (the outer
            // unsafe block).
            *tab.add(pos) = nodes[src];
        }
    }
}

#[cfg(test)]
mod tests;
