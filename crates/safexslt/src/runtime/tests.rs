//! Unit tests of `runtime.rs` and its modules.

mod attribute_sets;
mod copying;
mod copying_2;
mod document_function;
mod errors;
mod errors_2;
mod errors_3;
mod exslt_functions;
mod fixed;
mod fragments;
mod func_elements;
mod functions;
mod general;
mod globals;
mod hostfn;
mod instructions;
mod keys;
mod messages;
mod numbering;
mod output_documents;
mod result_nodes;
mod run;
mod sequence;
mod sort;
mod templates;
mod variables;

use super::*;
use crate::lookup::get_template;
use crate::parse::parse;
use safexslt_xpath::eval::Kind;

const XSLT: &str = "http://www.w3.org/1999/XSL/Transform";

fn sheet(body: &str) -> String {
    format!(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="{XSLT}" xmlns:p="urn:p">
{body}
</xsl:stylesheet>
"#
    )
}

fn compile(xsl: &str) -> Stylesheet {
    let doc = parse(xsl.as_bytes()).unwrap();
    Stylesheet::compile(doc).unwrap()
}

fn src(xml: &str) -> Document {
    parse(xml.as_bytes()).unwrap()
}

fn run(xsl: &str, xml: &str) -> Result<Document, Error> {
    let style = Stylesheet::compile(parse(xsl.as_bytes()).unwrap())?;
    let mut doc = src(xml);
    apply_stylesheet(&style, &mut doc, &[])
}

/// Run `f` on a 64 MiB-stack thread — the reservation the PRODUCT gives every
/// transform (lib.rs `TRANSFORM_STACK`, used by `runaway_recursion_is_stopped_
/// at_max_depth_not_crashed` above) and that the xpath crate already gives its
/// recursion-limit tests (safexslt-xpath eval.rs:4358, parser.rs:1489).
///
/// A DEEP-RECURSION test that calls [`run`] directly would otherwise run on
/// libtest's 2 MiB thread, and a Rust frame per level costs far more than
/// libxslt's C frame — so the chain sits AT that limit and overflows
/// nondeterministically (`STATUS_STACK_OVERFLOW` 0xc00000fd, which aborts the
/// whole test binary and fails the gate). The assertion is unchanged; only the
/// thread's stack moved. Added after the
/// gate died on `dyn_map_recursion_answers_an_empty_node_set` twice with a diff
/// that never touches `runtime`.
fn on_deep_stack<F, T>(f: F) -> T
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn the deep work")
        .join()
        .expect("the deep work must not panic")
}

/// The result tree's text — the default rules only emit text, and
/// `string_value` concatenates exactly the text descendants.
fn text_of(doc: &Document) -> String {
    doc.string_value(doc.root())
}

/// Serialize the result tree WITHOUT the declaration line — the element
/// output only (`serialize_document` appends the trailing newline). Used by
/// the literal-result-element tests, which check element names,
/// attributes and namespace declarations.
fn ser(doc: &Document) -> String {
    let opts = crate::serialize::SaveOptions {
        omit_xml_declaration: true,
        ..Default::default()
    };
    String::from_utf8(crate::serialize::serialize_document(doc, &opts)).unwrap()
}

/// A stylesheet whose root carries `extra_ns` (e.g. ` xmlns:foo="urn:foo"`
/// or ` xmlns="urn:sd"`) — for the inherited-namespace cases. `extra_ns`
/// "" gives a stylesheet declaring only `xsl`.
fn sheet_ns(body: &str, extra_ns: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"{XSLT}\"{extra_ns}>\n{body}\n</xsl:stylesheet>\n"
    )
}

/// The three guards' entry text, with the limit forced low so the
/// site is reached on the test thread (the default 3000 needs the 64 MiB
/// stack, see `runaway_recursion_is_stopped_at_max_depth_not_crashed`).
fn stopped_at_depth(body: &str, max_depth: usize) -> Error {
    let xsl = sheet(body);
    let style = compile(&xsl);
    let doc = src("<doc/>");
    let mut ctx = TransformContext::new(&style, &doc).unwrap();
    ctx.max_depth = max_depth;
    ctx.run().unwrap_err()
}

/// Run `f` against a context built from `body` over `<doc/>`.
/// The dump is a pure builder (the two guard sites `eprint!` what it returns),
/// so a test pins it WITHOUT capturing stderr.
fn with_dump_ctx<R>(body: &str, f: impl FnOnce(&mut TransformContext) -> R) -> R {
    let style = compile(&sheet(body));
    let doc = src("<doc/>");
    let mut ctx = TransformContext::new(&style, &doc).unwrap();
    f(&mut ctx)
}

/// A stack element with a string value — only `name`/`kind` reach the dump.
fn dump_elem(name: &str, kind: VarKind) -> StackElem {
    StackElem {
        name: name.into(),
        ns_uri: None,
        value: Value::Str(name.to_string()),
        kind,
        fragments: Vec::new(),
        chain: Default::default(),
        failed: false,
    }
}

/// The line libxml2 writes for a VARIABLE reference whose prefix is unbound
/// (xpath.c:13119-13123, libxml2 2.11.9).
const UNBOUND_VAR_LINE: &str = "xmlXPathCompOpEval: variable nope bound to undefined prefix q";

/// The line libxml2 writes for a NODE TEST whose prefix is unbound
/// (xpath.c:12010-12015 `xmlXPathNodeCollectAndTest` -> :705 `xmlXPathErr`
/// -> the message table :624 `"Undefined namespace prefix\n"`, libxml2
/// 2.11.9). The message carries NO prefix name.
const UNBOUND_NODE_TEST_LINE: &str = "XPath error : Undefined namespace prefix";

// --- Chain-aware attribute-set resolution ----------------------

