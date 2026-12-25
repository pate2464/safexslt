//! Unit tests of `builder.rs` and its modules.

mod content;
mod cutoffs;
mod general;
mod input;
mod tags;
mod windows;

use super::*;
use crate::tree::{NodeId, NodeKind};

/// The tree under the root as an XML-ish string (names only).
fn dump(ctx: &HtmlCtx, node: crate::tree::NodeId) -> String {
    let n = ctx.doc.get(node);
    let kids: Vec<String> = ctx
        .doc
        .children(node)
        .iter()
        .map(|&c| dump(ctx, c))
        .collect();
    format!("<{}>{}</{}>", n.name, kids.join(""), n.name)
}

fn dump_root(ctx: &HtmlCtx) -> String {
    let root = ctx.doc.root();
    ctx.doc
        .children(root)
        .iter()
        .map(|&c| dump(ctx, c))
        .collect::<Vec<String>>()
        .join("")
}

/// Render a tree as E[name]/T[text]/C[comment]/P[target] markers, like our probes.
fn tree_str(doc: &Document) -> String {
    fn walk(doc: &Document, node: NodeId, out: &mut String) {
        let n = doc.get(node);
        match n.kind {
            NodeKind::Element => out.push_str(&format!("E[{}]", n.name)),
            NodeKind::Text => out.push_str(&format!("T[{}]", n.value.as_deref().unwrap_or(""))),
            NodeKind::Comment => out.push_str(&format!("C[{}]", n.value.as_deref().unwrap_or(""))),
            NodeKind::Pi => out.push_str(&format!("P[{}]", n.name)),
            _ => {}
        }
        for &c in &n.children {
            walk(doc, c, out);
        }
    }
    let mut out = String::new();
    let root = doc.root();
    for &c in doc.children(root) {
        walk(doc, c, &mut out);
    }
    out
}

// ---- Attribute + start tag -------------------------------

/// The tree under `node`, attributes rendered the way HTMLtree.c:687 dumps
/// them: `name="value"`, a BARE name when the attribute has no value.
fn dump_attrs(ctx: &HtmlCtx, node: NodeId) -> String {
    let n = ctx.doc.get(node);
    let mut out = format!("<{}", n.name);
    for &a in n.attrs.iter() {
        let an = ctx.doc.get(a);
        match &an.value {
            Some(v) => out.push_str(&format!(" {}=\"{}\"", an.name, v)),
            None => out.push_str(&format!(" {}", an.name)),
        }
    }
    out.push('>');
    for &c in ctx.doc.children(node).iter() {
        out.push_str(&dump_attrs(ctx, c));
    }
    out.push_str(&format!("</{}>", n.name));
    out
}

fn dump_root_attrs(ctx: &HtmlCtx) -> String {
    let root = ctx.doc.root();
    ctx.doc
        .children(root)
        .iter()
        .map(|&c| dump_attrs(ctx, c))
        .collect::<Vec<String>>()
        .join("")
}

/// Parse ONE start tag from the head of `input`.
fn start(input: &str) -> (HtmlCtx, StartTag) {
    let mut ctx = HtmlCtx::with_input(input);
    let tag = ctx.parse_start_tag();
    (ctx, tag)
}

/// Parse the tags of `input` one after another, the way the content loop
/// drives them: each tag's '>' is consumed before the next one (the caller,
/// htmlParseElementInternal, does it).
fn start_all(input: &str) -> (HtmlCtx, Vec<StartTag>) {
    let mut ctx = HtmlCtx::with_input(input);
    let mut tags = Vec::new();
    while ctx.cur_byte() == Some(b'<') {
        tags.push(ctx.parse_start_tag());
        if ctx.cur_byte() == Some(b'>') {
            ctx.pos += 1;
        }
    }
    (ctx, tags)
}

/// The (name, value) pairs of the open element's attributes.
fn open_attrs(ctx: &HtmlCtx) -> Vec<(String, Option<String>)> {
    let elem = ctx.cur().expect("an element is open");
    ctx.doc
        .attributes(elem)
        .iter()
        .map(|&a| {
            let n = ctx.doc.get(a);
            (n.name.clone(), n.value.clone())
        })
        .collect()
}

// ---- Text + references ----------------------------------
//
// Probed (real xsltproc --html + the node dump sheet `dump.xsl`): text, refs, ws, headws, ctrl,
// entonly, charref0, textinhead, blankp, tail, ampEOF, hexref, big999, big1000.

/// The tree with TEXT nodes shown as their content (the element dump above
/// hides them); this is what the probes compare against.
fn dump_text(ctx: &HtmlCtx, node: NodeId) -> String {
    let n = ctx.doc.get(node);
    if n.kind == NodeKind::Text {
        return n.value.clone().unwrap_or_default();
    }
    let kids: Vec<String> = ctx
        .doc
        .children(node)
        .iter()
        .map(|&c| dump_text(ctx, c))
        .collect();
    format!("<{}>{}</{}>", n.name, kids.join(""), n.name)
}

