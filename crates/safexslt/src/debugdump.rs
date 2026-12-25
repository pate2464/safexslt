//! The `--debug` result-tree dump — a port of libxml2's `xmlDebugDumpDocument`
//! (debugXML.c), which `xsltproc --debug` writes to stdout INSTEAD of the
//! serialized result (xsltproc.c:411-413: `if (debug) xmlDebugDumpDocument
//! (stdout, res); else { ...save... }`).
//!
//! The module is self-contained: it walks a [`Document`] and
//! renders it, taking the few head facts libxslt fills into the RESULT document
//! at transform time that our [`Document`] does not carry (html-ness, version,
//! encoding, DTD ids) through [`DumpHead`].
//!
//! # The dict-NULL window
//!
//! `xmlDebugDumpDocument` starts `ctxt->dict` NULL (debugXML.c
//! `xmlCtxtDumpInitCtxt`) and only sets it in the FIRST
//! `xmlCtxtGenericNodeCheck` — which runs at the END of the first dumped node's
//! `xmlCtxtDumpOneNode`, or at the END of the first `xmlCtxtDumpAttr`, or at the
//! END of `xmlCtxtDumpDtdNode`. The TEXT line's ` interned` flag is
//! `xmlDictOwns(ctxt->dict, node->content) == 1`, and `xmlDictOwns` returns -1
//! for a NULL dict (dict.c:374-375) — never 1. So:
//!
//! * the FIRST dumped node's own TEXT line is printed with dict NULL → never
//!   ` interned` (even when the node IS a dict pointer);
//! * when the first dumped node is an ELEMENT, its FIRST attribute's TEXT child
//!   is dumped BEFORE `xmlCtxtDumpAttr`'s generic check → also never ` interned`;
//! * a result doc carrying a DTD child closes the window before any element
//!   (the DTD's own generic check sets the dict).
//!
//! After the first check, ` interned` is printed iff the content is a dict-pool
//! pointer — modeled by [`crate::tree::Node::interned`] (a non-merged
//! stylesheet-literal value; see [`crate::runtime`]).
//!
//! # Line formats (all verified against the judge, libxml2 2.11.9)
//!
//! * head: `DOCUMENT` / `HTML DOCUMENT`, then `version=` (xml/text only —
//!   `xmlNewDoc(style->version)`, the raw `xsl:output/@version` defaulting to
//!   "1.0"; `htmlNewDoc` leaves it NULL), `encoding=` (only when
//!   `xsl:output/@encoding` is set, transform.c:5997-5998), `standalone=true`
//!   (ALWAYS — `xmlNewDoc` sets -1, `htmlNewDoc` sets 1, both truthy), then the
//!   `oldNs` line. `name=` and `URL=` are never printed (a result doc's
//!   `doc->name`/`doc->URL` are NULL).
//! * `oldNs` (debugXML.c:1197): `namespace xml href=...`, printed iff the doc's
//!   xml namespace was ensured — libxml2 creates `doc->oldNs` lazily in
//!   `xmlTreeEnsureXMLDecl` (tree.c:6093) when `xmlSearchNs(doc, node, "xml")`
//!   reaches the doc (tree.c:6168), i.e. when an `xml:`-prefixed attribute or
//!   element is set on a result node. Our model binds those nodes to the doc's
//!   hidden `xml_ns`, so the line fires iff some node is bound to it.
//! * nodes (debugXML.c `xmlCtxtDumpOneNode`): `ELEMENT [prefix:]name` (prefix
//!   only when `node->ns != NULL && node->ns->prefix != NULL`), `TEXT[ no
//!   enc][ interned]`, `CDATA_SECTION` (NO interned flag — its case has no dict
//!   check), `ENTITY_REF(name)` (raw name; result docs have no entity table so
//!   `xmlGetDocEntity` is NULL → name line only, no content/entity dump),
//!   `PI <name>`, `COMMENT`. A `content=` line (dump_string) follows for
//!   non-ELEMENT, non-ENTITY_REF nodes whose content is non-NULL.
//! * attributes (debugXML.c `xmlCtxtDumpAttr`): `ATTRIBUTE <local name>` then
//!   its TEXT child (libxml2 models the value as a text-node child; our tree
//!   keeps the value in the attribute node, so the TEXT child is synthesized)
//!   then the generic check.
//! * namespace decls (`xmlCtxtDumpNamespace`): `namespace <prefix> href=` /
//!   `default namespace href=` + dump_string(href), dumped BEFORE the attrs.
//! * DTD (`xmlCtxtDumpDtdNode`): `DTD(<name>)` + `, PUBLIC <raw>` + `, SYSTEM
//!   <raw>` — PUBLIC/SYSTEM are RAW (`%s`), not dump_string.
//! * indent (`xmlCtxtDumpSpaces`): 2 spaces × depth; depth >= 50 → 100 spaces.
//! * dump_string (`xmlCtxtDumpString`, debugXML.c:417-439): NULL → `(NULL)`;
//!   loop i < 40 over BYTES — 0 → stop (no `...`), IS_BLANK_CH (chvalid.h:88-90:
//!   0x20, 0x09..=0x0A, 0x0D) → ' ', >= 0x80 → `#%X` UPPERCASE, else raw byte;
//!   after 40 bytes → `...`.
//!
//! The ` compact` flag (debugXML.c:912, `node->content == &node->properties`)
//! is the SAX2 empty-text sentinel (SAX2.c:1812) — result trees are built by
//! xslt's own node creation, never SAX, so it never appears; not modeled.

