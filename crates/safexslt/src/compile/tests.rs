//! Unit tests of `compile.rs` and its modules.

mod attribute_sets;
mod diagnostics;
mod functions;
mod general;
mod host_loader;
mod imports;
mod imports_2;
mod inherited;
mod namespaces;
mod output;
mod preprocess;
mod reading;
mod space_rules;
mod top_level;

use super::*;
use crate::parse::{XSLT_PARSE_OPTIONS, parse_at};
// The folded literal template keeps `xsltNewTemplate`'s priority.
use crate::templates::XSLT_PAT_NO_PRIORITY;

const IDENT_XSL: &str = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="@*|node()">
    <xsl:copy>
      <xsl:apply-templates select="@*|node()"/>
    </xsl:copy>
  </xsl:template>
</xsl:stylesheet>
"#;

fn compile(xsl: &str) -> Result<Stylesheet, Error> {
    let doc = parse_at(xsl.as_bytes(), Some("style.xsl"), XSLT_PARSE_OPTIONS)
        .map_err(|e| Error::Xml(format!("stylesheet: {e}")))?;
    Stylesheet::compile(doc)
}

/// Compile `xsl` and hand back the diagnostics it raised.
fn compile_with_diags(xsl: &str) -> (Result<Stylesheet, Error>, Vec<CompileDiag>) {
    let doc = parse_at(xsl.as_bytes(), Some("style.xsl"), XSLT_PARSE_OPTIONS).unwrap();
    let mut diags = Vec::new();
    let r = Stylesheet::compile_at_with_diags(doc, Some("style.xsl"), &mut diags, None, None);
    (r, diags)
}

// ------------------------------------------------------------------
// The PLACEMENT check inside func:function bodies — `xsltCheckInstructionElement`
// (preproc.c:110-152) runs on every instruction of every parsed body (functions.c:528 →
// xsltParseTemplateContent → xsltStylePreCompute), and the ext escape needs the functions URI in
// `extInfos`. All shapes probed under our probes against the judge.
// ------------------------------------------------------------------

/// The error message of [`compile`] (panics on success).
fn compile_msg(xsl: &str) -> String {
    match compile(xsl) {
        Err(Error::Stylesheet(m)) => m,
        Err(e) => panic!("expected a Stylesheet error, got {e}"),
        Ok(_) => panic!("expected the placement rejection, compiled ok"),
    }
}

// ------------------------------------------------------------------
// The preprocessing decl-move (real relocation) and the
// per-node exclude-result-prefixes push.
// ------------------------------------------------------------------

/// Depth-first search for the first element with the given local name.
fn find_elem(doc: &Document, parent: NodeId, name: &str) -> Option<NodeId> {
    for &c in doc.children(parent) {
        if doc.get(c).kind == NodeKind::Element && doc.get(c).name == name {
            return Some(c);
        }
        if let Some(found) = find_elem(doc, c, name) {
            return Some(found);
        }
    }
    None
}

/// A stylesheet carrying the `func` / `f` declarations plus
/// `body` — the definition-order tests need a real `func:function`.
fn func_sheet(body: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" \
             xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" \
             xmlns:func=\"http://exslt.org/functions\" \
             xmlns:f=\"f.uri\" \
             extension-element-prefixes=\"func\">\n{body}\n</xsl:stylesheet>\n"
    )
}

/// The text under a definition's body (`func->content`, functions.c:538 —
/// the first non-`xsl:param` child) — how the order tests tell two
/// same-key contenders apart, since the key itself is identical.
fn func_def_text(s: &Stylesheet, def: &FuncDef) -> String {
    let content = def.content.expect("the definition has a body");
    let mut out = String::new();
    for &c in s.doc.children(content) {
        if let Some(v) = &s.doc.get(c).value {
            out.push_str(v);
        }
    }
    out
}

// ------------------------------------------------------------------
// Compile-time import loading (xsltParseStylesheetImport,
// imports.c:116-192) — load, cycle check, child compile, chain order.
// ------------------------------------------------------------------