/// A unique scratch directory for one test's import files (the compile.rs
/// scratch precedent — parallel runs never collide).
fn attr_scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("safexslt_m211a_rt_{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A stylesheet importing `hrefs` (document order, right after the root
/// start tag — imports must precede every other element) with `body`.
fn import_sheet(hrefs: &[&str], body: &str) -> String {
    let imports: String = hrefs
        .iter()
        .map(|h| format!("  <xsl:import href=\"{h}\"/>\n"))
        .collect();
    format!(
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"{XSLT}\">\n{imports}{body}\n</xsl:stylesheet>\n"
    )
}

/// Compile `style.xsl` from a scratch dir with the file path as base URI,
/// then apply it to `xml` — the engine-start resolution errors (recursion)
/// surface from `apply_stylesheet`, exactly like the CLI's exit 6.
fn run_attr_scratch(dir: &std::path::Path, xml: &str) -> Result<Document, Error> {
    let base = dir.join("style.xsl").to_string_lossy().into_owned();
    let bytes = std::fs::read(dir.join("style.xsl")).unwrap();
    let doc =
        crate::parse::parse_at(&bytes, Some(&base), crate::parse::XSLT_PARSE_OPTIONS).unwrap();
    let style = Stylesheet::compile_at(doc, Some(&base)).unwrap();
    let mut src_doc = src(xml);
    apply_stylesheet(&style, &mut src_doc, &[])
}

// --- Param defaults + the `fake` write check (bug-201/215) --

const FUNC_F_NS: &str = " xmlns:func=\"http://exslt.org/functions\" xmlns:f=\"f.uri\" extension-element-prefixes=\"func\"";

// --- The extension-element MARK follows the parsing style ------

/// Write an import + principal pair and compile the principal. The import
/// carries `extra` (its own root attributes) and the principal carries
/// `principal_extra`; both bind `f` so the func qname resolves the same.
fn import_mark_pair(
    name: &str,
    import_extra: &str,
    principal_extra: &str,
    principal_body: &str,
) -> Stylesheet {
    let dir = attr_scratch(name);
    std::fs::write(
        dir.join("imp.xsl"),
        format!(
            "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" \
                 xmlns:xsl=\"{XSLT}\"{import_extra}>\n<func:function name=\"f:hello\">\n\
                 <func:result select=\"'hi'\"/>\n</func:function>\n</xsl:stylesheet>\n"
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        format!(
            "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" \
                 xmlns:xsl=\"{XSLT}\"{principal_extra}>\n  <xsl:import href=\"imp.xsl\"/>\n  \
                 {principal_body}\n</xsl:stylesheet>\n"
        ),
    )
    .unwrap();
    let base = dir.join("style.xsl").to_string_lossy().into_owned();
    let bytes = std::fs::read(dir.join("style.xsl")).unwrap();
    let doc =
        crate::parse::parse_at(&bytes, Some(&base), crate::parse::XSLT_PARSE_OPTIONS).unwrap();
    Stylesheet::compile_at(doc, Some(&base)).unwrap()
}

const IMPORT_TOKENS: &str = " xmlns:func=\"http://exslt.org/functions\" \
                                xmlns:f=\"f.uri\" extension-element-prefixes=\"func\"";
/// The principal binds `func` and `f` but declares NO
/// `extension-element-prefixes` — the token is the import's.
const PRINCIPAL_NO_TOKEN: &str = " xmlns:func=\"http://exslt.org/functions\" \
                                     xmlns:f=\"f.uri\"";

// --- The `func:function` BODY is precomputed at load ---------

const FUNC_NS: &str = " xmlns:func=\"http://exslt.org/functions\" xmlns:f=\"f.uri\" extension-element-prefixes=\"func\"";

/// A stylesheet whose ONLY `func:function` body is `body`, plus a template
/// that never calls it — the body is instantiated by nothing, so any
/// failure here is a LOAD-TIME one.
fn func_body_sheet(body: &str) -> String {
    sheet_ns(
        &format!(
            "  <func:function name=\"f:total\">{body}</func:function>\n  <xsl:template match=\"/\"><o>ok</o></xsl:template>"
        ),
        FUNC_NS,
    )
}

// --- `exsltFuncResultComp`'s `@select` precompilation ----------

/// The `func:result` nodes of [`func_body_sheet`]'s body, in document order.
fn func_result_nodes(style: &Stylesheet) -> Vec<NodeId> {
    let def = &style.func_defs[0];
    style
        .doc
        .children(def.node)
        .iter()
        .copied()
        .filter(|&k| {
            style.doc.get(k).name == "result"
                && style.doc.namespace_uri(k) == Some(crate::extensions::EXSLT_FUNCTIONS_NAMESPACE)
        })
        .collect()
}

// ------------------------------------------------------------------
// The EXSLT common module (libexslt/common.c) — `exsl:node-set`
// and `exsl:object-type`.
// ------------------------------------------------------------------

const EXSL: &str = " xmlns:exsl=\"http://exslt.org/common\"";
// (libexslt/crypto.c:486-567). Oracle-locked by own/hash.
// ------------------------------------------------------------------

/// The crypto module's declaration. No
/// `extension-element-prefixes`: the module registers no ELEMENT, and a
/// function resolves by URI anyway (the same shape exslt/dynamic writes).
const CRYPTO: &str = " xmlns:crypto=\"http://exslt.org/crypto\"";

// ------------------------------------------------------------------
// The libexslt DYNAMIC module's `dyn:map`
// (libexslt/dynamic.c:98-278). Oracle-locked by own/dyn-map; the
// probe set p1-p8 (target/probe-m34b2/) all matched the real xsltproc
// before the port, and dynmap.out / recursion.out are the judge shapes.
// ------------------------------------------------------------------

/// The dynamic declaration WITH `exclude-result-prefixes`, as
/// exslt/dynamic's own dynmap.xsl/recursion.xsl write it: the result tree
/// carries no leftover xmlns:dyn declaration (the ser()-based tests below
/// check exact bytes).
const DYNX: &str = " xmlns:dyn=\"http://exslt.org/dynamic\" exclude-result-prefixes=\"dyn\"";

// ------------------------------------------------------------------
// The EXSLT strings module's tokenize/split (libexslt/strings.c:26 and :130). Both BUILD a fragment
// of <token> elements, so they are hosted on CtxtFns, not the static extras table. The scan shapes
// were oracle-probed first (28 shapes, all rc/bytes recorded there); own/exslt-strings-tokenize and
// own/exslt-strings-split lock the end-to-end behaviour.
// ------------------------------------------------------------------

const STR: &str = " xmlns:str=\"http://exslt.org/strings\" exclude-result-prefixes=\"str\"";

// The THREE registration lists libxslt uses, verbatim.
const M32_SETS: &[&str] = &[
    "difference",
    "intersection",
    "distinct",
    "has-same-node",
    "leading",
    "trailing",
];
const M32_STRS: &[&str] = &[
    "tokenize",
    "split",
    "encode-uri",
    "decode-uri",
    "padding",
    "align",
    "concat",
    "replace",
];
const M32_MATH: &[&str] = &[
    "min", "max", "highest", "lowest", "constant", "random", "abs", "sqrt", "power", "log", "sin",
    "cos", "tan", "asin", "acos", "atan", "atan2", "exp",
];

// ------------------------------------------------------------------
// The EXSLT strings module's `replace` (libexslt/strings.c:597). Its result comes from
// `exsltStrReturnString` (:555-586) — a fragment holding ONE text node — so it is hosted on CtxtFns
// beside tokenize/split. EVERY shape below was oracle-probed first (31 shapes, rc + bytes recorded
// there); the expectations are the oracle's own answers, and own/exslt-strings-replace locks the
// end-to-end behaviour against libxslt's replace.1.
// ------------------------------------------------------------------

fn str_vec(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

// ------------------------------------------------------------------
// document_elem — output/write/document file writing. Every expected behaviour below was probed
// against the oracle. Files land in the gitignored repo-root `target/` (the cargo-test cwd is the
// crate root, crates/safexslt) and a FileGuard removes them even on panic.
// ------------------------------------------------------------------

const XT: &str = " xmlns:xt=\"http://www.jclark.com/xt\" extension-element-prefixes=\"xt\"";
const SAXON: &str = " xmlns:saxon=\"http://icl.com/saxon\" extension-element-prefixes=\"saxon\"";
/// The dynamic module's declaration, WITHOUT
/// `extension-element-prefixes` (as exslt/dynamic's own stylesheets write
/// it): irrelevant for FUNCTIONS, which resolve by URI.
const DYN: &str = " xmlns:dyn=\"http://exslt.org/dynamic\"";
const REDIRECT: &str = " xmlns:redirect=\"org.apache.xalan.xslt.extensions.Redirect\" extension-element-prefixes=\"redirect\"";

/// A gitignored output path under the repo-root `target/`. FORWARD slashes
/// only: a backslash is not a valid URI character and would be escaped.
fn tmp_path(name: &str) -> String {
    format!("../../target/extdoc-ut-{name}.xml")
}

/// Removes the file on drop (even on panic) so a failed assertion leaves
/// no litter behind.
struct FileGuard(String);

impl Drop for FileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Removes a directory a test's stylesheet CREATED. `remove_dir`
/// refuses a non-empty one, so it can never take a neighbour's file with it.
struct DirGuard(std::path::PathBuf);

impl Drop for DirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir(&self.0);
    }
}

fn read_path(path: &str) -> String {
    String::from_utf8(std::fs::read(path).unwrap()).unwrap()
}

// ---- The two RUNTIME `xsltGetQNameURI` re-resolutions ---

/// Nothing is bound (the sheets below declare no prefix but `xsl`).
fn nothing_bound(_prefix: &str) -> bool {
    false
}

/// A run with xsltproc's `-o` path. The difftest
/// never passes `-o`, so this is the only way the base is observable.
fn run_with_output(xsl: &str, xml: &str, output: Option<&str>) -> Result<Document, Error> {
    let style = compile(xsl);
    let mut doc = src(xml);
    apply_stylesheet_with_limits(&style, &mut doc, &[], Limits::default(), output)
}

// ---- The security block at transform.c:3488-3499 --------------

/// The CLI's road — [`apply_stylesheet_with_opts`] over a security block
/// (transform.c:697 copies `xsltGetDefaultSecurityPrefs()` onto the context,
/// xsltproc.c:629-646 fills its slots).
fn run_sec(xsl: &str, xml: &str, sec: &SecurityPrefs) -> Result<Document, Error> {
    let style = compile(xsl);
    let mut doc = src(xml);
    apply_stylesheet_with_opts(
        &style,
        &mut doc,
        &[],
        Limits::default(),
        None,
        crate::parse::XSLT_PARSE_OPTIONS,
        false,
        sec,
        None,
        None,
        // The test roads carry no host-extension hook.
        None,
        // Nor a lookup hook.
        None,
        // Nor a security hook.
        None,
        // Nor the host-function hooks.
        None,
        None,
        // Nor a host document loader.
        None,
        // Nor the EXSLT registration hook.
        None,
    )
}

/// The capi's road: the same run with a HOST security hook
/// installed (the hook REPLACES the engine's block, exactly as
/// `xsltSetCtxtSecurityPrefs` replaces `ctxt->sec` in libxslt).
fn run_sec_hooked(xsl: &str, xml: &str, hook: HostSecHook) -> Result<Document, Error> {
    let style = compile(xsl);
    let mut doc = src(xml);
    apply_stylesheet_with_opts(
        &style,
        &mut doc,
        &[],
        Limits::default(),
        None,
        crate::parse::XSLT_PARSE_OPTIONS,
        false,
        &SecurityPrefs::default(),
        None,
        None,
        None,
        None,
        Some(hook),
        // Nor the host-function hooks — the security hook is the subject here.
        None,
        None,
        // Nor a host document loader.
        None,
        // Nor the EXSLT registration hook.
        None,
    )
}

/// `--nowrite`'s block (xsltproc.c:629-636): WRITE_FILE + CREATE_DIRECTORY +
/// WRITE_NETWORK all become `xsltSecurityForbid`.
fn forbidding() -> SecurityPrefs {
    SecurityPrefs {
        write_file: crate::parse::parser::SecCheck::Forbid,
        create_dir: crate::parse::parser::SecCheck::Forbid,
        write_network: crate::parse::parser::SecCheck::Forbid,
    }
}

/// Run one `xt:document` shape and assert it FAILS with the logged
/// "unsupported method xhtml" (transform.c:3703-3704 → transform.c:6173).
fn run_xhtml_doc(name: &str, method: &str, extra: &str, body: &str) -> String {
    let path = tmp_path(&format!("doc-method-{name}"));
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{path}" method="{method}"{extra}>{body}</xt:document></r></xsl:template>"#
        ),
        &format!("{XT} xmlns:p=\"urn:p\""),
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert!(
        format!("{err:?}").contains("unsupported method xhtml"),
        "method={method}: {err:?}"
    );
    read_path(&path)
}

