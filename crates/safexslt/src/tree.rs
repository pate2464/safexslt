//! Arena-based document tree.
//!
//! The whole tree lives in one `Vec<Node>` arena addressed by [`NodeId`] — no
//! references, no `Rc`, no `unsafe`. The model mirrors libxml2's tree.c
//! (`xmlNode` / `xmlDoc` / `xmlNs`) closely enough that the later serializer
//! (xmlsave.c), XPath engine (xpath.c) and XSLT runtime can rely on the same
//! semantics:
//!
//! * node kinds: root, element, attribute, text, namespace, PI, comment;
//! * attributes and namespace declarations are real nodes, but they hang off
//!   the element's `attrs` / `ns_defs` lists, not off `children` (libxml2
//!   keeps them in `properties` / `nsDef`, outside the child chain);
//! * children lists are always kept in document order, so a pre-order walk of
//!   the children gives document order;
//! * string-value follows libxml2's `xmlNodeGetContent` (tree.c:5257):
//!   text/comment/PI give their own content, attribute gives its value,
//!   namespace gives its href, element/root concatenate text descendants.

use crate::locks::LockAnyway;
use safexslt_xpath::eval::{Kind, Tree};
use safexslt_xpath::value::{DocId, NodeRef, PRIMARY_DOC};
pub use safexslt_xpath::value::{NumberMap, NumberSet};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::mirror::MirrorHandle;

/// A node handle: the xpath crate's [`NodeRef`] (document id + arena index),
/// aliased so there is ONE handle type. The arena stores tagged handles,
/// the [`Tree`] impl delegates with zero conversion, and callers that treat a
/// `NodeId` as an opaque token need no change — only arena indexing reads
/// `.node` (and [`Document::new`] tags what it creates with the document's own
/// id). Result-tree fragments and parsed `document()` results
/// are [`Document`]s with their own id.
pub type NodeId = NodeRef;

/// Node kinds, mirroring the libxml2 XML_*_NODE types an XSLT processor needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    /// Document node: the root of the tree.
    Root,
    /// Element node.
    Element,
    /// Attribute node (attached to the element's `attrs`, not to `children`).
    Attribute,
    /// Character data. CDATA sections are merged into text nodes by the
    /// parser (NOCDATA), so there is no separate CDATA kind.
    Text,
    /// Namespace declaration (`xmlns:prefix="uri"`; prefix "" is the default
    /// namespace). Attached to the element's `ns_defs`.
    Namespace,
    /// Processing instruction.
    Pi,
    /// Comment.
    Comment,
    /// Entity reference (libxml2 `XML_ENTITY_REF_NODE`). The PARSER
    /// creates one ONLY for a TOLERATED undeclared general entity (the
    /// non-fatal arm of the WFC "Entity Declared" rule — see
    /// `handle_undeclared_entity`); every other reference expands inline or is
    /// fatal. `name` is the entity name, `value` is always `None`. It is
    /// INVISIBLE to XPath `node()`/`count()` and to value-of (libxml2's
    /// NODE_TYPE_NODE excludes ENTITY_REF, xpath.c:12250-12272 — our `Kind`
    /// mapping omits it from the node() test), so identity/value transforms
    /// drop it, but the SERIALIZER prints `&name;` (xmlsave.c:982-985) and
    /// `xsl:copy-of` copies it, which is how it becomes observable.
    EntityRef,
}

/// The children, attributes or namespace declarations of a node. Most nodes have none, so an empty list takes only a pointer.
pub type NodeList = thin_vec::ThinVec<NodeId>;

/// A single node in the arena.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub kind: NodeKind,
    /// Element/attribute name or PI target; empty for text, comment and root.
    /// For a namespace node this is the prefix ("" = default namespace).
    ///
    /// Mirrors libxml2: an element/attribute bound to a namespace stores its
    /// **local** name (the serializer and `name()` re-add the prefix from the
    /// binding); a node whose prefix is *undefined* stores the **full qualified
    /// name** with `ns == None` (SAX2.c:2186-2203, 2341-2367). For a PI target
    /// this is the target name.
    pub name: String,
    /// Content: text/comment/attribute value/namespace href, or `None` for
    /// element/root nodes and for a PI written without content (`<?target?>`,
    /// which serializes differently from `<?target ?>` — xmlsave.c:1704).
    pub value: Option<String>,
    pub parent: Option<NodeId>,
    /// Children in document order (root/element only).
    pub children: NodeList,
    /// Attribute nodes in document order (element only).
    pub attrs: NodeList,
    /// Namespace declaration nodes in document order (element only).
    pub ns_defs: NodeList,
    /// Namespace node binding this node's name: the declaration matching the
    /// name's prefix, or the default-namespace declaration for an unprefixed
    /// element. `None` means "no namespace" (unprefixed attributes never get
    /// one, per XML Namespaces).
    pub ns: Option<NodeId>,
    /// The disable-output-escaping marker: libxml2 models `xmlStringTextNoenc`
    /// text as a node whose `name` pointer differs (defined tree.c:93, copied
    /// by `xmlCopyNode` tree.c:3902-3903), and the serializer writes such text
    /// RAW — no escaping at all (xmlsave.c: oracle 2.11.9 :930-937, third_party
    /// 2.16.0 :1075-1090: `xmlOutputBufferWriteString`, not
    /// `xmlOutputBufferWriteEscape`), so `&`, `<` and even `\r` pass through
    /// untouched. Only text nodes created while building result trees carry it
    /// (xsl:text with `disable-output-escaping="yes"`, xsl:value-of with the
    /// attribute); parsed input text never does (this code probes P12/P24).
    pub noenc: bool,
    /// The CDATA-section marker: libxml2 models a CDATA section
    /// as a distinct `XML_CDATA_SECTION_NODE` type, but under NOCDATA (which
    /// xsltproc always sets) the PARSER never produces one — CDATA merges into
    /// text. The only CDATA nodes that ever exist are RESULT-tree nodes
    /// created by the `cdata-section-elements` branch of xsltCopyTextString /
    /// xsltCopyText (transform.c:909-928 / 1015-1060), and they are observable
    /// only through the serializer's raw `<![CDATA[...]]>` dump + the merge
    /// rules. A `cdata` flag on a Text node therefore models them exactly, with
    /// no ripple through every exhaustive `NodeKind` match. A cdata node
    /// is never `noenc` (libxml2's `xmlNewCDataBlock` has no name, so the
    /// `xmlStringTextNoenc` marker cannot ride along), and the serializer's
    /// indent child-scan (TEXT||CDATA → unformatted) already covers it since a
    /// cdata node is `NodeKind::Text`.
    pub cdata: bool,
    /// The dictionary-interned marker: libxslt's `--debug`
    /// dump (debugXML.c:869-877) prints `TEXT interned` when
    /// `xmlDictOwns(ctxt->dict, node->content) == 1` — the content is a pointer
    /// INTO the dict pool. That happens exactly for a NON-MERGED text/attribute
    /// value copied verbatim from a stylesheet literal (xsltCopyText's interned
    /// branch transform.c:1067-1090 reuses the compile-time-interned pointer;
    /// templates.c:612/831 and attributes.c:1037-1048 do the same for attribute
    /// values). A MERGE (xmlStrncatNew) or any computed value (value-of, AVT,
    /// number, copy-of, input text) builds a fresh buffer → NOT interned. The
    /// flag models pool membership; the dump additionally gates it on the
    /// dict-NULL first-node window (see [`crate::debugdump`]). Only result-tree
    /// text/attribute nodes ever carry it; parsed input never does.
    pub interned: bool,
    /// libxml2's `node->line`: the 1-based source line the node was
    /// appended on, maintained by the PARSER alone (SAX2.c:918-926 for every
    /// non-text node, :2583-2590 for text — `node->line = ctxt->input->line` at
    /// the moment the node lands in its parent, so an element/attribute's line
    /// is the line its start tag ENDS on and a comment's/PI's the line its
    /// `-->`/`?>` ends on). `0` means "no line" — libxml2's default for every
    /// node the tree builders create outside a parse (result-tree nodes, the
    /// document node, `xmlNewDoc`'s children), and for the nodes an entity
    /// splice builds in its own input context. Nothing but
    /// `saxon:line-number` (libexslt/saxon.c:235-291) reads it, so no other
    /// behaviour depends on it.
    pub line: u32,
    /// libxml2's `node->_next`: the arena index of the NEXT sibling in the
    /// parent's children list, [`NO_SIB`] for the last child. Maintained at
    /// every child-list mutation site in this module (push, append_child,
    /// unlink, replace_with, set_children, prepend_element) so the sibling
    /// asks and the node-order walks answer in O(1) — libxml2 reads the
    /// pointer (xpath.c:3328-3331, :7638) instead of scanning the list. A
    /// detached node, the root and nodes outside a children list (attributes,
    /// ns declarations) carry [`NO_SIB`] — `xmlUnlinkNode` clears both links
    /// (tree.c:3970). The link is an ARENA INDEX, not a handle: siblings
    /// always live in the same arena, so [`Document::retag`] never touches
    /// it and the reader stamps it with the document's own id. A plain `u32`
    /// with the [`NO_SIB`] sentinel, not an `Option`: this toolchain does not
    /// niche-optimize `Option<u32>` (it is 8 bytes), so the pair would cost
    /// 16 bytes per node where the sentinel pair costs 8.
    pub sib_next: u32,
    /// libxml2's `node->_prev`: the arena index of the PREVIOUS sibling,
    /// [`NO_SIB`] for the first child. Same maintenance and same rules as
    /// [`Self::sib_next`]; the preceding-axis walks and `prev_sibling` read
    /// it (xpath.c:8153, :8257).
    pub sib_prev: u32,
}

/// "No sibling" — the sentinel stored in [`Node::sib_next`] / [`Node::sib_prev`]
/// for the last / first child, a detached node, or a node outside a children
/// list. libxml2 models it as a NULL `_next` / `_prev` pointer. `u32::MAX` is
/// never a real arena index (the arena is far smaller), so the sentinel is
/// unambiguous.
pub(crate) const NO_SIB: u32 = u32::MAX;

fn make(kind: NodeKind, name: &str, value: Option<String>, parent: Option<NodeId>) -> Node {
    make_owned(kind, name.to_string(), value, parent)
}

/// [`make`] taking the name as an OWNED String — a caller that already built
/// one (the parser's attribute road) hands it over instead of copying it.
fn make_owned(kind: NodeKind, name: String, value: Option<String>, parent: Option<NodeId>) -> Node {
    Node {
        kind,
        name,
        value,
        parent,
        children: NodeList::new(),
        attrs: NodeList::new(),
        ns_defs: NodeList::new(),
        ns: None,
        noenc: false,
        cdata: false,
        interned: false,
        line: 0,
        // A fresh node belongs to no children list yet — the mutation sites
        // link it in (see the fields).
        sib_next: NO_SIB,
        sib_prev: NO_SIB,
    }
}

