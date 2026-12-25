//! The RESULT-TREE seam's capi mirror: the libxml2 side of
//! [`safexslt::mirror::ResultMirror`] — a TWIN result document kept in sync
//! with the arena result DURING the run.
//!
//! WHY IT EXISTS (not relitigated): the arena result stays the live
//! tree the engine writes; every mutation is MIRRORED outward through the
//! hook surface, so the host's `ctxt->insert` can be a real libxml2 node
//! while the engine keeps writing the arena tree. This file only REPLAYS the
//! event stream into libxml2 — the reverse road (twin → arena, the
//! on-demand pull-back that PRESERVES existing arena ids) and the
//! `ctxt->insert` exposure land, and the save-time
//! reconciliation.
//!
//! Only the host's own code looks at the twin, so in a run it sleeps ([`Seam::sleep`]): it stays empty, and hears of
//! no change, until the first callback that can see it ([`crate::live::writing_seam`]).
//!
//! THE TABLES. `hosts[i]` is the twin libxml2 node of arena node `i` (index 0
//! stands for the `xmlDoc` itself — its first fields are `_xmlNode`'s,
//! tree.h:553, the same convention [`crate::copyout::CopiedOut`] uses);
//! `attrs[i]` the twin `_xmlAttr` of arena attribute node `i` (a SEPARATE
//! table: `_xmlAttr` diverges from `_xmlNode` at offset 80 — `atype` vs
//! `content` — so one pointer table cannot carry both, the lesson);
//! `nsmap` the declaration nodes' `_xmlNs`es. The forward road is what the
//! hooks need (a later event resolves its twin pointers through them).
//!
//! THE REVERSE ROAD. `reverse` maps a twin libxml2 node back to
//! the arena NodeId it is the twin of, fed by the SAME `register` calls that
//! fill `hosts` — every forward pair recorded both ways. The host hands a twin
//! pointer back (a `ctxt->insert`), and [`Seam::arena_node`] resolves it to the
//! arena node the engine owns; the pull-back and the insert
//! exposure both start from that lookup. The doc/root (index 0) is
//! NOT in the table — `node_created` returns early for `Root`, and every
//! ext-element insert is an engine-created element.
//!
//! THE PULL-BACK. [`Seam::pull_back`] maps a twin node the
//! seam did NOT build — a HOST-created node, the `xmlNewChild(old =
//! c->insert, ...)` `ext_element.c:5` writes — to an arena node. The arena
//! mutators fire the mirror, which would build a SECOND twin for a node that
//! already has one, so the observer is DETACHED for the duration of the build
//! ([`safexslt::tree::Document::take_mirror`] / `put_mirror`) and every
//! pulled-back node is registered against the twin it ALREADY is. The arena only
//! ever APPENDS, so the suspended walk's ids stay valid. An ALREADY-mapped twin
//! returns its existing id and mints nothing (the fast path -d takes). A node the
//! seam knows NO PARENT of — detached, or of a foreign document the host owns —
//! rides [`Seam::pull_back_standalone`]: a DETACHED arena node the end-of-run
//! flush re-parents once the host moves it into the twin tree.
//!
//! THE ORPHAN ROAD. [`ResultMirror::node_detached`] (the `func:function`
//! "fake" node: created under the root, then unlinked — runtime.rs:7119-
//! 7125) UNLINKS the twin but does NOT free it: libxslt frees the fake node
//! only AFTER the body ran (functions.c:487), and the body's writes land
//! under it (bug-215's `<xsl:element>` body), so `hosts[fake]` must stay
//! valid across the detach. [`Seam::free`] releases the orphans (each with
//! its subtree) and then the doc — every byte came from libxml2's own
//! allocator, so the live-block counter (t.h:28-32) stays level with the
//! real library.
//!
//! The libxml2 facts below were read out of the ORACLE's own 2.11.9 sources
//! (`third_party/release-src/libxml2-2.11.9`, NOT `third_party/libxml2` —
//! which differs):
//!
//! * **xmlSetNs is `node->ns = ns` for an ELEMENT or ATTRIBUTE** (tree.c:806-
//!   817 — the type check includes XML_ATTRIBUTE_NODE). An attribute twin is
//!   cast to a node pointer: `_xmlAttr` and `_xmlNode` share offsets 0-72
//!   (type at 8, ns at 72 — tree.h:436-449 vs :491-510) and diverge only at
//!   80 (atype vs content), which xmlSetNs never touches.
//! * **xmlSetNsProp's duplicate-update path** (tree.c:7018-7046): free the
//!   old children, NULL children/last, write the binding, THEN
//!   `children = xmlNewDocText(doc, value)` + the parent/last link loop. The
//!   ID roads (`prop->atype == XML_ATTRIBUTE_ID`, tree.c:7022-7025 /
//!   7044-7045) are NOT mirrored: a twin attribute is created unvalidated
//!   (atype stays 0, never ID), and 2.11.9's `_xmlAttr` has no `id` field to
//!   read (2.16 added one — VERSION SPLIT).
//! * **xmlNodeAddContent is VOID and appends to a TEXT/CDATA node's content**
//!   (tree.c:5986-6000 → :5943-5959, xmlStrncatNew/xmlStrncat) WITHOUT
//!   touching `name` — the noenc marker survives the merge.
//! * **xmlAddChild MERGES adjacent same-name TEXT nodes** (tree.c:3448-3462:
//!   the created twin is freed and the SURVIVOR returned), so the registered
//!   twin is xmlAddChild's RETURN value, not the created pointer. The
//!   engine's merge branch fires `text_appended` instead, so coalescing never
//!   meets a live twin here — registering the return is the faithful road
//!   either way.
//! * **xmlFreeDoc releases `doc->oldNs`** (tree.c:1248, xmlFreeNsList), so
//!   the [`crate::copyout::ensure_old_ns`] block is balanced by the doc free
//!   — the same road copy-OUT already proves.
//! * **xmlUnlinkNode on an element only DETACHES it** (tree.c:3910+ →
//!   xmlUnlinkNodeInternal): the fake twin keeps its (future) children.
//!
//! The hidden predefined `xml` node: the engine binds `xml:`-prefixed
//! attributes straight to it (runtime.rs:9769-9773 — `xml_namespace()`), and
//! it is in NO element's `ns_defs` (tree.rs:922-924), so it never arrives at
//! `namespace_created`; a binding to it resolves to `doc->oldNs`, created on
//! the spot the way `xmlTreeEnsureXMLDecl` does (tree.c:6092-6114). The
//! output document is ALWAYS a fresh [`safexslt::tree::Document::new`]
//! (runtime.rs:5602), so its hidden node is index 1 of the primary doc —
//! [`Seam::new`] takes it as a parameter rather than hard-coding it.

use safexslt::locks::LockAnyway;
use safexslt::tree::NumberMap as HashMap;
use std::sync::{Arc, Mutex};

use core::ffi::{CStr, c_int};

use safexslt::mirror::ResultMirror;
use safexslt::tree::{Document, Node, NodeId, NodeKind};

use crate::copyout::{ensure_old_ns, nul, opt_nul, px};
use crate::libxml2::{
    XML_CDATA_SECTION_NODE, XML_COMMENT_NODE, XML_ELEMENT_NODE, XML_ENTITY_REF_NODE, XML_PI_NODE,
    XML_TEXT_NODE, XmlAttr, XmlChar, XmlDoc, XmlNode, XmlNs, xmlAddChild, xmlFreeDoc, xmlFreeNode,
    xmlNewCDataBlock, xmlNewDoc, xmlNewDocComment, xmlNewDocNode, xmlNewDocPI, xmlNewDocText,
    xmlNewNs, xmlNewNsProp, xmlNewReference, xmlNodeAddContent, xmlSetNs, xmlStringTextNoenc,
    xmlUnlinkNode,
};

/// A CStr-free read of a twin `xmlChar *` as a Rust string — the copy-IN road
/// (copyin.rs:64), reused by the pull-back's subtree walk.
///
/// SAFETY: `p` points at a NUL-terminated string the twin doc owns.
unsafe fn cstr(p: *const XmlChar) -> Option<String> {
    if p.is_null() {
        return None;
    }
    // SAFETY: see the function's own contract above.
    unsafe {
        Some(
            CStr::from_ptr(p.cast::<core::ffi::c_char>())
                .to_string_lossy()
                .into_owned(),
        )
    }
}

/// The twin mirror: a libxml2 result document kept in sync with the arena
/// result during the run. One per run, shared as
/// `Arc<Mutex<Seam>>` — the output [`safexslt::tree::Document`] holds one
/// clone (the hook end, fired on the deep-stack worker) and the capi attacher
/// keeps the other (the free + insert end).
pub struct Seam {
    doc: *mut XmlDoc,
    /// `hosts[i]` is the twin libxml2 node of arena node `i`; index 0 stands
    /// for the `xmlDoc` itself (its first fields are `_xmlNode`'s, tree.h:553).
    hosts: Vec<*mut XmlNode>,
    /// The REVERSE table: twin libxml2 node → the arena NodeId it
    /// is the twin of. Fed by the SAME [`Seam::register`] calls that fill
    /// `hosts`, so every forward pair is recorded BOTH ways. The host hands a
    /// twin pointer back (a `ctxt->insert`); this resolves it to the arena node
    /// the engine owns — the lookup the pull-back and the insert
    /// exposure both need. The doc/root (index 0) is NOT here:
    /// `node_created` returns early for `Root`, and every ext-element insert is
    /// an engine-created element.
    reverse: HashMap<*mut XmlNode, NodeId>,
    /// `attrs[i]` is the twin `_xmlAttr` of arena attribute node `i` — a
    /// SEPARATE table from `hosts` (the offset-80 divergence).
    attrs: Vec<*mut XmlAttr>,
    /// arena namespace-declaration node → the twin `_xmlNs` that declares it.
    nsmap: HashMap<NodeId, *mut XmlNs>,
    /// The arena output document's hidden predefined `xml` namespace node:
    /// bindings to it resolve to `doc->oldNs`, never to a declaration (it is
    /// in no element's `ns_defs`, tree.rs:922-924).
    xml_ns: NodeId,
    /// `doc->oldNs` — the twin's home of the `xml` prefix (NULL until
    /// something asks for it; [`crate::copyout::ensure_old_ns`] creates it).
    old_ns: *mut XmlNs,
    /// Detached twins (the `func:function` "fake" nodes): UNLINKED, NOT
    /// freed — the body's writes land under them after the detach, so the
    /// table entries stay valid; [`Seam::free`] releases them.
    orphans: Vec<*mut XmlNode>,
    /// Nobody has looked at the twin yet, so it is empty: [`Seam::wake`] fills it.
    asleep: bool,
}

// SAFETY: the seam is shared as `Arc<Mutex<Seam>>`: every hook runs
// under the mutex on the deep-stack worker thread during the run, and
// `free()` runs on the caller's thread after the worker is joined — the raw
// pointers never cross threads unguarded.
unsafe impl Send for Seam {}

/// The attach road: a delegating handle the engine holds, over the CONCRETE
/// seam the attacher keeps.
///
/// WHY IT EXISTS. [`MirrorHandle`] is `Arc<Mutex<dyn ResultMirror + Send>>`,
/// and Rust cannot coerce `Arc<Mutex<Seam>>` into it — unsizing only reaches a
/// trait object at the point the concrete type is CONSTRUCTED into the slot,
/// not through an already-built `Arc` (nested `Mutex<Seam>` → `Mutex<dyn ..>`
/// is not an `Unsize`). So the attacher (the apply road, and the tests
/// below) keeps `Arc<Mutex<Seam>>` — the end that reads the twin tables and
/// calls [`Seam::free`] — and hands the engine a handle built by constructing
/// THIS wrapper into the slot, where the `SeamHook` → `dyn ResultMirror + Send`
/// unsizing is legal. Every hook delegates to the shared concrete seam, so the
/// engine's writes and the attacher's reads land on ONE [`Seam`].
pub struct SeamHook(Arc<Mutex<Seam>>);

impl SeamHook {
    /// Build the handle over the concrete seam: the attacher keeps
    /// the `Arc<Mutex<Seam>>` — the free end — and hands the engine this
    /// wrapper, CONSTRUCTED into the slot, where the `SeamHook` →
    /// `dyn ResultMirror + Send` unsizing is legal ([`crate::apply`]'s wiring
    /// rides it; the seam tests build it the same way).
    pub(crate) fn new(arc: Arc<Mutex<Seam>>) -> Self {
        Self(arc)
    }

    /// Pass a change on, unless nobody has looked at the twin yet.
    fn tell(&self, change: impl FnOnce(&mut Seam)) {
        let mut seam = self.0.lock_anyway();
        if !seam.asleep {
            change(&mut seam);
        }
    }
}

/// The output document's hidden predefined `xml` namespace node:
/// `Document::new()` tags its nodes with PRIMARY_DOC (0) and the hidden node
/// is index 1 (tree.rs:338-356); the run's output document is ALWAYS a fresh
/// `Document::new()` (runtime.rs:5638). A CITED invariant, not hard-coding —
/// [`crate::apply`]'s run seam ([`crate::apply::run_seam`]) and this module's
/// tests both ride it, so the value is pinned in ONE place.
pub(crate) fn hidden_xml_ns() -> NodeId {
    NodeId::new(0, 1)
}

impl ResultMirror for SeamHook {
    fn node_created(&mut self, parent: NodeId, id: NodeId, node: &Node) {
        self.tell(|seam| seam.node_created(parent, id, node));
    }
    fn text_appended(&mut self, id: NodeId, text: &str) {
        self.tell(|seam| seam.text_appended(id, text));
    }
    fn attribute_created(&mut self, elem: NodeId, attr: NodeId, node: &Node) {
        self.tell(|seam| seam.attribute_created(elem, attr, node));
    }
    fn attribute_updated(&mut self, attr: NodeId, value: Option<&str>, ns: Option<NodeId>) {
        self.tell(|seam| seam.attribute_updated(attr, value, ns));
    }
    fn namespace_created(&mut self, elem: NodeId, ns: NodeId, node: &Node) {
        self.tell(|seam| seam.namespace_created(elem, ns, node));
    }
    fn namespace_bound(&mut self, node: NodeId, ns: Option<NodeId>) {
        self.tell(|seam| seam.namespace_bound(node, ns));
    }
    fn node_detached(&mut self, node: NodeId) {
        self.tell(|seam| seam.node_detached(node));
    }
    fn document_finished(&mut self, doc: &mut Document) {
        crate::live::leave_document(&self.0);
        let mut seam = self.0.lock_anyway();
        // SAFETY: the engine fires this once, for the document this seam was built over;
        // no callback is running in it any more, and nobody uses the seam afterwards.
        unsafe {
            seam.flush(doc);
            seam.free();
        }
    }
}