/// A unique scratch directory for one test's import files (the parser.rs
/// scratch precedent — parallel test runs never collide).
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("safexslt_m211a_{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_xsl(dir: &std::path::Path, name: &str, content: &str) {
    std::fs::write(dir.join(name), content).unwrap();
}

/// An identity sheet carrying `hrefs` as imports (DOCUMENT order) plus one
/// uniquely named global variable — tests identify compiled children by
/// their variable name (empty RTF: no `@select`, legal now).
fn sheet_with_imports(hrefs: &[&str], var: &str) -> String {
    let imports: String = hrefs
        .iter()
        .map(|h| format!("  <xsl:import href=\"{h}\"/>\n"))
        .collect();
    IDENT_XSL
        .replace(
            "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">",
            &format!("xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n{imports}"),
        )
        .replace(
            "</xsl:stylesheet>",
            &format!("  <xsl:variable name=\"{var}\"/>\n</xsl:stylesheet>"),
        )
}

/// Compile `style.xsl` from a scratch dir with the FILE PATH as the base
/// URI — what the CLI passes (main.rs positional[0]); hrefs resolve
/// against the stylesheet's location (xmlNodeGetBase, imports.c:135).
fn compile_scratch(dir: &std::path::Path) -> Result<Stylesheet, Error> {
    let base = dir.join("style.xsl").to_string_lossy().into_owned();
    let bytes = std::fs::read(dir.join("style.xsl")).unwrap();
    let doc = parse_at(&bytes, Some(&base), XSLT_PARSE_OPTIONS)
        .map_err(|e| Error::Xml(format!("stylesheet: {e}")))?;
    Stylesheet::compile_at(doc, Some(&base))
}

/// [`compile_scratch`] with the libxslt compile-time diagnostics collected — the CLI's road.
fn compile_scratch_with_diags(
    dir: &std::path::Path,
) -> (Result<Stylesheet, Error>, Vec<CompileDiag>) {
    let base = dir.join("style.xsl").to_string_lossy().into_owned();
    let bytes = std::fs::read(dir.join("style.xsl")).unwrap();
    let doc = parse_at(&bytes, Some(&base), XSLT_PARSE_OPTIONS).expect("the test sheet parses");
    let mut diags = Vec::new();
    let r = Stylesheet::compile_at_with_diags(doc, Some(&base), &mut diags, None, None);
    (r, diags)
}

/// The error message of a failed compile (panics on success).
fn compile_err(dir: &std::path::Path) -> String {
    match compile_scratch(dir) {
        Err(Error::Stylesheet(m)) => m,
        Err(e) => panic!("expected a Stylesheet error, got {e}"),
        Ok(_) => panic!("expected an error, compiled ok"),
    }
}

/// The SINK's flattened lines of a failed compile, for the
/// `xsl:import` / `xsl:include` LOAD arms: those arms record their pair (and
/// the loader's rows) in the sink and the Err carries NO text — the C's CLI
/// prints nothing at the end of a failed compile (xsltproc.c:850-855) — so
/// the tests that used to assert on [`compile_err`]'s text assert on these
/// lines instead. Panics unless the compile failed with an EMPTY
/// `Error::Stylesheet`.
fn compile_err_lines(dir: &std::path::Path) -> Vec<String> {
    let (r, diags) = compile_scratch_with_diags(dir);
    match r {
        Err(Error::Stylesheet(m)) => {
            assert!(m.is_empty(), "the load arm's Err must carry no text: {m:?}");
        }
        Err(e) => panic!("expected a Stylesheet error, got {e}"),
        Ok(_) => panic!("expected an error, compiled ok"),
    }
    compile_diag_lines(&diags)
}

// ------------------------------------------------------------------
// cross-FILE payload ordering. A child stylesheet whose
// own compile FAILS (a `first_err`, e.g. a bad `@match`) has its joined pair
// text OUTSIDE the parent's diagnostic sink, so before this fix it rode
// `first_err` ALONE and the position-sorted tail DROPPED it once the parent
// had a payload of its own. The fix rides the child's verbatim on the parent's
// payload list at the import/include element's document-order position.
// (A child whose ONLY failure is a bad `@count` — child load SUCCEEDS — is the
// separate zero-input case, not this one.)
// ------------------------------------------------------------------