// ------------------------------------------------------------------
// The html DTD child. transform.c:3686-3697 builds the html result with `htmlNewDoc` (an id SET) or
// `htmlNewDocNoDtD`, and `xmlCreateIntSubset` links a DTD node into `doc->children`
// (HTMLparser.c:2256-2265) whenever either id is non-NULL — so `xsltSaveResultToFilename` OPENS the
// file (xsltutils.c:1748) even when the content is EMPTY, while `xsltSaveResultTo`'s DTD-only arm
// (:1573-1576) writes NOTHING into it. Every expectation below was probed against the oracle.
// ------------------------------------------------------------------

/// An EMPTY-content document element: `attrs` goes on the `xt:document`.
fn doc_elem_empty(name: &str, attrs: &str, ns: &str) -> String {
    let path = tmp_path(name);
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{path}" {attrs}></xt:document></r></xsl:template>"#
        ),
        ns,
    );
    run(&xsl, "<doc/>").unwrap();
    path
}

/// Run a sheet with command-line parameters (`--param`).
fn run_params(xsl: &str, xml: &str, params: &[Param]) -> Result<Document, Error> {
    let style = compile(xsl);
    let mut doc = src(xml);
    apply_stylesheet(&style, &mut doc, params)
}

// --- An include-SPANNING duplicate global --------------

/// A scratch dir with `style.xsl` (the principal body) plus the included
/// files — the include half of [`import_chain_dir`], for the merged
/// `globals` order. Compiled WITHOUT running by [`compile_chain_dir`], or
/// run by [`run_attr_scratch`].
fn include_dir(name: &str, principal: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
    let dir = attr_scratch(name);
    std::fs::write(dir.join("style.xsl"), sheet(principal)).unwrap();
    for (rel, body) in files {
        std::fs::write(dir.join(rel), sheet(body)).unwrap();
    }
    dir
}

/// The (name, include-file) pairs of a compiled stylesheet's merged globals,
/// in list order — the document order libxslt registers them in. `owner_url`
/// is the RESOLVED path (assert on the FILE
/// NAME, never the whole path), so only the last segment is kept; `None` =
/// the declaring chain style's own document.
fn global_shapes(style: &Stylesheet) -> Vec<(String, Option<String>)> {
    style
        .globals
        .iter()
        .map(|g| {
            let file = g
                .owner_url
                .as_deref()
                .map(|u| u.rsplit(['/', '\\']).next().unwrap_or(u).to_string());
            (g.name.clone(), file)
        })
        .collect()
}

/// Build a fragment whose processed nodes sit OUT of the input `<doc/>`'s
/// node range (0-2): `<x/>` shifts the interesting ones to 3+. The old
/// input-arena indexing would panic (or, with the guard, NotImplemented) —
/// the tests fail loudly on regression instead of silently passing.
fn frag_ctx<'a>(style: &'a Stylesheet, input: &'a Document) -> TransformContext<'a> {
    let ctx = TransformContext::new(style, input).unwrap();
    let mut frag = Document::with_doc(1);
    let _x = frag.new_element(frag.root(), "x"); // node 2 — index shift
    let foo = frag.new_element(frag.root(), "foo"); // node 3
    frag.push_text(foo, "text"); // node 4
    let b = frag.new_element(foo, "b"); // node 5
    frag.push_text(b, "elem"); // node 6
    ctx.fragments.borrow_mut().push(frag);
    ctx
}

// ---- xsl:attribute (attributes.c:748 / preproc.c:983) ---------
// Every expectation below is an oracle probe from our probes.

/// The first child element of the result tree (the `<r>` of the probes).
fn first_elem(doc: &Document) -> NodeId {
    doc.children(doc.root())
        .iter()
        .copied()
        .find(|&c| doc.get(c).kind == NodeKind::Element)
        .expect("a result element")
}

// --- xsl:attribute-set + use-attribute-sets ---------------------- (every expectation below
// mirrors an oracle probe)

const SET_A: &str =
    r#"<xsl:attribute-set name="s"><xsl:attribute name="a">v</xsl:attribute></xsl:attribute-set>"#;

// --- The literal-result attribute override (hasAttr dedup) -------

const SET_WC: &str = r#"<xsl:attribute-set name="a"><xsl:attribute name="w">1</xsl:attribute><xsl:attribute name="c">red</xsl:attribute></xsl:attribute-set>"#;

