//! Sorting with a function of the host (`xsltSetSortFunc`, `xsltSetCtxtSortFunc`).
//!
//! In C every `xsl:sort` goes through `xsltDoSortFunction` (xsltutils.c:1442-1453), so a
//! host that stored a function orders the nodes itself: it reads the compiled form behind
//! `sorts[i]->psvi` and the nodes in `ctxt->nodeList`, usually calls
//! `xsltComputeSortResult` for the keys, and leaves the new order in `nodeList`. The engine
//! asks the hook built here before it sorts, and the hook puts these structures together.
//!
//! `comp` and `nsList` of the compiled form stay NULL: the expression is compiled by our own
//! XPath engine, and the functions a host evaluates it with find it through the node.

use safexslt::tree::NumberMap as HashMap;
use std::cell::RefCell;
use std::ffi::{CString, c_int, c_void};
use std::sync::{Arc, Mutex};

use safexslt::Error;
use safexslt::runtime::{HostSortForm, HostSortHook, SortAttribute, TransformContext};
use safexslt::tree::NodeId;

use crate::hostfn::{fragment_host_node, host_input_node};
use crate::later::Later;
use crate::libxml2::{
    XmlChar, XmlNode, XmlXPathContext, xmlDictLookup, xmlFree, xmlMalloc, xmlXPathFreeNodeSet,
    xmlXPathNodeSetCreate,
};
use crate::libxslt::{XsltStylePreComp, XsltStylesheet, XsltTransformContext};

/// `XSLT_FUNC_SORT` (xsltInternals.h:424).
const XSLT_FUNC_SORT: c_int = 2;

/// `xsltSortFunc` (xsltInternals.h:419).
type SortFn = unsafe extern "C" fn(*mut XsltTransformContext, *mut *mut XmlNode, c_int);

/// The sort a host's function is busy with.
struct Active {
    /// The engine's node for every node of the list, by the host node's address.
    nodes: HashMap<usize, NodeId>,
    /// The node the instruction runs at.
    context_node: NodeId,
}

thread_local! {
    /// The sorts in progress on this thread, innermost last: a key may sort again.
    static ACTIVE: RefCell<Vec<Active>> = const { RefCell::new(Vec::new()) };
}

/// Two runs may share a stylesheet, and both may need the compiled form first.
static FORMS: Mutex<()> = Mutex::new(());

/// Build the hook of one run from the input document's tables (node, attribute, namespace).
pub(crate) fn build(
    hosts: Arc<Vec<usize>>,
    attrs: Later<NodeId, usize>,
    nss: Later<NodeId, usize>,
    input_doc_id: u32,
) -> HostSortHook {
    Arc::new(
        move |ctx: &TransformContext<'_>, context_node, sorts: &[NodeId], list: &[NodeId]| {
            // SAFETY: parked by the run that is asking, on this very thread.
            let ctxt = unsafe { crate::live::mirror_ctxt() }?;
            // SAFETY: the run's own context, live for the whole run.
            let function = unsafe { host_function(ctxt) }?;
            let _copies = crate::frags::Using::start();
            let host_of = |id: NodeId| {
                if id.doc == input_doc_id {
                    Some(host_input_node(&hosts, &attrs, &nss, input_doc_id, id))
                        .filter(|p| !p.is_null())
                } else {
                    fragment_host_node(ctx, id)
                }
            };
            // A global variable is computed before the run announces its context.
            crate::live::park_context(ctx);
            // SAFETY: as above; the copies behind `host_of` live until after the call.
            unsafe { sort_with(ctx, ctxt, function, context_node, sorts, list, &host_of) }
        },
    )
}

/// The function that replaces the library's own, if a host stored one.
///
/// # Safety
///
/// `ctxt` is a live context.
unsafe fn host_function(ctxt: *mut XsltTransformContext) -> Option<SortFn> {
    // SAFETY: the contract above.
    let own = unsafe { (*ctxt).sortfunc };
    let function = if own.is_null() {
        crate::sortlocale::global_sort_func()
    } else {
        own
    };
    let default = crate::exports::xsltDefaultSortFunction as *const () as *mut c_void;
    if function.is_null() || function == default {
        return None;
    }
    // SAFETY: a stored handler is a live sort function of the host.
    Some(unsafe { std::mem::transmute::<*mut c_void, SortFn>(function) })
}