/// A failing child sheet: its `@match` `b[` is a bad pattern, so the child's
/// own compile fails through `first_err`.
const BAD_MATCH_CHILD: &str = "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n<xsl:template match=\"b[\"><r/></xsl:template>\n</xsl:stylesheet>\n";

// ------------------------------------------------------------------
// xsltCheckCycle's THREE arms record their pair.
// ------------------------------------------------------------------

/// A sheet carrying `hrefs` as imports plus a bad `xsl:key` AFTER them — the
/// witness element the judge's lines are ordered against (prove the
/// position against a LATER element, not just the count).
fn sheet_with_imports_and_bad_key(hrefs: &[&str], var: &str) -> String {
    sheet_with_imports(hrefs, var).replace(
        "</xsl:stylesheet>",
        "  <xsl:key name=\"k\" match=\"r\"/>\n</xsl:stylesheet>",
    )
}

// ------------------------------------------------------------------
// The INCLUDE side of the cycle check — the WORD
// ("included URL") and the LEVEL (one document deeper, because
// `style->doc` is the INCLUDED document while it is being parsed).
// ------------------------------------------------------------------

/// A sheet carrying `hrefs` as includes plus a bad `xsl:key` after them —
/// the witness element, the same trick as
/// [`sheet_with_imports_and_bad_key`]. With ONE include the key reports on
/// line 10 (`IDENT_XSL` is 8 lines, +1 for the include, and the parser
/// counts the line the element CLOSES on).
fn sheet_with_includes_and_bad_key(hrefs: &[&str]) -> String {
    sheet_with_includes(hrefs).replace(
        "</xsl:stylesheet>",
        "  <xsl:key name=\"k\" match=\"r\"/>\n</xsl:stylesheet>",
    )
}

/// The canonicalised URL of a file in a scratch dir — what libxml2 stores on
/// the document and what `xsltCheckCycle` compares against (imports.c:75).
fn url_of(dir: &std::path::Path, name: &str) -> String {
    crate::parse::parser::canonic_path(&dir.join(name).to_string_lossy())
}

// ------------------------------------------------------------------
// The XSLT_GET_IMPORT chain merge (imports.h:27/40).
// ------------------------------------------------------------------

/// An identity sheet with imports (DOCUMENT order) + one `xsl:output`
/// carrying `attrs` (empty attrs → a bare `<xsl:output/>`, still valid).
fn sheet_with_output(attrs: &str, imports: &[&str]) -> String {
    let imports: String = imports
        .iter()
        .map(|h| format!("  <xsl:import href=\"{h}\"/>\n"))
        .collect();
    IDENT_XSL
        .replace(
            "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">",
            &format!("xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n{imports}"),
        )
        .replace(
            "</xsl:stylesheet>",
            &format!("  <xsl:output {attrs}/>\n</xsl:stylesheet>"),
        )
}

// ------------------------------------------------------------------
// xsl:include — the included root is parsed INTO the principal;
// its templates/variables/keys fold in (NO precedence chain like import).
// ------------------------------------------------------------------

/// An identity sheet carrying `hrefs` as includes (DOCUMENT order).
fn sheet_with_includes(hrefs: &[&str]) -> String {
    let includes: String = hrefs
        .iter()
        .map(|h| format!("  <xsl:include href=\"{h}\"/>\n"))
        .collect();
    IDENT_XSL.replace(
        "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">",
        &format!("xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n{includes}"),
    )
}

// The parent's exclusion stack rides into the include's
// preprocessing. libxslt parses the included root THROUGH the parent style
// (imports.c:252-265), so xslt.c:6487 pushes the INCLUDED root's hrefs onto
// the PARENT's exclPrefixTab BEFORE the included tree's walk — the parent's
// accumulated exclusions are in scope while the included tree is
// preprocessed. `compile_inner` seeds its preprocessing stack with
// `extra_excl ∪` its own root table. These tests call `compile_inner` on an
// included document directly (the merge in `compile_at` would hide the
// relocation) and inspect the tree.
const INC_EXCL_BODY: &str = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">
    <out xmlns:foo="urn:foo">x</out>
  </xsl:template>
</xsl:stylesheet>
"#;