// --- xsl:sort ----------------------------------------------------

const NUM_XML: &str = "<nums><n><v>10</v></n><n><v>9</v></n><n><v>abc</v></n><n><v>-3</v></n><n><v> 5 </v></n><n><v>1e2</v></n></nums>";
const LANG_XML: &str = "<l><i><v>a</v></i><i><v>B</v></i><i><v>b</v></i><i><v>A</v></i></l>";
const STAB_XML: &str =
    "<l><i><v>a</v><w>1</w></i><i><v>a</v><w>2</w></i><i><v>b</v><w>3</w></i></l>";

/// The probe driver: apply-templates over `select` with `sorts`, emitting
/// `emit` from every matched node inside brackets.
fn apply_driver(sorts: &str, emit: &str, select: &str, match_: &str) -> String {
    sheet(&format!(
        r#"  <xsl:template match="/"><ul><xsl:apply-templates select="{select}">{sorts}</xsl:apply-templates></ul></xsl:template>
  <xsl:template match="{match_}"><li>[<xsl:value-of select="{emit}"/>]</li></xsl:template>"#
    ))
}

/// The FIRST element named `name` (depth-first from the
/// document root), for white-box tests that compile ONE instruction directly.
fn find_elem(doc: &Document, name: &str) -> NodeId {
    fn walk(doc: &Document, node: NodeId, name: &str) -> Option<NodeId> {
        let n = doc.get(node);
        if n.kind == NodeKind::Element && n.name == name {
            return Some(node);
        }
        for &c in doc.children(node) {
            if let Some(found) = walk(doc, c, name) {
                return Some(found);
            }
        }
        None
    }
    walk(doc, doc.root(), name).expect("the element must be present")
}

/// The MESSAGES of the [`PendingDiags`] payloads — the recorded text is
/// `context\nmessage`, so everything up to the first newline is dropped.
fn pending_msgs(pending: &PendingDiags) -> Vec<String> {
    pending
        .lines
        .iter()
        .map(|l| match l.text.find('\n') {
            Some(i) => l.text[i + 1..].to_string(),
            None => l.text.clone(),
        })
        .collect()
}

// ------------------------------------------------------------------
// xsltApplyStripSpaces — the input whitespace stripping.
// ------------------------------------------------------------------

const IDENTITY_TPL: &str = r#"<xsl:template match="@*|node()"><xsl:copy><xsl:apply-templates select="@*|node()"/></xsl:copy></xsl:template>"#;

// --- Chain-aware strip-space (imports.c:322/349-383) ---------

fn write_import(dir: &std::path::Path, name: &str, decl: &str) {
    std::fs::write(
            dir.join(name),
            format!(
                "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"{XSLT}\">\n{decl}\n</xsl:stylesheet>\n"
            ),
        )
        .unwrap();
}

// --- Key tables are PER DOCUMENT -------------------------------

/// A scratch dir with `style.xsl` plus the documents `document()` loads.
/// [`run_attr_scratch`] compiles `style.xsl` with its FILE PATH as the base
/// URI, so a one-argument `document('bib.xml')` resolves against the dir —
/// the same resolution the CLI gets (the harness runs with cwd =
/// the test directory).
fn doc_scratch(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
    let dir = attr_scratch(name);
    for (file, content) in files {
        std::fs::write(dir.join(file), content).unwrap();
    }
    dir
}

const BIB_XML: &str = "<?xml version=\"1.0\"?>\n<m><entry n=\"1\">bib</entry></m>\n";
const OTHER_XML: &str = "<?xml version=\"1.0\"?>\n<m><entry n=\"1\">other</entry></m>\n";

// ------------------------------------------------------------------
// key() whose CONTEXT NODE is a Result Tree Fragment.
//
// functions.c:512-546 reads `xpctxt->node->doc` and, when that doc is an
// RVT (`name[0] == ' '`, xsltInternals.h:47 — `XSLT_MARK_RES_TREE_FRAG`
// sets it to " fake node libxslt"), calls `xsltNewDocument` on the
// FRAGMENT instead of `xsltFindDocument`. The per-DocId tables
// already do that, because a fragment node carries its own DocId.
//
// The task assumed this was unreachable until exsl:node-set. It is NOT: the libxslt-namespace
// `node-set()` (extra.c:129-147) RETYPES an `XPATH_XSLT_TREE` value to `XPATH_NODESET`, so
// `lx:node-set($rtf)` hands back the fragment's container node and `xsl:for-each` can iterate it.
// exsl:node-set (libexslt/common.c:16-61) is a DIFFERENT function — it wraps a non-node-set
// argument in a fresh fragment — and stays. Oracle probed (21 shapes, all SAME); case
// tests/cases/key-rtf-context/.
// ------------------------------------------------------------------

const LX_NS: &str = r#" xmlns:lx="http://xmlsoft.org/XSLT/namespace""#;

/// A scratch dir holding `res.xml` (an NDATA entity `img` → "res.png") and
/// a `style.xsl` whose body is `body`; the input is `<doc/>` (no DOCTYPE,
/// so its own table answers "").
fn entity_doc_scratch(name: &str, body: &str) -> std::path::PathBuf {
    let dir = attr_scratch(name);
    std::fs::write(
            dir.join("res.xml"),
            "<?xml version=\"1.0\"?>\n<!DOCTYPE res [<!ENTITY img SYSTEM 'res.png' NDATA png>]>\n<res/>\n",
        )
        .unwrap();
    std::fs::write(dir.join("style.xsl"), sheet(body)).unwrap();
    dir
}

/// A scratch dir with a `res.xml` that declares BOTH an `img` entity and a
/// namespace on its root (the namespace axis needs a declaration
/// to be more than the `xml` node).
fn entity_ns_scratch(name: &str, body: &str) -> std::path::PathBuf {
    let dir = attr_scratch(name);
    std::fs::write(
            dir.join("res.xml"),
            "<?xml version=\"1.0\"?>\n<!DOCTYPE res [<!ENTITY img SYSTEM 'res.png' NDATA png>]>\n<res xmlns:r=\"urn:r\"/>\n",
        )
        .unwrap();
    std::fs::write(dir.join("style.xsl"), sheet(body)).unwrap();
    dir
}

// ------------------------------------------------------------------
// The registered function's OWN xsltTransformError line.
// ------------------------------------------------------------------

/// The reported text of a failing run, whatever the state decided.
fn reported_text(err: Error) -> String {
    match err {
        Error::Stopped(t) | Error::Runtime(t) => t,
        other => panic!("expected a stopped/runtime error, got {other:?}"),
    }
}

// --- The base URI of a ONE-argument document() ------------------

const TOP_DOC: &str = "<?xml version=\"1.0\"?>\n<data>TOP</data>\n";
const SUB_DOC: &str = "<?xml version=\"1.0\"?>\n<data>SUB</data>\n";
const DEEP_DOC: &str = "<?xml version=\"1.0\"?>\n<data>DEEP</data>\n";
/// `sub/sub/data.xml`, the file a doubled `xml:base` reaches. Its own
/// value is what makes the resolution observable now that a missing load no
/// longer fails the transform.
const SUBSUB_DOC: &str = "<?xml version=\"1.0\"?>\n<data>SUBSUB</data>\n";

