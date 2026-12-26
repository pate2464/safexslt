//! copy-IN: the HOST's libxml2 document → a
//! safexslt arena [`Document`], plus the NodeId ↔ host-node side table.
//!
//! The host owns every tree that crosses the boundary: it parses the
//! input, hands us an `xmlDocPtr`, and frees what we return. Our engine works on
//! an arena, so each run copies the host's tree in. The host's doc is NEVER
//! copied — `style->doc` / `ctxt->document->doc` keep pointing at it,
//! and the arena only mirrors its CONTENT.
//!
//! Four libxml2 facts the walk depends on, all read out of the ORACLE's own
//! sources — `third_party/release-src/libxml2-2.11.9`, NOT `third_party/libxml2`
//! (2.16.0, which differs):
//!
//! * **names ride verbatim.** libxml2 stores the LOCAL name in `node->name`
//!   when the prefix is bound, and the FULL qualified name when the prefix is
//!   undefined (`SAX2.c:2252-2262` builds `prefix:local` in that arm; the
//!   serializer re-adds the prefix from `ns->prefix`, `xmlsave.c`'s element dump).
//!   That is exactly our arena's convention (tree.rs `Node::name`), so a copy
//!   never splits a name.
//! * **an href-NULL namespace is libxml2's placeholder, not a declaration.**
//!   An element in the text of an entity whose namespace is declared outside of
//!   it gets an `xmlNs` with `href == NULL` (`SAX2.c:2386` via `xmlNewNs`,
//!   tree.c:733-790). Nothing is bound to it, but the namespace axis shows it, so
//!   it is copied as [`safexslt::tree::Document::add_unbound_namespace`] makes it.
//! * **declarations land in `nsDef` in order** (`SAX2.c:2318-2330` appends), so
//!   walking the list reproduces the document order our arena keeps.
//! * **the `xml` prefix lives in `doc->oldNs`**, created lazily by
//!   `xmlTreeEnsureXMLDecl` (tree.c:6093-6112) and handed back for that prefix by
//!   `xmlSearchNs` (tree.c:8561-8568). Our arena holds the same hidden node
//!   (`Document::xml_namespace`), so a binding to `oldNs` maps to it and no
//!   declaration node is invented. 2.11.9's `xmlNewNs` even REFUSES to add an
//!   `xml` declaration carrying the reserved URI (tree.c:739-742), which is why
//!   the prefix only ever arrives through `oldNs`.
//!
//! The side table is what an extension function needs: a node-set that
//! crosses into host code is libxml2's, so every arena node we copy must remember
//! the host pointer that produced it, and a host pointer must find its arena node
//! back.

use safexslt::tree::NumberMap as HashMap;
use std::borrow::Cow;
use std::cell::OnceCell;

use core::ffi::{CStr, c_char};

use safexslt::parse::dtd::EntityDecl;
use safexslt::tree::{Document, NodeId, NodeKind};

use crate::libxml2::{
    XML_CDATA_SECTION_NODE, XML_COMMENT_NODE, XML_DOCUMENT_NODE, XML_ELEMENT_NODE,
    XML_ENTITY_REF_NODE, XML_EXTERNAL_GENERAL_PARSED_ENTITY, XML_EXTERNAL_GENERAL_UNPARSED_ENTITY,
    XML_EXTERNAL_PARAMETER_ENTITY, XML_HTML_DOCUMENT_NODE, XML_INTERNAL_GENERAL_ENTITY,
    XML_INTERNAL_PARAMETER_ENTITY, XML_PI_NODE, XML_TEXT_NODE, XmlAttr, XmlAttrDecl, XmlChar,
    XmlDoc, XmlDtd, XmlEntity, XmlNode, XmlNs, xmlHashScan, xmlIsID, xmlStringTextNoenc,
};

/// A host `xmlChar *` as a Rust string; `None` for the NULL pointer libxml2
/// writes for a nameless or content-less node.
///
/// SAFETY: `p` points at a NUL-terminated string the host's document owns for the
/// whole run (the dict-owned names stay valid because the host keeps the
/// doc alive across the run).
unsafe fn cstr(p: *const XmlChar) -> Option<String> {
    if p.is_null() {
        return None;
    }
    // SAFETY: see the function's own contract above.
    unsafe {
        Some(
            CStr::from_ptr(p as *const c_char)
                .to_string_lossy()
                .into_owned(),
        )
    }
}

/// [`cstr`] without a copy, for as long as the host's document stays as it is.
///
/// SAFETY: as [`cstr`]; the caller lets go of the text before the host can change the document.
unsafe fn text<'a>(p: *const XmlChar) -> Option<Cow<'a, str>> {
    // SAFETY: the contract above.
    (!p.is_null()).then(|| unsafe { CStr::from_ptr(p as *const c_char) }.to_string_lossy())
}

/// The SECOND side table: the host pointers that are NOT an
/// `xmlNodePtr`. libxslt hands an attribute over as an `xmlAttrPtr` and a
/// namespace declaration as an `xmlNsPtr`, and `_xmlAttr` diverges from
/// `_xmlNode` at offset 80 (`atype` vs `content`, tree.h:436-449 vs :491-510) —
/// reading an attribute through the node layout would read `atype` as the start
/// of `content` — while `_xmlNs` (tree.h:391-398) is a different struct again.
/// So the `*mut XmlNode` table cannot carry them; an XPath result CAN hold an
/// attribute node (`//@foo`), so an ext function or host callback can ask for
/// one. Each direction is keyed the way [`CopiedDoc`]'s node table is: the
/// forward table by arena [`NodeId`], the reverse by the host pointer as a
/// `usize` (the address is the identity, exactly as `back` does it).
#[derive(Default)]
pub(crate) struct AttrNsTables {
    /// arena attribute node → the host `xmlAttrPtr` it was copied from.
    pub(crate) attr_hosts: HashMap<NodeId, *mut XmlAttr>,
    /// host `xmlAttrPtr` → the arena attribute node it became.
    pub(crate) attr_back: HashMap<usize, NodeId>,
    /// arena namespace-declaration node → the host `xmlNsPtr` it was copied from.
    pub(crate) ns_hosts: HashMap<NodeId, *mut XmlNs>,
    /// host `xmlNsPtr` → the arena namespace-declaration node it became.
    pub(crate) ns_back: HashMap<usize, NodeId>,
}

/// The result of a copy-IN: the arena document plus the NodeId ↔ host-node table.
///
/// `hosts[i]` is the host node that became arena node `i`; the arena root (index
/// 0) stands for the host's `xmlDoc` itself, whose first fields are `_xmlNode`'s
/// (tree.h:553 — `_xmlDoc` is the node layout plus the document extras).
///
/// `side` is the SECOND side table: attributes and namespace
/// declarations are handed over as `xmlAttrPtr` / `xmlNsPtr`, not `xmlNodePtr`,
/// so they ride their own tables (see [`AttrNsTables`]).
///
/// The walk only fills lists; the two tables for lookups are built from them when they are needed.
pub struct CopiedDoc {
    doc: Document,
    pairs: Pairs,
    back: OnceCell<HashMap<usize, NodeId>>,
    side: OnceCell<AttrNsTables>,
}

/// Which node of the host became which of ours.
#[derive(Default)]
pub(crate) struct Pairs {
    /// By the number of our node. NULL for one that is an attribute or a declaration.
    pub(crate) nodes: Vec<*mut XmlNode>,
    pub(crate) attributes: Vec<(NodeId, *mut XmlAttr)>,
    pub(crate) namespaces: Vec<(NodeId, *mut XmlNs)>,
}

impl Pairs {
    /// The table from the host's nodes to ours, without attributes and declarations. `doc` is the number of our document.
    fn back(&self, doc: u32) -> HashMap<usize, NodeId> {
        let nodes = (0..).zip(&self.nodes).filter(|(_, host)| !host.is_null());
        nodes
            .map(|(node, &host)| (host as usize, NodeId::new(doc, node)))
            .collect()
    }