fn decl_hrefs(doc: &Document, node: NodeId) -> Vec<String> {
    doc.namespace_declarations(node)
        .iter()
        .map(|&n| doc.get(n).value.clone().unwrap_or_default())
        .collect()
}

/// The spine's kinds and the token boundary at each position,
/// in one place — the shapes below differ only in where the include sits.
fn spine_view(s: &Stylesheet) -> (Vec<TopLevelKind>, Vec<u32>) {
    let kinds = s
        .top_level
        .iter()
        .map(|&(k, _)| k)
        .collect::<Vec<TopLevelKind>>();
    let upto = s
        .top_level
        .iter()
        .map(|&(_, n)| *s.ext_upto.get(&n).expect("every spine node has a boundary"))
        .collect::<Vec<u32>>();
    (kinds, upto)
}

// ------------------------------------------------------------------
// The `xsl:include` ELEMENT's own xml:base resolves its @href.
// imports.c:225-226 — `xmlNodeGetBase(style->doc, cur)` walks the ELEMENT's
// ancestor chain (its own xml:base, then the stylesheet root's, then the
// document URL), NOT merely the style's document URL.
// ------------------------------------------------------------------

/// An identity sheet whose ROOT carries `root_attrs` and whose top level is
/// the raw `body` — an include/import element usually carries its own
/// xml:base.
fn sheet_with_raw_top(root_attrs: &str, body: &str) -> String {
    IDENT_XSL.replace(
        "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">",
        &format!("xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\"{root_attrs}>\n{body}"),
    )
}

/// A sheet declaring one global named `name` — the marker that says WHICH
/// file a load pulled in (two candidates, one winner).
fn sheet_with_var(name: &str) -> String {
    IDENT_XSL.replace(
        "</xsl:stylesheet>",
        &format!("  <xsl:variable name=\"{name}\"/>\n</xsl:stylesheet>"),
    )
}

/// `scratch` + a `sub/` directory ready for a nested include file.
fn scratch_sub(name: &str) -> std::path::PathBuf {
    let dir = scratch(name);
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    dir
}

// ------------------------------------------------------------------
// Nested imports/includes INSIDE an included doc fold into
// the PRINCIPAL too (libxslt parses each included root through the
// parent style, imports.c:252-265 → xsltParseStylesheetTop).
// ------------------------------------------------------------------

/// inc2.xsl: a distinctive child sheet (key, global, `b` template).
const NESTED_CHILD: &str = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:key name="kGrand" match="*" use="@id"/>
  <xsl:variable name="vGrand"/>
  <xsl:template match="b"><BB/></xsl:template>
</xsl:stylesheet>
"#;

// ------------------------------------------------------------------
// xsl:include TEMPLATE precedence. libxslt parses an included
// root THROUGH the parent style AT the xsl:include element's position
// (imports.c:265 → xslt.c:6219), so the included templates are registered
// THERE — not appended after all of the principal's own. An equal-priority
// tie is therefore decided by PARSE order: the template registered LAST
// wins (pattern.c:2173/2194 head-inserts a later registration FIRST).
// ------------------------------------------------------------------

/// A minimal stylesheet carrying `body` as its top level.
fn sheet_body(body: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" \
             xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n{body}\n</xsl:stylesheet>\n"
    )
}

/// Every registered template's `@match`, in REGISTRATION order.
fn registered_matches(s: &Stylesheet) -> Vec<String> {
    s.registry
        .templates
        .iter()
        .map(|t| {
            plain_attr(&s.doc, t.elem, "match")
                .unwrap_or("")
                .to_string()
        })
        .collect()
}

// ------------------------------------------------------------------
// An `xsl:include` of a LITERAL-RESULT stylesheet. libxslt does
// NOT re-parse the included root as a top-level `xsl:template` —
// `xsltParseStylesheetInclude` (imports.c:265) calls
// `xsltParseStylesheetProcess`, whose `literal_result` branch
// (xslt.c:6519-6544) builds the implicit template DIRECTLY:
// `template->match = "/"`, `template->elem = (xmlNodePtr) doc`,
// `template->content = doc->children`. Re-reading `@match`/`@name` off the
// DOCUMENT node (what `add_template` does) fails the whole load.
// ------------------------------------------------------------------

