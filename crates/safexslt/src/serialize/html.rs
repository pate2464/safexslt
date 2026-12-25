//! The HTML output method (HTMLtree.c).

use super::*;

/// The DOCTYPE of the HTML path. The name is "html" when the stylesheet asks for HTML
/// (transform.c:5914-5946 builds the DTD via `htmlNewDoc`), and the name of the root element
/// when that is what makes the result HTML (transform.c:6119-6133). This code computes them (doctype attributes win; else
/// `xsltGetHTMLIDs(version)`; else the HTML 4.0 Transitional defaults).
#[derive(Debug, Clone, PartialEq)]
pub struct HtmlDoctype {
    pub name: String,
    pub public: Option<String>,
    pub system: Option<String>,
}

/// Output settings for [`serialize_html`]. `format` is `indent != 0`
/// (xsltutils.c:1602-1605 normalises the default -1 to 1, so the HTML branch
/// indents by default). The doctype is `None` when no DTD node was attached.
#[derive(Debug, Clone)]
pub struct HtmlSaveOptions {
    pub doctype: Option<HtmlDoctype>,
    pub format: bool,
}

/// Serialize `doc` as libxslt's `method="html"` save path writes it: the
/// DOCTYPE (when present), every top-level child via the html dump, and a
/// trailing "\n" (the climb-to-document rule, HTMLtree.c:923-925). An empty
/// result still yields doctype + "\n" here; the pipeline's empty-result gate
/// (zero bytes) fires before this is reached (xsltutils.c:1573-1576).
pub fn serialize_html(doc: &Document, opts: &HtmlSaveOptions) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    if let Some(dt) = &opts.doctype {
        html_dtd_dump(dt, &mut out);
    }
    let children = doc.children(doc.root());
    for &child in children {
        html_dump_node(doc, child, opts.format, &mut out);
    }
    // HTMLtree.c:769-771 (no children) / :923-925 (climb to document): the
    // trailing newline is unconditional once the walk reaches the document.
    out.push(b'\n');
    collapse_raw_markers(&mut out);
    out
}

/// `htmlDtdDumpOutput` (HTMLtree.c:633-657). The PUBLIC arm writes the system
/// id ONLY when non-NULL; the SYSTEM arm is suppressed for
/// "about:legacy-compat" (probe A4 / version=5). The closing ">\n" is
/// unconditional. The ids go through `xmlBufWriteQuotedString` (quoted only).
pub(super) fn html_dtd_dump(dt: &HtmlDoctype, out: &mut Vec<u8>) {
    push(out, "<!DOCTYPE ");
    push(out, &dt.name);
    if let Some(public) = &dt.public {
        push(out, " PUBLIC ");
        write_quoted(out, public);
        if let Some(system) = &dt.system {
            push(out, " ");
            write_quoted(out, system);
        }
    } else if let Some(system) = &dt.system {
        if system != "about:legacy-compat" {
            push(out, " SYSTEM ");
            write_quoted(out, system);
        }
    }
    push(out, ">\n");
}

