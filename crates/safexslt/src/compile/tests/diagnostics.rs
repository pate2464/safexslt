//! Tests: diagnostics.

use super::*;

/// The engine-start payload: libxml2's OWN block FIRST (a bare `xmlGenericError`, so NO context
/// line of its own), then `xsltTransformError`'s pair. Probed: the judge's second block is exactly
/// `XPath error : …` / `a b` / `  ^`.
#[test]
fn engine_xpath_error_puts_the_block_before_the_pair() {
    let doc = parse_at(b"<r><v/></r>", Some("s.xsl"), XSLT_PARSE_OPTIONS).unwrap();
    // `doc.root()` is the DOCUMENT node (tree.rs:351), so `<v/>` is its
    // first child — line 1.
    let r = doc.children(doc.root())[0];
    let inst = doc.children(r)[0];
    let le = parser::parse_located("a b").unwrap_err();
    assert_eq!(
        engine_xpath_error(&doc, None, inst, "a b", &le, "msg"),
        "XPath error : Invalid expression\na b\n  ^\ncompilation error: file s.xsl \
             line 1 element v\nmsg"
    );
    // An `owner_url` overrides the FILE half only — the
    // line and the element name still come from the node, exactly as
    // `xsltPrintErrorContext` reads them off `node` / `node->doc->URL`
    // (xsltutils.c:694-698).
    assert_eq!(
        engine_xpath_error(&doc, Some("inc.xsl"), inst, "a b", &le, "msg"),
        "XPath error : Invalid expression\na b\n  ^\ncompilation error: file inc.xsl \
             line 1 element v\nmsg"
    );
}

/// The caret block does NOT fire when the raise offset is not < strlen(expr) (error.c
/// 2.11.9:430-442) — `1+` raises at the end, and the judge answers the bare message line alone.
#[test]
fn engine_xpath_error_drops_the_caret_when_the_offset_is_past_the_end() {
    let doc = parse_at(b"<v/>", Some("s.xsl"), XSLT_PARSE_OPTIONS).unwrap();
    let inst = doc.children(doc.root())[0];
    let le = parser::parse_located("1+").unwrap_err();
    assert_eq!(
        engine_xpath_error(&doc, None, inst, "1+", &le, "msg"),
        "XPath error : Invalid expression\ncompilation error: file s.xsl line 1 element v\nmsg"
    );
}

/// `error_context_line` (xsltutils.c:715-727) with libxslt's compile-time
/// `type` word — the six arms, in the C's own order.
#[test]
fn the_context_line_arms_take_the_type_word() {
    assert_eq!(
        error_context_line("compilation error", Some("a.xsl"), 6, "bogus"),
        "compilation error: file a.xsl line 6 element bogus"
    );
    assert_eq!(
        error_context_line("compilation error", Some("a.xsl"), 0, "bogus"),
        "compilation error: file a.xsl element bogus"
    );
    assert_eq!(
        error_context_line("compilation error", Some("a.xsl"), 6, ""),
        "compilation error: file a.xsl line 6"
    );
    assert_eq!(
        error_context_line("compilation error", None, 6, "bogus"),
        "compilation error: element bogus"
    );
    assert_eq!(
        error_context_line("compilation error", None, 0, ""),
        "compilation error"
    );
    // The PI road's `type` stays `"error"` (no ctxt, no style) — the same
    // arms, so the two roads share one implementation.
    assert_eq!(
        error_context_line("error", Some("a.xml"), 3, "doc"),
        "error: file a.xml line 3 element doc"
    );
}

/// xslt.c:6245-6251, `xsltParseStylesheetTop: unknown %s element`
/// with the LOCAL name, and the `compilation error:` context line in front.
#[test]
fn an_unknown_top_level_element_records_its_diagnostic() {
    let (r, diags) = compile_with_diags(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:bogus/>
</xsl:stylesheet>
"#,
    );
    assert!(r.is_err(), "the unknown top level is fatal");
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 3 element bogus".to_string(),
            "xsltParseStylesheetTop: unknown bogus element".to_string(),
        ]
    );
}

/// The C writes each line AS IT HAPPENS in ONE walk (xslt.c:6175-6254), so a bad `xsl:key` at
/// position 0 prints BEFORE a warning recorded by the CATEGORIZE walk at position 1 — even though
/// ours appends per PASS (every categorize line first, then `parse_keys`' lines). Probed: `… line 3
/// element key` / `xsl:key : error missing name` / `xsl:attribute-set : name is missing`.
#[test]
fn a_key_before_an_attribute_set_prints_the_key_line_first() {
    let (r, diags) = compile_with_diags(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:key/>
  <xsl:attribute-set/>
</xsl:stylesheet>
"#,
    );
    assert!(r.is_err(), "the bad key is fatal");
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 3 element key".to_string(),
            "xsl:key : error missing name".to_string(),
            "xsl:attribute-set : name is missing".to_string(),
        ]
    );
}

/// The same pair of lines in the OTHER document order: the categorize walk's warning is at position
/// 0 and the key at position 1, so the warning prints first — the position tag, not the pass order,
/// decides.
#[test]
fn an_attribute_set_before_a_key_prints_its_own_line_first() {
    let (r, diags) = compile_with_diags(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:attribute-set/>
  <xsl:key/>
</xsl:stylesheet>
"#,
    );
    assert!(r.is_err(), "the bad key is fatal");
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "xsl:attribute-set : name is missing".to_string(),
            "compilation error: file style.xsl line 4 element key".to_string(),
            "xsl:key : error missing name".to_string(),
        ]
    );
}

/// [`stamp_nested`]: an included document's line belongs at the INCLUDE element's position, not
/// appended behind the principal's. Probed / `a4.xsl` — the judge answers the include's pair FIRST
/// when the include comes first, and the principal's attribute-set warning first when it comes
/// first.
#[test]
fn an_included_line_lands_at_the_includes_position() {
    const INC: &str = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:key/>
</xsl:stylesheet>
"#;
    let dir = scratch("m216cz3bc-include-pos");
    write_xsl(&dir, "inc.xsl", INC);
    // a4 shape: the include at position 0, the warning at position 1.
    write_xsl(
        &dir,
        "style.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:include href="inc.xsl"/>
  <xsl:attribute-set/>
</xsl:stylesheet>
"#,
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert!(r.is_err(), "the bad key is fatal");
    let lines = compile_diag_lines(&diags);
    assert_eq!(lines.len(), 3, "got: {lines:?}");
    // The FILE half is the INCLUDED document's own URL (a `file:` URI built
    // against the scratch dir), so only its tail is asserted — the ORDER is
    // what this test locks.
    assert!(
        lines[0].ends_with("line 3 element key") && lines[0].contains("inc.xsl"),
        "got: {}",
        lines[0]
    );
    assert_eq!(lines[1], "xsl:key : error missing name");
    assert_eq!(lines[2], "xsl:attribute-set : name is missing");
    // a3 shape: the warning at position 0, the include at position 1.
    write_xsl(
        &dir,
        "style.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:attribute-set/>
  <xsl:include href="inc.xsl"/>
</xsl:stylesheet>
"#,
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert!(r.is_err(), "the bad key is fatal");
    let lines = compile_diag_lines(&diags);
    assert_eq!(lines.len(), 3, "got: {lines:?}");
    assert_eq!(lines[0], "xsl:attribute-set : name is missing");
    assert!(
        lines[1].ends_with("line 3 element key") && lines[1].contains("inc.xsl"),
        "got: {}",
        lines[1]
    );
    assert_eq!(lines[2], "xsl:key : error missing name");
}

// ------------------------------------------------------------------
// The two `xsl:version` WARNING diagnostics
// (xslt.c:6135-6151, `xsltParseStylesheetTop`).
// ------------------------------------------------------------------

/// xslt.c:6136-6139 — a stylesheet root with NO untyped `@version` records the MISSING pair and the
/// load still SUCCEEDS (`warnings++`, never `errors++`). Probed: the judge answers rc 0 +
/// `<out>ok</out>` with the pair on stderr.
#[test]
fn a_root_without_version_records_the_missing_warning_and_still_loads() {
    let (r, diags) = compile_with_diags(
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  <xsl:template match=\"/\">\n    <out>ok</out>\n  </xsl:template>\n</xsl:stylesheet>\n",
    );
    let style = r.expect("a missing @version is a WARNING, not an error");
    assert!(!style.forwards_compatible, "no version declares nothing");
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 2 element stylesheet".to_string(),
            "xsl:version is missing: document may not be a stylesheet".to_string(),
        ]
    );
}

