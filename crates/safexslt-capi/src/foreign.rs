//! Host nodes outside the input document that a run has to process.
//!
//! In C a callback may hand ANY live node to `xsltProcessOneNode`: usually a child of
//! its own extension element, which belongs to the stylesheet, or a node of a document
//! the host made itself. Our engine only walks trees it owns, so the node's document
//! joins the run as a further tree here, and this module keeps the way back: a callback
//! that runs while such a node is processed must get the host's own node.

use safexslt::tree::NumberMap as HashMap;
use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex};

use safexslt::Error;
use safexslt::locks::LockAnyway;
use safexslt::runtime::TransformContext;
use safexslt::tree::NodeId;

use crate::later::Later;
use crate::libxml2::{XML_DOCUMENT_NODE, XmlDoc, XmlNode, XmlNodeSet};
use crate::libxslt::XsltStylesheet;
use crate::stylesheet::{stylesheet_arena_node, stylesheet_host_node};

/// The document number a compiled stylesheet's own nodes carry.
const PRIMARY_DOC: u32 = 0;

/// A host document's copy: the run's id for it and both directions of its nodes.
struct Copy {
    id: u32,
    host_doc: usize,
    hosts: Vec<usize>,
    back: HashMap<usize, NodeId>,
}

/// A loaded document and both directions of its nodes. The run finds its own id for it
/// through the document's origin, the host document's address.
struct LoadedDoc {
    host_doc: usize,
    hosts: Vec<*mut XmlNode>,
    back: HashMap<usize, NodeId>,
}

/// The input's document number and its nodes, attributes and declarations.
pub(crate) type InputHosts = (
    u32,
    Arc<Vec<usize>>,
    Later<NodeId, usize>,
    Later<NodeId, usize>,
);

thread_local! {
    /// The run's own copy of the stylesheet's tree, once a callback needed it.
    static STYLE: Cell<Option<(usize, u32)>> = const { Cell::new(None) };
    /// The copies whose nodes are being processed now, innermost last.
    static COPIES: RefCell<Vec<Copy>> = const { RefCell::new(Vec::new()) };
    /// The documents a loader of the host handed over during the run.
    static LOADED: RefCell<Vec<LoadedDoc>> = const { RefCell::new(Vec::new()) };
    /// The error that ended a callback's own processing, until the callback returns.
    static FAILURE: RefCell<Option<Error>> = const { RefCell::new(None) };
    /// The input's three forward tables: nodes, attributes, namespace declarations.
    static INPUT: RefCell<Option<InputHosts>> = const { RefCell::new(None) };
    /// Node-sets the host only borrowed, freed when the run ends.
    static SETS: RefCell<Vec<*mut XmlNodeSet>> = const { RefCell::new(Vec::new()) };
}

/// Remember the input's tables until the run ends.
pub(crate) fn park_input(hosts: InputHosts) {
    INPUT.with(|slot| *slot.borrow_mut() = Some(hosts));
}

/// The host's node for a node of a value: the input's or a loaded document's own one, or
/// one of a copy of the fragment that lives until the callback ends.
pub(crate) fn value_node(ctx: &TransformContext<'_>, id: NodeId) -> Option<*mut XmlNode> {
    let input = INPUT.with(|slot| {
        let slot = slot.borrow();
        let (doc, hosts, attrs, nss) = slot.as_ref().filter(|(doc, ..)| *doc == id.doc)?;
        Some(crate::hostfn::host_input_node(hosts, attrs, nss, *doc, id))
    });
    if let Some(host) = input {
        return Some(host).filter(|p| !p.is_null());
    }
    if let Some(own) = host_node(id) {
        return Some(own);
    }
    crate::frags::host_node(ctx, id)
}

/// Free a node-set when the run ends.
pub(crate) fn keep_set(set: *mut XmlNodeSet) {
    SETS.with(|slot| slot.borrow_mut().push(set));
}

/// The sets of `xsltGetKey` outside a run: the context, the key, and the set, which lives as long as the context.
static KEY_SETS: Mutex<Vec<(usize, String, usize)>> = Mutex::new(Vec::new());

/// The set that an earlier call outside a run got for `key`.
pub(crate) fn known_key_set(ctxt: usize, key: &str) -> Option<*mut XmlNodeSet> {
    let sets = KEY_SETS.lock_anyway();
    let found = sets.iter().find(|(of, name, _)| *of == ctxt && name == key);
    found.map(|(_, _, set)| *set as *mut XmlNodeSet)
}