/// A literal-result stylesheet root carrying `body`.
fn literal_sheet(body: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n<page xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" \
             xsl:version=\"1.0\">{body}</page>\n"
    )
}

// ------------------------------------------------------------------
// An included root's `forwards_compatible` folds into the PARENT.
// libxslt parses the included root THROUGH the parent style (imports.c:265 →
// xsltParseStylesheetProcess), so a non-1.0/1.1 version in the included root
// sets the PARENT's `forwards_compatible` (xslt.c:6146 stylesheet root /
// 6522 literal-result root), relaxing the unknown-top-level-element rejection
// (xslt.c:6246). POSITION matters — the flag is set when the include is
// PARSED, so only unknown elements at/after the include's position are
// relaxed. Imports do NOT propagate (an imported doc is its own style).
// ------------------------------------------------------------------

/// A version-2.0 `xsl:stylesheet` root carrying `body`.
fn sheet_v2(body: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"2.0\" \
             xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n{body}\n</xsl:stylesheet>\n"
    )
}

/// A literal-result stylesheet root carrying `xsl:version="2.0"`.
fn literal_sheet_v2(body: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n<page xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" \
             xsl:version=\"2.0\">{body}</page>\n"
    )
}

// ------------------------------------------------------------------
// Includes INSIDE an imported document fold into the imported
// style (libxslt parses an imported doc as its own style — xslt.c:6565 →
// xsltParseStylesheetUser → xsltParseStylesheetTop — so its xsl:include
// elements run xsltParseStylesheetInclude against the IMPORTED style, and
// its templates/globals/keys become chain-reachable via import_chain).
// ------------------------------------------------------------------

/// IDENT_XSL carrying `include` right after the root tag (no variable).
fn ident_with_include(href: &str) -> String {
    IDENT_XSL.replace(
        "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">",
        &format!(
            "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  <xsl:include href=\"{href}\"/>"
        ),
    )
}

// ------------------------------------------------------------------
// The arena merge — imported documents are absorbed into
// the principal arena with an index rebase. Behaviourally neutral: the
// principal's indices never move and lookup still walks only its registry.
// ------------------------------------------------------------------

/// A child sheet carrying a key, a global and a template whose literal
/// result element carries an `xml:`-prefixed attribute (the xml_ns remap).
const MERGE_CHILD: &str = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:key name="kChild" match="*" use="@id"/>
  <xsl:variable name="vChild"/>
  <xsl:template match="/">
    <out xml:space="preserve"/>
  </xsl:template>
</xsl:stylesheet>
"#;

/// Count the nodes of one kind reachable from the document root.
fn count_kind(s: &Stylesheet, kind: NodeKind) -> usize {
    s.doc
        .document_order()
        .iter()
        .filter(|&&n| s.doc.get(n).kind == kind)
        .count()
}

/// Count whitespace-only text nodes reachable from the document root.
fn count_blank_text(s: &Stylesheet) -> usize {
    s.doc
        .document_order()
        .iter()
        .filter(|&&n| {
            s.doc.get(n).kind == NodeKind::Text
                && is_blank(s.doc.get(n).value.as_deref().unwrap_or(""))
        })
        .count()
}

/// Count reachable elements with a given local name.
fn count_element_named(s: &Stylesheet, name: &str) -> usize {
    s.doc
        .document_order()
        .iter()
        .filter(|&&n| s.doc.get(n).kind == NodeKind::Element && s.doc.get(n).name == name)
        .count()
}

// --- Top-level variable/param compilation ------------------------

const GV_XSL: &str = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  {globals}
  <xsl:template match="/"/>
</xsl:stylesheet>
"#;

fn with_globals(globals: &str) -> String {
    GV_XSL.replace("{globals}", globals)
}

// --- The global variable/param diagnostics ---------------- Probed against the judge (p1-p23).

/// The recorded messages, in order — the shape every test below compares.
fn diag_msgs(diags: &[CompileDiag]) -> Vec<String> {
    diags.iter().map(|d| d.message.clone()).collect()
}

