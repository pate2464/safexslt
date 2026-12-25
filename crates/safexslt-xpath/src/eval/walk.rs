//! The walk along an axis (`xmlXPathNext*`, xpath.c:7610-8412) and the node tests.
//!
//! All of it is generic over the tree: [`Tree::collect`] is compiled once for each kind of tree, so that a walk over a
//! document asks it directly and not through a table of functions, several times for each node.

use super::*;

/// What a step looks for on its axis.
pub struct StepQuery<'q> {
    pub(super) test: &'q NodeTest,
    pub(super) axis: Axis,
    /// The namespace of the test's prefix.
    pub(super) uri: Option<&'q str>,
    pub(super) keep: Keep,
}

/// Which of the hits are wanted.
#[derive(Clone, Copy)]
pub(super) enum Keep {
    /// Only this one, counted from 1. There is no hit 0.
    Hit(usize),
    /// So many from the start.
    First(usize),
}

/// The questions of the axes and node tests to one tree.
pub(super) struct Walk<'t, T: Tree + ?Sized> {
    pub(super) tree: &'t T,
}

impl<T: Tree + ?Sized> Walk<'_, T> {
    /// Append the nodes that `query` finds from `from`. The namespace axis is not one of the axes here.
    pub(super) fn collect(&self, query: &StepQuery, from: NodeRef, out: &mut Vec<NodeRef>) {
        let axis = query.axis;
        if axis == Axis::Attribute {
            if self.tree.kind(from) == Kind::Element {
                self.keep(
                    query,
                    (0..).map_while(|i| self.tree.attribute(from, i)),
                    out,
                );
            }
            return;
        }
        if let NodeTest::Name(NameTest::Named { local, .. }) = query.test {
            if self.collect_listed(query, local, from, out).is_some() {
                return;
            }
        }
        let first = self.axis_next(axis, from, None);
        let next = |&node: &NodeRef| self.axis_next(axis, from, Some(node));
        self.keep(query, std::iter::successors(first, next), out);
    }

    /// The same for an element's name on an axis that can lead through the whole document, from the list of the
    /// elements with that name. None when the tree has no such list.
    fn collect_listed(
        &self,
        query: &StepQuery,
        name: &str,
        from: NodeRef,
        out: &mut Vec<NodeRef>,
    ) -> Option<()> {
        if !matches!(
            query.axis,
            Axis::Preceding | Axis::Descendant | Axis::DescendantOrSelf
        ) || matches!(self.tree.kind(from), Kind::Attribute | Kind::Namespace)
        {
            return None;
        }
        // Without children there is nothing to look for.
        if query.axis != Axis::Preceding {
            self.tree.first_child(from)?;
        }
        let place = self.tree.docord(from)?;
        let listed = self.tree.elements_named(name)?;
        let node = |&place: &u32| NodeRef::new(from.doc, place);
        let from_here = listed.partition_point(|&other| other < place);
        if query.axis != Axis::Preceding {
            let mut start = from_here;
            if query.axis == Axis::Descendant && listed.get(start) == Some(&place) {
                start += 1;
            }
            let end = self.behind(from).map_or(listed.len(), |end| {
                let end = self.tree.docord(end).unwrap_or(u32::MAX);
                start + listed[start..].partition_point(|&other| other < end)
            });
            self.keep(query, listed[start..end].iter().map(node), out);
            return Some(());
        }
        // The walk below ends at the first node of the document (xpath.c:8291), which it only meets when that has no
        // children.
        let first = self.tree.first_child(self.tree.root_of(from));
        let first = first.filter(|&first| self.tree.first_child(first).is_some());
        let mut above = self.tree.parent(from);
        let before = listed[..from_here].iter().rev().map(node).filter(|&node| {
            while let Some(ancestor) = above.filter(|ancestor| ancestor.node > node.node) {
                above = self.tree.parent(ancestor);
            }
            above != Some(node) && first != Some(node)
        });
        self.keep(query, before, out);
        Some(())
    }

    /// The first node in document order behind `node` and all below it.
    fn behind(&self, mut node: NodeRef) -> Option<NodeRef> {
        loop {
            if let Some(next) = self.tree.next_sibling(node) {
                return Some(next);
            }
            node = self.tree.parent(node)?;
        }
    }

    fn keep(
        &self,
        query: &StepQuery,
        nodes: impl Iterator<Item = NodeRef>,
        out: &mut Vec<NodeRef>,
    ) {
        let mut hits =
            nodes.filter(|&node| self.node_test(query.test, query.axis, node, query.uri));
        match query.keep {
            Keep::Hit(number) => out.extend(number.checked_sub(1).and_then(|i| hits.nth(i))),
            Keep::First(count) => out.extend(hits.take(count)),
        }
    }

    pub(super) fn node_test(
        &self,
        test: &NodeTest,
        axis: Axis,
        node: NodeRef,
        uri: Option<&str>,
    ) -> bool {
        let kind = self.tree.kind(node);
        match test {
            NodeTest::Type(NodeType::Node) => {
                // node(): document/element/attribute/PI/comment/text all hit;
                // namespace nodes hit too (they only arise on the ns axis or
                // from self:: on an ns context).
                matches!(
                    kind,
                    Kind::Root
                        | Kind::Element
                        | Kind::Attribute
                        | Kind::Pi
                        | Kind::Comment
                        | Kind::Text
                        | Kind::Namespace
                )
            }
            NodeTest::Type(NodeType::Comment) => kind == Kind::Comment,
            // text() also matches CDATA (:12278); our parser merges CDATA into Text
            NodeTest::Type(NodeType::Text) => kind == Kind::Text,
            NodeTest::Type(NodeType::Pi(None)) => kind == Kind::Pi,
            NodeTest::Type(NodeType::Pi(Some(name))) => {
                kind == Kind::Pi && self.tree.name_eq(node, name)
            }
            NodeTest::Name(NameTest::All) => match axis {
                // ns axis: `*` hits any namespace node (the test prefix, if any,
                // is not consulted — :12304)
                Axis::Namespace => kind == Kind::Namespace,
                Axis::Attribute => kind == Kind::Attribute && self.uri_match(node, uri),
                _ => kind == Kind::Element && self.uri_match(node, uri),
            },
            NodeTest::Name(NameTest::Named { local, .. }) => {
                // principal node type check first (:12328)
                let principal_ok = match axis {
                    Axis::Attribute => kind == Kind::Attribute,
                    Axis::Namespace => kind == Kind::Namespace,
                    _ => kind == Kind::Element,
                };
                if !principal_ok {
                    return false;
                }
                match kind {
                    Kind::Element => {
                        // stored name == test local name (an undefined-prefix
                        // element stores its full QName, so it never matches)
                        if !self.tree.name_eq(node, local) {
                            return false;
                        }
                        match uri {
                            // no prefix: the element must be in no namespace
                            None => self.tree.ns_binding(node).is_none(),
                            Some(u) => self.ns_matches(node, u),
                        }
                    }
                    Kind::Attribute => {
                        if !self.tree.name_eq(node, local) {
                            return false;
                        }
                        match uri {
                            // no prefix: no binding, or bound to the default ns
                            None => match self.tree.ns_binding(node) {
                                None => true,
                                Some(ns) => self.tree.name_eq(ns, ""),
                            },
                            Some(u) => self.ns_matches(node, u),
                        }
                    }
                    // namespace node: prefix must equal the test's local name and
                    // not be the default ("" never matches — :12380); the test's
                    // own prefix is not consulted. The empty-prefix test is the
                    // test's own local name being empty, so the name comparison
                    // alone decides it.
                    Kind::Namespace => !local.is_empty() && self.tree.name_eq(node, local),
                    _ => false,
                }
            }
            NodeTest::Name(NameTest::PrefixedAll { .. }) => match axis {
                Axis::Namespace => kind == Kind::Namespace,
                Axis::Attribute => {
                    kind == Kind::Attribute && uri.is_some_and(|u| self.ns_matches(node, u))
                }
                _ => kind == Kind::Element && uri.is_some_and(|u| self.ns_matches(node, u)),
            },
        }
    }

    /// `cur->ns != NULL && xmlStrEqual(URI, cur->ns->href)` for a `*` test with
    /// a prefix; True when there is no prefix (matches any).
    fn uri_match(&self, node: NodeRef, uri: Option<&str>) -> bool {
        match uri {
            None => true,
            Some(u) => self.ns_matches(node, u),
        }
    }

    /// `cur->ns != NULL && xmlStrEqual(cur->ns->href, uri)` — does the node's
    /// namespace binding carry exactly `uri`?
    fn ns_matches(&self, node: NodeRef, uri: &str) -> bool {
        self.tree.is_bound_to(node, uri)
    }

    /// The axis's next-node function (`xmlXPathNext*` :7610-8412). `cur` is
    /// None on the first call (start at the context node) and the previous
    /// result afterwards. The namespace axis is handled in `Evaluator::traverse`.
    fn axis_next(&self, axis: Axis, ctx_node: NodeRef, cur: Option<NodeRef>) -> Option<NodeRef> {
        match axis {
            Axis::SelfAxis => {
                if cur.is_none() {
                    Some(ctx_node)
                } else {
                    None
                }
            }
            Axis::Child => self.next_child(ctx_node, cur),
            Axis::Descendant => self.next_descendant(ctx_node, cur),
            Axis::DescendantOrSelf => self.next_descendant_or_self(ctx_node, cur),
            Axis::Parent => self.next_parent(ctx_node, cur),
            Axis::Ancestor => self.next_ancestor(ctx_node, cur),
            Axis::AncestorOrSelf => self.next_ancestor_or_self(ctx_node, cur),
            Axis::FollowingSibling => self.next_following_sibling(ctx_node, cur),
            Axis::PrecedingSibling => self.next_preceding_sibling(ctx_node, cur),
            Axis::Following => self.next_following(ctx_node, cur),
            Axis::Preceding => self.next_preceding(ctx_node, cur),
            Axis::Attribute | Axis::Namespace => None, // handled in `traverse`
        }
    }

    fn next_child(&self, ctx_node: NodeRef, cur: Option<NodeRef>) -> Option<NodeRef> {
        // :7638 — first call: the context node's children (attributes and ns
        // declarations are not children); document node → its children.
        match cur {
            None => match self.tree.kind(ctx_node) {
                Kind::Root | Kind::Element | Kind::Text | Kind::Comment | Kind::Pi => {
                    self.tree.first_child(ctx_node)
                }
                // Attribute/ns-decls are not children; an entity reference is a
                // leaf (no children) and never a context node anyway.
                Kind::Attribute | Kind::Namespace | Kind::EntityRef => None,
            },
            Some(c) => self.tree.next_sibling(c),
        }
    }

    fn next_descendant(&self, ctx_node: NodeRef, cur: Option<NodeRef>) -> Option<NodeRef> {
        // :7831 — DFS: descend into children first; stop at the context node.
        match cur {
            None => {
                if matches!(self.tree.kind(ctx_node), Kind::Attribute | Kind::Namespace) {
                    return None;
                }
                self.tree.first_child(ctx_node)
            }
            Some(c) => {
                if self.tree.kind(c) == Kind::Namespace {
                    return None;
                }
                if let Some(fc) = self.tree.first_child(c) {
                    return Some(fc);
                }
                if c == ctx_node {
                    return None;
                }
                if let Some(next) = self.tree.next_sibling(c) {
                    return Some(next);
                }
                // climb: parent's next sibling, until the context node / top
                let mut node = c;
                loop {
                    let parent = self.tree.parent(node)?;
                    if parent == ctx_node {
                        return None;
                    }
                    if let Some(next) = self.tree.next_sibling(parent) {
                        return Some(next);
                    }
                    node = parent;
                }
            }
        }
    }

    fn next_descendant_or_self(&self, ctx_node: NodeRef, cur: Option<NodeRef>) -> Option<NodeRef> {
        // :7896 — first hit is the context node itself; afterwards delegate to
        // `descendant` (an attribute/ns context yields only itself).
        match cur {
            None => Some(ctx_node),
            Some(c) => {
                if matches!(self.tree.kind(ctx_node), Kind::Attribute | Kind::Namespace) {
                    None
                } else {
                    self.next_descendant(ctx_node, Some(c))
                }
            }
        }
    }

    fn next_parent(&self, ctx_node: NodeRef, cur: Option<NodeRef>) -> Option<NodeRef> {
        // :7921 — parent of the context node only. An attribute's parent is its
        // element; a namespace node's parent is its COLLECTING element (libxml2's duplicate carries
        // the host in `ns->next`, xpath.c:6399-6406);
        // the document node has no parent. (libxml2's "parent == NULL → doc"
        // branch is dead here: only the root lacks a parent and it is the
        // document arm.)
        if cur.is_some() {
            return None;
        }
        match self.tree.kind(ctx_node) {
            Kind::Root => None,
            Kind::Namespace => self.ns_xpath_parent(ctx_node),
            _ => self.tree.parent(ctx_node),
        }
    }

    fn next_ancestor(&self, ctx_node: NodeRef, cur: Option<NodeRef>) -> Option<NodeRef> {
        // :7991 — first hit is the parent; then climb, returning the document
        // when the first document child is reached and stopping at the document.
        // A namespace context's first hit is its COLLECTING element (xpath.c:6467-6475/:6511-6519 —
        // `ns->next`); the climb then continues
        // from that element like any other node.
        if cur.is_none() {
            return match self.tree.kind(ctx_node) {
                Kind::Root => None,
                Kind::Namespace => self.ns_xpath_parent(ctx_node),
                _ => self.tree.parent(ctx_node),
            };
        }
        let c = cur.expect("non-None");
        // The context node's document root: identical to `root()` in
        // single-tree mode, dispatches under TreeSet.
        let root = self.tree.root_of(ctx_node);
        if self.tree.first_child(root) == Some(c) {
            return Some(root);
        }
        if c == root {
            return None;
        }
        match self.tree.kind(c) {
            Kind::Root => None,
            Kind::Namespace => self.ns_xpath_parent(c),
            _ => self.tree.parent(c),
        }
    }

    /// The XPath parent of a namespace node: libxml2's node-set
    /// duplicate carries the collecting element in `ns->next`
    /// (xmlXPathNodeSetDupNs :2635), and the parent/ancestor axes return it
    /// (:6399-6406, :6511-6519). An UNTAGGED reference — one that never passed
    /// through the namespace axis, e.g. a declaration node reached via
    /// `ns_binding` — falls back to the DECLARING element; libxml2 answers NULL
    /// there ("Bad, how did that namespace end up here?"), a shape no transform
    /// reaches.
    pub(super) fn ns_xpath_parent(&self, n: NodeRef) -> Option<NodeRef> {
        match n.ns_owner {
            Some(owner) => Some(NodeRef::new(n.doc, owner.node())),
            None => self.tree.parent(n),
        }
    }

    fn next_ancestor_or_self(&self, ctx_node: NodeRef, cur: Option<NodeRef>) -> Option<NodeRef> {
        // :8109 — first hit is the context node, then `ancestor`.
        if cur.is_none() {
            Some(ctx_node)
        } else {
            self.next_ancestor(ctx_node, cur)
        }
    }

    fn next_following_sibling(&self, ctx_node: NodeRef, cur: Option<NodeRef>) -> Option<NodeRef> {
        // :8128 — attribute/ns context → empty.
        if matches!(self.tree.kind(ctx_node), Kind::Attribute | Kind::Namespace) {
            return None;
        }
        match cur {
            None => self.tree.next_sibling(ctx_node),
            Some(c) => self.tree.next_sibling(c),
        }
    }

    fn next_preceding_sibling(&self, ctx_node: NodeRef, cur: Option<NodeRef>) -> Option<NodeRef> {
        // :8153 — reverse document order: node->prev, then cur->prev.
        if matches!(self.tree.kind(ctx_node), Kind::Attribute | Kind::Namespace) {
            return None;
        }
        match cur {
            None => self.tree.prev_sibling(ctx_node),
            Some(c) => self.tree.prev_sibling(c),
        }
    }

    fn next_following(&self, ctx_node: NodeRef, cur: Option<NodeRef>) -> Option<NodeRef> {
        // :8184 — descend into children first (except attribute/ns), then the
        // next sibling, climbing until the document node (→ end). From the
        // document node this is empty (no next sibling, no parent) — C14.
        match cur {
            // :8184 — descend into the children first. ONE accessor call
            // answers both the emptiness test and the first child: a childless
            // node falls through to the sibling/climb below, and the old
            // `children(c).is_empty()` + `children(c).first()` copied the list
            // twice per step.
            Some(c) if !matches!(self.tree.kind(c), Kind::Attribute | Kind::Namespace) => {
                if let Some(fc) = self.tree.first_child(c) {
                    return Some(fc);
                }
            }
            _ => {}
        }
        let start = match cur {
            Some(c) => c,
            None => match self.tree.kind(ctx_node) {
                Kind::Attribute => self.tree.parent(ctx_node)?,
                Kind::Namespace => self.ns_xpath_parent(ctx_node)?,
                _ => ctx_node,
            },
        };
        if let Some(next) = self.tree.next_sibling(start) {
            return Some(next);
        }
        let root = self.tree.root_of(ctx_node);
        let mut node = start;
        loop {
            let parent = self.tree.parent(node)?;
            if parent == root {
                return None;
            }
            // Only the text of an attribute has one above it.
            if let Some(next) = beside(self.tree, parent, true) {
                return Some(next);
            }
            node = parent;
        }
    }

    fn next_preceding(&self, ctx_node: NodeRef, cur: Option<NodeRef>) -> Option<NodeRef> {
        // :8257 — reverse document order, excluding ancestors. From a node with
        // a previous sibling, descend to the deepest-last-child of that sibling;
        // otherwise climb (stopping at the document's first child or a non-
        // ancestor). From the document node this is empty — C15.
        let origin = match self.tree.kind(ctx_node) {
            Kind::Attribute => self.tree.parent(ctx_node)?,
            Kind::Namespace => self.ns_xpath_parent(ctx_node)?,
            _ => ctx_node,
        };
        let mut start = cur.unwrap_or(origin);
        if self.tree.kind(start) == Kind::Namespace {
            return None;
        }
        loop {
            if let Some(prev) = beside(self.tree, start, false) {
                let mut d = prev;
                while let Some(last) = self.tree.last_child(d) {
                    d = last;
                }
                return Some(d);
            }
            let parent = self.tree.parent(start)?;
            let root = self.tree.root_of(ctx_node);
            if self.tree.first_child(root) == Some(parent) {
                return None;
            }
            if !self.is_ancestor(parent, origin) {
                return Some(parent);
            }
            start = parent;
        }
    }

    /// `xmlXPathIsAncestor` (:8224): is `ancestor` an ancestor of `node`?
    pub(super) fn is_ancestor(&self, ancestor: NodeRef, node: NodeRef) -> bool {
        if matches!(self.tree.kind(ancestor), Kind::Namespace)
            || matches!(self.tree.kind(node), Kind::Namespace)
        {
            return false;
        }
        // `node`'s document root; ancestor and node share a document in
        // every caller, so this is `root()` in single-tree mode.
        let root = self.tree.root_of(node);
        if ancestor == root {
            return true;
        }
        if node == root {
            return false;
        }
        let mut cur = node;
        while let Some(p) = self.tree.parent(cur) {
            if p == ancestor {
                return true;
            }
            cur = p;
        }
        false
    }
}

/// The node that libxml2's `next` or `prev` leads to. The attributes of an element are linked like its children, which
/// some of the original's walks don't tell apart.
pub fn beside<T: Tree + ?Sized>(tree: &T, node: NodeRef, next: bool) -> Option<NodeRef> {
    if tree.kind(node) == Kind::Attribute {
        let all = tree.attributes(tree.parent(node)?);
        let at = all.iter().position(|&a| a == node)?;
        let at = if next {
            at.checked_add(1)
        } else {
            at.checked_sub(1)
        };
        return all.get(at?).copied();
    }
    if next {
        tree.next_sibling(node)
    } else {
        tree.prev_sibling(node)
    }
}
