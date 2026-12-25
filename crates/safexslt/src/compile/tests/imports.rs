//! Tests: imports.

use super::*;

/// An INCLUDE parses the child root through the PARENT style (imports.c:265 →
/// `xsltParseStylesheetTop`), so the child's own MISSING pair is recorded ONCE, at the include's
/// position, with the CHILD's file. Probed: rc 0 and the pair names `inc-nover.xsl`.
#[test]
fn an_included_root_without_version_records_once_at_the_includes_position() {
    let dir = scratch("m216cz3a-include");
    write_xsl(
        &dir,
        "inc1.xsl",
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  <xsl:template match=\"b\"><i/></xsl:template>\n</xsl:stylesheet>\n",
    );
    write_xsl(
        &dir,
        "inc2.xsl",
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  <xsl:template match=\"c\"><i/></xsl:template>\n</xsl:stylesheet>\n",
    );
    write_xsl(
        &dir,
        "style.xsl",
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  <xsl:include href=\"inc1.xsl\"/>\n  <xsl:include href=\"inc2.xsl\"/>\n  <xsl:template match=\"/\"><o/></xsl:template>\n</xsl:stylesheet>\n",
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    r.expect("the version warning never fails the load");
    let lines = compile_diag_lines(&diags);
    assert_eq!(lines.len(), 4, "got: {lines:?}");
    // The FILE half is a `file:` URI built against the scratch dir, so only
    // its tail is asserted — the ORDER is what this test locks.
    assert!(
        lines[0].ends_with("line 2 element stylesheet") && lines[0].contains("inc1.xsl"),
        "got: {}",
        lines[0]
    );
    assert_eq!(
        lines[1],
        "xsl:version is missing: document may not be a stylesheet"
    );
    assert!(
        lines[2].ends_with("line 2 element stylesheet") && lines[2].contains("inc2.xsl"),
        "got: {}",
        lines[2]
    );
    assert_eq!(
        lines[3],
        "xsl:version is missing: document may not be a stylesheet"
    );
}

/// An IMPORT parses the child as its OWN style (imports.c:171), so its root's MISSING pair is
/// recorded once too, stamped at the import's position. Probed: rc 0 and the pair names
/// `imp-nover.xsl`.
#[test]
fn an_imported_root_without_version_records_once() {
    let dir = scratch("m216cz3a-import");
    write_xsl(
        &dir,
        "imp.xsl",
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  <xsl:template match=\"b\"><i/></xsl:template>\n</xsl:stylesheet>\n",
    );
    write_xsl(
        &dir,
        "style.xsl",
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  <xsl:import href=\"imp.xsl\"/>\n  <xsl:template match=\"/\"><o/></xsl:template>\n</xsl:stylesheet>\n",
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    r.expect("the version warning never fails the load");
    let lines = compile_diag_lines(&diags);
    assert_eq!(lines.len(), 2, "got: {lines:?}");
    assert!(
        lines[0].ends_with("line 2 element stylesheet") && lines[0].contains("imp.xsl"),
        "got: {}",
        lines[0]
    );
    assert_eq!(
        lines[1],
        "xsl:version is missing: document may not be a stylesheet"
    );
}

/// The first loop (xslt.c:6156-6170) stops at the first NON-import, and a null-namespace element
/// and a non-blank text node are both one — so an import AFTER either is misplaced and answers its
/// own line. Probed: the judge answers BOTH lines.
#[test]
fn a_rejected_child_ends_the_import_run_so_a_later_import_is_misplaced() {
    let (r, diags) = compile_with_diags(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <bogus/>
  <xsl:import href="other.xsl"/>
</xsl:stylesheet>
"#,
    );
    assert!(r.is_err());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "Found a top-level element bogus with null namespace URI".to_string(),
            "compilation error: file style.xsl line 4 element import".to_string(),
            "xsltParseStylesheetTop: ignoring misplaced import element".to_string(),
        ]
    );
    // The same shape with a non-blank text node in front of the import.
    let (_, diags2) = compile_with_diags(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  stray
  <xsl:import href="other.xsl"/>
</xsl:stylesheet>
"#,
    );
    let lines2 = compile_diag_lines(&diags2);
    assert_eq!(lines2.len(), 4, "got: {lines2:?}");
    assert_eq!(
        lines2[2],
        "compilation error: file style.xsl line 4 element import"
    );
}

#[test]
fn include_func_body_is_checked_with_the_included_file_named() {
    // An include parses INTO the parent style, but the parent has NO func
    // of its own yet — the included file's first function body is
    // placement-checked, and the context line names the INCLUDED file
    // (the child's own doc URL). Probe `incmain`: the judge answers the
    // pair for incfunc.xsl line 4, rc 5.
    let dir = scratch("m216cz3be4ze-inc");
    write_xsl(
        &dir,
        "incfunc.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:func="http://exslt.org/functions">
<func:function name="func:a">
  <xsl:if test="a"><func:result>1</func:result></xsl:if>
</func:function>
</xsl:stylesheet>
"#,
    );
    write_xsl(
        &dir,
        "style.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:include href="incfunc.xsl"/>
<xsl:template match="/"><r/></xsl:template>
</xsl:stylesheet>
"#,
    );
    let m = compile_err(&dir);
    assert!(m.contains("incfunc.xsl"), "{m}");
    assert!(
        m.contains("element if only allowed within a template, variable or param"),
        "{m}"
    );
}

#[test]
fn principal_func_before_include_exempts_the_include() {
    // The include parses INTO the parent style (imports.c:265), so a func
    // registered BEFORE the include is in the parent's `extInfos` while
    // the included tree is walked — the included file's first function
    // body escapes. Probe `incmain2`: the judge answers rc 0.
    let dir = scratch("m216cz3be4ze-inc2");
    write_xsl(
        &dir,
        "incfunc.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:func="http://exslt.org/functions">
<func:function name="func:a">
  <xsl:if test="a"><func:result>1</func:result></xsl:if>
</func:function>
</xsl:stylesheet>
"#,
    );
    write_xsl(
        &dir,
        "style.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:func="http://exslt.org/functions">
<func:function name="func:zero"><func:result>0</func:result></func:function>
<xsl:include href="incfunc.xsl"/>
<xsl:template match="/"><r/></xsl:template>
</xsl:stylesheet>
"#,
    );
    let s = compile_scratch(&dir).unwrap();
    // The principal's own func plus the included file's func.
    assert_eq!(s.func_defs.len(), 2);
}

#[test]
fn imported_func_defs_merge_with_rebased_node_ids() {
    // The import-chain merge runs AFTER [`merge_imports`]
    // rebases the chain's defs, so the cloned imported def carries its
    // MERGED-arena NodeId — `s.doc.get(def.node)` / `def.content` must
    // resolve in the PRINCIPAL document (the func_body walk). Before the
    // fix the clone captured the PRE-rebase id and resolved to the wrong
    // node, so the call found no `func:result` and answered an empty
    // string (exslt/common import-test1). First-wins by (`uri`, `name`):
    // a principal def of the same key shadows the imported one.
    let dir = scratch("func-defs-import");
    let imp = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  xmlns:f="f.uri"
  extension-element-prefixes="func">
  <func:function name="f:imported">
    <func:result select="1"/>
  </func:function>
</xsl:stylesheet>"#;
    let top = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  xmlns:f="f.uri"
  extension-element-prefixes="func">
  <xsl:import href="imp.xsl"/>
  <func:function name="f:own">
    <func:result select="2"/>
  </func:function>
  <xsl:template match="/"><o/></xsl:template>
</xsl:stylesheet>"#;
    write_xsl(&dir, "imp.xsl", imp);
    write_xsl(&dir, "style.xsl", top);
    let s = compile_scratch(&dir).unwrap();
    // own (principal) first, then the imported def appended.
    assert_eq!(s.func_defs.len(), 2);
    assert_eq!(s.func_defs[0].name, "own");
    let imported = &s.func_defs[1];
    assert_eq!(imported.name, "imported");
    // The rebased ids resolve in the PRINCIPAL doc — the func_body walk.
    assert_eq!(s.doc.get(imported.node).name, "function");
    let content = imported.content.expect("imported def has content");
    assert_eq!(s.doc.get(content).name, "result");
}

#[test]
fn an_included_func_def_colliding_with_the_principal_fails() {
    // The included root is parsed THROUGH the parent style
    // (imports.c:265), so both definitions land in the SAME stylesheet-level
    // hash and the second `xmlHashAddEntry2` fails (functions.c:570-576) →
    // `style->errors++` → `xsltParseStylesheetUser` returns -1
    // (xslt.c:6715-6727). It is NOT a first-wins dedup, and the order the
    // two are written in does not matter. Probes own/inc-before and
    // own/inc-after: the oracle raises "Failed to register function"
    // on BOTH.
    let inc = r#"  <func:function name="f:own"><func:result>inc</func:result></func:function>"#;
    let own = r#"  <func:function name="f:own"><func:result>top</func:result></func:function>"#;
    for (body, dir) in [
        (
            format!("  <xsl:include href=\"inc.xsl\"/>\n{own}"),
            "m34a2e-dup-inc-first",
        ),
        (
            format!("{own}\n  <xsl:include href=\"inc.xsl\"/>"),
            "m34a2e-dup-inc-last",
        ),
    ] {
        let d = scratch(dir);
        write_xsl(&d, "inc.xsl", &func_sheet(inc));
        write_xsl(&d, "style.xsl", &func_sheet(&body));
        let message = "\nFailed to register function {f.uri}own";
        assert!(compile_err(&d).ends_with(message));
    }
}

