//! XPath 1.0 evaluator.
//!
//! Faithful port of libxml2 **2.11.9**'s runtime (`xpath.c`). libxml2 compiles an expression to a flat opcode
//! array and evaluates it with a value stack; we evaluate the [`crate::ast`] tree directly, walking
//! it in the same order libxml2 evaluates its ops, so the observable semantics match.
//!
//! What it implements:
//!
//! * the 13 axis traversals (`xpath.c:7610-8412`), including the document-node quirks
//!   (`following`/`preceding` from the document node are empty);
//! * node tests (`xmlXPathNodeCollectAndTest` :11937): `node()`, the specific
//!   types (`text()` also matches CDATA, which our tree merges into [`Kind::Text`]),
//!   `processing-instruction('x')`, `*`, and QName name tests — where a prefix
//!   resolves against the **stylesheet** namespace declarations, never the
//!   document tree (`xmlXPathNsLookup` :5135);
//! * predicates (`xmlXPathNodeSetFilter` :11598, `xmlXPathCompOpEvalPredicate`
//!   :11850, `xmlXPathIsPositionalPredicate` :11880): the proximity-position
//!   conversion (`xmlXPathEvaluatePredicateResult` :13993 — a number predicate
//!   is true iff `floatval == proximityPosition`), the `[n]` axis-range and
//!   predicate-range optimizations, and per-context-node positions;
//! * union (`xmlXPathNodeSetMerge` :3810) with the frozen-prefix dedup;
//! * document-order sorting (`xmlXPathNodeSetSort` :3427 shell sort +
//!   `xmlXPathCmpNodes` :3284), applied at the public entry and at a filter's
//!   target (libxml2's `sort` sites: `xmlXPathCtxtCompile` :14214 and the
//!   parenthesised primary expression; the AST carries no `sort` flag).
//!
//! Operators (`XPATH_OP_AND`/`OR`/`EQUAL`/`CMP`/`PLUS`/`MULT` at `xpath.c:12937-13030` and the
//! value helpers at :6457- :7600): [`Evaluator::eval_or`] / [`Evaluator::eval_and`]
//! (short-circuit), [`Evaluator::values_eq`] (`=`/`!=` with node-set exists-semantics),
//! [`Evaluator::values_cmp`] (`<`/`<=`/`>`/`>=` — note the operand swap that REVERSES the operator
//! at :7382), the arithmetic ops (both operands cast to numbers, IEEE 754; `mod` is C `fmod` with
//! the :7576 zero-divisor NaN short-circuit) and unary minus (parity: odd flips the sign, even is
//! the number cast — :13007).
//!
//! Hooks for the XSLT layer: libxml2 resolves every function name
//! through the XPath context's REGISTERED-function table (`funcHash`,
//! `xmlXPathFunctionLookupNS` :4893) before its built-ins, and every variable
//! reference through `varLookupFunc` / `varHash` (`XPATH_OP_VARIABLE` :13103).
//! libxslt fills those tables with `current`/`document`/`key`/`generate-id`/
//! `format-number`/`system-property`/`element-available`/`function-available`/
//! `unparsed-entity-uri` (functions.c:1090-1107), the EXSLT extension modules
//! (extensions.c:631) and the variable stack (variables.c:1946). We model the
//! tables as two traits — [`VarResolver`] and [`FnResolver`] (+ [`XsltFunction`]
//! / [`FnState`]) — installed on the [`Evaluator`]; the XSLT layer
//! registers the actual functions there. With no resolver installed a variable
//! reference raises [`EvalError::UndefinedVariable`] and an unknown function
//! [`EvalError::UnknownFunction`], exactly as libxml2 does with empty tables.
//!
//! # Namespace-node collection context
//!
//! libxml2 duplicates every namespace node placed in a node-set so the
//! duplicate's `next` points at the *collecting* element, and dedups namespace
//! entries by `(next, prefix)` (`xmlXPathNodeSetDupNs` :2604,
//! `xmlXPathNodeSetAddNs` :2761, `xmlXPathNodeSetMerge` :2906). [`NodeRef`]
//! carries that host in `ns_owner` (set at collection time by the namespace
//! axis), so:
//!
//! * a union of two namespace axes over **different** context elements keeps
//!   libxml2's duplicates (oracle E4/E5 → 4 entries): the handles differ by
//!   owner, so the merge dedup keeps both. Within a single step (E3 → 4) and
//!   over the *same* context (E11 → 2) we match exactly, as before.
//! * `parent::`/`ancestor::` of a namespace node returns the collecting element
//!   (oracle: REC/test-12.4-1 generate-id, general/bug-63 `copy-of ".."`).
//!
//! The remaining shape libxml2 answers NULL for — an untagged namespace
//! reference ("Bad, how did that namespace end up here?", :6473) — falls back
//! to the declaring element in [`Evaluator::ns_xpath_parent`]; no transform
//! produces one.

mod axes;
mod compare;
mod functions;
mod stack_model;
mod timsort;
mod walk;

pub use axes::*;
use walk::{Keep, Walk};
pub use walk::{StepQuery, beside};
// Re-exported so the engine-start compile of every `select` can compute the
// recursion depth ONCE and store it on the compiled instruction (the runtime
// then hands it to `Evaluator::eval_with_depth` instead of walking the AST per
// eval). The glob import below still serves the module's own uses.
use stack_model::*;
pub use stack_model::{compiled_op_depth, compiled_test_depth, variables_of};

use crate::ast::{Basis, Expr, MulOp, NodeTest, Path, RelOp, Step};
use crate::lexer::{Axis, NameTest, NodeType, QName};
use crate::value::{DocId, NodeHashSet, NodeRef, Value, number_to_boolean, parse_number};
use std::cmp::max;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

/// Node kinds the evaluator's tree exposes. Mirrors safexslt's `tree::NodeKind`
/// (the safexslt side maps its kind into this; this code keeps the xpath crate
/// independent of safexslt). `Root` is libxml2's document node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Document node (libxml2 `XML_DOCUMENT_NODE`).
    Root,
    /// Element node.
    Element,
    /// Attribute node (hangs off the element's attribute list, not children).
    Attribute,
    /// Character data (CDATA is merged into text by our parser).
    Text,
    /// Namespace declaration node (`name` is the prefix, "" is the default).
    Namespace,
    /// Processing instruction.
    Pi,
    /// Comment.
    Comment,
    /// Entity reference (libxml2 `XML_ENTITY_REF_NODE`, safexslt).
    /// Created only for a TOLERATED undeclared general entity. NO XPath node
    /// test matches it — `node()` (NODE_TYPE_NODE, xpath.c:12250-12272) omits
    /// ENTITY_REF, and there is no `entity()` node test — so it never enters a
    /// node-set. It exists only so the serializer / `xsl:copy-of` can see it.
    EntityRef,
}

