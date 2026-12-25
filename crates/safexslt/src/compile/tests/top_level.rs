//! Tests: top level.

use super::*;

#[test]
fn instruction_under_a_body_variable_is_not_rejected() {
    // preproc.c:128-136 — an XSLT-ns ancestor named template/param/
    // attribute/variable is an allowed position: the xsl:if INSIDE the
    // body's xsl:variable prints nothing, while the VARIABLE itself (its
    // chain ends at the function element) is the one offender.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:func="http://exslt.org/functions">
<func:function name="func:a">
  <xsl:variable name="v"><xsl:if test="a"/></xsl:variable>
  <func:result select="$v"/>
</func:function>
<xsl:template match="/"><r/></xsl:template>
</xsl:stylesheet>
"#;
    let m = compile_msg(xsl);
    assert!(
        m.contains("line 4 element variable")
            && m.contains("element variable only allowed within a template, variable or param"),
        "{m}"
    );
    assert!(
        !m.contains("element if only allowed"),
        "the nested if has an allowed ancestor: {m}"
    );
}

#[test]
fn foreign_top_level_element_is_categorised() {
    let xsl = IDENT_XSL.replace(
        "</xsl:stylesheet>",
        "  <ext:thing xmlns:ext=\"urn:ext\"/>\n</xsl:stylesheet>",
    );
    let s = compile(&xsl).unwrap();
    assert!(s.top_level.iter().any(|&(k, _)| k == TopLevelKind::Foreign));
}

/// A bad `xsl:number` inside a GLOBAL VARIABLE body: the C parses the body
/// (`xsltParseTemplateContent`, variables.c:2088-2091) during the top-level walk, so its pair is
/// written too : template pair (line 3) FIRST, variable's number pair (line 7) SECOND, rc 5. Before
/// this the number pair was lost (the body kept the engine-start walk only).
#[test]
fn a_bad_count_in_a_global_variable_records_both_pairs() {
    let dir = scratch("var-3");
    write_xsl(
        &dir,
        "style.xsl",
        concat!(
            "<?xml version=\"1.0\"?>\n",
            "<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n",
            "<xsl:template match=\"a[\">\n",
            "  <r/>\n",
            "</xsl:template>\n",
            "<xsl:variable name=\"v\">\n",
            "  <xsl:number count=\"c[\"/>\n",
            "</xsl:variable>\n",
            "</xsl:stylesheet>\n",
        ),
    );
    let err = compile_err(&dir);
    let at = |needle: &str| {
        err.find(needle)
            .unwrap_or_else(|| panic!("{needle:?} missing from:\n{err}"))
    };
    assert!(at("line 3 element template") < at("failed to compile 'a['"));
    assert!(at("failed to compile 'a['") < at("line 7 element number"));
    assert!(at("line 7 element number") < at("failed to compile 'c['"));
}

/// The INTERLEAVING: the passes run template-loop → globals → funcs, but the C's top-level loop
/// (xslt.c:6175-6254) writes in DOCUMENT order. Probed: the variable's pair (line 4) FIRST, the
/// template's (line 6) SECOND — a pass-order join would be WRONG here. The stable sort by top-level
/// position recovers it.
#[test]
fn a_variable_before_a_template_orders_the_number_pair_first() {
    let dir = scratch("var2");
    write_xsl(
        &dir,
        "style.xsl",
        concat!(
            "<?xml version=\"1.0\"?>\n",
            "<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n",
            "<xsl:variable name=\"v\">\n",
            "  <xsl:number count=\"c[\"/>\n",
            "</xsl:variable>\n",
            "<xsl:template match=\"a[\">\n",
            "  <r/>\n",
            "</xsl:template>\n",
            "</xsl:stylesheet>\n",
        ),
    );
    let err = compile_err(&dir);
    let at = |needle: &str| {
        err.find(needle)
            .unwrap_or_else(|| panic!("{needle:?} missing from:\n{err}"))
    };
    assert!(at("line 4 element number") < at("failed to compile 'c['"));
    assert!(at("failed to compile 'c['") < at("line 6 element template"));
    assert!(at("line 6 element template") < at("failed to compile 'a['"));
}