#[test]
fn two_included_func_defs_of_the_same_key_fail() {
    // The fold's accumulator no longer dedups — two includes may
    // declare the same key and the second registration fails the load
    // (functions.c:570-576 → xslt.c:6715). Probe own/two-inc.
    let dir = scratch("two-inc");
    let def = r#"  <func:function name="f:own"><func:result>x</func:result></func:function>"#;
    write_xsl(&dir, "a.xsl", &func_sheet(def));
    write_xsl(&dir, "b.xsl", &func_sheet(def));
    write_xsl(
        &dir,
        "style.xsl",
        &func_sheet("  <xsl:include href=\"a.xsl\"/>\n  <xsl:include href=\"b.xsl\"/>"),
    );
    assert!(compile_err(&dir).ends_with("\nFailed to register function {f.uri}own"));
}

#[test]
fn an_included_func_def_beats_an_imported_one() {
    // `exsltFuncInit` (functions.c:141-172) scans the PRINCIPAL's
    // hash first — which already holds the INCLUDED def, parsed into it at
    // compile time — and only then walks `xsltNextImport`, skipping an
    // imported def whose key is taken (`exsltFuncRegisterImportFunc`,
    // :100-118). So the INCLUDE wins; merging the chain first used to put
    // the imported def ahead and the import won. Probe own/imp-inc:
    // the oracle answers "from the include".
    let dir = scratch("imp-inc");
    write_xsl(
        &dir,
        "imp.xsl",
        &func_sheet(
            r#"  <func:function name="f:own"><func:result>imported</func:result></func:function>"#,
        ),
    );
    write_xsl(
        &dir,
        "inc.xsl",
        &func_sheet(
            r#"  <func:function name="f:own"><func:result>included</func:result></func:function>"#,
        ),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &func_sheet("  <xsl:import href=\"imp.xsl\"/>\n  <xsl:include href=\"inc.xsl\"/>"),
    );
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(s.func_defs.len(), 1);
    assert_eq!(func_def_text(&s, &s.func_defs[0]), "included");
}

#[test]
fn an_imported_styles_include_does_not_collide_with_the_principal() {
    // An imported style is its OWN style with its OWN hash
    // (xslt.c:6565 → xsltParseStylesheetUser, whose `errors` check at
    // :6715 is per style), so its included def colliding with the
    // PRINCIPAL's is NOT a compile error. At transform time
    // `exsltFuncRegisterImportFunc` (functions.c:107-108) skips it because
    // the principal's key is taken, so the principal wins. Probe
    // own/chain-shadow.
    let dir = scratch("chain-shadow");
    write_xsl(
        &dir,
        "impinc.xsl",
        &func_sheet(
            r#"  <func:function name="f:own"><func:result>imp-include</func:result></func:function>"#,
        ),
    );
    write_xsl(
        &dir,
        "imp.xsl",
        &func_sheet("  <xsl:include href=\"impinc.xsl\"/>"),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &func_sheet(
            "  <xsl:import href=\"imp.xsl\"/>\n  <func:function name=\"f:own\"><func:result>principal</func:result></func:function>",
        ),
    );
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(s.func_defs.len(), 1);
    assert_eq!(func_def_text(&s, &s.func_defs[0]), "principal");
}

#[test]
fn an_imported_styles_own_and_included_defs_collide_fatally() {
    // The collision inside ONE imported style IS fatal — its
    // `xsl:include` folds into it (xslt.c:6565 → xsltParseStylesheetUser →
    // errors at :6715 → -1), `xsltParseStylesheetImportedDoc` returns NULL
    // and `xsltParseStylesheetImport` fails (imports.c:170-176). Probe
    // own/chain-dup.
    let dir = scratch("chain-dup");
    write_xsl(
        &dir,
        "impinc.xsl",
        &func_sheet(
            r#"  <func:function name="f:own"><func:result>imp-include</func:result></func:function>"#,
        ),
    );
    write_xsl(
        &dir,
        "imp.xsl",
        &func_sheet(
            "  <func:function name=\"f:own\"><func:result>imported</func:result></func:function>\n  <xsl:include href=\"impinc.xsl\"/>",
        ),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &func_sheet("  <xsl:import href=\"imp.xsl\"/>"),
    );
    assert!(compile_err(&dir).ends_with("\nFailed to register function {f.uri}own"));
}

#[test]
fn misplaced_import_is_rejected() {
    let xsl = IDENT_XSL.replace(
        "</xsl:stylesheet>",
        "  <xsl:template match=\"a\"/>\n  <xsl:import href=\"i.xsl\"/>\n</xsl:stylesheet>",
    );
    assert!(compile(&xsl).is_err());
}

#[test]
fn import_before_other_elements_is_accepted() {
    // The import must precede every non-import element (the first loop of
    // xsltParseStylesheetTop), so insert it right after the root start tag.
    // The import is LOADED at compile time, so the file must exist.
    let dir = scratch("before");
    write_xsl(&dir, "i.xsl", IDENT_XSL);
    let xsl = IDENT_XSL.replace(
        "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">",
        "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  <xsl:import href=\"i.xsl\"/>",
    );
    write_xsl(&dir, "style.xsl", &xsl);
    let s = compile_scratch(&dir).unwrap();
    assert!(s.top_level.iter().any(|&(k, _)| k == TopLevelKind::Import));
    assert_eq!(s.imports.len(), 1);
}

#[test]
fn failed_import_child_rides_the_payload_list() {
    let dir = scratch("e4zc_imp_child");
    write_xsl(&dir, "child.xsl", BAD_MATCH_CHILD);
    // The import PRECEDES the parent's own bad-`@match` template (document
    // order), so the child's pair must sort AHEAD of the parent's.
    write_xsl(
        &dir,
        "style.xsl",
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n<xsl:import href=\"child.xsl\"/>\n<xsl:template match=\"a[\"><r/></xsl:template>\n</xsl:stylesheet>\n",
    );
    let err = compile_err(&dir);
    // BOTH pairs survive: the child's (child.xsl / `b[`) AND the parent's own
    // (style.xsl / `a[`). Before the fix the child's pair was dropped.
    assert!(err.contains("child.xsl"), "child pair missing: {err}");
    assert!(err.contains("b["), "child pattern missing: {err}");
    assert!(err.contains("style.xsl"), "parent pair missing: {err}");
    assert!(err.contains("a["), "parent pattern missing: {err}");
    // The child's pair rides at the IMPORT's position — ahead of the parent's
    // own template pair (the import is the earlier top-level element).
    assert!(
        err.find("child.xsl") < err.find("style.xsl"),
        "child pair should precede the parent's own template: {err}"
    );
}

#[test]
fn failed_include_child_rides_the_payload_list() {
    let dir = scratch("e4zc_inc_child");
    write_xsl(&dir, "child.xsl", BAD_MATCH_CHILD);
    // The parent's own bad-`@match` template PRECEDES the include, so the
    // parent's pair sorts AHEAD of the child's (which rides at the include's
    // later position).
    write_xsl(
        &dir,
        "style.xsl",
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n<xsl:template match=\"a[\"><r/></xsl:template>\n<xsl:include href=\"child.xsl\"/>\n</xsl:stylesheet>\n",
    );
    let err = compile_err(&dir);
    assert!(err.contains("child.xsl"), "child pair missing: {err}");
    assert!(err.contains("b["), "child pattern missing: {err}");
    assert!(err.contains("style.xsl"), "parent pair missing: {err}");
    assert!(err.contains("a["), "parent pattern missing: {err}");
    // The child's pair rides at the INCLUDE's position — AFTER the parent's own
    // template pair (the include is the later top-level element).
    assert!(
        err.find("style.xsl") < err.find("child.xsl"),
        "parent's own template should precede the include's child pair: {err}"
    );
}

/// The INCLUDED shape: the C precomputes the body (`xsltNumberComp`, preproc.c:1432/1438) BEFORE
/// `xsltAddTemplate` compiles the match (pattern.c:2080 ← xslt.c:5497), so within ONE template the
/// number's pair precedes the template's : the judge answers line 4 (the number) FIRST, line 3 (the
/// unbound match) SECOND, rc 5. A naive "collect both" in pass order would be WRONG here.
#[test]
fn an_included_bad_count_pair_precedes_its_bad_match_pair() {
    let dir = scratch("inc-6");
    write_xsl(
        &dir,
        "inc.xsl",
        concat!(
            "<?xml version=\"1.0\"?>\n",
            "<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n",
            "<xsl:template match=\"zz:inc\">\n",
            "  <res><xsl:number count=\"a[\"/></res>\n",
            "</xsl:template>\n",
            "</xsl:stylesheet>\n",
        ),
    );
    write_xsl(
        &dir,
        "style.xsl",
        concat!(
            "<?xml version=\"1.0\"?>\n",
            "<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n",
            "<xsl:include href=\"inc.xsl\"/>\n",
            "<xsl:template match=\"/\">\n",
            "  <res>ok</res>\n",
            "</xsl:template>\n",
            "</xsl:stylesheet>\n",
        ),
    );
    let err = compile_err(&dir);
    let at = |needle: &str| {
        err.find(needle)
            .unwrap_or_else(|| panic!("{needle:?} missing from:\n{err}"))
    };
    // The number's pair (line 4) precedes the template's pair (line 3) —
    // the body walk ran before the match compile, in the CHILD's walk, and
    // the child's joined rejection rides up through `load_include`.
    assert!(at("line 4 element number") < at("failed to compile 'a['"));
    assert!(at("failed to compile 'a['") < at("no namespace bound to prefix zz"));
    assert!(at("no namespace bound to prefix zz") < at("line 3 element template"));
    assert!(at("line 3 element template") < at("failed to compile 'zz:inc'"));
}

