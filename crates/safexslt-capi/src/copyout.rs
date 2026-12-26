//! copy-OUT: a safexslt arena result [`Document`]
//! → a host libxml2 `xmlDocPtr` the HOST owns and frees.
//!
//! This is the mirror image of [`crate::copyin`] and the piece the run's result
//! has to cross the boundary through: the engine builds its result in the arena,
//! but `xsltApplyStylesheet` answers an `xmlDocPtr` (transform.c:6233-6236) that
//! the caller walks, mutates and `xmlFreeDoc`s. So every arena node the result
//! carries gets a real libxml2 node built by libxml2's OWN constructors — the
//! host's allocator, the host's tree rules, the host's free road.
//!
//! The result doc's DICT (closed): libxslt hands the result doc the
//! CONTEXT's dict (`res->dict = ctxt->dict` + `xmlDictReference`, transform.c:
//! 5945-5946 / 5959-5960 / 5971-5972 / 5989-5990), and `xmlFreeDoc` decrements it
//! back (tree.c:971). This walk leaves `xmlNewDoc`'s NULL and strdups its names,
//! so the apply road (`apply.rs`) sets the field AFTER the walk and takes the
//! reference there — it is the only place the context's dict is reachable. Bytes
//! are identical either way (`xmlFreeNodeList`'s DICT_FREE, tree.c:809-812, frees
//! whatever `xmlDictOwns` does not claim), and only `--debug`'s "TEXT interned"
//! marker (debugXML.c:869-877) can tell (not ported).
//!
//! Five libxml2 facts the walk depends on, all read out of the ORACLE's own
//! 2.11.9 sources (`third_party/release-src/libxml2-2.11.9`, NOT
//! `third_party/libxml2`, which differs):
//!
//! * **names ride verbatim, exactly as copy-IN established.** The arena keeps the
//!   LOCAL name when the prefix is bound and the FULL qualified name when it is
//!   not (tree.rs `Node::name`), which is libxml2's own convention, and
//!   `xmlNewDocNode`/`xmlNewNode` store the name they are handed without splitting
//!   it (tree.c:2281). So no name is ever rebuilt here.
//! * **a default-namespace declaration carries `prefix == NULL`, not `""`.**
//!   libxml2's parser calls `xmlNewNs(node, val, NULL)` for `xmlns=` and
//!   `xmlNewNs(node, val, name)` for `xmlns:p=` (SAX2.c:1214/1282), and
//!   `xmlNewNs` leaves `cur->prefix` NULL when it is handed NULL (tree.c:766-767).
//!   The arena marks the default with an EMPTY prefix, so the copy turns "" into
//!   NULL — and `xmlNewNs`'s duplicate-prefix guard (tree.c:779-791) compares the
//!   two differently, so getting this wrong would both mis-serialize and drop
//!   declarations.
//! * **the predefined `xml` prefix is never a declaration of its own.** It lives in
//!   `doc->oldNs`, created lazily by `xmlTreeEnsureXMLDecl` (tree.c:6092-6114) and
//!   handed back for that prefix by `xmlSearchNs`; `xmlNewNs` REFUSES an `xml`
//!   declaration carrying the reserved URI outright (tree.c:739-742). The arena
//!   holds the same hidden node, so a binding to it maps onto `oldNs` — created on
//!   the spot the way `xmlTreeEnsureXMLDecl` does, because `xmlNewDoc` leaves it
//!   NULL — and no declaration node is emitted.
//! * **a disable-output-escaping text node is marked by POINTER, not by bytes.**
//!   libxslt points such a node's `name` at the static `xmlStringTextNoenc`
//!   (transform.c:941/1083/4042, xslt.c:4555/4978) and libxml2's serializer
//!   decides whether to escape with `cur->name != xmlStringTextNoenc`
//!   (xmlsave.c:930). The copy reproduces the ADDRESS; `xmlFreeNode` never frees a
//!   TEXT node's name (tree.c:3891-3894 excludes XML_TEXT_NODE), so pointing one at
//!   libxml2's own static is safe. `pin_the_text_name_marker` proves the imported
//!   address is the one libxml2 writes itself.
//! * **`xmlAddChild` MERGES adjacent text nodes** whose names are equal
//!   (tree.c:3448-3462). The arena keeps them apart (`Document::push_raw`), so a
//!   copy may end up with FEWER text nodes than the arena has — which is what
//!   libxslt's own tree looks like, since it builds through the same call.
//!
//! The side table runs the other way from copy-IN's: here the KEY is the
//! arena node and the VALUE is the host node the result gave it birth to, which is
//! what an extension function or a host callback needs to reach back into libxml2.
//! Attributes and namespace declarations are NOT in the table — libxslt hands those
//! over as `xmlAttrPtr` / `xmlNsPtr`, and `_xmlAttr` diverges from `_xmlNode` at
//! offset 80 (`atype` vs `content`), so one pointer type cannot carry both.