impl Seam {
    /// The twin mirror over a fresh libxml2 result document.
    ///
    /// `xml_ns` is the arena output document's hidden predefined `xml`
    /// namespace node ([`safexslt::tree::Document::xml_namespace`]).
    /// `version` is the `xmlNewDoc` version libxslt passes for the result
    /// (transform.c:5986 `xmlNewDoc(style->version)`); `None` takes the "1.0"
    /// default — the same road [`crate::copyout::copy_out`] takes.
    ///
    /// # Safety
    ///
    /// `xml_ns` must be a node of the arena result document the mirror is
    /// attached to. The caller owns the returned seam and releases it with
    /// [`Seam::free`].
    pub unsafe fn new(xml_ns: NodeId, version: Option<&str>) -> Option<Seam> {
        // SAFETY: the version is NUL-terminated for the whole call, and
        // libxml2 strdups it inside xmlNewDoc.
        unsafe {
            let version = nul(version.unwrap_or("1.0"));
            let doc = xmlNewDoc(version.as_ptr().cast::<XmlChar>());
            if doc.is_null() {
                return None;
            }
            Some(Seam {
                doc,
                hosts: vec![doc.cast::<XmlNode>()],
                reverse: HashMap::default(),
                attrs: Vec::new(),
                nsmap: HashMap::default(),
                xml_ns,
                old_ns: (*doc).oldNs,
                orphans: Vec::new(),
                asleep: false,
            })
        }
    }

    /// A twin over a document that already has content.
    ///
    /// # Safety
    ///
    /// As [`Self::new`].
    pub(crate) unsafe fn over(doc: &Document) -> Option<Seam> {
        // SAFETY: the document's own hidden node.
        let mut seam = unsafe { Seam::new(doc.xml_namespace(), None) }?;
        seam.copy_all(doc);
        Some(seam)
    }

    /// Leave the twin empty until [`Self::wake`]. Most runs never call the host, and building a second tree takes
    /// a good part of a small run.
    pub(crate) fn sleep(&mut self) {
        self.asleep = true;
    }

    /// Whether the twin is still empty because nobody has looked at it.
    pub(crate) fn is_asleep(&self) -> bool {
        self.asleep
    }

    /// Fill the twin with what `doc`, the document it belongs to, has so far, and follow every change from now on.
    pub(crate) fn wake(&mut self, doc: &Document) {
        if std::mem::take(&mut self.asleep) {
            self.copy_all(doc);
        }
    }

    /// Build the twins of everything in `doc`.
    fn copy_all(&mut self, doc: &Document) {
        let root = doc.root();
        for &child in doc.children(root) {
            self.replay(doc, root, child);
        }
    }

    /// Make sure `id` has a twin. A function's body is written under a node that is in no
    /// tree, so building the twin from the root does not meet it.
    pub(crate) fn adopt(&mut self, doc: &Document, id: NodeId) {
        if self.host_node(id).is_some() {
            return;
        }
        let mut top = id;
        loop {
            match doc.parent(top) {
                Some(parent) if self.host_node(parent).is_some() => {
                    return self.replay(doc, parent, top);
                }
                Some(parent) => top = parent,
                None => break,
            }
        }
        self.replay(doc, doc.root(), top);
        self.node_detached(top);
    }

    /// Fire the events that build `id` and everything below it.
    fn replay(&mut self, doc: &Document, parent: NodeId, id: NodeId) {
        let node = doc.get(id);
        self.node_created(parent, id, node);
        for &decl in &node.ns_defs {
            self.namespace_created(id, decl, doc.get(decl));
        }
        if node.ns.is_some() {
            self.namespace_bound(id, node.ns);
        }
        for &attr in &node.attrs {
            let attribute = doc.get(attr);
            self.attribute_created(id, attr, attribute);
            if attribute.ns.is_some() {
                self.namespace_bound(attr, attribute.ns);
            }
        }
        for &child in &node.children {
            self.replay(doc, id, child);
        }
    }

    /// The twin libxml2 document — the host's result doc, `ctxt->insert`'s
    /// home later.
    pub fn doc(&self) -> *mut XmlDoc {
        self.doc
    }

    /// The twin libxml2 node an arena node became (the forward road; the
    /// host's `ctxt->insert` reads it ). `None` for an index the
    /// table does not cover.
    pub fn host_node(&self, id: NodeId) -> Option<*mut XmlNode> {
        self.hosts
            .get(id.node as usize)
            .copied()
            .filter(|p| !p.is_null())
    }

    /// The REVERSE road: the arena NodeId a twin libxml2 node is
    /// the twin of. The host hands a twin pointer back (a `ctxt->insert`); this
    /// resolves it to the arena node the engine owns. `None` for a twin the seam
    /// did NOT build (a HOST-created node — the pull-back, maps
    /// those) or for the doc/root (index 0, never registered).
    pub fn arena_node(&self, host: *mut XmlNode) -> Option<NodeId> {
        self.reverse.get(&host).copied()
    }

    /// The on-demand PULL-BACK: map a twin libxml2 node the
    /// seam did NOT build — a HOST-created node, the `xmlNewChild(old =
    /// c->insert, ...)` `ext_element.c:5` writes — to the arena node the engine
    /// owns, WITHOUT renumbering the suspended walk's ids.
    ///
    /// THE ROAD. The arena mutators fire the mirror, which would build a
    /// SECOND twin for a node that already has one, so the observer is DETACHED
    /// for the duration of the build ([`Document::take_mirror`] /
    /// [`Document::put_mirror`]) and every pulled-back node is then registered
    /// against the twin it ALREADY is — `hosts` points at the existing twin, so
    /// a later engine write lands under it and no second one appears. The arena
    /// only ever APPENDS (`Document::push` mints `nodes.len()`), so the ids the
    /// suspended walk holds stay valid across the pull-back.
    ///
    /// An ALREADY-mapped twin returns its existing id untouched: nothing is
    /// pulled back and no id is minted (the fast path -d's insert exposure takes).
    ///
    /// A node the seam knows NO PARENT of — a STANDALONE node: a detached node
    /// (`xmlNewDocNode` in the twin doc, the apply_templates `fake-parent`) or one
    /// of a FOREIGN document (the host's standalone element, the root of its own
    /// doc — the process_children output) — rides [`Self::pull_back_standalone`]:
    /// a DETACHED arena node registered against the twin it already is, so the
    /// engine writes under it and the mirror lands the body's twins under the host
    /// node while the arena node stays OUT of the result until the host moves it
    /// into the twin tree (the flush re-parents it).
    ///
    /// Returns `None` when `host` is NULL, or when the node's kind is outside the
    /// arena's node model (both roads mint nothing).
    ///
    /// # Safety
    ///
    /// `host` must be a live node of this seam's twin document (or one the host
    /// created inside it, or a node of a foreign document the caller owns), alive
    /// for the whole call, and `doc` must be the arena result document this seam is
    /// mirroring. The caller must not hold the twin doc's lock across the call from
    /// a hook road — the mirror is detached here, so no hook can fire and re-enter
    /// the mutex (a `Mutex` is not reentrant).
    pub unsafe fn pull_back(&mut self, doc: &mut Document, host: *mut XmlNode) -> Option<NodeId> {
        // SAFETY: see the contract above — `host` is a live twin node and `doc`
        // is the arena result document the seam mirrors.
        unsafe {
            if host.is_null() {
                return None;
            }
            // The fast path: the seam already built this twin.
            if let Some(id) = self.reverse.get(&host).copied()
                && !self.is_reused_address(doc, host, id)
            {
                return Some(id);
            }
            let parent_ptr = (*host).parent;
            let parent = if parent_ptr.is_null() {
                None
            } else {
                self.reverse.get(&parent_ptr).copied()
            };
            let Some(parent) = parent else {
                // The STANDALONE arm: the seam knows no parent of this node.
                return self.pull_back_standalone(doc, host);
            };
            // Inherited declarations FIRST: a binding on the pulled-back node may
            // point at an ANCESTOR's `_xmlNs` (the host inherits by handing the
            // parent's ns to `xmlNewChild`), and that declaration is not in the
            // subtree's own `nsDef`. Seed the map from the arena parent chain —
            // those declarations' twins are already in `nsmap`.
            let mut nsmap: HashMap<*mut XmlNs, NodeId> = HashMap::default();
            self.seed_inherited(doc, parent, &mut nsmap);
            // THE window: detached, so the builders below fire no hook and no
            // second twin is built.
            let mirror = doc.take_mirror();
            let id = self.pull_node(doc, host, parent, &mut nsmap);
            doc.put_mirror(mirror);
            id
        }
    }

    /// The STANDALONE arm of the pull-back: map a host node the seam knows NO
    /// PARENT of — a DETACHED node (`xmlNewDocNode` in the twin doc, the
    /// apply_templates `fake-parent`) or one of a FOREIGN document (the host's
    /// standalone element, the root of its own doc — the process_children output).
    ///
    /// THE ROAD. The arena node is minted under the ROOT by [`Self::pull_node`]
    /// (registered against the twin it already is, so the mirror's later writes land
    /// under the HOST node), then DETACHED from the root: the node stays OUT of the
    /// result until the host moves it into the twin tree, where the end-of-run
    /// reconciliation ([`Self::flush`]) re-parents it under its new twin parent. The
    /// mirror is detached for the whole build AND the detach, so no hook fires: no
    /// second twin is built, and the twin stays attached to the host's tree (it is
    /// the host's node, not the seam's — [`Seam::free`] never releases it).
    ///
    /// Returns `None` when the node's kind is outside the arena's node model
    /// ([`Self::pull_node`] mints nothing).
    ///
    /// # Safety
    ///
    /// `host` must be a live node (of the twin doc or of a foreign document the
    /// caller owns), alive for the whole call, and `doc` must be the arena result
    /// document this seam is mirroring. The caller must not hold the twin doc's lock
    /// across the call from a hook road — the mirror is detached here, so no hook can
    /// fire and re-enter the mutex (a `Mutex` is not reentrant).
    unsafe fn pull_back_standalone(
        &mut self,
        doc: &mut Document,
        host: *mut XmlNode,
    ) -> Option<NodeId> {
        // SAFETY: see the contract above — `host` is a live node and `doc` is the
        // arena result document the seam mirrors.
        unsafe {
            let mut nsmap: HashMap<*mut XmlNs, NodeId> = HashMap::default();
            self.seed_inherited(doc, doc.root(), &mut nsmap);
            // THE window: detached, so the builder below fires no hook and no second
            // twin is built.
            let mirror = doc.take_mirror();
            let id = self.pull_node(doc, host, doc.root(), &mut nsmap);
            // Detach the minted node from the root so it does NOT serialize as part
            // of the result. The mirror is still detached, so the detach fires no
            // hook and the twin stays attached to the host's tree.
            if let Some(id) = id {
                doc.unlink(id);
            }
            doc.put_mirror(mirror);
            id
        }
    }

    /// The pulled-back subtree `top`, in document order. A list of what is left instead of
    /// recursion: a deep tree must not use up the stack of the host's thread.
    ///
    /// SAFETY: as [`Self::pull_one`].
    unsafe fn pull_node(
        &mut self,
        doc: &mut Document,
        top: *mut XmlNode,
        parent: NodeId,
        nsmap: &mut HashMap<*mut XmlNs, NodeId>,
    ) -> Option<NodeId> {
        // SAFETY: the contract above, for `top` and every node below it.
        unsafe {
            let pulled = self.pull_one(doc, top, parent, nsmap)?;
            let mut left = Vec::new();
            let mut at = (top, pulled);
            loop {
                if (*at.0).type_ == XML_ELEMENT_NODE && !(*at.0).children.is_null() {
                    left.push(((*at.0).children, at.1));
                }
                // The next node that the arena can hold.
                loop {
                    let Some((cur, parent)) = left.pop() else {
                        return Some(pulled);
                    };
                    if !(*cur).next.is_null() {
                        left.push(((*cur).next, parent));
                    }
                    if let Some(id) = self.pull_one(doc, cur, parent, nsmap) {
                        at = (cur, id);
                        break;
                    }
                }
            }
        }
    }

    /// One node of the pulled-back subtree, plus (for an element) its
    /// declarations, binding and attributes.
    ///
    /// SAFETY: `cur` is a live twin node of this seam's doc, `parent` is its arena
    /// parent, and `nsmap` is the declaration map being filled. The arena mutators
    /// run with the mirror DETACHED (the caller's window), so nothing re-fires.
    unsafe fn pull_one(
        &mut self,
        doc: &mut Document,
        cur: *mut XmlNode,
        parent: NodeId,
        nsmap: &mut HashMap<*mut XmlNs, NodeId>,
    ) -> Option<NodeId> {
        // SAFETY: see the contract above.
        unsafe {
            let kind = match (*cur).type_ {
                XML_ELEMENT_NODE => NodeKind::Element,
                XML_TEXT_NODE | XML_CDATA_SECTION_NODE => NodeKind::Text,
                XML_COMMENT_NODE => NodeKind::Comment,
                XML_PI_NODE => NodeKind::Pi,
                XML_ENTITY_REF_NODE => NodeKind::EntityRef,
                // A DTD, a document or a fragment is not part of the arena's node
                // model (the copy-IN walk skips them the same way, copyin.rs:283).
                _ => return None,
            };
            let name = cstr((*cur).name).unwrap_or_default();
            let id = match kind {
                NodeKind::Element => doc.new_element(parent, &name),
                NodeKind::Text => {
                    let id =
                        doc.push_raw(parent, NodeKind::Text, "", cstr((*cur).content).as_deref());
                    if (*cur).type_ == XML_CDATA_SECTION_NODE {
                        doc.get_mut(id).cdata = true;
                    } else if (*cur).name == xmlStringTextNoenc.as_ptr() {
                        // The disable-output-escaping marker rides the POINTER
                        // (xmlsave.c:930's escape test) — the same read the
                        // copy-IN walk makes (copyin.rs:300-311).
                        doc.get_mut(id).noenc = true;
                    }
                    id
                }
                NodeKind::Comment => doc.push_comment_opt(parent, cstr((*cur).content).as_deref()),
                NodeKind::Pi => doc.push_pi(parent, &name, cstr((*cur).content).as_deref()),
                NodeKind::EntityRef => doc.push_entity_ref(parent, &name),
                NodeKind::Root | NodeKind::Attribute | NodeKind::Namespace => return None,
            };
            doc.get_mut(id).line = (*cur).line as u32;
            // THE point of the whole road: the arena node is registered against
            // the twin it ALREADY is, so `hosts` never builds a second one.
            self.register(id, cur);
            if kind == NodeKind::Element {
                self.pull_decls(doc, cur, id, nsmap);
                let ns = self.pull_bind((*cur).ns, nsmap);
                doc.set_namespace(id, ns);
                self.pull_attrs(doc, cur, id, nsmap);
            }
            Some(id)
        }
    }

