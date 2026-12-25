//! Tests: output.

use super::*;

#[test]
fn version_from_xsl_output_last_wins() {
    let xsl = IDENT_XSL.replace(
        "</xsl:stylesheet>",
        "  <xsl:output version=\"1.1\"/>\n  <xsl:output version=\"1.2\"/>\n</xsl:stylesheet>",
    );
    assert_eq!(compile(&xsl).unwrap().version, "1.2");
}

#[test]
fn effective_output_takes_the_first_set_field_of_the_chain() {
    // G1/H1b: walk principal-first, take the FIRST style whose field is
    // set, PER FIELD. The principal's own field is untouched — the merge
    // is a read, not a write.
    let dir = scratch("eff-output");
    write_xsl(
        &dir,
        "imp.xsl",
        &sheet_with_output("doctype-system=\"imp.dtd\" indent=\"yes\"", &[]),
    );
    write_xsl(&dir, "style.xsl", &sheet_with_output("", &["imp.xsl"]));
    let s = compile_scratch(&dir).unwrap();
    let eff = s.effective_output();
    assert_eq!(eff.doctype_system.as_deref(), Some("imp.dtd"));
    assert_eq!(eff.indent, Some(true));
    assert_eq!(s.output.doctype_system, None);
}

#[test]
fn effective_output_reaches_a_nested_chain_style() {
    // H6: principal → a.xsl → b.xsl; b sets the doctype — the DFS walk
    // finds it (a declares nothing).
    let dir = scratch("eff-nested");
    write_xsl(
        &dir,
        "b.xsl",
        &sheet_with_output("doctype-system=\"b.dtd\"", &[]),
    );
    write_xsl(&dir, "a.xsl", &sheet_with_output("", &["b.xsl"]));
    write_xsl(&dir, "style.xsl", &sheet_with_output("", &["a.xsl"]));
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(
        s.effective_output().doctype_system.as_deref(),
        Some("b.dtd")
    );
}

#[test]
fn effective_output_version_cascades_but_the_declaration_does_not() {
    // H9 + transform.c:5908/5986: the RAW version is chain-read (it feeds
    // the html doctype ids), but the DECLARATION version is the principal's
    // own — an imported version="1.1" still prints <?xml version="1.0"?>.
    let dir = scratch("eff-version");
    write_xsl(&dir, "imp.xsl", &sheet_with_output("version=\"1.1\"", &[]));
    write_xsl(&dir, "style.xsl", &sheet_with_output("", &["imp.xsl"]));
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(s.effective_output().version.as_deref(), Some("1.1"));
    assert_eq!(s.version, "1.0");
}

#[test]
fn effective_output_keeps_principal_only_fields() {
    // xsltutils.c:1578 (methodURI) and transform.c:910/1015
    // (cdataSection — ctxt->style is never swapped) are NOT chain reads:
    // they stay the principal's own. `method` DOES cascade.
    let dir = scratch("eff-principal-only");
    write_xsl(
        &dir,
        "imp.xsl",
        &sheet_with_output("method=\"text\" cdata-section-elements=\"c\"", &[]),
    );
    write_xsl(&dir, "style.xsl", &sheet_with_output("", &["imp.xsl"]));
    let s = compile_scratch(&dir).unwrap();
    let eff = s.effective_output();
    assert_eq!(eff.method.as_deref(), Some("text"));
    assert!(eff.cdata_section.is_empty());
    assert!(eff.method_uri.is_none());
}

#[test]
fn output_settings_default_without_output() {
    let s = compile(IDENT_XSL).unwrap();
    assert_eq!(s.output, OutputSettings::default());
    let s = compile_with_output("").unwrap();
    assert_eq!(s.output, OutputSettings::default());
}

#[test]
fn output_raw_version_tracked_separately() {
    // style->version RAW (xslt.c:1205-1210) — None when no
    // xsl:output carried @version, last wins otherwise; an output WITHOUT
    // @version does not clear an earlier one. The declaration version
    // (Stylesheet::version) keeps its "1.0" default.
    let s = compile_with_output("method=\"html\"").unwrap();
    assert_eq!(s.output.version, None);
    assert_eq!(s.version, "1.0");
    let s = compile_with_output("version=\"5\"").unwrap();
    assert_eq!(s.output.version.as_deref(), Some("5"));
    assert_eq!(s.version, "5");
    let xsl = IDENT_XSL.replace(
        "</xsl:stylesheet>",
        "  <xsl:output version=\"4.01\"/>\n  <xsl:output method=\"html\"/>\n</xsl:stylesheet>",
    );
    let s = compile(&xsl).unwrap();
    assert_eq!(s.output.version.as_deref(), Some("4.01"));
}