use crate::tree::{Document, NodeId, NodeKind};

/// The head facts libxslt fills into the result document at transform time that
/// our [`Document`] does not carry. See the module doc for each line's source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DumpHead<'a> {
    /// `res->type == XML_HTML_DOCUMENT_NODE` — explicit `method="html"` or the
    /// implicit retype (transform.c:6118). Head line `HTML DOCUMENT`.
    pub html: bool,
    /// `res->version`. xml/text: `xmlNewDoc(style->version)` — the raw
    /// `xsl:output/@version`, defaulting to "1.0" (xmlNewDoc's NULL arm). html:
    /// `htmlNewDoc` leaves it NULL → no line. The implicit-html retype keeps the
    /// version `xmlNewDoc` set (the doc was created as XML first).
    pub version: Option<&'a str>,
    /// `res->encoding` — set only when `xsl:output/@encoding` is given
    /// (transform.c:5997-5998).
    pub encoding: Option<&'a str>,
    /// The DTD child the result document carries (`htmlNewDoc`'s intSubset, or
    /// the xml doctype attach transform.c:6137-6160). `None` = no DTD node.
    pub dtd: Option<DumpDtd<'a>>,
}

/// A result document's DTD child: `DTD(<name>)` + optional `, PUBLIC <public>`
/// + `, SYSTEM <system>` (PUBLIC/SYSTEM raw).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DumpDtd<'a> {
    /// `dtd->name` — "html" for an html doc, the result root's local name for
    /// the xml doctype attach. Never NULL in a result doc.
    pub name: &'a str,
    /// `dtd->ExternalID` (raw in the dump).
    pub public: Option<&'a str>,
    /// `dtd->SystemID` (raw in the dump).
    pub system: Option<&'a str>,
}

/// Render `doc` the way `xmlDebugDumpDocument(stdout, doc)` would. Returns the
/// full dump text (the caller writes it to stdout — with `--debug` it REPLACES
/// the serialized result).
pub fn dump_document(doc: &Document, head: &DumpHead) -> String {
    let mut d = Dumper {
        doc,
        out: String::new(),
        dict_set: false,
    };
    d.head(head);
    // The DTD node is doc->children[0] (htmlNewDoc links it, or the xml
    // doctype attach prepends it) — dumped FIRST at depth 1, and its generic
    // check sets the dict (closing the dict-NULL window before any element).
    if let Some(dtd) = &head.dtd {
        d.dump_dtd(dtd, 1);
    }
    for &child in doc.children(doc.root()) {
        d.dump_node(child, 1);
    }
    d.out
}

struct Dumper<'a> {
    doc: &'a Document,
    out: String,
    /// `ctxt->dict != NULL` — set by the first generic node check.
    dict_set: bool,
}

