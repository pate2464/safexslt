//! XML serializer — byte-for-byte port of libxslt's `method="xml"`
//! result-saving path.
//!
//! HTML, XHTML and text output are in the submodules. Two sources are combined for XML:
//!
//! * **`xsltSaveResultTo`** (libxslt/xsltutils.c:1563, XML branch at :1656):
//!   writes the declaration line itself — version from the RESULT document
//!   (libxslt creates it with `xmlNewDoc(style->version)`, transform.c:3713,
//!   so the declaration carries the STYLESHEET's version), `encoding=` from
//!   `xsl:output`, `standalone=` — then dumps every top-level child with
//!   `xmlNodeDumpOutput(buf, result, child, 0, indent == 1, encoding)` and
//!   appends a trailing `\n` gated on `indent` (libxslt's default is -1,
//!   truthy; `indent="no"` suppresses it). A top-level
//!   comment with a following sibling also gets a `\n`, gated the same way
//!   (xsltutils.c:1711-1714). An empty result writes NOTHING — not even the
//!   declaration (xsltutils.c:1573-1576).
//! * **`xmlNodeDumpOutputInternal`** (libxml2 2.11.9 xmlsave.c:808): the node dump. This port
//!   covers `format == 0` (libxslt's default: no indentation) and `format == 1` (node
//!   indentation), and the node kinds our tree has. `format == 2` is
//!   unreachable from libxslt (it passes `(indent == 1)`, xsltutils.c:1709).
//!
//! Output-encoding transcoding happens OUTSIDE the dump: the functions
//! below always produce UTF-8 and [`transcode_output`] converts the finished
//! bytes, the way libxslt fills an `xmlOutputBufferCreate*` buffer through
//! `xmlCharEncOutput`.
//!
//! The DOCTYPE — libxslt attaches an internal-subset DTD node to the
//! RESULT document in `xsltApplyStylesheetInternal`'s post-processing
//! (transform.c:6137-6160) and dumps it as the first child:
//!
//! * It is written ONLY when the output type is XML (the `method="text"` branch
//!   never sees it, checked against the real one) AND at least one of `doctype-public` /
//!   `doctype-system` is SET — an empty string counts, only an
//!   absent attribute is NULL.
//! * AND the result has an ELEMENT root — `xmlDocGetRootElement` (transform.c:
//!   6087) guards the whole block, so a text-only result keeps its declaration
//!   and gets no DOCTYPE.
//! * The name is the root's qualified name (prefixed QName when the root carries
//!   a prefix, else its stored name — transform.c:6089-6094).
//! * `xmlDtdDumpOutput` (2.11.9 xmlsave.c:666) reduces to the bare form here:
//!   `xmlCreateIntSubset` memsets the DTD, so its declaration tables are all
//!   NULL and the `[\n … ]>` internal-subset body is never reached (:686-691).
//!   The ids go through `xmlBufWriteQuotedString` — quoted only, never escaped,
//!   non-ASCII raw; a PUBLIC id with no system id writes
//!   `""` (:677-681).
//! * The newline after it is gated on `indent` like the comment-sibling one
//!   (xsltutils.c:1711 `child->type == XML_DTD_NODE`; probe D5 "no", D1/D6 yes).
//!
//! Indentation (format=1, xmlsave.c:854-1067) — oracle-probed:
//!
//! * The indent unit is `xmlTreeIndentString` = `"  "` (2 spaces, 2.11.9
//!   globals.c:384) and the depth cap is `MAX_INDENT`/`indent_size` = 30
//!   levels (60 spaces); `xmlIndentTreeOutput` is 1 for xsltproc
//!   (never changed), so every gate reduces to `format == 1`.
//! * format=1 is passed ONLY when `style->indent == 1` — an explicit
//!   `indent="yes"` (xsltutils.c:1709 `(indent == 1)`). The DEFAULT -1 is
//!   truthy for the trailing/comment newlines (:1711/1717) but NOT for the
//!   dump format, so a stylesheet without `indent="yes"` stays flat (probe
//!   T8).
//! * An element whose DIRECT child list contains a TEXT node is dumped
//!   UNFORMATTED — its whole subtree goes flat (:902-914 `unformattedNode`,
//!   restored at its closing tag :1061-1064). Whitespace text counts (probe
//!   T3: pretty-printed input stays flat under indent="yes").
//! * No newline is written after a TOP-LEVEL child (each is the `root` of its
//!   own dump call — the walk returns at `cur == root`, :1026-1027), so top-
//!   level siblings concatenate: `<a/><b/>`.
//!
//! Escaping:
//!
//! * **Text**: `xmlEscapeContent` (xmlIO.c:3406) — `<` `>` `&` → entities,
//!   `\r` → `&#13;`; `\n`, `\t` and non-ASCII pass through as UTF-8.
//! * **Attributes**: `xmlBufAttrSerializeTxtContent` (xmlsave.c:1978) —
//!   `\n` → `&#10;`, `\r` → `&#13;`, `\t` → `&#9;`, `"` `<` `>` `&` →
//!   entities. The non-ASCII arm is gated on the RESULT document's encoding: libxslt sets
//!   `res->encoding` from `xsl:output/@encoding`
//!   (transform.c:5996-5998 — `xmlStrdup`, so an EMPTY name counts as set),
//!   and the hex-ref arm runs only when `doc->encoding == NULL`
//!   (2.11.9 xmlsave.c:2029-2030). Without `xsl:output/@encoding` (the gate
//!   holds — probed: no `encoding=` in the declaration even when the input
//!   declared UTF-8/ISO-8859-1): a valid multi-byte UTF-8 sequence becomes an
//!   UPPERCASE, unpadded hex char ref (`&#xE9;`, probe: `attr="café"` →
//!   `caf&#xE9;`); a malformed sequence or a non-IS_CHAR code point becomes
//!   per-byte hex refs (unreachable for parsed documents — the parser rejects
//!   noncharacters — but ported faithfully). With an encoding SET the bytes
//!   pass through raw and [`transcode_output`] encodes them (probes A2-A14:
//!   UTF-8/empty/bogus names raw; us-ascii + é → `caf&#233;`).
//! * **Namespace hrefs**: `xmlBufWriteQuotedString` (buf.c:878) — `"`-quoted;
//!   `'`-quoted when the href contains a `'` but no `"`; `"`-quoted with
//!   `&quot;` escapes when it contains BOTH. `&` is NOT escaped.
//!
//! Names: an element/attribute bound to a namespace stores its LOCAL name and
//! the serializer re-adds the prefix from the binding (xmlsave.c:872-876,
//! :732-736); the `xml` prefix is bound to the hidden namespace node and is
//! never serialized as a declaration (xmlsave.c:594). An undefined prefix
//! stores the full qualified name with no binding and is dumped verbatim.
//!
//! Disable-output-escaping: libxslt marks such text nodes with the
//! `xmlStringTextNoenc` name pointer (transform.c:941) and the text dump skips
//! escaping for them (oracle 2.11.9 xmlsave.c:927-938). The tree carries that
//! marker as [`crate::tree::Node::noenc`] and the Text arm writes marked text
//! raw. Attribute values are ALWAYS escaped — `xmlAttrSerializeContent` never
//! checks the marker (2.11.9 xmlsave.c:392-415).

