//! Tests: run.

use super::*;

#[test]
fn a_guarded_run_leaves_both_stacks_empty() {
    // [`TemplPop`] is libxslt's `templPop` (transform.c:3250) on EVERY exit path, so the stack the
    // dump reads stays balanced: a run that stopped at the depth guard unwinds through every apply
    // frame and leaves both stacks empty.
    let xsl = sheet(r#"<xsl:template match="/"><xsl:apply-templates select="."/></xsl:template>"#);
    let style = compile(&xsl);
    let doc = src("<doc/>");
    let mut ctx = TransformContext::new(&style, &doc).unwrap();
    ctx.max_depth = 3;
    let e = ctx.run().unwrap_err();
    assert!(
        e.to_string()
            .contains("A potential infinite template recursion was detected."),
        "{e}"
    );
    assert!(
        ctx.templ_stack.borrow().is_empty(),
        "{:?}",
        ctx.templ_stack.borrow()
    );
    assert!(ctx.local_stack.borrow().is_empty());
}

#[test]
fn erp_bug6_shape_default_kept_excluded_stripped() {
    // bug-6-: the root's default ns (xhtml) is still inherited; the
    // excluded "my" prefix is not.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><html>text</html></xsl:template>"#,
        " xmlns:my=\"http://my/namespace\" xmlns=\"http://www.w3.org/1999/xhtml\" \
             exclude-result-prefixes=\"my\"",
    );
    let out = run(&xsl, "<document/>").unwrap();
    assert_eq!(
        ser(&out),
        "<html xmlns=\"http://www.w3.org/1999/xhtml\">text</html>\n"
    );
}

#[test]
fn erp_own_excluded_decl_stripped_from_lre() {
    // B1: the decl-move (xslt.c:3567-3599) strips the excluded decl off
    // the LRE before the copy — the output carries neither the own decl
    // nor the inherited one.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out xmlns:foo="urn:foo">x</out></xsl:template>"#,
        " xmlns:foo=\"urn:foo\" exclude-result-prefixes=\"foo\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out>x</out>\n");
}

#[test]
fn erp_own_excluded_decl_stripped_nested() {
    // B2: the strip applies at every depth (the C move walks the whole
    // stylesheet tree during preprocessing).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><inner xmlns:foo="urn:foo">x</inner></out></xsl:template>"#,
        " xmlns:foo=\"urn:foo\" exclude-result-prefixes=\"foo\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out><inner>x</inner></out>\n");
}

#[test]
fn erp_binding_readds_stripped_decl() {
    // ctrlF/B6: the LRE's own default decl is stripped (excluded href),
    // but the element binding re-adds it (xsltGetNamespace, transform.c:
    // 1383) — the URI was the element's binding all along.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out xmlns="urn:def">x</out></xsl:template>"#,
        " xmlns:foo=\"urn:def\" exclude-result-prefixes=\"foo\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out xmlns=\"urn:def\">x</out>\n");
}

#[test]
fn a_writesubtree_match_writes_the_file_and_the_run_succeeds() {
    // `--writesubtree` installs WRITE_FILE ONLY (xsltproc.c:641-646), so a
    // matching name goes through and the mkdir walk still runs. The
    // transform SUCCEEDS — nothing was refused, so nothing was logged.
    let path = tmp_path("sec-subtree-hit");
    let _guard = FileGuard(path.clone());
    let sec = SecurityPrefs {
        write_file: crate::parse::parser::SecCheck::Subtree(Some(path.clone())),
        ..SecurityPrefs::default()
    };
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{path}"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    run_sec(&xsl, "<doc/>", &sec).unwrap();
    assert!(read_path(&path).contains("<d>d</d>"));
}

#[test]
fn xsl_text_whitespace_is_kept() {
    // <xsl:text>  </xsl:text> → "  ": the whitespace survives preprocessing
    // (xsl:text's children are verbatim) and the move.
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:text>  </xsl:text></xsl:template>"#);
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "  ");
}

#[test]
fn pi_whitespace_only_content_is_null() {
    // Blank text is stripped by preprocessing → no children → NULL content.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><root><xsl:processing-instruction name="foo"> </xsl:processing-instruction></root></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<root><?foo?></root>\n");
}

#[test]
fn strip_space_removes_blank_text_only() {
    // strip-space "*" removes the all-blank text nodes; non-blank text
    // survives (IS_BLANK_NODE = a text node whose content is all blank).
    let xsl = sheet(&format!(
        "<xsl:strip-space elements=\"*\"/>{}",
        IDENTITY_TPL
    ));
    let doc = run(&xsl, "<doc> <a>keep</a> </doc>").unwrap();
    assert_eq!(text_of(&doc), "keep");
}

#[test]
fn preserve_space_keeps_blank_text() {
    let xsl = sheet(&format!(
        "<xsl:preserve-space elements=\"*\"/>{}",
        IDENTITY_TPL
    ));
    let doc = run(&xsl, "<doc> <a>keep</a> </doc>").unwrap();
    // doc's text " " + a's "keep" + doc's text " " = " keep ".
    assert_eq!(text_of(&doc), " keep ");
}

#[test]
fn no_space_declaration_preserves_whitespace() {
    // stripSpaces == NULL → xsltApplyStripSpaces never runs.
    let xsl = sheet(IDENTITY_TPL);
    let doc = run(&xsl, "<doc> <a>keep</a> </doc>").unwrap();
    assert_eq!(text_of(&doc), " keep ");
}