/// A scratch dir holding `data.xml` (TOP), `sub/data.xml` (SUB) and
/// `sub/deep/data.xml` (DEEP), plus `style.xsl` = `sheet` with the root
/// carrying `attrs`. [`run_attr_scratch`] compiles the stylesheet from its
/// FILE path, so `doc->URL` is that path and a relative `xml:base` resolves
/// against its directory — exactly the shape a probe reaches through the CLI.
fn doc_base_scratch(name: &str, attrs: &str, body: &str) -> std::path::PathBuf {
    let dir = attr_scratch(name);
    std::fs::write(dir.join("data.xml"), TOP_DOC).unwrap();
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub").join("data.xml"), SUB_DOC).unwrap();
    std::fs::create_dir_all(dir.join("sub").join("deep")).unwrap();
    std::fs::write(dir.join("sub").join("deep").join("data.xml"), DEEP_DOC).unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        format!(
            "<?xml version=\"1.0\"?>\n\
                 <xsl:stylesheet version=\"1.0\"{attrs} xmlns:xsl=\"{XSLT}\">\n\
                 {body}\n\
                 </xsl:stylesheet>\n"
        ),
    )
    .unwrap();
    dir
}

/// Run one `document('data.xml')` stylesheet from a scratch dir and return
/// the serialized result — TOP / SUB / DEEP name the file that was loaded.
fn doc_base_run(name: &str, attrs: &str, body: &str) -> String {
    let dir = doc_base_scratch(name, attrs, body);
    ser(&run_attr_scratch(&dir, "<doc/>").unwrap())
}

const DOC_COPY: &str =
    r#"<xsl:template match="/"><xsl:copy-of select="document('data.xml')"/></xsl:template>"#;

// --- ctxt->parserOptions reaches a document() load ------------

/// A scratch dir with `doc.xml` (an internal ATTLIST default), `ext.dtd`
/// (the same default, reachable only through DTDLOAD) and `style.xsl` =
/// `document('doc.xml')`. [`run_doc_opts`] applies it under a chosen
/// parse-option set — documents.c:372 hands `ctxt->parserOptions` to the
/// loader, and xsltproc.c:379/:448 install the CLI's set on the context.
fn doc_opts_scratch(name: &str, external: bool) -> std::path::PathBuf {
    let dir = attr_scratch(name);
    let doctype = if external {
        "<!DOCTYPE r SYSTEM \"ext.dtd\">".to_string()
    } else {
        "<!DOCTYPE r [<!ATTLIST r x CDATA \"D\">]>".to_string()
    };
    std::fs::write(
        dir.join("doc.xml"),
        format!("<?xml version=\"1.0\"?>\n{doctype}\n<r/>\n"),
    )
    .unwrap();
    std::fs::write(dir.join("ext.dtd"), "<!ATTLIST r x CDATA \"D\">\n").unwrap();
    std::fs::write(
            dir.join("style.xsl"),
            "<?xml version=\"1.0\"?>\n\
             <xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n\
             <xsl:template match=\"/\"><out><xsl:copy-of select=\"document('doc.xml')/*\"/></out></xsl:template>\n\
             </xsl:stylesheet>\n",
        )
        .unwrap();
    dir
}

fn run_doc_opts(dir: &std::path::Path, opts: crate::parse::ParseOptions) -> String {
    let base = dir.join("style.xsl").to_string_lossy().into_owned();
    let bytes = std::fs::read(dir.join("style.xsl")).unwrap();
    let doc =
        crate::parse::parse_at(&bytes, Some(&base), crate::parse::XSLT_PARSE_OPTIONS).unwrap();
    let style = Stylesheet::compile_at(doc, Some(&base)).unwrap();
    let mut src_doc = src("<doc/>");
    let out = apply_stylesheet_with_opts(
        &style,
        &mut src_doc,
        &[],
        Limits::default(),
        None,
        opts,
        false,
        &SecurityPrefs::default(),
        None,
        None,
        // The test roads carry no host-extension hook.
        None,
        // Nor a lookup hook.
        None,
        // Nor a security hook.
        None,
        // Nor the host-function hooks.
        None,
        None,
        // Nor a host document loader.
        None,
        // Nor the EXSLT registration hook.
        None,
    )
    .unwrap();
    ser(&out)
}

// --- ctxt->xinclude reaches a document() load ----------------

/// A scratch dir whose `doc.xml` carries an `<xi:include>` of `inc.xml`
/// (itself with an internal ATTLIST default) and a stylesheet that copies
/// `document('doc.xml')/*`. documents.c:329 runs
/// `xmlXIncludeProcessFlags(doc, ctxt->parserOptions)` on the fresh load when
/// `ctxt->xinclude` is set, so the flag and the option set both show here.
fn doc_xi_scratch(name: &str) -> std::path::PathBuf {
    let dir = attr_scratch(name);
    std::fs::write(
        dir.join("doc.xml"),
        "<?xml version=\"1.0\"?>\n\
             <doc xmlns:xi=\"http://www.w3.org/2003/XInclude\">\
             <xi:include href=\"inc.xml\"/></doc>\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("inc.xml"),
        "<?xml version=\"1.0\"?>\n\
             <!DOCTYPE inc [<!ATTLIST inc kind CDATA \"K8\">]>\n\
             <inc>E</inc>\n",
    )
    .unwrap();
    std::fs::write(
            dir.join("style.xsl"),
            "<?xml version=\"1.0\"?>\n\
             <xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n\
             <xsl:template match=\"/\"><out><xsl:copy-of select=\"document('doc.xml')/*\"/></out></xsl:template>\n\
             </xsl:stylesheet>\n",
        )
        .unwrap();
    dir
}

fn run_doc_xi(dir: &std::path::Path, opts: crate::parse::ParseOptions, xinclude: bool) -> String {
    let base = dir.join("style.xsl").to_string_lossy().into_owned();
    let bytes = std::fs::read(dir.join("style.xsl")).unwrap();
    let doc =
        crate::parse::parse_at(&bytes, Some(&base), crate::parse::XSLT_PARSE_OPTIONS).unwrap();
    let style = Stylesheet::compile_at(doc, Some(&base)).unwrap();
    let mut src_doc = src("<doc/>");
    let out = apply_stylesheet_with_opts(
        &style,
        &mut src_doc,
        &[],
        Limits::default(),
        None,
        opts,
        xinclude,
        &SecurityPrefs::default(),
        None,
        None,
        // The test roads carry no host-extension hook.
        None,
        // Nor a lookup hook.
        None,
        // Nor a security hook.
        None,
        // Nor the host-function hooks.
        None,
        None,
        // Nor a host document loader.
        None,
        // Nor the EXSLT registration hook.
        None,
    )
    .unwrap();
    ser(&out)
}

// --- Which node gives document() its BASE URI -------------------