fn dump_root_text(ctx: &HtmlCtx) -> String {
    let root = ctx.doc.root();
    ctx.doc
        .children(root)
        .iter()
        .map(|&c| dump_text(ctx, c))
        .collect::<Vec<String>>()
        .join("")
}

/// The text children of `node`, in order.
fn text_kids(ctx: &HtmlCtx, node: NodeId) -> Vec<String> {
    ctx.doc
        .children(node)
        .iter()
        .filter(|&&c| ctx.doc.get(c).kind == NodeKind::Text)
        .map(|&c| ctx.doc.get(c).value.clone().unwrap_or_default())
        .collect()
}

/// Drive the content loop's text/reference branches the way b-vii will:
/// '&' → parse_reference, anything else → parse_char_data.
fn run_text(ctx: &mut HtmlCtx) {
    while let Some(c) = ctx.cur_byte() {
        if c == b'&' {
            ctx.parse_reference();
        } else {
            ctx.parse_char_data();
        }
    }
}

/// The content length of the LAST child of `parent` — the text node
/// `xmlSAX2Text` grows under it. Read straight off the node so a 10 MB test
/// never builds a second copy of it.
fn text_len(doc: &Document, parent: NodeId) -> Option<usize> {
    let last = *doc.children(parent).last()?;
    doc.get(last).value.as_deref().map(|v| v.len())
}

// ---- Comment + PI ----------------------------------------

/// The tree under the root in the probe format: `E[name]|`, `C[content]|`,
/// `P[target=content]|` (`P[target]|` for a NULL content) and `T[text]|`.
fn dump_nodes(ctx: &HtmlCtx, node: NodeId) -> String {
    let n = ctx.doc.get(node);
    let mut out = match n.kind {
        NodeKind::Comment => format!("C[{}]", n.value.clone().unwrap_or_default()),
        NodeKind::Pi => match &n.value {
            Some(v) => format!("P[{}={}]", n.name, v),
            None => format!("P[{}]", n.name),
        },
        NodeKind::Text => format!("T[{}]", n.value.clone().unwrap_or_default()),
        _ => format!("E[{}]", n.name),
    };
    out.push('|');
    for &c in ctx.doc.children(node) {
        out.push_str(&dump_nodes(ctx, c));
    }
    out
}

fn dump_root_nodes(ctx: &HtmlCtx) -> String {
    let root = ctx.doc.root();
    ctx.doc
        .children(root)
        .iter()
        .map(|&c| dump_nodes(ctx, c))
        .collect::<Vec<String>>()
        .join("")
}

// ---- DOCTYPE --------------------------------------------

/// Parse a DOCTYPE at the start of `input` and hand back the context.
fn doctype(input: &str) -> HtmlCtx {
    let mut ctx = HtmlCtx::with_input(input);
    ctx.parse_doc_type_decl();
    ctx
}

// ---- The driver ----------------------------------------
//
// Every expectation below is the REAL xsltproc --html output, taken with a stylesheet
// that lists the nodes and with the identity transformation.

/// The tree under the root WITH content: `T[..]` text, `CD[..]` a CDATA
/// section, `C[..]` a comment, `P[target=content]` a PI — and `P[target]`
/// (no `=`) when the PI has NO content (`<?target>`).
fn dump_full(doc: &Document, node: NodeId) -> String {
    let n = doc.get(node);
    match n.kind {
        NodeKind::Text => format!(
            "{}[{}]",
            if n.cdata { "CD" } else { "T" },
            n.value.as_deref().unwrap_or("")
        ),
        NodeKind::Comment => format!("C[{}]", n.value.as_deref().unwrap_or("")),
        NodeKind::Pi => match &n.value {
            Some(v) => format!("P[{}={}]", n.name, v),
            None => format!("P[{}]", n.name),
        },
        _ => {
            let kids: Vec<String> = doc
                .children(node)
                .iter()
                .map(|&c| dump_full(doc, c))
                .collect();
            format!("<{}>{}</{}>", n.name, kids.join(""), n.name)
        }
    }
}

fn dump_tree(ctx: &HtmlCtx) -> String {
    dump_doc(&ctx.doc)
}

fn dump_doc(doc: &Document) -> String {
    let root = doc.root();
    doc.children(root)
        .iter()
        .map(|&c| dump_full(doc, c))
        .collect::<Vec<String>>()
        .join("")
}

/// [`html_parse_bytes`] over raw bytes, dumped as [`dump_doc`]. The probe inputs of our probes are
/// reproduced byte for byte here.
fn dump_bytes(bytes: &[u8]) -> String {
    dump_doc(&html_parse_bytes(bytes, None, HintRoad::File).expect("the bytes decode"))
}