use safexslt::tree::{NumberMap as HashMap, NumberSet as HashSet};
use std::ffi::CString;

use core::ffi::{c_int, c_void};

use safexslt::tree::{Document, NodeId, NodeKind};

use crate::libxml2::{
    XML_NAMESPACE_DECL, XmlChar, XmlDoc, XmlNode, XmlNs, xmlAddChild, xmlMalloc, xmlNewCDataBlock,
    xmlNewDoc, xmlNewDocComment, xmlNewDocNode, xmlNewDocPI, xmlNewDocText, xmlNewNs, xmlNewNsProp,
    xmlNewReference, xmlSetNs, xmlStrdup, xmlStringTextNoenc,
};

/// The reserved `xml` namespace URI (`XMLPUBVAR`-free literal of the same string
/// libxml2 stamps into `doc->oldNs`, tree.c:6109). pub(crate): the seam's twin
/// mirror shares the road and its tests pin the same literal.
pub(crate) const XML_XML_NAMESPACE: &str = "http://www.w3.org/XML/1998/namespace";

/// The result of a copy-OUT: the host document plus the arena-node → host-node
/// table.
///
/// The host owns `doc` and frees it with `xmlFreeDoc`; the table's pointers stay
/// valid for exactly as long as it does.
pub struct CopiedOut {
    doc: *mut XmlDoc,
    /// `hosts[i]` is the host node that became arena node `i`; index 0 stands for
    /// the `xmlDoc` itself (its first fields are `_xmlNode`'s, tree.h:553).
    hosts: Vec<*mut XmlNode>,
}

impl CopiedOut {
    /// The host node of every arena node, by its index; NULL where there is none.
    pub(crate) fn hosts(&self) -> &[*mut XmlNode] {
        &self.hosts
    }

    /// The host document the caller owns and frees.
    pub fn doc(&self) -> *mut XmlDoc {
        self.doc
    }

    /// The host node an arena node became (the road back into libxml2).
    /// `None` for an index the table does not cover, or for a node the copy could
    /// not build.
    pub fn host_node(&self, id: NodeId) -> Option<*mut XmlNode> {
        self.hosts
            .get(id.node as usize)
            .copied()
            .filter(|p| !p.is_null())
    }
}

/// Copy an arena result document into a fresh host libxml2 document.
///
/// `version` is the `xmlNewDoc` version libxslt passes for the result
/// (transform.c:5986 `xmlNewDoc(style->version)`); `None` takes the "1.0" default
/// [`Stylesheet::version`] already carries.
///
/// # Safety
///
/// The caller owns the returned document and frees it with `xmlFreeDoc`. Every
/// string handed to a constructor is copied by libxml2 itself, so nothing the
/// arena holds outlives the call.
pub unsafe fn copy_out(doc: &Document, version: Option<&str>) -> Option<CopiedOut> {
    // SAFETY: the same contract.
    unsafe { copy_out_with_dict(doc, version, core::ptr::null_mut()) }
}

/// [`copy_out`] into a document that keeps its names in `dict`, as a parsed one does.
/// A host may compare such names by address. The document takes over one reference.
///
/// # Safety
///
/// As [`copy_out`]; `dict` is NULL or a live dictionary.
pub(crate) unsafe fn copy_out_with_dict(
    doc: &Document,
    version: Option<&str>,
    dict: *mut c_void,
) -> Option<CopiedOut> {
    // SAFETY: the version is NUL-terminated for the whole call, and libxml2
    // strdups it inside xmlNewDoc.
    unsafe {
        let prolog = doc.prolog.as_deref();
        let version = version.or(prolog.map(|prolog| prolog.version.as_str()));
        let version = nul(version.unwrap_or("1.0"));
        let host = xmlNewDoc(version.as_ptr().cast::<XmlChar>());
        if host.is_null() {
            return None;
        }
        (*host).dict = dict;
        let mut b = Builder {
            doc: host,
            hosts: vec![host.cast::<XmlNode>()],
            nsmap: HashMap::default(),
            xml_ns: doc.xml_namespace(),
            old_ns: (*host).oldNs,
            base: 0,
            refs: HashSet::default(),
            first: Text::default(),
            second: Text::default(),
        };
        // The arena root stands for the xmlDoc; its children are the document's
        // top-level nodes, in document order (tree.rs's invariant).
        let top = host.cast::<XmlNode>();
        if let Some(prolog) = prolog {
            (*host).standalone = prolog.standalone;
            if let Some(encoding) = opt_nul(prolog.encoding.as_deref()) {
                (*host).encoding = crate::libxml2::xmlStrdup(encoding.as_ptr().cast::<XmlChar>());
            }
            b.refs = doc.referring_attributes().collect();
        }
        // The DTD comes before the root element: libxml2 finds the ID attributes with it.
        let mut doctype = prolog.and_then(|prolog| prolog.doctype.as_ref());
        for (index, &child) in doc.children(doc.root()).iter().enumerate() {
            if let Some(doctype) = doctype.take_if(|doctype| index >= doctype.before) {
                let (internal, external) = doc.subset_ids();
                crate::dtdout::build(host, doctype, internal, external);
            }
            b.build(doc, child, top);
        }
        Some(CopiedOut {
            doc: host,
            hosts: b.hosts,
        })
    }
}