mod escape;
mod html;
mod html_elements;
mod raw_bytes;
mod xhtml;

use escape::*;
pub use html::*;
pub(crate) use html_elements::*;
pub use raw_bytes::*;
use xhtml::*;

use crate::parse::{decode, parser::is_char};
use crate::tree::{Document, NodeId, NodeKind};
// The XPath engine needs the SAME two prefixes (it counts the
// tree's raw bytes through [`safexslt_xpath::rawbytes::string_length`]), so the
// constants live there and are aliased here — one source, no drift.
pub(crate) use safexslt_xpath::rawbytes::{KEEP_MARKER_PREFIX, MARKER_PREFIX};

/// Output settings mirroring the `xsl:output` fields libxslt's
/// `xsltSaveResultTo` reads (xsltutils.c:1588-1695).
#[derive(Debug, Clone)]
pub struct SaveOptions {
    /// The result document's version — `xmlNewDoc(style->version)`, i.e. the
    /// STYLESHEET's `version` attribute; "1.0" when the stylesheet carries
    /// none (libxslt defaults it).
    pub version: String,
    /// `xsl:output` encoding (`style->encoding`). This is the ONLY source of
    /// the declaration's `encoding=` attribute — written as-is — and it also
    /// selects the transcoding [`transcode_output`] applies to the finished
    /// bytes. When it is SET (an empty name counts — libxslt
    /// `xmlStrdup`s it into `res->encoding`, transform.c:5996-5998), attribute
    /// non-ASCII bytes pass through [`escape_attr`] verbatim instead of hex
    /// refs (the `doc->encoding == NULL` gate, 2.11.9 xmlsave.c:2029-2030).
    pub encoding: Option<String>,
    /// `xsl:output` standalone: libxslt's default is -1 (attribute omitted);
    /// 0 → `standalone="no"`, 1 → `standalone="yes"`.
    pub standalone: Option<bool>,
    /// `xsl:output` omit-xml-declaration = 1: no declaration line at all.
    pub omit_xml_declaration: bool,
    /// `indent != 0` (xsltutils.c:1711/1717): the trailing newline after the
    /// last child and the newline after a top-level comment with a following
    /// sibling. libxslt's default is -1 (truthy) and "yes" is 1; "no" is 0.
    /// The declaration's own `?>\n` is NOT gated (:1695).
    pub emit_newlines: bool,
    /// format=1 node indentation: xsltutils.c:1709 passes
    /// `(indent == 1)` to `xmlNodeDumpOutput`, so ONLY an explicit
    /// `indent="yes"` (`style->indent == 1`) indents — the default -1 is
    /// truthy for `emit_newlines` but NOT for the dump format.
    pub indent_format: bool,
    /// `xsl:output/@doctype-public` (`style->doctypePublic`). When
    /// EITHER id is set and the result has an element root, libxslt attaches an
    /// internal-subset DTD node to the RESULT document as its FIRST child
    /// (transform.c:6137-6160, the "hack" that keeps the DTD ahead of any
    /// leading comment) and the XML save path dumps it (xsltutils.c:1709 →
    /// xmlsave.c:666 `xmlDtdDumpOutput`).
    pub doctype_public: Option<String>,
    /// `xsl:output/@doctype-system` (`style->doctypeSystem`). Set
    /// WITHOUT a public id → `SYSTEM "…"`; WITH one → `PUBLIC "…" "…"` where a
    /// missing system id serializes as `""` (probes D3/F8: `xmlBufWriteQuotedString`
    /// gets NULL and writes an empty quoted string).
    pub doctype_system: Option<String>,
    /// Set for a document that a host program hands over. Its own DTD counts then, not the two ids above.
    pub host: Option<HostDocument>,
}

