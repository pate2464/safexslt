//! A document as the XPath engine and the pattern matcher see it.

use super::*;

/// XPath engine bridge: the arena implements the xpath crate's
/// [`Tree`] trait, so the evaluator can walk a parsed document directly.
/// [`NodeId`] IS the xpath crate's `NodeRef`, so the handles pass
/// straight through (the xpath crate stays independent of safexslt;
/// the impl lives on this side).
///
/// `id_element` returns the attribute's PARENT element: libxml2's `xmlGetID`
/// (valid.c:2419) returns the attribute node and `xmlXPathGetElementsByIds`
/// (xpath.c:8567-8574) takes `attr->parent` — matching [`Tree::id_element`]'s
/// contract (D4).
impl Tree for Document {
    fn doc_id(&self) -> DocId {
        self.doc_id
    }

    fn is_in_html(&self, _n: NodeRef) -> bool {
        self.is_html
    }

    fn kind(&self, n: NodeRef) -> Kind {
        match self.get(n).kind {
            NodeKind::Root => Kind::Root,
            NodeKind::Element => Kind::Element,
            NodeKind::Attribute => Kind::Attribute,
            NodeKind::Text => Kind::Text,
            NodeKind::Namespace => Kind::Namespace,
            NodeKind::Pi => Kind::Pi,
            NodeKind::Comment => Kind::Comment,
            // No XPath node test matches EntityRef (node() omits it, xpath.c
            // :12250-12272), so it never enters a node-set — the mapping only
            // has to exist for the exhaustive match.
            NodeKind::EntityRef => Kind::EntityRef,
        }
    }

    fn name(&self, n: NodeRef) -> String {
        self.get(n).name.clone()
    }

    /// The arena's stored name compared in place — the node tests ask per
    /// visited node, where the trait default's `name()` clones a String on
    /// every comparison.
    fn name_eq(&self, n: NodeRef, name: &str) -> bool {
        self.get(n).name == name
    }

    fn same_name(&self, a: NodeRef, b: NodeRef) -> bool {
        self.get(a).name == self.get(b).name
    }

    fn string_value(&self, n: NodeRef) -> String {
        Document::string_value(self, n)
    }

    fn is_bound_to(&self, n: NodeRef, uri: &str) -> bool {
        self.get(n).ns.is_some_and(|ns| {
            debug_assert_eq!(ns.doc, self.doc_id, "a binding of another document");
            self.get(ns).value.as_deref().unwrap_or("") == uri
        })
    }

    fn in_tree_of(&self, _n: NodeRef, f: &mut dyn FnMut(&dyn Tree)) {
        f(self);
    }

    /// The raw content: the node's `value` verbatim — a PI's `None`
    /// (`<?target?>`) vs `Some("")` (`<?target ?>`), and an ATTRIBUTE's `None`
    /// (NO text child — a valueless HTML attribute) vs `Some(v)`. The serializer
    /// and `xsl:copy` need the distinction.
    fn node_content(&self, n: NodeRef) -> Option<String> {
        self.get(n).value.clone()
    }

    fn root(&self) -> NodeRef {
        Document::root(self)
    }

    fn attribute_of_value(&self) -> Option<NodeRef> {
        self.value_of
    }

    fn xml_namespace(&self) -> NodeRef {
        Document::xml_namespace(self)
    }

    fn parent(&self, n: NodeRef) -> Option<NodeRef> {
        Document::parent(self, n)
    }

    fn children(&self, n: NodeRef) -> Vec<NodeRef> {
        Document::children(self, n).to_vec()
    }

    fn attributes(&self, n: NodeRef) -> Vec<NodeRef> {
        Document::attributes(self, n).to_vec()
    }

    fn attribute(&self, n: NodeRef, index: usize) -> Option<NodeRef> {
        Document::attributes(self, n).get(index).copied()
    }

    fn ns_defs(&self, n: NodeRef) -> Vec<NodeRef> {
        Document::namespace_declarations(self, n).to_vec()
    }

    fn ns_binding(&self, n: NodeRef) -> Option<NodeRef> {
        self.get(n).ns
    }

    fn namespace_name(&self, ns: NodeRef) -> Option<String> {
        self.get(ns).value.clone()
    }

    fn line(&self, n: NodeRef) -> u32 {
        self.get(n).line
    }

    fn is_cdata(&self, n: NodeRef) -> bool {
        self.get(n).cdata
    }

    fn is_unescaped(&self, n: NodeRef) -> bool {
        self.get(n).noenc
    }

    fn next_sibling(&self, n: NodeRef) -> Option<NodeRef> {
        Document::next_sibling(self, n)
    }

    /// The arena's previous-sibling link in place — the trait default scans
    /// AND copies the parent's children list per call (numbers.rs' and
    /// exslt's preceding walks ask per step), where libxml2 reads
    /// `node->_prev` (xpath.c:8153, :8257).
    fn prev_sibling(&self, n: NodeRef) -> Option<NodeRef> {
        Document::prev_sibling(self, n)
    }

    /// The child position from the arena's slice in place — the node-order
    /// comparison asks per comparison, where the trait default's `children()`
    /// would copy the whole list every time.
    fn child_index(&self, parent: NodeRef, child: NodeRef) -> Option<usize> {
        self.get(parent).children.iter().position(|&c| c == child)
    }

    /// Both ends of the arena's child slice, in place — the axis walks ask
    /// per step (the first child: `node->children`, xpath.c:7638/:7831; the
    /// last: the preceding descent, :8257), where the trait default's
    /// `children()` copies the whole list every time.
    fn first_child(&self, n: NodeRef) -> Option<NodeRef> {
        Document::first_child(self, n)
    }

    fn last_child(&self, n: NodeRef) -> Option<NodeRef> {
        self.get(n).children.last().copied()
    }

    /// The arena index as the document-order number — the stamp
    /// `xmlXPathOrderDocElems` gives libxml2's elements (xpath.c:3237) — while
    /// the document's arena IS document order; None once a road that re-orders
    /// or inserts out of place has run (see [`Document::arena_in_doc_order`]).
    fn docord(&self, n: NodeRef) -> Option<u32> {
        if self.arena_in_doc_order && !self.is_entity_copy(n) {
            Some(n.node)
        } else {
            None
        }
    }

    fn elements_named(&self, name: &str) -> Option<&[u32]> {
        self.listed_elements(name)
    }

    fn is_numbered(&self, n: NodeRef) -> bool {
        self.numbered && !self.is_entity_copy(n)
    }

    fn id_element(&self, value: &str) -> Option<NodeRef> {
        self.get_id(value)
            .and_then(|attr| Document::parent(self, attr))
    }
}