/// `xmlSplitQName2` (2.11.9 tree.c:267): cut a name at its FIRST ':'. Unlike
/// the DTD-name split `xmlSplitQName3` (`parse/parser.rs`) it DOES split a
/// trailing ':' — the local part is then empty — while a leading ':' or no ':'
/// at all leaves the name whole with no prefix. `runtime.rs` reaches the same
/// port through its `split_qname` (which also covers `xsltSplitQName`); this
/// is the one implementation. `xmlGetDtdAttrDesc` runs it on the attribute
/// name it is handed (valid.c:3387). `:` is ASCII, so the byte indices are
/// character boundaries.
pub(crate) fn split_qname2(name: &str) -> (String, Option<String>) {
    if name.starts_with(':') {
        return (name.to_string(), None);
    }
    match name.find(':') {
        None => (name.to_string(), None),
        Some(i) => (name[i + 1..].to_string(), Some(name[..i].to_string())),
    }
}

/// One parsed document: the root node plus every node in the arena.
///
/// Invariant: children lists are kept in document order; new children are
/// appended (the parser builds trees in document order, and XSLT result trees
/// are built the same way).
///
/// `Debug` is HAND-WRITTEN: the `mirror` field is an
/// `Arc<Mutex<dyn ResultMirror + Send>>`, and a trait object carries no `Debug`
/// — the derive cannot expand over it. The mirror is an observer, not content,
/// so the manual impl shows the tree fields and marks the rest non-exhaustive.
#[derive(Clone)]
pub struct Document {
    pub nodes: Vec<Node>,
    /// The hidden namespace node for the predefined `xml` prefix (libxml2's
    /// `doc->oldNs`; libxml2 creates it lazily — `xmlTreeEnsureXMLDecl`,
    /// tree.c:5631 — but we create it eagerly in [`Document::new`]: the node
    /// is hidden from every observable walk (never in a `ns_defs` list, never
    /// in `children`, never serialized, never in [`Document::document_order`]),
    /// so eager creation is unobservable, and it lets the XPath `Tree` impl's
    /// [`xml_namespace`] work under `&self`.
    pub(crate) xml_ns: Option<NodeId>,
    /// This document's id — what every [`NodeRef`] it hands out carries
    /// (libxml2: `node->doc`). [`PRIMARY_DOC`] is the input document; result-
    /// tree fragments and parsed `document()` results get
    /// sequential ids from 1 via [`Document::with_doc`].
    pub(crate) doc_id: DocId,
    /// `doc->URL` — the URI this document was parsed FROM: the file
    /// name `xmlParseDocument`/`xmlCtxtReadFile` was handed, or the resolved
    /// system id of an external resource. Two consumers read it:
    /// [`Self::node_base`] (tree.c:5062-5074, the fallback every base-URI walk
    /// ends at) and libxslt's document cache, which keys on it —
    /// `xsltLoadDocument` (documents.c:364-370) walks `ctxt->docList`
    /// comparing `ret->doc->URL` against the computed URI, so
    /// `document('the-input-file')` returns the INPUT document itself.
    /// `None` for a tree built in memory (the result tree, a fragment) and for
    /// a parse with no base URI.
    pub url: Option<String>,
    /// The number an embedding library gave this document, to find its own copy of it
    /// again; 0 for a document it did not hand in.
    pub origin: usize,
    /// The attribute whose value is the only text of this document, when it was made for that (see
    /// [`safexslt_xpath::eval::Tree::attribute_of_value`]).
    pub(crate) value_of: Option<NodeId>,
    /// Whether the document was read as HTML (libxml2: its type is `XML_HTML_DOCUMENT_NODE`).
    pub is_html: bool,
    /// Document ID table (libxml2 `doc->ids`, valid.c:2202): ID value → the
    /// attribute node carrying it. Registered at tree-build time by the parser
    /// (SAX2.c:2087-2121). First registration wins — a duplicate ID value only
    /// raises the non-fatal "ID ... already defined" validity warning
    /// (xmlAddID, valid.c:2285-2292, stderr), it never replaces the first.
    /// Consulted by XPath's `id()`.
    pub(crate) ids: BTreeMap<String, NodeId>,
    /// Document reference table (libxml2 `doc->refs`, valid.c:2563): value →
    /// the attribute nodes referencing it, in registration order. xsltproc
    /// never reads this table (it does not validate), kept so the tree model
    /// is complete.
    pub(crate) refs: BTreeMap<String, Vec<NodeId>>,
    /// The document's entity declarations — libxml2's
    /// `doc->intSubset->entities` / `doc->extSubset->entities` (2.11.9
    /// entities.c:541-563), merged here with first-wins at declaration time.
    /// Copied from the parse-time `Dtd` by the parser; consulted by
    /// `unparsed-entity-uri()` through [`Document::entity_uri`].
    pub(crate) entities: BTreeMap<String, crate::parse::dtd::EntityDecl>,
    /// The names whose declaration landed in the EXTERNAL subset (the
    /// `extSubset->entities` table, gated on standalone != 1 by
    /// `xmlGetDocEntity`) — see [`crate::parse::dtd::Dtd::ext_entity_names`].
    pub(crate) ext_entity_names: BTreeSet<String>,
    /// `doc->extSubset->entities`, the external subset's OWN
    /// table: every general declaration that landed there, including a name the
    /// internal subset already declared (the two subsets hash separately, 2.11.9
    /// SAX2.c:640-661). [`crate::xinclude::Ctxt::merge_entities`] scans it as
    /// libxml2's second scan (:1230-1245), where the name is found in the
    /// target's table and the two declarations are COMPARED. See
    /// [`crate::parse::dtd::Dtd::ext_entities`].
    pub(crate) ext_entities: BTreeMap<String, crate::parse::dtd::EntityDecl>,
    /// `doc->standalone` — standalone="yes" in the XML declaration. Gates the
    /// external entity table in [`Document::entity_uri`].
    pub(crate) standalone: bool,
    /// `doc->intSubset != NULL`. libxml2 creates the internal
    /// subset for EVERY DOCTYPE declaration, with or without a `[...]` body
    /// (parser.c:8311-8313 calls `sax->internalSubset` before the subset is
    /// parsed; SAX2.c:350-351 `xmlCreateIntSubset`). `xmlXIncludeMergeEntities`
    /// (xinclude-2.11.9.c:1207) merges NOTHING from a resource that has no
    /// internal subset, so this gate decides whether an include contributes
    /// entities at all.
    pub has_int_subset: bool,
    /// The RAW `(ExternalID, SystemID)` literals of the DOCTYPE,
    /// exactly what `xmlCreateIntSubset` stores (SAX2.c:351 — xmlParseExternalID
    /// returns the literals as written, unresolved, parser.c:4665-4712). Read by
    /// the external-subset scan's gate (:1240-1244).
    pub(crate) int_ids: (Option<String>, Option<String>),
    /// `doc->extSubset != NULL` plus its RAW ids
    /// (`xmlNewDtd`, SAX2.c:404). The subset exists only when a DOCTYPE carried
    /// an identifier AND the loader could fetch the file (SAX2.c:376-402:
    /// `resolveEntity` returning NULL — a missing SYSTEM file — skips
    /// `xmlNewDtd` altogether); DTDLOAD gates the whole road (SAX2.c:377).
    pub(crate) ext_ids: Option<(Option<String>, Option<String>)>,
    /// The ATTLIST DEFAULT VALUES of the document's DTD, keyed
    /// like [`crate::parse::dtd::Dtd::attr_defaults`] (element raw name,
    /// attribute local name, attribute prefix). Read by
    /// [`Document::dtd_attr_default`], the DTD branch of `xmlHasProp`.
    pub(crate) attr_defaults: BTreeMap<(String, String, Option<String>), Option<String>>,
    /// The XML declaration and the DTD as written, for a program that wants them; a parsed
    /// XML document has it.
    pub prolog: Option<Arc<crate::parse::subset::Prolog>>,
    /// The RESULT-TREE seam: the optional observer that
    /// mirrors this document's mutations (see [`crate::mirror`]). Every
    /// document the CLI builds carries `None` — a mutation costs one Option
    /// branch — and only the capi run attaches one, through
    /// [`crate::runtime::apply_stylesheet_with_opts`]. [`Document::reset`]
    /// KEEPS it (the observer outlives the slot's content).
    pub(crate) mirror: Option<MirrorHandle>,
    /// Whether the arena index IS document order for this document — the
    /// property libxml2's docord stamp gives its elements (`content` holding
    /// `-preorder`, stamped by `xmlXPathOrderDocElems`, xpath.c:3237; libxslt
    /// stamps the input and the `document()` docs at transform.c:683 /
    /// documents.c:397). True from construction: every build road appends
    /// nodes in preorder — the parser (elements minted at the start tag,
    /// entities spliced into the input so their content parses inline), the
    /// result trees, the `document()` fragments. The roads that re-order or
    /// insert out of place clear it — [`Self::replace_with`] (XInclude's
    /// splice, the xsl:text child-move), [`Self::set_children`] (the capi
    /// pull-back), [`Self::prepend_element`] (the HTML serializer's meta) and
    /// [`Self::append_child`] (re-parents a node whose index may precede its
    /// new siblings) — and [`Tree::docord`] then answers None, so the
    /// document-order comparisons fall back to the climbs.
    pub(crate) arena_in_doc_order: bool,
    /// Whether libxslt numbers the elements of this document (`xmlXPathOrderDocElems`): the input and
    /// what document() loads, but not a tree that the stylesheet makes. libxml2 sorts texts, comments
    /// and processing instructions in another way between numbered elements.
    pub(crate) numbered: bool,
    /// The nodes that belong to entities and not to the tree. They have no document order number.
    entity_copies: Vec<std::ops::Range<u32>>,
    /// The elements by name, for the walks through the whole document.
    names: names::ElementNames,
}

impl std::fmt::Debug for Document {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Document")
            .field("nodes", &self.nodes)
            .field("xml_ns", &self.xml_ns)
            .field("doc_id", &self.doc_id)
            .field("url", &self.url)
            .field("ids", &self.ids)
            .field("refs", &self.refs)
            .field("entities", &self.entities)
            .field("ext_entity_names", &self.ext_entity_names)
            .field("ext_entities", &self.ext_entities)
            .field("standalone", &self.standalone)
            .field("has_int_subset", &self.has_int_subset)
            .field("int_ids", &self.int_ids)
            .field("ext_ids", &self.ext_ids)
            .field("attr_defaults", &self.attr_defaults)
            // The mirror is an OBSERVER, not content — a trait
            // object carries no Debug, so it rides as a presence flag.
            .field("mirror", &self.mirror.is_some())
            .field("arena_in_doc_order", &self.arena_in_doc_order)
            .field("entity_copies", &self.entity_copies)
            .finish()
    }
}