/// `htmlSetMetaEncoding` (HTMLtree.c:161-295) — the save-time meta charset step that
/// xsltutils.c:1597-1600 runs on the RESULT tree BEFORE the html dump: `encoding` is the
/// `xsl:output/@encoding`, or "UTF-8" when absent. Probe-verified. The search is libxml2-faithful,
/// gotos and all:
/// - loop 1 (:182-199): the FIRST top-level ELEMENT named `html` (case-
///   insensitive) lands on its children; a top-level `head` lands on
///   found_head; a top-level `meta` lands on found_meta with head = NULL.
/// - loop 2 (:200-217, html children only): `head` → found_head; `meta` →
///   head = the html element and the scan starts AT that meta.
/// - found_head (:218-222): childless → create; else scan the children.
/// - found_meta (:224-265): the first meta carrying BOTH http-equiv=
///   "Content-Type" AND a content attribute (names and the http-equiv value
///   case-insensitive) is UPDATED — but only when its content does not
///   already contain the encoding case-insensitively (`xmlStrcasestr`,
///   :288; probe B5: charset=UTF-8 + encoding="utf-8" → unchanged).
/// - create (:266-280): needs a head; the meta becomes the FIRST child
///   (probe B1: it lands BEFORE the title; B2: the only child of an empty
///   head; B6: a non-matching meta stays and the new one precedes it).
///
/// The `encoding == NULL` unlink branch (:283-286) is unreachable from the
/// save path — xsltutils.c:1597-1600 always passes a name.
pub fn html_set_meta_encoding(doc: &mut Document, encoding: &str) {
    // :172-174 — "html" is not a real encoding, just libxml2's way to get
    // entities; refused (probe B7: no meta, the dump runs unchanged).
    if encoding.eq_ignore_ascii_case("html") {
        return;
    }
    let newcontent = meta_newcontent(encoding);
    // loop 1 (:182-199) — the landing element among the top-level children.
    enum Landing {
        Html(NodeId),
        Head(NodeId),
        Meta(NodeId),
    }
    let landing = {
        let mut found = None;
        for &child in doc.children(doc.root()) {
            let n = doc.get(child);
            if n.kind != NodeKind::Element {
                continue;
            }
            if n.name.eq_ignore_ascii_case("html") {
                found = Some(Landing::Html(child));
                break;
            }
            if n.name.eq_ignore_ascii_case("head") {
                found = Some(Landing::Head(child));
                break;
            }
            if n.name.eq_ignore_ascii_case("meta") {
                found = Some(Landing::Meta(child));
                break;
            }
        }
        match found {
            Some(l) => l,
            // :198-199 — cur == NULL → return -1 (no html/head/meta).
            None => return,
        }
    };
    match landing {
        Landing::Html(html) => {
            // loop 2 (:200-217) — owned vec: the loop body calls &mut methods.
            for child in doc.children(html).to_vec() {
                let n = doc.get(child);
                if n.kind != NodeKind::Element {
                    continue;
                }
                if n.name.eq_ignore_ascii_case("head") {
                    return meta_head_phase(doc, child, &newcontent, encoding);
                }
                if n.name.eq_ignore_ascii_case("meta") {
                    // :209-212 — head = cur->parent (the html element); the
                    // scan starts AT this meta among the html children.
                    let found = scan_meta_with_content(doc, child);
                    return apply_meta(doc, found, Some(html), &newcontent, encoding);
                }
            }
            // :216-217 — no head/meta among the html children → return -1
            // (probe B3: `<html><body>` gets no meta).
        }
        Landing::Head(head) => meta_head_phase(doc, head, &newcontent, encoding),
        Landing::Meta(meta) => {
            // found_meta straight from loop 1: head stays NULL, so the
            // create path is skipped (:268 requires head != NULL).
            let found = scan_meta_with_content(doc, meta);
            apply_meta(doc, found, None, &newcontent, encoding);
        }
    }
}

/// found_head (:218-222): a childless head goes straight to create; otherwise
/// the meta scan starts at the first child.
pub(super) fn meta_head_phase(doc: &mut Document, head: NodeId, newcontent: &str, encoding: &str) {
    let found = doc
        .first_child(head)
        .and_then(|c| scan_meta_with_content(doc, c));
    apply_meta(doc, found, Some(head), newcontent, encoding);
}

/// The found_meta scan (:224-265): walk `cur` and its following siblings;
/// the first meta element carrying BOTH http-equiv="Content-Type" AND a
/// content attribute wins. Returns (meta, its content value). An attribute
/// with no value is skipped (the C requires `attr->children`); the http-equiv
/// match needs the value "Content-Type" case-insensitively (probe B11:
/// "content-type" matches), the content attribute just needs the name.
pub(super) fn scan_meta_with_content(doc: &Document, cur: NodeId) -> Option<(NodeId, String)> {
    let mut node = cur;
    loop {
        let n = doc.get(node);
        if n.kind == NodeKind::Element && n.name.eq_ignore_ascii_case("meta") {
            let mut http = false;
            let mut content: Option<String> = None;
            for &a in doc.attributes(node) {
                let an = doc.get(a);
                if let Some(v) = an.value.as_deref() {
                    if an.name.eq_ignore_ascii_case("http-equiv")
                        && v.eq_ignore_ascii_case("Content-Type")
                    {
                        http = true;
                    } else if an.name.eq_ignore_ascii_case("content") {
                        content = Some(v.to_string());
                    }
                }
                if http && content.is_some() {
                    break;
                }
            }
            if http {
                if let Some(c) = content {
                    return Some((node, c));
                }
            }
        }
        node = doc.next_sibling(node)?;
    }
}

