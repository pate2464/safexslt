//! The host's copies of documents that only the engine has: the trees of variables, and documents it loaded itself.
//!
//! In C these are libxml2 documents too, so a callback that gets the same node twice gets the same pointer, and may keep
//! it as long as the variable lives. A copy therefore lives as long as the engine's tree. The number of an ended tree is
//! used again for another one, so its copy has to go before anybody asks for that number.

use safexslt::tree::NumberMap as HashMap;
use std::cell::RefCell;

use safexslt::runtime::TransformContext;
use safexslt::tree::NodeId;

use crate::copyout::{CopiedOut, copy_out};
use crate::libxml2::{XML_NAMESPACE_DECL, XmlChar, XmlDoc, XmlNode, xmlFreeDoc, xmlStrdup};

struct Copy {
    id: u32,
    out: CopiedOut,
    /// The way back, filled when somebody asks for it.
    back: Option<HashMap<usize, u32>>,
}

/// The copies of one run.
#[derive(Default)]
struct Copies {
    list: Vec<Copy>,
    /// Copies of trees that ended while a callback was running, which may still look at them.
    ended: Vec<Copy>,
    /// How many callbacks may hold a node of them.
    callbacks: usize,
}

thread_local! {
    static COPIES: RefCell<Copies> = RefCell::default();
}

/// Set the copies aside whose trees have ended.
fn sort_out(ctx: &TransformContext<'_>) {
    let ids = ctx.ended_host_copies();
    if ids.is_empty() {
        return;
    }
    let old = COPIES.with(|slot| {
        let copies = &mut *slot.borrow_mut();
        let (ended, live) = std::mem::take(&mut copies.list)
            .into_iter()
            .partition(|copy| ids.contains(&copy.id));
        copies.list = live;
        if copies.callbacks == 0 {
            return ended;
        }
        copies.ended.extend(ended);
        Vec::new()
    });
    free(old);
}

/// While it lives, no copy is freed.
pub(crate) struct Using;

impl Using {
    pub(crate) fn start() -> Using {
        COPIES.with(|slot| slot.borrow_mut().callbacks += 1);
        Using
    }
}

impl Drop for Using {
    fn drop(&mut self) {
        let old = COPIES.with(|slot| {
            let mut copies = slot.borrow_mut();
            copies.callbacks -= 1;
            if copies.callbacks == 0 {
                std::mem::take(&mut copies.ended)
            } else {
                Vec::new()
            }
        });
        free(old);
    }
}

fn free(copies: Vec<Copy>) {
    for copy in copies {
        // SAFETY: the document is ours, and no callback has its nodes any more.
        unsafe { xmlFreeDoc(copy.out.doc()) };
    }
}

/// Free all copies: the run is over.
pub(crate) fn clear() {
    let (list, ended) = COPIES.with(|slot| {
        let copies = &mut *slot.borrow_mut();
        (
            std::mem::take(&mut copies.list),
            std::mem::take(&mut copies.ended),
        )
    });
    free(list);
    free(ended);
}

/// Ask the copy of the document `id`, which is made when there is none.
fn with_copy<T>(
    ctx: &TransformContext<'_>,
    id: u32,
    ask: impl FnOnce(&CopiedOut) -> T,
) -> Option<T> {
    sort_out(ctx);
    COPIES.with(|slot| {
        let list = &mut slot.borrow_mut().list;
        if let Some(at) = list.iter().rposition(|copy| copy.id == id) {
            return Some(ask(&list[at].out));
        }
        let fragment = ctx.fragment_document(id)?;
        // SAFETY: `copy_out` only reads the fragment. The document is new and gets the name that marks the tree of a
        // variable (XSLT_MARK_RES_TREE_FRAG, xsltInternals.h:46). A document from a file has a prolog.
        let out = unsafe {
            let out = copy_out(&fragment, None)?;
            if fragment.prolog.is_none() {
                let name = c" fake node libxslt".as_ptr().cast::<XmlChar>();
                (*out.doc()).name = xmlStrdup(name).cast();
            }
            out
        };
        list.push(Copy {
            id,
            out,
            back: None,
        });
        ctx.note_host_copy(id);
        list.last().map(|copy| ask(&copy.out))
    })
}

/// The host's node for a node of a fragment.
pub(crate) fn host_node(ctx: &TransformContext<'_>, id: NodeId) -> Option<*mut XmlNode> {
    with_copy(ctx, id.doc, |copy| copy.host_node(id)).flatten()
}

/// The host's document for a fragment.
pub(crate) fn host_doc(ctx: &TransformContext<'_>, id: u32) -> Option<*mut XmlDoc> {
    with_copy(ctx, id, CopiedOut::doc)
}

/// The engine's node for a node of one of the copies.
///
/// # Safety
///
/// `host` is a live node.
pub(crate) unsafe fn engine_node(ctx: &TransformContext<'_>, host: *mut XmlNode) -> Option<NodeId> {
    sort_out(ctx);
    // SAFETY: the contract above. Every kind of node has its type at the same place, and all but the namespaces, which
    // have a type of their own, have their document at the same place.
    let doc = unsafe { ((*host).type_ != XML_NAMESPACE_DECL).then(|| (*host).doc) };
    COPIES.with(|slot| {
        let list = &mut slot.borrow_mut().list;
        let asked = list.iter_mut().rev();
        let mut asked = asked.filter(|copy| doc.is_none_or(|doc| copy.out.doc() == doc));
        asked.find_map(|copy| {
            let hosts = copy.out.hosts();
            let back = copy.back.get_or_insert_with(|| {
                let nodes = hosts.iter().zip(0..).filter(|(host, _)| !host.is_null());
                nodes.map(|(host, index)| (*host as usize, index)).collect()
            });
            let index = back.get(&(host as usize))?;
            Some(NodeId::new(copy.id, *index))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count() -> usize {
        COPIES.with(|slot| slot.borrow().list.len())
    }

    #[test]
    fn a_copy_lives_as_long_as_its_tree() {
        let _guard = crate::apply::tests::lock();
        let source =
            br#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"/>"#;
        let style = safexslt::parse::parse(source).unwrap();
        let style = safexslt::compile::Stylesheet::compile(style).unwrap();
        let tree = || safexslt::parse::parse(b"<a><b/></a>").unwrap();
        let input = tree();
        let ctx = TransformContext::new(&style, &input).unwrap();
        let ids: Vec<u32> = (0..12)
            .map(|_| ctx.register_foreign_document(tree()))
            .collect();
        let first = NodeId::new(ids[0], input.children(input.root())[0].node);
        let node = host_node(&ctx, first).unwrap();
        for id in &ids {
            let _callback = Using::start();
            host_doc(&ctx, *id).unwrap();
        }
        assert_eq!(count(), 12);
        assert_eq!(host_node(&ctx, first), Some(node));
        // SAFETY: the copy lives.
        assert_eq!(unsafe { engine_node(&ctx, node) }, Some(first));
        {
            let _callback = Using::start();
            ctx.reclaim_fragment(ids[0]);
            // SAFETY: a callback is running, so the copy still lives.
            assert_eq!(unsafe { engine_node(&ctx, node) }, None);
            assert_eq!(count(), 11);
            assert_eq!(COPIES.with(|slot| slot.borrow().ended.len()), 1);
        }
        assert_eq!(COPIES.with(|slot| slot.borrow().ended.len()), 0);
        clear();
        assert_eq!(count(), 0);
    }
}