    fn side(&self) -> AttrNsTables {
        AttrNsTables {
            attr_hosts: self.attributes.iter().copied().collect(),
            attr_back: (self.attributes.iter())
                .map(|&(id, host)| (host as usize, id))
                .collect(),
            ns_hosts: self.namespaces.iter().copied().collect(),
            ns_back: (self.namespaces.iter())
                .map(|&(id, host)| (host as usize, id))
                .collect(),
        }
    }
}

impl CopiedDoc {
    /// The copied arena document.
    pub fn doc(&self) -> &Document {
        &self.doc
    }

    /// Hand the arena document over (the caller keeps the table).
    pub fn into_doc(self) -> Document {
        self.doc
    }

    /// Hand over the arena document AND the side table separately.
    /// The compiled [`Stylesheet`] takes ownership of the document, so the tables
    /// have to live on beside it — the stylesheet registry keeps all three.
    pub fn into_parts(self) -> (Document, Vec<*mut XmlNode>, HashMap<usize, NodeId>) {
        let doc = self.doc.root().doc;
        let back = self
            .back
            .into_inner()
            .unwrap_or_else(|| self.pairs.back(doc));
        (self.doc, self.pairs.nodes, back)
    }

    /// The document and the lists behind the tables, for a caller that may not need the tables.
    pub(crate) fn into_pairs(self) -> (Document, Pairs) {
        (self.doc, self.pairs)
    }

    /// The table from the host's nodes to ours.
    fn back(&self) -> &HashMap<usize, NodeId> {
        self.back
            .get_or_init(|| self.pairs.back(self.doc.root().doc))
    }

    /// The second side table.
    pub(crate) fn side(&self) -> &AttrNsTables {
        self.side.get_or_init(|| self.pairs.side())
    }

    /// Copy a tree that hangs in no document too, beside the document: its top has the document as its parent, as for
    /// XPath in C (xpath.c:7706-7707), but the document doesn't have it as a child. False when `node` is in a document.
    ///
    /// # Safety
    ///
    /// `node` is a live node, no namespace declaration.
    pub(crate) unsafe fn add_apart(&mut self, node: *mut XmlNode) -> bool {
        // SAFETY: the contract above.
        unsafe {
            if stands_in_document(node) {
                return false;
            }
            let top = topmost(node);
            let host = (*top).doc;
            let (root, xml_ns) = (self.doc.root(), self.doc.xml_namespace());
            // They would miss the new nodes.
            (self.back, self.side) = (OnceCell::new(), OnceCell::new());
            let mut walker = Walker {
                doc: &mut self.doc,
                pairs: &mut self.pairs,
                nsmap: HashMap::default(),
                xml_ns,
                old_ns: if host.is_null() {
                    core::ptr::null_mut()
                } else {
                    (*host).oldNs
                },
                host,
                tables: true,
            };
            walker.walk(top, root);
            if let Some(copy) = self.arena_node(top) {
                self.doc.unlink(copy);
                self.doc.get_mut(copy).parent = Some(root);
            }
        }
        true
    }

    /// The host node an arena node was copied FROM (the forward road).
    /// `None` for an index the table does not cover — the arena never grows past
    /// it during a copy, so this only guards a caller handing in a foreign id.
    pub fn host_node(&self, id: NodeId) -> Option<*mut XmlNode> {
        self.pairs.nodes.get(id.node as usize).copied()
    }

    /// The arena node a HOST node became (the reverse road — a host-built
    /// node-set entry). Attributes and namespace declarations are NOT in the
    /// table: libxslt hands those over as `xmlAttrPtr` / `xmlNsPtr`, not
    /// `xmlNodePtr`, and `_xmlAttr` diverges from `_xmlNode` at offset 80
    /// (`atype` vs `content`), so one pointer type cannot carry both — they ride
    /// the SECOND table ([`arena_attr_node`] / [`arena_ns_node`]).
    pub fn arena_node(&self, host: *mut XmlNode) -> Option<NodeId> {
        self.back().get(&(host as usize)).copied()
    }

    /// The host `xmlAttrPtr` an arena attribute node was copied FROM (the forward road — an
    /// `//@foo` result node handed to host code). `None` for a
    /// node the attribute table does not cover (an element, text, …).
    pub fn host_attr(&self, id: NodeId) -> Option<*mut XmlAttr> {
        self.side().attr_hosts.get(&id).copied()
    }

    /// The arena attribute node a HOST `xmlAttrPtr` became (the reverse
    /// road — a host-built attribute in a node-set).
    pub fn arena_attr_node(&self, host: *mut XmlAttr) -> Option<NodeId> {
        self.side().attr_back.get(&(host as usize)).copied()
    }

    /// The host `xmlNsPtr` an arena namespace-declaration node was copied FROM
    /// (the forward road). `None` for a node the ns table does not cover.
    pub fn host_ns(&self, id: NodeId) -> Option<*mut XmlNs> {
        self.side().ns_hosts.get(&id).copied()
    }

    /// The arena namespace-declaration node a HOST `xmlNsPtr` became (the reverse road).
    pub fn arena_ns_node(&self, host: *mut XmlNs) -> Option<NodeId> {
        self.side().ns_back.get(&(host as usize)).copied()
    }
}

/// Copy the HOST's document into a fresh arena document.
///
/// `None` when `host` is NULL. The host's doc keeps its URL, encoding, version,
/// standalone and intSubset — only its TREE is mirrored here, and the arena's
/// `url` is read from `doc->URL` because the document cache and `node_base` read
/// it.
///
/// # Safety
///
/// The caller owns `host` and keeps it alive for the whole run; this only READS
/// it, and every pointer it stores stays valid as long as the doc does.
pub unsafe fn copy_in(host: *mut XmlDoc) -> Option<CopiedDoc> {
    // SAFETY: the contract above.
    unsafe { copy(host, true) }
}

/// [`copy_in`] for a caller that needs only the content, not the way between the nodes of both trees.
///
/// # Safety
///
/// As [`copy_in`].
pub(crate) unsafe fn copy_content(host: *mut XmlDoc) -> Option<Document> {
    // SAFETY: the contract above.
    unsafe { copy(host, false) }.map(CopiedDoc::into_doc)
}

/// Copy the document, with the tables between the nodes of both trees or without them.
///
/// SAFETY: as [`copy_in`].
unsafe fn copy(host: *mut XmlDoc, tables: bool) -> Option<CopiedDoc> {
    if host.is_null() {
        return None;
    }
    // SAFETY: `host` is a live document the caller owns (see the contract above).
    unsafe {
        let mut doc = Document::new();
        let mut pairs = Pairs::default();
        let root = doc.root();
        let xml_ns = doc.xml_namespace();
        // doc->URL is the identity the document cache keys on (documents.c:364-370).
        doc.url = cstr((*host).URL);
        doc.is_html = (*host).type_ == XML_HTML_DOCUMENT_NODE;
        // The DOCTYPE metadata and entity declarations. The host parsed
        // the DOCTYPE (XSLT_PARSE_OPTIONS carries DTDLOAD), so `unparsed-entity-uri`
        // and the ID table have something to read; xmlGetDocEntity (entities.c:541)
        // searches intSubset first, then extSubset only when standalone != 1.
        copy_dtd_meta(&mut doc, host);
        // internal subset FIRST (it wins the first-wins merge), then the external
        // subset — but only when standalone != 1, exactly the two tables
        // xmlGetDocEntity searches (entities.c:546-560).
        scan_entity_table(&mut doc, (*host).intSubset, false);
        if (*host).standalone != 1 {
            scan_entity_table(&mut doc, (*host).extSubset, true);
        }
        // The ATTLIST default values (xmlHasProp's DTD branch,
        // tree.c:6298-6310): intSubset FIRST (it wins the merged first-wins
        // table), then extSubset — and NO standalone gate here (xmlHasProp has
        // none, unlike xmlGetDocEntity). The XInclude property lookup
        // (xinclude.rs:650) reads them through Document::dtd_attr_default.
        scan_attr_table(&mut doc, (*host).intSubset);
        scan_attr_table(&mut doc, (*host).extSubset);
        let old_ns = (*host).oldNs;
        register(&mut pairs.nodes, root, host as *mut XmlNode);

        let mut w = Walker {
            doc: &mut doc,
            pairs: &mut pairs,
            nsmap: HashMap::default(),
            xml_ns,
            old_ns,
            host,
            tables,
        };
        let mut cur = (*host).children;
        while !cur.is_null() {
            let next = (*cur).next;
            w.walk(cur, root);
            cur = next;
        }
        Some(CopiedDoc {
            doc,
            pairs,
            back: OnceCell::new(),
            side: OnceCell::new(),
        })
    }
}