/// xslt.c:6140-6149 — a version other than 1.0/1.1 records the pair AND sets `forwards_compatible`
/// (which relaxes the unknown-top-level rejection, xslt.c:6246). Probed: rc 0 + the pair.
#[test]
fn an_unsupported_version_records_the_warning_and_relaxes_the_sheet() {
    let (r, diags) = compile_with_diags(
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"2.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  <xsl:template match=\"/\">\n    <out>ok</out>\n  </xsl:template>\n</xsl:stylesheet>\n",
    );
    let style = r.expect("an unsupported version is a WARNING, not an error");
    assert!(style.forwards_compatible);
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 2 element stylesheet".to_string(),
            "xsl:version: only 1.1 features are supported".to_string(),
        ]
    );
}

/// The ordering rule applied to the new arm: the C reads the version at :6135 BEFORE the top-level
/// loop, so its pair sorts FIRST (the root's position tag is `[]`) even when a later element fails.
/// Probed (rc 5): the judge answers the version pair, then the key's pair.
#[test]
fn the_version_warning_sorts_ahead_of_a_later_fatal_pair() {
    let (r, diags) = compile_with_diags(
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  <xsl:key/>\n  <xsl:template match=\"/\">\n    <out>ok</out>\n  </xsl:template>\n</xsl:stylesheet>\n",
    );
    assert!(r.is_err(), "the bad key is fatal");
    let lines = compile_diag_lines(&diags);
    assert_eq!(lines.len(), 4, "got: {lines:?}");
    assert_eq!(
        lines[0],
        "compilation error: file style.xsl line 2 element stylesheet"
    );
    assert_eq!(
        lines[1],
        "xsl:version is missing: document may not be a stylesheet"
    );
    assert_eq!(
        lines[2],
        "compilation error: file style.xsl line 3 element key"
    );
    assert_eq!(lines[3], "xsl:key : error missing name");
}

/// An IMPORT's own parse-time warnings increment the IMPORTED
/// style's `warnings`, NOT the principal's (imports.c:171 parses the imported
/// doc as a fresh style, xslt.c:772 zeroes its `warnings`). So the imported
/// doc's parse range is marked [`CompileDiag::imported`] and the capi count
/// (stylesheet.rs) skips it, while the principal's OWN lines stay unmarked.
/// Both sides here carry no `@version`, so each records the version-missing
/// warning (xslt.c:6139): the principal's must stay principal-scoped, the
/// import's must be scoped away.
#[test]
fn an_imports_own_warnings_are_scoped_to_the_imported_style() {
    let dir = scratch("m43d3c2d-scope");
    // The import carries NO @version -> its root's warning rides the IMPORTED
    // style's counter.
    write_xsl(
        &dir,
        "imp.xsl",
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  <xsl:template match=\"b\"><i/></xsl:template>\n</xsl:stylesheet>\n",
    );
    // The principal ALSO carries no @version -> it records its OWN warning,
    // which the capi MUST still count.
    write_xsl(
        &dir,
        "style.xsl",
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  <xsl:import href=\"imp.xsl\"/>\n  <xsl:template match=\"/\"><o/></xsl:template>\n</xsl:stylesheet>\n",
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    r.expect("the version warnings never fail the load");
    let warns: Vec<&CompileDiag> = diags
        .iter()
        .filter(|d| d.severity == DiagSeverity::Warning)
        .collect();
    assert_eq!(
        warns.len(),
        2,
        "expected the principal's + the import's version warning, got {diags:?}"
    );
    let mut principal = 0;
    let mut imported = 0;
    for w in &warns {
        let file = w.file.as_deref().unwrap_or("");
        if file.ends_with("imp.xsl") {
            assert!(
                w.imported,
                "the import's warning must be imported-scoped: {w:?}"
            );
            imported += 1;
        } else {
            assert!(
                !w.imported,
                "the principal's warning must NOT be imported: {w:?}"
            );
            principal += 1;
        }
    }
    assert_eq!(
        (principal, imported),
        (1, 1),
        "the principal keeps its own warning, the import's is scoped away"
    );
}

/// xslt.c:6182-6189 — `misplaced text node: '%s'` with the node's RAW
/// content, and libxml2's `"text"` name for a text node.
#[test]
fn a_misplaced_top_level_text_node_records_its_diagnostic() {
    let (r, diags) = compile_with_diags(
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  stray\n</xsl:stylesheet>\n",
    );
    assert!(r.is_err());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            // The text node lands when the NEXT token is read (SAX2.c:2583-2590), so its line is 4
            // — the line `</xsl:stylesheet>` opens on — not the line the text itself sits on. The
            // judge answers the same (`line 4 element text`).
            "compilation error: file style.xsl line 4 element text".to_string(),
            "misplaced text node: '\n  stray\n'".to_string(),
        ]
    );
}

/// The ticket's own example: a bad `xsl:key` MIXED with a misplaced text node. xslt.c:6187-6188
/// ends the arm with `cur = cur->next; continue`, so the walk goes on and BOTH pairs print, in
/// document order : `line 3 element key` / `xsl:key : error missing name` / `line 5 element text` /
/// `misplaced text node`. Before this the categorize walk's `Err` ended the compile and only the
/// text pair was recorded.
#[test]
fn a_misplaced_text_does_not_stop_the_walk_so_the_key_line_comes_first() {
    let (r, diags) = compile_with_diags(
        "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  <xsl:key/>\n  stray\n</xsl:stylesheet>\n",
    );
    assert!(r.is_err());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 3 element key".to_string(),
            "xsl:key : error missing name".to_string(),
            "compilation error: file style.xsl line 5 element text".to_string(),
            "misplaced text node: '\n  stray\n'".to_string(),
        ]
    );
}

/// xslt.c:6191-6197 — the ONE arm that goes through `xsltGenericError` directly, so NO context line
/// is printed.
#[test]
fn a_null_namespace_top_level_element_prints_no_context_line() {
    let (r, diags) = compile_with_diags(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <bogus/>
</xsl:stylesheet>
"#,
    );
    assert!(r.is_err());
    assert_eq!(diags.len(), 1);
    assert!(!diags[0].context, "this arm has no context line");
    assert_eq!(diags[0].name, "bogus");
    assert_eq!(
        compile_diag_lines(&diags),
        vec!["Found a top-level element bogus with null namespace URI".to_string()]
    );
}

/// xslt.c:6215-6218 — an `xsl:import` after a non-import is ignored with a
/// diagnostic; the element is NOT processed.
#[test]
fn a_misplaced_import_records_its_diagnostic_and_is_ignored() {
    let (r, diags) = compile_with_diags(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><out/></xsl:template>
  <xsl:import href="other.xsl"/>
</xsl:stylesheet>
"#,
    );
    assert!(r.is_err());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 4 element import".to_string(),
            "xsltParseStylesheetTop: ignoring misplaced import element".to_string(),
        ]
    );
}

