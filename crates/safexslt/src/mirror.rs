//! The RESULT-TREE seam: an optional observer that mirrors
//! every mutation of a [`crate::tree::Document`]'s result tree.
//!
//! WHY IT EXISTS. libxslt's result tree is ONE libxml2 tree the whole run:
//! `ext_element.c:5-9` shows a host extension element writing into `ctxt->insert`
//! with libxml2 calls (`xmlNewChild(old = c->insert, ...)`) and then calling
//! `xsltApplyOneTemplate`, which writes into that SAME node. An arena result
//! alone cannot serve that — the host's writes are invisible to it — and a
//! libxml2 result alone is the REJECTED alternative (rewriting the runtime's
//! result building, runtime.rs, to target libxml2 directly). The chosen shape: the arena result
//! stays the live tree the engine writes, and every
//! mutation is MIRRORED into a libxml2 document through this observer, so the
//! host's `ctxt->insert` can be a real libxml2 node while the engine keeps
//! writing the arena tree. At save time the libxml2 result is pulled back into
//! the arena and serialized with the VERIFIED serializer, so a host mutation
//! between apply and save is visible and the byte-exact serializer is untouched.
//!
//! The hook is `Option`-guarded: every document the CLI builds carries `None`
//! (the input, the stylesheet, the fragments), so a mutation costs one Option
//! branch and nothing else. Only the capi run attaches a mirror, through
//! [`crate::runtime::apply_stylesheet_with_opts`].
//!
//! THE HOOK SURFACE is EXACTLY the mutators the result tree uses
//! (verified against runtime.rs's `output.borrow_mut()` sites): the push family
//! (after the kind's flags are set — `noenc`/`cdata`/`interned` ride on the
//! node when [`ResultMirror::node_created`] fires), the text MERGE paths
//! ([`ResultMirror::text_appended`]), attribute creation and the
//! `xmlSetNsProp` duplicate-update path, namespace-declaration creation and the
//! element's namespace binding, and [`crate::tree::Document::unlink`] (the
//! `func:function` "fake" node: created under the root, then detached —
//! runtime.rs:7111-7116). [`crate::tree::Document::append_child`],
//! [`replace_with`], [`move_namespace`] and [`prepend_element`] are NOT hooked:
//! the result tree never uses them today (compile.rs's preprocessing,
//! xinclude.rs and serialize.rs's html meta are the only callers, and they run
//! on the stylesheet/input/serializer trees). If a future path ever mutates the
//! RESULT tree through one of them, the seam must be extended here FIRST —
//! otherwise the mirror silently diverges.
//!
//! The hooks fire AFTER the arena mutation they describe, so the node passed to
//! [`ResultMirror::node_created`] is already complete (parent set, flags set,
//! value set) — the mirror implementation only has to translate.
//!
//! The capi side implements this trait with libxml2 calls and
//! keeps an arena NodeId ↔ libxml2-node table both ways; a host-created insert
//! node is mapped back to an arena node on demand (an in-place pull-back that
//! PRESERVES existing arena ids — the suspended walk's ids must stay valid).

use std::sync::{Arc, Mutex};

use crate::tree::{Document, Node, NodeId};

/// One observer slot, shared by both ends: the run's output [`Document`] holds
/// one clone of the [`Arc`] and the attacher (the capi) keeps the
/// other. [`Mutex`] because the trait's methods take `&mut self` AND the slot
/// must ride through [`crate::tree::Document`]'s `Send` requirement (the engine
/// run moves on the deep-stack worker, lib.rs:761 — and a `RefCell` is never
/// `Sync`, so `Arc<RefCell<..>>` is not `Send`). `Mutex<T>: Send + Sync` needs
/// only `T: Send`, so the object type is `dyn ResultMirror + Send`.
pub type MirrorHandle = Arc<Mutex<dyn ResultMirror + Send>>;