#[test]
fn output_plain_attrs_last_win() {
    // Probe R: two outputs — the last encoding wins.
    let xsl = IDENT_XSL.replace(
            "</xsl:stylesheet>",
            "  <xsl:output encoding=\"UTF-8\"/>\n  <xsl:output encoding=\"iso-8859-1\"/>\n</xsl:stylesheet>",
        );
    let s = compile(&xsl).unwrap();
    assert_eq!(s.output.encoding.as_deref(), Some("iso-8859-1"));
    let s = compile_with_output(
        "doctype-system=\"d.dtd\" doctype-public=\"-//W3C//DTD X 1.0//EN\" media-type=\"text/xml\"",
    )
    .unwrap();
    assert_eq!(s.output.doctype_system.as_deref(), Some("d.dtd"));
    assert_eq!(
        s.output.doctype_public.as_deref(),
        Some("-//W3C//DTD X 1.0//EN")
    );
    assert_eq!(s.output.media_type.as_deref(), Some("text/xml"));
}

#[test]
fn output_method_plain_values() {
    // xml/html/text accepted unprefixed (xslt.c:1240-1242).
    for m in ["xml", "html", "text"] {
        let s = compile_with_output(&format!("method=\"{m}\"")).unwrap();
        assert_eq!(s.output.method.as_deref(), Some(m));
        assert_eq!(s.output.method_uri, None);
    }
    // Warning-only cases: method stays None (probes a/V/W).
    for m in ["bogus", "", "xml:", ":foo"] {
        let s = compile_with_output(&format!("method=\"{m}\"")).unwrap();
        assert_eq!(s.output.method, None);
        assert_eq!(s.output.method_uri, None);
    }
}

#[test]
fn output_method_prefixed_resolution() {
    // A resolvable prefix → (local, href) (probe L).
    let s = compile_with_output("method=\"p:xml\" xmlns:p=\"urn:p\"").unwrap();
    assert_eq!(s.output.method.as_deref(), Some("xml"));
    assert_eq!(s.output.method_uri.as_deref(), Some("urn:p"));
    // "xml:" is magical → XML_NS (probe e).
    let s = compile_with_output("method=\"xml:foo\"").unwrap();
    assert_eq!(s.output.method.as_deref(), Some("foo"));
    assert_eq!(s.output.method_uri.as_deref(), Some(XML_NS));
    // "p:" with an empty local still resolves — probe f: the transform
    // later fails with "unsupported method ()".
    let s = compile_with_output("method=\"p:\" xmlns:p=\"urn:p\"").unwrap();
    assert_eq!(s.output.method.as_deref(), Some(""));
    assert_eq!(s.output.method_uri.as_deref(), Some("urn:p"));
    // An unresolvable prefix is FATAL (probe M).
    assert!(compile_with_output("method=\"z:xml\"").is_err());
}

#[test]
fn output_method_reset_per_output_element() {
    // Probe p: a warning method then a valid one — the valid one wins.
    let xsl = IDENT_XSL.replace(
        "</xsl:stylesheet>",
        "  <xsl:output method=\"bogus\"/>\n  <xsl:output method=\"text\"/>\n</xsl:stylesheet>",
    );
    let s = compile(&xsl).unwrap();
    assert_eq!(s.output.method.as_deref(), Some("text"));
    assert_eq!(s.output.method_uri, None);
    // The reset also clears a previous methodURI (xslt.c:1229-1231).
    let xsl = IDENT_XSL.replace(
            "</xsl:stylesheet>",
            "  <xsl:output method=\"p:html\" xmlns:p=\"urn:p\"/>\n  <xsl:output method=\"bogus\"/>\n</xsl:stylesheet>",
        );
    let s = compile(&xsl).unwrap();
    assert_eq!(s.output.method, None);
    assert_eq!(s.output.method_uri, None);
}