/// The walk's state: the host document being filled plus the two tables.
struct Builder {
    doc: *mut XmlDoc,
    hosts: Vec<*mut XmlNode>,
    /// arena namespace node → the host `_xmlNs` that declares it.
    nsmap: HashMap<NodeId, *mut XmlNs>,
    /// the hidden predefined `xml` namespace node.
    xml_ns: NodeId,
    /// `doc->oldNs` — the host's home of the `xml` prefix (NULL until something
    /// asks for it).
    old_ns: *mut XmlNs,
    /// The arena index of the document node, 0 unless the arena holds several files.
    base: u32,
    /// The attributes that name an ID.
    refs: HashSet<NodeId>,
    /// For the text that libxml2 copies next, and for a second one at the same time.
    first: Text,
    second: Text,
}

/// Copy one file out of a document that several stylesheet files were merged into.
/// `file` is its document node. Lines are kept, and the names are in `dict`.
///
/// # Safety
///
/// As [`copy_out_with_dict`]. The answer's node of `id` is at `id.node - file.node`.
pub(crate) unsafe fn copy_out_file(
    doc: &Document,
    file: NodeId,
    url: Option<&str>,
    dict: *mut c_void,
) -> Option<CopiedOut> {
    // SAFETY: the contract above; libxml2 copies every string.
    unsafe {
        let host = xmlNewDoc(c"1.0".as_ptr().cast::<XmlChar>());
        if host.is_null() {
            return None;
        }
        (*host).dict = dict;
        if let Some(url) = opt_nul(url) {
            (*host).URL = crate::libxml2::xmlStrdup(url.as_ptr().cast::<XmlChar>());
        }
        let mut b = Builder {
            doc: host,
            hosts: vec![host.cast::<XmlNode>()],
            nsmap: HashMap::default(),
            xml_ns: doc.xml_namespace(),
            old_ns: (*host).oldNs,
            base: file.node,
            refs: HashSet::default(),
            first: Text::default(),
            second: Text::default(),
        };
        for &child in doc.children(file) {
            b.build(doc, child, host.cast::<XmlNode>());
        }
        for (index, &node) in b.hosts.iter().enumerate().skip(1) {
            let source = doc.get(NodeId::new(file.doc, file.node + index as u32));
            // An attribute has no line, and its record is a shorter one.
            if !node.is_null() && source.kind != NodeKind::Attribute {
                (*node).line = source.line.min(u32::from(u16::MAX)) as u16;
            }
        }
        Some(CopiedOut {
            doc: host,
            hosts: b.hosts,
        })
    }
}

impl Builder {
    /// Build an arena node and all below it under `parent`, in document order. A list of what is
    /// left instead of recursion: a deep tree must not use up the stack of the host's thread.
    fn build(&mut self, src: &Document, id: NodeId, parent: *mut XmlNode) {
        let mut left = vec![(id, parent)];
        while let Some((id, parent)) = left.pop() {
            if let Some(host) = self.build_node(src, id, parent) {
                left.extend(src.children(id).iter().rev().map(|&child| (child, host)));
            }
        }
    }