#[test]
fn import_loads_and_compiles_child() {
    let dir = scratch("loads");
    write_xsl(&dir, "inc.xsl", &sheet_with_imports(&[], "vChild"));
    write_xsl(&dir, "style.xsl", &sheet_with_imports(&["inc.xsl"], "vA"));
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(s.imports.len(), 1);
    // The child is a FULLY compiled stylesheet: its own templates, globals.
    assert_eq!(s.imports[0].globals.len(), 1);
    assert_eq!(s.imports[0].globals[0].name, "vChild");
    assert_eq!(s.imports[0].templates().count(), 1);
}

#[test]
fn import_missing_href_is_rejected() {
    // xsltParseStylesheetImport reads @href via xmlGetNsProp (imports.c:
    // 125-133); missing → style->errors++ → the load fails (xslt.c:6165).
    let dir = scratch("missing-href");
    write_xsl(
        &dir,
        "style.xsl",
        &IDENT_XSL.replace(
            "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">",
            "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  <xsl:import/>",
        ),
    );
    assert!(compile_err(&dir).contains("href"));
}

#[test]
fn import_unreadable_file_is_rejected() {
    // href resolves but the file does not exist: xsltDocDefaultLoader
    // fails → style->errors++ → the whole load fails (imports.c:163-181).
    // The pair lives in the SINK (with the loader's rows in
    // front of it) and the Err carries no text, so the witness is the sink.
    let dir = scratch("unreadable");
    write_xsl(&dir, "style.xsl", &sheet_with_imports(&["nope.xsl"], "vA"));
    let lines = compile_err_lines(&dir);
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("xsl:import : unable to load ")),
        "got: {lines:?}"
    );
}

#[test]
fn import_unparsable_href_is_rejected() {
    // xmlBuildURI returns NULL when the REFERENCE fails xmlParseURIReference
    // (uri-2.11.9.c:1925-1931 — the `goto done` is BEFORE the scheme shortcut and BEFORE the
    // base-failure retry), and imports.c:137-140 raises `xsl:import : invalid URI reference` — the
    // load FAILS even when the file EXISTS. A backslash is outside the URI charset, so a
    // Windows-path href is rejected; the file is created so the
    // rejection is the ONLY difference from the old "build the URI and load it" behaviour.
    let dir = scratch("unparsable-import");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    write_xsl(
        &dir.join("sub"),
        "imp.xsl",
        &sheet_with_imports(&[], "vChild"),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_imports(&["sub\\imp.xsl"], "vA"),
    );
    assert!(compile_err(&dir).contains("invalid URI reference"));
}

#[test]
fn import_recursion_detected() {
    // Self-import: the resolved URI equals the style's own document URL
    // (imports.c:75 — "recursion detected").
    let dir = scratch("self-recursion");
    write_xsl(&dir, "style.xsl", &sheet_with_imports(&["style.xsl"], "vA"));
    assert!(compile_err(&dir).contains("recursion"));

    // Mutual recursion: style.xsl imports b.xsl, b.xsl imports style.xsl
    // — caught while loading b (its chain is [b, style]).
    let dir = scratch("mutual-recursion");
    write_xsl(&dir, "b.xsl", &sheet_with_imports(&["style.xsl"], "vB"));
    write_xsl(&dir, "style.xsl", &sheet_with_imports(&["b.xsl"], "vA"));
    assert!(compile_err(&dir).contains("recursion"));
}

#[test]
fn import_chain_precedence_is_later_imports_first_dfs() {
    // A imports [B, C] in document order; B imports [D]. libxslt PREPENDS
    // (imports.c:173-174), so the precedence chain (xsltNextImport,
    // imports.c:297-310) is A, C, B, D — the LAST declared import first,
    // each followed by its own subtree (pre-order DFS).
    let dir = scratch("chain");
    write_xsl(&dir, "d.xsl", &sheet_with_imports(&[], "vd"));
    write_xsl(&dir, "b.xsl", &sheet_with_imports(&["d.xsl"], "vb"));
    write_xsl(&dir, "c.xsl", &sheet_with_imports(&[], "vc"));
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_imports(&["b.xsl", "c.xsl"], "va"),
    );
    let s = compile_scratch(&dir).unwrap();
    let chain: Vec<&str> = s
        .import_chain()
        .iter()
        .map(|st| st.globals[0].name.as_str())
        .collect();
    assert_eq!(chain, ["va", "vc", "vb", "vd"]);
}

#[test]
fn import_nesting_depth_capped_at_40() {
    // XSLT_MAX_NESTING (imports.c:56/70): the depth counts every style in
    // the parent chain; visiting the 40th is the error — and the check
    // runs BEFORE the file is read, so the 40th href need not exist.
    let dir = scratch("depth");
    for i in 1..=39 {
        let next = format!("s{}.xsl", i + 1);
        write_xsl(
            &dir,
            &format!("s{i}.xsl"),
            &sheet_with_imports(&[next.as_str()], &format!("v{i}")),
        );
    }
    write_xsl(&dir, "style.xsl", &sheet_with_imports(&["s1.xsl"], "v0"));
    assert!(compile_err(&dir).contains("maximum nesting depth"));
}

#[test]
fn cycle_pair_records_at_the_nested_import_element() {
    // imports.c:76-77 raises `xsltTransformError(NULL, style, cur, "recursion detected on imported
    // URL %s")` from the CHILD's import element, so the pair names THAT file and line, and the
    // principal's later `xsl:key` still prints its own pair behind it (probed: the judge answers
    // `file …/p1b.xsl line 3 element import` FIRST).
    let dir = scratch("cyc-record");
    write_xsl(&dir, "b.xsl", &sheet_with_imports(&["style.xsl"], "vB"));
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_imports_and_bad_key(&["b.xsl"], "vA"),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert!(r.is_err());
    assert_eq!(diags.len(), 2, "{:?}", compile_diag_lines(&diags));

    let b_url = crate::parse::parser::canonic_path(&dir.join("b.xsl").to_string_lossy());
    let style_url = crate::parse::parser::canonic_path(&dir.join("style.xsl").to_string_lossy());
    // The nested element: b.xsl's import at line 3, stamped with the
    // principal's import position → [0, 0], ahead of the key's [3]. (The
    // top-level whitespace-only text nodes are gone by compile time, so the
    // import is child 0 and the key is child 3 of the root — probed with a
    // throwaway tree dump.)
    assert_eq!(diags[0].file.as_deref(), Some(b_url.as_str()));
    assert_eq!(diags[0].line, 3);
    assert_eq!(diags[0].name, "import");
    assert!(diags[0].context);
    assert_eq!(diags[0].path, vec![0, 0]);
    assert_eq!(
        diags[0].message,
        format!("recursion detected on imported URL {style_url}")
    );
    // The witness: the principal's own key, ONE pair only — the cycle is
    // caught at the SAME level the C catches it, so style.xsl is never
    // re-parsed (earlier, the raw base never matched and the
    // principal was loaded a second time, printing this pair twice).
    assert_eq!(diags[1].message, "xsl:key : error missing use");
    assert_eq!(diags[1].line, 11);
    assert_eq!(diags[1].path, vec![3]);
    // The error says nothing a second time.
    assert_eq!(reject_text(&r), "");
}

#[test]
fn self_import_pair_names_the_styles_own_url() {
    // imports.c:75 compares `ancestor->doc->URL` against the RESOLVED href, and doc->URL is the
    // CANONICALISED name — so a self-import is caught at the principal's OWN element. The raw
    // `base_uri` a Windows caller passes (`C:\a\b.xsl`) is NOT that string.
    let dir = scratch("self-cyc-record");
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_imports_and_bad_key(&["style.xsl"], "vA"),
    );
    let (_, diags) = compile_scratch_with_diags(&dir);
    assert_eq!(diags.len(), 2, "{:?}", compile_diag_lines(&diags));
    let style_url = crate::parse::parser::canonic_path(&dir.join("style.xsl").to_string_lossy());
    assert_eq!(diags[0].file.as_deref(), Some(style_url.as_str()));
    assert_eq!(diags[0].line, 3);
    assert_eq!(
        diags[0].message,
        format!("recursion detected on imported URL {style_url}")
    );
    assert_eq!(diags[0].path, vec![0]);
    assert_eq!(diags[1].message, "xsl:key : error missing use");
    assert_eq!(diags[1].line, 11);
}