/// The tree the evaluator walks. Implementors expose the node graph through
/// [`NodeRef`] handles; safexslt's `Document` implements this, unit tests
/// use a fake tree. Every method returns an OWNED value (`String`,
/// `Vec<NodeRef>`, `Option<NodeRef>`, …) — widened so
/// [`TreeRegistry`] can hand out `&dyn Tree` through a scoped borrow and
/// the registry's storage may sit behind interior mutability.
pub trait Tree {
    /// The document's id (libxml2: every `xmlNode` carries `node->doc`, the
    /// `xmlDocPtr` itself). [`PRIMARY_DOC`] is the input document; result-tree
    /// fragments and parsed `document()` results get other ids. Needed by
    /// [`TreeSet`] to dispatch a node handle to its owning tree.
    fn doc_id(&self) -> DocId;
    /// The node's kind.
    fn kind(&self, n: NodeRef) -> Kind;
    /// Element/attribute name or PI target; for a namespace node the prefix
    /// ("" = default namespace); empty for text/comment/root. An element or
    /// attribute whose prefix is *undefined* in the document stores its **full
    /// qualified name** here (libxml2 SAX2.c:2186) — the name test compares
    /// against this verbatim.
    fn name(&self, n: NodeRef) -> String;
    /// Does the node's name equal `name`, WITHOUT cloning it? The node tests
    /// compare the stored name against the test's name per VISITED node
    /// (xpath.c:12328-12380) and libxml2 compares interned name pointers;
    /// the default goes through [`Tree::name`], which allocates a String on
    /// every call. Trees with in-place names override it.
    fn name_eq(&self, n: NodeRef, name: &str) -> bool {
        self.name(n) == name
    }
    /// Whether two nodes have the same name, without copying it if both are in one document.
    fn same_name(&self, a: NodeRef, b: NodeRef) -> bool {
        self.name_eq(a, &self.name(b))
    }
    /// `xmlNodeGetContent` (tree.c:5257): the string-value.
    fn string_value(&self, n: NodeRef) -> String;
    /// Whether the node's name is in the namespace `uri`.
    fn is_bound_to(&self, n: NodeRef, uri: &str) -> bool {
        self.ns_binding(n)
            .is_some_and(|ns| self.string_value(ns) == uri)
    }
    /// Call `f` with the tree that `n` belongs to. For many questions about nodes of one tree: a [`TreeSet`] looks for
    /// the tree each time it is asked.
    fn in_tree_of(&self, n: NodeRef, f: &mut dyn FnMut(&dyn Tree));
    /// The node before `n` in document order, for a node that is no attribute and no namespace.
    fn node_before(&self, n: NodeRef) -> Option<NodeRef> {
        let Some(mut node) = self.prev_sibling(n) else {
            return self.parent(n);
        };
        while let Some(last) = self.last_child(node) {
            node = last;
        }
        Some(node)
    }
    /// The document order numbers ([`Tree::docord`]) of all elements called `name`, in document order. None when they are
    /// not listed: then only a walk can find them.
    fn elements_named(&self, _name: &str) -> Option<&[u32]> {
        None
    }
    /// Append the nodes that a step finds from `from`, a node of this tree.
    fn collect(&self, query: &StepQuery, from: NodeRef, out: &mut Vec<NodeRef>) {
        Walk { tree: self }.collect(query, from, out);
    }
    /// The node's RAW content — `node->content` verbatim. For a PI,
    /// `None` is libxml2's NULL content `<?target?>` and `Some("")` is
    /// `<?target ?>` — the serializer distinguishes the two and `xsl:copy`
    /// passes the content to `xmlNewDocPI` unchanged (transform.c:3975). For
    /// an ATTRIBUTE, `None` means NO text child (a valueless HTML attribute —
    /// `xsltShallowCopyAttr` keeps it valueless via `xmlNodeListGetString`
    /// NULL, transform.c:1180 / tree.c:1714; likewise
    /// `xsltCopyAttrListNoOverwrite` :1296-1297). The default is the
    /// string-value for kinds that do not model the NULL-content case.
    fn node_content(&self, n: NodeRef) -> Option<String> {
        Some(self.string_value(n))
    }
    /// The document (root) node.
    fn root(&self) -> NodeRef;
    /// The root node of `n`'s **document**. libxml2's ROOT operation pushes
    /// `(xmlNodePtr) ctxt->context->doc` (xpath.c:8436) — the context node's
    /// doc, not a fixed tree. The default ignores the hint (single-tree
    /// semantics); [`TreeSet`] overrides it to dispatch by `n.doc`.
    fn root_of(&self, n: NodeRef) -> NodeRef {
        let _ = n;
        self.root()
    }
    /// The attribute whose value stands in this tree as a text, for trees that were made for that. The text's parent
    /// is the attribute then, and not the root of the tree.
    fn attribute_of_value(&self) -> Option<NodeRef> {
        None
    }
    /// The predefined `xml` namespace node (libxml2's static
    /// `xmlXPathXMLNamespace` :239, href [`XML_NAMESPACE_URI`], prefix `xml`).
    /// Always present as the first hit of the namespace axis.
    fn xml_namespace(&self) -> NodeRef;
    /// The parent, or None for the root node. An attribute's parent is its
    /// element; a namespace node's parent is the element it is declared on.
    fn parent(&self, n: NodeRef) -> Option<NodeRef>;
    /// Children in document order (attributes and namespace declarations are
    /// *not* children — libxml2 keeps them in `properties` / `nsDef`).
    fn children(&self, n: NodeRef) -> Vec<NodeRef>;
    /// The position of `child` in `parent`'s children list, WITHOUT building
    /// the list — libxml2's node-order comparison reads `node->prev` /
    /// `node->next` pointers (xpath.c:3328-3331, :3414-3417), and the arena
    /// answers from its child slice in place. `None` when `child` is not one
    /// of `parent`'s children. The default goes through [`Tree::children`],
    /// which copies; a tree with cheap positional access overrides it.
    fn child_index(&self, parent: NodeRef, child: NodeRef) -> Option<usize> {
        self.children(parent).iter().position(|&c| c == child)
    }
    /// The FIRST child, or None when the node has none — the axis walks ask
    /// it per step (libxml2 reads `node->children`, xpath.c:7638/:7831), and
    /// the following axis's descend test needs the emptiness answer too. The
    /// default goes through [`Tree::children`], which copies the whole list;
    /// a tree with in-place positional access overrides it.
    fn first_child(&self, n: NodeRef) -> Option<NodeRef> {
        self.children(n).first().copied()
    }
    /// The LAST child, or None when the node has none — the preceding-axis
    /// descent to the deepest last child (`xmlXPathNextPreceding` :8257). The
    /// default goes through [`Tree::children`], which copies the whole list;
    /// a tree with in-place positional access overrides it.
    fn last_child(&self, n: NodeRef) -> Option<NodeRef> {
        self.children(n).last().copied()
    }
    /// The node's DOCUMENT-ORDER number, or None when the tree cannot answer
    /// it. libxml2 stamps every element with its preorder number — `content`
    /// holds `-count` (`xmlXPathOrderDocElems`, xpath.c:3237-3268) — and
    /// `xmlXPathCmpNodes` compares two stamps directly for an element pair
    /// (xpath.c:3336-3349), skipping the climbs. An arena whose nodes are
    /// appended in preorder carries those numbers as node indices; a road
    /// that re-orders or inserts out of place clears the document's stamp and
    /// this answers None — the order comparisons fall back to the climbs.
    /// Only ELEMENTS carry a stamp (libxml2 stamps elements only), so callers
    /// ask for elements. The default is None (a tree that never stamps).
    fn docord(&self, n: NodeRef) -> Option<u32> {
        let _ = n;
        None
    }
    /// Whether the original's `xmlXPathOrderDocElems` numbered this element. Its order of the nodes
    /// that are no elements depends on it (xpath.c:340), also where [`Tree::docord`] has no number.
    fn is_numbered(&self, n: NodeRef) -> bool {
        self.docord(n).is_some()
    }
    /// Attribute nodes of an element, in parse order (libxml2 `properties`).
    fn attributes(&self, n: NodeRef) -> Vec<NodeRef>;
    /// One of the attributes, by its place among them.
    fn attribute(&self, n: NodeRef, index: usize) -> Option<NodeRef> {
        self.attributes(n).get(index).copied()
    }
    /// Namespace declaration nodes of an element, in parse order (`nsDef`).
    fn ns_defs(&self, n: NodeRef) -> Vec<NodeRef>;
    /// The namespace declaration this node's name is bound to (libxml2
    /// `node->ns`); None means "no namespace".
    fn ns_binding(&self, n: NodeRef) -> Option<NodeRef>;
    /// The name of the namespace that a declaration is for. `None` means that it only looks like
    /// one: an `xmlNs` with a NULL `href`, whose string-value is empty.
    fn namespace_name(&self, ns: NodeRef) -> Option<String> {
        Some(self.string_value(ns))
    }
    /// libxml2's `node->line` — the 1-based source line the node was
    /// appended on, `0` when the tree carries none (every node a result tree
    /// builds, the document node). Only `saxon:line-number`
    /// (libexslt/saxon.c:235-291 → `xmlGetLineNo`) reads it, so the default is
    /// `0` and a tree that does not track lines simply answers none.
    fn line(&self, _n: NodeRef) -> u32 {
        0
    }
    /// Whether this [`Kind::Text`] node is libxml2's
    /// `XML_CDATA_SECTION_NODE` (our `Node::cdata`). Only `saxon:line-number`
    /// asks: a CDATA node is built by `xmlNewCDataBlock` (SAX2.c:2570/2649),
    /// which NEVER stamps `line`, so `xmlGetLineNo` falls it through to its
    /// relatives instead of answering `node->line` (tree.c:4758-4783). The
    /// default is false — every other text node carries its own line.
    fn is_cdata(&self, _n: NodeRef) -> bool {
        false
    }
    /// Whether this is a text made with `disable-output-escaping="yes"`. In the original it has another
    /// name than other texts, `textnoenc`, which `xsl:number` sees.
    fn is_unescaped(&self, _n: NodeRef) -> bool {
        false
    }
    /// Whether the node's document was read as HTML (`XML_HTML_DOCUMENT_NODE`).
    fn is_in_html(&self, _n: NodeRef) -> bool {
        false
    }
    /// The next sibling within the parent's children (None if last). Attributes
    /// navigate through [`Tree::attributes`], not this.
    fn next_sibling(&self, n: NodeRef) -> Option<NodeRef>;

    /// The previous sibling within the parent's children (None if first).
    /// Derived from [`Tree::children`] so implementors need not override it.
    fn prev_sibling(&self, n: NodeRef) -> Option<NodeRef> {
        let parent = self.parent(n)?;
        let siblings = self.children(parent);
        let pos = siblings.iter().position(|&s| s == n)?;
        pos.checked_sub(1).and_then(|i| siblings.get(i).copied())
    }

    /// The ELEMENT node whose ID attribute value equals `value` — libxml2
    /// `xmlGetID` (valid.c:2190) returns the attribute and `id()` takes its
    /// parent (D4: the document `ids` table maps value → attribute node). None
    /// when no such ID is registered. The default is None (trees without an ID
    /// table, e.g. the unit-test fake tree); safexslt's `Document` overrides it.
    fn id_element(&self, _value: &str) -> Option<NodeRef> {
        None
    }

    /// [`Self::id_element`] in the document that `of` belongs to: `id()` asks the context's
    /// document (xpath.c:8640) and a pattern the node's own (pattern.c:691).
    fn id_element_in(&self, _of: NodeRef, value: &str) -> Option<NodeRef> {
        self.id_element(value)
    }
}

/// The trees reachable besides the primary one, keyed by [`DocId`] — libxslt's
/// XPath context reaches every registered tree (the `xmlXPathContext->doc` it
/// syncs from the context node at select start, transform.c:860-862). The XSLT
/// layer installs one over its fragment documents; `document()`
/// and `exsl:node-set` reuse the same mechanism.
///
/// Invariant: every DocId that can appear in a [`NodeRef`] must resolve. An
/// unregistered id is a caller bug (libxml2's context always carries a valid
/// `doc` pointer), so [`TreeRegistry::with_tree`] may panic — never guess.
///
/// CLOSURE-BASED access: the tree reference exists only for
/// the duration of the call, and `f` must return an owned value (every [`Tree`]
/// method does now). This lets an implementor back its storage with
/// interior mutability (`RefCell<Vec<Document>>`) and still grow it DURING an
/// evaluation while a [`TreeSet`] view is live — the on-demand RTF path creates a fragment
/// mid-evaluation and must resolve it. The old
/// `tree(&self, doc) -> &dyn Tree` signature tied the returned reference to
/// `&self`, which a transient `RefCell` borrow cannot satisfy.
pub trait TreeRegistry {
    /// Run `f` against the tree for `doc`. Panics on an unregistered id
    /// (caller bug). The `&dyn Tree` is valid only inside `f`.
    fn with_tree<R>(&self, doc: DocId, f: impl FnOnce(&dyn Tree) -> R) -> R;
}

/// A [`Tree`] view over several documents: node-argument methods dispatch to
/// the owning tree via [`NodeRef::doc`], so one evaluator can walk the input
/// document and result-tree fragments. The no-argument methods
/// (`root`, [`Tree::xml_namespace`], [`Tree::id_element`]) delegate to the
/// primary tree — the faithful libxml2 answer for the scenarios this code creates
/// (the ROOT operation dispatches through [`Tree::root_of`]); the divergences
/// (namespace-axis identity and `id()` under a fragment context) is a rare case that is still open.
/// The registry type is a PARAMETER (not `&dyn TreeRegistry`): the
/// closure-based [`TreeRegistry::with_tree`] is generic, so the trait is not
/// dyn-compatible. Concrete registries (runtime's `FragmentRegistry`, the
/// test `Reg`) infer into the parameter at `TreeSet::new` — no call site
/// changes.
pub struct TreeSet<'a, T: TreeRegistry> {
    /// The input document — every [`NodeRef`] with `doc == PRIMARY_DOC`
    /// resolves here without consulting the registry.
    pub primary: &'a dyn Tree,
    /// The other trees (fragments, parsed documents), keyed by DocId.
    pub registry: &'a T,
    /// The primary tree's doc id, read once at construction: [`TreeSet::with`]
    /// runs on EVERY node access — the document-order climb calls `parent` per
    /// level — and `primary.doc_id()` is a dyn call. A tree's id never changes
    /// (it is stamped at construction), so the view caches it.
    primary_id: DocId,
}

impl<'a, T: TreeRegistry> TreeSet<'a, T> {
    /// A dispatch view over `primary` plus everything `registry` knows.
    pub fn new(primary: &'a dyn Tree, registry: &'a T) -> Self {
        let primary_id = primary.doc_id();
        TreeSet {
            primary,
            registry,
            primary_id,
        }
    }