    /// Build one arena node under `parent` and register it. The answer is an element, whose
    /// children come next.
    ///
    /// `parent` is the host node this one belongs to — the `xmlDoc` itself for a
    /// top-level node (`_xmlDoc`'s first fields are `_xmlNode`'s, tree.h:553), the
    /// element's node for everything inside it.
    fn build_node(
        &mut self,
        src: &Document,
        id: NodeId,
        parent: *mut XmlNode,
    ) -> Option<*mut XmlNode> {
        // SAFETY: every constructor below copies what it is handed, and `src` is
        // an arena document the caller owns for the whole call.
        unsafe {
            let kind = src.get(id).kind;
            let host = match kind {
                NodeKind::Element => self.build_element(src, id),
                NodeKind::Text => {
                    let node = src.get(id);
                    let content = self.first.of(node.value.as_deref().unwrap_or(""));
                    let n = if node.cdata {
                        xmlNewCDataBlock(self.doc, content, self.first.len() as c_int)
                    } else {
                        xmlNewDocText(self.doc, content)
                    };
                    if n.is_null() {
                        return None;
                    }
                    if node.noenc {
                        // SAFETY: libxml2 never frees a TEXT node's name
                        // (tree.c:3891-3894), so libxml2's own static marker is a
                        // safe value to point at — and it is the ONLY value the
                        // serializer's escape test recognises (xmlsave.c:930).
                        (*n).name = xmlStringTextNoenc.as_ptr().cast::<XmlChar>();
                    }
                    n
                }
                NodeKind::Comment => {
                    let text = opt_nul(src.get(id).value.as_deref());
                    xmlNewDocComment(self.doc, px(&text))
                }
                NodeKind::Pi => {
                    let node = src.get(id);
                    let name = nul(&node.name);
                    let content = opt_nul(node.value.as_deref());
                    xmlNewDocPI(self.doc, name.as_ptr().cast::<XmlChar>(), px(&content))
                }
                NodeKind::EntityRef => {
                    let name = nul(&src.get(id).name);
                    xmlNewReference(self.doc, name.as_ptr().cast::<XmlChar>())
                }
                // The document root is not a child of anything, and attributes and
                // namespace declarations hang off their element, not off
                // `children` — none of them can arrive here.
                NodeKind::Root | NodeKind::Attribute | NodeKind::Namespace => return None,
            };
            if host.is_null() || xmlAddChild(parent, host).is_null() {
                return None;
            }
            self.register(id, host);
            if kind == NodeKind::Element {
                // declarations FIRST: the element's own binding resolves through
                // them, and an inherited declaration is the SAME arena node, so the
                // map already holds it from the ancestor.
                self.copy_ns_decls(src, host, id);
                let ns = self.bind(src, id);
                // SAFETY: `host` is the node just built above and `ns` is a live
                // `_xmlNs` of this document; `xmlSetNs` is `node->ns = ns`
                // (tree.c:806-817).
                xmlSetNs(host, ns);
                self.copy_attributes(src, host, id);
            }
            (kind == NodeKind::Element).then_some(host)
        }
    }

    /// The element node itself, before its declarations exist — so it is created
    /// unbound and [`Self::bind`] runs afterwards through [`xmlSetNs`].
    unsafe fn build_element(&mut self, src: &Document, id: NodeId) -> *mut XmlNode {
        // SAFETY: `src.get(id)` is an arena node the caller owns; libxml2 strdups
        // (or dict-interns) the name and copies nothing else.
        unsafe {
            let name = self.first.of(&src.get(id).name);
            xmlNewDocNode(self.doc, core::ptr::null_mut(), name, core::ptr::null())
        }
    }

    /// The element's own declarations, in order (tree.rs keeps `ns_defs` in
    /// document order, the order `xmlNewNs` appends to `nsDef`).
    unsafe fn copy_ns_decls(&mut self, src: &Document, host: *mut XmlNode, elem: NodeId) {
        // SAFETY: `host` is a live element of this document.
        unsafe {
            for &d in src.namespace_declarations(elem) {
                let decl = src.get(d);
                if decl.kind != NodeKind::Namespace {
                    continue;
                }
                if d == self.xml_ns {
                    // the predefined `xml` prefix: never a declaration of its own
                    // (xmlNewNs refuses one, tree.c:739-742).
                    let ns = self.ensure_old_ns();
                    if !ns.is_null() {
                        self.nsmap.insert(d, ns);
                    }
                    continue;
                }
                let href = decl.value.as_deref().map(nul);
                // `xmlns=` carries prefix NULL (SAX2.c:1214); the arena marks the
                // default with an empty prefix.
                let prefix = if decl.name.is_empty() {
                    None
                } else {
                    Some(nul(&decl.name))
                };
                let ns = xmlNewNs(host, px(&href), px(&prefix));
                // NULL means libxml2 refused a duplicate prefix (tree.c:779-791);
                // the arena never makes one on a single element, so this only
                // guards a hand-built tree.
                if !ns.is_null() {
                    self.nsmap.insert(d, ns);
                }
            }
        }
    }

    /// The element's attributes, in order (tree.rs keeps `attrs` in document
    /// order; `xmlNewPropInternal` links each at the END of `properties`,
    /// tree.c:1931-1942).
    ///
    /// `xmlNewProp` and `xmlNewNsProp(node, NULL, ...)` are the SAME call
    /// (tree.c:1965-1976 vs :1990-2002, both landing on `xmlNewPropInternal`), so
    /// one road covers a bound and an unbound attribute alike.
    unsafe fn copy_attributes(&mut self, src: &Document, host: *mut XmlNode, elem: NodeId) {
        // SAFETY: `host` is a live element of this document.
        unsafe {
            for &a in src.attributes(elem) {
                let node = src.get(a);
                let ns = self.bind(src, a);
                let name = self.first.of(&node.name);
                let value = self.second.of_optional(node.value.as_deref());
                let attr = xmlNewNsProp(host, ns, name, value);
                if attr.is_null() {
                    continue;
                }
                self.register(a, attr.cast());
                if self.refs.contains(&a) {
                    let none = core::ptr::null_mut();
                    crate::libxml2::xmlAddRef(none, self.doc, value, attr);
                }
            }
        }
    }