/// The result-tree observer. Every method mirrors ONE arena mutation;
/// the arguments carry everything the mutation recorded, so an implementation
/// never has to re-read the arena. Implementations live in `safexslt-capi`
/// (libxml2 calls) and in the unit tests below (a recorder) — safexslt itself
/// never calls libxml2.
///
/// Ordering: the hooks fire in the order the engine performed the mutations,
/// so replaying the event stream rebuilds the result tree exactly.
pub trait ResultMirror {
    /// A child node (element, text, comment, PI, entity reference) was created
    /// under `parent` and appended; `id` is the created node's OWN handle
    /// (the mirror's tables are keyed by it, and an implementation
    /// cannot derive it from the other arguments). `node` is complete: parent
    /// set, kind's flags (`noenc`, `cdata`) and value set. Fires from the push
    /// family — [`crate::tree::Document::push_raw`], [`new_element`],
    /// [`push_comment_opt`], [`push_pi`], [`push_entity_ref`] — and from the
    /// FRESH branches of the two text builders (whose merge branches fire
    /// [`Self::text_appended`] instead).
    fn node_created(&mut self, parent: NodeId, id: NodeId, node: &Node);

    /// Character data was APPENDED to the existing text node `id` (the merge
    /// branch of [`crate::tree::Document::push_text_marked`] /
    /// [`push_text_result`] — libxslt's `xmlStrncatNew` / `xmlNodeAddContent`
    /// shape: the node keeps its identity, its marker and its position; only
    /// the content grows).
    fn text_appended(&mut self, id: NodeId, text: &str);

    /// An attribute node was created on `elem` (the fresh branch of
    /// [`crate::tree::Document::set_attribute_opt`], covering `set_attribute`
    /// and `set_ns_attribute_opt`). `attr` is the created attribute's handle
    /// (the mirror's tables are keyed by it); `node` is complete
    /// (parent = `elem`, value set, `None` for a valueless attribute). The
    /// namespace BINDING is a separate event — [`Self::namespace_bound`] —
    /// because the engine binds it as its own step (`set_namespace`).
    fn attribute_created(&mut self, elem: NodeId, attr: NodeId, node: &Node);

    /// An existing attribute's value and namespace binding were updated IN
    /// PLACE (the duplicate branch of [`crate::tree::Document::
    /// set_ns_attribute_opt`], libxslt's `xmlSetNsProp` re-use path,
    /// tree.c:6573-6600): the node keeps its identity, the value and binding
    /// are replaced.
    fn attribute_updated(&mut self, attr: NodeId, value: Option<&str>, ns: Option<NodeId>);

    /// A namespace DECLARATION (`xmlns:prefix="href"`, prefix "" = the default
    /// namespace) was added to `elem` ( [`crate::tree::Document::
    /// add_namespace`]). `ns` is the declaration's handle (the mirror's
    /// tables are keyed by it); `node` is the declaration node: `name` is the
    /// prefix, `value` the href.
    fn namespace_created(&mut self, elem: NodeId, ns: NodeId, node: &Node);

    /// A node's NAME BINDING was set or cleared ( [`crate::tree::Document::
    /// set_namespace`]): `ns` is the declaration node the name resolves to,
    /// `None` = no namespace. libxml2's `node->ns` write — the element's prefix
    /// resolution, not a declaration.
    fn namespace_bound(&mut self, node: NodeId, ns: Option<NodeId>);

    /// A node was DETACHED from its parent's children list ( [`crate::tree::
    /// Document::unlink`], libxml2 `xmlUnlinkNode`, tree.c:5338). Fires only
    /// when the node actually had a parent — the no-op arm (already detached)
    /// changes nothing and fires nothing.
    fn node_detached(&mut self, node: NodeId);

    /// The body of a document of its own is complete (a variable's tree, an attribute's
    /// text, a second result document) and the engine is about to read `doc`. The mirror
    /// is detached already: the implementation brings in what host code changed and
    /// releases what it holds. The main result never fires this.
    fn document_finished(&mut self, _doc: &mut Document) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile::Stylesheet;
    use crate::parse::XSLT_PARSE_OPTIONS;
    use crate::parse::parse;
    use crate::runtime::apply_stylesheet_with_opts;
    use crate::tree::NodeKind;
    use crate::{Limits, SecurityPrefs};