/// The topmost node above `node`, or itself.
///
/// # Safety
///
/// `node` is a live node, no namespace declaration.
unsafe fn topmost(node: *mut XmlNode) -> *mut XmlNode {
    let mut top = node;
    // SAFETY: the contract above; every other kind of node has its parent at the same place.
    unsafe {
        while !(*top).parent.is_null() {
            top = (*top).parent;
        }
    }
    top
}

/// Whether a node is part of the tree of a document, and not only made for it.
///
/// # Safety
///
/// As [`topmost`].
pub unsafe fn stands_in_document(node: *mut XmlNode) -> bool {
    // SAFETY: the contract above.
    let kind = unsafe { (*topmost(node)).type_ };
    matches!(kind, XML_DOCUMENT_NODE | XML_HTML_DOCUMENT_NODE)
}

/// Copy the tree a node stands in: its document, or what hangs together with it when it is in none.
///
/// # Safety
///
/// `node` is a live node with a parent and a document or none, no namespace declaration; as for [`copy_in`].
pub unsafe fn copy_in_around(node: *mut XmlNode) -> Option<CopiedDoc> {
    // SAFETY: the contract above. Every other kind of node has the fields up to `doc` at the same places.
    unsafe {
        let top = topmost(node);
        if stands_in_document(top) {
            return copy_in(top.cast::<XmlDoc>());
        }
        let host = (*top).doc;
        let mut doc = Document::new();
        let (root, xml_ns) = (doc.root(), doc.xml_namespace());
        let mut pairs = Pairs {
            nodes: vec![core::ptr::null_mut()],
            ..Pairs::default()
        };
        let mut walker = Walker {
            doc: &mut doc,
            pairs: &mut pairs,
            nsmap: HashMap::default(),
            xml_ns,
            old_ns: if host.is_null() {
                core::ptr::null_mut()
            } else {
                (*host).oldNs
            },
            host,
            tables: true,
        };
        walker.walk(top, root);
        Some(CopiedDoc {
            doc,
            pairs,
            back: OnceCell::new(),
            side: OnceCell::new(),
        })
    }
}

/// The walk's state: the arena being filled plus the lists of what became what.
struct Walker<'a> {
    doc: &'a mut Document,
    pairs: &'a mut Pairs,
    /// host namespace pointer → the arena namespace node it became.
    nsmap: HashMap<*mut XmlNs, NodeId>,
    /// the hidden predefined `xml` namespace node.
    xml_ns: NodeId,
    /// `doc->oldNs` — the host's home of the `xml` prefix.
    old_ns: *mut XmlNs,
    /// the host document itself: `xmlIsID` needs it to consult the DTD
    /// when deciding whether an attribute is an ID.
    host: *mut XmlDoc,
    /// Whether to fill the lists.
    tables: bool,
}