// --- xsl:output compile-time settings ---------------------------

fn compile_with_output(attrs: &str) -> Result<Stylesheet, Error> {
    let xsl = IDENT_XSL.replace(
        "</xsl:stylesheet>",
        &format!("  <xsl:output {attrs}/>\n</xsl:stylesheet>"),
    );
    compile(&xsl)
}

// ------------------------------------------------------------------
// xsl:strip-space / xsl:preserve-space compilation (SpaceRules).
// ------------------------------------------------------------------

fn strip_sheet(body: &str) -> String {
    format!(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:p="urn:p">
{body}
<xsl:template match="/"/>
</xsl:stylesheet>
"#
    )
}

// ------------------------------------------------------------------
// xsl:key compilation (`parse_keys`, compile.rs).
// ------------------------------------------------------------------

fn key_sheet(keys: &str) -> String {
    IDENT_XSL.replace("</xsl:stylesheet>", &format!("{keys}\n</xsl:stylesheet>"))
}

/// The same sheet with an extra `xmlns:p="urn:p"` on the root, for the
/// prefixed-key-name cases.
fn key_sheet_p(keys: &str) -> String {
    key_sheet(keys).replace(
        r#"xmlns:xsl="http://www.w3.org/1999/XSL/Transform">"#,
        r#"xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:p="urn:p">"#,
    )
}

// ------------------------------------------------------------------
// xsl:namespace-alias (namespaces.c:180-286) and the compile-time
// defaultAlias rebinding it feeds (xslt.c:5035-5039).
// ------------------------------------------------------------------

fn alias_sheet(body: &str, root_ns: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" \
xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\"{root_ns}>\n{body}\n</xsl:stylesheet>\n"
    )
}

/// The href of the namespace `node` is bound to (None = unbound).
fn bound_href(doc: &Document, node: NodeId) -> Option<String> {
    doc.get(node)
        .ns
        .map(|ns| doc.get(ns).value.clone().unwrap_or_default())
}

/// The first ELEMENT child of `node` (template bodies start with a text node).
fn first_element(doc: &Document, node: NodeId) -> NodeId {
    doc.children(node)
        .iter()
        .copied()
        .find(|&c| doc.get(c).kind == NodeKind::Element)
        .unwrap()
}

// ------------------------------------------------------------------
// The `#default` alias reaching an INCLUDED literal-result root's
// body (xslt.c:6537 xsltParseTemplateContent(ret, doc) → :5035-5039).
// ------------------------------------------------------------------

/// A literal-result document (its ROOT is a literal element carrying
/// `xsl:version`) — the shape libxslt accepts as an LRE stylesheet.
fn lre_doc(root_attrs: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n\
<out xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\"{root_attrs} \
xsl:version=\"1.0\">text</out>\n"
    )
}

/// The NodeId of an INCLUDED literal-result root's document node — the
/// `LiteralResultTemplate` spine entry.
fn included_lre_doc_node(s: &Stylesheet) -> NodeId {
    s.top_level
        .iter()
        .find(|&&(k, _)| k == TopLevelKind::LiteralResultTemplate)
        .map(|&(_, n)| n)
        .expect("the included literal-result root contributes a spine entry")
}

// ------------------------------------------------------------------
// xsl:decimal-format compilation — xsltNewDecimalFormat
// (xslt.c:274-300), xsltDecimalFormatGetByName/GetByQName (xslt.c:358-408)
// and xsltParseStylesheetDecimalFormat (xslt.c:1414-1530).
// ------------------------------------------------------------------

/// The identity sheet with `body` as the FIRST children of the root (the
/// declarations run before the template, document order).
fn sheet_with(body: &str) -> String {
    IDENT_XSL.replace(
        "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">",
        &format!("xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n{body}"),
    )
}

// ------------------------------------------------------------------
// xsltNamespaceAlias's diagnostics (namespaces.c:200-255, the LIVE non-refactored branch) — four
// WARNING arms, NONE failing the load, printed at the element's position during the top-level walk
// (xslt.c:6243-6244). Probed.
// ------------------------------------------------------------------