#[test]
fn include_recursion_answers_the_included_word_one_level_deeper() {
    // style.xsl → a.xsl → back.xsl → a.xsl. imports.c: 252-253 makes `style->doc` the INCLUDED
    // document for the whole nested parse (:269 restores it), so the INCLUDER's own URL is never
    // compared and the match comes from `ancestor->includes` (:91-93) — one document DEEPER than a
    // chain of the includer's own URL suggests, and worded "included URL". Probed: the judge
    // answers `file …/t1b.xsl line 3 element include` + `recursion detected on included URL
    // …/t1a.xsl`, and the principal's key pair prints ONCE (a.xsl is parsed once — the C catches it
    // at the same level).
    let dir = scratch("inc-cyc-word");
    write_xsl(&dir, "back.xsl", &sheet_with_includes(&["a.xsl"]));
    write_xsl(&dir, "a.xsl", &sheet_with_includes(&["back.xsl"]));
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_includes_and_bad_key(&["a.xsl"]),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert!(r.is_err());
    assert_eq!(diags.len(), 2, "{:?}", compile_diag_lines(&diags));
    // The DEEPEST element: back.xsl's include, stamped by both loading
    // includes' positions ([0, 0, 0]) so it sorts ahead of the key's [8].
    assert_eq!(
        diags[0].file.as_deref(),
        Some(url_of(&dir, "back.xsl").as_str())
    );
    assert_eq!(diags[0].line, 3);
    assert_eq!(diags[0].name, "include");
    assert!(diags[0].context);
    assert_eq!(diags[0].path, vec![0, 0, 0]);
    assert_eq!(
        diags[0].message,
        format!(
            "recursion detected on included URL {}",
            url_of(&dir, "a.xsl")
        )
    );
    // The witness: the principal's key, ONE pair only — the include is
    // child 0, the identity template child 1, the key child 2 (the
    // top-level whitespace text nodes are gone by compile time).
    assert_eq!(diags[1].message, "xsl:key : error missing use");
    assert_eq!(diags[1].line, 10);
    assert_eq!(diags[1].path, vec![2]);
}

#[test]
fn mutual_include_re_parses_the_principal_and_prints_its_key_twice() {
    // style.xsl → back.xsl → style.xsl. Neither level matches, so the C loads style.xsl a SECOND
    // time (imports.c:236 — `xsltLoadStyleDocument` has no cache for a document being parsed) and
    // its top level runs again: the include inside THAT parse matches `ancestor->includes` and the
    // principal's `xsl:key` pair prints TWICE. Probed: `file …/p3.xsl line 3 element include` +
    // `recursion detected on included URL …/p3b.xsl`, then the key pair twice. Before this ticket
    // we answered "imported URL" ONE level early and printed the pair once.
    let dir = scratch("inc-cyc-self");
    write_xsl(&dir, "back.xsl", &sheet_with_includes(&["style.xsl"]));
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_includes_and_bad_key(&["back.xsl"]),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert!(r.is_err());
    assert_eq!(diags.len(), 3, "{:?}", compile_diag_lines(&diags));
    // The rejection sits at the PRINCIPAL's own include element, in the
    // second parse — stamped by BOTH loading includes ([0, 0, 0]).
    assert_eq!(
        diags[0].file.as_deref(),
        Some(url_of(&dir, "style.xsl").as_str())
    );
    assert_eq!(diags[0].line, 3);
    assert_eq!(diags[0].name, "include");
    assert_eq!(diags[0].path, vec![0, 0, 0]);
    assert_eq!(
        diags[0].message,
        format!(
            "recursion detected on included URL {}",
            url_of(&dir, "back.xsl")
        )
    );
    // The key pair TWICE: the inner parse's [0, 0, 2], then the principal's
    // own [2] as its top-level loop carries past the include.
    assert_eq!(diags[1].message, "xsl:key : error missing use");
    assert_eq!(diags[1].path, vec![0, 0, 2]);
    assert_eq!(diags[2].message, "xsl:key : error missing use");
    assert_eq!(diags[2].line, 10);
    assert_eq!(diags[2].path, vec![2]);
}

#[test]
fn include_recursion_through_an_imported_style_keeps_the_imported_word() {
    // style.xsl →(include) a.xsl →(import) b.xsl →(include) a.xsl. b's check walks b's own level
    // FIRST (imports.c:68-69, a fresh style with an empty includes stack) and then the ancestor
    // a.xsl, whose `style->doc` IS a.xsl (imports.c:253) — so the match is on an ancestor's
    // DOCUMENT and the word stays "imported" (imports.c:76-77). Probed: `file …/t5b.xsl line 3
    // element include` + `recursion detected on imported URL …/t5a.xsl`.
    let dir = scratch("inc-cyc-import-word");
    write_xsl(&dir, "b.xsl", &sheet_with_includes(&["a.xsl"]));
    write_xsl(&dir, "a.xsl", &sheet_with_imports(&["b.xsl"], "vA"));
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_includes_and_bad_key(&["a.xsl"]),
    );
    let (_, diags) = compile_scratch_with_diags(&dir);
    assert_eq!(diags.len(), 2, "{:?}", compile_diag_lines(&diags));
    assert_eq!(
        diags[0].file.as_deref(),
        Some(url_of(&dir, "b.xsl").as_str())
    );
    assert_eq!(diags[0].line, 3);
    assert_eq!(diags[0].name, "include");
    assert_eq!(
        diags[0].message,
        format!(
            "recursion detected on imported URL {}",
            url_of(&dir, "a.xsl")
        )
    );
    assert_eq!(diags[1].message, "xsl:key : error missing use");
}

#[test]
fn nesting_depth_counts_included_documents_too() {
    // imports.c:86-89 — the includes walk has its OWN `++depth` and its own
    // cap arm, so a deep chain of INCLUDES reaches 40 exactly like a chain
    // of imports does. Every level's includes stack holds one more document
    // than the level below it (imports.c:255-256 pushes, :268 pops), so
    // s39's check walks 1 document + 39 includes = 40 steps and answers the
    // depth message for the href that was never read.
    let dir = scratch("inc-depth");
    for i in 1..=39 {
        let next = format!("s{}.xsl", i + 1);
        write_xsl(
            &dir,
            &format!("s{i}.xsl"),
            &sheet_with_includes(&[next.as_str()]),
        );
    }
    write_xsl(&dir, "style.xsl", &sheet_with_includes(&["s1.xsl"]));
    let (_, diags) = compile_scratch_with_diags(&dir);
    assert_eq!(diags.len(), 1, "{:?}", compile_diag_lines(&diags));
    // The check runs BEFORE the file is read, so s40 need not exist — and
    // the URI it carries is s40's.
    assert_eq!(
        diags[0].message,
        format!(
            "maximum nesting depth exceeded: {}",
            url_of(&dir, "s40.xsl")
        )
    );
    assert_eq!(diags[0].line, 3);
    assert_eq!(diags[0].name, "include");
}

#[test]
fn effective_output_principal_shadows_the_import() {
    // G2: the principal wins when it declares the same field — first-wins
    // in chain order, and the principal is first.
    let dir = scratch("eff-shadow");
    write_xsl(
        &dir,
        "imp.xsl",
        &sheet_with_output("doctype-system=\"imp.dtd\"", &[]),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_output("doctype-system=\"prin.dtd\"", &["imp.xsl"]),
    );
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(
        s.effective_output().doctype_system.as_deref(),
        Some("prin.dtd")
    );
}

#[test]
fn effective_output_last_declared_import_wins() {
    // H1: A imports [B, C] in document order; the chain is A, C, B (the
    // LAST declared import has the highest precedence) — C's field wins.
    let dir = scratch("eff-precedence");
    write_xsl(
        &dir,
        "b.xsl",
        &sheet_with_output("doctype-system=\"b.dtd\"", &[]),
    );
    write_xsl(
        &dir,
        "c.xsl",
        &sheet_with_output("doctype-system=\"c.dtd\"", &[]),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_output("", &["b.xsl", "c.xsl"]),
    );
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(
        s.effective_output().doctype_system.as_deref(),
        Some("c.dtd")
    );
}

#[test]
fn include_folds_templates_globals_keys_into_the_principal() {
    let dir = scratch("include-fold");
    // MERGE_CHILD carries a key (kChild), a global (vChild) and a template.
    write_xsl(&dir, "inc.xsl", MERGE_CHILD);
    write_xsl(&dir, "style.xsl", &sheet_with_includes(&["inc.xsl"]));
    let s = compile_scratch(&dir).unwrap();
    // The include's variable folded into the principal's globals.
    assert!(s.globals.iter().any(|g| g.name == "vChild"));
    // The include's key folded into the principal's keys.
    assert!(s.keys.iter().any(|k| k.name == "kChild"));
    // IDENT has 1 template; the include adds 1 → 2, both in the principal.
    assert_eq!(s.registry.templates.len(), 2);
    // The includes list is cleared after the fold.
    assert!(s.includes.is_empty());
}

#[test]
fn include_exclude_ns_folds_into_the_principal() {
    // The included root's exclude-result-prefixes land in the principal's
    // exclusion list (imports.c:252-265 → xslt.c:6487), so the included
    // prefix's declarations are stripped from the result (general/bug-36-).
    let dir = scratch("include-exclude");
    let inc = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:n="urn:inc" exclude-result-prefixes="n">
  <xsl:template match="/"><r/></xsl:template>
</xsl:stylesheet>
"#;
    write_xsl(&dir, "inc.xsl", inc);
    write_xsl(&dir, "style.xsl", &sheet_with_includes(&["inc.xsl"]));
    let s = compile_scratch(&dir).unwrap();
    assert!(s.exclude_ns.iter().any(|h| h == "urn:inc"));
}