    /// Resolve an arena node's namespace binding to the host `_xmlNs`.
    unsafe fn bind(&mut self, src: &Document, id: NodeId) -> *mut XmlNs {
        // SAFETY: reads only the arena node and this builder's own tables.
        unsafe {
            match src.get(id).ns {
                None => core::ptr::null_mut(),
                Some(d) if d == self.xml_ns => self.ensure_old_ns(),
                Some(d) => match self.nsmap.get(&d) {
                    Some(&ns) => ns,
                    // Every file merged into a stylesheet brings its own `xml` namespace.
                    None if src.get(d).value.as_deref() == Some(XML_XML_NAMESPACE) => {
                        self.ensure_old_ns()
                    }
                    None => core::ptr::null_mut(),
                },
            }
        }
    }

    /// `doc->oldNs`, created the way `xmlTreeEnsureXMLDecl` creates it
    /// (tree.c:6092-6114) — `xmlNewDoc` leaves it NULL until something asks.
    /// Delegates to the free [`ensure_old_ns`] so the seam's twin mirror and this walk share ONE
    /// creation road.
    unsafe fn ensure_old_ns(&mut self) -> *mut XmlNs {
        // SAFETY: the free function's own contract — libxml2's allocator,
        // `doc->oldNs` released by `xmlFreeDoc` (tree.c:1248).
        unsafe { ensure_old_ns(self.doc, &mut self.old_ns) }
    }

    /// Record one arena node ↔ host node pair.
    unsafe fn register(&mut self, id: NodeId, host: *mut XmlNode) {
        // SAFETY: `id` is an index into the arena's node vector.
        let idx = (id.node - self.base) as usize;
        if self.hosts.len() <= idx {
            self.hosts.resize(idx + 1, core::ptr::null_mut());
        }
        self.hosts[idx] = host;
    }
}

/// `doc->oldNs`, created the way `xmlTreeEnsureXMLDecl` creates it
/// (tree.c:6092-6114) — `xmlNewDoc` leaves it NULL until something asks.
///
/// `cached` is the caller's mirror of `doc->oldNs` (NULL until the first call
/// stores it). `xmlFreeDoc` releases the block (tree.c:1248 `xmlFreeNsList`),
/// so the host's doc-free road balances it. Shared by the copy-OUT walk and
/// the seam's twin mirror — ONE creation road for both.
///
/// # Safety
///
/// `doc` must be a live `xmlDoc` of the caller; the returned block comes from
/// libxml2's own allocator.
pub(crate) unsafe fn ensure_old_ns(doc: *mut XmlDoc, cached: &mut *mut XmlNs) -> *mut XmlNs {
    // SAFETY: the block comes from libxml2's own allocator, so `xmlFreeDoc`
    // releases it; the memset zeroes the whole struct because `xmlFreeNsList`
    // walks `next`.
    unsafe {
        if !cached.is_null() {
            return *cached;
        }
        let size = core::mem::size_of::<XmlNs>();
        let ns = xmlMalloc(size).cast::<XmlNs>();
        if ns.is_null() {
            return core::ptr::null_mut();
        }
        core::ptr::write_bytes(ns.cast::<u8>(), 0, size);
        let href = nul(XML_XML_NAMESPACE);
        let prefix = nul("xml");
        (*ns).type_ = XML_NAMESPACE_DECL;
        (*ns).href = xmlStrdup(href.as_ptr().cast::<XmlChar>());
        (*ns).prefix = xmlStrdup(prefix.as_ptr().cast::<XmlChar>());
        (*doc).oldNs = ns;
        *cached = ns;
        ns
    }
}

/// A `&str` as a NUL-terminated `xmlChar *`.
///
/// libxml2 reads every string it is handed with `xmlStrlen`, which stops at the
/// first NUL — and a Rust `String` has NO terminator, so handing one over raw
/// copies the bytes past its end too (the first version of this road did exactly
/// that: every element name came back as "out" plus whatever followed it in the
/// arena). The returned `CString` must outlive the call it feeds.
///
/// pub(crate): the seam's twin mirror feeds the SAME constructors
/// through it — one NUL-termination road for both copy-OUT directions.
pub(crate) fn nul(s: &str) -> CString {
    // libxml2 would stop at the first NUL anyway, so truncating there is the
    // faithful copy — and an XML name, value or content can never hold one, since
    // the parser rejects `&#0;`.
    let end = s.find('\0').unwrap_or(s.len());
    CString::new(&s[..end]).unwrap_or_default()
}

/// `opt_nul` — the same for an arena value that may be `None` (pub(crate): the
/// seam's twin mirror shares it).
pub(crate) fn opt_nul(s: Option<&str>) -> Option<CString> {
    s.map(nul)
}

/// An optional NUL-terminated string as the pointer libxml2 wants; `None` is the
/// NULL it writes for a nameless or content-less node (pub(crate): the seam's
/// twin mirror shares it).
pub(crate) fn px(c: &Option<CString>) -> *const XmlChar {
    c.as_ref()
        .map_or(core::ptr::null(), |s| s.as_ptr().cast::<XmlChar>())
}