/// The context line every namespace-alias arm prints (xsltutils.c:780):
/// the ELEMENT's own file/line/name — `sheet_with` puts the body on line 3.
const ALIAS_CTX: &str = "compilation error: file style.xsl line 3 element namespace-alias";

// ------------------------------------------------------------------
// xsltParseTemplateContent's xsl:text diagnostics
// (xslt.c:4932-5020) and its preproc twin (preproc.c:840-851).
// ------------------------------------------------------------------

/// A stylesheet whose ONLY template is `match="/"` with `body` inside it —
/// the template (and everything in `body`) sits on LINE 3.
fn tmpl_sheet(body: &str) -> String {
    format!(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/">{body}</xsl:template>
</xsl:stylesheet>
"#
    )
}

/// The same with `ns` declared on the ROOT (line 2), so `body` stays on
/// line 3.
fn tmpl_sheet_ns(ns: &str, body: &str) -> String {
    format!(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" {ns}>
  <xsl:template match="/">{body}</xsl:template>
</xsl:stylesheet>
"#
    )
}

/// A GLOBAL VARIABLE on line 3 whose body is `body` (variables.c:2090 walks
/// it through xsltParseTemplateContent too).
fn global_sheet(body: &str) -> String {
    format!(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:variable name="v">{body}</xsl:variable>
  <xsl:template match="/"><xsl:value-of select="$v"/></xsl:template>
</xsl:stylesheet>
"#
    )
}

/// The context line both xsl:text sites print (xsltutils.c:694-698): the
/// `xsl:text` node's own file/line/name.
const TEXT_CTX: &str = "compilation error: file style.xsl line 3 element text";

/// An identity sheet with top-level `body` on line 3, so a
/// diagnostic's context line reads `line 3`.
fn attrset_sheet(body: &str) -> String {
    format!(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  {body}
  <xsl:template match="/"><out/></xsl:template>
</xsl:stylesheet>
"#
    )
}

// ---- -------------------------------------------------------
//
// Each loader has FOUR rejecting arms — missing `@href` (imports.c:130-131 / :220-221), `invalid
// URI reference` (:138-139 / :228-229), the security read denial (:156-158, import only) and
// `unable to load` (:166-167 / :238-239). Every one is `xsltTransformError(NULL, style, cur, …)`,
// so the judge prints `xsltPrintErrorContext`'s line THROUGH the element (xsltutils.c:780) and then
// the message (:782), AT the element's own position — ahead of any later element's pair. Probed.

/// The `Error::Stylesheet` text of a failed load: empty when all reasons are in the diagnostics, because the
/// command line program prints it after them.
fn reject_text(r: &Result<Stylesheet, Error>) -> String {
    match r {
        Err(Error::Stylesheet(m)) => m.clone(),
        Err(e) => panic!("expected a Stylesheet error, got {e}"),
        Ok(_) => panic!("expected an error, compiled ok"),
    }
}

/// A principal whose line 3 is `<{tag}{attrs}/>` and whose line 4 is a key with no `use` — the same
/// later-element shape the probe used, so the pair a failing load records can be checked for
/// POSITION against a LATER element's pair. The failing import/include `continue`s to the next
/// sibling (xslt.c:6165-6166 / 6220-6221), so the later element IS still walked.
fn sheet_with_failing_load(tag: &str, attrs: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  \
<{tag}{attrs}/>\n  <xsl:key name=\"k\" match=\"r\"/>\n</xsl:stylesheet>\n"
    )
}

/// Assert that `message` is reported about `tag` on `line`, AHEAD of the later
/// `xsl:key` pair.
fn check_reject_pair(diags: &[CompileDiag], tag: &str, line: u32, message: &str) {
    let lines = compile_diag_lines(diags);
    assert_eq!(lines.len(), 4, "got: {lines:?}");
    assert!(
        lines[0].ends_with(&format!("line {line} element {tag}"))
            && lines[0].contains("style.xsl line"),
        "got: {}",
        lines[0]
    );
    assert_eq!(lines[1], message);
    assert!(
        lines[2].ends_with("line 4 element key") && lines[2].contains("style.xsl line"),
        "got: {}",
        lines[2]
    );
    assert_eq!(lines[3], "xsl:key : error missing use");
}