    /// Records every event as a readable line; the assertions below pin the
    /// SEQUENCE, so a mutation that stops firing a hook (or fires a second one)
    /// fails here. The log is a SHARED `Arc<Mutex<Vec<String>>>`: the handle
    /// end erases the recorder to `dyn ResultMirror`, so the concrete type is
    /// unreachable through it — the shared log is the readable end.
    #[derive(Default)]
    struct Recorder {
        events: Arc<Mutex<Vec<String>>>,
    }

    impl Recorder {
        fn record(&self, line: String) {
            self.events.lock().expect("recorder log lock").push(line);
        }
    }

    /// A recorder + its handle + its readable log.
    fn recorder() -> (MirrorHandle, Arc<Mutex<Vec<String>>>) {
        let rec = Recorder::default();
        let log = Arc::clone(&rec.events);
        // Coercion Arc<Mutex<Recorder>> → Arc<Mutex<dyn ResultMirror + Send>>;
        // Recorder is Send (an Arc<Mutex<Vec<String>>> is).
        let handle: MirrorHandle = Arc::new(Mutex::new(rec));
        (handle, log)
    }

    fn events_of(log: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
        log.lock().expect("recorder log lock").clone()
    }

    impl ResultMirror for Recorder {
        // The created-node handle (`_id`) is NOT recorded: the expected event
        // vectors below pin the SEQUENCE and the arena state, and the seam's
        // end-to-end tests pin the ids through the twin tables.
        fn node_created(&mut self, parent: NodeId, _id: NodeId, node: &Node) {
            self.record(format!(
                "created {:?} {:?} parent={} value={:?} noenc={} cdata={}",
                node.kind, node.name, parent.node, node.value, node.noenc, node.cdata
            ));
        }
        fn text_appended(&mut self, id: NodeId, text: &str) {
            self.record(format!("appended {} {:?}", id.node, text));
        }
        fn attribute_created(&mut self, elem: NodeId, _attr: NodeId, node: &Node) {
            self.record(format!(
                "attr {}={} parent={}",
                node.name,
                node.value.as_deref().unwrap_or("<none>"),
                elem.node
            ));
        }
        fn attribute_updated(&mut self, attr: NodeId, value: Option<&str>, ns: Option<NodeId>) {
            self.record(format!(
                "attr-update {}={} ns={}",
                attr.node,
                value.unwrap_or("<none>"),
                ns.map(|n| n.node).unwrap_or(u32::MAX)
            ));
        }
        fn namespace_created(&mut self, elem: NodeId, _ns: NodeId, node: &Node) {
            self.record(format!(
                "ns {}={} parent={}",
                node.name,
                node.value.as_deref().unwrap_or(""),
                elem.node
            ));
        }
        fn namespace_bound(&mut self, node: NodeId, ns: Option<NodeId>) {
            self.record(format!(
                "bound {} ns={}",
                node.node,
                ns.map(|n| n.node).unwrap_or(u32::MAX)
            ));
        }
        fn node_detached(&mut self, node: NodeId) {
            self.record(format!("detached {}", node.node));
        }
    }

    fn run_with_mirror(xsl: &str, xml: &str, handle: MirrorHandle) -> Document {
        let style_doc = parse(xsl.as_bytes()).unwrap();
        let style = Stylesheet::compile(style_doc).unwrap();
        let mut src = parse(xml.as_bytes()).unwrap();
        apply_stylesheet_with_opts(
            &style,
            &mut src,
            &[],
            Limits::default(),
            None,
            XSLT_PARSE_OPTIONS,
            false,
            &SecurityPrefs::default(),
            Some(handle),
            // The mirror tests carry no live-context channel.
            None,
            // Nor a host-extension hook.
            None,
            // Nor a host-extension lookup hook.
            None,
            // Nor a security hook.
            None,
            // Nor the host-function hooks.
            None,
            None,
            // Nor a host document loader.
            None,
            // Nor the EXSLT registration hook.
            None,
        )
        .unwrap()
    }