    /// Run `f` against the tree owning `n`: the primary when the doc id
    /// matches, otherwise the registry's tree (panics on an unregistered id —
    /// caller bug). Closure-based so a registry behind interior
    /// mutability can resolve nodes while it grows mid-evaluation.
    fn with<V>(&self, n: NodeRef, f: impl FnOnce(&dyn Tree) -> V) -> V {
        if n.doc == self.primary_id {
            f(self.primary)
        } else {
            self.registry.with_tree(n.doc, f)
        }
    }
}

impl<T: TreeRegistry> Tree for TreeSet<'_, T> {
    fn doc_id(&self) -> DocId {
        self.primary.doc_id()
    }
    fn kind(&self, n: NodeRef) -> Kind {
        self.with(n, |t| t.kind(n))
    }
    fn name(&self, n: NodeRef) -> String {
        self.with(n, |t| t.name(n))
    }
    fn name_eq(&self, n: NodeRef, name: &str) -> bool {
        self.with(n, |t| t.name_eq(n, name))
    }
    fn same_name(&self, a: NodeRef, b: NodeRef) -> bool {
        if a.doc == b.doc {
            self.with(a, |t| t.same_name(a, b))
        } else {
            self.name_eq(a, &self.name(b))
        }
    }
    fn string_value(&self, n: NodeRef) -> String {
        self.with(n, |t| t.string_value(n))
    }
    fn is_bound_to(&self, n: NodeRef, uri: &str) -> bool {
        self.with(n, |t| t.is_bound_to(n, uri))
    }
    fn in_tree_of(&self, n: NodeRef, f: &mut dyn FnMut(&dyn Tree)) {
        self.with(n, |t| match t.attribute_of_value() {
            Some(_) => f(self),
            None => f(t),
        });
    }
    fn node_content(&self, n: NodeRef) -> Option<String> {
        self.with(n, |t| t.node_content(n))
    }
    fn root(&self) -> NodeRef {
        self.primary.root()
    }
    fn root_of(&self, n: NodeRef) -> NodeRef {
        let (root, attribute) = self.with(n, |t| (t.root(), t.attribute_of_value()));
        attribute.map_or(root, |attribute| self.root_of(attribute))
    }
    fn xml_namespace(&self) -> NodeRef {
        self.primary.xml_namespace()
    }
    fn parent(&self, n: NodeRef) -> Option<NodeRef> {
        self.with(n, |t| {
            let parent = t.parent(n);
            parent.map(|parent| t.attribute_of_value().unwrap_or(parent))
        })
    }
    fn children(&self, n: NodeRef) -> Vec<NodeRef> {
        self.with(n, |t| t.children(n))
    }
    fn attributes(&self, n: NodeRef) -> Vec<NodeRef> {
        self.with(n, |t| t.attributes(n))
    }
    fn attribute(&self, n: NodeRef, index: usize) -> Option<NodeRef> {
        self.with(n, |t| t.attribute(n, index))
    }
    fn ns_defs(&self, n: NodeRef) -> Vec<NodeRef> {
        self.with(n, |t| t.ns_defs(n))
    }
    fn ns_binding(&self, n: NodeRef) -> Option<NodeRef> {
        self.with(n, |t| t.ns_binding(n))
    }
    fn namespace_name(&self, ns: NodeRef) -> Option<String> {
        self.with(ns, |t| t.namespace_name(ns))
    }
    fn line(&self, n: NodeRef) -> u32 {
        self.with(n, |t| t.line(n))
    }
    fn is_cdata(&self, n: NodeRef) -> bool {
        self.with(n, |t| t.is_cdata(n))
    }
    fn is_unescaped(&self, n: NodeRef) -> bool {
        self.with(n, |t| t.is_unescaped(n))
    }
    fn is_in_html(&self, n: NodeRef) -> bool {
        let n = self.with(n, |t| t.attribute_of_value()).unwrap_or(n);
        self.with(n, |t| t.is_in_html(n))
    }
    fn next_sibling(&self, n: NodeRef) -> Option<NodeRef> {
        self.with(n, |t| t.next_sibling(n))
    }
    fn prev_sibling(&self, n: NodeRef) -> Option<NodeRef> {
        self.with(n, |t| t.prev_sibling(n))
    }
    fn child_index(&self, parent: NodeRef, child: NodeRef) -> Option<usize> {
        // Dispatch on the PARENT: the child is one of its children, so both
        // handles name the same tree.
        self.with(parent, |t| t.child_index(parent, child))
    }
    fn first_child(&self, n: NodeRef) -> Option<NodeRef> {
        self.with(n, |t| t.first_child(n))
    }
    fn last_child(&self, n: NodeRef) -> Option<NodeRef> {
        self.with(n, |t| t.last_child(n))
    }
    fn docord(&self, n: NodeRef) -> Option<u32> {
        // Dispatch on the NODE: the stamp is a property of the node's OWN
        // document (the reorder roads clear it per document).
        self.with(n, |t| t.docord(n))
    }
    fn is_numbered(&self, n: NodeRef) -> bool {
        self.with(n, |t| t.is_numbered(n))
    }
    fn id_element(&self, value: &str) -> Option<NodeRef> {
        self.primary.id_element(value)
    }
    fn id_element_in(&self, of: NodeRef, value: &str) -> Option<NodeRef> {
        let of = self.with(of, |t| t.attribute_of_value()).unwrap_or(of);
        self.with(of, |t| t.id_element(value))
    }
}

/// Resolves a namespace prefix to its URI in the XPaths *context's* registered
/// namespaces — for libxslt those are the **stylesheet** declarations gathered
/// by `xsltGatherNamespaces` (xslt.c:3692: prefixed declarations only, first
/// wins), which libxslt installs as `xpathCtxt->nsHash` (transform.c:673). The
/// document tree is never consulted (oracle-probed G1: a prefix declared only
/// in the input is undefined). The `xml` prefix is special-cased by the
/// evaluator, not here.
pub trait PrefixResolver {
    /// The URI for `prefix`, or None when the prefix is not registered.
    fn lookup(&self, prefix: &str) -> Option<&str>;

    /// libxml2 writes a line when a VARIABLE or FUNCTION reference
    /// names an unbound prefix, and it writes it at the op, BEFORE the lookup
    /// that fails (`XPATH_OP_VARIABLE`, xpath.c:13119-13123 in libxml2 2.11.9:
    /// `xmlGenericError(xmlGenericErrorContext, "xmlXPathCompOpEval: variable
    /// %s bound to undefined prefix %s\n", name, prefix)`; the FUNCTION op has
    /// the twin at :13172-13176). The line goes out through libxml2's OWN
    /// generic error channel, so it carries NO `XPath error :` block, NO
    /// context line and it changes NO state — only `ctxt->error`
    /// (`XPATH_UNDEF_PREFIX_ERROR`), which is what makes the evaluation NULL.
    ///
    /// The resolver is the sink because it is the only hook the transform
    /// installs on the evaluator's prefix path: the default does NOTHING, so
    /// every resolver that is not the transform's (the XPointer context's map,
    /// a match pattern's declarations) keeps the engine silent, exactly like
    /// libxslt's XPointer context, which registers no error handler of its own.
    ///
    /// `kind` is the C's own word — `"variable"` or `"function"` — and the text
    /// is [`EvalError::UndefinedRefPrefix`]'s payload, which
    /// `crate::xpointer`'s `eval_raise` already formats the same way.
    fn unbound_reference(&self, kind: &str, name: &str, prefix: &str) {
        let _ = (kind, name, prefix);
    }

    /// libxml2 RAISES when a NODE TEST's prefix is unbound, and the
    /// raise PRINTS libxml2's OWN `XPath error :` line. This is a DIFFERENT road
    /// from [`Self::unbound_reference`] (the VARIABLE / FUNCTION reference, which
    /// prints the `xmlXPathCompOpEval:` debug line and raises NOTHING).
    ///
    /// Ground truth (libxml2 2.11.9, `xmlXPathNodeCollectAndTest`,
    /// xpath.c:12010-12015): the axis op resolves the name-test prefix via
    /// `xmlXPathNsLookup`; an unbound one goes through `XP_ERROR0
    /// (XPATH_UNDEF_PREFIX_ERROR)` -> `xmlXPathErr` (:705) -> the message table
    /// (:624 `"Undefined namespace prefix\n"` — NO prefix name), so libxml2
    /// prints `XPath error : Undefined namespace prefix` and NO
    /// `xmlXPathCompOpEval:` debug line. The raise sets `ctxt->error`, which is
    /// what makes the evaluation NULL.
    ///
    /// REACHABILITY: the sink fires where the raise happens, so the line lands in the run's log
    /// BEFORE the XSLT site's own error. It is reached from EVERY axis step of EVERY expression the
    /// transform evaluates through [`SiteNs`]'s resolver — a `select`/`test` (for-each, value-of,
    /// if, when, copy-of, apply-templates, sort, with-param, variable, param, number) and, nested
    /// inside them, a predicate or a function argument. Confirms the judge prints the line on all
    /// of them. It is NOT reached for a match pattern (an unbound prefix there is a COMPILE error,
    /// rc 5), and `xsl:attribute` / `xsl:message` ignore their `select`, so they never get here.
    ///
    /// ONCE-PER-EVALUATION: libxml2's `xmlXPathErr` reports only the FIRST error (:719-720 `if
    /// (ctxt->error != 0) return;`). The evaluator unwinds at the first `Err`, so a multi-step /
    /// union / predicate expression calls this at MOST ONCE per evaluation — no extra guard is
    /// needed. A road that evaluates the expression PER NODE (`xsl:sort`'s key loop,
    /// xsltutils.c:1075-1139) calls it once PER node, matching the C (the judge answers the line
    /// twice for two nodes).
    ///
    /// The DEFAULT does NOTHING, so every resolver that is not the transform's
    /// (the XPointer context's map, a match pattern's declarations, library
    /// fixtures) keeps the engine silent.
    fn unbound_node_test(&self) {}
}

/// A [`PrefixResolver`] over a prefix → URI map (the stylesheet declarations).
#[derive(Debug, Clone, Default)]
pub struct MapResolver(pub BTreeMap<String, String>);

impl PrefixResolver for MapResolver {
    fn lookup(&self, prefix: &str) -> Option<&str> {
        self.0.get(prefix).map(String::as_str)
    }
}

/// Resolves variable references at evaluation time — libxml2's `varLookupFunc` hook
/// (`xmlXPathRegisterVariableLookup` :5000), which libxslt installs pointing at
/// `xsltXPathVariableLookup` (variables.c:2268: the local variable stack first, then the global
/// table; the value is copied out). The hook's return type carries an error channel because
/// libxslt's lookup RAISES on a miss: `xsltTransformError` "Variable '%s' has not been declared."
/// (variables.c:2349-2358), so state=ERROR and the transform fails even where the XPath NULL would
/// be swallowed (`xsl:number/@value`). A resolver that cannot fail
/// (library/test fixtures) returns `Ok(None)`; the evaluator maps that, and a resolver-less
/// context, to [`EvalError::UndefinedVariable`] (`XPATH_UNDEF_VARIABLE_ERROR`, :13113).
pub trait VarResolver {
    /// The value bound to `name` (the local part) in namespace `ns_uri`
    /// (None = unprefixed), `Ok(None)` when no such variable is defined, or
    /// `Err` when the resolver itself fails (the transform-error path above).
    /// The prefix itself is resolved to `ns_uri` by the evaluator first
    /// (:13117-13127: an undefined prefix is [`EvalError::UndefinedRefPrefix`],
    /// never a variable error).
    fn lookup(&self, name: &str, ns_uri: Option<&str>) -> Result<Option<Value>, EvalError>;
}