/// What the serializer has to know about a document of a host program besides its tree.
#[derive(Debug, Clone, Default)]
pub struct HostDocument {
    /// The internal subset (`doc->intSubset`).
    pub subset: Option<HtmlDoctype>,
    /// The text of each DTD among the children of the document, with the number of other children before it.
    pub doctypes: Vec<(usize, String)>,
    /// The encoding of the document (`doc->encoding`).
    pub encoding: Option<String>,
}

impl Default for SaveOptions {
    fn default() -> Self {
        SaveOptions {
            version: "1.0".to_string(),
            encoding: None,
            standalone: None,
            omit_xml_declaration: false,
            emit_newlines: true,
            indent_format: false,
            doctype_public: None,
            doctype_system: None,
            host: None,
        }
    }
}

/// Serialize `doc` exactly as `xsltSaveResultTo` writes an XML-method result:
/// declaration line, top-level children (document order), trailing newline
/// (gated on `indent != 0` — `emit_newlines`). An empty result (no children
/// under the root) produces ZERO bytes — libxslt returns before writing the
/// declaration (xsltutils.c:1573-1576).
pub fn serialize_document(doc: &Document, opts: &SaveOptions) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let children = doc.children(doc.root());
    if children.is_empty() {
        return out;
    }
    // The result document's encoding gate on attribute non-ASCII escaping — libxslt sets
    // `res->encoding` from `xsl:output/@encoding` (transform.c:5996-5998, xmlStrdup — an EMPTY name
    // counts as set), and xmlBufAttrSerializeTxtContent hex-references attribute non-ASCII ONLY
    // when `doc->encoding == NULL` (2.11.9 xmlsave.c:2029-2030). With an encoding set the bytes go
    // out raw UTF-8 and [`transcode_output`] encodes them afterwards.
    let attr_raw = match &opts.host {
        Some(host) => host.encoding.is_some(),
        None => opts.encoding.is_some(),
    };
    // The XHTML serialization path. `xmlNodeDumpOutput` (2.11.9
    // xmlsave.c:2278) asks `xmlGetIntSubset(doc)` for the result's internal
    // subset and runs `xhtmlNodeDumpOutput` when `xmlIsXHTML` accepts its ids.
    // The subset exists ONLY when the transform-time post-processing attached
    // one (transform.c:6137-6160), i.e. an element root AND at least one id —
    // exactly [`doctype_name`]'s gates. The charset written into the injected
    // `<meta>` is `ctxt->encoding`: `xsl:output/@encoding` verbatim, "UTF-8"
    // when there is none (`xmlNodeDumpOutput` :2291 substitutes it; probes
    // p70-p72 — `encoding=""` gives `charset=""`, `bogus-enc` gives
    // `charset=bogus-enc`).
    let own = match opts.host {
        Some(_) => None,
        None => doctype_name(
            doc,
            opts.doctype_public.as_deref(),
            opts.doctype_system.as_deref(),
        ),
    };
    let (public, system) = match &opts.host {
        Some(host) => {
            let subset = host.subset.as_ref();
            let system = subset.and_then(|dtd| dtd.system.as_deref());
            (subset.and_then(|dtd| dtd.public.as_deref()), system)
        }
        None if own.is_none() => (None, None),
        None => (
            opts.doctype_public.as_deref(),
            opts.doctype_system.as_deref(),
        ),
    };
    let xhtml = is_xhtml_ids(public, system).then(|| opts.encoding.as_deref().unwrap_or("UTF-8"));
    if !opts.omit_xml_declaration {
        write_declaration(opts, &mut out);
    }
    // The DOCTYPE line. libxslt attaches the DTD node to the result
    // document BEFORE saving (transform.c:6144-6158 puts it first, ahead of any
    // leading comment), so it dumps between the declaration and the first child.
    // It is written ONLY when the result has an ELEMENT root —
    // `xmlDocGetRootElement` (transform.c:6087) guards the whole block, so a
    // text/comment-only result keeps its declaration and gets no DOCTYPE.
    // The newline after it is gated on `indent` like the comment-
    // sibling one (xsltutils.c:1711 `child->type == XML_DTD_NODE`; probe D5
    // indent="no" suppresses it, D1/D6 keep it).
    if let Some(name) = &own {
        write_doctype(name, opts, &mut out);
        if opts.emit_newlines {
            out.push(b'\n');
        }
    }
    let doctypes = opts.host.iter().flat_map(|host| &host.doctypes);
    let write_doctypes = |place: usize, out: &mut Vec<u8>| {
        for (_, text) in doctypes.clone().filter(|(before, _)| *before == place) {
            push(out, text);
            if opts.emit_newlines {
                out.push(b'\n');
            }
        }
    };
    for (idx, &child) in children.iter().enumerate() {
        write_doctypes(idx, &mut out);
        // Each top-level child is the `root` of its own dump call
        // (xsltutils.c:1709 xmlNodeDumpOutput per child, level 0) — the walk
        // returns at `cur == root` (xmlsave.c:1026-1027), so no newline is
        // written after it (probe D1: `<a/><b/>` concatenates).
        dump_node(
            doc,
            child,
            child,
            0,
            opts.indent_format,
            attr_raw,
            xhtml,
            &mut out,
        );
        // xsltutils.c:1711-1714: `indent && (DTD || (comment && next))` — a
        // top-level comment with a following sibling gets a newline (probed:
        // `<!--before-->\n<root/><!--after-->\n`; indent="no" suppresses it,
        // probe r). A DTD of the host does too.
        if opts.emit_newlines
            && doc.get(child).kind == NodeKind::Comment
            && (idx + 1 < children.len() || doctypes.clone().any(|(before, _)| *before > idx))
        {
            out.push(b'\n');
        }
    }
    write_doctypes(children.len(), &mut out);
    // xsltutils.c:1717-1718: trailing newline (indent != 0 — indent="no"
    // suppresses it, probes E/r/u). The declaration's own `?>\n` (:1695) is
    // NOT gated.
    if opts.emit_newlines {
        out.push(b'\n');
    }
    collapse_raw_markers(&mut out);
    out
}