/// The same for a GLOBAL PARAM body (xslt.c:6237 → `xsltParseGlobalParam` → variables.c:2150-2153).
/// Probed: param's pair (line 4) FIRST, template's (line 6) SECOND, rc 5.
#[test]
fn a_bad_count_in_a_global_param_records_both_pairs() {
    let dir = scratch("param");
    write_xsl(
        &dir,
        "style.xsl",
        concat!(
            "<?xml version=\"1.0\"?>\n",
            "<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n",
            "<xsl:param name=\"p\">\n",
            "  <xsl:number count=\"c[\"/>\n",
            "</xsl:param>\n",
            "<xsl:template match=\"a[\">\n",
            "  <r/>\n",
            "</xsl:template>\n",
            "</xsl:stylesheet>\n",
        ),
    );
    let err = compile_err(&dir);
    let at = |needle: &str| {
        err.find(needle)
            .unwrap_or_else(|| panic!("{needle:?} missing from:\n{err}"))
    };
    assert!(at("line 4 element number") < at("failed to compile 'c['"));
    assert!(at("failed to compile 'c['") < at("line 6 element template"));
    assert!(at("line 6 element template") < at("failed to compile 'a['"));
}

/// The BODY-PARSE gate: `xsltParseGlobalVariable`
/// returns BEFORE the body walk when the name is missing/invalid
/// (variables.c:2071-2081), so a bad number inside a NAMELESS variable's
/// body prints NOTHING — only the template's pair.
#[test]
fn a_nameless_variables_body_is_not_walked() {
    let dir = scratch("m216cz3be4zb-noname");
    write_xsl(
        &dir,
        "style.xsl",
        concat!(
            "<?xml version=\"1.0\"?>\n",
            "<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n",
            "<xsl:template match=\"a[\">\n",
            "  <r/>\n",
            "</xsl:template>\n",
            "<xsl:variable>\n",
            "  <xsl:number count=\"c[\"/>\n",
            "</xsl:variable>\n",
            "</xsl:stylesheet>\n",
        ),
    );
    let err = compile_err(&dir);
    // The template's pair is there; the nameless variable's number pair is
    // NOT (the C never walked the body).
    assert!(err.contains("failed to compile 'a['"), "{err}");
    assert!(
        !err.contains("failed to compile 'c['"),
        "the nameless variable's number pair leaked into:\n{err}"
    );
}

#[test]
fn comments_and_pis_at_top_level_are_ignored() {
    // Preprocessing removes them, so they must not break the scan.
    let xsl = IDENT_XSL.replace(
        "</xsl:stylesheet>",
        "  <!-- a comment -->\n  <?pi data?>\n</xsl:stylesheet>",
    );
    let s = compile(&xsl).unwrap();
    assert_eq!(s.templates().count(), 1);
}