/// Read-only view of the evaluation state handed to a registered function.
///
/// libxslt keeps TWO context nodes and a registered function can reach both:
///
/// * [`FnState::node`] is libxml2's `xpctxt->node` — the node the expression is
///   being evaluated against. A predicate REBINDS it to each candidate
///   (`xmlXPathNodeSetFilter`, xpath.c:9610) and restores it afterwards, so
///   inside a predicate it is the candidate. `generate-id()` with no argument
///   reads this one (functions.c:722 `ctxt->context->node`).
/// * [`FnState::xslt_node`] is libxslt's `tctxt->node` — the XSLT context node.
///   `current()` reads THIS (functions.c:1073 `xmlXPathNewNodeSet(tctxt->node)`),
///   and the XPath engine never touches it: predicate filtering moves only
///   `xpctxt->node`. So `current()` answers the same node everywhere in one
///   evaluation, including inside a predicate.
///
/// The two are equal at the start of every evaluation — libxslt installs
/// `xpctxt->node = tctxt->node` before each one (templates.c:80/149,
/// transform.c:365/414, xsltutils.c:1079, variables.c:855) — and diverge only
/// once a predicate runs.
#[derive(Debug, Clone, Copy)]
pub struct FnState {
    /// The XPath context node (`xpctxt->node`); the predicate candidate inside
    /// a filter, the evaluation's context node elsewhere.
    pub node: NodeRef,
    /// The XSLT context node (`tctxt->node`) — what `current()` answers. Fixed
    /// for the whole evaluation; [`Evaluator::eval`] sets it to the [`Context`]
    /// node and nothing below it rebinds it.
    pub xslt_node: NodeRef,
    /// 1-based proximity position.
    pub proximity_position: usize,
    /// Size of the context node list.
    pub context_size: usize,
}

/// A function registered by the XSLT layer or an extension module, evaluated
/// with its arguments already evaluated and node-set args sorted
/// (libxml2's `sort=1` at the call site, :10382 — the evaluator does the
/// sorting before calling [`FnResolver`]).
pub trait XsltFunction {
    /// Evaluate the call. `tree` is the document being walked (some XSLT and
    /// EXSLT functions need node identity or string-values); `state` is the
    /// evaluation context; `args` the evaluated arguments.
    fn call(&self, tree: &dyn Tree, state: &FnState, args: &[Value]) -> Result<Value, EvalError>;
}

/// The transform-context sink a PATTERN MATCH's own
/// `xsltTransformError` reaches through.
///
/// A registered function evaluated inside a match pattern raises through
/// `xsltTransformError(tctxt, NULL, NULL, …)` (functions.c:1061-1065): `node` is
/// NULL, so xsltPrintErrorContext falls back to `ctxt->inst` (xsltutils.c:700-
/// 701) — and `xsltTestCompMatch` pinned `inst` to `comp->node`, the element the
/// pattern was compiled from (pattern.c:977-979). The context line therefore
/// names THAT element, not the instruction being walked, which a resolver
/// reached from the matcher cannot compute on its own.
pub trait PatternErrorSink {
    /// Log `text` as an `xsltTransformError` pair whose context line names
    /// `owner` — the pattern's OWNING element (`comp->node`) — raise the state
    /// and return the [`EvalError`] the raiser propagates.
    fn log_pattern_error(&self, text: &str, owner: NodeRef) -> EvalError;
}

/// The transform-context sink a match PREDICATE's failed
/// evaluation reports through. libxslt's `xsltEvalXPathPredicate`
/// (templates.c:93-100) sets `ctxt->state = XSLT_STATE_STOPPED` when
/// `xmlXPathCompiledEval` returns NULL and RETURNS 0 — it raises NO
/// `xsltTransformError` pair, so the run ends STOPPED (rc 10), not ERROR, and
/// the WALK goes on (one engine-line pair PER CANDIDATE). The engine lines
/// themselves are libxml2's OWN (written at the raise), so the sink records
/// them and raises the FINAL state.
pub trait PatternStopSink {
    /// Record libxml2's engine lines for `err` and raise the FINAL state to
    /// STOPPED — the shape `xsltEvalXPathPredicate` leaves after a NULL eval.
    fn note_pattern_stop(&self, err: &EvalError);

    /// Record libxml2's lines for `err` and leave the state alone. That is all that happens when a
    /// pattern is evaluated as a whole expression (pattern.c:572-573).
    fn note_pattern_error(&self, err: &EvalError);
}

/// The nodes that a pattern selects in a document.
pub type SelectedNodes = Rc<NodeHashSet>;

/// The nodes that a pattern selected when it was evaluated over a whole document.
///
/// libxslt keeps them for one document per pattern, in the transform context (pattern.c:541-598). That is visible: a
/// pattern that asks for `current()` is answered for the first node it was tried on, and never again for the others.
pub trait PatternNodes {
    /// The nodes kept for `pattern`, any number that is its own during the transform, if they are of `doc`.
    fn kept(&self, pattern: usize, doc: DocId) -> Option<SelectedNodes>;
    /// Keep the nodes of `doc` in place of those kept before. Not done for result tree fragments.
    fn keep(&self, pattern: usize, doc: DocId, nodes: &SelectedNodes);
}

/// Resolves function names that are NOT part of the 27 XPath 1.0 core
/// functions — libxml2's registered-function table (`funcHash`,
/// `xmlXPathFunctionLookupNS` :4893), keyed by (name, ns_uri). libxslt fills
/// it with the XSLT functions `current`/`document`/`key`/`generate-id`/
/// `format-number`/`system-property`/`element-available`/`function-available`/
/// `unparsed-entity-uri` (functions.c:1090-1107, registered unprefixed) and
/// the EXSLT extension modules (extensions.c:631 `xmlXPathRegisterFuncNS`,
/// registered with their module URI — M3.x). The evaluator consults this
/// resolver BEFORE the built-in core functions, mirroring libxml2's single
/// hash table where libxslt's registrations can replace a core entry.
/// The namespaces in scope at an evaluation site, innermost declaration first
/// — libxslt's `xpathCtxt->namespaces` list, in `xmlGetNsList` order (2.11.9
/// tree.c:6036-6081). Shared (`Arc`) so a site can install one per evaluation
/// without copying: libxslt swaps the POINTER on the context and restores it
/// afterwards (transform.c:363-385, templates.c:81-84, pattern.c:563-566).
/// `Arc`, not `Rc`, because a COMPILED STYLESHEET carries it and this code hands
/// one from the compiler's stack thread to the caller — `Rc` is not `Send`.
pub type NsScope = Arc<[(String, String)]>;

pub trait FnResolver {
    /// The function registered under `local` in namespace `ns_uri` (None =
    /// unprefixed), or None when no such function is registered. For a
    /// prefixed call the evaluator resolves the prefix to `ns_uri` through
    /// the stylesheet namespaces first; an undefined prefix is
    /// [`EvalError::UndefinedRefPrefix`] (:13170-13183), never a lookup miss.
    fn lookup(&self, local: &str, ns_uri: Option<&str>) -> Option<&dyn XsltFunction>;

    /// The transform-context sink a PATTERN MATCH logs its own
    /// `xsltTransformError` pair through, or None when no transform is running
    /// (the library's own resolvers, and the matcher's stubs).
    ///
    /// libxslt pins `ctxt->inst = comp->node` around the WHOLE of
    /// `xsltTestCompMatch` (pattern.c:977-979, restored at :1101), so a function
    /// raising `xsltTransformError(tctxt, NULL, NULL, …)` DURING a match —
    /// `current()`'s arity (functions.c:1061-1065) — prints the context line of
    /// the element the pattern was compiled from, NOT of the instruction being
    /// walked. The matcher holds no transform context (matcher.rs:805-808), so
    /// the line is logged HERE and the owner node travels with it.
    fn pattern_error_sink(&self) -> Option<&dyn PatternErrorSink> {
        None
    }

    /// The transform-context sink a match PREDICATE's failed
    /// evaluation reports through, or None when no transform is running (the
    /// library's own resolvers, and the matcher's stubs). The matcher holds no
    /// transform context, so libxml2's engine lines and the STOPPED state
    /// travel through this (templates.c:93-100).
    fn pattern_stop_sink(&self) -> Option<&dyn PatternStopSink> {
        None
    }

    /// Where the matcher keeps the nodes of the patterns it evaluates over the whole document, or None when no
    /// transform is running.
    fn pattern_nodes(&self) -> Option<&dyn PatternNodes> {
        None
    }

    /// Replace the RESOLVED-REFERENCE namespace scope the registered functions
    /// see, returning the previous one so the caller restores it — libxslt's
    /// `xpathCtxt->namespaces` swap (templates.c:81-84: `comp->nsList` in, the
    /// caller's list back out). `key()`'s reference-side prefix is the only
    /// reader (functions.c:461 → `xmlXPathNsLookup`); every other registered
    /// function ignores it. The default does nothing, so a resolver that does
    /// not model the slot keeps whatever scope the caller installed.
    fn swap_ns_scope(&self, scope: Option<NsScope>) -> Option<NsScope> {
        let _ = scope;
        None
    }

    /// Replace the element that the messages of the functions name (`ctxt->inst`), and return the
    /// one before it. A match pattern puts its own element there (pattern.c:977-979).
    fn swap_inst(&self, inst: Option<NodeRef>) -> Option<NodeRef> {
        let _ = inst;
        None
    }
}

/// The XML namespace URI (`XML_XML_NAMESPACE`: the `xml` prefix special case and
/// the predefined `xml` namespace node).
pub const XML_NAMESPACE_URI: &str = "http://www.w3.org/XML/1998/namespace";

/// Evaluation context: the current node plus the position bookkeeping libxml2
/// keeps on `xmlXPathContext` (`node`, `proximityPosition`, `contextSize`).
/// [`Evaluator`] copies these into a mutable internal state at the start of an
/// evaluation. libxml2 2.11.9 has NO separate context-position field —
/// `position()` reads `proximityPosition` (xpath.c:8490) and `last()` reads
/// `contextSize` (:8463), so there is nothing else to carry here.
#[derive(Debug, Clone, Copy)]
pub struct Context {
    /// The current context node.
    pub node: NodeRef,
    /// 1-based proximity position; `position()` returns it (:8490) and number
    /// predicates compare against it.
    pub proximity_position: usize,
    /// Size of the context node list; `last()` returns it (:8463).
    pub context_size: usize,
}