impl Walker<'_> {
    /// Copy `first` and all below it, in document order. A list of what is left instead of
    /// recursion: a deep tree must not use up the stack of the host's thread.
    ///
    /// SAFETY: `first` is a node of the host's document, alive for the whole run.
    unsafe fn walk(&mut self, first: *mut XmlNode, parent: NodeId) {
        let mut left = Vec::new();
        let mut at = Some((first, parent));
        while let Some((cur, parent)) = at {
            // SAFETY: `cur` is `first` or a node below it.
            unsafe {
                if cur != first && !(*cur).next.is_null() {
                    left.push(((*cur).next, parent));
                }
                let element = self.copy_node(cur, parent);
                at = element
                    .map(|id| ((*cur).children, id))
                    .filter(|(child, _)| !child.is_null())
                    .or_else(|| left.pop());
            }
        }
    }

    /// Copy one node. The answer is an element, whose children come next.
    ///
    /// SAFETY: as [`Self::walk`].
    unsafe fn copy_node(&mut self, cur: *mut XmlNode, parent: NodeId) -> Option<NodeId> {
        // SAFETY: `cur` and everything reachable from it belong to the doc the
        // caller owns; we only read.
        unsafe {
            let kind = match (*cur).type_ {
                XML_ELEMENT_NODE => NodeKind::Element,
                XML_TEXT_NODE | XML_CDATA_SECTION_NODE => NodeKind::Text,
                XML_COMMENT_NODE => NodeKind::Comment,
                XML_PI_NODE => NodeKind::Pi,
                XML_ENTITY_REF_NODE => NodeKind::EntityRef,
                // A DTD, a document type or a fragment is not part of the arena's
                // node model; `doc->children` carries the internal subset when a
                // DOCTYPE was parsed (xmlCreateIntSubset links it into
                // doc->children), so the DTD is skipped here.
                _ => return None,
            };
            let name = text((*cur).name).unwrap_or_default();
            let id = match kind {
                NodeKind::Element => self.doc.new_element(parent, &name),
                NodeKind::Text => {
                    let id = self.doc.push_raw(
                        parent,
                        NodeKind::Text,
                        "",
                        text((*cur).content).as_deref(),
                    );
                    if (*cur).type_ == XML_CDATA_SECTION_NODE {
                        self.doc.get_mut(id).cdata = true;
                    } else if (*cur).name == xmlStringTextNoenc.as_ptr() {
                        // The disable-output-escaping marker: libxslt points the
                        // name at libxml2's static `xmlStringTextNoenc`
                        // (transform.c:941/1083) and the serializer decides
                        // whether to escape by POINTER EQUALITY (xmlsave.c:930 —
                        // `cur->name != xmlStringTextNoenc`). The result
                        // pull-back at save time needs it: without
                        // the flag the re-serialization would ESCAPE the raw
                        // text the host's `xsl:disable-output-escaping="yes"`
                        // produced. copy-OUT assigns the same address back, so
                        // the round-trip reproduces it.
                        self.doc.get_mut(id).noenc = true;
                    }
                    id
                }
                NodeKind::Comment => self
                    .doc
                    .push_comment_opt(parent, text((*cur).content).as_deref()),
                NodeKind::Pi => self
                    .doc
                    .push_pi(parent, &name, text((*cur).content).as_deref()),
                NodeKind::EntityRef => self.doc.push_entity_ref(parent, &name),
                // the kinds above are the only ones the first match produces
                NodeKind::Root | NodeKind::Attribute | NodeKind::Namespace => return None,
            };
            self.doc.get_mut(id).line = (*cur).line as u32;
            if self.tables {
                register(&mut self.pairs.nodes, id, cur);
            }

            if kind == NodeKind::Element {
                // declarations FIRST: the element's own binding resolves through
                // them (an inherited declaration is the SAME host pointer, so the
                // map already holds it from the ancestor).
                self.copy_ns_decls(cur, id);
                let ns = self.bind_ns((*cur).ns);
                self.doc.set_namespace(id, ns);
                self.copy_attributes(cur, id);
            }
            (kind == NodeKind::Element).then_some(id)
        }
    }

    /// The element's `nsDef` list, in order (SAX2.c:2318-2330 appends).
    ///
    /// SAFETY: `cur` is a live host element; its `nsDef` chain is owned by the doc.
    unsafe fn copy_ns_decls(&mut self, cur: *mut XmlNode, elem: NodeId) {
        // SAFETY: `cur` is a live host element (see the contract above).
        unsafe {
            let mut ns = (*cur).nsDef;
            while !ns.is_null() {
                let next = (*ns).next;
                let prefix = text((*ns).prefix).unwrap_or_default();
                let decl = match text((*ns).href) {
                    // `xmlns:xml` never becomes a declaration of its own — 2.11.9's
                    // xmlNewNs refuses it outright (tree.c:739-742) and our parser
                    // drops it too — so it maps to the hidden predefined node.
                    Some(_) if prefix == "xml" => self.xml_ns,
                    Some(href) => self.doc.add_namespace(elem, &prefix, &href),
                    None => self.doc.add_unbound_namespace(elem, &prefix),
                };
                // No name can be bound to the placeholder.
                if !(*ns).href.is_null() {
                    self.nsmap.insert(ns, decl);
                }
                // The declaration's host pointer rides the SECOND
                // side table: it is an `xmlNsPtr`, a different struct from
                // `_xmlNode`, so the node table cannot carry it.
                if self.tables {
                    self.pairs.namespaces.push((decl, ns));
                }
                ns = next;
            }
        }
    }

    /// The element's `properties` list, in order — libxml2 links every attribute
    /// at the END of the list to preserve document order (SAX2.c's
    /// "link at the end to preserve order"). An attribute's VALUE is its text
    /// child (`attr->children->content`); a valueless attribute has no child.
    ///
    /// SAFETY: `cur` is a live host element; its `properties` chain is owned by
    /// the doc.
    unsafe fn copy_attributes(&mut self, cur: *mut XmlNode, elem: NodeId) {
        // SAFETY: `cur` is a live host element (see the contract above).
        unsafe {
            let mut attr = (*cur).properties;
            while !attr.is_null() {
                let next = (*attr).next;
                let name = text((*attr).name).unwrap_or_default();
                let value = if (*attr).children.is_null() {
                    None
                } else {
                    text((*(*attr).children).content)
                };
                let ns = self.bind_ns((*attr).ns);
                // Two attributes of the same namespace and name can stand here: under two
                // prefixes the parser only complains (parser.c:9615-9619).
                let id = self.doc.set_attribute_opt(elem, &name, value.as_deref());
                self.doc.set_namespace(id, ns);
                // The attribute's host pointer rides the SECOND side
                // table: it is an `xmlAttrPtr`, not an `xmlNodePtr` (`_xmlAttr`
                // diverges from `_xmlNode` at offset 80, `atype` vs `content`).
                if self.tables {
                    self.pairs.attributes.push((id, attr));
                }
                // libxml2 never stamps an attribute's own line: xmlGetLineNoInternal
                // (tree.c:4749, the non-element/text/comment/PI arm) falls through
                // to `parent`, so the attribute answers its ELEMENT's line — the
                // same the parser stamps.
                self.doc.get_mut(id).line = self.doc.get(elem).line;
                // The ID table. The parser registers an ID under the
                // gate (SAX2.c:2157-2163): the value must be a SINGLE text node (no
                // entity references), then the predicate xmlIsID (valid.c:2770 —
                // `xml:id` or a DTD-declared `atype == ID`) decides. Re-running the
                // same two tests reproduces the IDs libxml2 put in doc->ids, so
                // `id()`/`generate-id()` find them. add_id is first-wins and rejects
                // an empty value, matching xmlAddID (valid.c:2676, 2722).
                let single_text = !(*attr).children.is_null()
                    && (*(*attr).children).type_ == XML_TEXT_NODE
                    && (*(*attr).children).next.is_null();
                if single_text
                    && xmlIsID(self.host, cur, attr) != 0
                    && let Some(v) = value.as_deref()
                {
                    self.doc.add_id(v, id);
                }
                attr = next;
            }
        }
    }

    /// Resolve a host namespace binding to its arena node.
    ///
    /// SAFETY: `ns` is a live host `_xmlNs` of the document being copied.
    unsafe fn bind_ns(&self, ns: *mut XmlNs) -> Option<NodeId> {
        if ns.is_null() {
            return None;
        }
        if ns == self.old_ns {
            return Some(self.xml_ns);
        }
        // Every declaration a parse produces sits in some element's `nsDef`
        // (SAX2.c:2318-2330), so a binding always finds its node here. A binding
        // to an ns that is in NO nsDef cannot come from a parse; binding `None`
        // keeps the arena free of a declaration libxml2 would never serialize.
        self.nsmap.get(&ns).copied()
    }
}

/// Record which host node an arena node was made from.
fn register(hosts: &mut Vec<*mut XmlNode>, id: NodeId, host: *mut XmlNode) {
    let idx = id.node as usize;
    if hosts.len() <= idx {
        hosts.resize(idx + 1, core::ptr::null_mut());
    }
    hosts[idx] = host;
}

/// Copy the DOCTYPE metadata: `standalone`, and the internal/external
/// subset presence with their RAW `(ExternalID, SystemID)` literals. The internal
/// subset exists for every DOCTYPE — `xmlCreateIntSubset` links it into
/// `doc->children` even without a `[...]` body (tree.c:949); the external subset
/// exists only when the DOCTYPE carried an identifier the loader could fetch
/// (SAX2.c:404). These ride the arena so the XInclude subset gate and the
/// `standalone`-gated entity lookup see the same DOCTYPE the host parsed.
///
/// SAFETY: `host` is a live document owned by the caller; this only reads it.
unsafe fn copy_dtd_meta(doc: &mut Document, host: *mut XmlDoc) {
    // SAFETY: see the function's contract above.
    unsafe {
        doc.set_standalone((*host).standalone == 1);
        let int_subset = (*host).intSubset;
        if !int_subset.is_null() {
            doc.set_int_subset(cstr((*int_subset).ExternalID), cstr((*int_subset).SystemID));
        }
        let ext_subset = (*host).extSubset;
        if !ext_subset.is_null() {
            doc.set_ext_subset(cstr((*ext_subset).ExternalID), cstr((*ext_subset).SystemID));
        }
    }
}

/// The `xmlHashScan` payload: the arena doc plus whether the table
/// being scanned is the EXTERNAL subset. `external` marks a declaration that came
/// from extSubset, which `merge_entity` records in `ext_entity_names` so
/// `Document::entity_uri` can gate it on standalone (entities.c:552).
#[repr(C)]
struct EntityCtx {
    doc: *mut Document,
    external: core::ffi::c_int,
}

/// Scan one DTD entity table into the arena doc. `external` marks the
/// table as the EXTERNAL subset. A NULL DTD or NULL entity table is a no-op
/// (hash.c:932-935). The merge is `Document::declare_entity` — the SAME
/// `merge_entity` the CLI parse road runs — so the two roads cannot drift.
///
/// SAFETY: `dtd` is the host's intSubset or extSubset, alive for the whole run;
/// its `entities` hash is owned by the host.
unsafe fn scan_entity_table(doc: &mut Document, dtd: *mut XmlDtd, external: bool) {
    // SAFETY: `dtd` is the host's intSubset or extSubset, alive for the whole run;
    // its `entities` hash is owned by the host.
    let table = unsafe {
        if dtd.is_null() {
            return;
        }
        (*dtd).entities
    };
    if table.is_null() {
        return;
    }
    let mut ctx = EntityCtx {
        doc: doc as *mut Document,
        external: i32::from(external),
    };
    // SAFETY: xmlHashScan calls collect_entity for each entry; `ctx` and `doc`
    // outlive the synchronous scan, and no other borrow of `doc` is live here.
    unsafe {
        xmlHashScan(
            table,
            Some(collect_entity),
            core::ptr::addr_of_mut!(ctx).cast::<core::ffi::c_void>(),
        );
    }
}