/// A scratch dir whose STYLESHEET directory (`sty/`) and INPUT directory
/// (`in/`) are DIFFERENT, so a base taken from the wrong one shows up in the
/// output instead of accidentally agreeing. Every `c/x.xml` / `d/y.xml` copy
/// is marked with the directory that served it: `AC`/`AD` under `sty/a/`,
/// `SC`/`SD` under `sty/`, `IC`/`ID` under `in/`. `sty/a/b1.xml` carries
/// `<fn>c/x.xml</fn>` — the node a one-argument `document()` reads its base
/// from.
fn scratch_2(name: &str, body: &str) -> std::path::PathBuf {
    let dir = attr_scratch(&format!("m226a_{name}"));
    for sub in [
        "sty", "sty/a", "sty/a/c", "sty/a/d", "sty/c", "sty/d", "in", "in/c", "in/d",
    ] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    std::fs::write(
        dir.join("sty").join("style.xsl"),
        format!(
            "<?xml version=\"1.0\"?>\n\
                 <xsl:stylesheet version=\"1.0\" xmlns:xsl=\"{XSLT}\">\n\
                 {body}\n\
                 </xsl:stylesheet>\n"
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("sty").join("a").join("b1.xml"),
        "<r><v>A1</v><fn>c/x.xml</fn></r>",
    )
    .unwrap();
    std::fs::write(
        dir.join("sty").join("a").join("c").join("x.xml"),
        "<r><v>AC</v></r>",
    )
    .unwrap();
    std::fs::write(
        dir.join("sty").join("a").join("d").join("y.xml"),
        "<r><v>AD</v></r>",
    )
    .unwrap();
    std::fs::write(dir.join("sty").join("c").join("x.xml"), "<r><v>SC</v></r>").unwrap();
    std::fs::write(dir.join("sty").join("d").join("y.xml"), "<r><v>SD</v></r>").unwrap();
    std::fs::write(dir.join("in").join("c").join("x.xml"), "<r><v>IC</v></r>").unwrap();
    std::fs::write(dir.join("in").join("d").join("y.xml"), "<r><v>ID</v></r>").unwrap();
    std::fs::write(
        dir.join("in").join("data.xml"),
        "<doc><fnlist><fn>c/x.xml</fn><fn>d/y.xml</fn></fnlist><other>o</other></doc>",
    )
    .unwrap();
    dir
}

/// Compile `sty/style.xsl` from its FILE path and apply it to `in/data.xml`,
/// which is ALSO parsed from its file path — the input then has a base URI of
/// its own. (`src()` parses from a string and leaves `doc.url` NULL, so the helper cannot express
/// "the second argument is an input node".)
fn run_2(name: &str, body: &str) -> String {
    let dir = scratch_2(name, body);
    let sbase = dir
        .join("sty")
        .join("style.xsl")
        .to_string_lossy()
        .into_owned();
    let sbytes = std::fs::read(dir.join("sty").join("style.xsl")).unwrap();
    let sdoc =
        crate::parse::parse_at(&sbytes, Some(&sbase), crate::parse::XSLT_PARSE_OPTIONS).unwrap();
    let style = Stylesheet::compile_at(sdoc, Some(&sbase)).unwrap();
    let ibase = dir
        .join("in")
        .join("data.xml")
        .to_string_lossy()
        .into_owned();
    let ixml = std::fs::read(dir.join("in").join("data.xml")).unwrap();
    let mut src_doc =
        crate::parse::parse_at(&ixml, Some(&ibase), crate::parse::XSLT_PARSE_OPTIONS).unwrap();
    text_of(&apply_stylesheet(&style, &mut src_doc, &[]).unwrap())
}

// --- Which URI a transform reports when several document() loads fail ---

/// A scratch dir with `style.xsl` (body `body`) and NO data files, applied to
/// `<doc/>`. Every `document()` in `body` names a file that is NOT there, so
/// each load fails. Returns the run's result so a test can assert on the error.
fn run_3(name: &str, body: &str) -> Result<Document, Error> {
    let dir = attr_scratch(&format!("m214n_{name}"));
    std::fs::write(
        dir.join("style.xsl"),
        format!(
            "<?xml version=\"1.0\"?>\n\
                 <xsl:stylesheet version=\"1.0\" xmlns:xsl=\"{XSLT}\">\n\
                 {body}\n\
                 </xsl:stylesheet>\n"
        ),
    )
    .unwrap();
    run_attr_scratch(&dir, "<doc/>")
}

// --- The slot must OUTLIVE a `TransformContext::new` failure ------

/// A global whose `document()` load fails, then a LATER global that errors at
/// EVALUATION time (`document()` with no argument — functions.c:209-215
/// "invalid number of args"). The first SUCCEEDS with an EMPTY node-set
/// (a failed load is not an event), the second fails `eval_globals`, so
/// `new` returns `Err` and drops the context.
const M214O_GLOBAL_DOC_THEN_ERROR: &str = concat!(
    r#"<xsl:variable name="a" select="document('missing.xml')"/>"#,
    r#"<xsl:variable name="b" select="document()"/>"#,
    r#"<xsl:template match="/"><out/></xsl:template>"#,
);

// --- `document()` rejects a URI `xmlParseURI` cannot parse --------

/// A scratch dir holding `data.xml` (TOP), a file literally NAMED `da ta.xml`
/// (TOP) and `style.xsl` = `body`; [`run_attr_scratch`] compiles the style from
/// its FILE path, so a relative `document()` resolves next to it.
fn run_4(name: &str, body: &str) -> Result<Document, Error> {
    let dir = doc_base_scratch(&format!("m214h_{name}"), "", body);
    std::fs::write(dir.join("da ta.xml"), TOP_DOC).unwrap();
    run_attr_scratch(&dir, "<doc/>")
}

/// The error text of `document('<uri>')` — every candidate here is expected to
/// FAIL the transform, so `unwrap_err` is the assertion.
fn err_2(name: &str, uri: &str) -> String {
    let body = format!(
        "<xsl:template match=\"/\"><out><xsl:value-of select=\"document('{uri}')\"/></out></xsl:template>"
    );
    format!("{}", run_4(name, &body).unwrap_err())
}

// --- A rejected URI does not stop the walk -----------------------

/// A scratch dir with `data.xml` (TOP) and `style.xsl` = `body`, applied to
/// `<doc/>`. The uris the tests use: `da ta1.xml` / `da ta2.xml` hold a SPACE
/// (so `xmlParseURI` rejects them), `missing.xml` parses but is not on disk,
/// and `data.xml` loads.
fn run_5(name: &str, body: &str) -> Result<Document, Error> {
    let dir = doc_base_scratch(&format!("m214q_{name}"), "", body);
    run_attr_scratch(&dir, "<doc/>")
}

/// The error text of a stylesheet that must FAIL (the `unwrap_err`).
fn err_3(name: &str, body: &str) -> String {
    format!("{}", run_5(name, body).unwrap_err())
}

/// A root template whose `<xsl:copy-of>` selects `expr`.
fn tpl(expr: &str) -> String {
    format!("<xsl:template match=\"/\"><out><xsl:copy-of select=\"{expr}\"/></out></xsl:template>")
}

// --- The LAST logged message wins, whatever the order -----------

/// A global whose `select` is `expr`, plus a root template. The globals come
/// FIRST in the body so `eval_globals` walks them in the order written.
fn body_2(globals: &[&str], tpl_expr: &str) -> String {
    let mut body = String::new();
    for (i, g) in globals.iter().enumerate() {
        body.push_str(&format!("<xsl:variable name=\"g{i}\" select=\"{g}\"/>\n"));
    }
    body.push_str(&tpl(tpl_expr));
    body
}

// --- `xsl:message` content is in the oracle's error log ----------

/// A root template whose `<out>` holds `inner` — the probe's shapes put a
/// rejected `document()` and an `xsl:message` side by side inside it.
fn tpl_2(inner: &str) -> String {
    format!("<xsl:template match=\"/\"><out>{inner}</out></xsl:template>")
}

/// A `<xsl:copy-of>` whose uri `xmlParseURI` rejects: LOGGED, walk continues, so the transform
/// fails only through the record.
const REJECT1: &str = "<xsl:copy-of select=\"document('da ta1.xml')\"/>";

// --- `@terminate="yes"` is a STATE, not a logged error --------

/// A stop inside a GLOBAL's RTF body — `<xsl:variable>` with content, the shape probed S6/S9 use.
fn gstop(name: &str, text: &str) -> String {
    format!(
        "<xsl:variable name=\"{name}\"><xsl:message terminate=\"yes\">{text}</xsl:message></xsl:variable>"
    )
}

// --- CHECK_STOPPED skips a body once the state is STOPPED ---

/// An RTF global (CONTENT, not `select`) whose body is a single `<xsl:copy-of>` selecting `expr`
fn copy_global(name: &str, expr: &str) -> String {
    format!("<xsl:variable name=\"{name}\"><xsl:copy-of select=\"{expr}\"/></xsl:variable>")
}

// --- CHECK_STOPPED at the two NON-sequence-constructor
// --- entries (transform.c:1904 and :3111) -------------------------------

/// The built-in rules over a one-text-child tree, with and without a stopped
/// state. `default_process_one_node` is the C's `xsltDefaultProcessOneNode`
/// (transform.c:1896); its CHECK_STOPPED (:1904) is the FIRST statement, so a
/// stopped state copies NOTHING — not the leaf text (:1937) and not a child's
/// recursion (:1996-2012).
fn default_walk(stopped: bool) -> String {
    // A stylesheet with only a NAMED template: nothing matches the input root,
    // so `process_one_node` takes the default-rules branch (:2142-2145).
    let xsl = sheet(r#"<xsl:template name="t"><r/></xsl:template>"#);
    let style = compile(&xsl);
    let input = src("<doc>text</doc>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    ctx.stopped.set(stopped);
    ctx.node.set(input.root());
    ctx.default_process_one_node(input.root(), &Default::default())
        .unwrap();
    text_of(&ctx.output.borrow())
}

/// A root template that SILENTLY stops (a failing runtime-AVT, templates.c:
/// 166 → `xsl:number format="{1+}"`) and then calls `t`, whose leading
/// `xsl:param` selects a uri `xmlParseURI` rejects.
fn called_param(stopped: bool) -> String {
    let head = if stopped {
        r#"<xsl:template match="/"><out><xsl:number format="{1+}"/><xsl:call-template name="t"/></out></xsl:template>"#
    } else {
        r#"<xsl:template match="/"><out><xsl:call-template name="t"/></out></xsl:template>"#
    };
    let tail = r#"<xsl:template name="t"><xsl:param name="p" select="document('da ta1.xml')"/><r/></xsl:template>"#;
    let body = format!("{head}\n{tail}");
    // A DISTINCT scratch dir per variant: the two stylesheets differ (the
    // silent stop is only in one) and `cargo test` runs them in parallel.
    err_3(if stopped { "y1" } else { "y2" }, &body)
}

// --- The instruction's DOCUMENT is the OWNING style's ---------

const IMPORT_PAGE_R: &str = r#"<xsl:template match="page"><r><xsl:copy-of select="document('data.xml')"/></r></xsl:template>"#;

/// A principal importing `sub/import.xsl` (body `IMPORT_PAGE_R`), applied to
/// `<page/>`. TOP / SUB / DEEP name the file that was loaded — the base the
/// imported instruction resolves against is the IMPORT's own url, so the
/// file lives next to it, NOT next to the principal.
fn import_doc_base(name: &str, chain: &[(&str, &str)]) -> String {
    let dir = import_chain_dir(name, chain);
    ser(&run_attr_scratch(&dir, "<page/>").unwrap())
}

/// Write the chain's stylesheets into a scratch dir and return it. Split out of [`import_doc_base`]
/// so a test can COMPILE the chain instead
/// of running it and assert on the compiled artifacts.
fn import_chain_dir(name: &str, chain: &[(&str, &str)]) -> std::path::PathBuf {
    let dir = attr_scratch(name);
    std::fs::write(dir.join("data.xml"), TOP_DOC).unwrap();
    std::fs::create_dir_all(dir.join("sub").join("deep")).unwrap();
    std::fs::write(dir.join("sub").join("data.xml"), SUB_DOC).unwrap();
    std::fs::write(dir.join("sub").join("deep").join("data.xml"), DEEP_DOC).unwrap();
    // chain[0] is the principal (`style.xsl`); each later entry is a nested
    // file (relative path + body). Every style imports the NEXT one — with an
    // href RELATIVE to that importer's own directory, because libxslt
    // resolves an import against the importing stylesheet's base (imports.c:
    // 135), not the principal's.
    for (i, (rel, body)) in chain.iter().enumerate() {
        let next_import = if let Some(&(nrel, _)) = chain.get(i + 1) {
            let dir = match rel.rfind('/') {
                Some(p) => &rel[..=p],
                None => "",
            };
            let href = nrel.strip_prefix(dir).unwrap_or(nrel);
            format!("  <xsl:import href=\"{href}\"/>\n")
        } else {
            String::new()
        };
        let text = format!(
            "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"{XSLT}\">\n\
                 {next_import}{body}\n</xsl:stylesheet>\n"
        );
        let path = if i == 0 {
            dir.join("style.xsl")
        } else {
            dir.join(rel)
        };
        std::fs::write(path, text).unwrap();
    }
    dir
}

/// Compile `style.xsl` from a scratch dir WITHOUT running it — the white-box
/// half of [`import_chain_dir`], for asserting on the compiled artifacts.
fn compile_chain_dir(dir: &std::path::Path) -> Stylesheet {
    let base = dir.join("style.xsl").to_string_lossy().into_owned();
    let bytes = std::fs::read(dir.join("style.xsl")).unwrap();
    let doc =
        crate::parse::parse_at(&bytes, Some(&base), crate::parse::XSLT_PARSE_OPTIONS).unwrap();
    Stylesheet::compile_at(doc, Some(&base)).unwrap()
}

// --- The DECLARING site of a global / key ---------------------

/// An imported global declaring `document('data.xml')`; the principal only
/// reads `$g`. TOP / SUB / DEEP name the file that was loaded — the base is
/// the DECLARING style's url, so the file lives next to it.
const IMP_GLOBAL: &str = r#"<xsl:variable name="g" select="document('data.xml')"/>"#;
const PRINC_GLOBAL_R: &str =
    r#"<xsl:template match="page"><r><xsl:value-of select="string($g)"/></r></xsl:template>"#;
/// The RTF form: the global's BODY (not its select) holds the `document()`.
const IMP_GLOBAL_RTF: &str =
    r#"<xsl:variable name="g"><xsl:copy-of select="document('data.xml')"/></xsl:variable>"#;
const PRINC_GLOBAL_COPY: &str =
    r#"<xsl:template match="page"><xsl:copy-of select="$g"/></xsl:template>"#;
const IMP_KEY: &str = r#"<xsl:key name="k" match="page" use="string(document('data.xml'))"/>"#;
const PRINC_KEY_R: &str = r#"<xsl:template match="page"><r><xsl:if test="key('k','SUB')">KEY-SUB</xsl:if><xsl:if test="key('k','TOP')">KEY-TOP</xsl:if></r></xsl:template>"#;

// --- The engine-start walk is in libxslt's PARSE order --

/// A scratch dir whose principal (`style.xsl`) imports TWO SIBLINGS in document order — `sub/a.xsl`
/// then `sub/b.xsl` — each holding its own body, the principal holding `body`. The CLI shape of
/// probed (and `p06.xsl` for the keys).
fn sibling_import_dir(name: &str, body: &str, a_body: &str, b_body: &str) -> std::path::PathBuf {
    let dir = attr_scratch(name);
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub/a.xsl"), sheet(a_body)).unwrap();
    std::fs::write(dir.join("sub/b.xsl"), sheet(b_body)).unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(&["sub/a.xsl", "sub/b.xsl"], body),
    )
    .unwrap();
    dir
}

// --- An `xsl:include`d file owns the base -------------

/// A scratch dir with `style.xsl` plus the files the probes distinguish:
/// `data.xml` (TOP), `sub/data.xml` (SUB), `sub/deep/data.xml` (DEEP), and
/// ONE included file at `inc_rel` holding `inc_body`. `xsl:include` runs in
/// the SECOND top-level loop (xslt.c:6219), so it may sit anywhere.
fn include_case(name: &str, principal: &str, inc_rel: &str, inc_body: &str) -> String {
    let dir = attr_scratch(name);
    std::fs::write(dir.join("data.xml"), TOP_DOC).unwrap();
    std::fs::create_dir_all(dir.join("sub").join("deep")).unwrap();
    std::fs::write(dir.join("sub").join("data.xml"), SUB_DOC).unwrap();
    std::fs::write(dir.join("sub").join("deep").join("data.xml"), DEEP_DOC).unwrap();
    let sheet = |body: &str| {
        format!(
            "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" \
                 xmlns:xsl=\"{XSLT}\">\n{body}\n</xsl:stylesheet>\n"
        )
    };
    std::fs::write(dir.join("style.xsl"), sheet(principal)).unwrap();
    std::fs::write(dir.join(inc_rel), sheet(inc_body)).unwrap();
    ser(&run_attr_scratch(&dir, "<page/>").unwrap())
}

const INC_GLOBAL: &str = r#"<xsl:variable name="g" select="document('data.xml')"/>"#;
const INC_KEY: &str = r#"<xsl:key name="k" match="page" use="string(document('data.xml'))"/>"#;

// --- The FAILING-GLOBAL text + the two XPath-engine lines --------

/// The marker text variables.c:1169 formats on the FAILURE path, with the
/// LEADING space of `xsltComputingGlobalVarMarker` (:44) included — so the
/// judge's line has TWO spaces between `variable` and `var/param`.
const GLOBAL_FAILURE: &str = "Evaluating global variable  var/param being computed failed";

// --- The reachable STOPPED sites ----------------------

/// The local-variable site's own text (variables.c:924-929). `select="$nope"`
/// makes libxml2 report `Variable 'nope' has not been declared`
/// (variables.c:2349-2358) and `xmlXPathCompiledEval` return NULL, exactly as
/// for a failing global — but the site is reached from the sequence
/// constructor, not from `xsltEvalGlobalVariables`.
fn local_var(name: &str) -> String {
    format!(
        r#"<xsl:template match="/"><out><xsl:variable name="{name}" select="$nope"/><xsl:value-of select="${name}"/></out></xsl:template>"#
    )
}

/// The variable-lookup hook's TWO lines under the context line
/// of the element `name` (variables.c:2349-2358, then libxml2 2.11.9
/// xpath.c:13112 `XP_ERROR0` → :705 → :610's table entry). EVERY road that
/// evaluates an expression carrying an undeclared `$var` logs them BEFORE the
/// site's own message, and the run arm prints the WHOLE log, so every run-road
/// assertion below carries them. The sheets are compiled from a STRING, which
/// has NO doc URL, so the context line lands on the name-only branch.
fn hook_pair(name: &str) -> String {
    hook_pair_for(name, "nope")
}

/// [`hook_pair`] for a DIFFERENT undeclared name — an AVT with two expressions fires the hook ONCE
/// PER expression (the judge answers TWO pairs).
fn hook_pair_for(name: &str, var: &str) -> String {
    format!(
        "runtime error: element {name}\nVariable '{var}' has not been declared.\n\
             XPath error : Undefined variable"
    )
}

// --- The two sites that install NO scope ------------------

/// A `--param` value is evaluated with `namespaces = NULL` on the XPath
/// context (variables.c:1591-1596), so a prefixed `key()` there is UNBOUND
/// even when the stylesheet declares the prefix on its root.
const KEY_PARAM_SHEET: &str = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:p="urn:p">
  <xsl:output method="text"/>
  <xsl:key name="k" match="a" use="@v"/>
  <xsl:template match="/"><out>[<xsl:value-of select="$v"/>]</out></xsl:template>
</xsl:stylesheet>
"#;

// ------------------------------------------------------------------
// The `XPath error :` block at the ENGINE-START sites.
//
// libxslt compiles every instruction's expression through
// `xmlXPathCompile` (preproc.c:752/1188/1248/1618/1697/1743/1789/1850/
// 1922, keys.c:375-388, attrvt.c:282), which FIRST raises libxml2's OWN
// error — a bare `xmlGenericError` with NO context line (error.c
// 2.11.9:430-442) — and only then `xsltTransformError`'s pair. Our engine
// compiles the same instructions at ENGINE START
// (`TransformContext::build` → `compile_instructions`), so the payload has
// to carry BOTH parts.
//
// Every expected row was probed against the REAL xsltproc (r01-r20, t01-t13). The FIRST FOUR lines
// match the judge byte for byte; the only line still differing is the message's `({kind})` suffix,
// which is OUR wording. `run` parses with NO document URL, so the context line takes the `(None, _,
// true)` arm of `error_context_line`.
// ------------------------------------------------------------------

/// The stderr text the engine-start compile raised, verbatim.
fn engine_error_text(xsl: &str) -> String {
    run(xsl, "<doc/>").unwrap_err().verbatim().to_string()
}

/// Compile a scratch `style.xsl` and report the load error's text — the
/// include tests need a real file for the `href`.
fn engine_error_in(dir: &std::path::Path) -> String {
    let base = dir.join("style.xsl").to_string_lossy().into_owned();
    let bytes = std::fs::read(dir.join("style.xsl")).unwrap();
    let doc =
        crate::parse::parse_at(&bytes, Some(&base), crate::parse::XSLT_PARSE_OPTIONS).unwrap();
    let style = Stylesheet::compile_at(doc, Some(&base)).unwrap();
    match compile_instructions(&style) {
        Ok(_) => panic!("expected the load to fail"),
        Err(e) => e.verbatim().to_string(),
    }
}

// ------------------------------------------------------------------
// The context line's FILE is the node's OWN document.
//
// `xsltPrintErrorContext` reads `node->doc->URL` (xsltutils.c:695-696), so an `xsl:include`d root's
// payload names the INCLUDED file. The merged arena gives every node the PRINCIPAL's document, so
// each artifact that came from an include carries its own URL instead: `Template::owner_url`,
// `GlobalVar::owner_url`, `KeyDef::owner_url` and (new here) `FuncDef::owner_url`. Probed.
// ------------------------------------------------------------------

/// The context lines of a payload, in order — every message line starts with
/// the arm's own wording ("xsl:key …", "Attribute …"), so this picks out
/// exactly the `xsltPrintErrorContext` output.
fn context_lines(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| l.starts_with("compilation error:"))
        .map(str::to_string)
        .collect()
}

// The SOURCE-LINE + CARET window and the road-G warning rows, locked against our probes /
// `probe2.py` (every shape below was SEEN on the judge, byte-for-byte in one temp dir).
fn doctype_pos(s: &str) -> usize {
    // the index just past the `>` that closes the first `<!DOCTYPE …>`.
    let d = s.find("<!DOCTYPE").unwrap();
    s[d..].find('>').unwrap() + d + 1
}

fn ctx(s: &str) -> (String, String) {
    let chars: Vec<char> = s.chars().collect();
    parser_warning_context(&chars, doctype_pos(s))
}

// libxml2's `parser error :` block, locked against our probes (A1/A3/A4/A8) and `probe2.py`
// (B1-B12): every shape below was SEEN on the judge, byte-for-byte in one temp dir.
fn block(uri: Option<&str>, s: &str, pos: usize, msg: &str) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    let pos = pos.min(chars.len());
    let (source, caret) = parser_warning_context(&chars, pos);
    let place = crate::parse::parser::DiagPlace {
        file: uri.map(str::to_owned),
        line: 1 + chars[..pos].iter().filter(|c| **c == '\n').count(),
        column: 0,
        context: vec![source, caret],
    };
    let diag = crate::parse::parser::ParseDiag {
        code: "",
        msg: msg.to_owned(),
        pos,
        at: pos,
        blank_after_msg: false,
        head: "parser error".into(),
        fatal: true,
        names: [None, None, None],
        number: 0,
        place: None,
    };
    parser_error_rows(&diag, place)
}