/// A text for libxml2, which wants a NUL at its end and copies it. The memory is used again for the next one.
#[derive(Default)]
struct Text(Vec<u8>);

impl Text {
    /// `text` up to its first NUL. It stays until the next call.
    fn of(&mut self, text: &str) -> *const XmlChar {
        let text = text.split('\0').next().unwrap_or_default();
        self.0.clear();
        self.0.extend_from_slice(text.as_bytes());
        self.0.push(0);
        self.0.as_ptr().cast()
    }

    fn of_optional(&mut self, text: Option<&str>) -> *const XmlChar {
        text.map_or(core::ptr::null(), |text| self.of(text))
    }

    /// The length without the NUL.
    fn len(&self) -> usize {
        self.0.len().saturating_sub(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_ends_at_its_first_nul_and_the_next_one_replaces_it() {
        let mut text = Text::default();
        for (given, want) in [("long enough", "long enough"), ("a\0b", "a"), ("", "")] {
            let at = text.of(given);
            // SAFETY: `of` wrote a NUL, and `text` is not used in between.
            let read = unsafe { CStr::from_ptr(at.cast()) }.to_str();
            assert_eq!((read, text.len()), (Ok(want), want.len()));
        }
        assert!(text.of_optional(None).is_null());
    }

    use core::ffi::CStr;

    // The host documents the tests read come back through the same mirrors the
    // constructors fill (libxml2's own parser is banned for us).
    use crate::libxml2::{
        XML_CDATA_SECTION_NODE, XML_COMMENT_NODE, XML_ELEMENT_NODE, XML_ENTITY_REF_NODE,
        XML_PI_NODE, XML_TEXT_NODE, xmlFreeDoc, xmlFreeNode, xmlNewText, xmlStringText,
    };

    /// A CStr literal as an `xmlChar *`.
    fn czs(s: &CStr) -> *const XmlChar {
        s.as_ptr().cast::<XmlChar>()
    }

    /// The prefix of a host `_xmlNs` (`None` for an unbound node).
    ///
    /// SAFETY: `ns` is a live namespace of the document under test, or NULL.
    unsafe fn ns_prefix(ns: *mut XmlNs) -> Option<String> {
        if ns.is_null() {
            return None;
        }
        // SAFETY: see the function's own contract above.
        unsafe { cstr((*ns).prefix) }
    }

    /// The href of a host `_xmlNs` (`None` for an unbound node).
    ///
    /// SAFETY: `ns` is a live namespace of the document under test, or NULL.
    unsafe fn ns_href(ns: *mut XmlNs) -> Option<String> {
        if ns.is_null() {
            return None;
        }
        // SAFETY: see the function's own contract above.
        unsafe { cstr((*ns).href) }
    }

    /// A host `xmlChar *` as a Rust string.
    ///
    /// SAFETY: `p` points at a NUL-terminated string the document owns.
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

    /// `(name, type)` of every child of `node`, in order.
    ///
    /// SAFETY: `node` is a live host node the test owns for the whole call.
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

    /// `(prefix, href)` of every declaration on `node`, in order.
    ///
    /// SAFETY: `node` is a live host node the test owns for the whole call.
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

    /// `(name, value, prefix)` of every attribute on `node`, in order.
    ///
    /// SAFETY: `node` is a live host element the test owns for the whole call.
    unsafe fn attrs(node: *mut XmlNode) -> Vec<(String, Option<String>, Option<String>)> {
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
                out.push((
                    cstr((*a).name).unwrap_or_default(),
                    value,
                    ns_prefix((*a).ns),
                ));
                a = (*a).next;
            }
            out
        }
    }

    /// Build an arena document with `build`, copy it out, and hand back the host
    /// doc, the table and whatever ids the builder recorded.
    fn out_built(
        build: impl FnOnce(&mut Document, &mut Vec<NodeId>),
    ) -> (*mut XmlDoc, CopiedOut, Vec<NodeId>) {
        // SAFETY: the arena is ours for the whole closure and the copy only reads
        // it; the host doc is freed by the caller.
        unsafe {
            let mut doc = Document::new();
            let mut ids = Vec::new();
            build(&mut doc, &mut ids);
            let out = copy_out(&doc, Some("1.0")).expect("a non-null version copies");
            (out.doc(), out, ids)
        }
    }

    #[test]
    fn pin_the_text_name_marker() {
        let _alone = crate::apply::tests::lock();
        // libxml2 writes `cur->name = xmlStringText` on every text node
        // (tree.c:2493). If the imported symbol is not the ADDRESS libxml2 itself
        // uses, the noenc marker below would be a pointer no serializer compares
        // equal to — and the copy would escape text it must not.
        // SAFETY: the node is ours and is freed here.
        unsafe {
            let node = xmlNewText(czs(c"abc"));
            assert!(!node.is_null());
            assert_eq!(
                (*node).name as usize,
                xmlStringText.as_ptr().cast::<core::ffi::c_void>() as usize,
                "the imported marker must be libxml2's own static"
            );
            xmlFreeNode(node);
        }
    }