/// Port of the `method="text"` branch of `xsltSaveResultTo`
/// (xsltutils.c:1616-1655): a depth-first walk of the result's children that
/// writes EVERY TEXT node's content raw. No declaration, no escaping, no
/// indentation and NO trailing newline — the branch only calls
/// `xmlOutputBufferWriteString(buf, cur->content)` and flushes (:1623/:1655).
///
/// The walk is libxslt's iterative one (:1620-1654), not a clean recursion:
/// descend into the first child, else the next sibling, else climb until a
/// node with a next sibling is found. The climb stops at `style->doc` — the
/// STYLESHEET's document (:1645) — but the result document is fresh
/// (`xmlNewDoc`, transform.c:3713), so that check never fires here.
///
/// Only text nodes contribute: comments, PIs, namespace declarations and
/// attributes are skipped (attributes hang off `attrs`, not `children`).
/// Entities never appear — the parser expands them (NOENT), so libxslt's
/// "don't descend into entity children" guard (:1628-1634) is dead.
///
/// Like [`serialize_document`], the transcoding for `xsl:output/@encoding` is
/// applied to the returned bytes by [`transcode_output`] — libxslt's
/// text branch writes through the same encoder-backed buffer (probe p12:
/// `method="text" encoding="windows-1251"` emits cp1251 bytes, no declaration).
pub fn serialize_text(doc: &Document) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut cur: Option<NodeId> = doc.children(doc.root()).first().copied();
    while let Some(node) = cur {
        let kind = doc.get(node).kind;
        if kind == NodeKind::Text {
            // xsltutils.c:1622-1623 — raw content, no escaping, whatever the
            // disable-output-escaping marker says (that marker only affects
            // the XML dump).
            if let Some(content) = doc.get(node).value.clone() {
                push(&mut out, &content);
            }
        }
        // :1628-1635 — descend into the first child (the entity guard is dead:
        // our tree has no entity node kinds).
        if let Some(&first) = doc.children(node).first() {
            cur = Some(first);
            continue;
        }
        // :1636-1639 — otherwise the next sibling.
        if let Some(next) = doc.next_sibling(node) {
            cur = Some(next);
            continue;
        }
        // :1641-1653 — climb until a node with a next sibling; the loop ends
        // when the parent chain runs out (the result document has no sibling).
        let mut up = doc.parent(node);
        while let Some(parent) = up {
            match doc.next_sibling(parent) {
                Some(next) => {
                    up = Some(next);
                    break;
                }
                None => up = doc.parent(parent),
            }
        }
        cur = up;
    }
    collapse_raw_markers(&mut out);
    out
}