#[test]
fn include_preprocess_relocates_decl_for_parent_excluded_href() {
    // The include's OWN root declares no exclusion, but the PARENT excludes
    // urn:foo — the decl-move inside the included tree still relocates the
    // <out> declaration onto the root (the parent's stack is in scope).
    let doc = parse_at(
        INC_EXCL_BODY.as_bytes(),
        Some("inc.xsl"),
        XSLT_PARSE_OPTIONS,
    )
    .unwrap();
    let style = compile_included(doc, &["urn:foo".to_string()]);
    let root_defs = decl_hrefs(&style.doc, style.root);
    assert!(
        root_defs.contains(&"urn:foo".to_string()),
        "the parent's exclusion should relocate the decl onto the root: {root_defs:?}"
    );
    let out = find_elem(&style.doc, style.root, "out").unwrap();
    assert!(
        decl_hrefs(&style.doc, out).is_empty(),
        "the decl should be moved off <out>"
    );
}

#[test]
fn include_preprocess_without_parent_exclusion_keeps_decl() {
    // Control: an EMPTY parent stack means only the include's own (absent)
    // root table is in scope, so the <out> declaration stays put.
    let doc = parse_at(
        INC_EXCL_BODY.as_bytes(),
        Some("inc.xsl"),
        XSLT_PARSE_OPTIONS,
    )
    .unwrap();
    let style = compile_included(doc, &[]);
    let out = find_elem(&style.doc, style.root, "out").unwrap();
    assert!(
        decl_hrefs(&style.doc, out).contains(&"urn:foo".to_string()),
        "without a parent exclusion the decl stays on <out>"
    );
}

#[test]
fn include_preprocess_unions_parent_and_own_root_exclusions() {
    // The include's own root excludes urn:bar AND the parent excludes
    // urn:foo: BOTH hrefs are in the preprocessing stack (the seed is the
    // union), so a declaration of each is relocated off its element — the
    // parent's moves <out>'s foo, the own-root's moves <sub>'s bar.
    let inc = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:bar="urn:bar" exclude-result-prefixes="bar">
  <xsl:template match="/">
    <out xmlns:foo="urn:foo"><sub xmlns:bar="urn:bar">x</sub></out>
  </xsl:template>
</xsl:stylesheet>
"#;
    let doc = parse_at(inc.as_bytes(), Some("inc.xsl"), XSLT_PARSE_OPTIONS).unwrap();
    let style = compile_included(doc, &["urn:foo".to_string()]);
    // The parent's urn:foo moved <out>'s declaration off.
    let out = find_elem(&style.doc, style.root, "out").unwrap();
    assert!(
        decl_hrefs(&style.doc, out).is_empty(),
        "the parent's exclusion should move <out>'s foo decl"
    );
    // The own-root's urn:bar moved <sub>'s declaration off.
    let sub = find_elem(&style.doc, style.root, "sub").unwrap();
    assert!(
        decl_hrefs(&style.doc, sub).is_empty(),
        "the own-root exclusion should move <sub>'s bar decl"
    );
}

#[test]
fn include_unparsable_href_is_rejected() {
    // on the xsl:include site (imports.c:227-230 raises
    // `xsl:include : invalid URI reference`). A backslash href does not
    // parse as a URI reference, so xmlBuildURI returns NULL and the load
    // FAILS even when the included file exists.
    let dir = scratch("unparsable-include");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    write_xsl(&dir.join("sub"), "inc.xsl", &sheet_with_includes(&[]));
    write_xsl(&dir, "style.xsl", &sheet_with_includes(&["sub\\inc.xsl"]));
    assert!(compile_err(&dir).contains("invalid URI reference"));
}

#[test]
fn include_extension_prefixes_fold_into_the_principal() {
    // Same mechanism for extension-element-prefixes (xslt.c:6488): the
    // included root's tokens register on the principal.
    let dir = scratch("include-extpfx");
    let inc = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:ex="urn:ext" extension-element-prefixes="ex">
  <xsl:template match="/"><r/></xsl:template>
</xsl:stylesheet>
"#;
    write_xsl(&dir, "inc.xsl", inc);
    write_xsl(&dir, "style.xsl", &sheet_with_includes(&["inc.xsl"]));
    let s = compile_scratch(&dir).unwrap();
    assert!(s.extension_prefixes.iter().any(|p| p == "ex"));
}

#[test]
fn ext_tokens_cut_at_the_include_position() {
    // libxslt registers an included root's tokens on the
    // PARENT as the include is parsed (imports.c:265 → xslt.c:6488) and reads
    // them WHEN THE BODY IS PARSED, so a principal template ABOVE the
    // `xsl:include` sees NONE of them. The splice puts the included root's
    // own entries BEFORE the `Include` entry, and the include's tokens are
    // registered before those — hence [0, 1, 1, 1].
    let dir = scratch("m34a2hx-cut");
    write_xsl(
        &dir,
        "inc.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:ex="urn:ext" extension-element-prefixes="ex">
  <xsl:template name="inc"/>
</xsl:stylesheet>
"#,
    );
    write_xsl(
        &dir,
        "style.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:ex="urn:ext">
  <xsl:template match="/a"><r/></xsl:template>
  <xsl:include href="inc.xsl"/>
  <xsl:template match="/b"><r/></xsl:template>
</xsl:stylesheet>
"#,
    );
    let s = compile_scratch(&dir).unwrap();
    // The union is unchanged by the cut — only the per-position view is.
    assert_eq!(s.extension_prefixes, vec!["ex".to_string()]);
    let (kinds, upto) = spine_view(&s);
    assert_eq!(
        kinds,
        vec![
            TopLevelKind::Template,
            TopLevelKind::Template,
            TopLevelKind::Include,
            TopLevelKind::Template,
        ],
        "the included root's template is spliced at the include's position"
    );
    assert_eq!(upto, vec![0, 1, 1, 1]);
    // The two readers of the cut.
    assert!(
        s.ext_tokens(s.top_level[0].1).is_empty(),
        "a template ABOVE the include sees no token"
    );
    assert_eq!(s.ext_tokens(s.top_level[3].1), ["ex"], "one BELOW it does");
    // A node that is NOT on the spine sees everything (the off-spine
    // literal-result fallback walk in `compile_instructions`).
    // The stylesheet ROOT is not on the spine (the spine holds the top-level
    // elements), so an off-spine node sees everything.
    assert_eq!(s.ext_tokens(s.root), ["ex"]);
}

#[test]
fn exclusion_href_stack_cuts_at_the_include_position() {
    // An included root's excluded hrefs push onto the stylesheet's
    // exclusion stack (xslt.c:6487) and the stack is NEVER popped between
    // includes (imports.c:259-263); `xsltGetInheritedNsList` runs at each
    // template's PARSE (xslt.c:5419). So a template inside an include parsed
    // BEFORE an excluding include still inherits the declaration — the docbook
    // corpus is exactly this (the autoidx module keeps `xmlns:xlink` although
    // later modules exclude it). The excluded root's OWN templates do not:
    // its root's hrefs are pushed before its top level is walked (:6487 →
    // :6499), so its templates see the exclusion. Hence [0, 0, 0, 1, 1, 1].
    let dir = scratch("excl-cut");
    write_xsl(
        &dir,
        "inc1.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:ex="urn:ex">
  <xsl:template name="t1"/>
</xsl:stylesheet>
"#,
    );
    write_xsl(
        &dir,
        "inc2.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:ex="urn:ex" exclude-result-prefixes="ex">
  <xsl:template name="t2"/>
</xsl:stylesheet>
"#,
    );
    write_xsl(
        &dir,
        "style.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/a"><r/></xsl:template>
  <xsl:include href="inc1.xsl"/>
  <xsl:include href="inc2.xsl"/>
  <xsl:template match="/b"><r/></xsl:template>
</xsl:stylesheet>
"#,
    );
    let s = compile_scratch(&dir).unwrap();
    // The union is unchanged by the cut — only the per-position view is.
    assert_eq!(s.exclude_ns, ["urn:ex".to_string()]);
    let kinds: Vec<TopLevelKind> = s.top_level.iter().map(|&(k, _)| k).collect();
    assert_eq!(
        kinds,
        vec![
            TopLevelKind::Template,
            TopLevelKind::Template,
            TopLevelKind::Include,
            TopLevelKind::Template,
            TopLevelKind::Include,
            TopLevelKind::Template,
        ],
        "the included roots' templates are spliced at their includes' positions"
    );
    let excl: Vec<Vec<String>> = s
        .top_level
        .iter()
        .map(|&(_, n)| s.exclude_ns_upto(n).to_vec())
        .collect();
    assert_eq!(
        excl,
        vec![
            Vec::new(),
            Vec::new(),
            Vec::new(),
            vec!["urn:ex".to_string()],
            vec!["urn:ex".to_string()],
            vec!["urn:ex".to_string()],
        ]
    );
    // A node NOT on the spine sees everything.
    assert_eq!(s.exclude_ns_upto(s.root), ["urn:ex".to_string()]);
}