    /// The pulled-back element's `nsDef` list, in order.
    ///
    /// SAFETY: `cur` is a live twin element; its `nsDef` chain is owned by the
    /// twin doc for the whole call.
    unsafe fn pull_decls(
        &mut self,
        doc: &mut Document,
        cur: *mut XmlNode,
        elem: NodeId,
        nsmap: &mut HashMap<*mut XmlNs, NodeId>,
    ) {
        // SAFETY: see the contract above.
        unsafe {
            let mut ns = (*cur).nsDef;
            while !ns.is_null() {
                let next = (*ns).next;
                if let Some(href) = cstr((*ns).href) {
                    let prefix = cstr((*ns).prefix).unwrap_or_default();
                    // `xmlns:xml` never becomes a declaration of its own — 2.11.9's
                    // xmlNewNs refuses it outright (tree.c:739-742) — so it maps to
                    // the hidden predefined node (the copy-IN road, copyin.rs:357).
                    let decl = if prefix == "xml" {
                        doc.xml_namespace()
                    } else {
                        doc.add_namespace(elem, &prefix, &href)
                    };
                    nsmap.insert(ns, decl);
                }
                // href == NULL is libxml2's UNRESOLVED-prefix placeholder
                // (SAX2.c:2386): nothing is copied (copyin.rs:372-374).
                ns = next;
            }
        }
    }

    /// The pulled-back element's `properties` list, in order. An attribute's
    /// VALUE is its text child (`attr->children->content`); a valueless attribute
    /// has no child.
    ///
    /// SAFETY: `cur` is a live twin element; its `properties` chain is owned by
    /// the twin doc for the whole call.
    unsafe fn pull_attrs(
        &mut self,
        doc: &mut Document,
        cur: *mut XmlNode,
        elem: NodeId,
        nsmap: &mut HashMap<*mut XmlNs, NodeId>,
    ) {
        // SAFETY: see the contract above.
        unsafe {
            let mut attr = (*cur).properties;
            while !attr.is_null() {
                let next = (*attr).next;
                let name = cstr((*attr).name).unwrap_or_default();
                let value = if (*attr).children.is_null() {
                    None
                } else {
                    cstr((*(*attr).children).content)
                };
                let ns = self.pull_bind((*attr).ns, nsmap);
                let id = doc.set_ns_attribute_opt(elem, &name, value.as_deref(), ns);
                // The attr twin rides the SEPARATE attrs table (the offset-80
                // divergence) and gets NO reverse entry (a
                // `ctxt->insert` is always a NODE).
                self.register_attr(id, attr);
                attr = next;
            }
        }
    }

    /// Resolve a twin namespace binding to its arena declaration node: NULL →
    /// `None`, `doc->oldNs` → the hidden predefined node, a declaration in the
    /// map → its arena node. The copy-IN road's `bind_ns` (copyin.rs:436-448),
    /// read against THIS seam's tables.
    fn pull_bind(&self, ns: *mut XmlNs, nsmap: &HashMap<*mut XmlNs, NodeId>) -> Option<NodeId> {
        if ns.is_null() {
            return None;
        }
        if ns == self.old_ns {
            return Some(self.xml_ns);
        }
        nsmap.get(&ns).copied()
    }

    /// Seed the declaration map from the ARENA parent chain (the inherited
    /// declarations a pulled-back node may bind to): every ancestor's namespace
    /// declaration whose twin is in [`Seam::nsmap`] maps twin `_xmlNs` → arena
    /// node. Shared by the on-demand pull-back ([`Seam::pull_back`]) and the
    /// end-of-run reconciliation ([`Seam::flush`]) — the same road, read against
    /// the same tables.
    fn seed_inherited(
        &self,
        doc: &Document,
        parent: NodeId,
        nsmap: &mut HashMap<*mut XmlNs, NodeId>,
    ) {
        let mut up = parent;
        loop {
            for &decl in doc.namespace_declarations(up) {
                if let Some(twin) = self.nsmap.get(&decl) {
                    nsmap.insert(*twin, decl);
                }
            }
            match doc.parent(up) {
                Some(p) => up = p,
                None => break,
            }
        }
    }

    /// The SAVE-TIME RECONCILIATION: the libxml2 result is the
    /// source of truth at the end of the run, so every twin node the arena does
    /// NOT know about is pulled back into it — the seam's flush point. An
    /// extension element (or a host callback) writes into `ctxt->insert` with
    /// libxml2 calls; those writes land in the TWIN, and without this they are
    /// invisible to the arena result the save road serialises. A node the seam
    /// already built (mapped) is left untouched and descended into, so a host
    /// write NESTED under an engine node is found too; the walk starts at the doc
    /// root, so a top-level host write resolves against the arena root (the
    /// reverse table never carries the doc — and the flush passes the root
    /// explicitly instead of looking it up).
    ///
    /// THE ROAD is the pull-back's: the observer is DETACHED for the duration
    /// ([`Document::take_mirror`] / `put_mirror`) so the builders fire no hook and
    /// no second twin appears, and every pulled-back node is registered against the
    /// twin it ALREADY is. The arena only ever APPENDS, so ids minted earlier stay
    /// valid. With no host writes (the CLI/every ordinary run) the twin is a pure
    /// mirror — every node is mapped — and the flush mints nothing.
    ///
    /// # Safety
    ///
    /// `doc` must be the arena result document this seam is mirroring, live for
    /// the whole call, and the twin doc live. The caller must not hold the twin
    /// doc's lock across the call from a hook road — the mirror is detached here,
    /// so no hook can fire and re-enter the mutex (a `Mutex` is not reentrant). Run
    /// it after the run's worker has joined and BEFORE [`Seam::free`].
    pub unsafe fn flush(&mut self, doc: &mut Document) {
        // SAFETY: see the contract above — `doc` is the mirrored arena result and
        // the twin is live; the detach/restore window is the pull-back's own road.
        unsafe {
            let mirror = doc.take_mirror();
            let root = doc.root();
            let mut nsmap: HashMap<*mut XmlNs, NodeId> = HashMap::default();
            // The doc's first fields are a `_xmlNode`'s (tree.h:553) — the same
            // cast [`Seam::new`] makes when it seeds `hosts[0]`.
            self.flush_walk(doc, self.doc.cast::<XmlNode>(), root, &mut nsmap);
            doc.put_mirror(mirror);
        }
    }

    /// The reconciliation walk: every child of the twin node `twin`
    /// is either MAPPED (descend into it — its arena id is `parent`'s twin) or
    /// UNMAPPED (a host write: seed the declarations from `parent`'s chain and
    /// pull the whole subtree back under `parent`). It keeps the open levels in a list
    /// instead of recursion: a deep tree must not use up the stack of the host's thread.
    ///
    /// SAFETY: `twin` is a live node of this seam's twin doc; `parent` is its arena
    /// counterpart (the doc root for the top level). The mirror is detached for the
    /// whole walk (the caller's window), so nothing re-fires.
    unsafe fn flush_walk(
        &mut self,
        doc: &mut Document,
        twin: *mut XmlNode,
        parent: NodeId,
        nsmap: &mut HashMap<*mut XmlNs, NodeId>,
    ) {
        // SAFETY: see the contract above.
        unsafe {
            // The arena children in TWIN order. The arena only ever APPENDS, so a
            // pulled-back host write lands AFTER the nodes the engine already put
            // there; collecting the order first and setting it once puts every node
            // where the twin has it (`Document::set_children`). An EMPTY
            // order means the host removed what was there; only a child that
            // never had a twin stays.
            let mut order: Vec<NodeId> = Vec::new();
            let mut parent = parent;
            let mut cur = (*twin).children;
            let mut open: Vec<(*mut XmlNode, NodeId, Vec<NodeId>)> = Vec::new();
            loop {
                if cur.is_null() {
                    self.settle_children(doc, parent, order);
                    let Some(outer) = open.pop() else {
                        return;
                    };
                    (cur, parent, order) = outer;
                    continue;
                }
                let next = (*cur).next;
                // A reverse hit is trusted ONLY while the twin still carries the
                // content the arena node holds: the host can FREE a registered
                // twin and libxml2's allocator can hand the SAME address to a
                // different node (the host's extension road — see
                // [`Self::twin_matches_arena`]), and then the hit would map the
                // stranger to the original's arena node.
                let mapped = self
                    .reverse
                    .get(&cur)
                    .copied()
                    .filter(|id| self.twin_matches_arena(doc, cur, *id));
                if let Some(id) = mapped {
                    // Mapped: the engine built it — descend to find any host write
                    // NESTED under it (an ext element's body lands under `insert`).
                    order.push(id);
                    open.push((next, parent, std::mem::take(&mut order)));
                    (cur, parent) = ((*cur).children, id);
                    continue;
                } else {
                    // UNMAPPED: a host write. Reset the declaration map to this
                    // node's own inherited chain (a previous pull's declarations
                    // must not leak into this subtree), then pull it back — the
                    // pull recurses into the host's subtree itself and APPENDS the
                    // new node under `parent`, registered against its own twin.
                    nsmap.clear();
                    self.seed_inherited(doc, parent, nsmap);
                    if let Some(id) = self.pull_node(doc, cur, parent, nsmap) {
                        order.push(id);
                    }
                    // A kind outside the arena's node model (a DTD, a fragment)
                    // pulls NOTHING: it is skipped, not reordered in.
                }
                cur = next;
            }
        }
    }

    /// Give `parent` the children its twin has.
    fn settle_children(&self, doc: &mut Document, parent: NodeId, order: Vec<NodeId>) {
        if !order.is_empty() {
            if order != doc.children(parent) {
                doc.set_children(parent, order);
            }
        } else if !doc.children(parent).is_empty() {
            self.drop_mirrored_children(doc, parent);
        }
    }

    /// Take the children of `parent` that have a twin out of the arena's list: the twin
    /// has no children any more.
    fn drop_mirrored_children(&self, doc: &mut Document, parent: NodeId) {
        let kids = doc.children(parent).to_vec();
        let kept = kids
            .into_iter()
            .filter(|&kid| self.host_node(kid).is_none())
            .collect();
        doc.set_children(parent, kept);
    }

    /// Bring the place the engine writes at, `insert`, up to date after host code ran.
    ///
    /// The host may have removed or added anything there, such as setting an element's
    /// text, which frees the text nodes it had. The full reconciliation waits for the end
    /// of the run ([`Self::flush`]), but the engine's next step depends on two things
    /// here: text joins a text node that is the LAST child, and an attribute replaces one
    /// of the same name. Both would write into a freed node.
    ///
    /// # Safety
    ///
    /// As [`Self::flush`], and `insert` is a node of `doc` whose twin is live.
    pub unsafe fn sync_insert(&mut self, doc: &mut Document, insert: NodeId) {
        let Some(twin) = self.host_node(insert) else {
            return;
        };
        // SAFETY: the contract above; everything read hangs off the live twin.
        unsafe {
            let is_element = doc.get(insert).kind == NodeKind::Element;
            let stale_attrs = is_element && !self.twin_matches_arena(doc, twin, insert);
            let last_twin = (*twin).last;
            let last = doc.children(insert).last().copied();
            let is_text = |id: NodeId| doc.get(id).kind == NodeKind::Text;
            let known =
                self.reverse.get(&last_twin).copied().filter(|&id| {
                    !last_twin.is_null() && self.twin_matches_arena(doc, last_twin, id)
                });
            let stale_last = if last_twin.is_null() {
                last.is_some()
            } else {
                // Only text is ever added to, so other nodes can wait for the end. Except
                // the first one: an element with content takes no more attributes.
                let text = matches!((*last_twin).type_, XML_TEXT_NODE | XML_CDATA_SECTION_NODE);
                (text || last.is_none_or(is_text)) && (known.is_none() || known != last)
            };
            if !stale_attrs && !stale_last {
                return;
            }
            let mirror = doc.take_mirror();
            let mut nsmap: HashMap<*mut XmlNs, NodeId> = HashMap::default();
            self.seed_inherited(doc, insert, &mut nsmap);
            if stale_attrs {
                doc.get_mut(insert).attrs.clear();
                self.pull_attrs(doc, twin, insert, &mut nsmap);
            }
            if stale_last {
                if last_twin.is_null() {
                    self.drop_mirrored_children(doc, insert);
                } else if let Some(id) = known {
                    let mut kids = doc.children(insert).to_vec();
                    kids.retain(|&kid| kid != id);
                    kids.push(id);
                    doc.set_children(insert, kids);
                } else {
                    self.pull_node(doc, last_twin, insert, &mut nsmap);
                }
            }
            doc.put_mirror(mirror);
        }
    }