    /// A host may call from a thread with little stack.
    #[test]
    fn a_deep_tree_goes_out_and_in_on_a_small_stack() {
        const DEPTH: usize = 20_000;
        let _alone = crate::apply::tests::lock();
        let work = || {
            let mut doc = Document::new();
            let mut at = doc.root();
            for _ in 0..DEPTH {
                at = doc.new_element(at, "e");
            }
            doc.push_raw(at, NodeKind::Text, "", Some("end"));
            // SAFETY: the copy is ours and freed here.
            unsafe {
                let out = copy_out(&doc, None).expect("it is copied");
                let back = crate::copyin::copy_in(out.doc).expect("and copied back");
                let back = back.into_doc();
                xmlFreeDoc(out.doc);
                let mut at = back.root();
                for _ in 0..=DEPTH {
                    at = back.children(at)[0];
                }
                assert_eq!(back.get(at).value.as_deref(), Some("end"));
            }
        };
        let thread = std::thread::Builder::new().stack_size(256 * 1024);
        thread.spawn(work).unwrap().join().unwrap();
    }

    #[test]
    fn copy_out_builds_the_tree_in_document_order() {
        let _alone = crate::apply::tests::lock();
        let (host, _out, _ids) = out_built(|doc, _| {
            // SAFETY: the arena is ours for the whole closure.
            let root = doc.new_element(doc.root(), "out");
            doc.set_ns_attribute_opt(root, "n", Some("1"), None);
            doc.push_comment_opt(doc.root(), Some("c"));
            doc.push_pi(doc.root(), "pi", Some("data"));
            doc.new_element(doc.root(), "kid");
            doc.push_raw(doc.root(), NodeKind::Text, "", Some("t"));
        });
        // SAFETY: we own the host doc.
        unsafe {
            // a comment's and a text node's NAME is libxml2's own marker
            // (tree.c:2493/2779); their content is a separate field.
            assert_eq!(
                kids(host.cast::<XmlNode>()),
                vec![
                    (cstr(czs(c"out")).unwrap(), XML_ELEMENT_NODE),
                    (cstr(czs(c"comment")).unwrap(), XML_COMMENT_NODE),
                    (cstr(czs(c"pi")).unwrap(), XML_PI_NODE),
                    (cstr(czs(c"kid")).unwrap(), XML_ELEMENT_NODE),
                    (cstr(czs(c"text")).unwrap(), XML_TEXT_NODE),
                ]
            );
            // the content rides in `content`, not in the name
            let first = (*host).children;
            assert_eq!(cstr((*first).name).unwrap(), "out");
            assert_eq!(cstr((*(*first).next).content).unwrap(), "c");
            assert_eq!(cstr((*(*first).next).name).unwrap(), "comment");
            let pi = (*(*first).next).next;
            assert_eq!(cstr((*pi).name).unwrap(), "pi");
            assert_eq!(cstr((*pi).content).unwrap(), "data");
            let kid = (*pi).next;
            let text = (*kid).next;
            assert_eq!(cstr((*text).name).unwrap(), "text");
            assert_eq!(cstr((*text).content).unwrap(), "t");
            assert_eq!(
                attrs(first)[0],
                (cstr(czs(c"n")).unwrap(), Some("1".to_string()), None)
            );
            xmlFreeDoc(host);
        }
    }

    #[test]
    fn copy_out_carries_declarations_bindings_and_the_default_prefix() {
        let _alone = crate::apply::tests::lock();
        let (host, _out, _ids) = out_built(|doc, _ids| {
            // SAFETY: the arena is ours for the whole closure.
            let root = doc.new_element(doc.root(), "root");
            let d = doc.add_namespace(root, "", "urn:d");
            let p = doc.add_namespace(root, "p", "urn:x");
            doc.set_namespace(root, Some(d));
            let kid = doc.new_element(root, "kid");
            doc.set_namespace(kid, Some(p));
            let _ = (root, kid);
        });
        // SAFETY: we own the host doc.
        unsafe {
            let root = (*host).children;
            // the default declaration carries prefix NULL, the prefixed one its name
            assert_eq!(
                decls(root),
                vec![
                    (None, "urn:d".to_string()),
                    (Some("p".to_string()), "urn:x".to_string())
                ]
            );
            // the element binds through the declaration the copy created: the
            // default one has NO prefix (SAX2.c:1214) and answers its href
            assert!(ns_prefix((*root).ns).is_none());
            assert_eq!(ns_href((*root).ns).unwrap(), "urn:d");
            assert_eq!(cstr((*root).name).unwrap(), "root");
            let kid = (*root).children;
            assert_eq!(ns_prefix((*kid).ns).unwrap(), "p");
            assert_eq!(ns_href((*kid).ns).unwrap(), "urn:x");
            assert_eq!(cstr((*kid).name).unwrap(), "kid");
            xmlFreeDoc(host);
        }
    }