/// The position or the size of a context that has none (-1 in C): a host may evaluate outside a transform.
pub const NO_POSITION: usize = usize::MAX;

/// Is `number` the position `at`, as a predicate asks it?
pub fn is_position(number: f64, at: usize) -> bool {
    number == if at == NO_POSITION { -1.0 } else { at as f64 }
}

impl Context {
    /// A context for a top-level evaluation: `node` as the context node, with
    /// proximity 1 and size 1 (libxslt's initial XPath context, variables.c:1130).
    pub fn top(node: NodeRef) -> Self {
        Context {
            node,
            proximity_position: 1,
            context_size: 1,
        }
    }
}

/// ONE value libxml2 left PUSHED on the XPointer evaluation
/// stack when a body failed, classified the way [`crate::xpointer`]'s two tail
/// lines classify it (xpointer-2.11.9.c:1372-1407).
///
/// The three classes are exactly the two tests the C makes:
/// * tail1 (:1372-1376) fires when the TOP of the stack is not a node-set;
/// * the drain loop (:1384-1402) counts an item unless it is a node-set whose
///   single node IS the context's document (`set->nodeNr != 1 ||
///   set->nodeTab[0] != ctx->doc`).
///
/// An [`EvalError::StackLeft`] payload is ordered FIRST ARGUMENT DEEPEST, like
/// libxml2's chained `XPATH_OP_ARG` steps (:10366-10388 — the FUNCTION op's
/// `ch1` is the LAST argument), so the last element is the top of the stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pushed {
    /// `XPATH_NUMBER` / `XPATH_STRING` / `XPATH_BOOLEAN` — the drain counts it
    /// (:1397-1398) and tail1 fires while it is on top.
    Scalar,
    /// An `XPATH_NODESET` the drain COUNTS (:1394-1396): any node-set that is
    /// not the document's own single-node set, an empty one included.
    Nodes,
    /// A single-node set holding the DOCUMENT node — the one shape the drain
    /// SKIPS (:1394-1396). In an XPointer body the context node IS the document
    /// (xpointer-2.11.9.c:1017), so `.` and `/` both produce it.
    Doc,
}

/// Evaluation error. The variants map to libxml2's `xmlXPathError` codes where
/// one exists; `Unsupported` marks expression forms the evaluator deliberately does not
/// evaluate yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvalError {
    /// `XPATH_UNDEF_PREFIX_ERROR` (:12014): a name-test prefix is not
    /// registered in the stylesheet namespaces.
    ///
    /// This is the NAME-TEST road only
    /// (`xmlXPathNodeCollectAndTest`, :12010-12015), where libxml2 RAISES
    /// `XPATH_UNDEF_PREFIX_ERROR` through `xmlXPathErr` and the `XPath error :
    /// Undefined namespace prefix` line follows. A prefixed variable or function
    /// reference with an unbound prefix is [`Self::UndefinedRefPrefix`], which
    /// prints a DEBUG line and raises NOTHING.
    UndefinedPrefix(String),
    /// A prefixed VARIABLE or FUNCTION reference whose prefix is unbound — `XPATH_OP_VARIABLE`
    /// (xpath-2.11.9.c:13117-13127) and `XPATH_OP_FUNCTION` (:13170-13177). libxml2 does NOT raise
    /// there. It prints `xmlXPathCompOpEval: <kind> <name> bound to undefined prefix <prefix>`
    /// straight through `xmlGenericError` (no channel prefix, no dump block) and sets `ctxt->error`
    /// itself, so the cascade stops with NO `XPath error :` line. Probed h01 (`$u:x`) and probe2.py
    /// f03/f04 (`u:f()`, `t:f()`).
    ///
    /// Payload: `kind` is `"variable"` or `"function"`, then the reference's
    /// local name and its prefix.
    ///
    /// BOXED, and that is load-bearing: unboxed the variant is 56 bytes and
    /// [`EvalError`] grows 32 → 64, which doubles every `Result<Value, EvalError>`
    /// frame and OVERFLOWS the stack in the deep-recursion tests
    /// (`runtime::tests::dyn_map_recursion_answers_an_empty_node_set` and its
    /// neighbours run the evaluator hundreds of levels deep against the shared
    /// dyn_depth budget). A `Box` keeps the payload at 8 bytes, so the enum stays
    /// 32. The allocation happens only on the error path.
    UndefinedRefPrefix(Box<(&'static str, String, String)>),
    /// `XPATH_INVALID_TYPE`: a step's context object or a union operand is not
    /// a node-set, or a filter's target is not a node-set (:13335, :13049);
    /// also a core function whose argument is not the type it requires
    /// (`CHECK_TYPE`, xpathInternals.h:260).
    ///
    /// This is the code a REGISTERED function raises — the
    /// libxslt/libexslt road, whose stderr line is NOT automatic. See
    /// [`Self::EngineInvalidType`] for the rule and the measurement.
    InvalidType,
    /// `XPATH_INVALID_ARITY` (xpathInternals.h:279 `CHECK_ARITY`): a core
    /// function called with the wrong number of arguments.
    ///
    /// The REGISTERED-function twin of [`Self::InvalidType`], same
    /// rule — no automatic line.
    InvalidArity,
    /// [`Self::InvalidType`] raised by LIBXML2'S OWN engine, the
    /// one kind of raise whose stderr line the transform prints.
    ///
    /// The rule is WHERE the C writes the line, not which code it raises:
    /// `xmlXPathErr` (2.11.9 xpath.c:705) prints the message-table entry
    /// (:604-633, `"Invalid type\n"` at :616) AT THE RAISE, while libxslt's own
    /// functions that set `ctxt->error = XPATH_INVALID_TYPE` DIRECTLY print
    /// NOTHING (and disarm the FUNC op's stack check, :13197-13199). Everything
    /// THIS crate raises is libxml2's own code, so every one of them went
    /// through `xmlXPathErr`: the core functions' `CHECK_TYPE` sites (:8519,
    /// :8675, :8733, :8793, :8963, :8998, :9033, :9543), the COLLECT basis's
    /// `CHECK_TYPE0(XPATH_NODESET)` (:12005 — `$v//a` over an RTF), the union
    /// (:13049) and the filter (:13335).
    ///
    /// Measured: `core-type` and `rtf-axis` PRINT `XPath error : Invalid type`, while
    /// `unparsed-arity`, `current-arity` and `generate-id-type` (functions.c:582, :213, :727) print
    /// NOTHING — so a blanket map of [`Self::InvalidType`] is wrong in one direction and the marker
    /// is what tells the two roads apart (this code marks the libxslt sites that DO call
    /// `xmlXPathErr`).
    EngineInvalidType,
    /// [`Self::InvalidArity`] raised by LIBXML2'S OWN engine, the twin of
    /// [`Self::EngineInvalidType`] (`"Invalid number of arguments\n"`, xpath.c:617). The core
    /// functions' `CHECK_ARITY` sites (:8515, :8669, :8728, :8787, :9027, :9060, …) all raise
    /// through `xmlXPathErr`. Probed `invalid-arity` and `probe3.py` `core-arity` print the line,
    /// `unparsed-arity` does not.
    EngineInvalidArity,
    /// `XPATH_UNDEF_VARIABLE_ERROR` (:13113): a variable reference with no
    /// registered value.
    UndefinedVariable(String),
    /// `XPATH_UNKNOWN_FUNC_ERROR` (:13189): a function name that neither the
    /// [`FnResolver`] nor the core library knows.
    UnknownFunction(String),
    /// `XPATH_RECURSION_LIMIT_EXCEEDED` (:112-117, :10759): expression nesting
    /// deeper than [`MAX_RECURSION_DEPTH`], or — a function call whose
    /// chained arguments (:8613) descend past it. The EVAL one is the
    /// deepest compiled op libxml2 would ENTER ([`compiled_op_depth`]), a property
    /// of the expression alone, so it is checked once up front in
    /// [`Evaluator::eval`] instead of being threaded through the evaluator. (The
    /// COMPILE-time twin, is the parser's own `xpctxt->depth += 10` per
    /// nested `xmlXPathCompileExpr`, :10929-10935.)
    RecursionLimit,
    /// `XPATH_INVALID_CTXT_SIZE` (:8463-8467): `last()` where there is no list ([`NO_POSITION`]).
    NoContextSize,
    /// `XPATH_INVALID_CTXT_POSITION` (:8490-8494): `position()` where there is no list.
    NoContextPosition,
    /// `XPATH_STACK_ERROR` (2.11.9 xpath.c:13197-13199, 2.16.0 :11009-11011):
    /// after a function call the value stack MUST hold exactly one more entry
    /// than before it (`ctxt->valueNr != frame + 1`). A module function that
    /// RETURNS EARLY without popping every argument trips it, so libxslt's
    /// transform FAILS rather than answering — libexslt/strings.c:248-252
    /// (encode-uri) and :298-302 (decode-uri) do exactly that when the encoding
    /// argument is not "UTF-8" (oracle-probed). Our resolver hands the
    /// arguments over as a `Vec` and takes ONE value back, so the leftover is
    /// modelled by the `Err` itself.
    StackError,
    /// A function-call raise whose ARGUMENTS were already
    /// PUSHED on libxml2's value stack, so [`crate::xpointer::eval_raise`] can
    /// answer the two `xmlXPtrEval` TAIL lines (:1372-1407) as well as the raise
    /// itself.
    ///
    /// libxml2 evaluates every `XPATH_OP_ARG` step BEFORE the FUNCTION step (:13140-13145), and the
    /// checks that fail here raise WITHOUT popping: `CHECK_ARITY` (:8515) and the CHECK_TYPE sites
    /// read `ctxt->value` and raise before their `valuePop` (:8516-8519, :8671-8675). So at any
    /// raise inside a call all `n` arguments are on the stack, `probe2.py` q01-q05, with no
    /// exception.
    ///
    /// Our evaluator has NO value stack. [`Evaluator::eval_function`]
    /// runs the ARG step ONCE and hands the same values to the dispatch and to
    /// [`Evaluator::pushed_args`], so the record is classified from what is already
    /// evaluated — nothing is re-evaluated on the failure path (a second run would
    /// print a second line for an argument that logs while it SUCCEEDS).
    ///
    /// Payload: the raise itself (so every other consumer still sees
    /// `InvalidArity` / `InvalidType` / `UnknownFunction` through
    /// [`Self::unwrap_stack_left`]) and the pushed values, first argument
    /// deepest. BOXED like [`Self::UndefinedRefPrefix`]: unboxed the variant is
    /// far wider than 32 bytes and the deep-recursion unit tests
    /// (`runtime::tests::dyn_map_recursion_answers_an_empty_node_set` and its
    /// neighbours) would stack-overflow.
    StackLeft(Box<(EvalError, Vec<Pushed>)>),
    /// A FATAL error raised OUTSIDE libxml2's XPath error codes: libxslt's `xsltTransformError`
    /// (xsltutils.c:762-772) prints the message and sets `ctxt->state = XSLT_STATE_ERROR`, which
    /// makes `xsltApplyStylesheetInternal` NULL the result — the transform FAILS even though the
    /// XPath evaluation itself may still return an object. Only sites that raise it carry this
    /// variant (enumerated every one by oracle probed probe1):
    ///   - the variable-lookup miss: variables.c:2349-2358
    ///     "Variable '%s' has not been declared." (W12/W18);
    ///   - key()'s arity (functions.c:374-379, W13/W14), unbound reference
    ///     prefix (:459-467);
    ///   - generate-id()'s non-node-set arg (:727-731) and arity (:745-749);
    ///   - system-property()'s arity (:849-854) and non-string arg (:855-860);
    ///   - element-available()'s arity (:944-949);
    ///   - function-available()'s arity (:1010-1015).
    ///
    /// Everything else — including unparsed-entity-uri()'s arity (:579-584, `xsltGenericError` to
    /// stderr ONLY, W9) and every XPath ENGINE failure — returns NULL instead, which a tolerant
    /// caller swallows (numbers.c:808 — `xsl:number/@value`). The
    /// payload names the prefix or reason, for the message only.
    TransformError(String),
    /// `XPATH_EXPR_ERROR` — an expression that will not COMPILE. libexslt's `saxon:expression` sets
    /// it when `xmlXPathCtxtCompile` returns
    /// NULL (saxon.c:102-106), and libxslt's `xsltEvalXPathString` then reports
    /// "XPath evaluation returned no result." and stops the transform, exactly
    /// like every other engine failure. The payload names the bad expression.
    ExprError(String),
    /// An expression form not evaluated yet. The payload names the construct.
    /// (The XSLT functions `current`/`key`/`document`/… and extension
    /// functions are no longer routed here — they go through [`FnResolver`]; their implementations
    /// arrive with.14/M3.x.)
    Unsupported(&'static str),
}

impl EvalError {
    /// The raise INSIDE a [`Self::StackLeft`], or `self` when
    /// there is none. Every consumer that only cares about the CODE goes through
    /// here, so wrapping a raise never changes what it means downstream.
    pub fn unwrap_stack_left(&self) -> &EvalError {
        match self {
            EvalError::StackLeft(inner) => &inner.0,
            other => other,
        }
    }

    /// The values a [`Self::StackLeft`] left pushed, or an empty
    /// slice when there is no stack record at all.
    pub fn pushed(&self) -> &[Pushed] {
        match self {
            EvalError::StackLeft(inner) => &inner.1,
            _ => &[],
        }
    }
}

/// XPATH_MAX_RECURSION_DEPTH (xpath.c:106-117): 500 in a FUZZING build, **1000 on `_WIN32`**
/// ("Windows typically limits stack size to 1MB") and 5000 anywhere else. The Windows branch is the
/// one the observable behaviour pins — measures the oracle rejecting a flat `concat("t1", ..,
/// "tN")` at exactly N=998 (N=997 goes through) and rejecting 100-level nesting at COMPILE time
/// (N=99 passes; `xmlXPathCompileExpr` adds 10 per level, :9098, so 10·100 = 1000).
#[cfg(windows)]
pub const MAX_RECURSION_DEPTH: usize = 1000;

/// The non-`_WIN32` branch of xpath.c:112-117.
#[cfg(not(windows))]
pub const MAX_RECURSION_DEPTH: usize = 5000;

/// Mutable evaluation state (libxml2's `xmlXPathContext` position fields).
/// `position()` returns [`State::proximity_position`]
/// and `last()` returns [`State::context_size`] (xpath.c:8490/8463) — libxml2
/// 2.11.9 carries no separate context position, so there is no extra field.
///
/// There is no recursion-depth counter: inside one evaluation libxml2's
/// `ctxt->context->depth` is a property of the COMPILED EXPRESSION, so
/// [`compiled_op_depth`] computes its deepest entry once, up front, in
/// [`Evaluator::eval`]. What evaluations around this one add is in [`crate::depth`].
#[derive(Debug, Clone)]
struct State<'e> {
    /// The whole expression: the place of a function call in it tells how deep the call is.
    top: Option<&'e Expr>,
    /// Only true or false is asked for, so the first op does not count.
    test: bool,
    node: NodeRef,
    /// libxslt's `tctxt->node` — the XSLT context node `current()` answers.
    /// Set once at [`Evaluator::eval`] from [`Context::node`] and NEVER
    /// rebound: a predicate moves [`State::node`] only (xpath.c:9610).
    xslt_node: NodeRef,
    proximity_position: usize,
    context_size: usize,
}

/// How a step's predicates are applied (`xmlXPathNodeCollectAndTest` :12134).
#[derive(Debug, Clone)]
enum PredPlan {
    /// No predicates.
    None,
    /// A single positional `[n]` (`hasAxisRange`): the traversal adds only the
    /// n-th hit per context node; `n <= 0` adds nothing. No filter is applied.
    AxisRange(i32),
    /// Sequential `NodeSetFilter` applications `(pred index, minPos, maxPos)`.
    /// `maxPos == usize::MAX` keeps every true node (libxml2's `(1, nodeNr)`
    /// range, which never truncates because a node's rank among the true ones
    /// cannot exceed the set size).
    Filters(Vec<(usize, usize, usize)>),
}

/// The XPath evaluator over a [`Tree`] and a prefix resolver, plus the
/// optional XSLT-layer hooks: variable resolution and registered
/// functions. libxml2 models both as tables on the XPath context
/// (`varHash`/`varLookupFunc`, `funcHash`/`funcLookupFunc`); `None` here
/// mirrors an empty table — variables raise [`EvalError::UndefinedVariable`]
/// and non-core functions [`EvalError::UnknownFunction`].
#[derive(Clone, Copy)]
pub struct Evaluator<'a> {
    /// The document tree.
    pub tree: &'a dyn Tree,
    /// The stylesheet prefix → URI resolver.
    pub prefixes: &'a dyn PrefixResolver,
    /// Variable resolver (libxslt's `xsltVariableLookup`); None = no variables.
    pub vars: Option<&'a dyn VarResolver>,
    /// Function resolver (libxslt's XSLT + extension registrations);
    /// None = only the 27 core functions resolve.
    pub funcs: Option<&'a dyn FnResolver>,
    /// Where libxml2's OWN per-code stderr line goes, or None when
    /// the engine must stay silent (a library fixture, the XPointer context,
    /// a match pattern). See [`EngineLog`].
    pub log: Option<&'a dyn EngineLog>,
}