    /// The hook surface, mutator by mutator: every event fires exactly once,
    /// with the arena state the mutation left behind. Node indices: root=0,
    /// the hidden xml ns=1, then the arena grows by one per created node
    /// (attributes and namespace declarations count too).
    #[test]
    fn every_result_mutator_fires_its_hook() {
        let (handle, log) = recorder();
        let mut doc = Document::new();
        doc.set_mirror(Some(Arc::clone(&handle)));
        let root = doc.root();

        // Elements: o=2, inner=3.
        let o = doc.new_element(root, "o");
        let _inner = doc.new_element(o, "inner");
        // Text: fresh a=4, merge "b" into 4; marked <raw>=5 (plain vs marked do
        // not merge), merge <more> into 5; plain=6; cdata cd=7, merge dx into 7.
        doc.push_text_result(o, "a", false, false, false);
        doc.push_text_result(o, "b", false, false, false);
        doc.push_text_marked(o, "<raw>", true);
        doc.push_text_marked(o, "<more>", true);
        doc.push_text(o, "plain");
        doc.push_text_result(o, "cd", false, true, false);
        doc.push_text_result(o, "dx", false, true, false);
        // Comment c=8, the NULL-content comment=9, PI target=10, PI bare=11,
        // entity ent=12, raw push=13.
        doc.push_comment(o, "c");
        doc.push_comment_opt(o, None);
        doc.push_pi(o, "target", Some("content"));
        doc.push_pi(o, "bare", None);
        doc.push_entity_ref(o, "ent");
        doc.push_raw(o, NodeKind::Text, "", Some("raw"));
        // Attributes: av=14, valueless empty=15, decl p=16, p:x=17 (fresh,
        // then the set_ns_prop duplicate UPDATE), the binding, and the
        // func:function "fake" shape (created under the root, then detached).
        doc.set_attribute(o, "av", "1");
        doc.set_attribute_opt(o, "empty", None);
        let ns_decl = doc.add_namespace(o, "p", "urn:p");
        doc.set_ns_attribute(o, "p:x", "2", Some(ns_decl));
        doc.set_ns_attribute(o, "p:x", "3", Some(ns_decl));
        doc.set_namespace(o, Some(ns_decl));
        let fake = doc.new_element(root, "fake");
        doc.unlink(fake);

        assert_eq!(
            events_of(&log),
            vec![
                "created Element \"o\" parent=0 value=None noenc=false cdata=false",
                "created Element \"inner\" parent=2 value=None noenc=false cdata=false",
                "created Text \"\" parent=2 value=Some(\"a\") noenc=false cdata=false",
                "appended 4 \"b\"",
                "created Text \"\" parent=2 value=Some(\"<raw>\") noenc=true cdata=false",
                "appended 5 \"<more>\"",
                "created Text \"\" parent=2 value=Some(\"plain\") noenc=false cdata=false",
                "created Text \"\" parent=2 value=Some(\"cd\") noenc=false cdata=true",
                "appended 7 \"dx\"",
                "created Comment \"\" parent=2 value=Some(\"c\") noenc=false cdata=false",
                "created Comment \"\" parent=2 value=None noenc=false cdata=false",
                "created Pi \"target\" parent=2 value=Some(\"content\") noenc=false cdata=false",
                "created Pi \"bare\" parent=2 value=None noenc=false cdata=false",
                "created EntityRef \"ent\" parent=2 value=None noenc=false cdata=false",
                "created Text \"\" parent=2 value=Some(\"raw\") noenc=false cdata=false",
                "attr av=1 parent=2",
                "attr empty=<none> parent=2",
                "ns p=urn:p parent=2",
                "attr p:x=2 parent=2",
                "bound 17 ns=16",
                "attr-update 17=3 ns=16",
                "bound 2 ns=16",
                "created Element \"fake\" parent=0 value=None noenc=false cdata=false",
                "detached 18",
            ]
        );
    }