#[test]
fn ext_tokens_arrive_at_the_nested_include_position() {
    // The token arrives ONE LEVEL DEEPER, so it is registered while mid.xsl
    // is parsed — visible to mid's OWN templates that follow its nested
    // include, and to the principal's templates that follow mid, but NOT to
    // mid's earlier ones nor to the principal's template above mid.
    let dir = scratch("nested-2");
    write_xsl(
        &dir,
        "inc.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:ex="urn:ext" extension-element-prefixes="ex">
  <xsl:template name="inc"/>
</xsl:stylesheet>
"#,
    );
    write_xsl(
        &dir,
        "mid.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/b"><r/></xsl:template>
  <xsl:include href="inc.xsl"/>
  <xsl:template match="/c"><r/></xsl:template>
</xsl:stylesheet>
"#,
    );
    write_xsl(
        &dir,
        "style.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:ex="urn:ext">
  <xsl:template match="/a"><r/></xsl:template>
  <xsl:include href="mid.xsl"/>
</xsl:stylesheet>
"#,
    );
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(s.extension_prefixes, vec!["ex".to_string()]);
    let (kinds, upto) = spine_view(&s);
    assert_eq!(
        kinds,
        vec![
            TopLevelKind::Template, // the principal's, ABOVE mid
            TopLevelKind::Template, // mid's, BEFORE its nested include
            TopLevelKind::Template, // inc's
            TopLevelKind::Template, // mid's, AFTER its nested include
            TopLevelKind::Include,
        ],
        "the nested include's entries are spliced at ITS position"
    );
    assert_eq!(upto, vec![0, 0, 1, 1, 1]);
}

#[test]
fn include_missing_href_is_rejected() {
    let dir = scratch("include-nohref");
    write_xsl(
        &dir,
        "style.xsl",
        &IDENT_XSL.replace(
            "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">",
            "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  <xsl:include/>",
        ),
    );
    assert!(compile_err(&dir).contains("href"));
}

#[test]
fn include_unreadable_file_is_rejected() {
    // The pair (with the loader's rows) is in the SINK, the Err
    // carries no text.
    let dir = scratch("include-unreadable");
    write_xsl(&dir, "style.xsl", &sheet_with_includes(&["nope.xsl"]));
    let lines = compile_err_lines(&dir);
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("xsl:include : unable to load ")),
        "got: {lines:?}"
    );
}

#[test]
fn include_recursion_detected() {
    // Self-include: the resolved URI equals the style's own document URL.
    let dir = scratch("include-self");
    write_xsl(&dir, "style.xsl", &sheet_with_includes(&["style.xsl"]));
    assert!(compile_err(&dir).contains("recursion"));
}

#[test]
fn include_href_resolves_against_the_elements_xml_base() {
    // Probe L1: the oracle loads sub/inc.xsl; before the fix we loaded inc.xsl (chain[0] only).
    let dir = scratch_sub("include-elem-base");
    write_xsl(&dir, "inc.xsl", &sheet_with_var("vTop"));
    write_xsl(&dir, "sub/inc.xsl", &sheet_with_var("vSub"));
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_raw_top("", "  <xsl:include xml:base=\"sub/\" href=\"inc.xsl\"/>\n"),
    );
    let s = compile_scratch(&dir).unwrap();
    assert!(s.globals.iter().any(|g| g.name == "vSub"));
    assert!(!s.globals.iter().any(|g| g.name == "vTop"));
}

#[test]
fn include_href_resolves_against_the_roots_xml_base() {
    // Probe L3: the element's only other ancestor is the stylesheet root,
    // so its xml:base is part of the walk too.
    let dir = scratch_sub("include-root-base");
    write_xsl(&dir, "inc.xsl", &sheet_with_var("vTop"));
    write_xsl(&dir, "sub/inc.xsl", &sheet_with_var("vSub"));
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_raw_top(" xml:base=\"sub/\"", "  <xsl:include href=\"inc.xsl\"/>\n"),
    );
    let s = compile_scratch(&dir).unwrap();
    assert!(s.globals.iter().any(|g| g.name == "vSub"));
    assert!(!s.globals.iter().any(|g| g.name == "vTop"));
}

#[test]
fn include_href_combines_the_root_and_element_xml_base() {
    // Probe L4: the walk goes from the ELEMENT up, so the element's base is
    // resolved against the root's (tree.c:5042-5052) → sub/deep/inc.xsl.
    let dir = scratch("include-combined-base");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::create_dir_all(dir.join("sub").join("deep")).unwrap();
    write_xsl(&dir, "inc.xsl", &sheet_with_var("vTop"));
    write_xsl(&dir, "sub/inc.xsl", &sheet_with_var("vSub"));
    write_xsl(&dir, "sub/deep/inc.xsl", &sheet_with_var("vDeep"));
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_raw_top(
            " xml:base=\"sub/\"",
            "  <xsl:include xml:base=\"deep/\" href=\"inc.xsl\"/>\n",
        ),
    );
    let s = compile_scratch(&dir).unwrap();
    assert!(s.globals.iter().any(|g| g.name == "vDeep"));
    assert!(!s.globals.iter().any(|g| g.name == "vSub"));
    assert!(!s.globals.iter().any(|g| g.name == "vTop"));
}

#[test]
fn include_href_without_xml_base_still_uses_the_document_url() {
    // Control: `node_base`'s document-URL fallback IS chain[0] (every style
    // is parsed with the resolved URI and compiled with the same string),
    // so the no-xml:base shapes are unchanged.
    let dir = scratch_sub("include-no-base");
    write_xsl(&dir, "inc.xsl", &sheet_with_var("vTop"));
    write_xsl(&dir, "sub/inc.xsl", &sheet_with_var("vSub"));
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_raw_top("", "  <xsl:include href=\"inc.xsl\"/>\n"),
    );
    let s = compile_scratch(&dir).unwrap();
    assert!(s.globals.iter().any(|g| g.name == "vTop"));
    assert!(!s.globals.iter().any(|g| g.name == "vSub"));
}

// ------------------------------------------------------------------
// The `xsl:import` ELEMENT's own xml:base resolves its @href.
// imports.c:135-136 — `xmlNodeGetBase(style->doc, cur)`, the walk
// wired into `load_include`; the two C functions read the base identically.
// ------------------------------------------------------------------

#[test]
fn import_href_resolves_against_the_elements_xml_base() {
    // Probe I1: the oracle loads sub/imp.xsl; before the fix we loaded imp.xsl (chain[0] only).
    // Probe I7 (a global `document('data.xml')` in the imported sheet) says the same thing one
    // level deeper: the oracle prints SUB, we printed TOP.
    let dir = scratch_sub("import-elem-base");
    write_xsl(&dir, "imp.xsl", &sheet_with_var("vTop"));
    write_xsl(&dir, "sub/imp.xsl", &sheet_with_var("vSub"));
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_raw_top("", "  <xsl:import xml:base=\"sub/\" href=\"imp.xsl\"/>\n"),
    );
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(s.imports.len(), 1);
    assert!(s.imports[0].globals.iter().any(|g| g.name == "vSub"));
    assert!(!s.imports[0].globals.iter().any(|g| g.name == "vTop"));
}

#[test]
fn import_href_resolves_against_the_roots_xml_base() {
    // Probe I3: the element's only other ancestor is the stylesheet root,
    // so its xml:base is part of the walk too.
    let dir = scratch_sub("import-root-base");
    write_xsl(&dir, "imp.xsl", &sheet_with_var("vTop"));
    write_xsl(&dir, "sub/imp.xsl", &sheet_with_var("vSub"));
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_raw_top(" xml:base=\"sub/\"", "  <xsl:import href=\"imp.xsl\"/>\n"),
    );
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(s.imports.len(), 1);
    assert!(s.imports[0].globals.iter().any(|g| g.name == "vSub"));
    assert!(!s.imports[0].globals.iter().any(|g| g.name == "vTop"));
}

#[test]
fn import_href_combines_the_root_and_element_xml_base() {
    // Probe I4: the walk goes from the ELEMENT up, so the element's base is
    // resolved against the root's (tree.c:5042-5052) → sub/deep/imp.xsl.
    let dir = scratch("import-combined-base");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::create_dir_all(dir.join("sub").join("deep")).unwrap();
    write_xsl(&dir, "imp.xsl", &sheet_with_var("vTop"));
    write_xsl(&dir, "sub/imp.xsl", &sheet_with_var("vSub"));
    write_xsl(&dir, "sub/deep/imp.xsl", &sheet_with_var("vDeep"));
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_raw_top(
            " xml:base=\"sub/\"",
            "  <xsl:import xml:base=\"deep/\" href=\"imp.xsl\"/>\n",
        ),
    );
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(s.imports.len(), 1);
    assert!(s.imports[0].globals.iter().any(|g| g.name == "vDeep"));
    assert!(!s.imports[0].globals.iter().any(|g| g.name == "vSub"));
    assert!(!s.imports[0].globals.iter().any(|g| g.name == "vTop"));
}

#[test]
fn import_href_without_xml_base_still_uses_the_document_url() {
    // Control: `node_base`'s document-URL fallback IS chain[0]
    // — every style's doc is parsed with the resolved URI (parser.rs:3899)
    // and compiled with the same string as `base_uri` — so the no-xml:base
    // shapes are unchanged. I5 pins a base with NO trailing slash too.
    let dir = scratch_sub("import-no-base");
    write_xsl(&dir, "imp.xsl", &sheet_with_var("vTop"));
    write_xsl(&dir, "sub/imp.xsl", &sheet_with_var("vSub"));
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_raw_top("", "  <xsl:import href=\"imp.xsl\"/>\n"),
    );
    let s = compile_scratch(&dir).unwrap();
    assert!(s.imports[0].globals.iter().any(|g| g.name == "vTop"));
    assert!(!s.imports[0].globals.iter().any(|g| g.name == "vSub"));

    let dir2 = scratch_sub("import-noslash-base");
    write_xsl(&dir2, "sub/imp.xsl", &sheet_with_var("vSub"));
    write_xsl(
        &dir2,
        "style.xsl",
        &sheet_with_raw_top(
            "",
            "  <xsl:import xml:base=\"sub\" href=\"sub/imp.xsl\"/>\n",
        ),
    );
    let s2 = compile_scratch(&dir2).unwrap();
    assert!(s2.imports[0].globals.iter().any(|g| g.name == "vSub"));
}