/// The C's loop KEEPS GOING after each rule (xslt.c:6188/6196/6218), so a
/// document with several offending children records all of them — in
/// document order — and still fails the load.
#[test]
fn every_offending_top_level_child_records_its_diagnostic() {
    let (r, diags) = compile_with_diags(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  stray one
  <bogus/>
  stray two
</xsl:stylesheet>
"#,
    );
    assert!(r.is_err());
    let lines = compile_diag_lines(&diags);
    // Probed: the judge answers EXACTLY these five lines (lines 4 and 6 — each text node lands on
    // the line its following token opens on), in this order, and only the fall-through's own pair
    // follows them.
    assert_eq!(lines.len(), 5, "got: {lines:?}");
    assert_eq!(
        lines[0],
        "compilation error: file style.xsl line 4 element text"
    );
    assert_eq!(lines[1], "misplaced text node: '\n  stray one\n  '");
    assert_eq!(
        lines[2],
        "Found a top-level element bogus with null namespace URI"
    );
    assert_eq!(
        lines[3],
        "compilation error: file style.xsl line 6 element text"
    );
    assert_eq!(lines[4], "misplaced text node: '\n  stray two\n'");
}

/// A stylesheet that compiles records NOTHING — the diagnostics belong to the
/// failing road only (every arm that records one fails the load).
#[test]
fn a_clean_stylesheet_records_no_diagnostics() {
    let (r, diags) = compile_with_diags(IDENT_XSL);
    assert!(r.is_ok());
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// The ticket's own example: a bad `xsl:output` at position
/// 0 plus a bad `xsl:key` at position 3 plus a stray text node. Before this,
/// `parse_output_settings`' `?` ended the compile and ONLY the output pair was
/// recorded. Probed `tests/cases/mix` against the judge: it answers
/// all FOUR pairs, in document order (xslt.c:6175-6254 continues after every
/// arm and `style->errors` is read at :6715).
#[test]
fn a_bad_output_does_not_stop_the_walk_so_the_key_and_text_lines_come_too() {
    let (r, diags) = compile_with_diags(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output standalone="maybe"/>
  <xsl:key name="k" match="r"/>
  stray
  <xsl:key name="j" use="."/>
</xsl:stylesheet>
"#,
    );
    assert!(r.is_err());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 3 element output".to_string(),
            "invalid value for standalone: maybe".to_string(),
            "compilation error: file style.xsl line 4 element key".to_string(),
            "xsl:key : error missing use".to_string(),
            // The text node lands when the NEXT token is read (SAX2.c:2583-2590).
            "compilation error: file style.xsl line 6 element text".to_string(),
            "misplaced text node: '\n  stray\n  '".to_string(),
            "compilation error: file style.xsl line 6 element key".to_string(),
            "xsl:key : error missing match".to_string(),
        ]
    );
}

/// The deferred unknown-element arm has NO `goto error`
/// (xslt.c:6245-6251 falls through to `cur = cur->next`), so TWO unknown
/// elements print TWO pairs even with a rejected `xsl:key` between them.
/// Probed `tests/cases/unknown2`.
#[test]
fn two_unknown_top_level_elements_each_record_their_own_line() {
    let (r, diags) = compile_with_diags(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:bogus/>
  <xsl:key/>
  <xsl:alsobogus/>
</xsl:stylesheet>
"#,
    );
    assert!(r.is_err());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 3 element bogus".to_string(),
            "xsltParseStylesheetTop: unknown bogus element".to_string(),
            "compilation error: file style.xsl line 4 element key".to_string(),
            "xsl:key : error missing name".to_string(),
            "compilation error: file style.xsl line 5 element alsobogus".to_string(),
            "xsltParseStylesheetTop: unknown alsobogus element".to_string(),
        ]
    );
}

/// `parse_keys` collects per ELEMENT: xslt.c:5166/5174/5182's
/// `goto error` ends only THAT `xsl:key`, and the walk goes on (:6253), so two
/// bad keys record two pairs.
#[test]
fn two_bad_keys_each_record_their_own_line() {
    let (r, diags) = compile_with_diags(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:key name="a" match="r"/>
  <xsl:key name="b" match="r"/>
</xsl:stylesheet>
"#,
    );
    assert!(r.is_err());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 3 element key".to_string(),
            "xsl:key : error missing use".to_string(),
            "compilation error: file style.xsl line 4 element key".to_string(),
            "xsl:key : error missing use".to_string(),
        ]
    );
}

/// `parse_decimal_formats` collects per ELEMENT: two
/// `xsl:decimal-format`s carrying a child BOTH answer the content-error pair
/// (xslt.c:1527-1529 → :6253).
#[test]
fn two_decimal_formats_with_children_each_record_their_own_line() {
    let (r, diags) = compile_with_diags(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:decimal-format name="a"><xsl:text/></xsl:decimal-format>
  <xsl:decimal-format name="b"><xsl:text/></xsl:decimal-format>
</xsl:stylesheet>
"#,
    );
    assert!(r.is_err());
    let lines = compile_diag_lines(&diags);
    assert_eq!(lines.len(), 4, "got: {lines:?}");
    assert_eq!(
        lines[0],
        "compilation error: file style.xsl line 3 element text"
    );
    assert_eq!(
        lines[1],
        "The XSLT-element 'text' is not allowed at this position."
    );
    assert_eq!(
        lines[2],
        "compilation error: file style.xsl line 4 element text"
    );
    assert_eq!(
        lines[3],
        "The XSLT-element 'text' is not allowed at this position."
    );
}

#[test]
fn extension_prefixes_unresolvable_token_is_a_warning_not_fatal() {
    // xslt.c:1653-1657: style->warnings++ — the token is skipped and the
    // stylesheet still loads (probe G; wire-2a made this fatal — wrong).
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                extension-element-prefixes="nope">
  <xsl:template match="/"><out/></xsl:template>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    assert!(s.extension_prefixes.is_empty());
}

/// The WARNING arm of xslt.c:1653-1657: an unresolvable
/// `extension-element-prefixes` token prints the pair and bumps
/// `style->warnings`; the load CONTINUES. The mirror counts `Warning` arms
/// into `style->warnings`, so the arm must land in the sink.
#[test]
fn undefined_extension_prefix_records_a_warning() {
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                extension-element-prefixes="nope">
  <xsl:template match="/"><out/></xsl:template>
</xsl:stylesheet>
"#;
    let (r, diags) = compile_with_diags(xsl);
    assert!(r.is_ok(), "the undefined token is a warning, not fatal");
    let warnings: Vec<&str> = diags
        .iter()
        .filter(|d| d.severity == DiagSeverity::Warning)
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(
        warnings,
        vec!["xsl:extension-element-prefix : undefined namespace nope"]
    );
}

/// The WARNING arm of xslt.c:1789-1793 (exclude side).
#[test]
fn undefined_exclude_prefix_records_a_warning() {
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                exclude-result-prefixes="nope">
  <xsl:template match="/"><out/></xsl:template>
</xsl:stylesheet>
"#;
    let (r, diags) = compile_with_diags(xsl);
    assert!(r.is_ok(), "the undefined token is a warning, not fatal");
    let warnings: Vec<&str> = diags
        .iter()
        .filter(|d| d.severity == DiagSeverity::Warning)
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(
        warnings,
        vec!["xsl:exclude-result-prefixes : undefined namespace nope"]
    );
}

/// xslt.c:6518-6524: a literal-result root whose `xsl:version`
/// is neither 1.0 nor 1.1 records the warning and sets forwards_compatible;
/// the load CONTINUES (the mirror counts it).
#[test]
fn literal_result_unsupported_version_records_a_warning() {
    let xsl = r#"<?xml version="1.0"?>
<foo xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xsl:version="2.0">hello</foo>
"#;
    let (r, diags) = compile_with_diags(xsl);
    let s = r.expect("an unsupported version is a warning, not fatal");
    assert!(s.forwards_compatible);
    let warnings: Vec<&str> = diags
        .iter()
        .filter(|d| d.severity == DiagSeverity::Warning)
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(
        warnings,
        vec!["xsl:version: only 1.1 features are supported"]
    );
}

