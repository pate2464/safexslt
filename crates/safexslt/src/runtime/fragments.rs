//! How long result tree fragments live (variables.c:56-496, transform.c:2263-2302).
//!
//! The tree of a variable goes with the variable. What a function makes goes at the end of the instruction that called
//! it, unless a variable, a global or the result of a `func:function` takes it over. The numbers of ended fragments are
//! used again, so nothing may keep a node of one.

use std::cell::RefCell;
use std::collections::HashSet;

use super::*;

/// The fragments of the instructions that are running, the newest at the end (`ctxt->localRVT`).
#[derive(Default)]
pub(super) struct LocalFragments(RefCell<Vec<DocId>>);

impl LocalFragments {
    /// How many there are.
    pub(super) fn len(&self) -> usize {
        self.0.borrow().len()
    }

    /// The running instruction owns `id` now.
    pub(super) fn add(&self, id: DocId) {
        self.0.borrow_mut().push(id);
    }

    /// Give away all that came after the first `before`.
    pub(super) fn take(&self, before: usize) -> Vec<DocId> {
        let mut list = self.0.borrow_mut();
        if list.len() > before {
            list.split_off(before)
        } else {
            Vec::new()
        }
    }

    /// Never end those that came after the first `before` and have nodes in `value`.
    pub(super) fn forget(&self, before: usize, value: &Value) {
        let (Value::Nodes(nodes) | Value::Rtf(nodes)) = value else {
            return;
        };
        let added = self.take(before);
        if !added.is_empty() {
            let named: HashSet<DocId> = nodes.iter().map(|node| node.doc).collect();
            let others = added.into_iter().filter(|id| !named.contains(id));
            self.0.borrow_mut().extend(others);
        }
    }
}

/// Which fragments a host program has copies of.
#[derive(Default)]
pub(super) struct HostCopies {
    live: HashSet<DocId>,
    ended: Vec<DocId>,
}

impl TransformContext<'_> {
    /// An empty fragment (`xsltCreateRVT`, variables.c:65-102): an ended one, if there is one.
    pub(super) fn acquire_fragment_doc(&self) -> DocId {
        let ended = self.frag_free.borrow_mut().pop();
        if let Some(id) = ended.or_else(|| self.frag_spare.borrow_mut().pop()) {
            return id;
        }
        let id = self.next_doc_id.get();
        self.next_doc_id.set(id + 1);
        self.fragments.borrow_mut().push(Document::with_doc(id));
        id
    }

    /// An empty fragment that the running instruction owns (`xsltRegisterLocalRVT`, variables.c:162-199).
    pub(super) fn new_local_fragment(&self) -> DocId {
        let id = self.acquire_fragment_doc();
        self.local_fragments.add(id);
        id
    }

    /// Add a document as a fragment that the running instruction owns.
    pub fn register_local_document(&self, doc: Document) -> DocId {
        let id = self.register_foreign_document(doc);
        self.local_fragments.add(id);
        id
    }

    /// End the fragments that came after the first `before` (`xsltReleaseLocalRVTs`, transform.c:2268-2302). The caller
    /// gets those that belong to the result of a function that is still running.
    pub(super) fn release_local_fragments(&self, before: usize) {
        if self.local_fragments.len() <= before {
            return;
        }
        // The last one first: then their numbers are free again.
        for id in self.local_fragments.take(before).into_iter().rev() {
            self.reclaim_fragment(id);
        }
    }

    /// End a fragment (`xsltReleaseRVT`, variables.c:350-402). Its slot is emptied and kept for the next one, up to
    /// [`MAX_RVT_CACHE`] of them. Behind that number its memory is given back too.
    pub fn reclaim_fragment(&self, doc_id: DocId) {
        if doc_id == PRIMARY_DOC {
            return;
        }
        // variables.c:580-584: the caller of the running function gets it.
        if self.func_result_frags.borrow().contains(&doc_id) {
            self.local_fragments.add(doc_id);
            return;
        }
        let mut frags = self.fragments.borrow_mut();
        let Some(frag) = frags.get_mut((doc_id - 1) as usize) else {
            panic!("there is no fragment {doc_id}");
        };
        let cached = self.frag_free.borrow().len() < MAX_RVT_CACHE;
        if cached {
            frag.reset();
            self.frag_free.borrow_mut().push(doc_id);
        } else {
            *frag = Document::with_doc(doc_id);
            self.frag_spare.borrow_mut().push(doc_id);
        }
        // The next fragment with this number has other nodes: variables.c:357-362 frees the keys too.
        self.key_tables.borrow_mut().remove(&doc_id);
        self.nb_keys_computed.borrow_mut().remove(&doc_id);
        let ids = self.node_ids.borrow_mut().remove(&doc_id);
        // libxslt forgets to clear the id of the document node itself: the next tree has the same one.
        let root_id = ids.and_then(|ids| ids.get(&0).copied());
        if let Some(id) = root_id.filter(|_| cached && !crate::is_fixed()) {
            let ids = std::collections::HashMap::from([(0, id)]);
            self.node_ids.borrow_mut().insert(doc_id, ids);
        }
        self.pattern_nodes
            .borrow_mut()
            .retain(|_, (doc, _)| *doc != doc_id);
        let mut copies = self.host_copies.borrow_mut();
        if copies.live.remove(&doc_id) {
            copies.ended.push(doc_id);
        }
    }

    /// End the fragments of these variables or parameters (`xsltFreeStackElemList`, variables.c:600-615).
    pub(super) fn reclaim_stack_fragments(&self, elems: &[StackElem]) {
        for &id in elems.iter().flat_map(|elem| elem.fragments.iter().rev()) {
            self.reclaim_fragment(id);
        }
    }

    /// Drop all variables but the first `keep`.
    pub(super) fn drop_variables(&self, keep: usize) {
        let mut dropped = self.local_stack.borrow_mut().split_off(keep);
        // The newest first, as everywhere: in this order their numbers come back.
        dropped.reverse();
        self.reclaim_stack_fragments(&dropped);
    }

    /// A host program has a copy of this fragment, and wants to know when it ends.
    pub fn note_host_copy(&self, id: DocId) {
        self.host_copies.borrow_mut().live.insert(id);
    }

    /// The fragments of [`Self::note_host_copy`] that ended since the last call.
    pub fn ended_host_copies(&self) -> Vec<DocId> {
        std::mem::take(&mut self.host_copies.borrow_mut().ended)
    }
}