#[test]
fn import_inside_an_import_resolves_against_the_elements_xml_base() {
    // Probe I6: an import INSIDE an imported sheet whose element carries a
    // base. Before the fix the href resolved against chain[0] = the imported
    // file's own URL, i.e. back onto sub/mid.xsl, so the cycle check fired
    // ("recursion detected"); the oracle loads sub/deep/imp.xsl.
    let dir = scratch("import-nested-base");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::create_dir_all(dir.join("sub").join("deep")).unwrap();
    write_xsl(&dir, "sub/deep/imp.xsl", &sheet_with_var("vDeep"));
    write_xsl(&dir, "imp.xsl", &sheet_with_var("vTop"));
    write_xsl(
        &dir,
        "sub/mid.xsl",
        &sheet_with_raw_top(
            "",
            "  <xsl:import xml:base=\"deep/\" href=\"imp.xsl\"/>\n  \
                 <xsl:variable name=\"vMid\"/>\n",
        ),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_raw_top("", "  <xsl:import href=\"sub/mid.xsl\"/>\n"),
    );
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(s.imports.len(), 1);
    assert_eq!(s.imports[0].imports.len(), 1);
    assert!(
        s.imports[0].imports[0]
            .globals
            .iter()
            .any(|g| g.name == "vDeep")
    );
    assert!(s.imports[0].globals.iter().any(|g| g.name == "vMid"));
}

#[test]
fn import_element_base_still_feeds_the_cycle_check() {
    // The cycle check compares the RESOLVED URI against the ancestor doc
    // URLs (imports.c:75/91) — honouring the base must not disable it:
    // `xml:base="sub/"` + `href="../style.xsl"` resolves back onto the
    // principal's own URL. Probe I8/I9 (both sides error) pin the shape.
    let dir = scratch_sub("import-cycle-base");
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_raw_top(
            "",
            "  <xsl:import xml:base=\"sub/\" href=\"../style.xsl\"/>\n",
        ),
    );
    let err = compile_err(&dir);
    assert!(err.contains("recursion detected"), "{err}");
}

// ------------------------------------------------------------------
// The included root's xsl:output / version / strip-space rules
// fold INTO the principal (xsltParseStylesheetTop runs them against the
// parent style, imports.c:252-265 — the TODO at imports.c:259-263).
// ------------------------------------------------------------------

#[test]
fn include_output_version_folds_into_the_principal() {
    let dir = scratch("include-out-ver");
    let inc = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output version="1.1"/>
  <xsl:template match="/"><r/></xsl:template>
</xsl:stylesheet>
"#;
    write_xsl(&dir, "inc.xsl", inc);
    write_xsl(&dir, "style.xsl", &sheet_with_includes(&["inc.xsl"]));
    let s = compile_scratch(&dir).unwrap();
    // The included @version reaches the principal's declaration version.
    assert_eq!(s.version, "1.1");
}

#[test]
fn include_output_settings_fold_into_the_principal() {
    let dir = scratch("include-out-set");
    let inc = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output method="text" indent="no" omit-xml-declaration="yes" encoding="UTF-8"/>
  <xsl:template match="/"><r/></xsl:template>
</xsl:stylesheet>
"#;
    write_xsl(&dir, "inc.xsl", inc);
    write_xsl(&dir, "style.xsl", &sheet_with_includes(&["inc.xsl"]));
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(s.output.method.as_deref(), Some("text"));
    assert_eq!(s.output.indent, Some(false));
    assert_eq!(s.output.omit_xml_declaration, Some(true));
    assert_eq!(s.output.encoding.as_deref(), Some("UTF-8"));
}

#[test]
fn include_output_order_is_document_order() {
    // The include comes BEFORE the principal's own output, so the
    // principal's LATER declaration wins — libxslt walks the top level in
    // document order (xslt.c:6219). An append-at-end fold would put the
    // include's version last and get this wrong.
    let dir = scratch("include-out-order");
    let inc = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output version="1.1"/>
</xsl:stylesheet>
"#;
    write_xsl(&dir, "inc.xsl", inc);
    let style = IDENT_XSL.replace(
            "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">",
            "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  <xsl:include href=\"inc.xsl\"/>\n  <xsl:output version=\"2.0\"/>",
        );
    write_xsl(&dir, "style.xsl", &style);
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(s.version, "2.0");
}

#[test]
fn nested_include_folds_templates_globals_keys_into_the_principal() {
    let dir = scratch("nested-include-fold");
    write_xsl(&dir, "inc2.xsl", NESTED_CHILD);
    write_xsl(&dir, "inc.xsl", &sheet_with_includes(&["inc2.xsl"]));
    write_xsl(&dir, "style.xsl", &sheet_with_includes(&["inc.xsl"]));
    let s = compile_scratch(&dir).unwrap();
    // The NESTED include's variable/key/template reach the principal.
    assert!(s.globals.iter().any(|g| g.name == "vGrand"));
    assert!(s.keys.iter().any(|k| k.name == "kGrand"));
    // IDENT (1) + inc's identity (1) + inc2's `b` template (1) = 3.
    assert_eq!(s.registry.templates.len(), 3);
    // The nested template's elem resolves in the PRINCIPAL arena (the
    // nested document was absorbed by the arena merge) and reads its own
    // attributes/pattern from there.
    let b_tmpl = s
        .registry
        .templates
        .iter()
        .find(|t| plain_attr(&s.doc, t.elem, "match") == Some("b"))
        .expect("the folded `b` template");
    assert_eq!(s.doc.get(b_tmpl.elem).kind, NodeKind::Element);
    assert_eq!(s.doc.children(b_tmpl.elem).len(), 1);
    // The includes list is cleared after the fold (nested included too).
    assert!(s.includes.is_empty());
}

#[test]
fn nested_include_imports_attach_to_the_principal_chain() {
    let dir = scratch("nested-import-via-include");
    write_xsl(&dir, "imp.xsl", &sheet_with_imports(&[], "vImp"));
    write_xsl(&dir, "inc.xsl", &sheet_with_imports(&["imp.xsl"], "vMid"));
    write_xsl(&dir, "style.xsl", &sheet_with_includes(&["inc.xsl"]));
    let s = compile_scratch(&dir).unwrap();
    // The included document's OWN import attaches to the PRINCIPAL's
    // chain (libxslt: xsltParseStylesheetImport against the parent style).
    assert_eq!(s.imports.len(), 1);
    assert_eq!(s.imports[0].registry.templates.len(), 1);
    // It is reachable through the precedence chain (globals/keys/lookup).
    assert_eq!(s.import_chain().len(), 2);
    // Its stored NodeIds resolve in the principal arena.
    let imp = &s.imports[0];
    assert_eq!(s.doc.get(imp.root).name, "stylesheet");
    assert_eq!(s.doc.get(imp.registry.templates[0].elem).name, "template");
    // The imported document's OWN global stays on the import style —
    // imports keep their precedence separation (globals are resolved
    // chain-wide at runtime), NOT folded into the principal.
    assert!(imp.globals.iter().any(|g| g.name == "vImp"));
    assert!(!s.globals.iter().any(|g| g.name == "vImp"));
    // The INCLUDED document's own global (vMid) DOES fold into the
    // principal — include has no precedence separation.
    assert!(s.globals.iter().any(|g| g.name == "vMid"));
}

#[test]
fn nested_include_self_reference_is_recursion() {
    // inc.xsl includes ITSELF: the nested load's cycle chain carries
    // inc's own URL (compile_inner passes [inc_uri, principal_uri]).
    let dir = scratch("nested-include-self");
    let inc = IDENT_XSL.replace(
        "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">",
        "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  <xsl:include href=\"inc.xsl\"/>",
    );
    write_xsl(&dir, "inc.xsl", &inc);
    write_xsl(&dir, "style.xsl", &sheet_with_includes(&["inc.xsl"]));
    assert!(compile_err(&dir).contains("recursion"));
}

#[test]
fn nested_include_templates_register_in_document_order() {
    // libxslt registers each top-level template AS ENCOUNTERED during the
    // parse walk (xslt.c:6242) — a nested include's templates interleave
    // with the parent's at the include element's position. The
    // registration order decides equal-priority ties (a later
    // registration wins, pattern.c:2173/2194).
    let dir = scratch("nested-include-order");
    write_xsl(
        &dir,
        "inc2.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="t2"/>
</xsl:stylesheet>
"#,
    );
    write_xsl(
        &dir,
        "inc.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="t1"/>
  <xsl:include href="inc2.xsl"/>
  <xsl:template match="t3"/>
</xsl:stylesheet>
"#,
    );
    write_xsl(&dir, "style.xsl", &sheet_with_includes(&["inc.xsl"]));
    let s = compile_scratch(&dir).unwrap();
    let matches: Vec<String> = s
        .registry
        .templates
        .iter()
        .map(|t| {
            plain_attr(&s.doc, t.elem, "match")
                .unwrap_or("")
                .to_string()
        })
        .collect();
    // The order is the MERGED document order — `sheet_with_includes`
    // puts the include FIRST, so T1, T2 (nested — at the include element's
    // position), T3, and only then the principal's own IDENT template.
    assert_eq!(matches, vec!["t1", "t2", "t3", "@*|node()"]);
}