    /// The STALE-POINTER guard of the reconciliation: whether the twin node at
    /// `cur` still carries the content the arena node `id` holds.
    ///
    /// WHY: the host can FREE a registered twin while the run goes on — the
    /// Python-binding host's extension road does exactly that. Its callback
    /// builds the output element in a temporary document, and once the callback
    /// returns, the element's garbage collection frees that document — and with
    /// it every twin parented under a node of it (the engine's mirror nodes ride
    /// the host's subtree). The host's `output_parent.append` then COPIES the
    /// subtree into the result document (readonlytree.pxi's `_copyNodeToDoc`,
    /// not a move), and
    /// libxml2's allocator hands the freed addresses to the copies. A reverse
    /// hit on one of those addresses would map the copy to the ORIGINAL's
    /// arena node — wrong identity, wrong content: the nested-extension case
    /// lands the copy of the outer element on the freed inner element's
    /// address, so the result carries the inner element's attributes under the
    /// outer element's name.
    ///
    /// The arena and its mirror agree node-for-node — every hook that changes
    /// one side changes the other in the same step — so a content MISMATCH
    /// proves the pointer no longer names the seam's twin, and the flush must
    /// pull the node fresh instead of descending into the stale id. What the
    /// guard does NOT compare: namespace bindings and declarations — a reused
    /// address carrying identical name/attributes/text under a different
    /// binding would still map (no road the extension contract builds reaches
    /// that shape).
    ///
    /// SAFETY: `cur` is a live node of the twin tree (the flush walks it) and
    /// `id` a live arena node of `doc`.
    unsafe fn twin_matches_arena(&self, doc: &Document, cur: *mut XmlNode, id: NodeId) -> bool {
        // SAFETY: see the contract above.
        unsafe {
            let n = doc.get(id);
            match n.kind {
                NodeKind::Element => {
                    if (*cur).type_ != XML_ELEMENT_NODE
                        || cstr((*cur).name).unwrap_or_default() != n.name
                    {
                        return false;
                    }
                    // Attributes in document order — name AND value (the same
                    // read [`Self::pull_attrs`] makes).
                    let mut attr = (*cur).properties;
                    for attr_id in &n.attrs {
                        if attr.is_null() {
                            return false;
                        }
                        let a = doc.get(*attr_id);
                        let aname = cstr((*attr).name).unwrap_or_default();
                        let avalue = if (*attr).children.is_null() {
                            None
                        } else {
                            cstr((*(*attr).children).content)
                        };
                        if aname != a.name || avalue != a.value {
                            return false;
                        }
                        attr = (*attr).next;
                    }
                    attr.is_null()
                }
                NodeKind::Text => {
                    let cdata = (*cur).type_ == XML_CDATA_SECTION_NODE;
                    ((*cur).type_ == XML_TEXT_NODE || cdata)
                        && n.cdata == cdata
                        && n.noenc == ((*cur).name == xmlStringTextNoenc.as_ptr().cast::<XmlChar>())
                        && n.value == cstr((*cur).content)
                }
                NodeKind::Comment => {
                    (*cur).type_ == XML_COMMENT_NODE && n.value == cstr((*cur).content)
                }
                NodeKind::Pi => {
                    (*cur).type_ == XML_PI_NODE
                        && cstr((*cur).name).unwrap_or_default() == n.name
                        && n.value == cstr((*cur).content)
                }
                NodeKind::EntityRef => {
                    (*cur).type_ == XML_ENTITY_REF_NODE
                        && cstr((*cur).name).unwrap_or_default() == n.name
                }
                // Root, attributes and declarations are never registered as the
                // twin of a tree node — unreachable; answer true so a future
                // registration cannot silently drop a node from the result.
                NodeKind::Root | NodeKind::Attribute | NodeKind::Namespace => true,
            }
        }
    }

    /// Whether `host` is a NEW node at the address of a freed one that was mapped to `id`.
    ///
    /// A host collects a body's output under a temporary parent, frees that parent and
    /// makes the next one, which the allocator often puts at the same address. The old
    /// parent's arena node still has the old children: writing under it would, for
    /// example, append text to a freed text node. Only a parentless node is in question,
    /// and not a twin this seam detached itself, because the host never frees those.
    ///
    /// SAFETY: `host` is a live node and `id` a node of `doc`.
    unsafe fn is_reused_address(&self, doc: &Document, host: *mut XmlNode, id: NodeId) -> bool {
        // SAFETY: see the contract above; the children belong to `host`.
        unsafe {
            if !(*host).parent.is_null() || self.orphans.contains(&host) {
                return false;
            }
            if !self.twin_matches_arena(doc, host, id) {
                return true;
            }
            // Same name and attributes, so the children decide: the seam and the arena
            // change together, and a new parent starts out empty.
            let mut cur = (*host).children;
            for child in doc.children(id) {
                if cur.is_null() || self.reverse.get(&cur) != Some(child) {
                    return true;
                }
                cur = (*cur).next;
            }
            !cur.is_null()
        }
    }

    /// The twin libxml2 attribute an arena attribute node became (the ext road reads it, like
    /// copy-IN's `host_attr`).
    pub fn host_attr(&self, id: NodeId) -> Option<*mut XmlAttr> {
        self.attrs
            .get(id.node as usize)
            .copied()
            .filter(|p| !p.is_null())
    }

    /// The twin `_xmlNs` a namespace declaration became.
    pub fn host_ns(&self, id: NodeId) -> Option<*mut XmlNs> {
        self.nsmap.get(&id).copied().filter(|p| !p.is_null())
    }

    /// Release everything the seam built: the ORPHANS first (each with its
    /// subtree — they are NOT in the doc's children list any more), then the
    /// doc (which releases `oldNs`, tree.c:1248, and everything still
    /// attached). Every byte came from libxml2's own allocator, so the
    /// live-block counter (t.h:28-32) stays level with the real library.
    ///
    /// This is the seam's TERMINAL call: afterwards no hook may fire and no
    /// table may be read — the entries still name freed blocks. The Arc
    /// wrapper drops safely (Seam has no `Drop`: dropping the struct is a
    /// no-op, so the two ends can outlive the free in any order).
    ///
    /// # Safety
    ///
    /// Must run after every hook has finished (the run is over) and before
    /// any pointer into the twin tree is used again.
    pub unsafe fn free(&mut self) {
        // SAFETY: the orphans and the doc came from libxml2's own
        // constructors; freeing them is libxml2's own free road.
        unsafe {
            for orphan in self.orphans.drain(..) {
                xmlFreeNode(orphan);
            }
            xmlFreeDoc(self.doc);
        }
    }

    /// Resolve an arena namespace node to the twin `_xmlNs`: `None` → NULL,
    /// the hidden predefined `xml` node → `doc->oldNs` (created on the spot
    /// the way `xmlTreeEnsureXMLDecl` does — the hidden node is in NO
    /// element's `ns_defs`, so it never arrives at `namespace_created`), a
    /// declaration → its twin from `nsmap`. The same road as
    /// [`crate::copyout`]'s `Builder::bind`.
    fn resolve_ns(&mut self, ns: Option<NodeId>) -> *mut XmlNs {
        // SAFETY: reads only this seam's tables; `ensure_old_ns` allocates
        // from libxml2's own allocator and stamps `doc->oldNs` (released by
        // `xmlFreeDoc`, tree.c:1248).
        unsafe {
            match ns {
                None => core::ptr::null_mut(),
                Some(d) if d == self.xml_ns => ensure_old_ns(self.doc, &mut self.old_ns),
                Some(d) => self.nsmap.get(&d).copied().unwrap_or(core::ptr::null_mut()),
            }
        }
    }

    /// Record one arena node ↔ twin node pair (the same road as
    /// [`crate::copyout`]'s `Builder::register` — the table is index-dense
    /// because the arena grows by one per created node).
    fn register(&mut self, id: NodeId, host: *mut XmlNode) {
        let idx = id.node as usize;
        if self.hosts.len() <= idx {
            self.hosts.resize(idx + 1, core::ptr::null_mut());
        }
        self.hosts[idx] = host;
        // The reverse pair — a twin pointer the host hands back
        // resolves to the arena node it is the twin of.
        self.reverse.insert(host, id);
    }

    /// Record one arena attribute ↔ twin attribute pair (the attrs table is
    /// SEPARATE from `hosts` — the offset-80 divergence).
    fn register_attr(&mut self, id: NodeId, attr: *mut XmlAttr) {
        let idx = id.node as usize;
        if self.attrs.len() <= idx {
            self.attrs.resize(idx + 1, core::ptr::null_mut());
        }
        self.attrs[idx] = attr;
    }
}

impl ResultMirror for Seam {
    fn node_created(&mut self, parent: NodeId, id: NodeId, node: &Node) {
        // SAFETY: `parent`'s twin exists (the engine only creates under
        // attached nodes — the root IS the doc, index 0); every constructor
        // below copies what it is handed (libxml2 strdups or dict-interns
        // names and contents), so nothing the arena holds outlives the call.
        unsafe {
            let parent = match self.hosts.get(parent.node as usize).copied() {
                Some(p) if !p.is_null() => p,
                _ => return,
            };
            let twin = match node.kind {
                NodeKind::Element => {
                    let name = nul(&node.name);
                    xmlNewDocNode(
                        self.doc,
                        core::ptr::null_mut(),
                        name.as_ptr().cast::<XmlChar>(),
                        core::ptr::null(),
                    )
                }
                NodeKind::Text => {
                    let content = nul(node.value.as_deref().unwrap_or(""));
                    let n = if node.cdata {
                        xmlNewCDataBlock(
                            self.doc,
                            content.as_ptr().cast::<XmlChar>(),
                            content.to_bytes().len() as c_int,
                        )
                    } else {
                        xmlNewDocText(self.doc, content.as_ptr().cast::<XmlChar>())
                    };
                    if !n.is_null() && node.noenc {
                        // SAFETY: libxml2 never frees a TEXT node's name
                        // (tree.c:3891-3894 excludes XML_TEXT_NODE), so
                        // libxml2's own static marker is a safe value to point
                        // at — and it is the ONLY value the serializer's
                        // escape test recognises (xmlsave.c:930). The same
                        // road as [`crate::copyout`].
                        (*n).name = xmlStringTextNoenc.as_ptr().cast::<XmlChar>();
                    }
                    n
                }
                NodeKind::Comment => {
                    let text = opt_nul(node.value.as_deref());
                    xmlNewDocComment(self.doc, px(&text))
                }
                NodeKind::Pi => {
                    let name = nul(&node.name);
                    let content = opt_nul(node.value.as_deref());
                    xmlNewDocPI(self.doc, name.as_ptr().cast::<XmlChar>(), px(&content))
                }
                NodeKind::EntityRef => {
                    let name = nul(&node.name);
                    xmlNewReference(self.doc, name.as_ptr().cast::<XmlChar>())
                }
                // The root, attributes and declarations never arrive here:
                // attributes fire [`ResultMirror::attribute_created`],
                // declarations fire [`ResultMirror::namespace_created`], and
                // the root IS the doc (index 0 of the table).
                NodeKind::Root | NodeKind::Attribute | NodeKind::Namespace => return,
            };
            if twin.is_null() {
                return;
            }
            // SAFETY: xmlAddChild MERGES adjacent same-name TEXT nodes
            // (tree.c:3448-3462: the created twin is freed and the SURVIVOR
            // returned), so the REGISTERED twin is the RETURN value, not the
            // created pointer.
            let added = xmlAddChild(parent, twin);
            if added.is_null() {
                return;
            }
            self.register(id, added);
        }
    }

    fn text_appended(&mut self, id: NodeId, text: &str) {
        // SAFETY: the twin is a live TEXT/CDATA node of the twin doc;
        // xmlNodeAddContent (VOID, tree.c:5986-6000) appends via
        // xmlStrncatNew/xmlStrncat (tree.c:5943-5959) WITHOUT touching
        // `name` — the noenc marker survives the merge.
        unsafe {
            if let Some(host) = self
                .hosts
                .get(id.node as usize)
                .copied()
                .filter(|p| !p.is_null())
            {
                let content = nul(text);
                xmlNodeAddContent(host, content.as_ptr().cast::<XmlChar>());
            }
        }
    }

    fn attribute_created(&mut self, elem: NodeId, attr: NodeId, node: &Node) {
        // SAFETY: `elem`'s twin exists (the engine only creates attributes on
        // attached elements). xmlNewNsProp with a NULL ns is the SAME call as
        // xmlNewProp (tree.c:1965-1976 vs :1990-2002 — both land on
        // xmlNewPropInternal), so one road covers bound and unbound alike;
        // the attribute is created UNBOUND and [`Self::namespace_bound`] sets
        // the binding as its own step.
        unsafe {
            if let Some(parent) = self
                .hosts
                .get(elem.node as usize)
                .copied()
                .filter(|p| !p.is_null())
            {
                let name = nul(&node.name);
                let value = opt_nul(node.value.as_deref());
                let twin = xmlNewNsProp(
                    parent,
                    core::ptr::null_mut(),
                    name.as_ptr().cast::<XmlChar>(),
                    px(&value),
                );
                if !twin.is_null() {
                    self.register_attr(attr, twin);
                }
            }
        }
    }

    fn attribute_updated(&mut self, attr: NodeId, value: Option<&str>, ns: Option<NodeId>) {
        // SAFETY: mirrors libxml2's OWN xmlSetNsProp duplicate-update path
        // (tree.c:7018-7046) on the twin we already hold, IN ITS ORDER: free
        // the old children, NULL children/last, write the binding, THEN
        // `children = xmlNewDocText(doc, value)` + the parent/last link loop.
        // The ID roads (`prop->atype == XML_ATTRIBUTE_ID`, tree.c:7022-7025 /
        // 7044-7045) are NOT mirrored: a twin attribute is created
        // unvalidated (atype stays 0, never ID), and 2.11.9's `_xmlAttr` has
        // no `id` field to read (2.16 added one — VERSION SPLIT lesson).
        unsafe {
            let attr = match self.attrs.get(attr.node as usize).copied() {
                Some(a) if !a.is_null() => a,
                _ => return,
            };
            let ns_ptr = self.resolve_ns(ns);
            if !(*attr).children.is_null() {
                // the xmlFreeNodeList road (tree.c:3757) — an attribute's
                // children are TEXT nodes only, and the twin doc has no dict,
                // so xmlFreeNode each in turn is the same free.
                let mut cur = (*attr).children;
                while !cur.is_null() {
                    let next = (*cur).next;
                    xmlFreeNode(cur);
                    cur = next;
                }
            }
            (*attr).children = core::ptr::null_mut();
            (*attr).last = core::ptr::null_mut();
            (*attr).ns = ns_ptr;
            if let Some(v) = value {
                let content = nul(v);
                let child = xmlNewDocText(self.doc, content.as_ptr().cast::<XmlChar>());
                (*attr).children = child;
                (*attr).last = core::ptr::null_mut();
                // the C's link loop (tree.c:7036-7042): a fresh text child
                // has no next, so it becomes both ends.
                let mut tmp = child;
                while !tmp.is_null() {
                    (*tmp).parent = attr.cast::<XmlNode>();
                    if (*tmp).next.is_null() {
                        (*attr).last = tmp;
                    }
                    tmp = (*tmp).next;
                }
            }
        }
    }

