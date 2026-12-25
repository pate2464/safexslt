//! Unit tests: the compile-time HOST document-LOADER hook — the
//! `xsl:import`/`xsl:include` load sites consult `xsltSetLoaderFunc`'s callback
//! (imports.c:163-164, documents.c:449-450, both `XSLT_LOAD_STYLESHEET`) instead
//! of the engine's file road. The runtime `document()` road has its own tests in
//! `runtime/tests/document_function.rs`.

use super::*;

/// The child stylesheet the hook answers with — a valid sheet carrying one
/// template, so a load that reaches it succeeds.
const CHILD: &str = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="b"><from-loader/></xsl:template>
</xsl:stylesheet>
"#;

/// Parse `xsl` as the principal stylesheet, URL `style.xsl`.
fn principal(xsl: &str) -> Document {
    parse_at(xsl.as_bytes(), Some("style.xsl"), XSLT_PARSE_OPTIONS).expect("the sheet parses")
}

/// A hook that records each call's (uri, load type) and answers with `CHILD`
/// stamped to the requested uri — the shape `harness/capi/tests/loader.c`'s
/// `load` takes (its `xmlReadMemory` carries the uri as the document's URL).
fn recording_hook(
    calls: &std::sync::Arc<std::sync::Mutex<Vec<(String, i32)>>>,
) -> crate::runtime::HostDocLoaderHook {
    let seen = std::sync::Arc::clone(calls);
    std::sync::Arc::new(move |uri: &str, load_type: i32, _from: usize| {
        seen.lock().unwrap().push((uri.to_string(), load_type));
        let mut child =
            parse_at(CHILD.as_bytes(), Some(uri), XSLT_PARSE_OPTIONS).expect("the child parses");
        child.url = Some(uri.to_string());
        Some(child)
    })
}

/// The hook answers the IMPORT: the file road never runs (`imp.xsl` is not on
/// disk), the load SUCCEEDS, and the callback receives the resolved uri and the
/// STYLESHEET load kind (imports.c:163-164).
#[test]
fn an_import_loads_through_the_host_hook() {
    let doc = principal(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:import href="imp.xsl"/>
  <xsl:template match="/"><o/></xsl:template>
</xsl:stylesheet>
"#,
    );
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let hook = recording_hook(&calls);
    let mut diags = Vec::new();
    Stylesheet::compile_at_with_diags(doc, Some("style.xsl"), &mut diags, Some(hook), None)
        .expect("the host loader answers the import, so the load succeeds");
    let seen = calls.lock().unwrap().clone();
    assert_eq!(seen.len(), 1, "the hook is consulted once: {seen:?}");
    assert_eq!(
        seen[0].1,
        crate::runtime::XSLT_LOAD_STYLESHEET,
        "the import load carries the STYLESHEET kind"
    );
    assert!(
        seen[0].0.ends_with("imp.xsl"),
        "the hook receives the resolved uri: {}",
        seen[0].0
    );
}

/// The hook's None answer FAILS the load (imports.c:165-168): the pair is
/// recorded, and the file road's warning rows NEVER run — the host loader
/// REPLACED it (documents.c:375-376's shape: NULL, and nothing printed).
#[test]
fn a_failed_import_hook_records_the_pair_without_loader_rows() {
    let doc = principal(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:import href="imp.xsl"/>
  <xsl:template match="/"><o/></xsl:template>
</xsl:stylesheet>
"#,
    );
    let calls = std::sync::Arc::new(std::sync::Mutex::new(0));
    let seen = std::sync::Arc::clone(&calls);
    let hook: crate::runtime::HostDocLoaderHook =
        std::sync::Arc::new(move |_uri: &str, _load_type: i32, _from: usize| {
            *seen.lock().unwrap() += 1;
            None
        });
    let mut diags = Vec::new();
    let r = Stylesheet::compile_at_with_diags(doc, Some("style.xsl"), &mut diags, Some(hook), None);
    assert!(r.is_err(), "the host loader's None fails the load");
    assert_eq!(*calls.lock().unwrap(), 1, "the hook is consulted once");
    let lines = compile_diag_lines(&diags);
    assert!(
        lines
            .iter()
            .any(|l| l.contains("xsl:import : unable to load")),
        "the pair is recorded: {lines:?}"
    );
    assert!(
        !lines
            .iter()
            .any(|l| l.contains("failed to load external entity")),
        "the file road's warning rows never run: {lines:?}"
    );
}

/// The hook answers the INCLUDE too (imports.c:236 → documents.c:449-450): the
/// same STYLESHEET kind, the file road never runs.
#[test]
fn an_include_loads_through_the_host_hook() {
    let doc = principal(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:include href="inc.xsl"/>
  <xsl:template match="/"><o/></xsl:template>
</xsl:stylesheet>
"#,
    );
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let hook = recording_hook(&calls);
    let mut diags = Vec::new();
    Stylesheet::compile_at_with_diags(doc, Some("style.xsl"), &mut diags, Some(hook), None)
        .expect("the host loader answers the include, so the load succeeds");
    let seen = calls.lock().unwrap().clone();
    assert_eq!(seen.len(), 1, "the hook is consulted once: {seen:?}");
    assert_eq!(
        seen[0].1,
        crate::runtime::XSLT_LOAD_STYLESHEET,
        "the include load carries the STYLESHEET kind"
    );
    assert!(
        seen[0].0.ends_with("inc.xsl"),
        "the hook receives the resolved uri: {}",
        seen[0].0
    );
}