#[test]
fn include_template_loses_to_a_principal_template_parsed_after_it() {
    // The PLAN's J3 discriminator: the include comes FIRST and carries an
    // EMPTY match="page"; the principal's real template is parsed LAST, so
    // IT wins the tie (libxslt prints PRINCIPAL, we used to print nothing).
    let dir = scratch("m211c4-before");
    write_xsl(
        &dir,
        "inc.xsl",
        &sheet_body(r#"  <xsl:template match="page"/>"#),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_body(
            r#"  <xsl:include href="inc.xsl"/>
  <xsl:template match="page"><r>PRINCIPAL</r></xsl:template>"#,
        ),
    );
    let s = compile_scratch(&dir).unwrap();
    // Registration order = merged document order: the included one FIRST.
    assert_eq!(registered_matches(&s), vec!["page", "page"]);
    let list = s
        .registry
        .by_name
        .get(&("page".to_string(), None, None))
        .expect("the match='page' list");
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].template, 1); // the principal's, registered last
    assert_eq!(list[1].template, 0); // the included one
    // `position` is the registration index (pattern.c:2044).
    assert_eq!(s.registry.templates[0].position, 0);
    assert_eq!(s.registry.templates[1].position, 1);
}

#[test]
fn include_parsed_last_still_wins_the_tie() {
    // J3b (the control that already agreed): the include is LAST, so its
    // empty template wins and nothing is printed.
    let dir = scratch("m211c4-after");
    write_xsl(
        &dir,
        "inc.xsl",
        &sheet_body(r#"  <xsl:template match="page"/>"#),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_body(
            r#"  <xsl:template match="page"><r>PRINCIPAL</r></xsl:template>
  <xsl:include href="inc.xsl"/>"#,
        ),
    );
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(registered_matches(&s), vec!["page", "page"]);
    let list = s
        .registry
        .by_name
        .get(&("page".to_string(), None, None))
        .expect("the match='page' list");
    assert_eq!(list[0].template, 1); // the included one, registered last
    assert!(s.registry.templates[0].owner_url.is_none());
    assert!(s.registry.templates[1].owner_url.is_some());
}

#[test]
fn interleaved_templates_keep_the_merged_document_order() {
    // BEFORE / INC(INCLUDED) / AFTER: the LAST parsed template (AFTER) wins,
    // and the middle one keeps the included file's URL.
    let dir = scratch("m211c4-interleave");
    write_xsl(
        &dir,
        "inc.xsl",
        &sheet_body(r#"  <xsl:template match="page"><r>INCLUDED</r></xsl:template>"#),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_body(
            r#"  <xsl:template match="page"><r>BEFORE</r></xsl:template>
  <xsl:include href="inc.xsl"/>
  <xsl:template match="page"><r>AFTER</r></xsl:template>"#,
        ),
    );
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(registered_matches(&s), vec!["page"; 3]);
    let list = s
        .registry
        .by_name
        .get(&("page".to_string(), None, None))
        .expect("the match='page' list");
    let order: Vec<usize> = list.iter().map(|e| e.template).collect();
    // Registered BEFORE(0), INCLUDED(1), AFTER(2) → ties put the LAST first.
    assert_eq!(order, vec![2, 1, 0]);
    assert!(s.registry.templates[1].owner_url.is_some());
    assert!(s.registry.templates[0].owner_url.is_none());
    assert!(s.registry.templates[2].owner_url.is_none());
}

#[test]
fn include_template_priority_still_beats_parse_order() {
    // An explicit @priority outranks the parse order: the include's
    // priority="2" template is registered FIRST yet still wins.
    let dir = scratch("m211c4-priority");
    write_xsl(
        &dir,
        "inc.xsl",
        &sheet_body(r#"  <xsl:template match="page" priority="2"><r>INCLUDED</r></xsl:template>"#),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_body(
            r#"  <xsl:include href="inc.xsl"/>
  <xsl:template match="page"><r>PRINCIPAL</r></xsl:template>"#,
        ),
    );
    let s = compile_scratch(&dir).unwrap();
    let list = s
        .registry
        .by_name
        .get(&("page".to_string(), None, None))
        .expect("the match='page' list");
    assert_eq!(list[0].template, 0); // the included one (priority 2)
    assert_eq!(list[0].comp.priority, 2.0);
}

#[test]
fn included_literal_result_folds_its_implicit_template() {
    let dir = scratch("m211c5-literal");
    write_xsl(&dir, "inc.xsl", &literal_sheet("<r>INCLUDED-LR</r>"));
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_body(
            r#"  <xsl:include href="inc.xsl"/>
  <xsl:template match="page"><r>PRINCIPAL</r></xsl:template>"#,
        ),
    );
    let s = compile_scratch(&dir).unwrap();
    // Document order: the include comes FIRST, so its folded template is
    // index 0 and the principal's own is index 1.
    assert_eq!(s.registry.templates.len(), 2);
    let folded = &s.registry.templates[0];
    // elem is the INCLUDED document's node, not an element — there is no
    // @match/@name to re-read (that is what used to fail the load).
    assert_eq!(s.doc.get(folded.elem).kind, NodeKind::Root);
    assert_eq!(folded.name, None);
    assert_eq!(folded.mode, None);
    assert_eq!(folded.priority, XSLT_PAT_NO_PRIORITY);
    assert_eq!(folded.position, 0);
    // A one-argument document() in the body resolves against the
    // included file's URL (the RESOLVED href, not the raw one).
    assert!(
        folded
            .owner_url
            .as_deref()
            .is_some_and(|u| u.ends_with("inc.xsl"))
    );
    assert!(s.registry.templates[1].owner_url.is_none());
    // xslt.c:6543 — content = doc->children: the literal root element.
    let kids = s.doc.children(folded.elem);
    assert_eq!(kids.len(), 1);
    assert_eq!(s.doc.get(kids[0]).name, "page");
    // "/" (0.5) outranks match="page" (0.0) and lands in rootMatch.
    assert_eq!(s.registry.root.len(), 1);
    assert_eq!(s.registry.root[0].comp.priority, 0.5);
    assert_eq!(s.registry.root[0].template, 0);
}

#[test]
fn two_included_literal_results_keep_the_registration_order() {
    // Both fold a "/" template at the SAME default priority (0.5), so the
    // tie is decided by registration order — the LAST one wins
    // (pattern.c:2173 head-inserts a later registration FIRST).
    // Probe L4: the oracle prints B.
    let dir = scratch("m211c5-literal-tie");
    write_xsl(&dir, "a.xsl", &literal_sheet("<r>A</r>"));
    write_xsl(&dir, "b.xsl", &literal_sheet("<r>B</r>"));
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_body("  <xsl:include href=\"a.xsl\"/>\n  <xsl:include href=\"b.xsl\"/>"),
    );
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(s.registry.templates.len(), 2);
    assert_eq!(s.registry.root.len(), 2);
    assert_eq!(s.registry.root[0].template, 1); // b.xsl, registered last
    assert_eq!(s.registry.root[1].template, 0); // a.xsl
    assert_eq!(s.registry.templates[0].position, 0);
    assert_eq!(s.registry.templates[1].position, 1);
    assert!(
        s.registry.templates[0]
            .owner_url
            .as_deref()
            .is_some_and(|u| u.ends_with("a.xsl"))
    );
    assert!(
        s.registry.templates[1]
            .owner_url
            .as_deref()
            .is_some_and(|u| u.ends_with("b.xsl"))
    );
}

#[test]
fn nested_included_literal_result_folds_at_its_position() {
    // The literal include sits inside an included stylesheet: it folds at
    // ITS position inside inc1, between inc1's own template and the
    // principal's.
    let dir = scratch("m211c5-literal-nested");
    write_xsl(&dir, "inc2.xsl", &literal_sheet("<r>NESTED-LR</r>"));
    write_xsl(
        &dir,
        "inc1.xsl",
        &sheet_body(
            r#"  <xsl:template match="page"><r>I1</r></xsl:template>
  <xsl:include href="inc2.xsl"/>"#,
        ),
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_body(
            r#"  <xsl:include href="inc1.xsl"/>
  <xsl:template match="page"><r>PRINCIPAL</r></xsl:template>"#,
        ),
    );
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(s.registry.templates.len(), 3);
    let folded = &s.registry.templates[1];
    assert_eq!(s.doc.get(folded.elem).kind, NodeKind::Root);
    assert!(
        folded
            .owner_url
            .as_deref()
            .is_some_and(|u| u.ends_with("inc2.xsl"))
    );
    assert!(
        s.registry.templates[0]
            .owner_url
            .as_deref()
            .is_some_and(|u| u.ends_with("inc1.xsl"))
    );
    assert!(s.registry.templates[2].owner_url.is_none());
}

/// Compile `doc` as a file that a stylesheet with these excluded namespaces includes.
fn compile_included(doc: Document, excluded: &[String]) -> Stylesheet {
    let hooks = Hooks {
        loader: None,
        registered: None,
    };
    let chain = [CycleLevel::own(Some("inc.xsl".to_string()))];
    let outer = Outer {
        excluded,
        ..Outer::new(&chain, hooks)
    };
    Stylesheet::compile_inner(doc, outer, &mut Vec::new()).unwrap()
}