/// The `xmlHashScan` callback: one entity declaration. The scanner's
/// first arg is the stored VALUE (the `xmlEntity *`), the third the KEY (the
/// name) — hash.c:899 — so the name is read off the entity itself.
///
/// SAFETY: `payload` and `data` come from the synchronous `scan_entity_table`.
unsafe extern "C" fn collect_entity(
    payload: *mut core::ffi::c_void,
    data: *mut core::ffi::c_void,
    _name: *const XmlChar,
) {
    // SAFETY: see the function's contract above.
    unsafe {
        let ctx = data as *mut EntityCtx;
        let ent = payload as *mut XmlEntity;
        let name = match cstr((*ent).name) {
            Some(n) => n,
            None => return,
        };
        let decl = match build_entity_decl(ent) {
            Some(d) => d,
            None => return,
        };
        let doc: &mut Document = &mut *(*ctx).doc;
        doc.declare_entity(name, decl, (*ctx).external != 0);
    }
}

/// Scan one DTD attribute-declaration table into the arena doc.
/// `xmlHasProp`'s DTD branch (tree.c:6298-6310) consults intSubset FIRST and
/// extSubset only when the internal table has no declaration, and hands back the
/// declaration only when `defaultValue != NULL` — the copy reproduces that with
/// the merged first-wins table ([`Document::declare_attr_default`]): internal
/// declarations are recorded first, and a NO-value declaration (#IMPLIED/
/// #REQUIRED) still blocks a later one, because the C stops the search at the
/// first declaration FOUND. NO standalone gate here (unlike the entity road —
/// xmlHasProp has none). A NULL DTD or NULL table is a no-op (hash.c:932-935).
/// The hash is the (name, prefix, elem) TRIPLE key `xmlHashAdd3` built
/// (valid.c:1682); the scan walks every entry regardless, and every field is
/// read off the declaration itself — the scanner's third arg (the key) is
/// ignored, exactly like the entity road.
///
/// SAFETY: `dtd` is the host's intSubset or extSubset, alive for the whole run;
/// its `attributes` hash is owned by the host.
unsafe fn scan_attr_table(doc: &mut Document, dtd: *mut XmlDtd) {
    // SAFETY: `dtd` is the host's intSubset or extSubset, alive for the whole
    // run; its `attributes` hash is owned by the host.
    let table = unsafe {
        if dtd.is_null() {
            return;
        }
        (*dtd).attributes
    };
    if table.is_null() {
        return;
    }
    let doc_ptr: *mut Document = doc;
    // SAFETY: xmlHashScan calls collect_attr_decl for each entry; `doc_ptr`
    // outlives the synchronous scan, and no other borrow of `doc` is live here.
    unsafe {
        xmlHashScan(
            table,
            Some(collect_attr_decl),
            doc_ptr.cast::<core::ffi::c_void>(),
        );
    }
}

/// The `xmlHashScan` callback: one DTD attribute declaration. The
/// scanner's first arg is the stored VALUE (the `xmlAttribute *` DECL), the
/// third the KEY — hash.c:899 — so every field is read off the declaration
/// itself: `elem` (the ATTLIST's element, RAW), `name` (the LOCAL name, split by
/// xmlSplitQName4 at declaration time, SAX2.c:634), `prefix` (NULL when
/// unprefixed, valid.c:1657-1664) and `defaultValue` (NULL for #IMPLIED/
/// #REQUIRED — the field xmlHasProp gates on, tree.c:6305).
///
/// SAFETY: `payload` and `data` come from the synchronous `scan_attr_table`.
unsafe extern "C" fn collect_attr_decl(
    payload: *mut core::ffi::c_void,
    data: *mut core::ffi::c_void,
    _name: *const XmlChar,
) {
    // SAFETY: see the function's contract above.
    unsafe {
        let decl = payload as *mut XmlAttrDecl;
        let elem = match cstr((*decl).elem) {
            Some(e) => e,
            None => return,
        };
        let name = match cstr((*decl).name) {
            Some(n) => n,
            None => return,
        };
        let doc: &mut Document = &mut *(data as *mut Document);
        doc.declare_attr_default(elem, name, cstr((*decl).prefix), cstr((*decl).defaultValue));
    }
}