    /// End to end: a run with a mirror attached records the result tree as it
    /// is built — the event stream a libxml2 mirror implementation
    /// replays — and the tree the engine built is the one the events describe.
    #[test]
    fn a_run_records_its_result_tree() {
        let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><o><xsl:attribute name="av">1</xsl:attribute>text<xsl:comment>c</xsl:comment></o></xsl:template>
</xsl:stylesheet>
"#;
        let (handle, log) = recorder();
        let out = run_with_mirror(xsl, "<r/>", Arc::clone(&handle));
        // The engine binds the unprefixed attribute to NO namespace right
        // after creating it (runtime.rs's xsl:attribute road: set_attribute +
        // set_namespace(a, None) — libxml2's xmlSetNsProp(attr, NULL, ...)
        // shape), so the binding fires as its own event (u32::MAX = None).
        assert_eq!(
            events_of(&log),
            vec![
                "created Element \"o\" parent=0 value=None noenc=false cdata=false",
                "attr av=1 parent=2",
                "bound 3 ns=4294967295",
                "created Text \"\" parent=2 value=Some(\"text\") noenc=false cdata=false",
                "created Comment \"\" parent=2 value=Some(\"c\") noenc=false cdata=false",
            ]
        );
        // The tree itself: root → o, one attribute, text + comment children.
        let root = out.root();
        let kids = out.children(root).to_vec();
        assert_eq!(kids.len(), 1);
        assert_eq!(out.get(kids[0]).name, "o");
        assert_eq!(out.get(kids[0]).attrs.len(), 1);
        assert_eq!(out.get(out.get(kids[0]).attrs[0]).name, "av");
        let o_kids = out.children(kids[0]).to_vec();
        assert_eq!(o_kids.len(), 2);
        assert_eq!(out.get(o_kids[0]).kind, NodeKind::Text);
        assert_eq!(out.get(o_kids[0]).value.as_deref(), Some("text"));
        assert_eq!(out.get(o_kids[1]).kind, NodeKind::Comment);
    }

    /// The pull-back's road. The capi pull-back builds arena
    /// nodes for a twin subtree the HOST already created in libxml2, and the seam
    /// must NOT build a SECOND twin for them — so the observer is detached for
    /// the duration of that build. `take_mirror` hands the slot back (nothing
    /// fires inside the window) and `put_mirror` restores it; the arena only ever
    /// APPENDS, so the suspended walk's ids stay valid across the window.
    #[test]
    fn take_mirror_detaches_the_observer_and_put_mirror_restores_it() {
        let (handle, log) = recorder();
        let mut doc = Document::new();
        doc.set_mirror(Some(Arc::clone(&handle)));
        let root = doc.root();
        doc.new_element(root, "before");
        assert_eq!(events_of(&log).len(), 1);

        // The pull-back's window: detached, so the builders fire NOTHING.
        let mirror = doc.take_mirror();
        assert!(mirror.is_some());
        let hostmade = doc.new_element(root, "hostmade");
        let text = doc.push_text(hostmade, "t");
        doc.set_attribute(hostmade, "av", "1");
        let decl = doc.add_namespace(hostmade, "p", "urn:p");
        doc.set_namespace(hostmade, Some(decl));
        doc.unlink(text);
        assert_eq!(
            events_of(&log).len(),
            1,
            "the detached window fires no hook at all"
        );

        // Restored: the next mutation fires again, and the window's nodes are
        // still in the arena at the ids it gave them (APPEND only).
        doc.put_mirror(mirror);
        doc.new_element(root, "after");
        assert_eq!(events_of(&log).len(), 2);
        // root's children: before=2, hostmade=3, after=7 (the window appended
        // 3,4,5,6 — attr and decl nodes count — and 7 is the restored mutation).
        let kids: Vec<u32> = doc.children(root).iter().map(|c| c.node).collect();
        assert_eq!(kids, vec![2, 3, 7]);
        assert_eq!(doc.get(hostmade).name, "hostmade");
        assert_eq!(doc.get(text).parent, None);
        assert_eq!(doc.get(hostmade).attrs.len(), 1);
    }

    /// [`Document::reset`] reclaims a fragment slot but keeps the mirror —
    /// the seam's observer must survive the slot it is attached to.
    #[test]
    fn reset_keeps_the_mirror() {
        let (handle, log) = recorder();
        let mut doc = Document::new();
        doc.set_mirror(Some(Arc::clone(&handle)));
        doc.new_element(doc.root(), "x");
        assert_eq!(events_of(&log).len(), 1);
        doc.reset();
        assert!(doc.mirror.is_some());
        doc.new_element(doc.root(), "y");
        // The mirror survived the reset: the second creation still fires.
        assert_eq!(events_of(&log).len(), 2);
    }
}