fn write_declaration(opts: &SaveOptions, out: &mut Vec<u8>) {
    push(out, "<?xml version=\"");
    push(out, &opts.version);
    push(out, "\"");
    if let Some(enc) = &opts.encoding {
        push(out, " encoding=\"");
        push(out, enc);
        push(out, "\"");
    }
    match opts.standalone {
        Some(false) => push(out, " standalone=\"no\""),
        Some(true) => push(out, " standalone=\"yes\""),
        None => {}
    }
    push(out, "?>\n");
}

fn push(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(s.as_bytes());
}

/// The DOCTYPE root name, or `None` when no DOCTYPE is written.
///
/// Two gates, both from `xsltApplyStylesheetInternal`'s post-processing:
///
/// * at least one of `doctype-public` / `doctype-system` must be SET
///   (transform.c:6140 `(doctypePublic != NULL) || (doctypeSystem != NULL)`) —
///   an EMPTY string counts as set (checked against the real one: `doctype-public=""` still emits
///   `PUBLIC "" "x.dtd"`), only an absent attribute is NULL;
/// * the result must have an ELEMENT root — `root = xmlDocGetRootElement(res)`
///   (:6087) returns the first element child and the whole block sits inside
///   `if (root != NULL)`, so a text-only result is skipped.
///
/// The name is the root's qualified name (transform.c:6089-6094: the prefixed
/// QName when the root carries a prefix, else its stored name) — probes D7
/// (`p:doc`), D8 (default namespace → `doc`), E13 (`DOC`).
///
/// `pub(crate)` with the ids as plain options — the `--debug`
/// dump road (pipeline.rs [`debug_dtd`]) reads the SAME dtd->name, so it shares
/// this computation instead of rebuilding the SaveOptions.
pub(crate) fn doctype_name(
    doc: &Document,
    public: Option<&str>,
    system: Option<&str>,
) -> Option<String> {
    if public.is_none() && system.is_none() {
        return None;
    }
    let root = doc
        .children(doc.root())
        .iter()
        .copied()
        .find(|&c| doc.get(c).kind == NodeKind::Element)?;
    let n = doc.get(root);
    match qname_prefix(doc, root) {
        Some(prefix) => Some(format!("{prefix}:{}", n.name)),
        None => Some(n.name.clone()),
    }
}

/// `xmlDtdDumpOutput` (2.11.9 xmlsave.c:666-712), reduced to the shape libxslt
/// can produce: `xmlCreateIntSubset` memsets the DTD, so entities / elements /
/// attributes / notations / pentities are all NULL and the internal-subset body
/// (`[\n … ]>`) is never reached (:686-691 writes the bare `>` and returns).
///
/// The PUBLIC arm writes the system id too, and a NULL one becomes `""`
/// (`xmlBufWriteQuotedString` on NULL). The ids are NOT escaped
/// and non-ASCII passes through as raw UTF-8 (probes F1/F4: `xmlBufWriteQuotedString`
/// only quotes).
fn write_doctype(name: &str, opts: &SaveOptions, out: &mut Vec<u8>) {
    push(out, "<!DOCTYPE ");
    push(out, name);
    if let Some(public) = &opts.doctype_public {
        push(out, " PUBLIC ");
        write_quoted(out, public);
        push(out, " ");
        write_quoted(out, opts.doctype_system.as_deref().unwrap_or(""));
    } else if let Some(system) = &opts.doctype_system {
        push(out, " SYSTEM ");
        write_quoted(out, system);
    }
    push(out, ">");
}