#[test]
fn xml_space_does_not_prevent_stripping() {
    // probes 2/3: xml:space="preserve" on the stripped element or an
    // ancestor does NOT stop xsltApplyStripSpaces — the stripping is driven
    // purely by the strip-space/preserve-space declarations.
    let xsl = sheet(&format!(
        "<xsl:strip-space elements=\"a\"/>{}",
        IDENTITY_TPL
    ));
    let doc = run(&xsl, "<doc><a xml:space=\"preserve\"> <b>hi</b> </a></doc>").unwrap();
    // a's blank text is stripped despite xml:space; b → default → "hi".
    assert_eq!(text_of(&doc), "hi");
}

#[test]
fn strip_eol_removes_only_the_format_string_s_trailing_newline() {
    // Every libxslt format string these sites build ends in
    // `\n`, and [`Error::Stopped`] / [`Error::Runtime`] carry none (the CLI
    // adds one only when missing). A text with NO trailing newline is
    // returned untouched, so a site may pass either form.
    assert_eq!(strip_eol("message\n"), "message");
    assert_eq!(strip_eol("message"), "message");
    assert_eq!(strip_eol("line1\nline2\n"), "line1\nline2");
    assert_eq!(strip_eol(""), "");
    assert_eq!(strip_eol("\n"), "");
}

/// A run through [`apply_stylesheet_with_opts`] with the profiler armed and a
/// table slot installed — the C ABI's profiling road (a host handed a `FILE *`,
/// transform.c:5879-5881 arms the profiler; the table site stores into the slot
/// instead of our stderr).
fn run_profiled(xsl: &str, xml: &str) -> Result<Document, Error> {
    crate::profile::set_profile(true);
    crate::profile::arm_table_slot();
    let style = compile(&sheet(xsl));
    let mut doc = src(xml);
    let out = apply_stylesheet_with_opts(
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
        None,
        None,
        None,
        None,
        None,
    );
    crate::profile::set_profile(false);
    out
}

#[test]
fn the_armed_table_slot_takes_the_profiling_table() {
    // The C ABI's road: the table the walk produces lands in the slot (the
    // caller writes it to the host's FILE *), NOT to stderr. The table carries
    // the index section and the template that ran.
    let out = run_profiled(
        r#"<xsl:template match="/"><out><xsl:call-template name="t2"/></out></xsl:template>
           <xsl:template name="t2"><n/></xsl:template>"#,
        "<doc/>",
    );
    assert!(out.is_ok());
    let table = crate::profile::take_table_slot().expect("the slot holds the table");
    assert!(table.contains("Index by function name"), "{table}");
    assert!(table.contains(" t2 ("), "{table}");
    // The slot is disarmed after the take (the inline road must not leak it).
    assert!(!crate::profile::table_slot_armed());
}

#[test]
fn a_stopped_run_still_answers_the_table_slot() {
    // transform.c:6165-6166 runs `xsltSaveProfiling` BEFORE the state nulling
    // (:6171-6175), so a run that terminated through `xsl:message` STILL answers
    // the table — the slot holds it even though the run FAILED.
    let out = run_profiled(
        r#"<xsl:template match="/"><xsl:message terminate="yes">bye</xsl:message></xsl:template>"#,
        "<doc/>",
    );
    assert!(matches!(out, Err(Error::Stopped(_))));
    let table = crate::profile::take_table_slot().expect("the slot holds the table");
    assert!(table.contains("Index by function name"), "{table}");
}

#[test]
fn the_armed_rows_slot_carries_the_collection_beside_the_table() {
    // The C ABI's road carries the ROWS beside the table (the same arm): the
    // caller parks them per context for `xsltSaveProfiling` /
    // `xsltGetProfileInformation`, which read the same collection the table site
    // formats. Two templates ran, so two rows come back, each counted.
    let out = run_profiled(
        r#"<xsl:template match="/"><out><xsl:call-template name="t2"/></out></xsl:template>
           <xsl:template name="t2"><n/></xsl:template>"#,
        "<doc/>",
    );
    assert!(out.is_ok());
    let rows = crate::profile::take_rows_slot().expect("the slot holds the rows");
    assert_eq!(rows.len(), 2, "both templates that ran are collected");
    assert!(rows.iter().all(|r| r.nb_calls >= 1));
    // The table and the rows are the SAME collection: re-formatting the rows
    // reproduces the table the site stored (xsltutils.c:2246-2266 / :2469-2482).
    let table = crate::profile::take_table_slot().expect("the slot holds the table");
    assert_eq!(crate::profile::save_profiling(&rows), table);
}

#[test]
fn an_unarmed_run_stores_no_rows() {
    // The CLI road never arms a slot, so the table site prints to stderr and
    // stores NOTHING — the rows slot stays empty for a plain run.
    crate::profile::set_profile(true);
    let style = compile(&sheet(r#"<xsl:template match="/"><w/></xsl:template>"#));
    let mut doc = src("<doc/>");
    let out = apply_stylesheet_with_opts(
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
        None,
        None,
        None,
        None,
        None,
    );
    crate::profile::set_profile(false);
    assert!(out.is_ok());
    assert!(
        crate::profile::take_rows_slot().is_none(),
        "no arm, no rows"
    );
}