/// The RECORDING ORDER on a literal-result root that carries
/// all three arms: the C reads exclude (:6490) then ext (:6491) then version
/// (:6512), all at the root (path `[]`), so the stable sort keeps that order.
#[test]
fn prefix_warnings_precede_the_literal_result_version_warning() {
    let xsl = r#"<?xml version="1.0"?>
<foo xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xsl:version="2.0"
     xsl:exclude-result-prefixes="noe" xsl:extension-element-prefixes="noe2">hello</foo>
"#;
    let (r, diags) = compile_with_diags(xsl);
    assert!(r.is_ok());
    let warnings: Vec<&str> = diags
        .iter()
        .filter(|d| d.severity == DiagSeverity::Warning)
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(
        warnings,
        vec![
            "xsl:exclude-result-prefixes : undefined namespace noe",
            "xsl:extension-element-prefix : undefined namespace noe2",
            // The walk over the literal elements reads the root's prefixes once more.
            "xsl:exclude-result-prefixes : undefined namespace noe",
            "xsl:version: only 1.1 features are supported",
        ]
    );
}

#[test]
fn exclude_ns_unresolvable_token_is_a_warning_not_fatal() {
    // Probe A6/A8: an undefined prefix (or "#default" with no default ns)
    // is warning-only (xslt.c:1789-1793) — the stylesheet still loads.
    let xsl = r##"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                exclude-result-prefixes="nope #default">
  <xsl:template match="/"><out/></xsl:template>
</xsl:stylesheet>
"##;
    let s = compile(xsl).unwrap();
    assert!(s.exclude_ns.is_empty());
}

#[test]
fn import_child_compile_error_propagates() {
    // A child that is not a stylesheet fails the whole load
    // (xsltParseStylesheetImportedDoc → NULL → imports.c:179-181).
    let dir = scratch("child-err");
    write_xsl(
        &dir,
        "inc.xsl",
        "<?xml version=\"1.0\"?><html><body/></html>",
    );
    write_xsl(&dir, "style.xsl", &sheet_with_imports(&["inc.xsl"], "vA"));
    assert!(compile_scratch(&dir).is_err());
}

#[test]
fn nesting_depth_pair_records_at_the_element() {
    // imports.c:71-72 — the depth arm carries the URI and goes through the SAME `cur`, so it
    // records too (probed: `compilation error: file …/chain2.xsl line 3 element import`).
    let dir = scratch("depth-record");
    for i in 1..=39 {
        let next = format!("s{}.xsl", i + 1);
        write_xsl(
            &dir,
            &format!("s{i}.xsl"),
            &sheet_with_imports(&[next.as_str()], &format!("v{i}")),
        );
    }
    write_xsl(&dir, "style.xsl", &sheet_with_imports(&["s1.xsl"], "v0"));
    let (_, diags) = compile_scratch_with_diags(&dir);
    assert_eq!(diags.len(), 1, "{:?}", compile_diag_lines(&diags));
    // The check runs BEFORE the file is read, so the 40th href (s40) need not exist — and the URI
    // it carries is THAT one (probed: `… exceeded: …/chain1.xsl`).
    let s40_url = crate::parse::parser::canonic_path(&dir.join("s40.xsl").to_string_lossy());
    assert_eq!(
        diags[0].message,
        format!("maximum nesting depth exceeded: {s40_url}")
    );
    assert_eq!(diags[0].line, 3);
    assert_eq!(diags[0].name, "import");
}

#[test]
fn include_unbuildable_element_base_reports_the_resolved_uri() {
    // Probe L2: the error names the RESOLVED URI, xml:base included.
    // The witness is the SINK (the Err carries no text).
    let dir = scratch("include-bad-base");
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_raw_top(
            "",
            "  <xsl:include xml:base=\"nodir/\" href=\"inc.xsl\"/>\n",
        ),
    );
    let lines = compile_err_lines(&dir);
    assert!(
        lines
            .iter()
            .any(|l| l.contains("unable to load") && l.contains("nodir")),
        "got: {lines:?}"
    );
}

#[test]
fn import_unbuildable_element_base_reports_the_resolved_uri() {
    // Probe I2: a base naming a directory with no such file FAILS, and the
    // error names the RESOLVED URI, xml:base included. Before the fix we
    // loaded imp.xsl and succeeded. The witness is the SINK.
    let dir = scratch("import-bad-base");
    write_xsl(&dir, "imp.xsl", &sheet_with_var("vTop"));
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_raw_top("", "  <xsl:import xml:base=\"nodir/\" href=\"imp.xsl\"/>\n"),
    );
    let lines = compile_err_lines(&dir);
    assert!(
        lines
            .iter()
            .any(|l| l.contains("unable to load") && l.contains("nodir")),
        "got: {lines:?}"
    );
}

#[test]
fn nested_include_compile_error_fails_the_load() {
    // A template with neither match nor name inside a NESTED include is
    // fatal — errors propagate up through the include chain (imports.c:
    // xsltParseStylesheetProcess returns NULL → ret -1).
    let dir = scratch("nested-include-bad");
    write_xsl(
        &dir,
        "inc2.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template/>
</xsl:stylesheet>
"#,
    );
    write_xsl(&dir, "inc.xsl", &sheet_with_includes(&["inc2.xsl"]));
    write_xsl(&dir, "style.xsl", &sheet_with_includes(&["inc.xsl"]));
    assert!(compile_err(&dir).contains("name"));
}

#[test]
fn missing_root_version_is_only_a_warning() {
    // xslt.c:6136: a missing @version warns ("may not be a stylesheet")
    // but does NOT set forwards_compatible and does not reject.
    let xsl = IDENT_XSL.replace("version=\"1.0\" xmlns:xsl", "xmlns:xsl");
    let s = compile(&xsl).unwrap();
    assert!(!s.forwards_compatible);
    assert_eq!(s.version, "1.0");
}

#[test]
fn an_unbound_template_mode_follows_an_earlier_message() {
    // The judge prints the
    // engine-start pair at line 4 FIRST and the template's bare line at line 6
    // SECOND, because libxslt's ONE top-level walk (xslt.c:6172-6254) parses
    // each element COMPLETELY before moving to the next.
    let text = compile(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><out><xsl:apply-templates select="a" mode="zz:m"/></out></xsl:template>
  <xsl:template match="a" mode="zz:m"><x/></xsl:template>
</xsl:stylesheet>"#,
    )
    .unwrap_err()
    .verbatim()
    .to_string();
    let pair = text
        .find("No namespace bound to prefix 'zz'.")
        .expect("the engine-start pair");
    let bare = text
        .find("zz:m : no namespace bound to prefix zz")
        .expect("the template's bare line");
    assert!(pair < bare, "the engine payload must come FIRST:\n{text}");
}

#[test]
fn an_unbound_template_mode_is_reported_once() {
    let doc = parse_at(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="a" mode="zz:m"><x/></xsl:template>
</xsl:stylesheet>"#
            .as_bytes(),
        Some("style.xsl"),
        crate::parse::XSLT_PARSE_OPTIONS,
    )
    .expect("parses");
    let mut diags = Vec::new();
    let result = Stylesheet::compile_at_with_diags(doc, Some("style.xsl"), &mut diags, None, None);
    assert_eq!(result.unwrap_err().verbatim(), "");
    assert_eq!(
        compile_diag_lines(&diags),
        ["zz:m : no namespace bound to prefix zz"]
    );
}

#[test]
fn a_global_param_with_select_and_children_records_one_warning() {
    // preproc.c:1929-1931 — `style->warnings++`, NO errors++: the load
    // SUCCEEDS and ONE line prints whatever the child count is (probe p7
    // rc 0 `<out>1</out>`, p23 two children → one line).
    let (r, diags) = compile_with_diags(&with_globals(
        r#"<xsl:param name="p" select="1"><a/><b/></xsl:param>"#,
    ));
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(
        diag_msgs(&diags),
        vec![
            "XSLT-param: The content should be empty since the attribute \
                 'select' is present."
                .to_string()
        ]
    );
}