/// What a dump still has to write.
enum Step {
    /// A node at this level, with this format.
    Node(NodeId, usize, bool),
    /// The end tag of an element at this level, with the format of its content.
    End(NodeId, usize, bool),
    /// The line break behind a child.
    Newline,
}

/// Port of `xmlNodeDumpOutputInternal` (2.11.9 xmlsave.c:808) for
/// `format == 0` and `format == 1`. The steps left are in a list, because recursion would use up
/// the stack on a deep tree —
/// equivalent to libxml2's walk for a well-formed tree (the
/// "corrupted tree" fallback at :866 cannot trigger on our arena tree).
///
/// `root` is the node the dump call was started at (a top-level child);
/// `level` its depth (0 at the root, :2296 `ctxt.level = level`); `format`
/// is the format IN EFFECT for this node's subtree — an element with a TEXT
/// child switches it to false for its whole subtree (`unformattedNode`,
/// :902-914, restored after its closing tag :1061-1064 — modelled by the
/// caller, which gates its post-child newline on its own `format`).
/// `xmlIndentTreeOutput` is 1 for xsltproc (never changed), so every gate
/// reduces to `format`.
///
/// `attr_raw` — the result document's encoding is SET, so attribute
/// non-ASCII bytes pass through [`escape_attr`] verbatim.
#[allow(clippy::too_many_arguments)]
fn dump_node(
    doc: &Document,
    node: NodeId,
    root: NodeId,
    level: usize,
    format: bool,
    attr_raw: bool,
    xhtml: Option<&str>,
    out: &mut Vec<u8>,
) {
    let mut left = vec![Step::Node(node, level, format)];
    while let Some(step) = left.pop() {
        match step {
            Step::Node(node, level, format) => {
                let content = dump_one_node(doc, node, root, level, format, attr_raw, xhtml, out);
                let Some(f) = content else {
                    continue;
                };
                left.push(Step::End(node, level, f));
                for &child in doc.children(node).iter().rev() {
                    // :1028-1031 — newline after each non-root node. Gated
                    // on the format of the parent's content: after an unformatted child the C
                    // walk restores the entry format (== `f`, which can only
                    // be true here — the switch needs format==1).
                    if f {
                        left.push(Step::Newline);
                    }
                    left.push(Step::Node(child, level + 1, f));
                }
            }
            Step::End(node, level, f) => {
                // :1041-1047 — going up: indent at THIS element's level
                // (C decrements first; same value), format-gated. An
                // unformatted element's own closing tag gets none (the C
                // restore happens AFTER the indent write, :1043 vs :1061).
                if f {
                    write_indent(out, level);
                }
                push(out, "</");
                write_qname(doc, node, out);
                out.push(b'>');
            }
            Step::Newline => out.push(b'\n'),
        }
    }
}