/// The update-or-create step (:266-291). `head` is None for the loop-1 meta
/// landing, where creation is impossible (:268 requires head != NULL).
pub(super) fn apply_meta(
    doc: &mut Document,
    found: Option<(NodeId, String)>,
    head: Option<NodeId>,
    newcontent: &str,
    encoding: &str,
) {
    match found {
        // :281-291 — update only on a real change (xmlStrcasestr). xmlSetProp
        // dedups by (name, no-namespace) → the existing attribute updates IN
        // PLACE, keeping its position.
        Some((meta, content)) => {
            if !ascii_caseless_contains(&content, encoding) {
                doc.set_ns_attribute(meta, "content", newcontent, None);
            }
        }
        // :266-280 — create; both branches put the meta FIRST.
        None => {
            if let Some(head) = head {
                let meta = doc.prepend_element(head, "meta");
                doc.set_attribute(meta, "http-equiv", "Content-Type");
                doc.set_attribute(meta, "content", newcontent);
            }
        }
    }
}

/// The snprintf(newcontent, 100, "text/html; charset=%s", encoding) buffer
/// (:177-179): truncated at 99 characters.
pub(super) fn meta_newcontent(encoding: &str) -> String {
    let mut s = String::from("text/html; charset=");
    s.push_str(encoding);
    if s.len() > 99 {
        let mut end = 99;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
    }
    s
}

/// `xmlStrcasestr` (case-insensitive substring search; the C folds only
/// A-Z, so ASCII folding is exact). An empty needle is found in everything.
pub(super) fn ascii_caseless_contains(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let nlen = needle.len();
    haystack.char_indices().any(|(i, _)| {
        let end = i + nlen;
        end <= haystack.len()
            && haystack.is_char_boundary(end)
            && haystack[i..end].eq_ignore_ascii_case(needle)
    })
}