/// `xsl:output/@method` (xslt.c:1236) resolves through `xsltGetQNameURI`, so its unbound-prefix arm
/// writes the BARE `xsltGenericError` line and NOTHING else (probed: `z:xml : no namespace bound to
/// prefix z`, rc 5). The rejection text is the SAME string.
#[test]
fn an_unbound_output_method_prefix_records_the_bare_line() {
    let xsl = sheet_with_raw_top("", "  <xsl:output method=\"z:xml\"/>\n");
    let (r, diags) = compile_with_diags(&xsl);
    assert!(r.is_err());
    assert_eq!(
        compile_diag_lines(&diags),
        vec!["z:xml : no namespace bound to prefix z".to_string()]
    );
}

#[test]
fn method_warning_messages_carry_the_raw_value() {
    // All four warning paths print the RAW attribute value — every one
    // returns from xsltGetQNameURI BEFORE the name is cut
    // (xsltutils.c:846 empty, :858 leading ':', :866 unprefixed,
    // :874-876 "xml:" with nothing after it; probed p1/p3/p4/p5 — an EMPTY
    // value prints the message with its trailing space).
    for (value, expected) in [
        ("", "invalid value for method: "),
        (":x", "invalid value for method: :x"),
        ("xml:", "invalid value for method: xml:"),
        ("bogus", "invalid value for method: bogus"),
    ] {
        let xsl = sheet_with_raw_top("", &format!("  <xsl:output method=\"{value}\"/>\n"));
        let (r, diags) = compile_with_diags(&xsl);
        assert!(r.is_ok(), "method=\"{value}\" must warn, not fail");
        assert_eq!(diags.len(), 1, "method=\"{value}\"");
        assert_eq!(diags[0].message, expected, "method=\"{value}\"");
    }
}

#[test]
fn invalid_yes_no_values_record_their_pairs_and_continue() {
    // xslt.c:1276-1308 — each bad value prints its pair AND bumps
    // errors++, and the walk CONTINUES: two bad values in ONE
    // element (line 3) print TWO pairs, and a bad value in the NEXT
    // element (line 4) prints its pair too.
    let xsl = sheet_with_raw_top(
        "",
        "  <xsl:output standalone=\"maybe\" indent=\"maybe\"/>\n  <xsl:output omit-xml-declaration=\"bogus\"/>\n",
    );
    let (r, diags) = compile_with_diags(&xsl);
    assert!(r.is_err(), "errors++ must fail the load");
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 3 element output".to_string(),
            "invalid value for standalone: maybe".to_string(),
            "compilation error: file style.xsl line 3 element output".to_string(),
            "invalid value for indent: maybe".to_string(),
            "compilation error: file style.xsl line 4 element output".to_string(),
            "invalid value for omit-xml-declaration: bogus".to_string(),
        ]
    );
}

#[test]
fn an_included_output_warning_records_once_with_the_child_url() {
    // The include child's compile_inner records the pair with the CHILD's
    // URL (imports.c:265 installs the include's doc, so node->doc->URL is
    // the included file — like xsltPrintErrorContext), and the merge
    // recompute takes a THROWAWAY sink, so the line records exactly ONCE
    // (the rule; probe p1: `file <inc.xsl> line 8`).
    let dir = scratch("outwarn-inc");
    write_xsl(
        &dir,
        "inc.xsl",
        &IDENT_XSL.replace(
            "</xsl:stylesheet>",
            "  <xsl:output method=\"xhtml\"/>\n</xsl:stylesheet>",
        ),
    );
    write_xsl(
            &dir,
            "style.xsl",
            &IDENT_XSL.replace(
                "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">",
                "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n  <xsl:include href=\"inc.xsl\"/>\n",
            ),
        );
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert!(r.is_ok());
    assert_eq!(diags.len(), 1, "{diags:?}");
    let file = diags[0].file.clone().unwrap_or_default();
    assert!(
        file.ends_with("inc.xsl"),
        "the child's URL, not the principal's: {file}"
    );
    assert_eq!(diags[0].line, 8);
    assert_eq!(diags[0].name, "output");
    assert_eq!(diags[0].message, "invalid value for method: xhtml");
}

#[test]
fn strip_space_unbound_prefix_records_the_bare_warning() {
    // Probed — the judge answers rc 0, the transformation runs, and stderr carries the BARE line
    // `zz:s : no namespace bound to prefix zz` (xsltutils.c:884-888 via xslt.c:1585). The token
    // keys NOTHING (xmlHashAddEntry2 refuses a NULL name), so the rules stay empty — only the
    // WARNING is new.
    let (r, diags) = compile_with_diags(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:strip-space elements="zz:s"/>
  <xsl:template match="/"/>
</xsl:stylesheet>
"#,
    );
    assert!(r.is_ok(), "the warning must NOT fail the load");
    assert_eq!(
        compile_diag_lines(&diags),
        vec!["zz:s : no namespace bound to prefix zz".to_string()]
    );
    let s = r.unwrap();
    assert!(s.space_rules.entries.is_empty());
    assert_eq!(s.space_rules.strip_all, 0);
}

#[test]
fn strip_space_warning_lands_at_its_element_position() {
    // The bare line carries the ELEMENT's walk position: probed — the judge answers the warning
    // (line 3) BEFORE the key's pair (line 4), in document order.
    let (r, diags) = compile_with_diags(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:strip-space elements="zz:s"/>
  <xsl:key name="k"/>
  <xsl:template match="/"/>
</xsl:stylesheet>
"#,
    );
    assert!(r.is_err(), "the key without @match is fatal");
    let lines = compile_diag_lines(&diags);
    assert_eq!(lines[0], "zz:s : no namespace bound to prefix zz");
    assert!(lines[1].contains("element key"), "got: {lines:?}");
}

#[test]
fn include_strip_space_warning_records_once() {
    // The fold's recompute passes NO sink — the included declaration's warning was already recorded
    // by the CHILD's own `compile_inner` (stamped at the include's position), so the line prints
    // exactly once.
    let dir = scratch("inc-strip-warning");
    write_xsl(
        &dir,
        "inc.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:strip-space elements="zz:s"/>
  <xsl:template match="/"/>
</xsl:stylesheet>
"#,
    );
    write_xsl(&dir, "style.xsl", &sheet_with_includes(&["inc.xsl"]));
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert!(r.is_ok());
    assert_eq!(
        compile_diag_lines(&diags),
        vec!["zz:s : no namespace bound to prefix zz".to_string()]
    );
}

#[test]
fn missing_elements_pair_interleaves_in_document_order() {
    // The pair is stamped at the element's position like every other top-level line: our probes's
    // shape — the warning (line 3) precedes the unbound-token line (line 4) and the key's fatal
    // pair (5).
    let (r, diags) = compile_with_diags(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:strip-space/>
  <xsl:strip-space elements="zz:s"/>
  <xsl:key name="k"/>
  <xsl:template match="/"/>
</xsl:stylesheet>
"#,
    );
    assert!(r.is_err(), "the key without @match is fatal");
    let lines = compile_diag_lines(&diags);
    assert_eq!(
        &lines[..2],
        &[
            "compilation error: file style.xsl line 3 element strip-space".to_string(),
            "xsltParseStylesheetStripSpace: missing elements attribute".to_string(),
        ],
        "got: {lines:?}"
    );
    assert_eq!(lines[2], "zz:s : no namespace bound to prefix zz");
    assert!(lines[3].contains("element key"), "got: {lines:?}");
}

#[test]
fn xslt_element_child_uses_the_xslt_wording() {
    // IS_XSLT_ELEM (xslt.c:126) picks `The XSLT-element` : the judge names `sort`.
    let (r, diags) = compile_with_diags(&strip_sheet(
        r#"  <xsl:strip-space elements="a"><xsl:sort/></xsl:strip-space>"#,
    ));
    assert!(r.is_err());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 4 element sort".to_string(),
            "The XSLT-element 'sort' is not allowed at this position.".to_string(),
        ]
    );
}