    fn namespace_created(&mut self, elem: NodeId, ns: NodeId, node: &Node) {
        // SAFETY: `elem`'s twin exists; xmlNewNs copies the href and prefix
        // (or dict-interns them) and links into the element's nsDef
        // (tree.c:775). NULL means libxml2 refused a duplicate prefix
        // (tree.c:779-791) — the arena never makes one on a single element,
        // so this only guards a hand-built tree; a refused declaration simply
        // has no twin, and a later binding to it resolves to NULL (as
        // libxslt's own tree would).
        unsafe {
            if let Some(parent) = self
                .hosts
                .get(elem.node as usize)
                .copied()
                .filter(|p| !p.is_null())
            {
                let href = node.value.as_deref().map(nul);
                // `xmlns=` carries prefix NULL (SAX2.c:1214); the arena marks
                // the default with an EMPTY prefix.
                let prefix = if node.name.is_empty() {
                    None
                } else {
                    Some(nul(&node.name))
                };
                let twin = xmlNewNs(parent, px(&href), px(&prefix));
                if !twin.is_null() {
                    self.nsmap.insert(ns, twin);
                }
            }
        }
    }

    fn namespace_bound(&mut self, node: NodeId, ns: Option<NodeId>) {
        // SAFETY: xmlSetNs is `node->ns = ns` for an ELEMENT or ATTRIBUTE
        // (tree.c:806-817 — the type check includes XML_ATTRIBUTE_NODE). An
        // ATTRIBUTE twin is cast to a node pointer: `_xmlAttr` and `_xmlNode`
        // share offsets 0-72 (type at 8, ns at 72 — tree.h:436-449 vs
        // :491-510) and diverge only at 80 (atype vs content), which
        // xmlSetNs never touches.
        unsafe {
            let ns_ptr = self.resolve_ns(ns);
            if let Some(attr) = self
                .attrs
                .get(node.node as usize)
                .copied()
                .filter(|p| !p.is_null())
            {
                xmlSetNs(attr.cast::<XmlNode>(), ns_ptr);
            } else if let Some(host) = self
                .hosts
                .get(node.node as usize)
                .copied()
                .filter(|p| !p.is_null())
            {
                xmlSetNs(host, ns_ptr);
            }
        }
    }