/// The sink libxml2's XPath engine writes its OWN error lines to.
///
/// Ground truth (libxml2 2.11.9): every raise inside the evaluator goes through `xmlXPathErr`
/// (xpath.c:705), which prints the message-table entry (:604-633) as `<domain> error : <message>`
/// through libxml2's generic-error channel (error.c:347/403/413), and TWO sites print a bare
/// `xmlGenericError` line first (the function op's "not found", :13182-13185). The line is written
/// AT THE RAISE, so it lands BEFORE whatever the XSLT site the expression belongs to logs next, and
/// it is written EVEN WHEN the site swallows the NULL (`xsl:number`'s `@value`, numbers.c:808 : the
/// judge answers the line with rc 0 and an empty result).
///
/// ONCE PER EVALUATION: `xmlXPathErr` reports only the FIRST error of a parser
/// context (:719-720 `if (ctxt->error != 0) return;`), and libxslt hands every
/// `select` a FRESH one (`xmlXPathParserContextNew`, so `error` starts at 0).
/// [`Evaluator::eval`] is that boundary — the evaluator unwinds at the first
/// `Err` and nothing inside it calls `eval` again — so reporting here is
/// exactly the C's rule, with no extra guard. A road that evaluates the
/// expression PER NODE (`xsl:sort`'s key loop, xsltutils.c:1075-1139) reports
/// once PER node, matching the C.
///
/// The DEFAULT-shaped `None` keeps every other road silent: the XPointer
/// context registers no error handler of its own, and `crate::xpointer`'s
/// `eval_raise` builds the same lines for it from the [`EvalError`] alone.
pub trait EngineLog {
    /// Report the lines libxml2 would write for `err`. Implementations decide
    /// WHICH codes have a line of their own — the three already hooked
    /// elsewhere (`UndefinedPrefix`, `UndefinedVariable`,
    /// `UndefinedRefPrefix`) must NOT be reported twice.
    fn engine_error(&self, err: &EvalError);
}

impl<'a> Evaluator<'a> {
    /// An evaluator with no variable/function resolvers installed — the
    /// shape a bare libxml2 context has before libxslt registers its
    /// functions and variables.
    pub fn new(tree: &'a dyn Tree, prefixes: &'a dyn PrefixResolver) -> Self {
        Evaluator {
            tree,
            prefixes,
            vars: None,
            funcs: None,
            log: None,
        }
    }
}

impl<'a> Evaluator<'a> {
    /// Evaluate `expr` against `ctx`, returning the value. The public entry:
    /// libxslt compiles every `select` through `xmlXPathCtxtCompile` with
    /// `sort=1` (:14214), so a node-set result is sorted into document order
    /// here (the SORT op, :13344, sorts only when there is more than one node).
    pub fn eval(&self, expr: &Expr, ctx: &Context) -> Result<Value, EvalError> {
        // The depth depends only on the COMPILED EXPRESSION, so a caller that
        // holds just the AST pays the walk here. The engine-start compile of a
        // `select` computes it ONCE and stores it on the compiled instruction,
        // then calls [`Self::eval_with_depth`] — no per-eval AST walk.
        self.eval_with_depth(expr, compiled_op_depth(expr), ctx)
    }

    /// Evaluate `expr` against `ctx` with the recursion depth the CALLER
    /// already computed ([`compiled_op_depth`]). Identical to [`Self::eval`]
    /// except the depth arrives ready — the runtime hands the depth stored on
    /// the compiled instruction, so the per-eval AST walk is gone.
    pub fn eval_with_depth(
        &self,
        expr: &Expr,
        depth: usize,
        ctx: &Context,
    ) -> Result<Value, EvalError> {
        self.eval_counted(expr, depth, ctx, false)
    }

    /// [`Self::eval_with_depth`] for a `test`, of which only true or false is asked. `depth` is its
    /// [`compiled_test_depth`].
    pub fn eval_test(&self, expr: &Expr, depth: usize, ctx: &Context) -> Result<Value, EvalError> {
        self.eval_counted(expr, depth, ctx, true)
    }

