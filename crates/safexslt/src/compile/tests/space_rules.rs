//! Tests: space rules.

use super::*;

#[test]
fn gather_namespaces_first_wins_and_skips_default() {
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns="urn:default" xmlns:p="urn:p" xmlns:q="urn:q">
  <xsl:template match="/"><xsl:element namespace-uri="urn:p" name="x"/>
    <inner xmlns:p="urn:other"/>
  </xsl:template>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    // first declaration of p wins; the re-declaration is only a warning.
    assert_eq!(s.namespaces.get("p").map(String::as_str), Some("urn:p"));
    assert_eq!(s.namespaces.get("q").map(String::as_str), Some("urn:q"));
    // the default namespace (prefix "") is never gathered.
    assert!(!s.namespaces.contains_key(""));
    assert_eq!(s.namespaces.get("xsl").map(String::as_str), Some(XSLT_NS));
}

#[test]
fn include_namespaces_merge_into_the_principal() {
    // The included root declares a custom prefix; libxslt's xpathCtxt nsHash
    // is the TOP style's, but xmlXPathNsLookup consults the node's in-scope
    // namespaces first (xpath.c:4014) — our single gathered map must carry
    // the included prefix so an included body's `/n:x` resolves.
    let dir = scratch("include-ns");
    let inc = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:n="urn:inc">
  <xsl:template match="/"><r><xsl:value-of select="/n:x"/></r></xsl:template>
</xsl:stylesheet>
"#;
    write_xsl(&dir, "inc.xsl", inc);
    write_xsl(&dir, "style.xsl", &sheet_with_includes(&["inc.xsl"]));
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(s.namespaces.get("n").map(String::as_str), Some("urn:inc"));
}

#[test]
fn include_strip_space_folds_into_the_principal() {
    let dir = scratch("include-strip");
    let inc = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:strip-space elements="*"/>
  <xsl:template match="/"><r/></xsl:template>
</xsl:stylesheet>
"#;
    write_xsl(&dir, "inc.xsl", inc);
    write_xsl(&dir, "style.xsl", &sheet_with_includes(&["inc.xsl"]));
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(s.space_rules.strip_all, 1);
    assert!(s.space_rules.needs_space_handling());
}

#[test]
fn nested_include_namespaces_merge_into_the_principal() {
    let dir = scratch("nested-include-ns");
    let inc2 = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:n="urn:inc2">
  <xsl:template match="/"><r><xsl:value-of select="/n:x"/></r></xsl:template>
</xsl:stylesheet>
"#;
    write_xsl(&dir, "inc2.xsl", inc2);
    write_xsl(&dir, "inc.xsl", &sheet_with_includes(&["inc2.xsl"]));
    write_xsl(&dir, "style.xsl", &sheet_with_includes(&["inc.xsl"]));
    let s = compile_scratch(&dir).unwrap();
    assert_eq!(s.namespaces.get("n").map(String::as_str), Some("urn:inc2"));
}

#[test]
fn preprocessing_keeps_blank_text_under_xml_space_preserve() {
    // xslt.c:3615: xmlNodeGetSpacePreserve(parent) == 1 keeps the node.
    let xsl = IDENT_XSL.replace(
        "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">",
        "xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xml:space=\"preserve\">",
    );
    let s = compile(&xsl).unwrap();
    assert!(count_blank_text(&s) > 0);
}

#[test]
fn namespaced_var_var_across_include_is_distinct() {
    // Guard: the key is (`name`, `ns_uri`) — `p:v` (urn:x) in the
    // principal and `v` (no namespace) in the include are DIFFERENT keys
    // (xmlStrEqual(NULL, x) is false, xmlstring.c:157-160), so no
    // redefinition.
    let dir = scratch("m227d-ns-distinct");
    write_xsl(&dir, "inc.xsl", &sheet_with_var("v"));
    write_xsl(
        &dir,
        "style.xsl",
        &sheet_with_raw_top(
            " xmlns:p=\"urn:x\"",
            "  <xsl:variable name=\"p:v\"/>\n  <xsl:include href=\"inc.xsl\"/>\n",
        ),
    );
    assert!(compile_scratch(&dir).is_ok());
}