impl<'a> Dumper<'a> {
    /// xmlCtxtDumpDocumentHead (debugXML.c:1169-1199) + xmlCtxtDumpDocHead
    /// (:1093). `name=`/`URL=` are skipped: a result doc's `doc->name` and
    /// `doc->URL` are always NULL.
    fn head(&mut self, head: &DumpHead) {
        if head.html {
            self.out.push_str("HTML DOCUMENT\n");
        } else {
            self.out.push_str("DOCUMENT\n");
        }
        if let Some(version) = head.version {
            self.out.push_str("version=");
            self.dump_string(version);
            self.out.push('\n');
        }
        if let Some(encoding) = head.encoding {
            self.out.push_str("encoding=");
            self.dump_string(encoding);
            self.out.push('\n');
        }
        // standalone is ALWAYS true for a result doc: xmlNewDoc sets
        // doc->standalone = -1 and htmlNewDoc sets 1 — both truthy.
        self.out.push_str("standalone=true\n");
        // oldNs (:1197): the xml namespace line, iff an xml:-bound node exists.
        if let Some(xml_ns) = self.doc.xml_ns {
            if self.doc.nodes.iter().any(|n| n.ns == Some(xml_ns)) {
                let href = self.doc.get(xml_ns).value.as_deref().unwrap_or("");
                self.out.push_str("namespace xml href=");
                self.dump_string(href);
                self.out.push('\n');
            }
        }
    }

    /// xmlCtxtDumpDtdNode (debugXML.c:442-474). PUBLIC/SYSTEM are RAW (%s).
    fn dump_dtd(&mut self, dtd: &DumpDtd, depth: usize) {
        self.spaces(depth);
        self.out.push_str("DTD(");
        self.out.push_str(dtd.name);
        self.out.push(')');
        if let Some(public) = dtd.public {
            self.out.push_str(", PUBLIC ");
            self.out.push_str(public);
        }
        if let Some(system) = dtd.system {
            self.out.push_str(", SYSTEM ");
            self.out.push_str(system);
        }
        self.out.push('\n');
        // The DTD's generic check sets the dict (xmlCtxtGenericNodeCheck).
        self.generic_check();
    }

    /// xmlCtxtDumpNode (debugXML.c:1064-1082) with a list of what is left instead of recursion:
    /// a deep tree must not use up the stack.
    fn dump_node(&mut self, id: NodeId, depth: usize) {
        let mut left = vec![(id, depth)];
        while let Some((id, depth)) = left.pop() {
            self.dump_one_node(id, depth);
            // Never into an ENTITY_REF.
            if self.doc.get(id).kind != NodeKind::EntityRef {
                let children = self.doc.children(id).iter().rev();
                left.extend(children.map(|&child| (child, depth + 1)));
            }
        }
    }