/// One node of [`dump_node`]. For an element with children this is the start tag, and the answer
/// is the format of its content.
#[allow(clippy::too_many_arguments)]
fn dump_one_node(
    doc: &Document,
    node: NodeId,
    root: NodeId,
    level: usize,
    format: bool,
    attr_raw: bool,
    xhtml: Option<&str>,
    out: &mut Vec<u8>,
) -> Option<bool> {
    let n = doc.get(node);
    match n.kind {
        NodeKind::Element => {
            if let Some(charset) = xhtml {
                // `xhtmlNodeDumpOutput` (2.11.9 xmlsave.c:1392).
                return xhtml_element(doc, node, root, level, format, attr_raw, charset, out);
            }
            // :854-859 — indent before a non-root element (format=1 only).
            if node != root && format {
                write_indent(out, level);
            }
            out.push(b'<');
            write_qname(doc, node, out);
            // Namespace declarations come FIRST, then attributes
            // (xmlsave.c:877-880: nsDef list, then properties list).
            for &ns in doc.namespace_declarations(node) {
                write_ns_decl(doc, ns, out);
            }
            for &attr in doc.attributes(node) {
                write_attr(doc, attr, attr_raw, out);
            }
            if n.children.is_empty() {
                // XML_SAVE_NO_EMPTY is never set on the xsltproc path
                // (xmlsave.c:883-886): `<a/>` (format=2's WSNonSig does not
                // apply — libxslt never passes format 2).
                out.extend_from_slice(b"/>");
            } else {
                // :902-914 — a DIRECT text child makes the whole subtree
                // unformatted (whitespace text counts).
                let mut f = format;
                if format
                    && n.children
                        .iter()
                        .any(|&c| doc.get(c).kind == NodeKind::Text)
                {
                    f = false;
                }
                out.push(b'>');
                // :918 — newline after the opening tag, gated on the
                // POST-switch format (an unformatted element gets none).
                if f {
                    out.push(b'\n');
                }
                return Some(f);
            }
        }
        NodeKind::Text => {
            // A cdata node dumps as a raw CDATA section —
            // xmlsave.c 2.11.9 :988-1010 (identical in third_party 2.16.0),
            // ported by [`write_cdata`]. The `noenc`/escape rules below apply
            // to PLAIN text only.
            if n.cdata {
                write_cdata(n.value.as_deref().unwrap_or(""), out);
            } else if let Some(v) = &n.value {
                // xmlsave.c text dump: marked text (`noenc`, libxml2's
                // `xmlStringTextNoenc`) is written RAW — `xmlOutputBufferWriteString`,
                // NOT `xmlOutputBufferWriteEscape` (oracle 2.11.9 :927-938;
                // third_party 2.16.0 :1075-1090) — so `&`, `<` and even `\r` pass
                // through untouched (probes P18/P19: literal CR, no `&#13;`).
                if n.noenc {
                    out.extend_from_slice(v.as_bytes());
                } else {
                    escape_text(v, out);
                }
            }
        }
        NodeKind::Pi => {
            // :941-945 — indent before a non-root PI (format=1 only). The XHTML
            // walk has no such line (:1637, :1655).
            if node != root && format && xhtml.is_none() {
                write_indent(out, level);
            }
            // xmlsave.c:947-965: NULL content → `<?t?>`; empty content →
            // `<?t ?>` (the blank is written for non-NULL content).
            push(out, "<?");
            push(out, &n.name);
            if let Some(c) = &n.value {
                out.push(b' ');
                push(out, c);
            }
            push(out, "?>");
        }
        NodeKind::Comment => {
            // :969-973 — indent before a non-root comment (format=1 only). The XHTML
            // walk has no such line (:1637, :1655).
            if node != root && format && xhtml.is_none() {
                write_indent(out, level);
            }
            if let Some(c) = &n.value {
                push(out, "<!--");
                push(out, c);
                push(out, "-->");
            }
        }
        NodeKind::Attribute => write_attr(doc, node, attr_raw, out),
        NodeKind::Namespace => write_ns_decl(doc, node, out),
        NodeKind::Root => {}
        // Entity reference (xmlsave.c:982-985): `&name;` written verbatim —
        // NO indent (unlike comment/PI) and NO escaping. Only a tolerated-
        // undeclared general entity produces one.
        NodeKind::EntityRef => {
            out.push(b'&');
            push(out, &n.name);
            out.push(b';');
        }
    }
    None
}

/// A plain TEXT node (libxml2 `XML_TEXT_NODE`) — the XHTML "unformatted" test.
fn plain_text(doc: &Document, node: NodeId) -> bool {
    let n = doc.get(node);
    n.kind == NodeKind::Text && !n.cdata
}

/// An attribute's serialized content, escaped exactly like a normal one
/// (`xmlAttrSerializeContent`).
fn write_attr_value(doc: &Document, attr: NodeId, attr_raw: bool, out: &mut Vec<u8>) {
    let value = doc.get(attr).value.as_deref().unwrap_or("");
    for complaint in escape_attr(value, out, attr_raw) {
        let owner = doc
            .get(attr)
            .parent
            .map_or("", |owner| &doc.get(owner).name);
        crate::stderr::line(format_args!("element {owner}: output error : {complaint}"));
    }
}

/// The indent unit: `indent_size * min(level, indent_nr)` spaces of
/// `xmlTreeIndentString` = `"  "` (xmlsave.c:856-859/:1044-1047; MAX_INDENT
/// 60 / indent_size 2 → indent_nr 30, so levels past 30 all get 60 spaces —
/// probe D7). Level 0 writes nothing.
fn write_indent(out: &mut Vec<u8>, level: usize) {
    let n = level.min(30) * 2;
    for _ in 0..n {
        out.push(b' ');
    }
}

/// Element/attribute qualified name: the prefix comes from the namespace
/// binding (xmlsave.c:872-876 / :732-736); an unbound name (undefined prefix
/// or no namespace) is dumped verbatim.
fn write_qname(doc: &Document, node: NodeId, out: &mut Vec<u8>) {
    if let Some(prefix) = qname_prefix(doc, node) {
        push(out, prefix);
        out.push(b':');
    }
    push(out, &doc.get(node).name);
}

/// The namespace PREFIX binding of a node, when it has one (xmlsave.c:872-876 /
/// :732-736). `None` for an unprefixed name, a default-namespace binding and an
/// unbound name (an undefined prefix) — those are dumped verbatim. Also the
/// doctype-name rule (transform.c:6091-6092).
fn qname_prefix(doc: &Document, node: NodeId) -> Option<&str> {
    let ns = doc.get(node).ns?;
    let prefix = doc.get(ns).name.as_str();
    if prefix.is_empty() {
        None
    } else {
        Some(prefix)
    }
}