    fn eval_counted(
        &self,
        expr: &Expr,
        depth: usize,
        ctx: &Context,
        test: bool,
    ) -> Result<Value, EvalError> {
        // The XPATH_STREAMING road compiles NO ops at all (xpath.c:14091-14101)
        // — no SORT op — so the `//.`-shaped marker IS the preorder walk, already
        // in document order. It never reaches the depth check (libxml2 enters no
        // compiled op, so the recursion limit cannot fire) and never the sort
        // below (the ext comparator would re-invert the walk).
        if let Expr::StreamWalk { from_root, prepend } = expr {
            return Ok(Value::Nodes(
                self.stream_walk(*from_root, *prepend, ctx.node),
            ));
        }
        // The MULTI-step ANY family (`//a//.`) also takes the stream road, but
        // it is not the single-ANY preorder walk: the judge's walk yields the
        // SAME node set the normal road builds, only in DOCUMENT order. Evaluate
        // the body normally (its own depth check runs inside the recursive call)
        // and re-order with the plain document-order comparator instead of the
        // ext one. `compiled_op_depth` charges this marker the body's depth, so
        // the recursion limit still fires on a deep body.
        if let Expr::StreamDocOrder { inner } = expr {
            let mut value = self.eval_counted(inner, depth, ctx, test)?;
            if let Value::Nodes(nodes) = &mut value {
                if nodes.len() > 1 {
                    self.sort_doc_order(nodes);
                }
            }
            return Ok(value);
        }
        let mut state = State {
            top: Some(expr),
            test,
            node: ctx.node,
            // libxslt installs `xpctxt->node = tctxt->node` before every
            // evaluation (templates.c:80/149, transform.c:365/414,
            // xsltutils.c:1079, variables.c:855), so the two start out equal —
            // and only a predicate ever separates them.
            xslt_node: ctx.node,
            proximity_position: ctx.proximity_position,
            context_size: ctx.context_size,
        };
        // libxslt checks and bumps `ctxt->context->depth` on every
        // compiled op it enters (xpath-2.11.9.c:12947-12949) and raises
        // `XPATH_RECURSION_LIMIT_EXCEEDED` at `XPATH_MAX_RECURSION_DEPTH`
        // (:112-117 — 1000 on `_WIN32`). That deepest entry depends only on the
        // COMPILED EXPRESSION, so it is computed from the AST up front
        // ([`compiled_op_depth`]) instead of being threaded through the
        // evaluator. An evaluation inside a function call goes on counting from there.
        if crate::depth::current() + depth >= MAX_RECURSION_DEPTH {
            // REPORTED — the line IS libxml2's own, and this road DOES reach it. The C's check sits
            // in `xmlXPathCompOpEval` itself (2.11.9 :12944-12949) and raises through `XP_ERROR0` →
            // `xmlXPathErr` (:790-793), so the table line ("Recursion limit exceeded", :658) is
            // written AT THE RAISE: before the XSLT site's pair, and even when the site swallows
            // the NULL (`xsl:number`). MEASURED + `probe3.py`: the shape that filed this as
            // unmeasured nested `concat(` PARENS, and libxml2's COMPILER charges 10 levels per
            // `'('` (:9098), so it dies at COMPILE time and never enters an op. A left-deep chain
            // has NO compile-time depth but is evaluated one level per link, so 1000 `1 + 1 + …`
            // terms trip it at rc 10 (999 answers) on the value-of, for-each, if, choose,
            // apply-templates, AVT, predicate, global-variable, copy-of and xsl:number roads, and
            // TWICE on `xsl:sort` (once per node).
            let err = EvalError::RecursionLimit;
            if let Some(log) = self.log {
                log.engine_error(&err);
            }
            return Err(err);
        }
        // The C raises through `xmlXPathErr`, which writes the
        // message-table line AT THE RAISE and only ONCE per parser context
        // (:719-720). This is that boundary: the evaluator unwinds at the first
        // `Err`, so the sink sees the error exactly once per evaluation.
        let mut value = match self.eval_expr(expr, &mut state) {
            Ok(v) => v,
            Err(e) => {
                if let Some(log) = self.log {
                    log.engine_error(&e);
                }
                return Err(e);
            }
        };
        if let Value::Nodes(nodes) = &mut value {
            if nodes.len() > 1 {
                self.sort(nodes);
            }
        }
        Ok(value)
    }

    /// Evaluate one expression node. The recursion depth is bounded up front by
    /// [`compiled_op_depth`] in [`Evaluator::eval`]: every AST shape
    /// charges at least one compiled-op level per level of nesting, so the
    /// up-front check also bounds how deep this recursion can go.
    fn eval_expr(&self, expr: &Expr, state: &mut State) -> Result<Value, EvalError> {
        self.eval_expr_inner(expr, state)
    }

    fn eval_expr_inner(&self, expr: &Expr, state: &mut State) -> Result<Value, EvalError> {
        match expr {
            Expr::Path(path) => self.eval_path(path, state),
            // The stream marker is only produced at the TOP level and answered
            // by `eval_with_depth` before the sort; this arm keeps the match
            // exhaustive (streampat compiles whole expressions, so a nested
            // occurrence cannot arise).
            Expr::StreamWalk { from_root, prepend } => Ok(Value::Nodes(
                self.stream_walk(*from_root, *prepend, state.node),
            )),
            // `eval_with_depth` answers this marker before the sort, so this arm
            // only keeps the match exhaustive; evaluating the body is the sane
            // fallback if it were ever reached here.
            Expr::StreamDocOrder { inner } => self.eval_expr(inner, state),
            // The parentheses are a COMPILER artefact (the nested SORT
            // of `xmlXPathCompileExpr(ctxt, 1)`, xpath-2.11.9.c:10417), not a
            // value operation — evaluating the group IS evaluating its body.
            // A group sorts its nodes (xpath.c:10417 and :10957). Nodes of several documents have no order of their own,
            // so another sort further out can't make up for it.
            Expr::Grouped(inner) => {
                let mut value = self.eval_expr(inner, state)?;
                if let Value::Nodes(nodes) = &mut value
                    && nodes.len() > 1
                {
                    self.sort(nodes);
                }
                Ok(value)
            }
            Expr::Union(lhs, rhs) => self.eval_union(lhs, rhs, state),
            Expr::Filter { target, predicates } => self.eval_filter(target, predicates, state),
            Expr::Literal(s) => Ok(Value::Str(s.clone())),
            Expr::Number(n) => Ok(Value::Number(*n)),
            Expr::Or(lhs, rhs) => self.eval_or(lhs, rhs, state),
            Expr::And(lhs, rhs) => self.eval_and(lhs, rhs, state),
            Expr::Equal { lhs, rhs, eq } => {
                // `. = 'text'` is the usual comparison: no copy of the text.
                if let (other, Expr::Literal(text)) | (Expr::Literal(text), other) =
                    (&**lhs, &**rhs)
                    && !matches!(other, Expr::Literal(_))
                {
                    let value = self.eval_expr(other, state)?;
                    return Ok(Value::Bool(self.value_eq_text(&value, text, !eq)));
                }
                let a = self.eval_expr(lhs, state)?;
                let b = self.eval_expr(rhs, state)?;
                Ok(Value::Bool(self.values_eq(a, b, !eq)))
            }
            Expr::Relational { lhs, rhs, op } => {
                let a = self.eval_expr(lhs, state)?;
                let b = self.eval_expr(rhs, state)?;
                Ok(Value::Bool(self.values_cmp(a, b, *op)))
            }
            Expr::Additive { lhs, rhs, plus } => {
                let mut a = self.eval_expr(lhs, state)?;
                let mut b = self.eval_expr(rhs, state)?;
                let va = self.cast_to_number(&mut a);
                let vb = self.cast_to_number(&mut b);
                Ok(Value::Number(if *plus { va + vb } else { va - vb }))
            }
            Expr::Multiplicative { lhs, rhs, op } => {
                let mut a = self.eval_expr(lhs, state)?;
                let mut b = self.eval_expr(rhs, state)?;
                let va = self.cast_to_number(&mut a);
                let vb = self.cast_to_number(&mut b);
                Ok(Value::Number(match op {
                    MulOp::Star => va * vb,
                    MulOp::Div => va / vb,
                    // :7576 — a zero divisor is NaN (the explicit check also
                    // stands in for the C sanitizer attribute around the
                    // divide); otherwise C `fmod` semantics (truncating
                    // remainder, sign of the dividend) = Rust's `%` on f64.
                    MulOp::Mod => {
                        if vb == 0.0 {
                            f64::NAN
                        } else {
                            va % vb
                        }
                    }
                }))
            }
            Expr::Unary { expr, negate } => {
                let mut value = self.eval_expr(expr, state)?;
                let n = self.cast_to_number(&mut value);
                // :7449 ValueFlipSign — odd '-' runs flip the sign of the
                // number cast; even runs are the identity cast (:13007 value 3,
                // so `--x` is NOT double negation).
                Ok(Value::Number(if *negate { -n } else { n }))
            }
            Expr::Variable(q) => self.eval_variable(q),
            Expr::Function { name, args } => self.eval_function(name, args, state),
        }
    }

    /// [1]/[2]/[3] LocationPath: establish the basis node-set, then apply each
    /// step. The basis mirrors libxml2's ROOT / NODE / filtered-expr ops.
    fn eval_path(&self, path: &Path, state: &mut State) -> Result<Value, EvalError> {
        // Most paths start at one node: no list for that.
        let start;
        let basis;
        let mut context: &[NodeRef] = match &path.basis {
            // libxml2 pushes `ctxt->context->doc` (xpath.c:8436) — the context
            // node's document, so a `/` step from a fragment context roots in
            // the fragment (TreeSet dispatches by `state.node.doc`).
            Basis::Root => {
                start = [self.tree.root_of(state.node)];
                &start
            }
            Basis::Context => {
                start = [state.node];
                &start
            }
            Basis::Expr(inner) => match self.eval_expr(inner, state)? {
                // NODESET only — the basis feeds the first COLLECT, whose
                // CHECK_TYPE0(XPATH_NODESET) (:12005) rejects an RTF basis
                // (probe: `select="$v//a"` fails on the oracle).
                Value::Nodes(nodes) => {
                    if path.steps.is_empty() {
                        return Ok(Value::Nodes(nodes));
                    }
                    basis = nodes;
                    &basis
                }
                _ => return Err(EvalError::EngineInvalidType),
            },
        };
        let mut found = Vec::new();
        // libxml2's xmlXPathOptimizeExpression (:14110-14163) folds a bare
        // `descendant-or-self::node()` step into its successor: the successor's
        // collect re-points at the dos step's OWN context (the dos COLLECT is
        // left unreachable) and its axis becomes descendant (child/descendant)
        // or descendant-or-self (self/dos). Running both collects instead feeds
        // the successor one context node per node of the preorder set — a
        // different pre-sort order, observable because the node-set comparator
        // is not a total order (text/comment/PI re-anchor to a helper element,
        // which can invert a pair against document order).
        let mut i = 0;
        while i < path.steps.len() {
            if i >= 1 && step_folded_into_next(path, i - 1) {
                // step i IS the folded successor: rewrite its axis. The C's `default: break` leaves any
                // other axis alone; those never reach here (step_folded_into_next only folds the four).
                let axis = match path.steps[i].axis {
                    Axis::Child | Axis::Descendant => Axis::Descendant,
                    Axis::SelfAxis | Axis::DescendantOrSelf => Axis::DescendantOrSelf,
                    other => other,
                };
                found = self.collect_step(&path.steps[i], axis, context, state)?;
                context = &found;
            } else if !step_folded_into_next(path, i) {
                // step i is not absorbed by its successor: run it as written.
                let step = &path.steps[i];
                found = self.collect_step(step, step.axis, context, state)?;
                context = &found;
            }
            // else: step i is the bare dos step the successor folds away — it is
            // not run; the successor rewrites the axis and runs in its place.
            i += 1;
        }
        // Without a step the path is its basis.
        Ok(Value::Nodes(if path.steps.is_empty() {
            context.to_vec()
        } else {
            found
        }))
    }

