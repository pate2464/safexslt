//! Copies of a subtree in its own document (`xmlDocCopyNode`, tree.c:4350).

use super::*;

impl Document {
    /// Append a copy of `source`, which is not a text, to the children of `parent`. Every name in
    /// it that is bound to a namespace has to find the declaration in the subtree itself.
    pub(crate) fn copy_within(&mut self, source: NodeId, parent: NodeId) -> NodeId {
        self.copy_node_within(source, parent, &mut Vec::new())
    }

    /// Copies of these nodes that belong to an entity. Their parent is a node that XPath does not see, and from there the
    /// way goes up to the document, but the document doesn't have it as a child.
    pub(crate) fn copy_for_entity(&mut self, sources: &[NodeId]) -> Vec<NodeId> {
        let first = self.nodes.len() as u32;
        let entity = NodeId::new(self.doc_id, first);
        let root = Some(self.root());
        self.nodes.push(make(NodeKind::EntityRef, "", None, root));
        for &source in sources {
            self.copy_within(source, entity);
        }
        self.entity_copies.push(first..self.nodes.len() as u32);
        self.children(entity).to_vec()
    }

    /// Does the node belong to an entity, and not to the tree?
    pub(super) fn is_entity_copy(&self, node: NodeId) -> bool {
        self.entity_copies
            .iter()
            .any(|range| range.contains(&node.node))
    }

    /// `declared` pairs the declarations around `source` with their copies.
    fn copy_node_within(
        &mut self,
        source: NodeId,
        parent: NodeId,
        declared: &mut Vec<(NodeId, NodeId)>,
    ) -> NodeId {
        let node = self.get(source).clone();
        let content = node.value.as_deref();
        match node.kind {
            NodeKind::Element => {}
            NodeKind::Comment => return self.push_comment_opt(parent, content),
            NodeKind::Pi => return self.push_pi(parent, &node.name, content),
            NodeKind::EntityRef => return self.push_entity_ref(parent, &node.name),
            _ => return self.push_text(parent, content.unwrap_or("")),
        }
        let copy = self.new_element(parent, &node.name);
        // tree.c:4310: only elements keep their line.
        self.get_mut(copy).line = node.line;
        let outer = declared.len();
        for &decl in &node.ns_defs {
            let (prefix, href) = (self.get(decl).name.clone(), self.get(decl).value.clone());
            let new = self.declare_namespace(copy, &prefix, href.as_deref());
            declared.push((decl, new));
        }
        let bound = |ns: NodeId, declared: &[(NodeId, NodeId)]| {
            let own = declared.iter().rev().find(|(old, _)| *old == ns);
            own.map_or(ns, |(_, new)| *new)
        };
        if let Some(ns) = node.ns {
            self.set_namespace(copy, Some(bound(ns, declared)));
        }
        for &attr in &node.attrs {
            let Node {
                name, value, ns, ..
            } = self.get(attr).clone();
            let new = self.set_attribute_owned(copy, name, value);
            if let Some(ns) = ns {
                self.set_namespace(new, Some(bound(ns, declared)));
            }
        }
        for &child in &node.children {
            self.copy_node_within(child, copy, declared);
        }
        declared.truncate(outer);
        copy
    }
}