#[test]
fn strip_space_basic_unprefixed() {
    let s = compile(&strip_sheet(r#"<xsl:strip-space elements="foo"/>"#)).unwrap();
    assert_eq!(s.space_rules.entries, vec![("foo".to_string(), None, true)]);
    assert_eq!(s.space_rules.strip_all, 0);
    assert!(s.space_rules.needs_space_handling());
}

#[test]
fn preserve_space_basic_unprefixed() {
    let s = compile(&strip_sheet(r#"<xsl:preserve-space elements="foo"/>"#)).unwrap();
    assert_eq!(
        s.space_rules.entries,
        vec![("foo".to_string(), None, false)]
    );
    assert_eq!(s.space_rules.strip_all, 0);
}

#[test]
fn strip_space_star_sets_strip_all() {
    let s = compile(&strip_sheet(r#"<xsl:strip-space elements="*"/>"#)).unwrap();
    assert!(s.space_rules.entries.is_empty());
    assert_eq!(s.space_rules.strip_all, 1);
    assert!(s.space_rules.needs_space_handling());
}

#[test]
fn preserve_space_star_sets_strip_all_minus_one() {
    let s = compile(&strip_sheet(r#"<xsl:preserve-space elements="*"/>"#)).unwrap();
    assert_eq!(s.space_rules.strip_all, -1);
    assert!(s.space_rules.needs_space_handling());
}

#[test]
fn find_entry_by_name_reads_the_pair_as_bytes() {
    // The capi's host-document walk reads (name, URI) off libxml2's
    // mirrors, where a name need not be valid UTF-8; the pair is compared as
    // BYTES and a URI-bound key is a different key (imports.c:357-366).
    let s = compile(&strip_sheet(r#"<xsl:strip-space elements="foo"/>"#)).unwrap();
    assert_eq!(s.space_rules.find_entry_by_name(b"foo", None), Some(true));
    assert_eq!(s.space_rules.find_entry_by_name(b"bar", None), None);
    assert_eq!(
        s.space_rules.find_entry_by_name(b"foo", Some(b"urn:p")),
        None,
        "an unbound declaration does not reach a namespaced element"
    );
    let p = compile(&strip_sheet(r#"<xsl:strip-space elements="p:foo"/>"#)).unwrap();
    assert_eq!(
        p.space_rules.find_entry_by_name(b"foo", Some(b"urn:p")),
        Some(true)
    );
    // the "p:*" wildcard entry answers through the fallback (imports.c:362)
    let w = compile(&strip_sheet(r#"<xsl:strip-space elements="p:*"/>"#)).unwrap();
    assert_eq!(
        w.space_rules.find_entry_by_name(b"bar", Some(b"urn:p")),
        Some(true)
    );
    assert_eq!(w.space_rules.find_entry_by_name(b"bar", None), None);
}

#[test]
fn the_chain_helpers_gate_and_decide() {
    // The two chain helpers are what the capi's host walk asks
    // (imports.c:322/349); over a one-style chain they answer exactly what the
    // arena walk answers, and a stylesheet with no declaration closes the gate.
    let star = compile(&strip_sheet(r#"<xsl:strip-space elements="*"/>"#)).unwrap();
    let chain = star.import_chain();
    assert!(chain_needs_space_handling(&chain));
    assert!(chain_elem_space_stripped(&chain, b"anything", None));
    assert_eq!(chain.len(), 1);

    let bare = compile(&strip_sheet("")).unwrap();
    let chain = bare.import_chain();
    assert!(!chain_needs_space_handling(&chain));
    assert!(!chain_elem_space_stripped(&chain, b"anything", None));

    // `preserve-space elements="*"` OPENS the gate (strip_all != 0) but
    // preserves: imports.c:375-378.
    let keep = compile(&strip_sheet(r#"<xsl:preserve-space elements="*"/>"#)).unwrap();
    let chain = keep.import_chain();
    assert!(chain_needs_space_handling(&chain));
    assert!(!chain_elem_space_stripped(&chain, b"anything", None));
}

#[test]
fn strip_space_prefixed_resolves_uri() {
    let s = compile(&strip_sheet(r#"<xsl:strip-space elements="p:foo"/>"#)).unwrap();
    assert_eq!(
        s.space_rules.entries,
        vec![("foo".to_string(), Some("urn:p".to_string()), true)]
    );
}

#[test]
fn strip_space_star_prefixed_is_a_wildcard_entry() {
    // "p:*" is NOT the bare "*" (which sets stripAll); it is a ("*", URI)
    // entry that matches any element in that namespace via the fallback.
    let s = compile(&strip_sheet(r#"<xsl:strip-space elements="p:*"/>"#)).unwrap();
    assert_eq!(
        s.space_rules.entries,
        vec![("*".to_string(), Some("urn:p".to_string()), true)]
    );
    assert_eq!(s.space_rules.strip_all, 0);
}

#[test]
fn strip_space_unresolvable_prefix_is_skipped() {
    // probe F: an unresolvable prefix yields no entry (the element stays
    // preserved) and is NOT a compile error.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:strip-space elements="p:foo"/>
  <xsl:template match="/"/>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    assert!(s.space_rules.entries.is_empty());
    assert_eq!(s.space_rules.strip_all, 0);
}

#[test]
fn preserve_space_unbound_token_warns_and_bound_token_keys() {
    // The same arm serves `xsl:preserve-space` (xslt.c:1724), and a
    // BOUND token in the same list still keys normally.
    let (r, diags) = compile_with_diags(
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
                xmlns:p="urn:p">
  <xsl:preserve-space elements="p:keep zz:s"/>
  <xsl:template match="/"/>
</xsl:stylesheet>
"#,
    );
    assert!(r.is_ok());
    assert_eq!(
        compile_diag_lines(&diags),
        vec!["zz:s : no namespace bound to prefix zz".to_string()]
    );
    let s = r.unwrap();
    assert_eq!(
        s.space_rules.entries,
        vec![("keep".to_string(), Some("urn:p".to_string()), false)]
    );
}

#[test]
fn strip_space_missing_elements_attr_adds_nothing() {
    // probe 8: a missing @elements is a warning only — no entries, no
    // stripAll, so nothing is stripped.
    let s = compile(&strip_sheet("<xsl:strip-space/>")).unwrap();
    assert!(s.space_rules.entries.is_empty());
    assert_eq!(s.space_rules.strip_all, 0);
    assert!(!s.space_rules.needs_space_handling());
}

#[test]
fn strip_space_missing_elements_attr_records_its_pair() {
    // xslt.c:1696-1701: `xsltTransformError(NULL, style, cur, "xsltParseStylesheetStripSpace:
    // missing elements attribute\n")` then `warnings++` and RETURN, so the load SUCCEEDS. Probed:
    // the judge answers rc 0, `<out/>`, and the pair on stderr.
    let (r, diags) = compile_with_diags(&strip_sheet("<xsl:strip-space/>"));
    assert!(r.is_ok(), "a missing @elements is a WARNING only");
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 4 element strip-space".to_string(),
            "xsltParseStylesheetStripSpace: missing elements attribute".to_string(),
        ]
    );
    let s = r.unwrap();
    assert!(s.space_rules.entries.is_empty());
    assert_eq!(s.space_rules.strip_all, 0);
}

#[test]
fn preserve_space_missing_elements_attr_names_its_own_function() {
    // :1550-1555 — `xsl:preserve-space` runs the SAME arm but names
    // `xsltParseStylesheetPreserveSpace` (probed: whose second pair is that word).
    let (r, diags) = compile_with_diags(&strip_sheet("<xsl:preserve-space/>"));
    assert!(r.is_ok());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 4 element preserve-space".to_string(),
            "xsltParseStylesheetPreserveSpace: missing elements attribute".to_string(),
        ]
    );
    let s = r.unwrap();
    assert_eq!(s.space_rules.strip_all, 0);
}

#[test]
fn strip_space_empty_elements_attr_is_present_and_warns_nothing() {
    // `xmlGetNsProp` answers `""` for an EMPTY attribute, so the `NULL` arm never runs : stderr is
    // EMPTY.
    let (r, diags) = compile_with_diags(&strip_sheet(r#"<xsl:strip-space elements=""/>"#));
    assert!(r.is_ok());
    assert!(diags.is_empty(), "got: {diags:?}");
    let s = r.unwrap();
    assert!(s.space_rules.entries.is_empty());
    assert_eq!(s.space_rules.strip_all, 0);
}

#[test]
fn strip_space_text_child_is_fatal() {
    // xslt.c:1735/1596 → `xsltParseContentError` (xslt.c:120-135) → `errors++` → FATAL at
    // xslt.c:6715. Probed: the judge exits 5 with the pair.
    let (r, diags) = compile_with_diags(&strip_sheet(
        r#"  <xsl:strip-space elements="a">x</xsl:strip-space>"#,
    ));
    assert!(r.is_err(), "a child of strip-space is fatal");
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 4 element text".to_string(),
            "The element 'text' is not allowed at this position.".to_string(),
        ]
    );
}

#[test]
fn preserve_space_element_child_is_fatal() {
    // Probed: `<b/>` names the ELEMENT, and the context line is the child's own line/name.
    let (r, diags) = compile_with_diags(&strip_sheet(
        r#"  <xsl:preserve-space elements="a"><b/></xsl:preserve-space>"#,
    ));
    assert!(r.is_err());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            "compilation error: file style.xsl line 4 element b".to_string(),
            "The element 'b' is not allowed at this position.".to_string(),
        ]
    );
}

#[test]
fn strip_space_duplicate_first_wins() {
    // probes A/B: xmlHashAddEntry2 does not overwrite — the FIRST
    // declaration of a (name, URI) pair wins (strip added first here).
    let s = compile(&strip_sheet(
        r#"<xsl:strip-space elements="a"/><xsl:preserve-space elements="a"/>"#,
    ))
    .unwrap();
    assert_eq!(s.space_rules.entries[0], ("a".to_string(), None, true));
}

#[test]
fn strip_space_multiple_tokens() {
    let s = compile(&strip_sheet(r#"<xsl:strip-space elements="a  b"/>"#)).unwrap();
    assert_eq!(
        s.space_rules.entries,
        vec![("a".to_string(), None, true), ("b".to_string(), None, true),]
    );
}

#[test]
fn no_space_declaration_means_no_handling() {
    let s = compile(IDENT_XSL).unwrap();
    assert!(!s.space_rules.needs_space_handling());
    assert!(s.space_rules.entries.is_empty());
    assert_eq!(s.space_rules.strip_all, 0);
}

#[test]
fn an_xml_prefixed_key_name_uses_the_xml_namespace() {
    // xsltGetQNameURI's magical "xml:" case (xsltutils.c:874-881).
    let s = compile(&key_sheet(
        r#"  <xsl:key name="xml:k" match="i" use="@n"/>"#,
    ))
    .unwrap();
    assert_eq!(s.keys[0].name, "k");
    assert_eq!(
        s.keys[0].name_uri.as_deref(),
        Some("http://www.w3.org/XML/1998/namespace")
    );
}

#[test]
fn namespace_alias_fills_the_hash() {
    let s = compile(&alias_sheet(
        r#"  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="b"/>
  <xsl:template match="/"><x/></xsl:template>"#,
        " xmlns:a=\"urn:a\" xmlns:b=\"urn:b\"",
    ))
    .unwrap();
    assert_eq!(s.ns_aliases.get("urn:a"), Some(&Some("urn:b".to_string())));
    assert_eq!(s.ns_aliases.len(), 1);
    // A prefixed literal on both sides never touches defaultAlias.
    assert_eq!(s.default_alias, None);
}

#[test]
fn namespace_alias_first_declaration_wins() {
    // xmlHashAddEntry calls xmlHashUpdateInternal with update = 0
    // (hash.c:436-446): an existing key is left ALONE, so the first
    // declaration of a literal URI wins. Probe p18 (oracle keeps urn:b).
    let s = compile(&alias_sheet(
        r#"  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="b"/>
  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="c"/>
  <xsl:template match="/"><a:x/></xsl:template>"#,
        " xmlns:a=\"urn:a\" xmlns:b=\"urn:b\" xmlns:c=\"urn:c\"",
    ))
    .unwrap();
    assert_eq!(s.ns_aliases.len(), 1);
    assert_eq!(s.ns_aliases.get("urn:a"), Some(&Some("urn:b".to_string())));
}

#[test]
fn namespace_alias_skips_incomplete_and_unresolvable_declarations() {
    // namespaces.c:186-201 / 224-234: a missing attribute or an unbound
    // prefix only PRINTS (xsltTransformError with style != NULL does not
    // touch style->errors), so the load succeeds and no entry is made.
    let missing = compile(&alias_sheet(
        r#"  <xsl:namespace-alias result-prefix="xsl"/>
  <xsl:template match="/"><x/></xsl:template>"#,
        "",
    ))
    .unwrap();
    assert!(missing.ns_aliases.is_empty());
    let no_result = compile(&alias_sheet(
        r#"  <xsl:namespace-alias stylesheet-prefix="a"/>
  <xsl:template match="/"><x/></xsl:template>"#,
        " xmlns:a=\"urn:a\"",
    ))
    .unwrap();
    assert!(no_result.ns_aliases.is_empty());
    let unbound = compile(&alias_sheet(
        r#"  <xsl:namespace-alias stylesheet-prefix="zz" result-prefix="b"/>
  <xsl:template match="/"><x/></xsl:template>"#,
        " xmlns:b=\"urn:b\"",
    ))
    .unwrap();
    assert!(unbound.ns_aliases.is_empty());
    assert_eq!(unbound.default_alias, None);
}

#[test]
fn namespace_alias_to_default_without_a_default_ns_is_the_sentinel() {
    // namespaces.c:236-256: result-prefix="#default" with no default
    // namespace in scope stores UNDEFINED_DEFAULT_NS — here `None`.
    let s = compile(&alias_sheet(
        r##"  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="#default"/>
  <xsl:template match="/"><a:x/></xsl:template>"##,
        " xmlns:a=\"urn:a\"",
    ))
    .unwrap();
    assert_eq!(s.ns_aliases.get("urn:a"), Some(&None));
    assert_eq!(s.default_alias, None);
}

/// namespaces.c:204-207 RETURNs — `result-prefix` is NEVER read, so only the FIRST arm's pair
/// prints (probed: one pair, rc 0).
#[test]
fn a_namespace_alias_with_both_prefixes_missing_records_only_the_first() {
    let (r, diags) = compile_with_diags(&sheet_with(r#"  <xsl:namespace-alias/>"#));
    assert!(r.is_ok());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            ALIAS_CTX.to_string(),
            "namespace-alias: stylesheet-prefix attribute missing".to_string(),
        ]
    );
}

/// Both attributes are read BINDING-LESS (`xmlGetNsProp(..., NULL)`), so `o:stylesheet-prefix` does
/// NOT count and reads as missing (probed: rc 0).
#[test]
fn a_prefixed_namespace_alias_prefix_reads_as_missing() {
    let (r, diags) = compile_with_diags(&sheet_with_raw_top(
        " xmlns:o=\"urn:o\"",
        r#"  <xsl:namespace-alias o:stylesheet-prefix="nope" result-prefix="res" xmlns:res="urn:res"/>"#,
    ));
    assert!(r.is_ok());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            ALIAS_CTX.to_string(),
            "namespace-alias: stylesheet-prefix attribute missing".to_string(),
        ]
    );
}

/// `#default`/`#default` with NO default namespace in scope: the C answers NULL for the literal
/// (the defaultAlias path) and UNDEFINED_DEFAULT_NS for the target — NO warning
/// (namespaces.c:216-221, 239-244: silent, rc 0).
#[test]
fn a_default_namespace_alias_with_no_default_ns_records_nothing() {
    let (r, diags) = compile_with_diags(&sheet_with(
        r##"  <xsl:namespace-alias stylesheet-prefix="#default" result-prefix="#default"/>"##,
    ));
    assert!(r.is_ok());
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// p13: `stylesheet-prefix=""` with a DEFAULT namespace in scope —
/// libxml2's default declaration carries prefix NULL and
/// `xmlStrEqual(NULL, "")` is 0 (tree.c:5688), so the EMPTY prefix NEVER
/// resolves: the warning fires AND the declaration is skipped (the judge's
/// stdout keeps `xmlns="urn:def"`). `resolve_namespace` used to match our
/// default declaration (name "", parser.rs:2571-2572) and register the
/// alias — a STDOUT divergence, fixed by `alias_search_ns`.
#[test]
fn an_empty_namespace_alias_prefix_warns_and_registers_nothing() {
    let (r, diags) = compile_with_diags(&sheet_with_raw_top(
        " xmlns=\"urn:def\"",
        r#"  <xsl:namespace-alias stylesheet-prefix="" result-prefix="res" xmlns:res="urn:res"/>"#,
    ));
    assert!(r.is_ok());
    assert_eq!(
        compile_diag_lines(&diags),
        vec![
            ALIAS_CTX.to_string(),
            "namespace-alias: prefix  not bound to any namespace".to_string(),
        ]
    );
    let s = r.unwrap();
    assert!(s.ns_aliases.is_empty(), "the declaration must be skipped");
    assert!(s.default_alias.is_none());
}

/// p15: `stylesheet-prefix="xml"` — the IS_STR_XML shortcut (tree.c:5669-5675) answers the XML
/// declaration without any lookup: NO warning (probed: silent, rc 0).
#[test]
fn an_xml_namespace_alias_prefix_records_nothing() {
    let (r, diags) = compile_with_diags(&sheet_with(
        r#"  <xsl:namespace-alias stylesheet-prefix="xml" result-prefix="res" xmlns:res="urn:res"/>"#,
    ));
    assert!(r.is_ok());
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// A value bound to ANOTHER namespace matches neither read, so nothing is recorded and nothing is
/// escaped (probed: silent, rc 0).
#[test]
fn a_foreign_namespace_doe_attribute_records_nothing() {
    let (r, diags) = compile_with_diags(&tmpl_sheet_ns(
        r#"xmlns:o="urn:o""#,
        r#"<xsl:text o:disable-output-escaping="maybe">hi</xsl:text>"#,
    ));
    assert!(r.is_ok());
    assert!(diags.is_empty(), "got: {diags:?}");
}