/// Free a node-set when the context goes.
pub(crate) fn keep_key_set(ctxt: usize, key: String, set: *mut XmlNodeSet) {
    KEY_SETS.lock_anyway().push((ctxt, key, set as usize));
}

/// Free the sets of a context that is freed.
pub(crate) fn drop_key_sets(ctxt: usize) {
    // Out of the list first: libxml2 may call the host while it frees.
    let gone: Vec<_> = {
        let mut sets = KEY_SETS.lock_anyway();
        let (gone, rest) = sets.drain(..).partition(|(of, ..)| *of == ctxt);
        *sets = rest;
        gone
    };
    for (_, _, set) in gone {
        // SAFETY: the set is ours; it does not own its nodes.
        unsafe { crate::libxml2::xmlXPathFreeNodeSet(set as *mut XmlNodeSet) };
    }
}

/// Keep the error of a processing step a callback started. The C function answers
/// nothing, so the run learns of it only after the callback returned.
pub(crate) fn note_failure(err: Error) {
    // The first error is the one that ended the run.
    FAILURE.with(|slot| {
        slot.borrow_mut().get_or_insert(err);
    });
}

/// The kept error, if any; the slot is empty afterwards.
pub(crate) fn take_failure() -> Option<Error> {
    FAILURE.with(|slot| slot.borrow_mut().take())
}

/// Remember a document of the host's loader until the run ends.
pub(crate) fn add_loaded(
    host_doc: *mut XmlDoc,
    hosts: Vec<*mut XmlNode>,
    back: HashMap<usize, NodeId>,
) {
    let host_doc = host_doc as usize;
    LOADED.with(|slot| {
        slot.borrow_mut().push(LoadedDoc {
            host_doc,
            hosts,
            back,
        });
    });
}

/// The host document behind the run's document `doc`: the one the host's loader answered, or
/// a libxml2 twin of a file the engine read itself, made when a callback first needs it.
/// Either way every callback of the run gets the same nodes.
fn loaded_origin(doc: u32) -> Option<usize> {
    // SAFETY: the context parked on this thread is the running one.
    let ctx = unsafe { crate::live::live_context() }?;
    let origin = ctx.document_origin(doc);
    if origin != 0 {
        return Some(origin);
    }
    if !ctx.is_loaded_document(doc) {
        return None;
    }
    // SAFETY: the run's own mirror context, whose list owns the twin from here on.
    unsafe {
        let ctxt = crate::live::mirror_ctxt()?;
        let (host, hosts) = crate::loader::host_twin(&ctx.fragment_document(doc)?, (*ctxt).dict)?;
        if crate::documents::new_document(ctxt, host).is_null() {
            crate::libxml2::xmlFreeDoc(host);
            return None;
        }
        let nodes = hosts.iter().enumerate().filter(|(_, p)| !p.is_null());
        let back = nodes.map(|(i, p)| (*p as usize, NodeId::new(doc, i as u32)));
        let back = back.collect();
        ctx.set_document_origin(doc, host as usize);
        add_loaded(host, hosts, back);
        Some(host as usize)
    }
}

/// The host's nodes of a document of the run, if a callback needed the document already.
pub(crate) fn known_nodes(ctx: &TransformContext<'_>, doc: u32) -> Option<Vec<usize>> {
    let origin = ctx.document_origin(doc);
    LOADED.with(|slot| {
        let loaded = slot.borrow();
        let doc = loaded.iter().find(|doc| doc.host_doc == origin)?;
        Some(doc.hosts.iter().map(|&node| node as usize).collect())
    })
}

/// Forget everything about the run that just ended on this thread.
pub(crate) fn clear() {
    STYLE.with(|slot| slot.set(None));
    COPIES.with(|slot| slot.borrow_mut().clear());
    LOADED.with(|slot| slot.borrow_mut().clear());
    FAILURE.with(|slot| slot.borrow_mut().take());
    INPUT.with(|slot| slot.borrow_mut().take());
    crate::frags::clear();
    for set in SETS.with(|slot| std::mem::take(&mut *slot.borrow_mut())) {
        // SAFETY: the set is ours; it does not own its nodes.
        unsafe { crate::libxml2::xmlXPathFreeNodeSet(set) };
    }
}