/// Hand the list to the host's function and read back what it left. `None` when a node has
/// no counterpart the host could be shown; the engine then sorts by itself.
///
/// # Safety
///
/// `ctxt` is the context of the run `ctx`, `host_of` answers nodes that outlive the call.
unsafe fn sort_with(
    ctx: &TransformContext<'_>,
    ctxt: *mut XsltTransformContext,
    function: SortFn,
    context_node: NodeId,
    sorts: &[NodeId],
    list: &[NodeId],
    host_of: &dyn Fn(NodeId) -> Option<*mut XmlNode>,
) -> Option<Result<Vec<NodeId>, Error>> {
    if list.is_empty() {
        return None;
    }
    // SAFETY: the contract above; every block is checked before it is written, and the
    // context gets its fields back.
    unsafe {
        let mut sort_nodes = Vec::with_capacity(sorts.len());
        for &sort in sorts {
            sort_nodes.push(sort_node((*ctxt).style, sort, &ctx.host_sort_form(sort))?);
        }
        let hosts: Vec<*mut XmlNode> = list.iter().map(|&id| host_of(id)).collect::<Option<_>>()?;
        let at = host_of(context_node).unwrap_or(core::ptr::null_mut());
        let set = xmlXPathNodeSetCreate(core::ptr::null_mut());
        if set.is_null() {
            return None;
        }
        // Filled directly: xmlXPathNodeSetAdd would compare every node with all before it.
        let tab = xmlMalloc(hosts.len() * size_of::<*mut XmlNode>()).cast::<*mut XmlNode>();
        let count = c_int::try_from(hosts.len()).ok();
        let (false, Some(count)) = (tab.is_null(), count) else {
            xmlFree(tab.cast());
            xmlXPathFreeNodeSet(set);
            return None;
        };
        core::ptr::copy_nonoverlapping(hosts.as_ptr(), tab, hosts.len());
        (*set).nodeTab = tab;
        (*set).nodeNr = count;
        (*set).nodeMax = count;

        let nodes = hosts.iter().zip(list);
        ACTIVE.with(|slot| {
            slot.borrow_mut().push(Active {
                nodes: nodes.map(|(&host, &id)| (host as usize, id)).collect(),
                context_node,
            });
        });
        let xpath = (*ctxt).xpathCtxt.cast::<XmlXPathContext>();
        let old = ((*ctxt).node, (*ctxt).nodeList, (*ctxt).inst);
        let old_xpath = (!xpath.is_null()).then(|| ((*xpath).node, (*xpath).doc));
        (*ctxt).node = at;
        (*ctxt).nodeList = set.cast();
        let inst = (*sort_nodes[0]).parent;
        if !inst.is_null() {
            (*ctxt).inst = inst;
        }
        if old_xpath.is_some() && !at.is_null() {
            (*xpath).node = at;
            (*xpath).doc = (*at).doc;
        }
        crate::pump::on_host(|| {
            function(ctxt, sort_nodes.as_mut_ptr(), sort_nodes.len() as c_int);
        });
        // The function may have replaced the list, like any other field of the context.
        let left = (*ctxt).nodeList.cast::<crate::libxml2::XmlNodeSet>();
        ((*ctxt).node, (*ctxt).nodeList, (*ctxt).inst) = old;
        if let Some(old) = old_xpath {
            ((*xpath).node, (*xpath).doc) = old;
        }
        let mut sorted = Vec::with_capacity(list.len());
        if !left.is_null() {
            for i in 0..usize::try_from((*left).nodeNr).unwrap_or(0) {
                sorted.extend(engine_node(ctx, (*ctxt).style, *(*left).nodeTab.add(i)));
            }
            xmlXPathFreeNodeSet(left);
        }
        ACTIVE.with(|slot| slot.borrow_mut().pop());
        if let Some(err) = crate::foreign::take_failure() {
            return Some(Err(err));
        }
        if (*ctxt).state == crate::apply::XSLT_STATE_STOPPED {
            ctx.note_host_stopped();
        }
        Some(Ok(sorted))
    }
}

/// The engine's node for a node of `ctxt->nodeList`.
fn engine_node(
    ctx: &TransformContext<'_>,
    style: *mut XsltStylesheet,
    host: *mut XmlNode,
) -> Option<NodeId> {
    let listed = ACTIVE.with(|slot| {
        let active = slot.borrow();
        active.last()?.nodes.get(&(host as usize)).copied()
    });
    listed.or_else(|| crate::foreign::engine_node(ctx, style, host))
}

/// The running transformation of `ctxt`, its counterparts of the nodes in `hosts` and the
/// node its sort attributes are evaluated at. `None` outside a run on this thread, and when
/// one of the nodes is unknown to it.
///
/// # Safety
///
/// `ctxt` and every node are live. The reference must not outlive the current callback.
pub(crate) unsafe fn running<'a>(
    ctxt: *mut XsltTransformContext,
    hosts: &[*mut XmlNode],
) -> Option<(&'a TransformContext<'a>, Vec<NodeId>, NodeId)> {
    // SAFETY: the contract above; the parked context is the one running on this thread.
    unsafe {
        if crate::live::mirror_ctxt()? != ctxt {
            return None;
        }
        let ctx = crate::live::live_context()?;
        let nodes = hosts.iter().map(|&p| engine_node(ctx, (*ctxt).style, p));
        let nodes = nodes.collect::<Option<Vec<_>>>()?;
        let at = ACTIVE.with(|slot| slot.borrow().last().map(|active| active.context_node));
        Some((ctx, nodes, at.unwrap_or_else(|| ctx.node.get())))
    }
}