    /// xmlCtxtDumpOneNode (debugXML.c:874-1052).
    fn dump_one_node(&mut self, id: NodeId, depth: usize) {
        // `self.doc` is a Copy shared ref — copying it decouples the node's
        // lifetime ('a) from the &mut self borrows below.
        let doc = self.doc;
        let n = doc.get(id);
        let kind = n.kind;
        let name = n.name.as_str();
        let value = n.value.as_deref();
        let ns = n.ns;
        let noenc = n.noenc;
        let cdata = n.cdata;
        let interned = n.interned;
        let ns_prefix = ns.map(|ns_id| doc.get(ns_id).name.as_str());
        let attrs = doc.attributes(id).to_vec();
        let ns_defs = doc.namespace_declarations(id).to_vec();

        match kind {
            NodeKind::Element => {
                self.spaces(depth);
                self.out.push_str("ELEMENT ");
                // prefix only when node->ns != NULL && node->ns->prefix != NULL
                if let Some(prefix) = ns_prefix {
                    if !prefix.is_empty() {
                        self.dump_string(prefix);
                        self.out.push(':');
                    }
                }
                self.dump_string(name);
                self.out.push('\n');
                // sub-block at depth+1: namespace decls, THEN attrs (an element
                // has no content line).
                for ns_id in ns_defs {
                    self.dump_namespace(ns_id, depth + 1);
                }
                for attr in attrs {
                    self.dump_attr(attr, depth + 1);
                }
                self.generic_check();
            }
            NodeKind::Text if cdata => {
                // CDATA_SECTION carries NO dict flag (its case has none).
                self.spaces(depth);
                self.out.push_str("CDATA_SECTION\n");
                self.content_line(value, depth);
                self.generic_check();
            }
            NodeKind::Text => {
                self.spaces(depth);
                self.out.push_str("TEXT");
                if noenc {
                    self.out.push_str(" no enc");
                }
                // DUMP_TEXT_TYPE is always set by xmlDebugDumpDocument.
                if self.dict_set && interned {
                    self.out.push_str(" interned\n");
                } else {
                    self.out.push('\n');
                }
                self.content_line(value, depth);
                self.generic_check();
            }
            NodeKind::EntityRef => {
                // Raw name (fprintf %s). A result doc has no entity table, so
                // xmlGetDocEntity is NULL → no content/entity dump; the node is
                // not recursed into (xmlCtxtDumpNode skips ENTITY_REF).
                self.spaces(depth);
                self.out.push_str("ENTITY_REF(");
                self.out.push_str(name);
                self.out.push_str(")\n");
                self.generic_check();
            }
            NodeKind::Pi => {
                self.spaces(depth);
                self.out.push_str("PI ");
                self.out.push_str(name);
                self.out.push('\n');
                self.content_line(value, depth);
                self.generic_check();
            }
            NodeKind::Comment => {
                self.spaces(depth);
                self.out.push_str("COMMENT\n");
                self.content_line(value, depth);
                self.generic_check();
            }
            // Root is the document node, Attribute hangs off `attrs`, Namespace
            // off `ns_defs` — none can appear in a children walk, so the C's
            // "Error, ... found here" arms never fire for a result tree.
            NodeKind::Root | NodeKind::Attribute | NodeKind::Namespace => {}
        }
    }

    /// The `content=` line (debugXML.c:1024-1032), at depth+1, only when the
    /// content is non-NULL.
    fn content_line(&mut self, value: Option<&str>, depth: usize) {
        if let Some(value) = value {
            self.spaces(depth + 1);
            self.out.push_str("content=");
            self.dump_string(value);
            self.out.push('\n');
        }
    }

    /// xmlCtxtDumpAttr (debugXML.c:819-856). libxml2 models the attribute value
    /// as a TEXT-node child; our tree keeps it in the attribute node, so the
    /// child is synthesized (TEXT line + content line, at depth+1 / depth+2).
    /// The generic check runs AFTER the children — that is what opens the
    /// dict-NULL window for the FIRST attribute's text.
    fn dump_attr(&mut self, id: NodeId, depth: usize) {
        let doc = self.doc;
        let n = doc.get(id);
        let name = n.name.as_str();
        let value = n.value.as_deref();
        let interned = n.interned;
        self.spaces(depth);
        self.out.push_str("ATTRIBUTE ");
        self.dump_string(name);
        self.out.push('\n');
        if let Some(value) = value {
            self.spaces(depth + 1);
            self.out.push_str("TEXT");
            // An attribute's text is never ` no enc` in our model (the
            // xsl:attribute do-escape corner, attributes.c:1054, is not tracked).
            if self.dict_set && interned {
                self.out.push_str(" interned\n");
            } else {
                self.out.push('\n');
            }
            self.spaces(depth + 2);
            self.out.push_str("content=");
            self.dump_string(value);
            self.out.push('\n');
        }
        self.generic_check();
    }

    /// xmlCtxtDumpNamespace (debugXML.c:712-748). The prefix is RAW (%s); the
    /// href goes through dump_string. href == NULL prints an ERROR line instead
    /// (unreachable — our namespace nodes always carry an href).
    fn dump_namespace(&mut self, id: NodeId, depth: usize) {
        let doc = self.doc;
        let n = doc.get(id);
        let prefix = n.name.as_str();
        if let Some(href) = n.value.as_deref() {
            self.spaces(depth);
            if prefix.is_empty() {
                self.out.push_str("default namespace href=");
            } else {
                self.out.push_str("namespace ");
                self.out.push_str(prefix);
                self.out.push_str(" href=");
            }
            self.dump_string(href);
            self.out.push('\n');
        }
    }