/// Run `body` with the engine's node for a host node: one of the input, of the
/// stylesheet, or of any other live document. Nothing runs for a node that has no
/// counterpart, such as an attribute.
///
/// # Safety
///
/// `style` is the run's stylesheet, `host` a live node, and `ctx` the run's own context.
pub(crate) unsafe fn with_engine_node(
    ctx: &TransformContext<'_>,
    style: *mut XsltStylesheet,
    host: *mut XmlNode,
    body: impl FnOnce(NodeId),
) {
    if let Some(id) = engine_node(ctx, style, host) {
        body(id);
        return;
    }
    // SAFETY: the contract above; `copy_in` only reads the document.
    let copied = unsafe {
        let host_doc = (*host).doc;
        crate::copyin::copy_in(host_doc).map(|copied| (host_doc, copied.into_parts()))
    };
    let Some((host_doc, (doc, hosts, back))) = copied else {
        return;
    };
    let Some(local) = back.get(&(host as usize)).copied() else {
        return;
    };
    let id = ctx.register_local_document(doc);
    let hosts = hosts.into_iter().map(|p| p as usize).collect();
    // Only for this call: the host may change or free its document afterwards.
    COPIES.with(|slot| {
        slot.borrow_mut().push(Copy {
            id,
            host_doc: host_doc as usize,
            hosts,
            back,
        });
    });
    body(NodeId::new(id, local.node));
    COPIES.with(|slot| {
        slot.borrow_mut().pop();
    });
}

/// The engine's node for a host node of a tree the run already has.
pub(crate) fn engine_node(
    ctx: &TransformContext<'_>,
    style: *mut XsltStylesheet,
    host: *mut XmlNode,
) -> Option<NodeId> {
    if let Some(id) = crate::live::arena_node(host) {
        return Some(id);
    }
    if let Some(local) = stylesheet_arena_node(style, host) {
        // The compiled tree and not the host's: whitespace the compiler removed is gone
        // from the tree in C too.
        let id = STYLE.with(|slot| match slot.get() {
            Some((of, id)) if of == style as usize => id,
            _ => {
                let id = ctx.register_foreign_document((*ctx.style.doc).clone());
                slot.set(Some((style as usize, id)));
                id
            }
        });
        return Some(NodeId::new(id, local.node));
    }
    let copied = COPIES.with(|slot| {
        slot.borrow().iter().rev().find_map(|copy| {
            let local = copy.back.get(&(host as usize))?;
            Some(NodeId::new(copy.id, local.node))
        })
    });
    // SAFETY: all callers pass a live node.
    let copied = copied.or_else(|| unsafe { crate::frags::engine_node(ctx, host) });
    copied.or_else(|| {
        let (origin, local) = LOADED.with(|slot| {
            slot.borrow().iter().find_map(|loaded| {
                let local = loaded.back.get(&(host as usize))?;
                Some((loaded.host_doc, local.node))
            })
        })?;
        Some(NodeId::new(ctx.document_by_origin(origin)?, local))
    })
}

/// The host's own node for an engine node of one of these trees.
pub(crate) fn host_node(id: NodeId) -> Option<*mut XmlNode> {
    if let Some((style, doc)) = STYLE.with(Cell::get)
        && doc == id.doc
    {
        let local = NodeId::new(PRIMARY_DOC, id.node);
        return stylesheet_host_node(style as *mut XsltStylesheet, local).filter(|p| !p.is_null());
    }
    let copied = COPIES.with(|slot| {
        let copies = slot.borrow();
        let copy = copies.iter().rev().find(|copy| copy.id == id.doc)?;
        Some(copy.hosts.get(id.node as usize).copied().unwrap_or(0) as *mut XmlNode)
    });
    let host = copied.or_else(|| {
        let origin = loaded_origin(id.doc)?;
        LOADED.with(|slot| {
            let loaded = slot.borrow();
            let doc = loaded.iter().find(|doc| doc.host_doc == origin)?;
            doc.hosts.get(id.node as usize).copied()
        })
    });
    host.filter(|p| !p.is_null())
}

/// The host's document for an engine document of one of these trees.
pub(crate) fn host_doc(doc: u32) -> Option<*mut XmlDoc> {
    if STYLE.with(Cell::get).is_some_and(|(_, id)| id == doc) {
        // The root of a copied tree is the document itself.
        let root = host_node(NodeId::new(doc, 0))?;
        // SAFETY: the stylesheet's document lives as long as the stylesheet.
        return unsafe { (*root).type_ == XML_DOCUMENT_NODE }.then_some(root.cast::<XmlDoc>());
    }
    let copied = COPIES.with(|slot| {
        let copies = slot.borrow();
        let copy = copies.iter().rev().find(|copy| copy.id == doc)?;
        Some(copy.host_doc)
    });
    Some(copied.or_else(|| loaded_origin(doc))? as *mut XmlDoc)
}