/// Rebuild one host entity declaration as an `EntityDecl`. `uri` is the
/// RESOLVED system id the parser computed (the field `unparsed-entity-uri` reads,
/// functions.c:604); `system`/`public` are the RAW literals. `None` for a
/// predefined (type 6) or unknown entity — those are never in the DTD hash.
fn build_entity_decl(ent: *mut XmlEntity) -> Option<EntityDecl> {
    // SAFETY: `ent` is a live host entity owned by the document being copied.
    unsafe {
        match (*ent).etype {
            XML_INTERNAL_GENERAL_ENTITY => Some(EntityDecl::InternalGeneral(
                cstr((*ent).content).unwrap_or_default(),
            )),
            XML_INTERNAL_PARAMETER_ENTITY => Some(EntityDecl::InternalParameter(
                cstr((*ent).content).unwrap_or_default(),
            )),
            XML_EXTERNAL_GENERAL_PARSED_ENTITY => Some(EntityDecl::ExternalGeneralParsed {
                uri: cstr((*ent).URI),
                system: cstr((*ent).SystemID),
                public: cstr((*ent).ExternalID),
            }),
            XML_EXTERNAL_GENERAL_UNPARSED_ENTITY => Some(EntityDecl::ExternalGeneralUnparsed {
                uri: cstr((*ent).URI),
                system: cstr((*ent).SystemID),
                public: cstr((*ent).ExternalID),
                notation: cstr((*ent).content).unwrap_or_default(),
            }),
            XML_EXTERNAL_PARAMETER_ENTITY => Some(EntityDecl::ExternalParameter {
                uri: cstr((*ent).URI),
                public: cstr((*ent).ExternalID),
            }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ffi::CStr;
    // The host documents the tests build come from libxml2's own constructors —
    // its parser is banned for us, so the tree is assembled by
    // hand.
    use crate::libxml2::{
        XML_ATTRIBUTE_CDATA, XML_ATTRIBUTE_IMPLIED, XML_ATTRIBUTE_NONE,
        XML_EXTERNAL_GENERAL_UNPARSED_ENTITY, XML_NAMESPACE_DECL, xmlAddAttributeDecl, xmlAddChild,
        xmlAddDocEntity, xmlCreateIntSubset, xmlDocSetRootElement, xmlFreeDoc, xmlMalloc,
        xmlNewChild, xmlNewDoc, xmlNewDocComment, xmlNewDocNode, xmlNewDocPI, xmlNewDtd, xmlNewNs,
        xmlNewNsProp, xmlNewProp, xmlStrdup,
    };

    /// A CStr literal as an `xmlChar *` (the pointee signedness differs, the
    /// pointer does not).
    fn cz(s: &CStr) -> *const XmlChar {
        s.as_ptr() as *const XmlChar
    }

    /// Build a host document with `build`, copy it, then free the host doc.
    ///
    /// The arena outlives the host doc, so the side table's pointers dangle —
    /// these tests compare names and structure only; `copy_in_records_the_side_
    /// table_both_ways` keeps the doc alive where the pointers matter.
    fn copy_built(build: impl FnOnce(*mut XmlDoc)) -> Document {
        // SAFETY: we own the doc for the whole closure and free it after the copy.
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            assert!(!doc.is_null());
            build(doc);
            let copied = copy_in(doc).expect("a non-null host doc copies");
            xmlFreeDoc(doc);
            copied.into_doc()
        }
    }

    /// `(prefix, href)` of every namespace declaration on `id`, in order.
    fn decls(doc: &Document, id: NodeId) -> Vec<(String, String)> {
        doc.namespace_declarations(id)
            .iter()
            .map(|&d| {
                (
                    doc.get(d).name.clone(),
                    doc.get(d).value.clone().unwrap_or_default(),
                )
            })
            .collect()
    }

    /// `(name, value, href)` of every attribute on `id`, in order.
    fn attrs(doc: &Document, id: NodeId) -> Vec<(String, Option<String>, Option<String>)> {
        doc.attributes(id)
            .iter()
            .map(|&a| {
                let n = doc.get(a);
                (
                    n.name.clone(),
                    n.value.clone(),
                    n.ns.map(|s| doc.get(s).value.clone().unwrap_or_default()),
                )
            })
            .collect()
    }

    #[test]
    fn copy_in_rejects_a_null_doc() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: a null doc is exactly what the contract allows to be rejected.
        assert!(unsafe { copy_in(core::ptr::null_mut()) }.is_none());
    }

    #[test]
    fn copy_in_mirrors_names_attributes_namespaces_and_order() {
        let _alone = crate::apply::tests::lock();
        let doc = copy_built(|host| {
            // SAFETY: the host doc is ours for the whole closure.
            unsafe {
                let root =
                    xmlNewDocNode(host, core::ptr::null_mut(), cz(c"root"), core::ptr::null());
                assert!(!root.is_null());
                xmlDocSetRootElement(host, root);
                assert!((*host).children == root);
                let d = xmlNewNs(root, cz(c"urn:d"), core::ptr::null());
                let p = xmlNewNs(root, cz(c"urn:x"), cz(c"p"));
                assert!(!d.is_null() && !p.is_null());
                xmlNewProp(root, cz(c"a"), cz(c"1"));
                xmlNewNsProp(root, p, cz(c"b"), cz(c"2"));
                xmlAddChild(root, xmlNewDocComment(host, cz(c"c")));
                xmlAddChild(root, xmlNewDocPI(host, cz(c"pi"), cz(c"data")));
                let child = xmlNewChild(root, d, cz(c"child"), cz(c"text"));
                assert!(!child.is_null());
                xmlNewChild(root, core::ptr::null_mut(), cz(c"kid"), core::ptr::null());
            }
        });
        // the arena ROOT stands for the host's xmlDoc; the document element is
        // its first child (libxml2 hangs the root element off doc->children)
        let root = doc.children(doc.root())[0];
        assert_eq!(doc.get(root).kind, NodeKind::Element);
        assert_eq!(doc.get(root).name, "root");
        // no binding was ever set on the root element itself
        assert_eq!(doc.get(root).ns, None);
        assert_eq!(
            decls(&doc, root),
            vec![
                ("".to_string(), "urn:d".to_string()),
                ("p".to_string(), "urn:x".to_string())
            ]
        );
        // an attribute's value is its text child; a namespaced one keeps the binding
        assert_eq!(
            attrs(&doc, root),
            vec![
                ("a".to_string(), Some("1".to_string()), None),
                (
                    "b".to_string(),
                    Some("2".to_string()),
                    Some("urn:x".to_string())
                ),
            ]
        );
        // document order: comment, PI, child, kid
        let kids = doc.children(root);
        assert_eq!(kids.len(), 4);
        let kinds: Vec<NodeKind> = kids.iter().map(|&c| doc.get(c).kind).collect();
        assert_eq!(
            kinds,
            vec![
                NodeKind::Comment,
                NodeKind::Pi,
                NodeKind::Element,
                NodeKind::Element
            ]
        );
        assert_eq!(doc.get(kids[0]).value.as_deref(), Some("c"));
        assert_eq!(doc.get(kids[1]).name, "pi");
        assert_eq!(doc.get(kids[1]).value.as_deref(), Some("data"));
        // the default-namespace binding rides along and reads through the decl
        let child = kids[2];
        assert_eq!(doc.get(child).name, "child");
        assert_eq!(doc.get(child).ns, Some(doc.namespace_declarations(root)[0]));
        assert_eq!(doc.namespace_uri(child), Some("urn:d"));
        let text = doc.children(child)[0];
        assert_eq!(doc.get(text).kind, NodeKind::Text);
        assert_eq!(doc.get(text).value.as_deref(), Some("text"));
        assert_eq!(doc.string_value(child), "text");
        // an element with no binding at all stays unbound
        assert_eq!(doc.get(kids[3]).name, "kid");
        assert_eq!(doc.get(kids[3]).ns, None);
    }

    #[test]
    fn copy_in_keeps_the_placeholder_of_a_prefix_without_a_namespace() {
        let _alone = crate::apply::tests::lock();
        let doc = copy_built(|host| {
            // SAFETY: the host doc is ours for the whole closure.
            unsafe {
                let root = xmlNewDocNode(
                    host,
                    core::ptr::null_mut(),
                    cz(c"p:root"),
                    core::ptr::null(),
                );
                assert!(!root.is_null());
                xmlDocSetRootElement(host, root);
                // libxml2's stand-in for an UNRESOLVED prefix (SAX2.c:2386):
                // href stays NULL and xmlSetNs refuses to bind it (SAX2.c:1754).
                let fake = xmlNewNs(root, core::ptr::null(), cz(c"p"));
                assert!(!fake.is_null());
                assert!((*fake).href.is_null());
            }
        });
        let root = doc.children(doc.root())[0];
        // the FULL qualified name, exactly as libxml2 stores it (SAX2.c:2260)
        assert_eq!(doc.get(root).name, "p:root");
        assert_eq!(doc.get(root).ns, None);
        // The placeholder has the prefix, but no namespace.
        let decl = doc.namespace_declarations(root)[0];
        assert_eq!(doc.get(decl).name, "p");
        assert_eq!(doc.get(decl).value, None);
        assert_eq!(doc.namespace_decl(root, "p"), None);
    }

    #[test]
    fn copy_in_maps_the_old_ns_to_the_hidden_node() {
        let _alone = crate::apply::tests::lock();
        let doc = copy_built(|host| {
            // SAFETY: the host doc is ours for the whole closure.
            unsafe {
                let root =
                    xmlNewDocNode(host, core::ptr::null_mut(), cz(c"root"), core::ptr::null());
                assert!(!root.is_null());
                xmlDocSetRootElement(host, root);
                // doc->oldNs is where libxml2 keeps the predefined `xml` prefix
                // (xmlTreeEnsureXMLDecl, tree.c:6093-6112; xmlSearchNs hands it
                // back for that prefix at :8561-8568). xmlNewNs REFUSES prefix
                // "xml" carrying the reserved URI (tree.c:739-742, "xml namespace
                // is predefined"), so build it the way libxml2 itself does:
                // memset a zeroed _xmlNs from libxml2's own allocator —
                // xmlFreeDoc will xmlFree it, so it must come from xmlMalloc.
                let size = core::mem::size_of::<XmlNs>();
                let x = xmlMalloc(size).cast::<XmlNs>();
                assert!(!x.is_null());
                // xmlFreeNsList walks `next`, so the whole struct must be zeroed
                // (memset, exactly as xmlTreeEnsureXMLDecl does).
                core::ptr::write_bytes(x.cast::<u8>(), 0, size);
                (*x).type_ = XML_NAMESPACE_DECL;
                (*x).href = xmlStrdup(cz(c"http://www.w3.org/XML/1998/namespace"));
                (*x).prefix = xmlStrdup(cz(c"xml"));
                (*host).oldNs = x;
                let kid = xmlNewChild(root, x, cz(c"lang"), core::ptr::null());
                assert!(!kid.is_null());
            }
        });
        let root = doc.children(doc.root())[0];
        // no declaration node is invented: the binding lands on the hidden one
        assert!(doc.namespace_declarations(root).is_empty());
        let kid = doc.children(root)[0];
        assert_eq!(doc.get(kid).ns, Some(doc.xml_namespace()));
        assert_eq!(
            doc.namespace_uri(kid),
            Some("http://www.w3.org/XML/1998/namespace")
        );
    }

    #[test]
    fn copy_in_detects_the_disable_output_escaping_marker() {
        let _alone = crate::apply::tests::lock();
        let doc = copy_built(|host| {
            // SAFETY: the host doc is ours for the whole closure.
            unsafe {
                let root =
                    xmlNewDocNode(host, core::ptr::null_mut(), cz(c"root"), core::ptr::null());
                assert!(!root.is_null());
                xmlDocSetRootElement(host, root);
                // xmlNewChild makes `<p>hello</p>`; its text child normally
                // carries libxml2's static `xmlStringText` name. libxslt marks a
                // disable-output-escaping text by pointing the name at
                // `xmlStringTextNoenc` instead (transform.c:941/1083) — overwrite
                // it the same way. Both are STATIC names, so xmlFreeDoc never
                // frees either one and the swap is safe. (The content is plain:
                // xmlNewElem parses `&`/`<` as references, so special characters
                // would not round-trip through a hand-built node.)
                let p = xmlNewChild(root, core::ptr::null_mut(), cz(c"p"), cz(c"hello"));
                assert!(!p.is_null());
                let text = (*p).children;
                assert!(!text.is_null());
                (*text).name = xmlStringTextNoenc.as_ptr();
            }
        });
        let root = doc.children(doc.root())[0];
        let p = doc.children(root)[0];
        let text = doc.children(p)[0];
        assert_eq!(doc.get(text).kind, NodeKind::Text);
        assert_eq!(doc.get(text).value.as_deref(), Some("hello"));
        // the marker is detected: the arena node is flagged noenc, so the save
        // round-trip re-serializes it RAW — the serializer decides
        // escaping by POINTER equality (xmlsave.c:930), and copy-OUT assigns the
        // same address back.
        assert!(doc.get(text).noenc);
    }

    #[test]
    fn copy_in_records_the_side_table_both_ways() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: we own the doc; the copy only reads it and we free it last.
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            assert!(!doc.is_null());
            let root = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"root"), core::ptr::null());
            assert!(!root.is_null());
            xmlDocSetRootElement(doc, root);
            let kid = xmlNewChild(root, core::ptr::null_mut(), cz(c"kid"), core::ptr::null());
            assert!(!kid.is_null());

            let copied = copy_in(doc).expect("copies");
            // the arena root stands for the host's xmlDoc itself (tree.h:553)
            let aroot = copied.doc().root();
            assert_eq!(copied.host_node(aroot), Some(doc.cast::<XmlNode>()));
            let elem = copied.doc().children(aroot)[0];
            let kid_id = copied.doc().children(elem)[0];
            assert_eq!(copied.host_node(elem), Some(root));
            assert_eq!(copied.host_node(kid_id), Some(kid));
            assert_eq!(copied.arena_node(kid), Some(kid_id));
            assert_eq!(copied.arena_node(doc.cast::<XmlNode>()), Some(aroot));
            assert!(copied.arena_node(core::ptr::null_mut()).is_none());
            xmlFreeDoc(doc);
        }
    }

    #[test]
    fn copy_in_records_the_attr_and_ns_side_tables() {
        let _alone = crate::apply::tests::lock();
        // Attributes (`xmlAttrPtr`) and namespace declarations
        // (`xmlNsPtr`) are NOT `xmlNodePtr` (`_xmlAttr` diverges from `_xmlNode`
        // at offset 80, `atype` vs `content`), so they ride the SECOND side
        // table. An XPath result `//@foo` can hand attribute nodes to an ext
        // function, and the table must map them both ways. The host doc stays
        // alive through the assertions (the stored pointers dangle after the
        // free), exactly like `copy_in_records_the_side_table_both_ways`.
        // SAFETY: we own the doc; the copy only reads it and we free it last.
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            assert!(!doc.is_null());
            let root = xmlNewDocNode(doc, core::ptr::null_mut(), cz(c"root"), core::ptr::null());
            assert!(!root.is_null());
            xmlDocSetRootElement(doc, root);
            // declarations FIRST (the walk copies them before the attributes)
            let d = xmlNewNs(root, cz(c"urn:d"), core::ptr::null());
            let p = xmlNewNs(root, cz(c"urn:x"), cz(c"p"));
            assert!(!d.is_null() && !p.is_null());
            let a = xmlNewProp(root, cz(c"a"), cz(c"1"));
            let b = xmlNewNsProp(root, p, cz(c"b"), cz(c"2"));
            assert!(!a.is_null() && !b.is_null());

            let copied = copy_in(doc).expect("copies");
            let aref = copied.doc().children(copied.doc().root())[0];
            // attributes: both directions, in document order
            let arena_attrs = copied.doc().attributes(aref);
            assert_eq!(arena_attrs.len(), 2);
            assert_eq!(copied.host_attr(arena_attrs[0]), Some(a));
            assert_eq!(copied.host_attr(arena_attrs[1]), Some(b));
            assert_eq!(copied.arena_attr_node(a), Some(arena_attrs[0]));
            assert_eq!(copied.arena_attr_node(b), Some(arena_attrs[1]));
            // namespace declarations: both directions, in document order
            let arena_ns = copied.doc().namespace_declarations(aref);
            assert_eq!(arena_ns.len(), 2);
            assert_eq!(copied.host_ns(arena_ns[0]), Some(d));
            assert_eq!(copied.host_ns(arena_ns[1]), Some(p));
            assert_eq!(copied.arena_ns_node(d), Some(arena_ns[0]));
            assert_eq!(copied.arena_ns_node(p), Some(arena_ns[1]));
            // the tables are kind-specific: an element is neither an attribute
            // nor a declaration, so both lookups answer None
            assert!(copied.host_attr(aref).is_none());
            assert!(copied.host_ns(aref).is_none());
            xmlFreeDoc(doc);
        }
    }

    #[test]
    fn copy_in_reads_the_document_url_and_an_empty_doc() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: we own the doc; xmlFreeDoc frees doc->URL (2.11.9 tree.c:1253,
        // DICT_FREE — xmlFree once dictNames is off).
        unsafe {
            let doc = xmlNewDoc(cz(c"1.0"));
            assert!(!doc.is_null());
            (*doc).URL = xmlStrdup(cz(c"in.xml")) as *const XmlChar;
            let copied = copy_in(doc).expect("copies");
            // the document cache and node_base read it (documents.c:364)
            assert_eq!(copied.doc().url.as_deref(), Some("in.xml"));
            // a doc with no children copies to the empty arena
            assert_eq!(copied.doc().children(copied.doc().root()).len(), 0);
            xmlFreeDoc(doc);
        }
    }

    #[test]
    fn copy_in_copies_an_unparsed_entity_uri() {
        let _alone = crate::apply::tests::lock();
        // `unparsed-entity-uri` reads `ent->URI` (functions.c:604), so
        // the copy-IN rebuilds each DTD entity declaration. The parser is banned,
        // so the DOCTYPE is built with libxml2's constructors: xmlCreateIntSubset
        // + xmlAddDocEntity. xmlAddDocEntity does NOT resolve the system id (the
        // parser sets `URI` via xmlBuildURI), so it is set here the way SAX2.c
        // does — with xmlStrdup, because xmlFreeEntity frees `URI` (entities.c:139).
        let doc = copy_built(|host| {
            // SAFETY: the host doc is ours for the whole closure.
            unsafe {
                let dtd =
                    xmlCreateIntSubset(host, cz(c"root"), core::ptr::null(), core::ptr::null());
                assert!(!dtd.is_null());
                // `<!ENTITY test SYSTEM "test.jpg" NDATA JPEG>` — unparsed, content
                // carries the NDATA notation.
                let ent = xmlAddDocEntity(
                    host,
                    cz(c"test"),
                    XML_EXTERNAL_GENERAL_UNPARSED_ENTITY,
                    core::ptr::null(),
                    cz(c"test.jpg"),
                    cz(c"JPEG"),
                );
                assert!(!ent.is_null());
                (*ent).URI = xmlStrdup(cz(c"test.jpg")) as *const XmlChar;
            }
        });
        // the resolved URI rides through, and the DOCTYPE metadata too
        assert_eq!(doc.entity_uri("test"), Some("test.jpg"));
        let meta = doc.dtd_meta();
        assert!(meta.has_int_subset);
        assert!(!meta.standalone);
        // an undeclared name is None (xmlGetDocEntity -> NULL -> "")
        assert_eq!(doc.entity_uri("nope"), None);
    }

    #[test]
    fn copy_in_registers_an_xml_id() {
        let _alone = crate::apply::tests::lock();
        // The ID table. xmlIsID returns 1 for `xml:id` WITHOUT any DTD
        // (valid.c:2772-2775), so this exercises the copy-IN gate (single text
        // child, SAX2.c:2161) + add_id without building a DTD attr decl. The
        // `xml` prefix lives in doc->oldNs and xmlNewNs refuses it (tree.c:739),
        // so it is built by hand exactly like xmlTreeEnsureXMLDecl.
        let doc = copy_built(|host| {
            // SAFETY: the host doc is ours for the whole closure.
            unsafe {
                let root =
                    xmlNewDocNode(host, core::ptr::null_mut(), cz(c"root"), core::ptr::null());
                assert!(!root.is_null());
                xmlDocSetRootElement(host, root);
                let size = core::mem::size_of::<XmlNs>();
                let x = xmlMalloc(size).cast::<XmlNs>();
                assert!(!x.is_null());
                core::ptr::write_bytes(x.cast::<u8>(), 0, size);
                (*x).type_ = XML_NAMESPACE_DECL;
                (*x).href = xmlStrdup(cz(c"http://www.w3.org/XML/1998/namespace"));
                (*x).prefix = xmlStrdup(cz(c"xml"));
                (*host).oldNs = x;
                let a = xmlNewNsProp(root, x, cz(c"id"), cz(c"foo"));
                assert!(!a.is_null());
            }
        });
        let root = doc.children(doc.root())[0];
        let attr = doc.attributes(root)[0];
        // id('foo') resolves to the attribute carrying it (xpath.c:7006 takes the
        // attribute's parent element)
        assert_eq!(doc.get_id("foo"), Some(attr));
    }

    #[test]
    fn copy_in_copies_the_doctype_metadata() {
        let _alone = crate::apply::tests::lock();
        // The DOCTYPE's RAW (ExternalID, SystemID) literals and the
        // standalone flag. A fresh doc is standalone == -1 (tree.c:1184), i.e. NOT
        // "yes", so the external-entity gate stays open.
        let doc = copy_built(|host| {
            // SAFETY: the host doc is ours for the whole closure.
            unsafe {
                let dtd = xmlCreateIntSubset(host, cz(c"root"), cz(c"pubid"), cz(c"sysid"));
                assert!(!dtd.is_null());
                let root =
                    xmlNewDocNode(host, core::ptr::null_mut(), cz(c"root"), core::ptr::null());
                assert!(!root.is_null());
                xmlDocSetRootElement(host, root);
            }
        });
        let meta = doc.dtd_meta();
        assert!(meta.has_int_subset);
        assert_eq!(
            meta.int_ids,
            (Some("pubid".to_string()), Some("sysid".to_string()))
        );
        assert!(!meta.standalone);
        assert_eq!(meta.ext_ids, None);
    }

    #[test]
    fn copy_in_copies_the_attlist_defaults() {
        let _alone = crate::apply::tests::lock();
        // The DTD attribute declarations ride through the copy so
        // xmlHasProp's DTD branch (the XInclude property lookup, xinclude.rs:650)
        // sees the same defaults the host parsed. Built with libxml2's OWN
        // constructors (the parser is banned): xmlCreateIntSubset +
        // xmlAddAttributeDecl (which auto-creates an UNDEFINED element decl for
        // the ATTLIST's element, valid.c:2854-2874), and xmlNewDtd for the
        // external subset (it sets doc->extSubset itself, tree.c:671-672).
        let doc = copy_built(|host| {
            // SAFETY: the host doc is ours for the whole closure.
            unsafe {
                let dtd =
                    xmlCreateIntSubset(host, cz(c"root"), core::ptr::null(), core::ptr::null());
                assert!(!dtd.is_null());
                // `<!ATTLIST root href CDATA "res.xml">` — a value (def NONE,
                // parser.c:5712-5715: `="v"` stores the value with NONE)
                let a = xmlAddAttributeDecl(
                    core::ptr::null_mut(),
                    dtd,
                    cz(c"root"),
                    cz(c"href"),
                    core::ptr::null(),
                    XML_ATTRIBUTE_CDATA,
                    XML_ATTRIBUTE_NONE,
                    cz(c"res.xml"),
                    core::ptr::null_mut(),
                );
                assert!(!a.is_null());
                // `<!ATTLIST root note CDATA #IMPLIED>` — declared, NO value
                let b = xmlAddAttributeDecl(
                    core::ptr::null_mut(),
                    dtd,
                    cz(c"root"),
                    cz(c"note"),
                    core::ptr::null(),
                    XML_ATTRIBUTE_CDATA,
                    XML_ATTRIBUTE_IMPLIED,
                    core::ptr::null(),
                    core::ptr::null_mut(),
                );
                assert!(!b.is_null());
                // `<!ATTLIST include xi:href CDATA "xi.xml">` — prefixed
                let c = xmlAddAttributeDecl(
                    core::ptr::null_mut(),
                    dtd,
                    cz(c"include"),
                    cz(c"href"),
                    cz(c"xi"),
                    XML_ATTRIBUTE_CDATA,
                    XML_ATTRIBUTE_NONE,
                    cz(c"xi.xml"),
                    core::ptr::null_mut(),
                );
                assert!(!c.is_null());
                // the external subset: xmlNewDtd sets doc->extSubset itself
                let ext = xmlNewDtd(host, cz(c"root"), core::ptr::null(), cz(c"ext.dtd"));
                assert!(!ext.is_null());
                // an ext-only key — the C refuses an ext decl whose key the
                // intSubset already has (valid.c:1611-1619), so the two tables
                // stay disjoint and the copy's first-wins merge cannot be
                // contradicted by a host doc.
                let d = xmlAddAttributeDecl(
                    core::ptr::null_mut(),
                    ext,
                    cz(c"include"),
                    cz(c"parse"),
                    core::ptr::null(),
                    XML_ATTRIBUTE_CDATA,
                    XML_ATTRIBUTE_NONE,
                    cz(c"yes"),
                    core::ptr::null_mut(),
                );
                assert!(!d.is_null());
            }
        });
        // the internal defaults read back through xmlHasProp's DTD branch
        assert_eq!(
            doc.dtd_attr_default("root", "href").as_deref(),
            Some("res.xml")
        );
        // #IMPLIED: declared but no value — None (tree.c:6305's gate)
        assert_eq!(doc.dtd_attr_default("root", "note"), None);
        // the prefixed key: queried through its FULL name, split by the lookup
        assert_eq!(
            doc.dtd_attr_default("include", "xi:href").as_deref(),
            Some("xi.xml")
        );
        // the unprefixed query does NOT see the prefixed declaration (the prefix
        // is part of the key, valid.c:2933-2936)
        assert_eq!(doc.dtd_attr_default("include", "href"), None);
        // the external subset rides too — NO standalone gate (xmlHasProp has
        // none; a fresh doc is standalone == -1, tree.c:1184)
        assert_eq!(
            doc.dtd_attr_default("include", "parse").as_deref(),
            Some("yes")
        );
        // an undeclared attribute is None
        assert_eq!(doc.dtd_attr_default("root", "nope"), None);
    }
}