/// The host's `xsl:sort` element for `id`, with its compiled form behind `psvi`.
///
/// # Safety
///
/// `style` is NULL or a live stylesheet.
unsafe fn sort_node(
    style: *mut XsltStylesheet,
    id: NodeId,
    form: &HostSortForm,
) -> Option<*mut XmlNode> {
    let node = crate::stylesheet::stylesheet_host_node(style, id)?;
    let _guard = FORMS.lock().unwrap_or_else(|err| err.into_inner());
    // SAFETY: a live element, and nobody else writes its `psvi` while the lock is held.
    unsafe {
        if (*node).psvi.is_null() {
            (*node).psvi = new_form(style, node, form)?.cast();
        }
    }
    Some(node)
}

/// `xsltSortComp` (preproc.c:673-764): the compiled form, owned by the stylesheet.
///
/// # Safety
///
/// `style` is live.
unsafe fn new_form(
    style: *mut XsltStylesheet,
    inst: *mut XmlNode,
    form: &HostSortForm,
) -> Option<*mut XsltStylePreComp> {
    // SAFETY: the contract above; the block is zeroed before a field is used, and the
    // strings belong to the stylesheet's dictionary, as in C.
    unsafe {
        let text = |value: Option<&str>| -> *const XmlChar {
            let value = value.and_then(|v| CString::new(v).ok());
            value.map_or(core::ptr::null(), |v| {
                xmlDictLookup((*style).dict, v.as_ptr().cast::<XmlChar>(), -1)
            })
        };
        let attr = |value: &SortAttribute| (text(value.0.as_deref()), c_int::from(value.1));
        let is = |value: &SortAttribute, word: &str| c_int::from(value.0.as_deref() == Some(word));
        let size = size_of::<XsltStylePreComp>();
        let comp = xmlMalloc(size).cast::<XsltStylePreComp>();
        if comp.is_null() {
            return None;
        }
        core::ptr::write_bytes(comp.cast::<u8>(), 0, size);
        (*comp).type_ = XSLT_FUNC_SORT;
        (*comp).func = crate::exports::tail::xsltSort as *const () as *mut c_void;
        (*comp).inst = inst;
        ((*comp).stype, (*comp).has_stype) = attr(&form.data_type);
        (*comp).number = is(&form.data_type, "number");
        ((*comp).order, (*comp).has_order) = attr(&form.order);
        (*comp).descending = is(&form.order, "descending");
        // preproc.c:722-724 notes the presence of case-order in `has_use`.
        ((*comp).case_order, (*comp).has_use) = attr(&form.case_order);
        (*comp).lower_first = is(&form.case_order, "lower-first");
        ((*comp).lang, (*comp).has_lang) = attr(&form.lang);
        (*comp).select = text(Some(&form.select));
        (*comp).next = (*style).preComps.cast();
        (*style).preComps = comp.cast();
        Some(comp)
    }
}

/// The compiled form's `number`, which a host's function may just have set from a
/// `data-type` that is only known at run time. `None` for a node without a form.
///
/// # Safety
///
/// `sort` is a live element of a stylesheet.
pub(crate) unsafe fn form_number(sort: *mut XmlNode) -> Option<bool> {
    // SAFETY: the contract above; only `sort_node` fills `psvi` of a stylesheet element.
    unsafe {
        let comp = (*sort).psvi.cast::<XsltStylePreComp>();
        (!comp.is_null()).then(|| (*comp).number != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{offset_of, size_of};

    #[test]
    fn the_compiled_form_has_the_layout_of_the_c_struct() {
        // Counted from xsltInternals.h:1360-1411; the leading fields and `lower_first` are
        // what host functions read. These offsets hold where a pointer has 8 bytes.
        assert_eq!(size_of::<usize>(), 8);
        assert_eq!(offset_of!(XsltStylePreComp, inst), 24);
        assert_eq!(offset_of!(XsltStylePreComp, stype), 32);
        assert_eq!(offset_of!(XsltStylePreComp, number), 44);
        assert_eq!(offset_of!(XsltStylePreComp, descending), 60);
        assert_eq!(offset_of!(XsltStylePreComp, case_order), 80);
        assert_eq!(offset_of!(XsltStylePreComp, lower_first), 88);
        assert_eq!(offset_of!(XsltStylePreComp, select), 176);
        assert_eq!(offset_of!(XsltStylePreComp, comp), 296);
        assert_eq!(size_of::<XsltStylePreComp>(), 320);
    }

    #[test]
    fn the_librarys_own_function_is_not_a_host_function() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: all-NULL is a valid context for a function that reads one pointer of it.
        unsafe {
            let mut ctxt = core::mem::MaybeUninit::<XsltTransformContext>::zeroed();
            let ctxt = ctxt.as_mut_ptr();
            (*ctxt).sortfunc = crate::exports::xsltDefaultSortFunction as *const () as *mut c_void;
            assert!(host_function(ctxt).is_none());
            (*ctxt).sortfunc = crate::exports::xsltDoSortFunction as *const () as *mut c_void;
            assert!(host_function(ctxt).is_some());
        }
    }
}