/// `xmlNsDumpOutput` (xmlsave.c:591): ` xmlns:prefix="href"` or
/// ` xmlns="href"`. The `xml` prefix is never serialized (:594) — our hidden
/// xml node is also never in an ns_defs list. href is always present in our
/// tree, so the C NULL-href guard is unreachable.
fn write_ns_decl(doc: &Document, ns: NodeId, out: &mut Vec<u8>) {
    let n = doc.get(ns);
    let Some(href) = n.value.as_deref().filter(|_| n.name != "xml") else {
        return;
    };
    out.push(b' ');
    if n.name.is_empty() {
        push(out, "xmlns");
    } else {
        push(out, "xmlns:");
        push(out, &n.name);
    }
    out.push(b'=');
    write_quoted(out, href);
}

/// `xmlBufWriteQuotedString` (buf.c:878): `"`-quoted; `'`-quoted when the
/// string contains a `'` but no `"`; `"`-quoted with `&quot;` escapes when it
/// contains BOTH. `&` is NOT escaped.
/// Write `s` in quotes: double ones unless only those are in it (`xmlBufWriteQuotedString`).
pub fn write_quoted(out: &mut Vec<u8>, s: &str) {
    let b = s.as_bytes();
    if s.contains('"') && s.contains('\'') {
        out.push(b'"');
        for &c in b {
            if c == b'"' {
                push(out, "&quot;");
            } else {
                out.push(c);
            }
        }
        out.push(b'"');
    } else if s.contains('"') {
        out.push(b'\'');
        out.extend_from_slice(b);
        out.push(b'\'');
    } else {
        out.push(b'"');
        out.extend_from_slice(b);
        out.push(b'"');
    }
}

/// `xmlAttrDumpOutput` (xmlsave.c:722) + `xmlAttrSerializeContent`.
/// `raw` — the result document's encoding is SET, so attribute
/// non-ASCII bytes pass through the escaper verbatim.
fn write_attr(doc: &Document, attr: NodeId, raw: bool, out: &mut Vec<u8>) {
    out.push(b' ');
    write_qname(doc, attr, out);
    push(out, "=\"");
    write_attr_value(doc, attr, raw, out);
    out.push(b'"');
}

/// The CDATA-section dump — `xmlNodeDumpOutputInternal`'s
/// `XML_CDATA_SECTION_NODE` case (xmlsave.c 2.11.9 :988-1010, identical in
/// third_party 2.16.0 :1138-1166). NULL or empty content → the FIXED 12-byte
/// literal at :990: the opener `<![CDATA[` (9 bytes) + the closer `]]>`
/// (3 bytes) — written as two slices so the byte counts stay unambiguous.
/// Otherwise the content is split wherever `]]>` occurs so no section ever
/// contains the terminator: on a match at `end`, the section closes AFTER the
/// two `]` (`end += 2`, so the `>` starts the next segment) and `start` moves
/// to that `>`. The byte-level slicing is UTF-8-safe because every split point
/// sits on an ASCII byte (`]` / `>`), and `]]>` is pure ASCII.
///
/// Trace for `a]]>b`: segments `a]]` and `>b` → opener+"a]]"+closer followed
/// by opener+">b"+closer, which a parser reads back as the two sections
/// "a]]" + ">b" = "a]]>b".
fn write_cdata(content: &str, out: &mut Vec<u8>) {
    if content.is_empty() {
        // xmlsave.c:989-990 — `xmlOutputBufferWrite(buf, 12, ...)` writes the
        // opener + closer with nothing between (probed: libxml2's own
        // test/emptycdata.xml expects exactly these 12 bytes).
        out.extend_from_slice(b"<![CDATA[");
        out.extend_from_slice(b"]]>");
        return;
    }
    let b = content.as_bytes();
    let mut start = 0usize;
    let mut end = 0usize;
    while end < b.len() {
        if b[end] == b']' && b.get(end + 1) == Some(&b']') && b.get(end + 2) == Some(&b'>') {
            end += 2;
            out.extend_from_slice(b"<![CDATA[");
            out.extend_from_slice(&b[start..end]);
            out.extend_from_slice(b"]]>");
            start = end;
        }
        end += 1;
    }
    if start != end {
        out.extend_from_slice(b"<![CDATA[");
        out.extend_from_slice(&b[start..end]);
        out.extend_from_slice(b"]]>");
    }
}

#[cfg(test)]
mod tests;