#[test]
fn blank_children_of_a_space_declaration_are_not_an_error() {
    // The check reads the PREPROCESSED children, so a comment or blank text
    // (already unlinked) leaves nothing to report.
    for body in [
        r#"  <xsl:strip-space elements="a"><!--c--></xsl:strip-space>"#,
        r#"  <xsl:preserve-space elements="a"> </xsl:preserve-space>"#,
        r#"  <xsl:strip-space elements="a"></xsl:strip-space>"#,
    ] {
        let (r, diags) = compile_with_diags(&strip_sheet(body));
        assert!(r.is_ok(), "{body}");
        assert!(diags.is_empty(), "{body}: got {diags:?}");
    }
}

#[test]
fn only_the_first_child_of_a_space_declaration_is_reported() {
    // `xsltParseContentError(style, cur->children)` takes ONE node : a single pair for `x<b/>y`.
    let (r, diags) = compile_with_diags(&strip_sheet(
        r#"  <xsl:strip-space elements="a">x<b/>y</xsl:strip-space>"#,
    ));
    assert!(r.is_err());
    assert_eq!(diags.len(), 1, "got: {diags:?}");
    assert_eq!(
        diags[0].message,
        "The element 'text' is not allowed at this position."
    );
}

#[test]
fn unbound_token_warning_precedes_the_children_pair() {
    // Both arms stamp at their OWN node, so the element's warning (path
    // [idx]) sorts ahead of the child's pair (path [idx, 0]) — document order.
    let (r, diags) = compile_with_diags(&strip_sheet(
        r#"  <xsl:strip-space elements="zz:a">x</xsl:strip-space>"#,
    ));
    assert!(r.is_err());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "zz:a : no namespace bound to prefix zz".to_string(),
            "compilation error: file style.xsl line 4 element text".to_string(),
            "The element 'text' is not allowed at this position.".to_string(),
        ]
    );
}

/// The three missing-attribute arms of `xsltParseStylesheetKey`
/// (xslt.c:5163-5182) record libxslt's own pair: the `xsltPrintErrorContext`
/// line (`compilation error: file <url> line <n> element key`) and then the
/// message. `key_sheet` puts the key on line 8.
#[test]
fn the_key_missing_attribute_arms_record_their_diagnostic() {
    for (missing, attrs) in [
        ("name", r#"match="i" use="@n""#),
        ("match", r#"name="a" use="@n""#),
        ("use", r#"name="a" match="i""#),
    ] {
        let (r, diags) = compile_with_diags(&key_sheet(&format!("  <xsl:key {attrs}/>")));
        assert!(r.is_err(), "missing {missing} must fail the load");
        assert_eq!(diags.len(), 1, "missing {missing}: {diags:?}");
        assert_eq!(
            compile_diag_lines(&diags),
            vec![
                "compilation error: file style.xsl line 8 element key".to_string(),
                format!("xsl:key : error missing {missing}"),
            ]
        );
    }
}

/// The content-error arm (xslt.c:5202-5204 →
/// xsltParseContentError, :120-135): the CHILD node carries the context line
/// (`element text` for a text node) and the wording IS_XSLT_ELEM picks.
#[test]
fn a_key_with_children_records_the_content_error_diagnostic() {
    let (r, diags) = compile_with_diags(&key_sheet(
        r#"  <xsl:key name="a" match="i" use="@n">junk</xsl:key>"#,
    ));
    assert!(r.is_err());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 8 element text".to_string(),
            "The element 'text' is not allowed at this position.".to_string(),
        ]
    );
}

/// An unbound `@name` prefix (xslt.c:5150-5153) raises `style->errors++` with NO
/// `xsltTransformError`; the one line a user sees is `xsltGetQNameURI`'s bare `xsltGenericError` at
/// the key's own position (probed: `zz:k : no namespace bound to prefix zz`).
#[test]
fn an_unbound_key_name_prefix_records_the_bare_line() {
    let (r, diags) =
        compile_with_diags(&key_sheet(r#"  <xsl:key name="zz:k" match="i" use="@n"/>"#));
    assert!(r.is_err());
    assert_eq!(
        compile_diag_lines(&diags),
        vec!["zz:k : no namespace bound to prefix zz".to_string()]
    );
}

/// A well-formed key records nothing (no regression on the
/// success road).
#[test]
fn a_well_formed_key_records_no_diagnostic() {
    let (r, diags) = compile_with_diags(&key_sheet(r#"  <xsl:key name="a" match="i" use="@n"/>"#));
    assert!(r.is_ok(), "{r:?}");
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// The Invalid-QName arm (xslt.c:1430-1436) records libxslt's pair: the context line with the
/// ELEMENT's own file/line/name and the message with the RAW attribute value and the trailing
/// period (probed: `Invalid QName 'a b'.`, rc 0 — a WARNING, the load SUCCEEDS). `sheet_with` puts
/// the body on line 3.
#[test]
fn an_invalid_decimal_format_qname_records_its_warning() {
    let (r, diags) = compile_with_diags(&sheet_with(
        r#"  <xsl:decimal-format name="a b" decimal-separator="*"/>"#,
    ));
    assert!(r.is_ok(), "a warning must not fail the load");
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 3 element decimal-format".to_string(),
            "xsl:decimal-format: Invalid QName 'a b'.".to_string(),
        ]
    );
}

/// The duplicate arm (xslt.c:1445-1452) records the message with libxslt's own typo "Stylestyle"
/// and NO trailing period (probed: the SECOND declaration, line 4, rc 0).
#[test]
fn a_duplicate_decimal_format_name_records_its_warning() {
    let (r, diags) = compile_with_diags(&sheet_with(
        "  <xsl:decimal-format name=\"f\" decimal-separator=\"*\"/>\n  <xsl:decimal-format name=\"f\" decimal-separator=\"!\"/>",
    ));
    assert!(r.is_ok(), "a warning must not fail the load");
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 4 element decimal-format".to_string(),
            "xsltParseStylestyleDecimalFormat: f already exists".to_string(),
        ]
    );
}

/// The content arm (xslt.c:1527-1529 → xsltParseContentError) records the pair BEFORE rejecting:
/// the CHILD carries the context line (probed: `element text`, rc 5) and the wording is the one
/// `content_error_diag` already owns.
#[test]
fn a_decimal_format_with_children_records_the_content_error() {
    let (r, diags) = compile_with_diags(&sheet_with(
        r#"  <xsl:decimal-format name="f">text</xsl:decimal-format>"#,
    ));
    assert!(r.is_err(), "a content error must fail the load");
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 3 element text".to_string(),
            "The element 'text' is not allowed at this position.".to_string(),
        ]
    );
}

/// The unbound-prefix arm (xslt.c:1441-1444) is a bare `warnings++` with NO `xsltTransformError`,
/// so the ONLY line is xsltGetQNameURI's `xsltGenericError` (xsltutils.c:886-888): the whole value,
/// then the prefix again, with NO context line. Probed: exactly that one line, rc 0.
#[test]
fn an_unbound_decimal_format_prefix_records_the_bare_line() {
    let (r, diags) = compile_with_diags(&sheet_with(
        r#"  <xsl:decimal-format name="p:f" decimal-separator="*"/>"#,
    ));
    assert!(r.is_ok());
    assert_eq!(
        compile_diag_lines(&diags),
        vec!["p:f : no namespace bound to prefix p".to_string()]
    );
    // xslt.c:1442 is a `warnings++` arm, so the recorded bare line carries Warning severity — the
    // capi parse counts it into `style->warnings` (stylesheet.rs). Before this task `get_qname_uri`
    // recorded it as Error and the mirror UNDERCOUNTED by 1; the line itself was always right
    // (probed: the bare line, exit 0, on BOTH sides before the fix).
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].severity, DiagSeverity::Warning);
}

