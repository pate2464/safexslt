//! Unit tests of `parser.rs` and its modules.

mod chars;
mod content;
mod cut;
mod doctype;
mod elements;
mod entities;
mod entry;
mod errors;
mod general;
mod open;
mod security;
mod uri;

use super::*;
use crate::tree::NodeKind;

fn ok(s: &str) -> Document {
    parse(s.as_bytes()).unwrap_or_else(|e| panic!("expected ok, got error: {e} for input: {s}"))
}

/// [`build_uri`] for a reference that has an answer.
fn resolved(reference: &str, base: Option<&str>) -> String {
    build_uri(reference, base).unwrap()
}

fn err(s: &str) {
    assert!(
        parse(s.as_bytes()).is_err(),
        "expected an error, parsed ok: {s}"
    );
}

/// The single (and only) child element of the document root.
fn root_element(doc: &Document) -> crate::tree::NodeId {
    doc.children(doc.root())[0]
}

/// String value of the root element's text.
fn text_of(s: &str) -> String {
    let doc = ok(s);
    doc.string_value(root_element(&doc))
}

// -- The `namespace error :` road ------------------------
//
// `xmlNsErr` is ERROR level, so a namespace error alone leaves the document WELL-FORMED (probes
// N1/N2/N4/T8: rc 0 with real output). The only way to READ the rows from a unit test is therefore
// a shape that ALSO fails later, and [`Parser::diag_error`] renders both in the order they were
// raised. PROBED T1-T8, every one BYTE-MATCH.

fn ns_block(s: &str) -> (String, Vec<String>) {
    match parse(s.as_bytes()) {
        Err(Error::XmlBlock(code, rows)) => (code, rows),
        other => panic!("expected XmlBlock, got {other:?} for {s:?}"),
    }
}

// ---- The HOST security hook (security.c:419-478 / :351-405) ----

/// The recorder half of [`recording_hook`] — every (slot, value) asked.
type SecRec = Arc<std::sync::Mutex<Vec<(SecSlot, String)>>>;

/// A recording hook: every (slot, value) it is asked about, and the answer
/// it gives (`answer` is applied to every call).
fn recording_hook(answer: Option<i32>) -> (HostSecHook, SecRec) {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let rec = Arc::clone(&seen);
    let hook: HostSecHook = Arc::new(move |slot: SecSlot, value: &str| {
        rec.lock().unwrap().push((slot, value.to_string()));
        answer
    });
    (hook, seen)
}

/// A file longer than the declaration is padded with `x` up to `offset`,
/// then carries `marker`, then closes.
fn padded_at(decl: &[u8], offset: usize, marker: &[u8]) -> Vec<u8> {
    let mut v = decl.to_vec();
    v.extend(std::iter::repeat_n(b'x', offset - v.len()));
    v.extend_from_slice(marker);
    v.extend_from_slice(b"Z</a>\n");
    v
}

// -- DTD internal subset ----------------------------------

fn parse_dtd(s: &str) -> (Document, Dtd) {
    parse_with_dtd(s.as_bytes()).unwrap_or_else(|e| panic!("expected ok, got error: {e}"))
}

fn dtd_err(s: &str) {
    parse_with_dtd(s.as_bytes()).expect_err("expected an error, parsed ok");
}

/// Run `f` on a thread with a deep stack: the parser recurses once per nesting level, so a
/// 2048-deep content model overflows the test harness' default frame budget in a debug build (the
/// release binary and the difftest cases do not ).
fn on_deep_stack(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

// -- ID/IDREF registration (SAX2.c:2087-2121) ------------

/// The attribute node carrying ID `v` in `doc`, if any.
fn id_attr(doc: &Document, v: &str) -> Option<crate::tree::NodeId> {
    doc.get_id(v)
}

// -- external subset and external PEs ------------------

/// A unique scratch directory for one test's external-resource files.
/// libxml2 loads external subsets and PEs from disk under DTDLOAD; each
/// test gets its own directory so parallel runs never collide.
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("safexslt_m03cc_{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_file(dir: &std::path::Path, name: &str, content: &str) {
    std::fs::write(dir.join(name), content).unwrap();
}

fn parse_at_ok(s: &str, base: &str) -> (Document, Dtd) {
    parse_with_dtd_at(s.as_bytes(), Some(base), XSLT_PARSE_OPTIONS, None)
        .unwrap_or_else(|e| panic!("expected ok, got error: {e}"))
}

fn parse_at_err(s: &str, base: &str) -> String {
    match parse_with_dtd_at(s.as_bytes(), Some(base), XSLT_PARSE_OPTIONS, None) {
        Ok(_) => panic!("expected an error, parsed ok"),
        Err(Error::Xml(m) | Error::XmlBlock(m, _)) => m,
        Err(e) => panic!("expected Error::Xml, got {e}"),
    }
}

// -- Node line numbers (Node::line == libxml2's node->line) -----

/// The first child of `parent` whose kind is `kind`.
fn child_of_kind(
    doc: &Document,
    parent: crate::tree::NodeId,
    kind: NodeKind,
) -> crate::tree::NodeId {
    doc.children(parent)
        .iter()
        .copied()
        .find(|&c| doc.get(c).kind == kind)
        .unwrap_or_else(|| panic!("no {kind:?} child under {parent:?}"))
}