    /// xmlCtxtDumpSpaces (debugXML.c:136-147): 2 spaces × depth; depth >= 50 →
    /// 100 spaces; depth 0 → nothing.
    fn spaces(&mut self, depth: usize) {
        if depth == 0 {
            return;
        }
        let n = if depth < 50 { 2 * depth } else { 100 };
        for _ in 0..n {
            self.out.push(' ');
        }
    }

    /// xmlCtxtDumpString (debugXML.c:417-439). NULL is handled by the callers
    /// (the C's `(NULL)` arm is unreachable here — every dumped string is gated
    /// non-NULL).
    fn dump_string(&mut self, s: &str) {
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        let bytes = s.as_bytes();
        let mut i = 0;
        while i < 40 {
            if i >= bytes.len() {
                // The C string's NUL terminator — xmlCtxtDumpString returns.
                return;
            }
            let b = bytes[i];
            if b == 0 {
                // Embedded NUL — same as the terminator: stop, no "...".
                return;
            }
            if is_blank_ch(b) {
                self.out.push(' ');
            } else if b >= 0x80 {
                // "#%X" — C's %X prints no leading zero, but every byte >= 0x80
                // is two hex digits, so this matches exactly.
                self.out.push('#');
                self.out.push(HEX[(b >> 4) as usize] as char);
                self.out.push(HEX[(b & 0x0F) as usize] as char);
            } else {
                // Raw byte (b < 0x80 → ASCII).
                self.out.push(b as char);
            }
            i += 1;
        }
        self.out.push_str("...");
    }

    /// xmlCtxtGenericNodeCheck (debugXML.c:270-272): the FIRST check sets
    /// `ctxt->dict` from the node's doc dict. Result docs always carry a dict,
    /// so after the first check the dict is set. (The check's other arms print
    /// ERROR lines only on violations, which a well-formed result tree never has.)
    fn generic_check(&mut self) {
        self.dict_set = true;
    }
}