/// The cross-file pair sorts AFTER the include's own internal line that precedes it in the C's
/// parse order, not ahead of all of them: the stamp is the loading include's path PLUS the node's
/// OWN index inside the include (`[i, j]` — what `stamp_nested` gives the include's lines). The
/// include here carries a silent template at child 0, the attribute-set warning at child 1 and the
/// colliding `f` at child 2, so a pair stamped at `[i]` alone (the old shape) or at `[i, 0]` would
/// both sort the pair FIRST (probed and the padded variant — the judge answers warning then pair).
#[test]
fn a_cross_file_pair_sorts_after_an_earlier_include_line() {
    let dir = scratch("m216cz3bc3x-after");
    write_xsl(
        &dir,
        "inc.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="@*|node()"><xsl:copy><xsl:apply-templates/></xsl:copy></xsl:template>
  <xsl:attribute-set/>
  <xsl:decimal-format name="f" decimal-separator="*"/>
</xsl:stylesheet>
"#,
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with(
            "  <xsl:decimal-format name=\"f\" decimal-separator=\"-\"/>\n  <xsl:include href=\"inc.xsl\"/>",
        ),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert!(r.is_ok(), "a warning must not fail the load");
    let lines = compile_diag_lines(&diags);
    assert_eq!(lines.len(), 3, "got: {lines:?}");
    assert_eq!(lines[0], "xsl:attribute-set : name is missing");
    assert!(lines[1].contains("inc.xsl"), "got: {}", lines[1]);
    assert!(lines[1].contains("line 5"), "got: {}", lines[1]);
    assert!(
        lines[1].contains("element decimal-format"),
        "got: {}",
        lines[1]
    );
    assert_eq!(
        lines[2],
        "xsltParseStylestyleDecimalFormat: f already exists"
    );
    // The stamp itself: the include sits at the principal's child 1, the
    // colliding node at the include's child 2.
    let pair = diags
        .iter()
        .find(|d| d.message.contains("already exists"))
        .expect("the pair");
    assert_eq!(pair.path, vec![1, 2], "got: {:?}", pair.path);
}

/// The nested include at a NON-ZERO index: `mid.xsl` carries a silent template at child 0, its
/// include at child 1 and its own attribute-set warning at child 2, so the pair `[2, 1, 2]` must
/// sort BEFORE `mid.xsl`'s line (the C reaches the nested root at child 1). The outer-path stamp
/// `[2, 2]` TIES with it and the stable sort then prints the warning first (probed: reverting the
/// accumulation makes this test fail).
#[test]
fn a_nested_include_at_a_nonzero_index_sorts_before_the_includes_own_line() {
    let dir = scratch("m216cz3bc3y-nonzero");
    write_xsl(
        &dir,
        "innerE2.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="//b"/>
  <xsl:template match="//c"/>
  <xsl:decimal-format name="f" decimal-separator="*"/>
</xsl:stylesheet>
"#,
    );
    write_xsl(
        &dir,
        "midE2.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="//a"/>
  <xsl:include href="innerE2.xsl"/>
  <xsl:attribute-set/>
</xsl:stylesheet>
"#,
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with(
            "  <xsl:template match=\"/\"><out/></xsl:template>\n  <xsl:decimal-format name=\"f\" decimal-separator=\"-\"/>\n  <xsl:include href=\"midE2.xsl\"/>\n  <xsl:attribute-set/>",
        ),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert!(r.is_ok(), "a warning must not fail the load");
    let lines = compile_diag_lines(&diags);
    assert_eq!(lines.len(), 4, "got: {lines:?}");
    assert!(lines[0].contains("innerE2.xsl"), "got: {}", lines[0]);
    assert_eq!(
        lines[1],
        "xsltParseStylestyleDecimalFormat: f already exists"
    );
    assert_eq!(lines[2], "xsl:attribute-set : name is missing");
    assert_eq!(lines[3], "xsl:attribute-set : name is missing");
    let pair = diags
        .iter()
        .find(|d| d.message.contains("already exists"))
        .expect("the pair");
    assert_eq!(pair.path, vec![2, 1, 2], "got: {:?}", pair.path);
}

/// namespaces.c:204-207 — the missing-`stylesheet-prefix` arm (RETURN). A WARNING (no
/// `style->errors++`): the load SUCCEEDS (probed: rc 0).
#[test]
fn a_namespace_alias_missing_stylesheet_prefix_records_its_warning() {
    let (r, diags) = compile_with_diags(&sheet_with(
        r#"  <xsl:namespace-alias result-prefix="res"/>"#,
    ));
    assert!(r.is_ok(), "a warning must not fail the load");
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            ALIAS_CTX.to_string(),
            "namespace-alias: stylesheet-prefix attribute missing".to_string(),
        ]
    );
}

/// namespaces.c:210-213 — the missing-`result-prefix` arm (goto error), probed (rc 0).
#[test]
fn a_namespace_alias_missing_result_prefix_records_its_warning() {
    let (r, diags) = compile_with_diags(&sheet_with(
        r#"  <xsl:namespace-alias stylesheet-prefix="nope" xmlns:nope="urn:nope"/>"#,
    ));
    assert!(r.is_ok());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            ALIAS_CTX.to_string(),
            "namespace-alias: result-prefix attribute missing".to_string(),
        ]
    );
}

/// namespaces.c:225-229 — the message carries `stylePrefix` (probed: rc 0).
#[test]
fn an_unbound_namespace_alias_style_prefix_records_its_warning() {
    let (r, diags) = compile_with_diags(&sheet_with(
        r#"  <xsl:namespace-alias stylesheet-prefix="nope" result-prefix="res" xmlns:res="urn:res"/>"#,
    ));
    assert!(r.is_ok());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            ALIAS_CTX.to_string(),
            "namespace-alias: prefix nope not bound to any namespace".to_string(),
        ]
    );
}

/// namespaces.c:248-252 — the message carries `resultPrefix` (probed: rc 0). The style prefix is
/// bound on the ROOT (line 2).
#[test]
fn an_unbound_namespace_alias_result_prefix_records_its_warning() {
    let (r, diags) = compile_with_diags(&sheet_with_raw_top(
        " xmlns:nope=\"urn:nope\"",
        r#"  <xsl:namespace-alias stylesheet-prefix="nope" result-prefix="res"/>"#,
    ));
    assert!(r.is_ok());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            ALIAS_CTX.to_string(),
            "namespace-alias: prefix res not bound to any namespace".to_string(),
        ]
    );
}