#[test]
fn output_yes_no_attributes() {
    // Probes C/D/F/H/G: only "yes"/"no"; anything else is fatal.
    let s = compile_with_output("standalone=\"yes\" indent=\"no\" omit-xml-declaration=\"yes\"")
        .unwrap();
    assert_eq!(s.output.standalone, Some(true));
    assert_eq!(s.output.indent, Some(false));
    assert_eq!(s.output.omit_xml_declaration, Some(true));
    let s = compile_with_output("standalone=\"no\"").unwrap();
    assert_eq!(s.output.standalone, Some(false));
    assert!(compile_with_output("standalone=\"bogus\"").is_err());
    assert!(compile_with_output("indent=\"bogus\"").is_err());
    assert!(compile_with_output("omit-xml-declaration=\"bogus\"").is_err());
    // An absent attribute keeps the libxslt default (None = -1/0).
    assert_eq!(OutputSettings::default().standalone, None);
}

#[test]
fn output_children_rules() {
    // Probes N/O: element or non-blank-text children are FATAL
    // (xslt.c:1394 xsltParseContentError).
    let elem_child = IDENT_XSL.replace(
        "</xsl:stylesheet>",
        "  <xsl:output><x/></xsl:output>\n</xsl:stylesheet>",
    );
    assert!(compile(&elem_child).is_err());
    let text_child = IDENT_XSL.replace(
        "</xsl:stylesheet>",
        "  <xsl:output>hello</xsl:output>\n</xsl:stylesheet>",
    );
    assert!(compile(&text_child).is_err());
    // Probes n/o: blank text and comments are removed by preprocessing →
    // the children check passes.
    let ws_child = IDENT_XSL.replace(
        "</xsl:stylesheet>",
        "  <xsl:output>\n    \n  </xsl:output>\n</xsl:stylesheet>",
    );
    assert!(compile(&ws_child).is_ok());
    let comment_child = IDENT_XSL.replace(
        "</xsl:stylesheet>",
        "  <xsl:output><!--x--></xsl:output>\n</xsl:stylesheet>",
    );
    assert!(compile(&comment_child).is_ok());
}

#[test]
fn output_cdata_section_rules() {
    // Plain token, no default ns → (token, None).
    let s = compile_with_output("cdata-section-elements=\"doc\"").unwrap();
    assert_eq!(s.output.cdata_section, vec![("doc".to_string(), None)]);
    // Default-ns fallback (bug 339570 fix, xslt.c:1372-1376).
    let s = compile_with_output("cdata-section-elements=\"doc\" xmlns=\"urn:d\"").unwrap();
    assert_eq!(
        s.output.cdata_section,
        vec![("doc".to_string(), Some("urn:d".to_string()))]
    );
    // Prefixed → (local, href); "xml:" → XML_NS; blanks separate tokens.
    let s = compile_with_output("cdata-section-elements=\" q:doc   xml:doc2 \" xmlns:q=\"urn:q\"")
        .unwrap();
    assert_eq!(
        s.output.cdata_section,
        vec![
            ("doc".to_string(), Some("urn:q".to_string())),
            ("doc2".to_string(), Some(XML_NS.to_string())),
        ]
    );
    // First-wins on the EXACT pair; same name + different URI is separate.
    let s = compile_with_output("cdata-section-elements=\"doc doc\"").unwrap();
    assert_eq!(s.output.cdata_section.len(), 1);
    let s = compile_with_output("cdata-section-elements=\"q:doc doc\" xmlns:q=\"urn:q\"").unwrap();
    assert_eq!(
        s.output.cdata_section,
        vec![
            ("doc".to_string(), Some("urn:q".to_string())),
            ("doc".to_string(), None),
        ]
    );
    // Invalid QName → FATAL (probe Q); unresolvable prefix → FATAL (Q2).
    assert!(compile_with_output("cdata-section-elements=\"bogus::x\"").is_err());
    assert!(compile_with_output("cdata-section-elements=\"a:b\"").is_err());
    assert!(compile_with_output("cdata-section-elements=\":x\"").is_err());
}

// ------------------------------------------------------------------
// The xsl:output parser's diagnostics (xslt.c:1244-1396). Probed p1-p14 against the judge.
// ------------------------------------------------------------------