/// chvalid.h:88-90 `xmlIsBlank_ch` (parserInternals.h `IS_BLANK_CH`):
/// 0x20, 0x09..=0x0A, 0x0D. (0x0B/0x0C are NOT blank.)
fn is_blank_ch(b: u8) -> bool {
    b == 0x20 || (0x09..=0x0A).contains(&b) || b == 0x0D
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head() -> DumpHead<'static> {
        DumpHead {
            html: false,
            version: Some("1.0"),
            encoding: None,
            dtd: None,
        }
    }

    fn dump(doc: &Document, head: &DumpHead) -> String {
        dump_document(doc, head)
    }

    #[test]
    fn a_deep_tree_is_dumped_on_a_small_stack() {
        let work = || {
            let mut doc = Document::new();
            let mut at = doc.root();
            for _ in 0..20_000 {
                at = doc.new_element(at, "e");
            }
            dump(&doc, &head()).matches("ELEMENT e").count()
        };
        let thread = std::thread::Builder::new().stack_size(256 * 1024);
        assert_eq!(thread.spawn(work).unwrap().join().unwrap(), 20_000);
    }

    #[test]
    fn empty_result_head_only() {
        let doc = Document::new();
        // probe `empty-result`: head lines, nothing else.
        assert_eq!(
            dump(&doc, &head()),
            "DOCUMENT\nversion=1.0\nstandalone=true\n"
        );
    }

    #[test]
    fn html_head_has_no_version() {
        let doc = Document::new();
        let h = DumpHead {
            html: true,
            version: None,
            encoding: None,
            dtd: None,
        };
        // probe `method-html-doc` head: no version line.
        assert_eq!(dump(&doc, &h), "HTML DOCUMENT\nstandalone=true\n");
    }

    #[test]
    fn encoding_line_after_version() {
        let doc = Document::new();
        let h = DumpHead {
            encoding: Some("UTF-8"),
            ..head()
        };
        // probe `output-encoding`: version=1.0 then encoding=UTF-8.
        assert_eq!(
            dump(&doc, &h),
            "DOCUMENT\nversion=1.0\nencoding=UTF-8\nstandalone=true\n"
        );
    }

    #[test]
    fn element_text_and_content() {
        let mut doc = Document::new();
        let out = doc.new_element(doc.root(), "out");
        doc.push_text_result(out, "t", false, false, true);
        // probe `text-1`: ELEMENT out / TEXT interned / content=t.
        assert_eq!(
            dump(&doc, &head()),
            "DOCUMENT\nversion=1.0\nstandalone=true\n  ELEMENT out\n    TEXT interned\n      content=t\n"
        );
    }

    #[test]
    fn attr_dict_window_first_attr_not_interned() {
        let mut doc = Document::new();
        let out = doc.new_element(doc.root(), "out");
        let a = doc.set_attribute(out, "a", "1");
        let b = doc.set_attribute(out, "b", "two");
        doc.nodes[a.node as usize].interned = true;
        doc.nodes[b.node as usize].interned = true;
        // probe `attr-1-and-two`: first attr's TEXT is NOT interned (dict-NULL
        // window), the second IS.
        assert_eq!(
            dump(&doc, &head()),
            "DOCUMENT\nversion=1.0\nstandalone=true\n  ELEMENT out\n    ATTRIBUTE a\n      TEXT\n        content=1\n    ATTRIBUTE b\n      TEXT interned\n        content=two\n"
        );
    }

    #[test]
    fn first_child_text_not_interned() {
        let mut doc = Document::new();
        doc.push_text_result(doc.root(), "hi", false, false, true);
        let out = doc.new_element(doc.root(), "out");
        doc.push_text_result(out, "yo", false, false, true);
        // probe `first-child-text-attr`: the leading TEXT (first dumped node)
        // is NOT interned; everything after the first generic check is.
        assert_eq!(
            dump(&doc, &head()),
            "DOCUMENT\nversion=1.0\nstandalone=true\n  TEXT\n    content=hi\n  ELEMENT out\n    TEXT interned\n      content=yo\n"
        );
    }

    #[test]
    fn noenc_text() {
        let mut doc = Document::new();
        let out = doc.new_element(doc.root(), "out");
        doc.push_text_result(out, "ab", true, false, false);
        // probe `noenc-merge`: "TEXT no enc".
        assert_eq!(
            dump(&doc, &head()),
            "DOCUMENT\nversion=1.0\nstandalone=true\n  ELEMENT out\n    TEXT no enc\n      content=ab\n"
        );
    }

    #[test]
    fn cdata_section_no_interned_flag() {
        let mut doc = Document::new();
        let out = doc.new_element(doc.root(), "out");
        let p = doc.new_element(out, "p");
        doc.push_text_result(p, "t", false, true, false);
        // probe `cdata-sections`: CDATA_SECTION (no flag) + content=t.
        assert_eq!(
            dump(&doc, &head()),
            "DOCUMENT\nversion=1.0\nstandalone=true\n  ELEMENT out\n    ELEMENT p\n      CDATA_SECTION\n        content=t\n"
        );
    }

    #[test]
    fn comment_pi_entity_ref() {
        let mut doc = Document::new();
        let out = doc.new_element(doc.root(), "out");
        doc.push_comment(out, "c");
        doc.push_pi(out, "pi", Some("dat"));
        doc.push_entity_ref(out, "ent");
        let h = head();
        let s = dump(&doc, &h);
        assert!(s.contains("    COMMENT\n      content=c\n"), "{s}");
        assert!(s.contains("    PI pi\n      content=dat\n"), "{s}");
        // ENTITY_REF: raw name, no content line.
        assert!(s.contains("    ENTITY_REF(ent)\n"), "{s}");
    }

    #[test]
    fn empty_pi_and_comment_have_no_content() {
        let mut doc = Document::new();
        let out = doc.new_element(doc.root(), "out");
        doc.push_pi(out, "pi", None);
        doc.push_comment_opt(out, None);
        let s = dump(&doc, &head());
        // probe `empty-pi` / `empty-comment`: bare lines, no content=.
        assert!(s.contains("    PI pi\n"), "{s}");
        assert!(s.contains("    COMMENT\n"), "{s}");
        assert!(!s.contains("content="), "{s}");
    }

    #[test]
    fn namespace_decls_before_attrs() {
        let mut doc = Document::new();
        let out = doc.new_element(doc.root(), "out");
        let n = doc.add_namespace(out, "n", "urn:x");
        let a = doc.set_ns_attribute(out, "a", "v", Some(n));
        doc.nodes[a.node as usize].interned = true;
        // probe `prefixed-attr`: namespace line, then ATTRIBUTE (local name).
        assert_eq!(
            dump(&doc, &head()),
            "DOCUMENT\nversion=1.0\nstandalone=true\n  ELEMENT out\n    namespace n href=urn:x\n    ATTRIBUTE a\n      TEXT\n        content=v\n"
        );
    }

    #[test]
    fn default_namespace_line() {
        let mut doc = Document::new();
        let o = doc.new_element(doc.root(), "o");
        let d = doc.add_namespace(o, "", "urn:d");
        let i = doc.new_element(o, "i");
        doc.set_namespace(i, Some(d));
        // probe `default-ns`: "default namespace href=urn:d", child "ELEMENT i".
        let s = dump(&doc, &head());
        assert!(s.contains("    default namespace href=urn:d\n"), "{s}");
        assert!(s.contains("    ELEMENT i\n"), "{s}");
    }

    #[test]
    fn prefixed_element_name() {
        let mut doc = Document::new();
        let out = doc.new_element(doc.root(), "out");
        let n = doc.add_namespace(out, "n", "urn:x");
        let i = doc.new_element(out, "i");
        doc.set_namespace(i, Some(n));
        // ELEMENT n:i (prefix from the ns binding).
        let s = dump(&doc, &head());
        assert!(s.contains("    ELEMENT n:i\n"), "{s}");
    }

    #[test]
    fn old_ns_line_when_xml_attr_present() {
        let mut doc = Document::new();
        let out = doc.new_element(doc.root(), "out");
        let xml_ns = doc.xml_namespace();
        let a = doc.set_ns_attribute(out, "space", "preserve", Some(xml_ns));
        doc.nodes[a.node as usize].interned = true;
        // probe `xmlspace-literal`: the head gains the oldNs line; the attr is
        // dumped by LOCAL name ("space"), not interned (first-attr window).
        let s = dump(&doc, &head());
        assert!(
            s.starts_with("DOCUMENT\nversion=1.0\nstandalone=true\nnamespace xml href=http://www.w3.org/XML/1998/namespace\n"),
            "{s}"
        );
        assert!(
            s.contains("    ATTRIBUTE space\n      TEXT\n        content=preserve\n"),
            "{s}"
        );
    }

    #[test]
    fn no_old_ns_line_without_xml_attr() {
        let mut doc = Document::new();
        let out = doc.new_element(doc.root(), "out");
        doc.push_text_result(out, "t", false, false, true);
        // probe `plain-baseline`: no namespace line.
        let s = dump(&doc, &head());
        assert!(!s.contains("namespace xml"), "{s}");
    }

    #[test]
    fn dtd_line_raw_ids() {
        let mut doc = Document::new();
        let html = doc.new_element(doc.root(), "html");
        let body = doc.new_element(html, "body");
        doc.push_text_result(body, "t", false, false, true);
        let h = DumpHead {
            html: true,
            version: None,
            encoding: None,
            dtd: Some(DumpDtd {
                name: "html",
                public: Some("-//W3C//DTD HTML 4.0 Transitional//EN"),
                system: Some("http://www.w3.org/TR/REC-html40/loose.dtd"),
            }),
        };
        // probe `html-version`: DTD line at depth 1, before ELEMENT html.
        let s = dump(&doc, &h);
        assert_eq!(
            s,
            "HTML DOCUMENT\nstandalone=true\n  DTD(html), PUBLIC -//W3C//DTD HTML 4.0 Transitional//EN, SYSTEM http://www.w3.org/TR/REC-html40/loose.dtd\n  ELEMENT html\n    ELEMENT body\n      TEXT interned\n        content=t\n"
        );
    }

    #[test]
    fn dump_string_blank_and_high_bytes() {
        let mut doc = Document::new();
        let out = doc.new_element(doc.root(), "out");
        // space/tab/LF/CR → ' '; 0x0B/0x0C are NOT blank (raw); >= 0x80 → #%X.
        doc.push_text_result(out, "a b\tc\nd\re\u{0b}f\u{80}g", false, false, false);
        let s = dump(&doc, &head());
        // blanks → single spaces; 0x0B is NOT blank (raw); U+0080 = bytes
        // C2 80 → "#C2#80".
        assert!(
            s.contains("      content=a b c d e\u{b}f#C2#80g\n"),
            "{s:?}"
        );
    }

    #[test]
    fn dump_string_truncates_at_40() {
        let mut doc = Document::new();
        let out = doc.new_element(doc.root(), "out");
        let long: String = "x".repeat(45);
        doc.push_text_result(out, &long, false, false, false);
        let s = dump(&doc, &head());
        // 40 x's then "..." — the 41st byte is never processed.
        assert!(
            s.contains(&format!("      content={}...\n", "x".repeat(40))),
            "{s:?}"
        );
        assert!(!s.contains(&"x".repeat(41)), "{s:?}");
    }

    #[test]
    fn dump_string_stops_at_nul() {
        let mut doc = Document::new();
        let out = doc.new_element(doc.root(), "out");
        doc.push_text_result(out, "ab\0cd", false, false, false);
        let s = dump(&doc, &head());
        // NUL stops the loop — no "...", nothing after it.
        assert!(s.contains("      content=ab\n"), "{s:?}");
        assert!(!s.contains("cd"), "{s:?}");
        assert!(!s.contains("..."), "{s:?}");
    }

    #[test]
    fn indent_depth_and_cap() {
        let mut doc = Document::new();
        // Build a 51-deep element chain; the innermost line is at depth 51 →
        // 100 spaces (depth >= 50 cap).
        let mut cur = doc.root();
        for _ in 0..51 {
            let e = doc.new_element(cur, "e");
            cur = e;
        }
        let s = dump(&doc, &head());
        // depth 1 → 2 spaces ... depth 50 → 100 spaces, depth 51 → 100 spaces.
        let line50 = " ".repeat(100);
        let line51 = " ".repeat(100);
        assert!(s.contains(&format!("\n{}ELEMENT e\n", line50)), "{s:?}");
        assert!(s.contains(&format!("\n{}ELEMENT e\n", line51)), "{s:?}");
        // depth 1 is 2 spaces.
        assert!(s.contains("\n  ELEMENT e\n"), "{s:?}");
    }

    #[test]
    fn spaces_helper_cap() {
        let mut d = Dumper {
            doc: &Document::new(),
            out: String::new(),
            dict_set: false,
        };
        d.spaces(0);
        assert_eq!(d.out, "");
        d.spaces(1);
        assert_eq!(d.out, "  ");
        d.out.clear();
        d.spaces(49);
        assert_eq!(d.out.len(), 98);
        d.out.clear();
        d.spaces(50);
        assert_eq!(d.out.len(), 100);
        d.out.clear();
        d.spaces(200);
        assert_eq!(d.out.len(), 100);
    }

    #[test]
    fn is_blank_ch_set() {
        assert!(is_blank_ch(0x20));
        assert!(is_blank_ch(0x09));
        assert!(is_blank_ch(0x0A));
        assert!(is_blank_ch(0x0D));
        assert!(!is_blank_ch(0x0B));
        assert!(!is_blank_ch(0x0C));
        assert!(!is_blank_ch(0x00));
        assert!(!is_blank_ch(0x41));
    }

    #[test]
    fn attribute_without_value_has_no_text_child() {
        let mut doc = Document::new();
        let out = doc.new_element(doc.root(), "out");
        // set_attribute_opt(None) — libxml2's attribute with NO text child
        // (SAX2.c:1352-1357); the dump prints the ATTRIBUTE line only.
        doc.set_attribute_opt(out, "foo", None);
        let s = dump(&doc, &head());
        assert!(s.contains("    ATTRIBUTE foo\n"), "{s}");
        assert!(!s.contains("content="), "{s}");
    }
}