/// What an HTML dump still has to write.
enum Step {
    /// A node with all in it.
    Node(NodeId),
    /// The end of an element, with what is known about its tag.
    End(NodeId, Option<&'static HtmlElem>),
}

/// The port of `htmlNodeDumpFormatOutput`. The steps left are in a list, because recursion would
/// use up the stack on a deep tree. For a
/// well-formed arena tree this is equivalent to libxml2's
/// walk (the "corrupted tree" fallback at :780 cannot trigger); the newline
/// rules are reproduced exactly, keyed on the node's own table entry, its
/// first/last child, its next sibling and its parent's name.
pub(super) fn html_dump_node(doc: &Document, node: NodeId, format: bool, out: &mut Vec<u8>) {
    let mut left = vec![Step::Node(node)];
    while let Some(step) = left.pop() {
        match step {
            Step::Node(node) if doc.get(node).kind == NodeKind::Element => {
                if let Some(end) = html_dump_start(doc, node, format, out) {
                    left.push(end);
                    left.extend(doc.children(node).iter().rev().map(|&c| Step::Node(c)));
                }
            }
            Step::Node(node) => html_dump_leaf(doc, node, out),
            Step::End(node, info) => html_dump_end(doc, node, info, format, out),
        }
    }
}

/// A node that is no element.
fn html_dump_leaf(doc: &Document, node: NodeId, out: &mut Vec<u8>) {
    let n = doc.get(node);
    match n.kind {
        NodeKind::Text => {
            // :901-905 — a CDATA node (HTML_PRESERVE_NODE = XML_CDATA_SECTION_NODE,
            // The `cdata` flag) is NOT XML_TEXT_NODE: the html dump
            // writes its content RAW, no escaping (probe C1: cdata-section +
            // implicit html → `<pre><code></pre>`, the `<code>` content raw).
            if n.cdata {
                if let Some(v) = &n.value {
                    push(out, v);
                }
            } else {
                // :854-872 — content NULL writes nothing; marked text (noenc) and
                // text under a script/style parent (case-insensitive) go RAW, else
                // entity-encoded (attr=0, html=1). A top-level text's parent is the
                // document node, whose name is NULL → never script/style → encode.
                if let Some(v) = &n.value {
                    let raw_parent = doc.parent(node).is_some_and(|p| {
                        let pn = doc.get(p);
                        pn.kind == NodeKind::Element
                            && (pn.name.eq_ignore_ascii_case("script")
                                || pn.name.eq_ignore_ascii_case("style"))
                    });
                    if n.noenc || raw_parent {
                        push(out, v);
                    } else {
                        html_encode_entities(v, false, out);
                    }
                }
            }
        }
        NodeKind::Comment => {
            // :874-880
            if let Some(c) = &n.value {
                push(out, "<!--");
                push(out, c);
                push(out, "-->");
            }
        }
        NodeKind::Pi => {
            // :882-893 — content NULL → `<?name>`; otherwise `<?name content>`.
            push(out, "<?");
            push(out, &n.name);
            if let Some(c) = &n.value {
                push(out, " ");
                push(out, c);
            }
            push(out, ">");
        }
        // Attribute / Namespace / Root never appear as children in our tree
        // (attributes hang off `attrs`, ns off `ns_defs`); the C walk's
        // matching cases are unreachable here.
        _ => {}
    }
}

/// An element up to its children. The answer is the step behind them, if it has any that are
/// written.
fn html_dump_start(doc: &Document, node: NodeId, format: bool, out: &mut Vec<u8>) -> Option<Step> {
    let n = doc.get(node);
    // :788-791 — table info only for an element with NO namespace binding.
    let info = if n.ns.is_none() {
        html_tag_lookup(&n.name)
    } else {
        None
    };
    let first_byte_p = n.name.as_bytes().first() == Some(&b'p');

    push(out, "<");
    if let Some(prefix) = qname_prefix(doc, node) {
        push(out, prefix);
        push(out, ":");
    }
    push(out, &n.name);
    for &ns in doc.namespace_declarations(node) {
        write_ns_decl(doc, ns, out);
    }
    for &attr in doc.attributes(node) {
        html_attr_dump(doc, node, attr, out);
    }

    if info.is_some_and(|e| e.empty) {
        // :807-808 — `<br>` etc: open tag only, no close ever.
        push(out, ">");
        html_post_sibling_newline(doc, node, info, format, out);
        None
    } else if n.children.is_empty() {
        // :809-823 — childless: saveEndTag (and not html/body) → `>` only
        // (probe C2: `<li>` is NEVER closed); otherwise `></name>`.
        if info.is_some_and(|e| e.save_end_tag && e.name != "html" && e.name != "body") {
            push(out, ">");
        } else {
            push(out, "></");
            if let Some(prefix) = qname_prefix(doc, node) {
                push(out, prefix);
                push(out, ":");
            }
            push(out, &n.name);
            push(out, ">");
        }
        html_post_sibling_newline(doc, node, info, format, out);
        None
    } else {
        // :824-835 — descend.
        push(out, ">");
        // :826-832 — newline after the open tag: block, >1 child, first child
        // not text, and the element's own name does not start with 'p'.
        if format
            && !first_byte_p
            && info.is_some_and(|e| !e.is_inline)
            && !is_html_text(doc, n.children[0])
            && n.children.len() > 1
        {
            out.push(b'\n');
        }
        Some(Step::End(node, info))
    }
}

/// The end of an element with children.
fn html_dump_end(
    doc: &Document,
    node: NodeId,
    info: Option<&'static HtmlElem>,
    format: bool,
    out: &mut Vec<u8>,
) {
    let n = doc.get(node);
    let first_byte_p = n.name.as_bytes().first() == Some(&b'p');
    // :932-938 (climb) — newline before the close tag: block, >1 child,
    // last child not text, own name not 'p…'.
    if format
        && !first_byte_p
        && info.is_some_and(|e| !e.is_inline)
        && n.children
            .last()
            .is_some_and(|last| !is_html_text(doc, *last))
        && n.children.len() > 1
    {
        out.push(b'\n');
    }
    push(out, "</");
    if let Some(prefix) = qname_prefix(doc, node) {
        push(out, prefix);
        push(out, ":");
    }
    push(out, &n.name);
    push(out, ">");
    // :948-956 (climb) — newline after the close tag when a non-text
    // sibling follows and the PARENT's name does not start with 'p'.
    html_post_sibling_newline(doc, node, info, format, out);
}

/// The post-node / post-close newline (:838-846 / :948-956): a non-inline
/// block element followed by a non-text sibling, whose PARENT is a named
/// element not starting with 'p'. A top-level node's parent is the document
/// (name NULL) → `parent_element_name` is None → suppressed.
pub(super) fn html_post_sibling_newline(
    doc: &Document,
    node: NodeId,
    info: Option<&'static HtmlElem>,
    format: bool,
    out: &mut Vec<u8>,
) {
    if !format || !info.is_some_and(|e| !e.is_inline) {
        return;
    }
    let Some(next) = doc.next_sibling(node) else {
        return;
    };
    if is_html_text(doc, next) {
        return;
    }
    let Some(parent_name) = parent_element_name(doc, node) else {
        return;
    };
    if parent_name.as_bytes().first() == Some(&b'p') {
        return;
    }
    out.push(b'\n');
}

/// The newline rules' "is text" test (:827/:840/:933/:950 — HTML_TEXT_NODE):
/// a CDATA node (HTML_PRESERVE_NODE, the `cdata` flag) is NOT text for
/// these checks, so it triggers the newlines like a comment does.
pub(super) fn is_html_text(doc: &Document, node: NodeId) -> bool {
    let n = doc.get(node);
    n.kind == NodeKind::Text && !n.cdata
}

/// The parent's name for the newline rules — `None` when the parent is the
/// document node (whose `name` is NULL in C), so a top-level node never gets a
/// sibling newline (probed: top-level siblings concatenate).
pub(super) fn parent_element_name(doc: &Document, node: NodeId) -> Option<&str> {
    let parent = doc.parent(node)?;
    let pn = doc.get(parent);
    if pn.kind == NodeKind::Root {
        None
    } else {
        Some(pn.name.as_str())
    }
}

/// `htmlAttrDumpOutput` (HTMLtree.c:667-727), with the oracle's entity
/// encoding (probes U-*/T-*). `elem` is the owning element, needed for the
/// URI test (parent namespace + parent name). Boolean attributes and
/// valueless ones (`children == NULL`) dump as a bare name. The value is
/// entity-encoded (attr=1, html=1) on BOTH paths; a
/// URI attribute additionally skips leading blanks and URI-escapes.
pub(super) fn html_attr_dump(doc: &Document, elem: NodeId, attr: NodeId, out: &mut Vec<u8>) {
    let n = doc.get(attr);
    let parent = doc.get(elem);
    push(out, " ");
    if let Some(prefix) = qname_prefix(doc, attr) {
        push(out, prefix);
        push(out, ":");
    }
    push(out, &n.name);
    // :687 `cur->children != NULL` — an attribute with NO value dumps as a
    // bare name. The HTML reader creates those for a valueless non-boolean
    // attribute (`<p foo>`); an EMPTY value (`<p foo="">`) keeps
    // `=""` because libxml2 still gives it a text child.
    if n.value.is_none() || html_is_boolean_attr(&n.name) {
        return;
    }
    let value = n.value.as_deref().unwrap_or("");
    push(out, "=");
    // :691-697 — URI attribute: unbound attr AND unbound parent AND
    // href/action/src (ci), or name (ci) on an `a` parent (ci).
    let is_uri = n.ns.is_none()
        && parent.ns.is_none()
        && (n.name.eq_ignore_ascii_case("href")
            || n.name.eq_ignore_ascii_case("action")
            || n.name.eq_ignore_ascii_case("src")
            || (n.name.eq_ignore_ascii_case("name") && parent.name.eq_ignore_ascii_case("a")));
    let mut enc: Vec<u8> = Vec::new();
    if is_uri {
        html_encode_entities(skip_leading_blanks(value), true, &mut enc);
        let escaped = html_uri_escape(&String::from_utf8_lossy(&enc));
        write_quoted(out, &escaped);
    } else {
        html_encode_entities(value, true, &mut enc);
        write_quoted(out, &String::from_utf8_lossy(&enc));
    }
}

/// `while (IS_BLANK_CH(*tmp)) tmp++` (:701) — skip space, tab, LF, CR
/// (xmlIsBlank_ch, chvalid.h:90). Blanks survive entity encoding, so skipping
/// on the raw value is equivalent to skipping after it.
pub(super) fn skip_leading_blanks(s: &str) -> &str {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && (b[i] == b' ' || (0x9..=0xA).contains(&b[i]) || b[i] == b'\r') {
        i += 1;
    }
    &s[i..]
}

/// `xmlURIEscapeStr` (uri.c:1690) with the HTML pass-through list
/// `"\"#$%&+,/:;<=>?@[\\]^`{|}"` (HTMLtree.c:712). The pass set is
/// `@` + IS_ALPHANUM + IS_MARK (`-_.!~*'()`, uri.c:100) + the list — which
/// together cover EXACTLY the printable ASCII 0x21..0x7E (every probed
/// printable char passes raw: U-*, G2), so everything else (space, control,
/// DEL, non-ASCII) becomes an UPPERCASE `%XX` per byte.
pub(super) fn html_uri_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for &c in s.as_bytes() {
        if (0x21..=0x7E).contains(&c) {
            out.push(c as char);
        } else {
            out.push('%');
            out.push(char::from(b"0123456789ABCDEF"[(c >> 4) as usize]));
            out.push(char::from(b"0123456789ABCDEF"[(c & 0xF) as usize]));
        }
    }
    out
}