#[test]
fn an_invalid_method_warns_and_the_load_succeeds() {
    // xslt.c:1244-1249 — the pair through the OUTPUT element and
    // warnings++: the load SUCCEEDS (probe p1: rc 0, `<out/>` as XML) and
    // method stays NULL. The type word stays "compilation error" even for
    // a warning (XSLT_REFACTORED is not defined, xsltutils.c:704-712).
    let xsl = sheet_with_raw_top("", "  <xsl:output method=\"xhtml\"/>\n");
    let (r, diags) = compile_with_diags(&xsl);
    assert!(r.is_ok(), "warnings++ must not fail the load");
    let s = r.unwrap();
    assert_eq!(s.output.method, None);
    assert_eq!(s.output.method_uri, None);
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 3 element output".to_string(),
            "invalid value for method: xhtml".to_string(),
        ]
    );
}

#[test]
fn cdata_tokens_record_their_pairs_and_the_loop_continues() {
    // xslt.c:1338-1360 — an invalid QName token prints "The value '%s' is not a valid QName." AND
    // errors++; the token loop CONTINUES (probe p6: "a::b c::d" prints BOTH pairs). An UNBOUND
    // prefix nulls the token → The bare `xsltGetQNameURI` line FIRST and then the "Not a valid
    // QName." pair. The FIRST Error is returned at the END and its text IS the C's
    // message.
    let xsl = sheet_with_raw_top("", "  <xsl:output cdata-section-elements=\"a::b c::d\"/>\n");
    let (r, diags) = compile_with_diags(&xsl);
    assert!(r.is_err());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 3 element output".to_string(),
            "Attribute 'cdata-section-elements': The value 'a::b' is not a valid QName."
                .to_string(),
            "compilation error: file style.xsl line 3 element output".to_string(),
            "Attribute 'cdata-section-elements': The value 'c::d' is not a valid QName."
                .to_string(),
        ]
    );
    // p8's mix: invalid pair, then the unbound-prefix pair; "good" lands.
    let xsl = sheet_with_raw_top(
        "",
        "  <xsl:output cdata-section-elements=\"a::b zz:q good\"/>\n",
    );
    let (r, diags) = compile_with_diags(&xsl);
    assert!(r.is_err());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 3 element output".to_string(),
            "Attribute 'cdata-section-elements': The value 'a::b' is not a valid QName."
                .to_string(),
            "zz:q : no namespace bound to prefix zz".to_string(),
            "compilation error: file style.xsl line 3 element output".to_string(),
            "Attribute 'cdata-section-elements': Not a valid QName.".to_string(),
        ]
    );
}

#[test]
fn output_children_record_the_child_pair_and_continue() {
    // xslt.c:1394-1396 — xsltParseContentError on the FIRST child: the
    // CHILD carries the context line (probed p9: `element foo`, p10:
    // `element text`), and the walk CONTINUES with the next element.
    let xsl = sheet_with_raw_top(
        "",
        "  <xsl:output><foo/></xsl:output>\n  <xsl:output standalone=\"maybe\"/>\n",
    );
    let (r, diags) = compile_with_diags(&xsl);
    assert!(r.is_err());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 3 element foo".to_string(),
            "The element 'foo' is not allowed at this position.".to_string(),
            "compilation error: file style.xsl line 4 element output".to_string(),
            "invalid value for standalone: maybe".to_string(),
        ]
    );
    // p10's text child: libxml2 names it "text".
    let xsl = sheet_with_raw_top("", "  <xsl:output>x</xsl:output>\n");
    let (r, diags) = compile_with_diags(&xsl);
    assert!(r.is_err());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 3 element text".to_string(),
            "The element 'text' is not allowed at this position.".to_string(),
        ]
    );
}

#[test]
fn a_clean_output_records_nothing() {
    let xsl = sheet_with_raw_top(
        "",
        "  <xsl:output method=\"xml\" indent=\"yes\" cdata-section-elements=\"doc\"/>\n",
    );
    let (r, diags) = compile_with_diags(&xsl);
    assert!(r.is_ok());
    assert!(diags.is_empty(), "{diags:?}");
}

#[test]
fn literal_result_output_defaults() {
    // A literal-result stylesheet has no top-level xsl:output (xslt.c:
    // 6530+ wraps the body in one implicit template).
    let xsl = r#"<?xml version="1.0"?>
<foo xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xsl:version="1.0">hello</foo>
"#;
    let s = compile(xsl).unwrap();
    assert_eq!(s.output, OutputSettings::default());
    assert_eq!(s.version, "1.0");
}