/// [`html_parse_bytes`] over raw bytes with a `--encoding` HINT, dumped as [`dump_doc`]. The judge
/// shapes are our probes.
fn dump_hint(bytes: &[u8], hint: &str) -> String {
    dump_doc(&html_parse_bytes(bytes, Some(hint), HintRoad::File).expect("the hint road decodes"))
}

/// The STDIN road: the same bytes with `htmlReadFd`'s resolver. The judge shapes are our probes.
fn dump_stdin(bytes: &[u8], hint: &str) -> String {
    dump_doc(&html_parse_bytes(bytes, Some(hint), HintRoad::Stdin).expect("the road decodes"))
}

/// Every kind under `node`, parents before children.
fn collect_kinds(doc: &Document, node: NodeId, out: &mut Vec<crate::tree::NodeKind>) {
    for &c in doc.children(node) {
        out.push(doc.get(c).kind);
        collect_kinds(doc, c, out);
    }
}

/// The identity road's tree as a flat list of node kinds.
fn identity_kinds(bytes: &[u8]) -> Vec<crate::tree::NodeKind> {
    let doc =
        html_parse_bytes(bytes, Some("UTF-8"), HintRoad::Stdin).expect("the identity road decodes");
    let mut out = Vec::new();
    collect_kinds(&doc, doc.root(), &mut out);
    out
}

fn parse(input: &str) -> HtmlCtx {
    let mut ctx = HtmlCtx::with_input(input);
    ctx.parse_document();
    ctx
}

// ---- The byte-level entry ------------------------------
//
// Every expectation is the REAL xsltproc --html output, taken with a stylesheet
// that lists the nodes.

fn u16(text: &str, le: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for c in text.chars() {
        let unit = u32::from(c);
        if le {
            out.extend_from_slice(&(unit as u16).to_le_bytes());
        } else {
            out.extend_from_slice(&(unit as u16).to_be_bytes());
        }
    }
    out
}

/// One byte's keep marker, spelled the way [`to_string`] spells it.
fn keep(b: u8) -> String {
    crate::serialize::raw_marker_keep(b)
}

/// Every attribute VALUE of `doc`, in tree order.
fn attr_values(doc: &Document) -> Vec<String> {
    fn walk(doc: &Document, node: NodeId, out: &mut Vec<String>) {
        let n = doc.get(node);
        for &a in n.attrs.iter() {
            if let Some(v) = doc.get(a).value.clone() {
                out.push(v);
            }
        }
        for &c in n.children.iter() {
            walk(doc, c, out);
        }
    }
    let mut out = Vec::new();
    let root = doc.root();
    for &c in doc.children(root).iter() {
        walk(doc, c, &mut out);
    }
    out
}

// ---- The HTML reader's ID registration -----------------

/// The ID table as `(value, the element name carrying it)` pairs sorted by
/// value (BTreeMap order). This is what XPath's `id()` reads
/// (`Document::get_id` → `id_element` → the attribute's parent), so an
/// empty table means "the judge's `id()` finds nothing".
fn id_table(input: &str) -> Vec<(String, String)> {
    let doc = html_parse(input);
    let mut out: Vec<(String, String)> = Vec::new();
    for (value, attr) in doc.ids.iter() {
        let elem = doc.parent(*attr).map(|p| doc.get(p).name.clone());
        out.push((value.clone(), elem.unwrap_or_default()));
    }
    out.sort();
    out
}

// ---- The line numbers the HTML reader stamps ---------------

/// Every node in document order as `kind[line]`, an element's attributes
/// AFTER its children — the raw `node->line` values, not what
/// `saxon:line-number` answers (a CDATA node carries 0 and the function
/// falls it through to its relatives, runtime.rs). Locked to the judge by
/// `tests/cases/own/html-lines` and `-script-cdata`.
fn line_dump(doc: &Document) -> String {
    fn walk(doc: &Document, node: NodeId, out: &mut String) {
        let n = doc.get(node);
        match n.kind {
            NodeKind::Element => out.push_str(&format!("E[{}]={}", n.name, n.line)),
            NodeKind::Text => out.push_str(&format!(
                "{}[{}]={}",
                if n.cdata { "CD" } else { "T" },
                n.value.as_deref().unwrap_or(""),
                n.line
            )),
            NodeKind::Comment => out.push_str(&format!("C={}", n.line)),
            NodeKind::Pi => out.push_str(&format!("P[{}]={}", n.name, n.line)),
            NodeKind::Attribute => out.push_str(&format!("A[{}]={}", n.name, n.line)),
            _ => {}
        }
        for &c in &n.children {
            walk(doc, c, out);
        }
        for &a in &n.attrs {
            walk(doc, a, out);
        }
    }
    let root = doc.root();
    let mut out = format!("R={}", doc.get(root).line);
    for &c in doc.children(root) {
        walk(doc, c, &mut out);
    }
    out
}