    fn node_detached(&mut self, node: NodeId) {
        // SAFETY: xmlUnlinkNode on an element only DETACHES it (tree.c:3910+
        // → xmlUnlinkNodeInternal): the twin keeps its children and stays
        // alive. It is NOT freed here — libxslt frees the `func:function`
        // fake node only AFTER the body ran (functions.c:487), and the body's
        // writes land under it (bug-215's `<xsl:element>` body), so the table
        // entry must stay valid across the detach; [`Seam::free`] releases it.
        // The result tree's only unlink is the fake node (runtime.rs:7123 —
        // an element under the ROOT, always a sibling of the other fakes), so
        // the attrs table is not consulted and no orphan is another's child.
        unsafe {
            if let Some(host) = self
                .hosts
                .get(node.node as usize)
                .copied()
                .filter(|p| !p.is_null())
            {
                xmlUnlinkNode(host);
                self.orphans.push(host);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    use safexslt::Limits;
    use safexslt::compile::Stylesheet;
    use safexslt::mirror::MirrorHandle;
    use safexslt::parse::parser::SecurityPrefs;
    use safexslt::parse::{XSLT_PARSE_OPTIONS, parse};
    use safexslt::runtime::apply_stylesheet_with_opts;
    use safexslt::tree::Document;

    // The twin doc the tests read comes back through the same mirrors the
    // constructors fill (libxml2's own parser is banned for us).
    use crate::copyout::XML_XML_NAMESPACE;
    use crate::libxml2::{
        XML_COMMENT_NODE, XML_ELEMENT_NODE, XML_TEXT_NODE, xmlDocSetRootElement, xmlNewChild,
        xmlNewProp, xmlNodeSetContent, xmlNodeSetName, xmlStringText,
    };

    /// Run a stylesheet with a seam attached; hand back the arena result
    /// (`None` when the run failed), the seam's Arc (locked to read the
    /// tables) and the twin doc pointer. The caller frees the twin with
    /// `arc.lock().unwrap().free()` and drops the Arc.
    fn run_seamed(xsl: &str, xml: &str) -> (Option<Document>, Arc<Mutex<Seam>>, *mut XmlDoc) {
        let style_doc = parse(xsl.as_bytes()).expect("the stylesheet parses");
        let style = Stylesheet::compile(style_doc).expect("the stylesheet compiles");
        let mut src = parse(xml.as_bytes()).expect("the source parses");
        // SAFETY: hidden_xml_ns() is the output document's hidden node by the
        // invariant above; the seam is freed by the caller.
        let seam = unsafe { Seam::new(hidden_xml_ns(), Some("1.0")) }
            .expect("a non-null version builds the twin doc");
        let arc = Arc::new(Mutex::new(seam));
        // `doc()` is a safe read (it only hands back the pointer).
        let twin = arc.lock().expect("seam lock").doc();
        // The handle is built by CONSTRUCTING a SeamHook into the slot — the
        // only place the `SeamHook` → `dyn ResultMirror + Send` unsizing is
        // legal (see [`SeamHook`]); the concrete `arc` stays for the tables.
        let handle: MirrorHandle = Arc::new(Mutex::new(SeamHook(Arc::clone(&arc))));
        let out = apply_stylesheet_with_opts(
            &style,
            &mut src,
            &[],
            Limits::default(),
            None,
            XSLT_PARSE_OPTIONS,
            false,
            &SecurityPrefs::default(),
            Some(handle),
            // The seam tests carry no live-context channel.
            None,
            // Nor a host-extension hook.
            None,
            // Nor a host-extension lookup hook.
            None,
            // Nor a host-security hook.
            None,
            // Nor the host-function hooks.
            None,
            None,
            // Nor a host document loader.
            None,
            // Nor the EXSLT registration hook.
            None,
        );
        (out.ok(), arc, twin)
    }

    /// `(name, type)` of every child of `node`, in order.
    ///
    /// SAFETY: `node` is a live twin node the test owns for the whole call.
    unsafe fn kids(node: *mut XmlNode) -> Vec<(String, c_int)> {
        // SAFETY: see the function's own contract above.
        unsafe {
            let mut out = Vec::new();
            let mut cur = (*node).children;
            while !cur.is_null() {
                out.push((cstr((*cur).name).unwrap_or_default(), (*cur).type_));
                cur = (*cur).next;
            }
            out
        }
    }

    /// The n-th child of `node` (0-based); NULL when there is no such child.
    ///
    /// SAFETY: `node` is a live twin node the test owns for the whole call.
    unsafe fn nth(node: *mut XmlNode, n: usize) -> *mut XmlNode {
        // SAFETY: see the function's own contract above.
        unsafe {
            let mut cur = (*node).children;
            let mut i = 0;
            while !cur.is_null() {
                if i == n {
                    return cur;
                }
                cur = (*cur).next;
                i += 1;
            }
            cur
        }
    }

    /// `(prefix, href)` of every declaration on `node`, in order.
    ///
    /// SAFETY: `node` is a live twin node the test owns for the whole call.
    unsafe fn decls(node: *mut XmlNode) -> Vec<(Option<String>, String)> {
        // SAFETY: see the function's own contract above.
        unsafe {
            let mut out = Vec::new();
            let mut ns = (*node).nsDef;
            while !ns.is_null() {
                out.push((cstr((*ns).prefix), cstr((*ns).href).unwrap_or_default()));
                ns = (*ns).next;
            }
            out
        }
    }

    /// One twin attribute as `(name, value, prefix, href)`.
    type Attr = (String, Option<String>, Option<String>, Option<String>);

    /// Every attribute on `node`, in order.
    ///
    /// SAFETY: `node` is a live twin element the test owns for the whole call.
    unsafe fn attrs(node: *mut XmlNode) -> Vec<Attr> {
        // SAFETY: see the function's own contract above.
        unsafe {
            let mut out = Vec::new();
            let mut a = (*node).properties;
            while !a.is_null() {
                let value = if (*a).children.is_null() {
                    None
                } else {
                    cstr((*(*a).children).content)
                };
                let (prefix, href) = if (*a).ns.is_null() {
                    (None, None)
                } else {
                    (cstr((*(*a).ns).prefix), cstr((*(*a).ns).href))
                };
                out.push((cstr((*a).name).unwrap_or_default(), value, prefix, href));
                a = (*a).next;
            }
            out
        }
    }

    /// The whole result tree, replayed: every node kind, the declaration, the
    /// binding, and the forward table (the arena's own handle for `o` resolves
    /// to the twin the doc carries).
    #[test]
    fn pin_the_twin_rebuilds_the_result_tree() {
        let _alone = crate::apply::tests::lock();
        let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><o xmlns:p="urn:p" p:x="1" av="2">text<inner/>more<xsl:comment>c</xsl:comment></o></xsl:template>
</xsl:stylesheet>
"#;
        let (out, arc, twin) = run_seamed(xsl, "<r/>");
        let out = out.expect("the run succeeds");
        // SAFETY: the twin doc is alive until the seam is freed below.
        unsafe {
            // the version rides the xmlNewDoc call
            assert_eq!(cstr((*twin).version).as_deref(), Some("1.0"));
            // the doc's children: one element
            assert_eq!(
                kids(twin.cast::<XmlNode>()),
                vec![("o".to_string(), XML_ELEMENT_NODE)]
            );
            let o = (*twin).children;
            // the declaration (xmlNewNs appends to nsDef, tree.c:775)
            assert_eq!(decls(o), vec![(Some("p".to_string()), "urn:p".to_string())]);
            // `o` is unprefixed with no default namespace: UNBOUND
            assert!((*o).ns.is_null());
            // attributes: p:x bound to p — the LOCAL name "x" (the parser
            // splits a declared prefix, and libxslt's own result attribute
            // carries it: attributes.c:871/881 xsltSplitQName); av unbound
            assert_eq!(
                attrs(o),
                vec![
                    (
                        "x".to_string(),
                        Some("1".to_string()),
                        Some("p".to_string()),
                        Some("urn:p".to_string())
                    ),
                    ("av".to_string(), Some("2".to_string()), None, None),
                ]
            );
            // children: text, element, text, comment — the comment's name is
            // libxml2's own static marker (xmlStringComment, tree.c:2779), so
            // it is asserted by TYPE and CONTENT only
            let ks = kids(o);
            assert_eq!(ks.len(), 4);
            assert_eq!(ks[0], ("text".to_string(), XML_TEXT_NODE));
            assert_eq!(ks[1], ("inner".to_string(), XML_ELEMENT_NODE));
            assert_eq!(ks[2], ("text".to_string(), XML_TEXT_NODE));
            assert_eq!(ks[3].1, XML_COMMENT_NODE);
            let comment = nth(o, 3);
            assert_eq!(cstr((*comment).content).as_deref(), Some("c"));
            assert_eq!(cstr((*nth(o, 0)).content).as_deref(), Some("text"));
        }
        // the forward table: the arena's own handle for `o`
        let o_id = out.children(out.root())[0];
        // SAFETY: the twin doc is alive; the table entry is a node it owns.
        assert_eq!(
            arc.lock().expect("seam lock").host_node(o_id),
            Some(unsafe { (*twin).children })
        );
        // SAFETY: terminal call — the run is over, nothing may touch the twin.
        unsafe {
            arc.lock().expect("seam lock").free();
        }
        drop(arc);
        drop(out);
    }

    /// The text MERGE road: a plain append grows the twin's content through
    /// xmlNodeAddContent (the node keeps its identity and its position), and
    /// the disable-output-escaping marker rides the POINTER (xmlsave.c:930's
    /// escape test) across a fresh node + a merge into it.
    #[test]
    fn pin_text_merge_grows_the_twin_and_keeps_the_marker() {
        let _alone = crate::apply::tests::lock();
        let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><o>a<xsl:text>b</xsl:text><xsl:text disable-output-escaping="yes">c</xsl:text><xsl:text disable-output-escaping="yes">d</xsl:text></o></xsl:template>
</xsl:stylesheet>
"#;
        let (out, arc, twin) = run_seamed(xsl, "<r/>");
        let _ = out.expect("the run succeeds");
        // SAFETY: the twin doc is alive until the seam is freed below.
        unsafe {
            let o = (*twin).children;
            // "a" + <xsl:text>b</xsl:text> MERGE (plain into plain — the
            // engine's text_appended road); the noenc pair is a FRESH node
            // + a merge into it — TWO text children, not four.
            let ks = kids(o);
            assert_eq!(ks.len(), 2);
            assert_eq!(ks[0].1, XML_TEXT_NODE);
            assert_eq!(ks[1].1, XML_TEXT_NODE);
            let t0 = nth(o, 0);
            assert_eq!(cstr((*t0).content).as_deref(), Some("ab"));
            let t1 = nth(o, 1);
            assert_eq!(cstr((*t1).content).as_deref(), Some("cd"));
            // the noenc marker rides the POINTER — the seam's own write, and
            // the ONLY value the serializer's escape test recognises
            assert!((*t1).name == xmlStringTextNoenc.as_ptr().cast::<XmlChar>());
            // the plain twin's name is libxml2's own marker (pinned against
            // the DLL by copyout's pin_the_text_name_marker)
            assert!((*t0).name == xmlStringText.as_ptr().cast::<XmlChar>());
        }
        // SAFETY: terminal call — the run is over, nothing may touch the twin.
        unsafe {
            arc.lock().expect("seam lock").free();
        }
        drop(arc);
    }

    /// The duplicate-attribute UPDATE road: a second `xsl:attribute` with the
    /// same name UPDATES its twin in place (xmlSetNsProp's update path,
    /// tree.c:7018-7046 — old children freed, binding rewritten, new text
    /// child linked), so the twin carries TWO attributes, not four — and the
    /// bound one keeps its prefix through the rewrite.
    #[test]
    fn pin_the_duplicate_attribute_updates_in_place() {
        let _alone = crate::apply::tests::lock();
        let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><o xmlns:p="urn:p"><xsl:attribute name="p:x">1</xsl:attribute><xsl:attribute name="p:x">2</xsl:attribute><xsl:attribute name="av">3</xsl:attribute><xsl:attribute name="av">4</xsl:attribute></o></xsl:template>
</xsl:stylesheet>
"#;
        let (out, arc, twin) = run_seamed(xsl, "<r/>");
        let _ = out.expect("the run succeeds");
        // SAFETY: the twin doc is alive until the seam is freed below.
        unsafe {
            let o = (*twin).children;
            assert_eq!(
                attrs(o),
                vec![
                    (
                        "x".to_string(),
                        Some("2".to_string()),
                        Some("p".to_string()),
                        Some("urn:p".to_string())
                    ),
                    ("av".to_string(), Some("4".to_string()), None, None),
                ]
            );
        }
        // SAFETY: terminal call — the run is over, nothing may touch the twin.
        unsafe {
            arc.lock().expect("seam lock").free();
        }
        drop(arc);
    }

    /// The `xml` prefix: the engine binds `xml:`-prefixed attributes straight
    /// to the hidden predefined node (runtime.rs:9769-9773), which is in no
    /// element's `ns_defs` — the twin resolves that binding to `doc->oldNs`,
    /// created the way `xmlTreeEnsureXMLDecl` does, carrying the reserved URI.
    #[test]
    fn pin_the_xml_prefix_attribute_binds_to_old_ns() {
        let _alone = crate::apply::tests::lock();
        let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><o xml:lang="en"/></xsl:template>
</xsl:stylesheet>
"#;
        let (out, arc, twin) = run_seamed(xsl, "<r/>");
        let _ = out.expect("the run succeeds");
        // SAFETY: the twin doc is alive until the seam is freed below.
        unsafe {
            assert!(!(*twin).oldNs.is_null());
            let o = (*twin).children;
            // the LOCAL name "lang" (the parser splits the predefined prefix),
            // bound to oldNs — prefix "xml", the reserved URI
            assert_eq!(
                attrs(o),
                vec![(
                    "lang".to_string(),
                    Some("en".to_string()),
                    Some("xml".to_string()),
                    Some(XML_XML_NAMESPACE.to_string()),
                )]
            );
        }
        // SAFETY: terminal call — the run is over, nothing may touch the twin.
        unsafe {
            arc.lock().expect("seam lock").free();
        }
        drop(arc);
    }

    /// The `func:function` "fake" node: created under the root, then UNLINKED
    /// (runtime.rs:7119-7125) — the twin doc carries ONLY the result, and the
    /// fake twin survives the detach for the body's writes (`free()` releases
    /// it; freeing it at the detach would dangle `hosts[fake]`).
    #[test]
    fn pin_the_fake_node_is_unlinked_not_freed() {
        let _alone = crate::apply::tests::lock();
        let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:func="http://exslt.org/functions" xmlns:f="f.uri" extension-element-prefixes="func">
<xsl:template match="/"><o><xsl:value-of select="f:hello()"/></o></xsl:template>
<func:function name="f:hello"><func:result select="'ok'"/></func:function>
</xsl:stylesheet>
"#;
        let (out, arc, twin) = run_seamed(xsl, "<r/>");
        let _ = out.expect("the run succeeds");
        // SAFETY: the twin doc is alive until the seam is freed below.
        unsafe {
            // the doc's children: ONLY the result — the fake was unlinked
            assert_eq!(
                kids(twin.cast::<XmlNode>()),
                vec![("o".to_string(), XML_ELEMENT_NODE)]
            );
            let o = (*twin).children;
            assert_eq!(cstr((*nth(o, 0)).content).as_deref(), Some("ok"));
        }
        // SAFETY: terminal call — the orphan (the fake twin) is released here.
        unsafe {
            arc.lock().expect("seam lock").free();
        }
        drop(arc);
    }

    /// bug-215's shape: the body's `<xsl:element>` lands under the fake node
    /// AFTER the detach — the twin must still be alive there (a detach-time
    /// free would leave `hosts[fake]` dangling and corrupt the twin), the run
    /// FAILS ("cannot write to result tree while executing a function"), and
    /// `free()` releases the orphan + its child without a double free.
    #[test]
    fn pin_a_fake_node_write_fails_the_run_and_the_twin_survives() {
        let _alone = crate::apply::tests::lock();
        let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:func="http://exslt.org/functions" xmlns:f="f.uri" extension-element-prefixes="func">
<xsl:template match="/"><o><xsl:value-of select="f:w()"/></o></xsl:template>
<func:function name="f:w"><xsl:element name="elem"/><func:result select="'x'"/></func:function>
</xsl:stylesheet>
"#;
        let (out, arc, _twin) = run_seamed(xsl, "<r/>");
        assert!(out.is_none());
        // SAFETY: terminal call — the run is over; the orphan (the fake twin
        // with its elem child) is released here exactly once.
        unsafe {
            arc.lock().expect("seam lock").free();
        }
        drop(arc);
    }

    /// The REVERSE table resolves a twin libxml2 node back to the
    /// arena NodeId it is the twin of — the round-trip the pull-back and the
    /// insert exposure start from. Every engine-created node's twin pointer
    /// resolves to the arena handle the run's own result carries (both through
    /// `host_node` and read DIRECTLY off the twin doc), and a twin the seam did
    /// NOT build (a HOST-created node, the `xmlNewChild` shape `ext_element.c:5`
    /// writes) resolves to `None` until the pull-back maps it.
    #[test]
    fn pin_the_reverse_table_round_trips_twin_to_arena() {
        let _alone = crate::apply::tests::lock();
        let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><o><inner av="1">text</inner></o></xsl:template>
</xsl:stylesheet>
"#;
        let (out, arc, twin) = run_seamed(xsl, "<r/>");
        let out = out.expect("the run succeeds");
        // The arena's own handles: o and inner (the engine's result ids).
        let o_id = out.children(out.root())[0];
        let inner_id = out.children(o_id)[0];
        // SAFETY: the twin doc is alive until the seam is freed below.
        unsafe {
            // Round-trip through the twin pointers the run built.
            let o_twin = arc
                .lock()
                .expect("seam lock")
                .host_node(o_id)
                .expect("o has a twin");
            let inner_twin = arc
                .lock()
                .expect("seam lock")
                .host_node(inner_id)
                .expect("inner has a twin");
            assert_eq!(
                arc.lock().expect("seam lock").arena_node(o_twin),
                Some(o_id)
            );
            assert_eq!(
                arc.lock().expect("seam lock").arena_node(inner_twin),
                Some(inner_id)
            );
            // A twin pointer read DIRECTLY off the doc resolves the same way —
            // the host's `ctxt->insert` is exactly this kind of pointer.
            let doc_o = (*twin).children;
            assert_eq!(arc.lock().expect("seam lock").arena_node(doc_o), Some(o_id));
            // The attribute twin is NOT in the node table (attrs are a separate
            // table), so its pointer does not resolve here.
            let attr_id = out.get(inner_id).attrs[0];
            let inner_attr = arc
                .lock()
                .expect("seam lock")
                .host_attr(attr_id)
                .expect("av has a twin");
            assert_eq!(
                arc.lock()
                    .expect("seam lock")
                    .arena_node(inner_attr.cast::<XmlNode>()),
                None
            );
            // A HOST-created twin node (the `xmlNewChild` shape) is NOT in the
            // table — it resolves to None until the pull-back maps it.
            let name = nul("hostmade");
            let hostmade = xmlNewChild(
                doc_o,
                core::ptr::null_mut(),
                name.as_ptr().cast::<XmlChar>(),
                core::ptr::null(),
            );
            assert!(!hostmade.is_null());
            assert_eq!(arc.lock().expect("seam lock").arena_node(hostmade), None);
        }
        // SAFETY: terminal call — the run is over; the host-made twin node is one
        // of the doc's children and is released by free() with the doc.
        unsafe {
            arc.lock().expect("seam lock").free();
        }
        drop(arc);
        drop(out);
    }

    /// The on-demand PULL-BACK. A HOST-created twin node — the
    /// `xmlNewChild(old = c->insert, ...)` shape `ext_element.c:5` writes — maps
    /// to a FRESH arena id whose seam entry points at the EXISTING twin (NO
    /// second twin), the ids the suspended walk already holds are PRESERVED (the
    /// arena only ever APPENDS), and the RESTORED mirror then lands a new engine
    /// node under that same twin.
    #[test]
    fn pin_the_pull_back_maps_a_host_node_without_renumbering() {
        let _alone = crate::apply::tests::lock();
        let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><o av="1">text<inner/></o></xsl:template>
</xsl:stylesheet>
"#;
        let (out, arc, twin) = run_seamed(xsl, "<r/>");
        let mut out = out.expect("the run succeeds");
        // The arena's own handles — the suspended walk's ids.
        let o_id = out.children(out.root())[0];
        let inner_id = out.children(o_id)[0];
        let arena_len_before = out.nodes.len();
        // SAFETY: the twin doc is alive until the seam is freed below.
        unsafe {
            let o_twin = (*twin).children;
            let kids_before = kids(o_twin).len();
            // The host writes into `ctxt->insert`: a node under `o` carrying an
            // attribute and a text child (ext_element.c:5-9's shape).
            let hname = nul("hostmade");
            let hostmade = xmlNewChild(
                o_twin,
                core::ptr::null_mut(),
                hname.as_ptr().cast::<XmlChar>(),
                core::ptr::null(),
            );
            assert!(!hostmade.is_null());
            let aname = nul("p");
            let aval = nul("v");
            let attr = xmlNewProp(
                hostmade,
                aname.as_ptr().cast::<XmlChar>(),
                aval.as_ptr().cast::<XmlChar>(),
            );
            assert!(!attr.is_null());
            let tcontent = nul("t");
            let text = xmlNewDocText(twin, tcontent.as_ptr().cast::<XmlChar>());
            assert!(!text.is_null());
            assert!(!xmlAddChild(hostmade, text).is_null());
            // A twin the seam did NOT build resolves to None.
            assert_eq!(arc.lock().expect("seam lock").arena_node(hostmade), None);

            // THE pull-back: `doc` is the arena result the seam mirrors.
            let id = arc
                .lock()
                .expect("seam lock")
                .pull_back(&mut out, hostmade)
                .expect("the host node pulls back");
            // A FRESH id, appended — so the suspended walk's ids are untouched.
            assert_ne!(id, o_id);
            assert_ne!(id, inner_id);
            assert!(id.node >= arena_len_before as u32);
            // Both tables now know it.
            assert_eq!(
                arc.lock().expect("seam lock").arena_node(hostmade),
                Some(id)
            );
            assert_eq!(arc.lock().expect("seam lock").host_node(id), Some(hostmade));
            // The arena node carries the host's shape.
            assert_eq!(out.get(id).name, "hostmade");
            assert_eq!(out.get(id).kind, NodeKind::Element);
            assert_eq!(out.get(id).attrs.len(), 1);
            let attr_id = out.get(id).attrs[0];
            assert_eq!(out.get(attr_id).name, "p");
            assert_eq!(out.get(attr_id).value.as_deref(), Some("v"));
            assert_eq!(out.children(id).len(), 1);
            let text_id = out.children(id)[0];
            assert_eq!(out.get(text_id).kind, NodeKind::Text);
            assert_eq!(out.get(text_id).value.as_deref(), Some("t"));
            // The attr twin rides the SEPARATE table and points at the
            // twin the host made.
            assert_eq!(
                arc.lock().expect("seam lock").host_attr(attr_id),
                Some(attr)
            );
            // NO SECOND TWIN: `o` gained exactly the one child the host made.
            assert_eq!(kids(o_twin).len(), kids_before + 1);
            assert_eq!(kids(hostmade).len(), 1);
            // The suspended walk's ids are PRESERVED, both ways.
            assert_eq!(arc.lock().expect("seam lock").host_node(o_id), Some(o_twin));
            assert_eq!(
                arc.lock().expect("seam lock").arena_node(o_twin),
                Some(o_id)
            );
            let inner_twin = arc
                .lock()
                .expect("seam lock")
                .host_node(inner_id)
                .expect("inner has a twin");
            assert_eq!(
                arc.lock().expect("seam lock").arena_node(inner_twin),
                Some(inner_id)
            );

            // The mirror is RESTORED: a new engine node under the pulled-back node
            // fires `node_created`, and the seam lands its twin UNDER the EXISTING
            // twin — proof the observer came back and `hosts` points at it. (The
            // lock must be dropped before this call: the hook re-locks it.)
            let after = out.new_element(id, "after");
            let after_twin = arc
                .lock()
                .expect("seam lock")
                .host_node(after)
                .expect("the restored mirror built the twin");
            assert_eq!(kids(hostmade).len(), 2);
            assert_eq!(nth(hostmade, 1), after_twin);
        }
        // SAFETY: terminal call — the run is over; every node the host and the
        // engine built in the twin is released with the doc.
        unsafe {
            arc.lock().expect("seam lock").free();
        }
        drop(arc);
        drop(out);
    }

    /// The FAST path — a twin the seam ALREADY built resolves to its
    /// existing arena id and mints NO new id (the road -d's insert exposure takes),
    /// and a NULL node resolves to `None`.
    #[test]
    fn pin_the_pull_back_returns_an_existing_id_untouched() {
        let _alone = crate::apply::tests::lock();
        let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><o><inner/></o></xsl:template>
</xsl:stylesheet>
"#;
        let (out, arc, twin) = run_seamed(xsl, "<r/>");
        let mut out = out.expect("the run succeeds");
        let o_id = out.children(out.root())[0];
        let arena_len_before = out.nodes.len();
        // SAFETY: the twin doc is alive until the seam is freed below.
        unsafe {
            let o_twin = (*twin).children;
            let id = arc
                .lock()
                .expect("seam lock")
                .pull_back(&mut out, o_twin)
                .expect("an engine-built twin resolves");
            assert_eq!(id, o_id);
            // Nothing was minted: the arena is exactly as long as it was.
            assert_eq!(out.nodes.len(), arena_len_before);
            assert_eq!(
                arc.lock()
                    .expect("seam lock")
                    .pull_back(&mut out, core::ptr::null_mut()),
                None
            );
        }
        // SAFETY: terminal call — the run is over, nothing may touch the twin.
        unsafe {
            arc.lock().expect("seam lock").free();
        }
        drop(arc);
        drop(out);
    }

    /// The STANDALONE arm, DETACHED shape: a node with NO PARENT — the
    /// `xmlNewDocNode` `fake-parent` the apply_templates callback builds in the
    /// twin doc — maps to a DETACHED arena node registered against the twin it
    /// already is. The node stays OUT of the result (the root's children are
    /// untouched, so it does not serialize), the restored mirror lands engine
    /// writes under the HOST node, and once the host moves the node into the
    /// twin tree the end-of-run flush re-parents it under its new twin parent.
    #[test]
    fn pin_the_pull_back_maps_a_detached_node() {
        let _alone = crate::apply::tests::lock();
        let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><o><inner/></o></xsl:template>
</xsl:stylesheet>
"#;
        let (out, arc, twin) = run_seamed(xsl, "<r/>");
        let mut out = out.expect("the run succeeds");
        let o_id = out.children(out.root())[0];
        let arena_len_before = out.nodes.len();
        let root_kids_before = out.children(out.root()).len();
        // SAFETY: the twin doc is alive until the seam is freed below.
        unsafe {
            let o_twin = (*twin).children;
            // The `fake-parent` shape: xmlNewDocNode in the twin doc, parent
            // NULL — the node the apply_templates callback builds (xsltext.pxi).
            let fname = nul("fake-parent");
            let fake = xmlNewDocNode(
                twin,
                core::ptr::null_mut(),
                fname.as_ptr().cast::<XmlChar>(),
                core::ptr::null(),
            );
            assert!(!fake.is_null());
            assert!((*fake).parent.is_null());
            // Unmapped before the pull-back.
            assert_eq!(arc.lock().expect("seam lock").arena_node(fake), None);

            // THE pull-back: the standalone arm mints the node under the root
            // and DETACHES it — the result is unchanged until the host moves it.
            let id = arc
                .lock()
                .expect("seam lock")
                .pull_back(&mut out, fake)
                .expect("the detached node pulls back");
            // A FRESH id, appended — the suspended walk's ids are untouched.
            assert_ne!(id, o_id);
            assert!(id.node >= arena_len_before as u32);
            // Both tables now know it.
            assert_eq!(arc.lock().expect("seam lock").arena_node(fake), Some(id));
            assert_eq!(arc.lock().expect("seam lock").host_node(id), Some(fake));
            assert_eq!(out.get(id).name, "fake-parent");
            assert_eq!(out.get(id).kind, NodeKind::Element);
            // DETACHED: out of the root's children — it does NOT serialize.
            assert_eq!(out.get(id).parent, None);
            assert_eq!(out.children(out.root()).len(), root_kids_before);
            assert!(!out.children(out.root()).contains(&id));

            // The mirror is RESTORED: an engine write under the pulled-back id
            // lands its twin UNDER the host node — the registration holds, so no
            // second twin of the host's node is built.
            let after = out.new_element(id, "after");
            let after_twin = arc
                .lock()
                .expect("seam lock")
                .host_node(after)
                .expect("the restored mirror built the twin");
            assert_eq!(kids(fake).len(), 1);
            assert_eq!(nth(fake, 0), after_twin);
            // The result tree is untouched: `o` still carries only `inner`.
            assert_eq!(kids(o_twin).len(), 1);

            // The host moves the node into the twin tree (the append the
            // callback does after the body ran); the flush re-parents the arena
            // node under its new twin parent, after the engine's own children.
            assert!(!xmlAddChild(o_twin, fake).is_null());
            assert_eq!(kids(o_twin).len(), 2);
            arc.lock().expect("seam lock").flush(&mut out);
            assert_eq!(out.get(id).parent, Some(o_id));
            assert!(out.children(o_id).contains(&id));
            assert_eq!(out.children(o_id).len(), 2);
        }
        // SAFETY: terminal call — the run is over; `fake` and the mirrored body
        // now sit under `o` and are released with the doc.
        unsafe {
            arc.lock().expect("seam lock").free();
        }
        drop(arc);
        drop(out);
    }

    /// The STANDALONE arm, FOREIGN shape: a node of a FOREIGN document the host
    /// owns — the process_children output element, the root of its own
    /// temporary doc (tree.c:5097 — the root's parent IS the doc). The doc is
    /// not in the reverse table, so the same detached arm maps it; the flush
    /// re-parents it under its new twin parent once the host moves it in.
    #[test]
    fn pin_the_pull_back_maps_a_foreign_standalone_node() {
        let _alone = crate::apply::tests::lock();
        let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><o><inner/></o></xsl:template>
</xsl:stylesheet>
"#;
        let (out, arc, twin) = run_seamed(xsl, "<r/>");
        let mut out = out.expect("the run succeeds");
        let o_id = out.children(out.root())[0];
        let arena_len_before = out.nodes.len();
        let root_kids_before = out.children(out.root()).len();
        // SAFETY: the twin doc is alive until the seam is freed below; the
        // foreign doc is the test's own and `xmlFreeDoc` releases it once the
        // node has moved into the twin tree.
        unsafe {
            let o_twin = (*twin).children;
            // The host's standalone element: the root of its OWN doc.
            let fdoc = xmlNewDoc(c"1.0".as_ptr().cast::<XmlChar>());
            assert!(!fdoc.is_null());
            let mname = nul("MY");
            let my = xmlNewDocNode(
                fdoc,
                core::ptr::null_mut(),
                mname.as_ptr().cast::<XmlChar>(),
                core::ptr::null(),
            );
            assert!(!my.is_null());
            assert!(xmlDocSetRootElement(fdoc, my).is_null());
            // The root's parent IS the doc — a parent the seam does not know.
            assert_eq!((*my).parent, fdoc.cast::<XmlNode>());
            assert_eq!(arc.lock().expect("seam lock").arena_node(my), None);

            // THE pull-back: the same detached arm — unknown parent, so the
            // node mints under the root and detaches.
            let id = arc
                .lock()
                .expect("seam lock")
                .pull_back(&mut out, my)
                .expect("the foreign node pulls back");
            assert_ne!(id, o_id);
            assert!(id.node >= arena_len_before as u32);
            assert_eq!(arc.lock().expect("seam lock").arena_node(my), Some(id));
            assert_eq!(arc.lock().expect("seam lock").host_node(id), Some(my));
            assert_eq!(out.get(id).name, "MY");
            assert_eq!(out.get(id).parent, None);
            assert_eq!(out.children(out.root()).len(), root_kids_before);
            assert!(!out.children(out.root()).contains(&id));

            // The mirror is RESTORED: an engine write under the id lands under
            // the HOST node of the foreign doc.
            let after = out.new_element(id, "after");
            let after_twin = arc
                .lock()
                .expect("seam lock")
                .host_node(after)
                .expect("the restored mirror built the twin");
            assert_eq!(kids(my).len(), 1);
            assert_eq!(nth(my, 0), after_twin);

            // The host moves the node into the twin tree: unlink from the
            // foreign doc first (its children list would otherwise keep a stale
            // pointer to a node the twin tree now owns), then add under `o`.
            xmlUnlinkNode(my);
            assert!((*fdoc).children.is_null());
            assert!(!xmlAddChild(o_twin, my).is_null());
            arc.lock().expect("seam lock").flush(&mut out);
            assert_eq!(out.get(id).parent, Some(o_id));
            assert!(out.children(o_id).contains(&id));
            assert_eq!(out.children(o_id).len(), 2);

            // SAFETY: the foreign doc is EMPTY now — freeing it releases nothing
            // the twin tree holds (`my` and the mirrored body moved under `o`).
            xmlFreeDoc(fdoc);
        }
        // SAFETY: terminal call — the run is over; every node is released with
        // the twin doc.
        unsafe {
            arc.lock().expect("seam lock").free();
        }
        drop(arc);
        drop(out);
    }

    /// The SAVE-TIME RECONCILIATION. An extension element writes into
    /// `ctxt->insert` (the twin) with libxml2 calls — a node the arena does not
    /// know about (`ext_element.c:5-9`'s `xmlNewChild` shape). The flush pulls it
    /// back into the arena result, so the save road serialises it: before the
    /// flush the twin pointer resolves to `None`, after it to the arena node the
    /// run's own result carries, under `o`. The arena only APPENDS, so the ids the
    /// run minted are untouched, and the twin gains no SECOND node.
    #[test]
    fn pin_the_flush_pulls_a_host_write_into_the_arena() {
        let _alone = crate::apply::tests::lock();
        let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><o><inner/></o></xsl:template>
</xsl:stylesheet>
"#;
        let (out, arc, twin) = run_seamed(xsl, "<r/>");
        let mut out = out.expect("the run succeeds");
        let o_id = out.children(out.root())[0];
        let arena_len_before = out.nodes.len();
        // SAFETY: the twin doc is alive until the seam is freed below.
        unsafe {
            let o_twin = (*twin).children;
            let hname = nul("wrapped");
            let hostmade = xmlNewChild(
                o_twin,
                core::ptr::null_mut(),
                hname.as_ptr().cast::<XmlChar>(),
                core::ptr::null(),
            );
            assert!(!hostmade.is_null());
            // Unmapped before the flush.
            assert_eq!(arc.lock().expect("seam lock").arena_node(hostmade), None);
            // THE flush: the twin is the source of truth — pull it back.
            arc.lock().expect("seam lock").flush(&mut out);
            // Now the arena carries it, under `o`, and the twin pointer resolves.
            let id = arc
                .lock()
                .expect("seam lock")
                .arena_node(hostmade)
                .expect("the flush pulled it back");
            assert_eq!(out.get(id).name, "wrapped");
            assert_eq!(out.get(id).kind, NodeKind::Element);
            assert!(out.children(o_id).contains(&id));
            // The arena only APPENDED: the run's own ids are untouched.
            assert!(id.node >= arena_len_before as u32);
            assert_eq!(arc.lock().expect("seam lock").host_node(id), Some(hostmade));
            // NO SECOND TWIN: `o` carries exactly the two children it had
            // (`inner` + the host's `wrapped`) — the flush touched the arena only.
            assert_eq!(kids(o_twin).len(), 2);
        }
        // SAFETY: terminal call — the run is over, nothing may touch the twin.
        unsafe {
            arc.lock().expect("seam lock").free();
        }
        drop(arc);
        drop(out);
    }

    /// A host write NESTED under an engine node is found by the descent
    /// into MAPPED nodes — the flush does not stop at the top level (an ext
    /// element's body lands under `insert`, which is itself an engine node).
    #[test]
    fn pin_the_flush_finds_a_host_write_nested_under_an_engine_node() {
        let _alone = crate::apply::tests::lock();
        let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><o><inner/></o></xsl:template>
</xsl:stylesheet>
"#;
        let (out, arc, _twin) = run_seamed(xsl, "<r/>");
        let mut out = out.expect("the run succeeds");
        let o_id = out.children(out.root())[0];
        let inner_id = out.children(o_id)[0];
        // SAFETY: the twin doc is alive until the seam is freed below.
        unsafe {
            let inner_twin = arc
                .lock()
                .expect("seam lock")
                .host_node(inner_id)
                .expect("inner has a twin");
            let hname = nul("deep");
            let hostmade = xmlNewChild(
                inner_twin,
                core::ptr::null_mut(),
                hname.as_ptr().cast::<XmlChar>(),
                core::ptr::null(),
            );
            assert!(!hostmade.is_null());
            assert_eq!(arc.lock().expect("seam lock").arena_node(hostmade), None);
            arc.lock().expect("seam lock").flush(&mut out);
            let id = arc
                .lock()
                .expect("seam lock")
                .arena_node(hostmade)
                .expect("the flush pulled it");
            assert_eq!(out.get(id).name, "deep");
            assert!(out.children(inner_id).contains(&id));
        }
        // SAFETY: terminal call — the run is over, nothing may touch the twin.
        unsafe {
            arc.lock().expect("seam lock").free();
        }
        drop(arc);
        drop(out);
    }

    /// The host builds a deep tree and calls from a thread with little stack.
    #[test]
    fn a_deep_host_write_comes_back_on_a_small_stack() {
        const DEPTH: usize = 20_000;
        let _alone = crate::apply::tests::lock();
        let xsl = r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><o/></xsl:template></xsl:stylesheet>"#;
        let (out, arc, twin) = run_seamed(xsl, "<r/>");
        let mut out = out.expect("the run succeeds");
        // SAFETY: the twin doc is alive until the seam is freed below.
        unsafe {
            let name = nul("deep");
            let name = name.as_ptr().cast::<XmlChar>();
            let mut at = (*twin).children;
            for _ in 0..DEPTH {
                at = xmlNewChild(at, core::ptr::null_mut(), name, core::ptr::null());
                assert!(!at.is_null());
            }
        }
        std::thread::scope(|scope| {
            let flush = || {
                // The first time everything is new, the second time everything is known.
                for _ in 0..2 {
                    // SAFETY: as above, and nobody else uses the document meanwhile.
                    unsafe { arc.lock().expect("seam lock").flush(&mut out) };
                }
            };
            let thread = std::thread::Builder::new().stack_size(256 * 1024);
            thread.spawn_scoped(scope, flush).unwrap().join().unwrap();
        });
        let mut at = out.children(out.root())[0];
        for _ in 0..DEPTH {
            assert_eq!(out.children(at).len(), 1);
            at = out.children(at)[0];
        }
        assert_eq!(out.get(at).name, "deep");
        // SAFETY: terminal call — the run is over, nothing may touch the twin.
        unsafe {
            arc.lock().expect("seam lock").free();
        }
    }

    /// With NO host writes (every ordinary run) the twin is a pure
    /// mirror — every node is mapped — so the flush mints NOTHING and the arena is
    /// byte-for-byte unchanged. This is the CLI/every-day road the flush must not
    /// disturb.
    #[test]
    fn pin_the_flush_is_a_no_op_on_a_pure_mirror() {
        let _alone = crate::apply::tests::lock();
        let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><o xmlns:p="urn:p" p:x="1">text<inner/>more</o></xsl:template>
</xsl:stylesheet>
"#;
        let (out, arc, twin) = run_seamed(xsl, "<r/>");
        let mut out = out.expect("the run succeeds");
        let arena_len_before = out.nodes.len();
        // SAFETY: the twin doc is alive until the seam is freed below.
        unsafe {
            // Every node is mapped: the walk descends and mints nothing.
            arc.lock().expect("seam lock").flush(&mut out);
            assert_eq!(out.nodes.len(), arena_len_before);
            // The twin is untouched — still the pure mirror of the arena.
            let o = (*twin).children;
            assert_eq!(kids(o).len(), 3);
        }
        // SAFETY: terminal call — the run is over, nothing may touch the twin.
        unsafe {
            arc.lock().expect("seam lock").free();
        }
        drop(arc);
        drop(out);
    }

    /// The STALE-POINTER guard, node by node: on a pure mirror every engine
    /// node's twin carries the arena's content, so the guard answers true; a
    /// twin the host REWROTE (an added attribute, changed text, a new name, a
    /// different kind) no longer matches — the shape the nested-extension
    /// hosts case reaches through a freed-and-reused address.
    #[test]
    fn pin_the_stale_pointer_guard_reads_the_twin_against_the_arena() {
        let _alone = crate::apply::tests::lock();
        let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><o>text<inner/><tail/></o></xsl:template>
</xsl:stylesheet>
"#;
        let (out, arc, twin) = run_seamed(xsl, "<r/>");
        let out = out.expect("the run succeeds");
        // SAFETY: the twin doc is alive until the seam is freed below.
        unsafe {
            let o_id = out.children(out.root())[0];
            let text_id = out.children(o_id)[0];
            let inner_id = out.children(o_id)[1];
            let tail_id = out.children(o_id)[2];
            let o_twin = (*twin).children;
            let text_twin = nth(o_twin, 0);
            let inner_twin = nth(o_twin, 1);
            let tail_twin = nth(o_twin, 2);
            // A pure mirror: every node matches its arena node.
            let seam = arc.lock().expect("seam lock");
            assert!(seam.twin_matches_arena(&out, o_twin, o_id));
            assert!(seam.twin_matches_arena(&out, text_twin, text_id));
            assert!(seam.twin_matches_arena(&out, inner_twin, inner_id));
            assert!(seam.twin_matches_arena(&out, tail_twin, tail_id));
            // A different KIND at the pointer is a mismatch (the type check).
            assert!(!seam.twin_matches_arena(&out, text_twin, o_id));
            drop(seam);
            // The host ADDS an attribute the arena does not carry.
            let aname = nul("x");
            let avalue = nul("9");
            xmlNewProp(
                o_twin,
                aname.as_ptr().cast::<XmlChar>(),
                avalue.as_ptr().cast::<XmlChar>(),
            );
            let seam = arc.lock().expect("seam lock");
            assert!(!seam.twin_matches_arena(&out, o_twin, o_id));
            drop(seam);
            // The host REWRITES the text: the content check fires.
            let content = nul("other");
            xmlNodeSetContent(text_twin, content.as_ptr().cast::<XmlChar>());
            let seam = arc.lock().expect("seam lock");
            assert!(!seam.twin_matches_arena(&out, text_twin, text_id));
            drop(seam);
            // The host RENAMES the element: the name check fires.
            let name = nul("z");
            xmlNodeSetName(o_twin, name.as_ptr().cast::<XmlChar>());
            let seam = arc.lock().expect("seam lock");
            assert!(!seam.twin_matches_arena(&out, o_twin, o_id));
        }
        // SAFETY: terminal call — the run is over, nothing may touch the twin.
        unsafe {
            arc.lock().expect("seam lock").free();
        }
        drop(arc);
        drop(out);
    }

    /// A host that frees its temporary parent and gets the same address for the next one
    /// must not have the body written under the first parent's arena node.
    #[test]
    fn pin_a_reused_parent_address_starts_empty() {
        let _alone = crate::apply::tests::lock();
        let mut out = Document::new();
        // SAFETY: the seam and its document live until the terminal `free`; the parent is
        // ours, and emptying it stands for the free and the new allocation.
        unsafe {
            let mut seam = Seam::new(out.xml_namespace(), None).expect("a seam");
            let name = nul("fake-parent");
            let parent = xmlNewDocNode(
                seam.doc(),
                core::ptr::null_mut(),
                name.as_ptr().cast::<XmlChar>(),
                core::ptr::null(),
            );
            let text = nul("old");
            let child = xmlNewDocText(seam.doc(), text.as_ptr().cast::<XmlChar>());
            xmlAddChild(parent, child);
            let first = seam.pull_back(&mut out, parent).expect("mapped");
            assert_eq!(out.children(first).len(), 1);
            assert_eq!(
                seam.pull_back(&mut out, parent),
                Some(first),
                "still the same node"
            );

            xmlUnlinkNode(child);
            xmlFreeNode(child);
            let second = seam.pull_back(&mut out, parent).expect("mapped again");
            assert_ne!(second, first);
            assert!(out.children(second).is_empty());

            xmlFreeNode(parent);
            seam.free();
        }
    }

    /// Set an element's text the way a language binding does: free the text nodes at its
    /// start, then put a new one there.
    unsafe fn set_text(elem: *mut XmlNode, text: &str) {
        // SAFETY: `elem` is a live twin element.
        unsafe {
            while !(*elem).children.is_null() && (*(*elem).children).type_ == XML_TEXT_NODE {
                let old = (*elem).children;
                xmlUnlinkNode(old);
                xmlFreeNode(old);
            }
            let text = nul(text);
            xmlAddChild(
                elem,
                xmlNewDocText((*elem).doc, text.as_ptr().cast::<XmlChar>()),
            );
        }
    }

    /// The engine's text goes behind the host's, not into the node the host freed, and
    /// an attribute the host removed is really gone.
    #[test]
    fn pin_the_insert_follows_what_the_host_changed() {
        let _alone = crate::apply::tests::lock();
        let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><o p="1">text</o></xsl:template>
</xsl:stylesheet>
"#;
        let (out, arc, twin) = run_seamed(xsl, "<r/>");
        let mut out = out.expect("the run succeeds");
        let o = out.children(out.root())[0];
        let mut seam = arc.lock().expect("seam lock");
        // SAFETY: the twin is alive until the terminal `free`; the run is over, so this
        // test is the only writer.
        unsafe {
            let o_twin = (*twin).children;
            let before = out.nodes.len();
            seam.sync_insert(&mut out, o);
            assert_eq!(out.nodes.len(), before, "nothing changed, nothing done");

            let old_text = out.children(o)[0];
            set_text(o_twin, "mine");
            seam.sync_insert(&mut out, o);
            let last = *out.children(o).last().expect("a text");
            assert_ne!(last, old_text);
            assert_eq!(out.get(last).value.as_deref(), Some("mine"));
            assert_eq!(seam.host_node(last), Some((*o_twin).children));

            // An element behind the text: new text must not join the old one.
            let e = xmlNewDocNode(
                twin,
                core::ptr::null_mut(),
                nul("e").as_ptr().cast(),
                core::ptr::null(),
            );
            xmlAddChild(o_twin, e);
            seam.sync_insert(&mut out, o);
            let last = *out.children(o).last().expect("an element");
            assert_eq!(seam.host_node(last), Some(e));

            // Everything removed.
            while !(*o_twin).children.is_null() {
                let kid = (*o_twin).children;
                xmlUnlinkNode(kid);
                xmlFreeNode(kid);
            }
            seam.sync_insert(&mut out, o);
            assert!(out.children(o).is_empty());

            xmlNewProp(o_twin, nul("q").as_ptr().cast(), nul("2").as_ptr().cast());
            seam.sync_insert(&mut out, o);
            let names: Vec<&str> = out
                .get(o)
                .attrs
                .iter()
                .map(|a| out.get(*a).name.as_str())
                .collect();
            assert_eq!(names, ["p", "q"]);
            seam.free();
        }
    }

    /// A seam made late has the same twin as one that watched from the start, and a node
    /// outside the tree gets a twin when the engine writes under it.
    #[test]
    fn pin_a_late_seam_copies_what_is_there() {
        let _alone = crate::apply::tests::lock();
        let mut doc = Document::with_doc(3);
        let root = doc.root();
        let o = doc.new_element(root, "o");
        let ns = doc.add_namespace(o, "p", "urn:p");
        doc.set_namespace(o, Some(ns));
        doc.set_ns_attribute_opt(o, "a", Some("1"), Some(ns));
        let t = doc.push_raw(o, NodeKind::Text, "", Some("text"));
        let fake = doc.new_element(root, "fake");
        doc.unlink(fake);
        let inner = doc.new_element(fake, "inner");
        // SAFETY: the seam owns the twin until the terminal `free`.
        unsafe {
            let mut seam = Seam::over(&doc).expect("a seam");
            let o_twin = (*seam.doc()).children;
            assert_eq!(seam.host_node(o), Some(o_twin));
            assert_eq!(seam.host_node(t), Some((*o_twin).children));
            assert_eq!(cstr((*(*o_twin).ns).href).as_deref(), Some("urn:p"));
            assert_eq!((*(*o_twin).properties).ns, (*o_twin).ns);
            assert!(seam.host_node(inner).is_none());
            seam.adopt(&doc, inner);
            let inner_twin = seam.host_node(inner).expect("adopted");
            assert_eq!(seam.host_node(fake), Some((*inner_twin).parent));
            assert!((*(*inner_twin).parent).parent.is_null(), "still in no tree");
            let before = doc.nodes.len();
            seam.flush(&mut doc);
            assert_eq!(doc.nodes.len(), before, "nothing changed, nothing done");
            seam.free();
        }
    }

    /// A sleeping twin stays empty until somebody wants to see it, and follows every change from then on.
    #[test]
    fn a_sleeping_twin_is_filled_when_it_wakes() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: the seam is freed after the last use of the twin.
        unsafe {
            let arc = Arc::new(Mutex::new(
                Seam::new(hidden_xml_ns(), None).expect("a seam"),
            ));
            arc.lock().expect("seam lock").sleep();
            let twin = arc.lock().expect("seam lock").doc();
            let mut doc = Document::new();
            doc.set_mirror(Some(Arc::new(Mutex::new(SeamHook::new(Arc::clone(&arc))))));
            let root = doc.root();
            let o = doc.new_element(root, "o");
            doc.set_attribute(o, "a", "1");
            assert!((*twin).children.is_null(), "nobody has looked");
            arc.lock().expect("seam lock").wake(&doc);
            doc.new_element(o, "later");
            arc.lock().expect("seam lock").wake(&doc);
            let o_twin = (*twin).children;
            assert!((*o_twin).next.is_null(), "filled once");
            assert_eq!(cstr((*(*o_twin).properties).name).as_deref(), Some("a"));
            assert_eq!(cstr((*(*o_twin).children).name).as_deref(), Some("later"));
            doc.take_mirror();
            arc.lock().expect("seam lock").free();
        }
    }

    /// The flush drops what the host removed even when nothing is left.
    #[test]
    fn pin_the_flush_empties_an_element_the_host_emptied() {
        let _alone = crate::apply::tests::lock();
        let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><o><p/></o></xsl:template>
</xsl:stylesheet>
"#;
        let (out, arc, twin) = run_seamed(xsl, "<r/>");
        let mut out = out.expect("the run succeeds");
        let o = out.children(out.root())[0];
        // SAFETY: as above.
        unsafe {
            let p = (*(*twin).children).children;
            xmlUnlinkNode(p);
            xmlFreeNode(p);
            let mut seam = arc.lock().expect("seam lock");
            seam.flush(&mut out);
            assert!(out.children(o).is_empty());
            seam.free();
        }
    }

    /// A MAPPED twin the host REWROTE is pulled FRESH at the flush, not mapped
    /// stale: the arena carries the twin's CURRENT content (the flush's
    /// source-of-truth rule) and the engine's original node drops out of the
    /// children list. The nested-extension hosts case is this shape reached
    /// through a freed-and-reused address.
    #[test]
    fn pin_the_flush_pulls_a_rewritten_twin_fresh() {
        let _alone = crate::apply::tests::lock();
        let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><o p="1">text</o></xsl:template>
</xsl:stylesheet>
"#;
        let (out, arc, twin) = run_seamed(xsl, "<r/>");
        let mut out = out.expect("the run succeeds");
        let o_id = out.children(out.root())[0];
        let len_before = out.nodes.len();
        // SAFETY: the twin doc is alive until the seam is freed below.
        unsafe {
            let o_twin = (*twin).children;
            // The host writes a second attribute onto the engine's twin.
            let aname = nul("q");
            let avalue = nul("2");
            xmlNewProp(
                o_twin,
                aname.as_ptr().cast::<XmlChar>(),
                avalue.as_ptr().cast::<XmlChar>(),
            );
            arc.lock().expect("seam lock").flush(&mut out);
            // The flush minted a fresh node under the root: the stale id is out
            // of the children list, and the fresh one carries BOTH attributes.
            let new_id = arc
                .lock()
                .expect("seam lock")
                .arena_node(o_twin)
                .expect("the flush pulled the rewritten twin fresh");
            assert_ne!(new_id, o_id);
            assert!(out.nodes.len() > len_before);
            assert_eq!(out.children(out.root()).to_vec(), vec![new_id]);
            let attrs: Vec<(String, Option<String>)> = out
                .get(new_id)
                .attrs
                .iter()
                .map(|a| {
                    let n = out.get(*a);
                    (n.name.clone(), n.value.clone())
                })
                .collect();
            assert_eq!(
                attrs,
                vec![
                    ("p".to_string(), Some("1".to_string())),
                    ("q".to_string(), Some("2".to_string())),
                ]
            );
        }
        // SAFETY: terminal call — the run is over, nothing may touch the twin.
        unsafe {
            arc.lock().expect("seam lock").free();
        }
        drop(arc);
        drop(out);
    }
}