    /// The XPATH_STREAMING road's preorder walk for a `//.`-shaped marker
    /// (xpath.c:13625-13850). The walk visits the tree in DOCUMENT order and
    /// collects every node it pushes — element, text, comment and PI (the ANY
    /// node step matches all of them, and `eval_all_nodes` is set whenever an
    /// ANY branch exists, pattern.c:2309-2320) — with no ext sort. `from_root`
    /// starts at the document node and ADDS it (the "//." document push,
    /// pattern.c:1876-1884); otherwise it starts at the context node and
    /// EXCLUDES it, answering the EMPTY set for a context node that is not
    /// element or document (xpath.c:13685-13714 — our tree has no
    /// document-fragment/html kinds). `prepend` adds the context node FIRST,
    /// the min_depth == 0 case for a bare `.` alternative
    /// (xpath.c:13663-13678); it is only ever true on the current-kind road.
    fn stream_walk(&self, from_root: bool, prepend: bool, context: NodeRef) -> Vec<NodeRef> {
        let mut out = Vec::new();
        let start;
        if from_root {
            // A from-root ANY branch matches the document node itself, so the
            // document push adds it before the walk. A bare `.` alternative —
            // the only prepend source — is current-kind and can never mix into
            // this road, so the node is added exactly once either way.
            start = self.tree.root_of(context);
            out.push(start);
        } else {
            if prepend {
                // min_depth == 0: the context node is added BEFORE the
                // context-type check below (xpath.c:13676 precedes :13685).
                out.push(context);
            }
            match self.tree.kind(context) {
                // xpath.c:13687-13691 — element and document contexts walk;
                // every other type leaves `cur` NULL and the result empty
                // (:13713-13714).
                Kind::Root | Kind::Element => start = context,
                _ => return out,
            }
        }
        // The walk never pushes its start node, so collect from its children.
        for child in self.tree.children(start) {
            self.stream_collect(child, &mut out);
        }
        out
    }

    /// One node of the stream walk: collect it when the ANY node step pushes it
    /// (element, text, comment, PI — xpath.c:13751-13763), then descend. An
    /// entity reference is descended into but never pushed (the walk's `default`
    /// case, :13785-13786); attributes and namespace declarations are not in the
    /// children chain at all (Tree::children), so the walk never sees them.
    fn stream_collect(&self, n: NodeRef, out: &mut Vec<NodeRef>) {
        match self.tree.kind(n) {
            Kind::Element | Kind::Text | Kind::Comment | Kind::Pi => out.push(n),
            _ => {}
        }
        for child in self.tree.children(n) {
            self.stream_collect(child, out);
        }
    }

    /// Union (`XPATH_OP_UNION` :13037): both operands must be plain node-SETS
    /// (:13045-13046 — an RTF operand is rejected; probe: `$v|doc/b` fails on
    /// the oracle); the second is merged into the first with the frozen-prefix
    /// dedup. No sorting here — the caller's sort site (top level / filter
    /// target) orders it.
    fn eval_union(&self, lhs: &Expr, rhs: &Expr, state: &mut State) -> Result<Value, EvalError> {
        let left = self.eval_expr(lhs, state)?;
        let right = self.eval_expr(rhs, state)?;
        match (left, right) {
            (Value::Nodes(mut a), Value::Nodes(b)) => {
                self.merge(&mut a, &b, true);
                Ok(Value::Nodes(a))
            }
            _ => Err(EvalError::EngineInvalidType),
        }
    }

    /// [20] FilterExpr: evaluate the target (sorted — the parenthesised primary
    /// expression site, :10417), then apply the predicates as filters. A filter
    /// is never axis-range optimized (`xmlXPathIsPositionalPredicate`'s BIG NOTE
    /// at :11889: "not intended for XPATH_OP_FILTER yet"), so every predicate is
    /// a keep-all `NodeSetFilter`; a positional `[n]` selects through its
    /// number conversion (`n == proximityPosition`).
    ///
    /// The `CHECK_TYPE0(XPATH_NODESET)` at :13335 is NOT unconditional. Two positional fast paths
    /// (:13220 `()[1]`, :13265 `()[last()]`) run BEFORE it and `break` past it, so a target that is
    /// not a node-set is answered with its own value instead of raising InvalidType. Which target
    /// shapes reach them is decided at COMPILE time by the op the group leaves in `comp->last` —
    /// see [`filter_bypasses_type_check`]. Measured (36 shapes): `(1 + 2)[1]` → `3`,
    /// `(count(//a))[1]` → `3`, `(last())[1]` → `1`, `((1 + 2)[last()])[1]` → `3`, while `(1)[1]`,
    /// `count(//a)[1]`, `(1 + 2)[0]`, `(1 + 2)[(last())]` and `((1 + 2)[1])[1]` all still raise.
    fn eval_filter(
        &self,
        target: &Expr,
        predicates: &[Expr],
        state: &mut State,
    ) -> Result<Value, EvalError> {
        let mut value = self.eval_expr(target, state)?;
        if let Value::Nodes(nodes) = &mut value {
            if nodes.len() > 1 {
                self.sort(nodes);
            }
        }
        if predicates.is_empty() {
            return Ok(value);
        }
        // The fast paths took over: the target's value IS the answer and
        // the predicate expression is never evaluated. For a node-set the fast
        // path keeps the first (last) node, which is exactly what the positional
        // predicate selects, so the road below stays the shared one.
        if filter_bypasses_type_check(target, predicates) {
            return self.filter_nodes_or_value(value, predicates, state);
        }
        // NODESET only — the filter op's CHECK_TYPE0(XPATH_NODESET) (:13335, and
        // :12914 on the filter-first path) rejects an RTF target (probe: `$v[1]`
        // fails on the oracle).
        match value {
            Value::Nodes(_) => self.filter_nodes_or_value(value, predicates, state),
            _ => Err(EvalError::EngineInvalidType),
        }
    }

    /// Apply every predicate to a node-set target, one `NodeSetFilter` at a time
    /// (:13336-13341). Shared by the checked road and the fast road.
    fn filter_nodes_or_value(
        &self,
        value: Value,
        predicates: &[Expr],
        state: &mut State,
    ) -> Result<Value, EvalError> {
        match value {
            Value::Nodes(mut nodes) => {
                for pred in predicates {
                    let size = nodes.len();
                    if let Err(e) = self.node_set_filter(&mut nodes, pred, 1, size, state) {
                        // The FILTER road pushes the target BACK
                        // whatever happened (:13329-13341), so it sits ON TOP of
                        // the broken predicate's leftovers. With several
                        // predicates the C's nested FILTER ops make that target
                        // the PREVIOUS filter's result, which is what `nodes`
                        // holds at this point.
                        let doc = self.tree.root_of(state.node);
                        return Err(self.note_predicate_stack(e, nodes_class(&nodes, doc)));
                    }
                }
                Ok(Value::Nodes(nodes))
            }
            other => Ok(other),
        }
    }

    // ---- operators -------------------------------------------------

    /// [21] OrExpr (`XPATH_OP_OR` :12968): cast the left operand to a boolean
    /// (`xmlXPathBooleanFunction` → [`Value::as_boolean`]); when it is true the
    /// result is true WITHOUT evaluating the right operand (short-circuit —
    /// oracle D6). Otherwise the result is the right operand's boolean.
    fn eval_or(&self, lhs: &Expr, rhs: &Expr, state: &mut State) -> Result<Value, EvalError> {
        let left = self.eval_expr(lhs, state)?;
        if left.as_boolean() {
            return Ok(Value::Bool(true));
        }
        let right = self.eval_expr(rhs, state)?;
        Ok(Value::Bool(right.as_boolean()))
    }

    /// [22] AndExpr (`XPATH_OP_AND` :12952): cast the left operand to a
    /// boolean; when it is false the result is false WITHOUT evaluating the
    /// right operand (short-circuit — oracle D5: `false() and (1 | 2)` does
    /// not raise the union's InvalidType). Otherwise the right operand's
    /// boolean.
    fn eval_and(&self, lhs: &Expr, rhs: &Expr, state: &mut State) -> Result<Value, EvalError> {
        let left = self.eval_expr(lhs, state)?;
        if !left.as_boolean() {
            return Ok(Value::Bool(false));
        }
        let right = self.eval_expr(rhs, state)?;
        Ok(Value::Bool(right.as_boolean()))
    }

    /// `XPATH_OP_VARIABLE` (:13103): an unprefixed reference looks its name up
    /// directly; a prefixed one resolves the prefix through the stylesheet
    /// namespaces first (undefined prefix → [`EvalError::UndefinedRefPrefix`],
    /// :13117-13127) and looks up (local, URI). A missing value is
    /// `XPATH_UNDEF_VARIABLE_ERROR` (:13113) — libxml2 has no fallback.
    fn eval_variable(&self, q: &QName) -> Result<Value, EvalError> {
        // :13117-13127: the same DEBUG line, kind "variable".
        // The C writes it HERE, before the lookup (:13119-13123), so
        // the sink runs before the raise.
        let ns_uri = match self.call_uri(&q.prefix) {
            Ok(uri) => uri,
            Err(EvalError::UndefinedPrefix(prefix)) => {
                self.prefixes
                    .unbound_reference("variable", &q.local, &prefix);
                return Err(EvalError::UndefinedRefPrefix(Box::new((
                    "variable",
                    q.local.clone(),
                    prefix,
                ))));
            }
            Err(other) => return Err(other),
        };
        match &self.vars {
            // The resolver's Err (libxslt's xsltTransformError on a
            // miss, variables.c:2349-2358) propagates FIRST; only its Ok(None)
            // and the resolver-less context keep the engine's
            // XPATH_UNDEF_VARIABLE_ERROR (:13113).
            Some(v) => match v.lookup(&q.local, ns_uri)? {
                Some(value) => Ok(value),
                None => Err(EvalError::UndefinedVariable(q.local.clone())),
            },
            None => Err(EvalError::UndefinedVariable(q.local.clone())),
        }
    }
}

#[cfg(test)]
mod tests;