/// `xmlEncodeEntitiesInternal` (entities.c:591) with html=1 (the result is
/// dumped as an HTML document). `attr` selects the two attribute-only special
/// cases: the SSI `<!--…-->` raw copy for `<` (:631) and the HTML 4 B.7.1
/// `&{…}` raw copy for `&` (:661). Text (attr=0) always escapes `&`. Bytes
/// 0x20..0x7F, LF, TAB, CR (html) and ≥0x80 (html) pass raw; the remaining
/// control bytes fail IS_BYTE_CHAR and are DROPPED (unreachable from a parsed
/// document — the parser rejects them — but ported faithfully).
pub(super) fn html_encode_entities(s: &str, attr: bool, out: &mut Vec<u8>) {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'<' {
            if attr
                && b.get(i + 1) == Some(&b'!')
                && b.get(i + 2) == Some(&b'-')
                && b.get(i + 3) == Some(&b'-')
                && let Some(rel) = b[i..].windows(3).position(|w| w == b"-->")
            {
                out.extend_from_slice(&b[i..i + rel + 3]);
                i += rel + 3;
                continue;
            }
            push(out, "&lt;");
        } else if c == b'>' {
            push(out, "&gt;");
        } else if c == b'&' {
            if attr && b.get(i + 1) == Some(&b'{') {
                if let Some(rel) = b[i..].iter().position(|&x| x == b'}') {
                    out.extend_from_slice(&b[i..i + rel + 1]);
                    i += rel + 1;
                    continue;
                }
            }
            push(out, "&amp;");
        } else if (0x20..=0x7F).contains(&c) || c == b'\n' || c == b'\t' || c == b'\r' || c >= 0x80
        {
            // 0x20..0x7F, LF, TAB, CR (html) and ≥0x80 (html) all pass raw.
            out.push(c);
        }
        // else: a control byte other than LF/TAB/CR — IS_BYTE_CHAR false → dropped.
        i += 1;
    }
}