/// p6: the INCLUDED document's alias warning prints with the INCLUDE's URL
/// and line (`node->doc->URL`, xsltutils.c:695-696) — recorded at the
/// child's OWN categorize walk, never re-recorded at the merge recompute.
#[test]
fn an_included_namespace_alias_line_carries_the_include_url() {
    let dir = scratch("m216cz3b2a-inc");
    write_xsl(
        &dir,
        "inc.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:namespace-alias stylesheet-prefix="gone" result-prefix="res"/>
</xsl:stylesheet>
"#,
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with(r#"  <xsl:include href="inc.xsl"/>"#),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert!(r.is_ok(), "a warning must not fail the load");
    assert_eq!(diags.len(), 1, "got: {diags:?}");
    let d = &diags[0];
    assert_eq!(d.line, 3);
    assert_eq!(d.name, "namespace-alias");
    assert_eq!(
        d.message,
        "namespace-alias: prefix gone not bound to any namespace"
    );
    assert!(
        d.file.as_deref().unwrap().ends_with("inc.xsl"),
        "the line must carry the INCLUDE's URL, got {:?}",
        d.file
    );
}

/// p7: the same shape through `xsl:import` — the imported document is
/// parsed as its OWN style (xslt.c:6565), so its line carries the IMPORT's
/// URL.
#[test]
fn an_imported_namespace_alias_line_carries_the_import_url() {
    let dir = scratch("m216cz3b2a-imp");
    write_xsl(
        &dir,
        "imp.xsl",
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:namespace-alias stylesheet-prefix="gone" result-prefix="res"/>
</xsl:stylesheet>
"#,
    );
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with(r#"  <xsl:import href="imp.xsl"/>"#),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    assert!(r.is_ok(), "a warning must not fail the load");
    assert_eq!(diags.len(), 1, "got: {diags:?}");
    let d = &diags[0];
    assert_eq!(d.line, 3);
    assert_eq!(d.name, "namespace-alias");
    assert_eq!(
        d.message,
        "namespace-alias: prefix gone not bound to any namespace"
    );
    assert!(
        d.file.as_deref().unwrap().ends_with("imp.xsl"),
        "the line must carry the IMPORT's URL, got {:?}",
        d.file
    );
}

/// p12: the warning is recorded even when a LATER element fails the load —
/// `diags` survives the Err (compile_at_with_diags never clears), and the
/// pairs print in document order: the alias line (line 3) BEFORE the
/// unknown-element line (line 4).
#[test]
fn a_namespace_alias_warning_survives_a_later_fatal_element() {
    let (r, diags) = compile_with_diags(&sheet_with_raw_top(
        "",
        "  <xsl:namespace-alias stylesheet-prefix=\"gone\" result-prefix=\"res\"/>\n  <xsl:bogus/>",
    ));
    assert!(r.is_err(), "the unknown element is fatal");
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            ALIAS_CTX.to_string(),
            "namespace-alias: prefix gone not bound to any namespace".to_string(),
            "compilation error: file style.xsl line 4 element bogus".to_string(),
            "xsltParseStylesheetTop: unknown bogus element".to_string(),
        ]
    );
}

/// An unprefixed bad value warns TWICE: preproc.c:846-850 (through xslt.c:4930) and
/// xslt.c:4955-4960 read the SAME attribute and print the SAME pair. The load SUCCEEDS (probed: two
/// identical pairs, rc 0).
#[test]
fn an_unprefixed_bad_doe_value_records_the_warning_twice() {
    let (r, diags) = compile_with_diags(&tmpl_sheet(
        r#"<xsl:text disable-output-escaping="maybe">hi</xsl:text>"#,
    ));
    assert!(r.is_ok(), "a warning must not fail the load");
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            TEXT_CTX.to_string(),
            DOE_WARNING.to_string(),
            TEXT_CTX.to_string(),
            DOE_WARNING.to_string(),
        ]
    );
}

/// `xsl:disable-output-escaping` (prefixed, bound to the XSLT namespace) matches preproc.c:843's
/// `xsltGetCNsProp` but NOT xslt.c:4945's binding-less `xmlGetNsProp`, so it warns ONCE (probed: rc
/// 0).
#[test]
fn an_xsl_prefixed_doe_attribute_records_the_warning_once() {
    let (r, diags) = compile_with_diags(&tmpl_sheet(
        r#"<xsl:text xsl:disable-output-escaping="maybe">hi</xsl:text>"#,
    ));
    assert!(r.is_ok());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![TEXT_CTX.to_string(), DOE_WARNING.to_string()]
    );
}

/// An ELEMENT child of `xsl:text` is neither XML_TEXT_NODE nor XML_CDATA_SECTION_NODE
/// (xslt.c:4970-4971): the pair is recorded and the load fails (probed: rc 5).
#[test]
fn an_element_child_of_xsl_text_records_the_content_error() {
    let (r, diags) = compile_with_diags(&tmpl_sheet(r#"<xsl:text><b/></xsl:text>"#));
    assert!(r.is_err(), "a content problem must fail the load");
    assert_eq!(
        compile_diag_lines(&diags),
        vec![TEXT_CTX.to_string(), TEXT_CONTENT_ERROR.to_string()]
    );
}

/// A PI child is the same arm (probed: rc 5).
#[test]
fn a_pi_child_of_xsl_text_records_the_content_error() {
    let (r, diags) = compile_with_diags(&tmpl_sheet(r#"<xsl:text><?pi d?></xsl:text>"#));
    assert!(r.is_err());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![TEXT_CTX.to_string(), TEXT_CONTENT_ERROR.to_string()]
    );
}

/// The warning sites run BEFORE the children loop (xslt.c:4930 → :4957 → :4972), so one element
/// with both problems prints THREE lines: warning, warning, content problem (probed: rc 5).
#[test]
fn a_bad_doe_value_with_an_element_child_records_three_lines() {
    let (r, diags) = compile_with_diags(&tmpl_sheet(
        r#"<xsl:text disable-output-escaping="maybe"><b/></xsl:text>"#,
    ));
    assert!(r.is_err());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            TEXT_CTX.to_string(),
            DOE_WARNING.to_string(),
            TEXT_CTX.to_string(),
            DOE_WARNING.to_string(),
            TEXT_CTX.to_string(),
            TEXT_CONTENT_ERROR.to_string(),
        ]
    );
}

/// A GLOBAL VARIABLE body is walked by the same function (variables.c:2090), so it records the same
/// pairs (probed: two warnings, rc 0).
#[test]
fn a_global_variable_body_records_the_warning() {
    let (r, diags) = compile_with_diags(&global_sheet(
        r#"<xsl:text disable-output-escaping="qq">x</xsl:text>"#,
    ));
    assert!(r.is_ok());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            TEXT_CTX.to_string(),
            DOE_WARNING.to_string(),
            TEXT_CTX.to_string(),
            DOE_WARNING.to_string(),
        ]
    );
}

/// attributes.c:380-386: a MISSING `@name` goes through `xsltGenericError` DIRECTLY (no context
/// line, `context: false`) and bumps nothing, so the load SUCCEEDS (probed: rc 0). The element is
/// never walked further, so its children print NOTHING (probed `b6.xsl`: a `<foo/>` child is
/// silent).
#[test]
fn an_attribute_set_without_a_name_records_the_bare_line() {
    let (r, diags) = compile_with_diags(&attrset_sheet(
        r#"<xsl:attribute-set><foo/></xsl:attribute-set>"#,
    ));
    assert!(r.is_ok());
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert!(!diags[0].context, "xsltGenericError writes no context line");
    assert_eq!(diags[0].message, "xsl:attribute-set : name is missing");
    assert_eq!(diags[0].name, "attribute-set");
    assert_eq!(diags[0].line, 3);
}

/// The SAME arm for `name=""` (`*value == 0`).
#[test]
fn an_attribute_set_with_an_empty_name_records_the_bare_line() {
    let (r, diags) = compile_with_diags(&attrset_sheet(r#"<xsl:attribute-set name=""/>"#));
    assert!(r.is_ok());
    assert_eq!(
        diag_msgs(&diags),
        vec!["xsl:attribute-set : name is missing"]
    );
}

#[test]
fn import_http_href_records_the_http_row_and_the_warning() {
    // An `http://` href leaves TWO loader rows (the libxml2 HTTP-callback row FIRST, then the
    // loader's warning — the callback fires WHILE the load runs, xsltproc.c:189-197), then the pair
    // ONCE. Six lines: http row, warning, import context, import message, key context, key message.
    // PROBED road C.
    let dir = scratch("m215b3cb-imp-http");
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_failing_load("xsl:import", " href=\"http://example.invalid/x.xsl\""),
    );
    let (r, diags) = compile_scratch_with_diags(&dir);
    match &r {
        Err(Error::Stylesheet(m)) => assert!(m.is_empty(), "Err must be empty: {m:?}"),
        other => panic!("expected an empty Stylesheet error, got {other:?}"),
    }
    let lines = compile_diag_lines(&diags);
    assert_eq!(lines.len(), 6, "got: {lines:?}");
    assert_eq!(lines[0], "error : No such file or directory");
    assert!(
        lines[1].starts_with("warning: failed to load external entity")
            && lines[1].contains("example.invalid/x.xsl"),
        "got: {}",
        lines[1]
    );
    assert!(
        lines[2].ends_with("line 3 element import") && lines[2].contains("style.xsl line"),
        "got: {}",
        lines[2]
    );
    assert!(
        lines[3].starts_with("xsl:import : unable to load ")
            && lines[3].contains("example.invalid/x.xsl"),
        "got: {}",
        lines[3]
    );
    assert!(
        lines[4].ends_with("line 4 element key"),
        "got: {}",
        lines[4]
    );
    assert_eq!(lines[5], "xsl:key : error missing use");
}