    #[test]
    fn copy_out_marks_disable_output_escaping_text() {
        let _alone = crate::apply::tests::lock();
        let (host, _out, _ids) = out_built(|doc, _| {
            // SAFETY: the arena is ours for the whole closure.
            doc.new_element(doc.root(), "out");
            let t = doc.push_raw(doc.root(), NodeKind::Text, "", Some("a<b"));
            doc.get_mut(t).noenc = true;
        });
        // SAFETY: we own the host doc.
        unsafe {
            // the element and the text are top-level siblings of the document
            let t = (*(*host).children).next;
            assert!(!t.is_null());
            assert_eq!((*t).type_, XML_TEXT_NODE);
            // the marker is libxml2's OWN static, by address
            assert_eq!(
                (*t).name as usize,
                xmlStringTextNoenc.as_ptr().cast::<core::ffi::c_void>() as usize
            );
            assert_eq!(cstr((*t).content).unwrap(), "a<b");
            xmlFreeDoc(host);
        }
    }

    #[test]
    fn copy_out_copies_cdata_comments_and_entity_refs() {
        let _alone = crate::apply::tests::lock();
        let (host, _out, _ids) = out_built(|doc, _| {
            // SAFETY: the arena is ours for the whole closure.
            doc.new_element(doc.root(), "out");
            let c = doc.push_raw(doc.root(), NodeKind::Text, "", Some("raw"));
            doc.get_mut(c).cdata = true;
            doc.push_comment_opt(doc.root(), None);
            doc.push_entity_ref(doc.root(), "e");
        });
        // SAFETY: we own the host doc.
        unsafe {
            let kinds: Vec<c_int> = kids(host.cast::<XmlNode>())
                .into_iter()
                .map(|(_, t)| t)
                .collect();
            assert_eq!(
                kinds,
                vec![
                    XML_ELEMENT_NODE,
                    XML_CDATA_SECTION_NODE,
                    XML_COMMENT_NODE,
                    XML_ENTITY_REF_NODE,
                ]
            );
            xmlFreeDoc(host);
        }
    }

    #[test]
    fn copy_out_records_the_side_table_and_an_empty_document() {
        let _alone = crate::apply::tests::lock();
        let (host, out, ids) = out_built(|doc, ids| ids.push(doc.root()));
        // SAFETY: we own the host doc.
        unsafe {
            // the arena root stands for the xmlDoc itself (tree.h:553)
            assert_eq!(out.host_node(ids[0]), Some(host.cast::<XmlNode>()));
            assert!((*host).children.is_null());
            xmlFreeDoc(host);
        }
        let (host2, out2, ids) = out_built(|doc, ids| {
            // SAFETY: the arena is ours for the whole closure.
            let root = doc.new_element(doc.root(), "r");
            let kid = doc.new_element(root, "k");
            ids.extend([root, kid]);
        });
        // SAFETY: we own the host doc.
        unsafe {
            let r = (*host2).children;
            assert_eq!(out2.host_node(ids[0]), Some(r));
            assert_eq!(out2.host_node(ids[1]), Some((*r).children));
            let far = NodeId {
                doc: ids[0].doc,
                node: 99,
                ns_owner: None,
            };
            assert!(out2.host_node(far).is_none());
            xmlFreeDoc(host2);
        }
    }

    #[test]
    fn copy_out_binds_the_xml_prefix_to_the_docs_old_ns() {
        let _alone = crate::apply::tests::lock();
        let (host, _out, _ids) = out_built(|doc, _| {
            // SAFETY: the arena is ours for the whole closure.
            let root = doc.new_element(doc.root(), "out");
            let kid = doc.new_element(root, "lang");
            doc.set_namespace(kid, Some(doc.xml_namespace()));
        });
        // SAFETY: we own the host doc.
        unsafe {
            let root = (*host).children;
            // no declaration node is invented: xmlNewNs refuses one (tree.c:739)
            assert!(decls(root).is_empty());
            assert!(!(*host).oldNs.is_null());
            let kid = (*root).children;
            assert_eq!(ns_prefix((*kid).ns).unwrap(), "xml");
            assert_eq!(cstr((*(*host).oldNs).href).unwrap(), XML_XML_NAMESPACE);
            xmlFreeDoc(host);
        }
    }

    #[test]
    fn copy_out_hands_the_requested_version_to_xml_new_doc() {
        let _alone = crate::apply::tests::lock();
        let (host, _out, _ids) = out_built(|doc, _| {
            // SAFETY: the arena is ours for the whole closure.
            doc.new_element(doc.root(), "out");
        });
        // SAFETY: we own the host doc.
        unsafe {
            assert_eq!(cstr((*host).version).unwrap(), "1.0");
            xmlFreeDoc(host);
        }
    }
}