#[test]
fn global_variable_compiles() {
    let s = compile(&with_globals(r#"<xsl:variable name="v" select="1"/>"#)).unwrap();
    assert_eq!(s.globals.len(), 1);
    assert_eq!(s.globals[0].name, "v");
    assert_eq!(s.globals[0].ns_uri, None);
    assert!(!s.globals[0].is_param);
    assert!(s.globals[0].select.is_some());
}

#[test]
fn global_param_compiles() {
    let s = compile(&with_globals(r#"<xsl:param name="p" select="1"/>"#)).unwrap();
    assert_eq!(s.globals.len(), 1);
    assert!(s.globals[0].is_param);
    assert_eq!(s.globals[0].name, "p");
}

#[test]
fn global_variable_missing_name_rejected() {
    // xsltGetQNameProperty mandatory (preproc.c:1275) → errors++.
    assert!(compile(&with_globals(r#"<xsl:variable select="1"/>"#)).is_err());
}

#[test]
fn global_variable_invalid_qname_rejected() {
    // xmlValidateQName (tree.c:390): ":v" is invalid.
    assert!(compile(&with_globals(r#"<xsl:variable name=":v" select="1"/>"#)).is_err());
}

#[test]
fn global_variable_bad_select_rejected() {
    // xsltXPathCompile failure → errors++ (preproc.c:1851).
    let error = compile(&with_globals(r#"<xsl:variable name="v" select="1+"/>"#)).unwrap_err();
    assert!(error.verbatim().contains("expression '1+'"), "{error}");
}

#[test]
fn a_bad_global_select_does_not_hide_a_bad_body() {
    // One walk in libxslt (xslt.c:6172-6254), which prints both.
    let style = compile(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:variable name="g" select="1+"/>
  <xsl:template match="/"><out><xsl:value-of select="a b"/></out></xsl:template>
</xsl:stylesheet>"#,
    )
    .unwrap_err();
    let global = style.verbatim().find("XSLT-variable: Failed").unwrap();
    let body = style.verbatim().find("xsl:value-of").unwrap();
    assert!(global < body);
}

#[test]
fn global_variable_with_select_and_children_rejected() {
    // preproc.c:1865 (non-refactored): a non-blank child with @select →
    // errors++.
    assert!(
        compile(&with_globals(
            r#"<xsl:variable name="v" select="1">child</xsl:variable>"#
        ))
        .is_err()
    );
}

#[test]
fn global_param_with_select_and_children_accepted() {
    // preproc.c:1929: the param's children check is a WARNING only.
    assert!(
        compile(&with_globals(
            r#"<xsl:param name="p" select="1">child</xsl:param>"#
        ))
        .is_ok()
    );
}

#[test]
fn global_variable_redefinition_rejected() {
    // variables.c:1407: variable + variable, same (name, ns) → errors++.
    assert!(
        compile(&with_globals(
            r#"<xsl:variable name="v" select="1"/><xsl:variable name="v" select="2"/>"#
        ))
        .is_err()
    );
}

#[test]
fn a_missing_global_variable_name_records_two_pairs() {
    // preproc.c:1275-1278 (xsltGetQNameProperty, mandatory) AND
    // variables.c:2077-2080 (the registration arm — comp->name is NULL).
    let (r, diags) = compile_with_diags(&with_globals(r#"<xsl:variable select="1"/>"#));
    assert!(r.is_err());
    assert_eq!(
        diag_msgs(&diags),
        vec![
            "The attribute 'name' is missing.".to_string(),
            "xsl:variable : missing name attribute".to_string()
        ]
    );
    for d in &diags {
        assert!(d.context, "{d:?}");
        assert_eq!(d.name, "variable");
        assert_eq!(d.line, 3);
    }
}

#[test]
fn a_missing_global_param_name_records_two_pairs() {
    let (r, diags) = compile_with_diags(&with_globals(r#"<xsl:param select="1"/>"#));
    assert!(r.is_err());
    assert_eq!(
        diag_msgs(&diags),
        vec![
            "The attribute 'name' is missing.".to_string(),
            "xsl:param : missing name attribute".to_string()
        ]
    );
}

#[test]
fn an_invalid_global_name_records_the_raw_value_and_the_period() {
    // preproc.c:1284-1288 — the message carries the RAW attribute value and
    // the trailing period (probed p2 `a b`, p3 `:v`, p17 `""`).
    for (raw, want) in [
        (
            "a b",
            "The value 'a b' of the attribute 'name' is not a valid QName.",
        ),
        (
            ":v",
            "The value ':v' of the attribute 'name' is not a valid QName.",
        ),
        (
            "",
            "The value '' of the attribute 'name' is not a valid QName.",
        ),
    ] {
        let xsl = format!(r#"<xsl:variable name="{raw}" select="1"/>"#);
        let (_, diags) = compile_with_diags(&with_globals(&xsl));
        assert_eq!(
            diag_msgs(&diags),
            vec![
                want.to_string(),
                "xsl:variable : missing name attribute".to_string()
            ],
            "name={raw:?}"
        );
    }
}

#[test]
fn a_global_variable_with_children_records_one_pair_per_bad_child() {
    // preproc.c:1865-1873 — the NON-refactored arm LOOPS (probe p18:
    // `<a/><b/>` → TWO pairs), and the walk continues.
    let (r, diags) = compile_with_diags(&with_globals(
        r#"<xsl:variable name="v" select="1"><a/><b/></xsl:variable>"#,
    ));
    assert!(r.is_err());
    assert_eq!(
        diag_msgs(&diags),
        vec![
            "XSLT-variable: There must be no child nodes, since the attribute \
                 'select' was specified."
                .to_string(),
            "XSLT-variable: There must be no child nodes, since the attribute \
                 'select' was specified."
                .to_string()
        ]
    );
}

#[test]
fn a_clean_global_declaration_records_nothing() {
    let (r, diags) = compile_with_diags(&with_globals(
        r#"<xsl:variable name="v" select="1"/><xsl:param name="p">body</xsl:param>"#,
    ));
    assert!(r.is_ok(), "{r:?}");
    assert!(diags.is_empty(), "{diags:?}");
}

#[test]
fn global_param_and_variable_same_name_ok() {
    // Only variable+variable is flagged; a param beside a variable is legal.
    // (variable-then-PARAM is still REJECTED at eval time —
    // "Global variable already defined", runtime.rs
    // `dup_variable_then_param_is_rejected_at_eval_time` — but the compile
    // stays OK, which is all this test asserts.)
    assert!(
        compile(&with_globals(
            r#"<xsl:variable name="v" select="1"/><xsl:param name="v" select="2"/>"#
        ))
        .is_ok()
    );
}

#[test]
fn keys_are_collected_in_document_order() {
    let xsl = key_sheet(
        "  <xsl:key name=\"a\" match=\"i\" use=\"@n\"/>\n  <xsl:key name=\"b\" match=\"j\" use=\".\"/>",
    );
    let s = compile(&xsl).unwrap();
    assert_eq!(s.keys.len(), 2);
    assert_eq!(s.keys[0].name, "a");
    assert_eq!(s.keys[0].match_pattern, "i");
    assert_eq!(s.keys[0].use_expr, "@n");
    assert_eq!(s.keys[1].name, "b");
    assert_eq!(s.keys[1].use_expr, ".");
    // `inst` points at the xsl:key element itself.
    assert_eq!(s.doc.get(s.keys[0].inst).name, "key");
}

#[test]
fn a_key_with_children_is_rejected() {
    // xslt.c:5202-5204 — any remaining child (comments and blank text are
    // already unlinked by preprocessing) is xsltParseContentError.
    let xsl = key_sheet(r#"  <xsl:key name="a" match="i" use="@n">junk</xsl:key>"#);
    let err = compile(&xsl).unwrap_err();
    assert!(
        matches!(
            &err,
            Error::Stylesheet(m) if m.contains("is not allowed at this position")
        ),
        "{err:?}"
    );
}

#[test]
fn a_missing_key_attribute_is_rejected() {
    // xslt.c:5143-5184: "xsl:key : error missing name|match|use".
    for (missing, attrs) in [
        ("name", r#"match="i" use="@n""#),
        ("match", r#"name="a" use="@n""#),
        ("use", r#"name="a" match="i""#),
    ] {
        let err = compile(&key_sheet(&format!("  <xsl:key {attrs}/>"))).unwrap_err();
        assert!(
            matches!(&err, Error::Stylesheet(m) if m.contains(missing)),
            "missing {missing}: {err:?}"
        );
    }
}

/// The XSLT-element wording: a child that IS in the XSLT
/// namespace takes "The XSLT-element" (xslt.c:126-128).
#[test]
fn a_key_with_an_xslt_child_takes_the_xslt_wording() {
    let (r, diags) = compile_with_diags(&key_sheet(
        r#"  <xsl:key name="a" match="i" use="@n"><xsl:sort/></xsl:key>"#,
    ));
    assert!(r.is_err());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 8 element sort".to_string(),
            "The XSLT-element 'sort' is not allowed at this position.".to_string(),
        ]
    );
}

#[test]
fn key_name_corner_cases() {
    // Probe C1: a LEADING ':' is NOT an error — xsltGetQNameURI
    // returns NULL leaving *name UNCHANGED (xsltutils.c:858-859), so the
    // key registers with the whole string and no URI; the oracle loads it
    // and key(':x','2') matches.
    let s = compile(&key_sheet(r#"  <xsl:key name=":x" match="i" use="@n"/>"#)).unwrap();
    assert_eq!(s.keys[0].name, ":x");
    assert_eq!(s.keys[0].name_uri, None);
    // Probe B1: a TRAILING ':' with a bound prefix → local "" + the URI.
    let s2 = compile(&key_sheet_p(r#"  <xsl:key name="p:" match="i" use="@n"/>"#)).unwrap();
    assert_eq!(s2.keys[0].name, "");
    assert_eq!(s2.keys[0].name_uri.as_deref(), Some("urn:p"));
    // Probe B3: an unbound prefix with a trailing ':' is still rejected.
    let err = compile(&key_sheet(r#"  <xsl:key name="q:" match="i" use="@n"/>"#)).unwrap_err();
    assert!(
        matches!(&err, Error::Stylesheet(m) if m.contains("no namespace bound to prefix")),
        "{err:?}"
    );
    // Probe C2: an empty name registers as "" (not an error).
    let s3 = compile(&key_sheet(r#"  <xsl:key name="" match="i" use="@n"/>"#)).unwrap();
    assert_eq!(s3.keys[0].name, "");
    assert_eq!(s3.keys[0].name_uri, None);
    // Probe A1: a prefix-BOUND p:name attribute is NOT read — the oracle's
    // libxml2 2.11.9 xmlGetNsProp(node, "name", NULL) requires prop->ns ==
    // NULL (tree-2.11.9.c:6618-6627), so plain_attr sees nothing →
    // "error missing name" (the task text's xmlGetProp claim was wrong).
    let err = compile(&key_sheet_p(
        r#"  <xsl:key p:name="k" match="i" use="@n"/>"#,
    ))
    .unwrap_err();
    assert!(
        matches!(&err, Error::Stylesheet(m) if m.contains("missing name")),
        "{err:?}"
    );
}

#[test]
fn decimal_format_default_is_always_registered() {
    // xslt.c:769 — EVERY style gets a DEFAULT (name NULL) at creation, so
    // the list is never empty; the ten fields are xsltNewDecimalFormat's
    // (xslt.c:274-300).
    let s = compile(IDENT_XSL).unwrap();
    assert_eq!(s.decimal_formats.len(), 1);
    let d = &s.decimal_formats[0];
    assert_eq!(d.name, None);
    assert_eq!(d.ns_uri, None);
    assert_eq!(d.digit, "#");
    assert_eq!(d.pattern_separator, ";");
    assert_eq!(d.minus_sign, "-");
    assert_eq!(d.infinity, "Infinity");
    assert_eq!(d.no_number, "NaN");
    assert_eq!(d.decimal_point, ".");
    assert_eq!(d.grouping, ",");
    assert_eq!(d.percent, "%");
    assert_eq!(d.permille, "\u{2030}");
    assert_eq!(d.zero_digit, "0");
    // xslt.c:394-395 — a NULL name answers with the style's OWN default;
    // an unknown name is not found (the caller falls back).
    assert_eq!(
        s.decimal_format_by_qname(None, None).unwrap().decimal_point,
        "."
    );
    assert!(s.decimal_format_by_qname(None, Some("f")).is_none());
}

#[test]
fn decimal_format_named_declaration_appends_in_document_order() {
    let s = compile(&sheet_with(
        r#"  <xsl:decimal-format name="f" decimal-separator="*" grouping-separator="!"/>
  <xsl:decimal-format name="g" zero-digit="z"/>"#,
    ))
    .unwrap();
    assert_eq!(s.decimal_formats.len(), 3);
    // xslt.c:1461-1465 — the new format is appended at the chain TAIL.
    assert_eq!(s.decimal_formats[1].name.as_deref(), Some("f"));
    assert_eq!(s.decimal_formats[2].name.as_deref(), Some("g"));
    let f = s.decimal_format_by_qname(None, Some("f")).unwrap();
    assert_eq!(f.ns_uri, None);
    assert_eq!(f.decimal_point, "*");
    assert_eq!(f.grouping, "!");
    // untouched fields keep the DEFAULT values (xsltNewDecimalFormat).
    assert_eq!(f.zero_digit, "0");
    assert_eq!(f.digit, "#");
    let g = s.decimal_format_by_qname(None, Some("g")).unwrap();
    assert_eq!(g.zero_digit, "z");
    assert_eq!(g.decimal_point, ".");
    // a NAMED declaration never edits the DEFAULT (xslt.c:1424 vs :1453).
    assert_eq!(s.decimal_formats[0].name, None);
    assert_eq!(s.decimal_formats[0].decimal_point, ".");
}

#[test]
fn decimal_format_unnamed_declaration_edits_the_default() {
    // xslt.c:1424 — no `@name` → the target stays `style->decimalFormat`.
    let s = compile(&sheet_with(
        r#"  <xsl:decimal-format decimal-separator="*" minus-sign="-" pattern-separator="|"/>"#,
    ))
    .unwrap();
    assert_eq!(s.decimal_formats.len(), 1);
    let d = &s.decimal_formats[0];
    assert_eq!(d.name, None);
    assert_eq!(d.decimal_point, "*");
    assert_eq!(d.minus_sign, "-");
    assert_eq!(d.pattern_separator, "|");
    assert_eq!(d.grouping, ",");
}

#[test]
fn decimal_format_reads_are_binding_less() {
    // xslt.c:1426/1468-1526 use `xmlGetNsProp(cur, name, NULL)` — only
    // BINDING-LESS attributes match: a prefix-bound `@xsl:name`
    // leaves the element UNNAMED, so it edits the DEFAULT.
    let s = compile(&sheet_with(
        r#"  <xsl:decimal-format xsl:name="f" decimal-separator="*"/>"#,
    ))
    .unwrap();
    assert_eq!(s.decimal_formats.len(), 1);
    assert_eq!(s.decimal_formats[0].name, None);
    assert_eq!(s.decimal_formats[0].decimal_point, "*");
    assert!(s.decimal_format_by_qname(None, Some("f")).is_none());
}

#[test]
fn decimal_format_duplicate_name_is_skipped() {
    // xslt.c:1445-1452 — the (uri, name) already exists → warning → RETURN,
    // so the SECOND declaration's attributes are dropped and its text child
    // is not checked either.
    let s = compile(&sheet_with(
        r#"  <xsl:decimal-format name="f" decimal-separator="*"/>
  <xsl:decimal-format name="f" decimal-separator="!" zero-digit="9">text</xsl:decimal-format>"#,
    ))
    .unwrap();
    assert_eq!(s.decimal_formats.len(), 2);
    let f = s.decimal_format_by_qname(None, Some("f")).unwrap();
    assert_eq!(f.decimal_point, "*");
    assert_eq!(f.zero_digit, "0");
}

#[test]
fn decimal_format_same_local_name_under_different_uris() {
    // The collision key is (nsUri, name) — probe D2: two formats may share
    // a local name under different URIs.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:p="urn:p">
  <xsl:decimal-format name="f" decimal-separator="*"/>
  <xsl:decimal-format name="p:f" decimal-separator="!"/>
  <xsl:template match="/"><r/></xsl:template>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    assert_eq!(s.decimal_formats.len(), 3);
    assert_eq!(s.decimal_formats[1].ns_uri, None);
    assert_eq!(s.decimal_formats[2].ns_uri.as_deref(), Some("urn:p"));
    assert_eq!(
        s.decimal_format_by_qname(None, Some("f"))
            .unwrap()
            .decimal_point,
        "*"
    );
    let pf = s.decimal_format_by_qname(Some("urn:p"), Some("f")).unwrap();
    assert_eq!(pf.decimal_point, "!");
    // a URI that matches nothing is not found (the lookup is exact).
    assert!(
        s.decimal_format_by_qname(Some("urn:q"), Some("f"))
            .is_none()
    );
}

#[test]
fn decimal_format_children_are_fatal() {
    // xslt.c:1527-1529 → xsltParseContentError → style->errors++ → FATAL
    // (probes B7d/B7f/E4/E5; the wording is the oracle's own).
    for (body, expected) in [
        (
            r#"  <xsl:decimal-format name="f">text</xsl:decimal-format>"#,
            "The element 'text' is not allowed at this position.",
        ),
        (
            r#"  <xsl:decimal-format name="f"><xsl:text>x</xsl:text></xsl:decimal-format>"#,
            "The XSLT-element 'text' is not allowed at this position.",
        ),
        (
            r#"  <xsl:decimal-format><foo/></xsl:decimal-format>"#,
            "The element 'foo' is not allowed at this position.",
        ),
    ] {
        let err = compile(&sheet_with(body)).unwrap_err();
        assert!(err.verbatim().ends_with(expected), "body={body:?}: {err:?}");
    }
}

/// A valid declaration records NOTHING (probed: silent, rc 0).
#[test]
fn a_valid_decimal_format_records_nothing() {
    let (r, diags) = compile_with_diags(&sheet_with(
        r#"  <xsl:decimal-format name="f" decimal-separator="*"/>"#,
    ));
    assert!(r.is_ok());
    assert!(diags.is_empty(), "got: {diags:?}");
}