/// The DTD-derived document metadata the capi copy-IN records from
/// the HOST's libxml2 doc (`doc->standalone`, `doc->intSubset`, `doc->extSubset`).
/// The engine's consumers read the individual fields ([`Document::entity_uri`],
/// [`Document::dtd_attr_default`], the XInclude subset gate); this bundle lets
/// the capi unit tests pin all four at once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DtdMeta {
    /// `doc->standalone == 1` — gates the external-entity table in
    /// [`Document::entity_uri`] (xmlGetDocEntity, entities.c:541-563).
    pub standalone: bool,
    /// `doc->intSubset != NULL` — libxml2 creates the internal subset for EVERY
    /// DOCTYPE, with or without a `[...]` body (SAX2.c:350-351).
    pub has_int_subset: bool,
    /// The DOCTYPE's RAW `(ExternalID, SystemID)` literals, exactly what
    /// `xmlCreateIntSubset` stores (SAX2.c:351).
    pub int_ids: (Option<String>, Option<String>),
    /// `doc->extSubset != NULL` plus its RAW ids (`xmlNewDtd`, SAX2.c:404).
    pub ext_ids: Option<(Option<String>, Option<String>)>,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    /// A new empty document holding its root node and the hidden `xml`
    /// namespace node (index 1), in the primary document (id
    /// [`PRIMARY_DOC`]).
    pub fn new() -> Self {
        Self::with_doc(PRIMARY_DOC)
    }

    /// [`Document::new`] for a document with id `doc` — result-tree fragments and parsed
    /// `document()` results each get a fresh
    /// sequential id. Every node the document creates is tagged with it.
    pub fn with_doc(doc: DocId) -> Self {
        Self::with_nodes(doc, Vec::new())
    }

    /// An empty document that uses the memory of `nodes`: nothing yet, or an earlier document of the same id.
    fn with_nodes(doc: DocId, mut nodes: Vec<Node>) -> Self {
        nodes.truncate(2);
        if let [root, _] = &mut nodes[..] {
            let mut children = std::mem::take(&mut root.children);
            children.clear();
            *root = make(NodeKind::Root, "", None, None);
            root.children = children;
            return Self::around(doc, nodes);
        }
        nodes.push(make(NodeKind::Root, "", None, None));
        nodes.push(make(
            NodeKind::Namespace,
            "xml",
            Some("http://www.w3.org/XML/1998/namespace".to_string()),
            None,
        ));
        Self::around(doc, nodes)
    }

    /// The document with these nodes: its root and the declaration of `xml`.
    fn around(doc: DocId, nodes: Vec<Node>) -> Self {
        Document {
            nodes,
            xml_ns: Some(NodeRef::new(doc, 1)),
            doc_id: doc,
            url: None,
            origin: 0,
            value_of: None,
            is_html: false,
            ids: BTreeMap::new(),
            refs: BTreeMap::new(),
            entities: BTreeMap::new(),
            ext_entity_names: BTreeSet::new(),
            ext_entities: BTreeMap::new(),
            standalone: false,
            has_int_subset: false,
            int_ids: (None, None),
            ext_ids: None,
            attr_defaults: BTreeMap::new(),
            prolog: None,
            mirror: None,
            // An empty document appends in preorder like every road, so the
            // stamp starts valid (see the field).
            arena_in_doc_order: true,
            // A loaded document gets its own id later, with `retag`.
            numbered: doc == PRIMARY_DOC,
            entity_copies: Vec::new(),
            names: names::ElementNames::default(),
        }
    }

    /// Reset the document to its initial empty state — every node built after
    /// the root and the hidden `xml` namespace node is dropped and the ID/IDREF
    /// tables are cleared. The [`DocId`] is kept, so a fragment SLOT stays
    /// index-stable while its content memory is reclaimed — the Rust
    /// counterpart of libxslt's `xsltReleaseRVT` (variables.c:350-402) freeing
    /// the tree (`xmlFreeNodeList`) and the ID table (`xmlFreeIDTable`) before
    /// caching the container for reuse.
    pub fn reset(&mut self) {
        // The URL is the document's IDENTITY (where it came from), not
        // content — a reclaimed fragment slot keeps it, exactly as libxslt's
        // `xsltReleaseRVT` never touches `doc->URL`. A loaded document's slot
        // is never reclaimed anyway (its DocId never rides a `StackElem`), so
        // this only matters if a future path ever resets one.
        let url = self.url.take();
        // The result mirror is the document's OBSERVER, not its
        // content — a reclaimed slot keeps it, so a seam attached to a reused
        // slot stays attached (the result tree is never reset today; this is
        // the shape that keeps that true if it ever is).
        let mirror = self.mirror.take();
        *self = Self::with_nodes(self.doc_id, std::mem::take(&mut self.nodes));
        self.url = url;
        self.mirror = mirror;
    }

    /// Re-tag every node handle this document owns with `doc`.
    ///
    /// The parser stamps the handles it creates with the [`DocId`] the
    /// `Document` was built with (`Document::new` → [`PRIMARY_DOC`]), and a
    /// tree parsed for [`document()`] joins the fragment arena under a FRESH
    /// id. libxml2's nodes carry `node->doc` from the start, so without this
    /// every handle of the loaded tree still resolves to the INPUT document
    /// through `TreeSet::with` (dispatch on `n.doc`) — the children of a
    /// loaded document's root come back as input nodes.
    pub fn retag(&mut self, doc: DocId) {
        self.doc_id = doc;
        for n in self.nodes.iter_mut() {
            if let Some(p) = n.parent.as_mut() {
                p.doc = doc;
            }
            for c in n.children.iter_mut() {
                c.doc = doc;
            }
            for a in n.attrs.iter_mut() {
                a.doc = doc;
            }
            for d in n.ns_defs.iter_mut() {
                d.doc = doc;
            }
            if let Some(ns) = n.ns.as_mut() {
                ns.doc = doc;
            }
        }
        for id in self.ids.values_mut() {
            id.doc = doc;
        }
        for r in self.refs.values_mut() {
            for h in r.iter_mut() {
                h.doc = doc;
            }
        }
    }

    /// Attach or detach the RESULT-TREE mirror. The run
    /// attaches one through [`crate::runtime::apply_stylesheet_with_opts`];
    /// every other document carries `None` and pays one Option branch per
    /// mutation.
    ///
    /// PUB, not `pub(crate)` — the capi's insert-exposure
    /// tests (the road) build a `TransformContext` OUTSIDE the run road
    /// and attach the mirror to its result tree here, the way [`take_mirror`] /
    /// [`put_mirror`] are already public for the pull-back. The run road still
    /// attaches at document creation (runtime.rs); nothing else attaches one.
    pub fn set_mirror(&mut self, mirror: Option<MirrorHandle>) {
        self.mirror = mirror;
    }

    /// Detach the RESULT-TREE mirror and hand it back.
    ///
    /// The capi pull-back builds arena nodes for a twin subtree the HOST
    /// already created in libxml2, and the seam must NOT build a SECOND twin
    /// for a node that has one — so the observer is detached for the duration
    /// of that build and restored afterwards ([`Self::put_mirror`]). The same
    /// take-and-restore idiom [`Self::reset`] uses, exposed as a pair because
    /// the pull-back lives in another crate and cannot hold the slot across its
    /// own builder calls (a `RefCell`-free guard would have to borrow `self`).
    pub fn take_mirror(&mut self) -> Option<MirrorHandle> {
        self.mirror.take()
    }

    /// Restore a mirror detached by [`Self::take_mirror`] — pass the value back
    /// exactly as it came, `None` included.
    pub fn put_mirror(&mut self, mirror: Option<MirrorHandle>) {
        self.mirror = mirror;
    }

    /// Whether an observer is attached.
    pub fn has_mirror(&self) -> bool {
        self.mirror.is_some()
    }

    /// Detach the observer for good and let it bring its changes in
    /// ([`crate::mirror::ResultMirror::document_finished`]).
    pub fn finish_mirror(&mut self) {
        if let Some(mirror) = self.mirror.take() {
            mirror.lock_anyway().document_finished(self);
        }
    }

    /// The seven hook helpers — each fires the mirror ONLY when one is
    /// attached, AFTER the arena mutation it describes (the node passed is
    /// already complete: parent, flags and value set). See [`crate::mirror`]
    /// for the surface and why these seven (and not `append_child` /
    /// `replace_with` / `move_namespace` / `prepend_element` — the result tree
    /// never uses those today).
    fn hook_created(&self, id: NodeId) {
        if let Some(m) = &self.mirror {
            let n = &self.nodes[id.node as usize];
            let parent = n.parent.expect("a created child node has a parent");
            // The created node's OWN handle rides along — the mirror's
            // tables are keyed by it.
            m.lock_anyway().node_created(parent, id, n);
        }
    }

    fn hook_appended(&self, id: NodeId, text: &str) {
        if let Some(m) = &self.mirror {
            m.lock_anyway().text_appended(id, text);
        }
    }

    fn hook_attr_created(&self, elem: NodeId, attr: NodeId) {
        if let Some(m) = &self.mirror {
            let a = &self.nodes[attr.node as usize];
            // The attribute's OWN handle rides along (the twin table key).
            m.lock_anyway().attribute_created(elem, attr, a);
        }
    }

    fn hook_attr_updated(&self, attr: NodeId, value: Option<&str>, ns: Option<NodeId>) {
        if let Some(m) = &self.mirror {
            m.lock_anyway().attribute_updated(attr, value, ns);
        }
    }

    fn hook_ns_created(&self, elem: NodeId, ns: NodeId) {
        if let Some(m) = &self.mirror {
            let n = &self.nodes[ns.node as usize];
            // The declaration's OWN handle rides along (the nsmap key).
            m.lock_anyway().namespace_created(elem, ns, n);
        }
    }

    fn hook_ns_bound(&self, node: NodeId, ns: Option<NodeId>) {
        if let Some(m) = &self.mirror {
            m.lock_anyway().namespace_bound(node, ns);
        }
    }

    fn hook_detached(&self, node: NodeId) {
        if let Some(m) = &self.mirror {
            m.lock_anyway().node_detached(node);
        }
    }

    /// The root (document) node. Always node 0 of this document.
    pub fn root(&self) -> NodeId {
        NodeRef::new(self.doc_id, 0)
    }

    pub fn get(&self, id: NodeId) -> &Node {
        &self.nodes[id.node as usize]
    }

    pub fn get_mut(&mut self, id: NodeId) -> &mut Node {
        self.changes();
        &mut self.nodes[id.node as usize]
    }

    /// Append `child` to the end of `parent`'s children and set its parent.
    pub fn append_child(&mut self, parent: NodeId, child: NodeId) -> NodeId {
        // The child is a node that ALREADY exists: its arena index may
        // precede the children already in the list, so the child order stops
        // matching the arena order — the docord stamp goes (see the field).
        self.arena_in_doc_order = false;
        self.nodes[child.node as usize].parent = Some(parent);
        // Link behind the previous last child (xmlAddChild, tree.c:3525-3528);
        // the child becomes last, so its `sib_next` is NO_SIB. The child is an
        // EXISTING node and may carry links from an earlier position, so both
        // of its links are written (sib_prev NO_SIB when the list was empty) —
        // the earlier list keeps whatever it had, exactly like the children
        // list itself (this method never removes the child from an old parent's).
        let last = self.nodes[parent.node as usize].children.last().copied();
        if let Some(last) = last {
            self.nodes[last.node as usize].sib_next = child.node;
            self.nodes[child.node as usize].sib_prev = last.node;
        } else {
            self.nodes[child.node as usize].sib_prev = NO_SIB;
        }
        self.nodes[child.node as usize].sib_next = NO_SIB;
        self.nodes[parent.node as usize].children.push(child);
        child
    }

    /// Detach `node` from its parent's children list (libxml2 `xmlUnlinkNode`,
    /// tree.c:5338 — children branch only; the stylesheet preprocessing never unlinks attributes or
    /// namespace declarations). The node
    /// stays in the arena but becomes unreachable from every walk — children
    /// lists drive [`Document::document_order`], serialization and the XPath
    /// axes — so the detach is observably complete.
    pub fn unlink(&mut self, node: NodeId) {
        self.changes();
        let had_parent = self.nodes[node.node as usize].parent.is_some();
        if let Some(parent) = self.nodes[node.node as usize].parent {
            // Splice the links out (xmlUnlinkNode, tree.c:3966-3969): the
            // neighbours around `node` link to each other. libxml2 reads the
            // node's OWN _prev/_next pointers; the child slice is scanned
            // instead because a node's links can be stale — set_children
            // leaves an excluded child's links and parent as they were — so
            // the slice is the ground truth here.
            let siblings = &self.nodes[parent.node as usize].children;
            let (prev, next) = match siblings.iter().position(|&c| c == node) {
                Some(pos) => (
                    pos.checked_sub(1).and_then(|i| siblings.get(i).copied()),
                    siblings.get(pos + 1).copied(),
                ),
                None => (None, None),
            };
            self.nodes[parent.node as usize]
                .children
                .retain(|&c| c != node);
            if let Some(prev) = prev {
                self.nodes[prev.node as usize].sib_next = next.map(|n| n.node).unwrap_or(NO_SIB);
            }
            if let Some(next) = next {
                self.nodes[next.node as usize].sib_prev = prev.map(|p| p.node).unwrap_or(NO_SIB);
            }
        }
        self.nodes[node.node as usize].parent = None;
        // xmlUnlinkNode clears the detached node's OWN links (tree.c:3970).
        self.nodes[node.node as usize].sib_next = NO_SIB;
        self.nodes[node.node as usize].sib_prev = NO_SIB;
        // The mirror sees the detach only when the node was actually
        // attached — the no-op arm (already detached) changes nothing and
        // fires nothing.
        if had_parent {
            self.hook_detached(node);
        }
    }

    /// Forget a detached node without content that nothing names any more. Only the newest one gives its place back.
    pub(crate) fn drop_detached(&mut self, node: NodeId) {
        let unused = &self.nodes[node.node as usize];
        let empty = unused.parent.is_none() && unused.children.is_empty();
        if empty && node.node as usize + 1 == self.nodes.len() && self.mirror.is_none() {
            self.nodes.pop();
        }
    }

    /// Replace `node` in its parent's children list with `new_children` (in
    /// order), leaving `node` detached (parent = None, like [`unlink`]). The
    /// arena equivalent of libxslt's "unlink every child of `node`, re-insert
    /// each as a sibling before `node` (`xmlAddPrevSibling`), then unlink
    /// `node`" chain — xslt.c:5007-5014 + :5083, the `xsl:text` load-time
    /// child-move: the children take `node`'s slot, in document order. A
    /// detached `node` stays in the arena but is unreachable from every walk.
    pub fn replace_with(&mut self, node: NodeId, new_children: Vec<NodeId>) {
        let parent = match self.nodes[node.node as usize].parent {
            Some(p) => p,
            None => return,
        };
        // The moved children keep their arena indices but take `node`'s slot —
        // XInclude's splice puts included copies (minted at the END of the
        // arena) in the middle of the child list, so the child order stops
        // matching the arena order — the docord stamp goes (see the field).
        self.arena_in_doc_order = false;
        for &c in &new_children {
            self.nodes[c.node as usize].parent = Some(parent);
        }
        if let Some(pos) = self.nodes[parent.node as usize]
            .children
            .iter()
            .position(|&s| s == node)
        {
            // The neighbours around `node` (read before the splice moves
            // the list): the inserted children chain between them —
            // libxml2's xmlAddPrevSibling chain (xinclude-2.11.9.c:2140-2148
            // inserts each copy before `node`, keeping `_prev`/`_next` whole).
            let siblings = &self.nodes[parent.node as usize].children;
            let prev = pos.checked_sub(1).and_then(|i| siblings.get(i).copied());
            let next = siblings.get(pos + 1).copied();
            let first = new_children.first().copied();
            let last = new_children.last().copied();
            // `prev` now precedes `next` directly when NOTHING is inserted
            // (an empty fallback, the xsl:text child-move with no children):
            // they link to each other, not to NO_SIB. With insertions, `prev`
            // precedes the first and `next` follows the last.
            if let Some(prev) = prev {
                self.nodes[prev.node as usize].sib_next = first
                    .map(|c| c.node)
                    .or(next.map(|n| n.node))
                    .unwrap_or(NO_SIB);
            }
            if let Some(next) = next {
                self.nodes[next.node as usize].sib_prev = last
                    .map(|c| c.node)
                    .or(prev.map(|p| p.node))
                    .unwrap_or(NO_SIB);
            }
            for (i, &c) in new_children.iter().enumerate() {
                self.nodes[c.node as usize].sib_prev = if i > 0 {
                    new_children[i - 1].node
                } else {
                    prev.map(|p| p.node).unwrap_or(NO_SIB)
                };
                self.nodes[c.node as usize].sib_next = if i + 1 < new_children.len() {
                    new_children[i + 1].node
                } else {
                    next.map(|n| n.node).unwrap_or(NO_SIB)
                };
            }
            self.nodes[parent.node as usize]
                .children
                .splice(pos..pos + 1, new_children);
        }
        self.nodes[node.node as usize].parent = None;
        // `node` ends up detached and childless (xmlUnlinkNode clears the
        // links, tree.c:3970).
        self.nodes[node.node as usize].sib_next = NO_SIB;
        self.nodes[node.node as usize].sib_prev = NO_SIB;
        // The children left `node`: libxml2's xmlUnlinkNode removed each from
        // `node`'s list before the re-insert, so `node` ends up childless.
        self.nodes[node.node as usize].children.clear();
    }

    /// Put `parent`'s children in EXACTLY this order (each keeps its own id), and
    /// set every child's parent to `parent`.
    ///
    /// WHY IT EXISTS: the arena only ever APPENDS, which is right while a walk
    /// builds a tree top to bottom — but the RESULT-TREE reconciliation
    /// (`safexslt-capi`'s `Seam::flush`) pulls a node the HOST wrote
    /// into the twin libxml2 mirror back into the arena AFTER the engine has
    /// already appended the nodes that follow it in the twin. Without this the
    /// pulled-back node lands at the END instead of where the twin has it, and
    /// the serializer writes the result in the wrong order.
    ///
    /// The mirror is NOT fired: the reconciliation detaches it for the whole walk
    /// (`take_mirror`/`put_mirror`), so a reorder would fire hooks at a twin that
    /// no longer exists. This is a pure re-ordering of ids already in the arena.
    pub fn set_children(&mut self, parent: NodeId, children: Vec<NodeId>) {
        // The given order can differ from the arena order (the pull-back
        // re-orders ids minted in any order) — the docord stamp goes (see the
        // field).
        self.arena_in_doc_order = false;
        // Re-link the whole list in the given order (the pull-back re-orders
        // ids minted in any order). Children left OUT of the list keep the
        // parent and links they already carry — the same staleness their
        // parent pointer keeps today; they are unreachable from every walk
        // (no children list names them), so nothing observes it.
        for (i, &c) in children.iter().enumerate() {
            self.nodes[c.node as usize].parent = Some(parent);
            self.nodes[c.node as usize].sib_prev =
                if i > 0 { children[i - 1].node } else { NO_SIB };
            self.nodes[c.node as usize].sib_next =
                children.get(i + 1).map(|n| n.node).unwrap_or(NO_SIB);
        }
        self.nodes[parent.node as usize].children = children.into();
    }

    /// Create a node of the given kind under `parent` and append it.
    fn push(
        &mut self,
        parent: NodeId,
        kind: NodeKind,
        name: &str,
        value: Option<String>,
    ) -> NodeId {
        let id = NodeRef::new(self.doc_id, self.nodes.len() as u32);
        self.nodes.push(make(kind, name, value, Some(parent)));
        // Link the new child behind the previous last child — libxml2's
        // xmlAddChild (`prev->next = cur; cur->prev = prev`, tree.c:3525-3528).
        // The new node is last: its `sib_next` stays NO_SIB.
        let last = self.nodes[parent.node as usize].children.last().copied();
        if let Some(last) = last {
            self.nodes[last.node as usize].sib_next = id.node;
            self.nodes[id.node as usize].sib_prev = last.node;
        }
        self.nodes[parent.node as usize].children.push(id);
        id
    }

    /// Append a node of an arbitrary kind under `parent`, with NO coalescing.
    ///
    /// Every public text builder merges into a trailing text sibling, because
    /// libxml2's PARSER does that (`xmlSAX2Text`, SAX2.c:2492: adjacent text
    /// coalesces). libxml2's tree CONSTRUCTORS do not — two `xmlNewText` under
    /// one parent stay two nodes, and libxslt then sees two. A faithful copy of
    /// a host tree therefore needs a builder that
    /// never merges, and it is the only way to reach a CDATA node from outside
    /// the crate (kind [`NodeKind::Text`] + the `cdata` marker).
    pub fn push_raw(
        &mut self,
        parent: NodeId,
        kind: NodeKind,
        name: &str,
        value: Option<&str>,
    ) -> NodeId {
        let id = self.push(parent, kind, name, value.map(String::from));
        self.hook_created(id);
        id
    }

    /// Append character data under `parent`, merging with a preceding text
    /// sibling (libxml2 `xmlSAX2Text`, SAX2.c:2492: adjacent text — including
    /// NOCDATA-merged CDATA and inline-expanded entities/charrefs — coalesce
    /// into one node). Returns the (possibly existing) text node.
    ///
    /// Result trees never merge marked (`noenc`) text with plain text: this is
    /// [`push_text_marked`] with `noenc = false` — same rule for unmarked text.
    pub fn push_text(&mut self, parent: NodeId, text: &str) -> NodeId {
        self.push_text_marked(parent, text, false)
    }

    /// Append character data under `parent` with the disable-output-escaping
    /// marker `noenc` (libxslt result-tree text). The merge rule comes
    /// from xsltCopyTextString (transform.c:929-951): text coalesces into the
    /// last child ONLY when it is a text node AND the marker matches
    /// (`target->last->name == cur->name` — marked text keeps the
    /// `xmlStringTextNoenc` name, plain text keeps `xmlStringText`); a marked
    /// and a plain adjacent text therefore stay separate nodes (probes P6/P6b/
    /// P9b: identical bytes either way, but the node structure differs and
    /// the serializer must not escape one side). xsltCopyText (:1057-1064)
    /// applies the same rule when copying source text. A trailing CDATA
    /// sibling is never merged (:946-950 requires `name == xmlStringText`,
    /// and a CDATA node has none) — the `!n.cdata` guard. Result-
    /// tree text copies go through [`push_text_result`] instead; this helper
    /// is the plain-text push (tests, tree building).
    pub fn push_text_marked(&mut self, parent: NodeId, text: &str, noenc: bool) -> NodeId {
        self.push_text_marked_owned(parent, text.to_string(), noenc)
    }

    /// [`Self::push_text_marked`] taking OWNERSHIP of the text — the parser's
    /// text road collects a run into a `String` it never reads again, so the
    /// node takes the buffer instead of a second copy (one allocation per text
    /// run instead of two). Same rules as the borrowed form.
    pub fn push_text_marked_owned(&mut self, parent: NodeId, text: String, noenc: bool) -> NodeId {
        let last_id = self.children(parent).last().copied();
        if let Some(id) = last_id {
            let mergeable = {
                let n = &self.nodes[id.node as usize];
                n.kind == NodeKind::Text && !n.cdata && n.noenc == noenc
            };
            if mergeable {
                if let Some(v) = &mut self.nodes[id.node as usize].value {
                    v.push_str(&text);
                }
                // The merge branch — the node keeps its identity.
                self.hook_appended(id, &text);
                return id;
            }
        }
        let id = self.push(parent, NodeKind::Text, "", Some(text));
        self.nodes[id.node as usize].noenc = noenc;
        self.hook_created(id);
        id
    }

    /// [`Self::push_text`] taking OWNERSHIP of the collected text — the
    /// allocation the caller already built becomes the node's value.
    pub fn push_text_owned(&mut self, parent: NodeId, text: String) -> NodeId {
        self.push_text_marked_owned(parent, text, false)
    }

    /// Append result-tree character data with libxslt's full merge + CDATA
    /// rules. This is the single helper behind every text-copy site
    /// (xsltCopyTextString / xsltCopyText), so `noenc` carries the DOE marker
    /// and `cdata` is what `TransformContext::cdata_target` computes — whether
    /// the insert point is an element listed in `style->cdataSection` under an
    /// XML output type.
    ///
    /// The branch order mirrors transform.c:905-951 (xsltCopyTextString) and
    /// :1012-1064 (xsltCopyText), which share the same logic:
    /// - **cdata branch FIRST** (:909-928 / :1015-1060): when `cdata`, text into
    ///   a cdata-section element becomes a CDATA node EVEN WHEN MARKED (the
    ///   marker is moot — CDATA dumps raw). It merges into a trailing CDATA
    ///   sibling (xsltAddTextString); otherwise a fresh CDATA node is created
    ///   (xmlNewCDataBlock — no name, so `noenc` stays false).
    /// - **non-cdata**: merge into the last child ONLY when it is a plain (non-
    ///   cdata) Text node whose marker matches (`target->last->name == cur->name`
    ///   — marked and plain text stay separate). A trailing CDATA sibling
    ///   is NOT merged here (it is `XML_CDATA_SECTION_NODE`, not `XML_TEXT_NODE`).
    ///
    /// Divergence recorded: xsltCopyText's extra merge branch
    /// (:1062-1064 — "last is CDATA && cur is marked → merge into the CDATA") is
    /// NOT ported. It is unreachable: for the last child to be CDATA, an earlier
    /// copy created it via the cdata branch (same target, same static name/ns,
    /// same constant output type), so the cdata branch fires again and merges
    /// there — this branch is never reached.
    /// `interned` marks a FRESH text node's content as a dict pointer:
    /// the literal-text callers pass `true`, every computed caller `false`. A
    /// MERGE always clears it on the target — xmlStrncatNew builds a fresh
    /// buffer, so the merged node is never a pool pointer, even when the piece
    /// that started it was interned (probe `lit-vo-merge`: `head` + value-of →
    /// `headtail` NOT interned). A CDATA node is never interned (the dump's
    /// CDATA_SECTION line carries no flag).
    pub fn push_text_result(
        &mut self,
        parent: NodeId,
        text: &str,
        noenc: bool,
        cdata: bool,
        interned: bool,
    ) -> NodeId {
        let last_id = self.children(parent).last().copied();
        if cdata {
            if let Some(id) = last_id {
                let n = &self.nodes[id.node as usize];
                if n.kind == NodeKind::Text && n.cdata {
                    if let Some(v) = &mut self.nodes[id.node as usize].value {
                        v.push_str(text);
                    }
                    self.nodes[id.node as usize].interned = false;
                    self.hook_appended(id, text);
                    return id;
                }
            }
            let id = self.push(parent, NodeKind::Text, "", Some(text.to_string()));
            self.nodes[id.node as usize].cdata = true;
            self.hook_created(id);
            return id;
        }
        if let Some(id) = last_id {
            let mergeable = {
                let n = &self.nodes[id.node as usize];
                n.kind == NodeKind::Text && !n.cdata && n.noenc == noenc
            };
            if mergeable {
                if let Some(v) = &mut self.nodes[id.node as usize].value {
                    v.push_str(text);
                }
                self.nodes[id.node as usize].interned = false;
                self.hook_appended(id, text);
                return id;
            }
        }
        let id = self.push(parent, NodeKind::Text, "", Some(text.to_string()));
        self.nodes[id.node as usize].noenc = noenc;
        self.nodes[id.node as usize].interned = interned;
        self.hook_created(id);
        id
    }

    /// Create a comment node under `parent`.
    pub fn push_comment(&mut self, parent: NodeId, text: &str) -> NodeId {
        self.push_comment_opt(parent, Some(text))
    }

    /// Create a comment node under `parent` with OPTIONAL content. `None` is
    /// libxml2's NULL-content comment — the serializer writes NOTHING for it
    /// (xmlsave.c `if (cur->content != NULL)`), unlike `Some("")` which yields
    /// `<!---->`. `xsl:comment` with an empty sequence constructor passes NULL
    /// (xsltEvalTemplateString returns NULL when the instruction has no
    /// children — transform.c:4274, templates.c:223; probed: an empty
    /// `<xsl:comment/>` serializes to nothing, not `<!---->`).
    pub fn push_comment_opt(&mut self, parent: NodeId, text: Option<&str>) -> NodeId {
        let id = self.push(parent, NodeKind::Comment, "", text.map(String::from));
        self.hook_created(id);
        id
    }

    /// Create a processing-instruction node under `parent`. `content` is `None`
    /// for `<?target?>` (libxml2 passes a NULL content) and `Some("")` for
    /// `<?target ?>`; the serializer distinguishes the two.
    pub fn push_pi(&mut self, parent: NodeId, target: &str, content: Option<&str>) -> NodeId {
        let id = self.push(parent, NodeKind::Pi, target, content.map(String::from));
        self.hook_created(id);
        id
    }

    /// Create an entity-reference node under `parent` (libxml2
    /// `xmlNewReference` + `xmlAddChild` via `xmlSAX2Reference`, SAX2.c:2499).
    /// The entity name rides in `name` (the node's `content` is NULL in the C);
    /// `value` stays `None`. Only the parser's tolerated-undeclared-general-
    /// entity arm creates these.
    pub fn push_entity_ref(&mut self, parent: NodeId, name: &str) -> NodeId {
        let id = self.push(parent, NodeKind::EntityRef, name, None);
        self.hook_created(id);
        id
    }

    /// Create an element with the given name under `parent`. The name is the
    /// local name when a namespace prefix is bound, otherwise the full name.
    pub fn new_element(&mut self, parent: NodeId, name: &str) -> NodeId {
        let id = self.push(parent, NodeKind::Element, name, None);
        self.hook_created(id);
        id
    }

    /// Create an element under `parent` and insert it as the FIRST child —
    /// libxml2's `xmlAddPrevSibling(parent->children, node)` / `xmlAddChild`
    /// pair (HTMLtree.c:274-277, htmlSetMetaEncoding's meta creation): both
    /// branches put the new node first (an empty parent's append IS the first
    /// child), so one insertion point covers them. The arena invariant "new
    /// children are appended" is deliberately bent here — this is the one
    /// site that needs positional insertion.
    pub fn prepend_element(&mut self, parent: NodeId, name: &str) -> NodeId {
        let id = NodeRef::new(self.doc_id, self.nodes.len() as u32);
        self.nodes
            .push(make(NodeKind::Element, name, None, Some(parent)));
        // The new node goes FIRST: link it ahead of the old first child
        // (xmlAddPrevSibling, HTMLtree.c:274-277). Its `sib_prev` stays NO_SIB.
        let first = self.nodes[parent.node as usize].children.first().copied();
        if let Some(first) = first {
            self.nodes[first.node as usize].sib_prev = id.node;
            self.nodes[id.node as usize].sib_next = first.node;
        }
        self.nodes[parent.node as usize].children.insert(0, id);
        // The new node sits FIRST in the child list but LAST in the arena —
        // the child order stops matching the arena order — the docord stamp
        // goes (see the field).
        self.arena_in_doc_order = false;
        id
    }

    /// Create an attribute node on `elem` with the given name and value
    /// (already entity-expanded and normalized by the parser). The name is the
    /// local name when a namespace prefix is bound, otherwise the full name.
    pub fn set_attribute(&mut self, elem: NodeId, name: &str, value: &str) -> NodeId {
        self.set_attribute_opt(elem, name, Some(value))
    }

    /// [`Self::set_attribute`] with an ABSENT value — libxml2's attribute node
    /// with NO text child (SAX2.c:1352-1357 creates the child only when
    /// `value != NULL`). The HTML reader produces those for a valueless
    /// non-boolean attribute (`<p foo>`), and the HTML serializer dumps such an
    /// attribute as a bare name (HTMLtree.c:687).
    pub fn set_attribute_opt(&mut self, elem: NodeId, name: &str, value: Option<&str>) -> NodeId {
        self.set_attribute_owned(elem, name.to_string(), value.map(str::to_string))
    }

    /// [`Self::set_attribute_opt`] taking OWNERSHIP of the name and value —
    /// the parser's start-tag road collects them into Strings it never reads
    /// again (the attribute node is their only home), so the node takes the
    /// buffers instead of a second copy: one allocation per attribute instead
    /// of two. Same rules as the borrowed form.
    pub fn set_attribute_owned(
        &mut self,
        elem: NodeId,
        name: String,
        value: Option<String>,
    ) -> NodeId {
        let id = NodeRef::new(self.doc_id, self.nodes.len() as u32);
        self.nodes
            .push(make_owned(NodeKind::Attribute, name, value, Some(elem)));
        self.nodes[elem.node as usize].attrs.push(id);
        self.hook_attr_created(elem, id);
        id
    }

    /// `xmlSetNsProp` (tree.c:7010-7052) — set attribute `name` on `elem` to
    /// `value`, deduplicating by (local name, namespace URI). An existing
    /// attribute with the same name and the SAME namespace binding (both in no
    /// namespace, or both bound with equal href) is UPDATED in place (value +
    /// binding) instead of a second attribute being appended — libxslt's
    /// `xsltShallowCopyAttr` relies on this (transform.c:1196-1199: "xmlSetNsProp()
    /// will take care of duplicates and assigns the new namespace even to a
    /// duplicate"). Returns the attribute node — the updated one when a
    /// duplicate was found, a fresh one otherwise. The lookup matches
    /// `xmlGetPropNodeInternal`: ns-presence must agree (None vs Some), and
    /// when both bound the hrefs must be equal.
    pub fn set_ns_attribute(
        &mut self,
        elem: NodeId,
        name: &str,
        value: &str,
        ns: Option<NodeId>,
    ) -> NodeId {
        self.set_ns_attribute_opt(elem, name, Some(value), ns)
    }

    /// [`Self::set_ns_attribute`] with an ABSENT value — libxml2 keeps
    /// `prop->children = NULL` when `value == NULL`, in BOTH arms (tree.c:6573-6600:
    /// the duplicate update frees the old children and only re-adds them when
    /// `value != NULL`; the fresh creation passes NULL through). `xsltShallowCopyAttr`
    /// feeds `xmlNodeListGetString(attr->children)` verbatim (transform.c:1180 —
    /// NULL for a valueless attribute), so a valueless source attribute stays
    /// valueless in the result: the HTML serializer dumps it bare (HTMLtree.c:687)
    /// while the XML method still writes `name=""` (xmlsave.c:737).
    pub fn set_ns_attribute_opt(
        &mut self,
        elem: NodeId,
        name: &str,
        value: Option<&str>,
        ns: Option<NodeId>,
    ) -> NodeId {
        let ns_href = ns.map(|n| self.get(n).value.clone().unwrap_or_default());
        let attrs = self.attributes(elem).to_vec();
        for a in attrs {
            let (aname, a_href) = {
                let an = self.get(a);
                (
                    an.name.clone(),
                    an.ns.map(|n| self.get(n).value.clone().unwrap_or_default()),
                )
            };
            if aname != name {
                continue;
            }
            let matches = match (&ns_href, &a_href) {
                (None, None) => true,
                (Some(h), Some(ah)) => h == ah,
                _ => false,
            };
            if matches {
                self.nodes[a.node as usize].value = value.map(str::to_string);
                self.nodes[a.node as usize].ns = ns;
                // The xmlSetNsProp duplicate-update path — the
                // attribute keeps its identity, value and binding are replaced.
                self.hook_attr_updated(a, value, ns);
                return a;
            }
        }
        let id = self.set_attribute_opt(elem, name, value);
        self.set_namespace(id, ns);
        id
    }

    /// Add a namespace declaration to `elem` (`prefix` "" = default
    /// namespace, `href` may be empty = "no namespace"). Returns the
    /// namespace node.
    pub fn add_namespace(&mut self, elem: NodeId, prefix: &str, href: &str) -> NodeId {
        let id = NodeRef::new(self.doc_id, self.nodes.len() as u32);
        self.nodes.push(make(
            NodeKind::Namespace,
            prefix,
            Some(href.to_string()),
            Some(elem),
        ));
        self.nodes[elem.node as usize].ns_defs.push(id);
        self.hook_ns_created(elem, id);
        id
    }

    /// Declare `prefix` on `elem` without a namespace: libxml2's `xmlNs` with a NULL `href`, which
    /// the XML reader makes for a name in the text of an entity. The namespace axis shows it, but
    /// nothing is bound to it and it is not written out.
    pub fn add_unbound_namespace(&mut self, elem: NodeId, prefix: &str) -> NodeId {
        let id = NodeRef::new(self.doc_id, self.nodes.len() as u32);
        self.nodes
            .push(make(NodeKind::Namespace, prefix, None, Some(elem)));
        self.nodes[elem.node as usize].ns_defs.push(id);
        self.hook_ns_created(elem, id);
        id
    }

    /// Declare `prefix` on `elem`, with [`Document::add_unbound_namespace`] if there is no `href`.
    pub fn declare_namespace(&mut self, elem: NodeId, prefix: &str, href: Option<&str>) -> NodeId {
        match href {
            Some(href) => self.add_namespace(elem, prefix, href),
            None => self.add_unbound_namespace(elem, prefix),
        }
    }

    /// Relocate a namespace declaration: detach it from `from`'s `ns_defs` and
    /// PREPEND it to `to`'s. This is libxslt's exclude-result-prefixes
    /// decl-move (xslt.c:3586-3592, `ns->next = root->nsDef; root->nsDef = ns`
    /// — the moved decl lands at the head of the root's list, so a later
    /// same-prefix declaration on the source element does not win the scope).
    /// The decl node itself is unchanged (same prefix/href); its parent is
    /// updated to `to`. Used by the preprocessing decl-move.
    pub fn move_namespace(&mut self, from: NodeId, to: NodeId, ns: NodeId) {
        self.nodes[from.node as usize].ns_defs.retain(|&x| x != ns);
        self.nodes[to.node as usize].ns_defs.insert(0, ns);
        self.nodes[ns.node as usize].parent = Some(to);
    }

    /// The hidden namespace node for the predefined `xml` prefix (libxml2
    /// `xmlTreeEnsureXMLDecl` / `doc->oldNs`). Created eagerly by
    /// [`Document::new`]; it is not in any element's `ns_defs` and is skipped
    /// by [`Document::document_order`].
    pub fn xml_namespace(&self) -> NodeId {
        self.xml_ns
            .expect("the xml namespace node is created by Document::new")
    }

    /// Bind `node`'s name to namespace `ns` (parser/XSLT sets this while
    /// resolving prefixes). `None` clears the binding.
    pub fn set_namespace(&mut self, node: NodeId, ns: Option<NodeId>) {
        self.nodes[node.node as usize].ns = ns;
        self.hook_ns_bound(node, ns);
    }

    pub fn children(&self, node: NodeId) -> &[NodeId] {
        &self.nodes[node.node as usize].children
    }

    pub fn attributes(&self, node: NodeId) -> &[NodeId] {
        &self.nodes[node.node as usize].attrs
    }

    pub fn namespace_declarations(&self, node: NodeId) -> &[NodeId] {
        &self.nodes[node.node as usize].ns_defs
    }

    pub fn parent(&self, node: NodeId) -> Option<NodeId> {
        self.nodes[node.node as usize].parent
    }

    pub fn first_child(&self, node: NodeId) -> Option<NodeId> {
        self.children(node).first().copied()
    }

    /// The next sibling of `node`, or None if it is the last child or the
    /// node is detached — the link libxml2 reads off `node->_next`
    /// (xpath.c:7638), maintained at every child-list mutation site. The
    /// link is an arena index; the handle carries this document's id.
    pub fn next_sibling(&self, node: NodeId) -> Option<NodeId> {
        self.sib_handle(self.get(node).sib_next)
    }

    /// The previous sibling of `node`, or None if it is the first child or
    /// the node is detached — libxml2's `node->_prev` (xpath.c:8153).
    pub fn prev_sibling(&self, node: NodeId) -> Option<NodeId> {
        self.sib_handle(self.get(node).sib_prev)
    }

    /// Turn a sibling link (arena index, [`NO_SIB`] = none) into a handle
    /// carrying this document's id.
    fn sib_handle(&self, i: u32) -> Option<NodeId> {
        if i == NO_SIB {
            None
        } else {
            Some(NodeRef::new(self.doc_id, i))
        }
    }

    /// Look up an attribute of `elem` by qualified name.
    pub fn attribute(&self, elem: NodeId, name: &str) -> Option<NodeId> {
        self.attributes(elem)
            .iter()
            .copied()
            .find(|&a| self.get(a).name == name)
    }

    /// `xmlHasProp`'s DTD branch (2.11.9 tree.c:6794-6812), reached when the
    /// node carries no property of that name: the DTD's attribute-declaration
    /// table is consulted with the element's LOCAL name (`node->name`) and the
    /// ATTRIBUTE's split name, and the declaration's `defaultValue` is handed
    /// back — `None` here for `#IMPLIED`/`#REQUIRED`, which is what the C's
    /// `attrDecl->defaultValue != NULL` test filters.
    ///
    /// Two gates matter. `xmlCheckDTD` is a constant 1 in 2.11.9 (tree.c:127,
    /// never reassigned), so the branch is always reachable; but the extSubset
    /// lookup sits INSIDE the `doc->intSubset != NULL` test, so a document with
    /// no DOCTYPE never consults a DTD at all. The merged first-wins table
    /// already puts internal declarations ahead of external ones, matching the
    /// C's int-then-ext order — including the rule that a declaration found
    /// internally with NO default value stops the search there (the C only
    /// consults the external subset when `attrDecl == NULL`).
    ///
    /// the only engine caller is `xinclude.rs`'s `Ctxt::prop`.
    /// `pub` (was `pub(crate)`) for the capi copy-IN road's tests,
    /// like [`Self::entity_uri`] — the capi asserts the copied defaults through
    /// this very lookup.
    pub fn dtd_attr_default(&self, elem: &str, name: &str) -> Option<String> {
        if !self.has_int_subset {
            return None;
        }
        let (local, prefix) = split_qname2(name);
        self.attr_defaults
            .get(&(elem.to_string(), local, prefix))
            .and_then(|v| v.clone())
    }

    /// `xmlNodeGetAttrValue(elem, "base", XML_XML_NAMESPACE)` (tree.c:5037) —
    /// the element's `xml:base` value. The parser binds an `xml:`-prefixed
    /// attribute to the hidden `xml` namespace node (parser.rs `resolve_ns`),
    /// so the namespace check is that node's identity; an UNPREFIXED `base`
    /// attribute is a different attribute and never matches.
    ///
    /// `pub(crate)` because the XInclude `xml:base` fixup reads the
    /// RAW attribute value twice (xinclude-2.11.9.c:1551 and :1592), which is
    /// `xmlGetNsProp`, the same lookup.
    pub(crate) fn xml_base(&self, elem: NodeId) -> Option<String> {
        let xml_ns = self.xml_namespace();
        self.attributes(elem)
            .iter()
            .copied()
            .find(|&a| {
                let n = self.get(a);
                n.name == "base" && n.ns == Some(xml_ns)
            })
            .and_then(|a| self.get(a).value.clone())
    }

    /// `xmlNodeGetBase` (libxml2 tree.c:4982-5096) — the base URI a relative
    /// reference resolves against at `node`: walk UP the ancestors collecting
    /// every `xml:base` (each one resolving the previous with
    /// `xmlBuildURISafe`), then combine what is left with `doc->URL`. `None`
    /// when neither an `xml:base` nor a document URL exists — libxslt's C
    /// returns NULL there and `document()` then builds the URI against a NULL
    /// base (functions.c:336).
    ///
    /// Divergences, all unreachable in an xsltproc run:
    /// * the `XML_HTML_DOCUMENT_NODE` `<base href>` branch (tree.c:4997-5022) —
    ///   every document xsltproc parses is an XML document node here;
    /// * the `XML_ENTITY_DECL` branch (tree.c:5025-5035) — entities are
    ///   expanded at parse time (NOENT), so no entity node is a parent-walk
    ///   target;
    /// * the `XML_NAMESPACE_DECL` early return (tree.c:4992-4993) — our
    ///   namespace nodes are declarations, never walked to from an element.
    pub fn node_base(&self, node: NodeId) -> Option<String> {
        self.node_base_with(node, self.url.as_deref())
    }

    /// [`Document::node_base`] with the DOCUMENT-URL fallback REPLACED. The `xml:base` ancestor
    /// walk is identical (every chain style's
    /// doc is a clone of the merged arena, so the same nodes are walked
    /// whichever document is asked); only the final `doc->URL` combination
    /// (tree.c:5062-5074) differs. libxslt reads that URL from `inst->doc` — the
    /// document the INSTRUCTION lives in — and an `xsl:include`d file's top-level
    /// items live in the INCLUDED document, because `xsltParseStylesheetInclude`
    /// (imports.c:252-269) installs `style->doc = include->doc` while parsing.
    /// The caller therefore passes the included file's URL here.
    pub fn node_base_with(&self, node: NodeId, url: Option<&str>) -> Option<String> {
        let mut found: Option<String> = None;
        let mut cur = Some(node);
        while let Some(c) = cur {
            cur = self.parent(c);
            if self.get(c).kind != NodeKind::Element {
                continue;
            }
            let Some(base) = self.xml_base(c) else {
                continue;
            };
            // One that is no URI reference ends the walk without an answer (tree.c:5466-5470).
            let whole = match found {
                None => base,
                Some(inner) => crate::parse::parser::build_uri(&inner, Some(&base))?,
            };
            // These are absolute (tree.c:5474-5477).
            if ["http://", "ftp://", "urn:"]
                .iter()
                .any(|scheme| whole.starts_with(scheme))
            {
                return Some(whole);
            }
            found = Some(whole);
        }
        match (found, url) {
            (Some(inner), Some(url)) => crate::parse::parser::build_uri(&inner, Some(url)),
            (inner, url) => inner.or_else(|| url.map(str::to_string)),
        }
    }

    /// `xmlNodeSetBase` (tree-2.11.9.c:5344-5395) for an ELEMENT: write `value`
    /// into the element's `xml:base` attribute through `xmlSetNsProp` (:5390),
    /// which DEDUPLICATES by (local name, namespace) — an element that already
    /// carries one is UPDATED in place, not given a second attribute.
    ///
    /// `xmlPathToURI` (:5388) IS applied: the filed "unreachable" simplification was WRONG — the
    /// XInclude fixup's `base` can be the include node's RAW `xml:base` attribute
    /// (xinclude-2.11.9.c:1551), which carries a backslash, a space or a Windows drive path, and
    /// the load still succeeds because an unparseable base makes xmlBuildURI answer the href alone.
    /// The conversion is PLATFORM-SPLIT (uri-2.11.9.c:2552-2568): the WINDOWS judge answers
    /// `file:/C:/sub` for `xml:base="C:\sub"`, the LINUX judge percent-escapes the verbatim canonic
    /// path to `C%3A%5Csub` (case `xinclude-base-drive`); see
    /// [`crate::parse::parser::path_to_uri`].
    ///
    /// `xmlSearchNsByHref(doc, cur, XML_XML_NAMESPACE)` (:5385-5387) answers
    /// NULL only for a document with no `xml` namespace, which
    /// [`Document::new`] always creates.
    ///
    /// The XInclude fixup's only writer.
    pub fn node_set_base(&mut self, elem: NodeId, value: &str) {
        let ns = self.xml_namespace();
        self.set_ns_attribute(
            elem,
            "base",
            &crate::parse::parser::path_to_uri(value),
            Some(ns),
        );
    }

    /// String-value per XPath 1.0 §5 and libxml2 `xmlNodeGetContent`:
    /// text/comment/PI give their own content, attribute gives its value,
    /// namespace gives its href, element/root concatenate the text-node
    /// descendants in document order (comments and PIs contribute nothing).
    pub fn string_value(&self, node: NodeId) -> String {
        let n = self.get(node);
        match n.kind {
            NodeKind::Text
            | NodeKind::Comment
            | NodeKind::Pi
            | NodeKind::Namespace
            | NodeKind::Attribute => n.value.clone().unwrap_or_default(),
            NodeKind::Element | NodeKind::Root => {
                let mut out = String::new();
                self.collect_text(node, &mut out);
                out
            }
            // An entity reference has no content (libxml2 `xmlNodeGetContent`
            // returns NULL for XML_ENTITY_REF_NODE); value-of never reaches one
            // anyway — node()/collect_text exclude it.
            NodeKind::EntityRef => String::new(),
        }
    }

    fn collect_text(&self, node: NodeId, out: &mut String) {
        for &child in self.children(node) {
            match self.get(child).kind {
                NodeKind::Text => {
                    if let Some(v) = &self.get(child).value {
                        out.push_str(v);
                    }
                }
                NodeKind::Element | NodeKind::Root => self.collect_text(child, out),
                _ => {}
            }
        }
    }

    /// All tree nodes, root first, in document order (pre-order over the
    /// children lists). Attribute and namespace nodes are not part of the
    /// child chain and are excluded.
    pub fn document_order(&self) -> Vec<NodeId> {
        let mut out = Vec::with_capacity(self.nodes.len());
        let mut stack = vec![self.root()];
        while let Some(id) = stack.pop() {
            out.push(id);
            for &child in self.get(id).children.iter().rev() {
                stack.push(child);
            }
        }
        out
    }

    /// The namespace URI bound to `prefix` in scope of `node`, walking up the
    /// ancestor chain (libxml2 `xmlSearchNs`, tree.c:5743). `prefix` "" is
    /// the default namespace. Returns the href, or None if no declaration is
    /// in scope. Works from any node (attributes and namespace nodes walk up
    /// to the enclosing element).
    pub fn resolve_namespace(&self, node: NodeId, prefix: &str) -> Option<&str> {
        let mut cur = node;
        loop {
            for &ns in self.namespace_declarations(cur) {
                if self.get(ns).name == prefix && self.get(ns).value.is_some() {
                    return self.get(ns).value.as_deref();
                }
            }
            cur = self.parent(cur)?;
        }
    }

    /// The namespace *declaration node* bound to `prefix` in scope of `node`
    /// (the node whose `name` is the prefix), walking up the ancestor chain.
    /// Unlike [`Document::resolve_namespace`] this returns the node so the
    /// parser can record the binding (libxml2 `node->ns` points at the `xmlNs`).
    pub fn namespace_decl(&self, node: NodeId, prefix: &str) -> Option<NodeId> {
        let mut cur = node;
        loop {
            for &ns in self.namespace_declarations(cur) {
                if self.get(ns).name == prefix && self.get(ns).value.is_some() {
                    return Some(ns);
                }
            }
            cur = self.parent(cur)?;
        }
    }

    /// The namespace URI bound to this node's own name (None = no namespace).
    /// This is what the parser stores when resolving prefixes; an unprefixed
    /// element is bound to the default namespace, an unprefixed attribute to
    /// nothing.
    pub fn namespace_uri(&self, node: NodeId) -> Option<&str> {
        let ns = self.get(node).ns?;
        self.get(ns).value.as_deref()
    }

    /// Register `attr`'s value as a document ID (libxml2 `xmlAddID`,
    /// valid.c:2273; the table is built at tree-build time by
    /// xmlSAX2AttributeNs, SAX2.c:2087-2121). Empty values are never
    /// registered — xmlAddIDInternal refuses `value[0] == 0` (valid.c:2190).
    /// A duplicate value keeps the first registration and returns false
    /// (libxml2 emits the non-fatal "ID ... already defined" warning,
    /// valid.c:2290, which goes to stderr and is ignored). Returns true when
    /// the ID was newly registered.
    pub fn add_id(&mut self, value: &str, attr: NodeId) -> bool {
        if value.is_empty() {
            return false;
        }
        if self.ids.contains_key(value) {
            return false;
        }
        self.ids.insert(value.to_string(), attr);
        true
    }

    /// Register `attr`'s value as a reference (libxml2 `xmlAddRef`,
    /// valid.c:2544). Unlike IDs there is no empty-value check, and
    /// duplicates accumulate (one list per value). xsltproc never reads this
    /// table; it exists for model completeness.
    pub fn add_ref(&mut self, value: &str, attr: NodeId) {
        self.refs.entry(value.to_string()).or_default().push(attr);
    }

    /// The attribute node carrying ID `value` (libxml2 `xmlGetID`,
    /// valid.c:2419), or None when unregistered. XPath's `id()` looks
    /// up the attribute and takes its parent element (xpath.c:7006-7016).
    pub fn get_id(&self, value: &str) -> Option<NodeId> {
        self.ids.get(value).copied()
    }

    /// The attribute nodes referencing `value` (libxml2 `xmlGetRefs`), in
    /// registration order; empty when unregistered.
    pub fn get_refs(&self, value: &str) -> &[NodeId] {
        match self.refs.get(value) {
            Some(v) => v,
            None => &[],
        }
    }

    /// `doc->standalone` (the capi copy-IN reads it off the HOST's
    /// doc; `standalone == 1` is the only "yes"). Gates the external-entity
    /// table in [`Self::entity_uri`].
    pub fn set_standalone(&mut self, standalone: bool) {
        self.standalone = standalone;
    }

    /// Record one HOST DTD entity declaration (the capi copy-IN road:
    /// the host's libxml2 parsed the DOCTYPE, and `xmlGetDocEntity` reads the
    /// declarations off its DTD hash tables). The merge is the SAME
    /// [`crate::parse::dtd::merge_entity`] the parse road's
    /// [`crate::parse::dtd::Dtd::declare_entity`] runs, so the two roads cannot
    /// drift: internal declarations win first-wins, the external subset keeps
    /// its own first-wins copy, and an external-only name is standalone-gated
    /// in [`Self::entity_uri`]. Call the internal subset FIRST (the parse road's
    /// order — parser.c:10781-10797).
    pub fn declare_entity(
        &mut self,
        name: String,
        decl: crate::parse::dtd::EntityDecl,
        external: bool,
    ) {
        crate::parse::dtd::merge_entity(
            &mut self.entities,
            &mut self.ext_entity_names,
            &mut self.ext_entities,
            name,
            decl,
            external,
        );
    }

    /// Record one HOST DTD attribute-declaration default (the capi
    /// copy-IN road: the host's libxml2 parsed the DOCTYPE, and `xmlHasProp`'s
    /// DTD branch reads the declarations off `intSubset->attributes` /
    /// `extSubset->attributes`, tree.c:6298-6310). Keyed like
    /// [`crate::parse::dtd::Dtd::attr_defaults`] (element RAW name, attribute
    /// LOCAL name, prefix — the split `xmlSplitQName4` already did at declaration
    /// time, SAX2.c:634) and FIRST-WINS, the same rule the parse road runs
    /// (parser.rs:2213 — `xmlHashAddEntry3` refuses a duplicate key,
    /// valid.c:1682). An entry with NO default (#IMPLIED/#REQUIRED) is recorded
    /// too — it blocks a later declaration exactly like a value does, because the
    /// C stops the search at the first declaration FOUND (tree.c:6302-6305: the
    /// external subset is consulted only when `attrDecl == NULL`). Call the
    /// internal subset FIRST (the parse road's order — parser.c:10781-10797).
    pub fn declare_attr_default(
        &mut self,
        elem: String,
        name: String,
        prefix: Option<String>,
        default: Option<String>,
    ) {
        self.attr_defaults
            .entry((elem, name, prefix))
            .or_insert(default);
    }

    /// The metadata bundle (see [`DtdMeta`]); the capi unit tests pin
    /// it after a copy-IN.
    pub fn dtd_meta(&self) -> DtdMeta {
        DtdMeta {
            standalone: self.standalone,
            has_int_subset: self.has_int_subset,
            int_ids: self.int_ids.clone(),
            ext_ids: self.ext_ids.clone(),
        }
    }

    /// The `xmlGetDocEntity` lookup (2.11.9 entities.c:541-563) that
    /// `unparsed-entity-uri()` performs: the internal-subset
    /// entity table first, the external-subset table only when the document
    /// is not standalone, then the predefined-entity fallback — whose URI is
    /// always NULL, so it behaves exactly like "not found". Parameter
    /// entities live in the separate `pentities` table (entities.c:262-266)
    /// and are NEVER found (probed: `<!ENTITY % pe SYSTEM 'pe.ent'>` +
    /// `unparsed-entity-uri('pe')` → ""). Returns the entity's system URI
    /// (resolved against the declaring file's URI at declaration time), or
    /// None when there is none: an empty name, an undeclared name, an
    /// internal value-only entity, or an external-subset-only name under
    /// standalone="yes". `pub` (was `pub(crate)`) for the capi
    /// copy-IN road's `unparsed-entity-uri` support.
    pub fn entity_uri(&self, name: &str) -> Option<&str> {
        if name.is_empty() {
            return None;
        }
        let decl = self.entities.get(name)?;
        if self.ext_entity_names.contains(name) && self.standalone {
            return None;
        }
        match decl {
            crate::parse::dtd::EntityDecl::InternalGeneral(_)
            | crate::parse::dtd::EntityDecl::InternalParameter(_)
            | crate::parse::dtd::EntityDecl::ExternalParameter { .. } => None,
            crate::parse::dtd::EntityDecl::ExternalGeneralParsed { uri, .. }
            | crate::parse::dtd::EntityDecl::ExternalGeneralUnparsed { uri, .. } => uri.as_deref(),
        }
    }

    /// Deep-copy `src` (and its whole subtree) from this document into `target` —
    /// libxml2's `xmlDocCopyNode(src, target, 1)` (tree.c:4170 → xmlStaticCopyNode
    /// `extended=1`, :3860). This is the copy xslt.c:7011 makes of the ID-carrying
    /// subtree when the `<?xml-stylesheet?>` href is fragment-only: the
    /// named element is moved into a `fake` document that is then compiled as the
    /// stylesheet. `extended=1` copies the element's own namespace declarations,
    /// its namespace binding, its attributes and its children; a binding whose
    /// declaration is NOT in the copied subtree's scope gets a fresh declaration at
    /// the top of the copied tree (tree.c:3940-3970 — xmlSearchNsSafe over the new
    /// tree first, then the original, then xmlNewNs at the root). The copy is
    /// attached under `target`'s root, so it is ready to compile. The C shares the
    /// source dictionary (xslt.c:7003-7004); we have no dictionary, so the copy is
    /// standalone — unobservable, the dictionary only interns strings.
    pub(crate) fn deep_copy_into(&self, src: NodeId, target: &mut Document) -> NodeId {
        self.copy_into(src, target, target.root())
    }

    /// [`Self::deep_copy_into`] whose result is then DETACHED: the
    /// copy has no parent, ready to be spliced into a children list by
    /// [`Self::replace_with`]. libxml2 builds the XInclude replacement inside the
    /// TARGET document and moves it into place afterwards (`xmlDocCopyNode`,
    /// xinclude-2.11.9.c:1424, then `xmlAddPrevSibling`, :2140-2148); the copy is
    /// built hanging under the target's root exactly as [`Self::deep_copy_into`]
    /// does — that matters, because [`Self::top_copied`] resolves a missing
    /// namespace declaration against "the top of the copy" while it is built.
    pub(crate) fn copy_detached_into(&self, src: NodeId, target: &mut Document) -> NodeId {
        let copy = self.copy_into(src, target, target.root());
        target.unlink(copy);
        copy
    }

    /// A parentless TEXT node in this document: `xmlNewDocText`
    /// (xinclude-2.11.9.c:1740) for a `parse="text"` replacement, before
    /// `xmlAddPrevSibling` (:2140) puts it in place. Unlike [`Self::push_text`]
    /// it never merges with a sibling — the C's `xmlAddPrevSibling` does not
    /// coalesce either (:2135 FIXME).
    pub(crate) fn new_detached_text(&mut self, text: &str) -> NodeId {
        let id = NodeRef::new(self.doc_id, self.nodes.len() as u32);
        self.nodes
            .push(make(NodeKind::Text, "", Some(text.to_string()), None));
        id
    }

    /// [`Self::deep_copy_into`] with the copy as the last child of `parent`.
    pub(crate) fn copy_into(&self, src: NodeId, target: &mut Document, parent: NodeId) -> NodeId {
        // Attribute and namespace nodes are NOT children — they ride their
        // element's `attrs` / `ns_defs` lists and are copied with it
        // (copy_element_into), so they never arrive here. The root is the
        // document node, never a child.
        match self.get(src).kind {
            NodeKind::Element => self.copy_element_into(src, target, parent),
            NodeKind::Text | NodeKind::Comment | NodeKind::Pi => {
                let n = self.get(src);
                let name = n.name.clone();
                let id = target.push(parent, n.kind, &name, n.value.clone());
                if n.kind == NodeKind::Text {
                    // The disable-output-escaping / CDATA markers ride along
                    // (tree.c:3900-3905 keeps the xmlStringTextNoenc name; our
                    // model carries it as `noenc`, tree.c:57).
                    target.get_mut(id).noenc = n.noenc;
                    target.get_mut(id).cdata = n.cdata;
                }
                id
            }
            NodeKind::Attribute | NodeKind::Namespace | NodeKind::Root => {
                unreachable!("attributes/ns-decls ride their element; the root is never a child")
            }
            // A tolerated-undeclared entity reference copies as a leaf node
            // carrying its name (tree.c xmlCopyNode keeps the name; there is no
            // content to copy). Reached only through xsl:copy-of / deep copy,
            // never by an identity template (node() excludes it).
            NodeKind::EntityRef => {
                let n = self.get(src);
                target.push(parent, n.kind, &n.name, None)
            }
        }
    }

    fn copy_element_into(&self, src: NodeId, target: &mut Document, parent: NodeId) -> NodeId {
        let copy = self.copy_element_only(src, target, parent);
        // Children (tree.c:3990-3999 — the recursion, in document order).
        let children = self.get(src).children.to_vec();
        for &c in &children {
            self.copy_into(c, target, copy);
        }
        copy
    }

    /// The copy of an element with its declarations and attributes, but without its children.
    pub(crate) fn copy_element_only(
        &self,
        src: NodeId,
        target: &mut Document,
        parent: NodeId,
    ) -> NodeId {
        let name = self.get(src).name.clone();
        let copy = target.new_element(parent, &name);
        // xmlStaticCopyNode keeps the source's line on the
        // ELEMENT copy (tree.c:3922-3924, the `else` arm of the content check;
        // non-elements carry content instead), so a context line over a copied
        // include names the ORIGINAL line.
        target.get_mut(copy).line = self.get(src).line;
        // The element's OWN namespace declarations FIRST (tree.c:3929-3934 copies
        // nsDef before the ns binding), so the binding search below sees them.
        let ns_defs = self.get(src).ns_defs.to_vec();
        for &ns in &ns_defs {
            let nn = self.get(ns);
            target.declare_namespace(copy, &nn.name, nn.value.as_deref());
        }
        // The namespace binding of the element's own name (tree.c:3936-3971).
        if let Some(ns_src) = self.get(src).ns {
            self.copy_ns_binding(ns_src, copy, target);
        }
        // Attributes (tree.c:3972-3976 — xmlCopyPropList).
        let attrs = self.get(src).attrs.to_vec();
        for &a in &attrs {
            self.copy_attribute_into(a, copy, target);
        }
        copy
    }

    fn copy_attribute_into(&self, src: NodeId, elem: NodeId, target: &mut Document) {
        let n = self.get(src);
        let attr = target.set_attribute(elem, &n.name, n.value.as_deref().unwrap_or(""));
        if let Some(ns_src) = n.ns {
            self.copy_ns_binding(ns_src, attr, target);
        }
    }

    /// Bind the copy `node` to the namespace `ns_src` declares — the libxml2
    /// xmlStaticCopyNode binding step (tree.c:3936-3971): search the NEW tree's
    /// scope by prefix (xmlSearchNsSafe over the copy); when the declaration is
    /// out of the copied subtree's scope, search the ORIGINAL and add it at the top
    /// of the new tree (xmlNewNs at the topmost copied element, :3956-3959).
    fn copy_ns_binding(&self, ns_src: NodeId, node: NodeId, target: &mut Document) {
        // The predefined `xml` namespace is NEVER re-declared: bind the copy to the
        // target's own hidden node (the C's xml ns is document-global; a literal
        // `xmlns:xml` declaration is not allowed). This is the `xml:id` attribute's
        // binding, the one case a subtree copy carries.
        if ns_src == self.xml_namespace() {
            target.set_namespace(node, Some(target.xml_namespace()));
            return;
        }
        let prefix = self.get(ns_src).name.clone();
        if let Some(found) = target.namespace_decl(node, &prefix) {
            target.set_namespace(node, Some(found));
            return;
        }
        let href = self.get(ns_src).value.clone().unwrap_or_default();
        let top = self.top_copied(node, target);
        let decl = target.add_namespace(top, &prefix, &href);
        target.set_namespace(node, Some(decl));
    }

    /// The topmost copied element at or above `node` — the node whose parent is
    /// `target`'s root. The C's "root of the new tree" (tree.c:3956-3958,
    /// `while (root->parent != NULL) root = root->parent`) is the subtree root,
    /// because the copy is not yet attached during xmlDocCopyNode; here the copy
    /// hangs under `target`'s root as it is built, so the walk stops one level
    /// lower — at the same element the C would name.
    fn top_copied(&self, node: NodeId, target: &Document) -> NodeId {
        let mut cur = node;
        while let Some(p) = target.parent(cur) {
            if p == target.root() {
                break;
            }
            cur = p;
        }
        cur
    }
}

mod copy;
mod names;
mod view;

#[cfg(test)]
mod tests;
