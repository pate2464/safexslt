//! Tests: copying 2.

use super::*;

#[test]
fn format_number_gathered_namespaces_do_not_reach_the_format() {
    // probe P25 — the stylesheet GATHERS `t` (xsltGatherNamespaces walks
    // every prefixed declaration, including the decimal-format's), but
    // `xmlSearchNs` at the instruction does not see it: the prefix is
    // unbound there and the transform FAILS. Reading the gathered table
    // instead would answer with the first `t:f` declaration.
    let xsl = sheet(
        r#"<xsl:decimal-format xmlns:t="urn:t1" name="t:f" decimal-separator="1"/>
  <xsl:template match="/"><r><xsl:value-of select="format-number(1.5,'0.0','t:f')"/></r></xsl:template>"#,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn the_libxslt_own_functions_print_no_table_line() {
    // The CONTROL, and the reason a blanket map would be wrong: libxslt's
    // OWN registered functions assign `ctxt->error` at every site
    // (functions.c:213/:377/:582/:728/:852/:947/:1013/:1064, extra.c:133),
    // so NONE of them prints.
    //
    // This promotes the sweep's four NAMED shapes into this table: the item's standing rule is that
    // `unparsed-arity`, `current-arity`, `generate-id-type` and `exsl-evaluate-arity` must stay
    // byte-identical, and until now only two of them were pinned here — `current(1)` by its own
    // test and `dyn:evaluate(1,2)` by
    // `dyn_evaluate_wrong_arity_logs_the_context_line_and_the_typo_message` (+
    // `own/b-dyn-arity`, which uses the probe's exact shape), while `generate-id(1)` had NO
    // pin at all (the C site is functions.c:727-731, runtime.rs:2626, and the only thing measuring
    // it was our probes, which the gate does not run). A probe script is not a regression guard, so
    // all four now answer an assertion here.
    for (select, expected) in [
        (
            "document()",
            "runtime error: element value-of\n\
                 document() : invalid number of args 0\n\
                 runtime error: element value-of\nXPath evaluation returned no result.",
        ),
        (
            "unparsed-entity-uri()",
            "unparsed-entity-uri() : expects one string arg\n\
                 runtime error: element value-of\nXPath evaluation returned no result.",
        ),
        // functions.c:1061-1065 — the arity line lands BEFORE the site's pair
        // and there is no table line above it.
        (
            "current(1)",
            "runtime error: element value-of\n\
                 current() : function uses no argument\n\
                 runtime error: element value-of\nXPath evaluation returned no result.",
        ),
        // functions.c:727-731 — a non-node-set arg is XPATH_INVALID_TYPE,
        // assigned DIRECTLY, so the TYPE line does NOT print either.
        (
            "generate-id(1)",
            "runtime error: element value-of\n\
                 generate-id() : invalid arg expecting a node-set\n\
                 runtime error: element value-of\nXPath evaluation returned no result.",
        ),
    ] {
        let xsl = sheet(&format!(
            r#"<xsl:template match="/"><out><xsl:value-of select="{select}"/></out></xsl:template>"#
        ));
        let text = reported_text(run(&xsl, "<doc/>").unwrap_err());
        assert_eq!(text, expected, "{select}");
        assert!(
            !text.contains("XPath error : "),
            "{select} must print no table line, got {text:?}"
        );
    }
}

// ------------------------------------------------------------------
// xsl:namespace-alias at the four literal-result sites.
// ------------------------------------------------------------------

#[test]
fn ns_alias_remaps_the_element_binding() {
    // The binding site (xsltGetNamespace, namespaces.c:616-669) remaps the
    // URI only — the PREFIX stays `a`. The binding declaration is created
    // by xsltShallowCopyElem, i.e. BEFORE the inherited declarations.
    let xsl = sheet_ns(
        r##"  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="b"/>
  <xsl:template match="/"><a:x/></xsl:template>"##,
        " xmlns:a=\"urn:a\" xmlns:b=\"urn:b\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<a:x xmlns:a=\"urn:b\" xmlns:b=\"urn:b\"/>\n");
}

#[test]
fn ns_alias_first_declaration_wins() {
    // hash.c:436-446 — xmlHashAddEntry leaves an existing key alone.
    let xsl = sheet_ns(
        r##"  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="b"/>
  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="c"/>
  <xsl:template match="/"><a:x/></xsl:template>"##,
        " xmlns:a=\"urn:a\" xmlns:b=\"urn:b\" xmlns:c=\"urn:c\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<a:x xmlns:a=\"urn:b\" xmlns:b=\"urn:b\" xmlns:c=\"urn:c\"/>\n"
    );
}

#[test]
fn ns_alias_to_undefined_default_drops_the_declaration() {
    // result-prefix="#default" with no default ns in scope stores
    // UNDEFINED_DEFAULT_NS: the inherited declaration is skipped
    // (transform.c:2950-2951) and the binding undeclares instead.
    let xsl = sheet_ns(
        r##"  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="#default"/>
  <xsl:template match="/"><a:x/></xsl:template>"##,
        " xmlns:a=\"urn:a\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<x/>\n");
}

#[test]
fn ns_alias_drops_an_unresolvable_attribute_and_the_rest() {
    // templates.c:744-745 `goto error` abandons the attribute loop, and
    // transform.c:2975 IGNORES the NULL return — the transform succeeds
    // with the attribute (and every later one) missing. The inherited
    // `xmlns:b` declaration is unaffected.
    let xsl = sheet_ns(
        r##"  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="#default"/>
  <xsl:template match="/"><x a:attr="w" b:attr="v"/></xsl:template>"##,
        " xmlns:a=\"urn:a\" xmlns:b=\"urn:b\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<x xmlns:b=\"urn:b\"/>\n");
}

#[test]
fn ns_alias_remaps_an_own_declaration() {
    // xsltCopyNamespaceList (namespaces.c:770-786) remaps the own
    // declaration's URI; the prefix is kept.
    let xsl = sheet_ns(
        r##"  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="b"/>
  <xsl:template match="/"><x xmlns:a="urn:a">t</x></xsl:template>"##,
        " xmlns:a=\"urn:a\" xmlns:b=\"urn:b\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<x xmlns:a=\"urn:b\" xmlns:b=\"urn:b\">t</x>\n");
}

#[test]
fn default_alias_binds_literal_result_elements() {
    // The compile-time rebinding (xslt.c:5035-5039) makes every unbound LRE
    // a `bb:`-prefixed element; the nested one reuses the parent's
    // declaration (xsltGetSpecialNamespace's ancestor search).
    let xsl = sheet_ns(
        r##"  <xsl:namespace-alias stylesheet-prefix="#default" result-prefix="bb"/>
  <xsl:template match="/"><root><child/></root></xsl:template>"##,
        " xmlns:bb=\"urn:bb\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<bb:root xmlns:bb=\"urn:bb\"><bb:child/></bb:root>\n"
    );
}

// ------------------------------------------------------------------
// The `copy->ns` re-fix (transform.c:2964-2969). After the
// inherited declarations are added, libxslt re-resolves the copy's
// CURRENT binding through the alias table using the RESULT href. A no-op
// for single aliases; observable for chained aliases and the #default
// sentinel. Each shape is mirrored by a case in tests/cases.
// ------------------------------------------------------------------

#[test]
fn re_fix_chained_alias_rebinds_the_prefix() {
    // a->b, b->c. The binding decl is xmlns:a="urn:b"; the inherited block
    // adds xmlns:b="urn:c" + xmlns:c="urn:c". The re-fix re-resolves href
    // urn:b -> alias urn:c -> prefix a occupied -> the href search finds the
    // inherited xmlns:b="urn:c" -> rebind to prefix b.
    let xsl = sheet_ns(
        r##"  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="b"/>
  <xsl:namespace-alias stylesheet-prefix="b" result-prefix="c"/>
  <xsl:template match="/"><a:foo/></xsl:template>"##,
        " xmlns:a=\"urn:a\" xmlns:b=\"urn:b\" xmlns:c=\"urn:c\"",
    );
    let out = run(&xsl, "<r><c>text</c></r>").unwrap();
    assert_eq!(
        ser(&out),
        "<b:foo xmlns:a=\"urn:b\" xmlns:b=\"urn:c\" xmlns:c=\"urn:c\"/>\n"
    );
}

#[test]
fn re_fix_chain_to_default_sentinel_unbinds() {
    // a->b, b->#default (no default ns in scope). The re-fix resolves the
    // binding's href urn:b -> UNDEFINED_DEFAULT_NS sentinel -> the undeclare
    // path, which always returns NULL -> the copy ends up UNBOUND (the
    // inherited decl xmlns:a="urn:b" stays, the element carries no prefix).
    let xsl = sheet_ns(
        r##"  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="b"/>
  <xsl:namespace-alias stylesheet-prefix="b" result-prefix="#default"/>
  <xsl:template match="/"><a:foo/></xsl:template>"##,
        " xmlns:a=\"urn:a\" xmlns:b=\"urn:b\"",
    );
    let out = run(&xsl, "<r><c>text</c></r>").unwrap();
    assert_eq!(ser(&out), "<foo xmlns:a=\"urn:b\"/>\n");
}

#[test]
fn re_fix_generates_a_new_prefix_when_the_href_search_misses() {
    // a->b, b->c, but prefix c is EXCLUDED (tokens are PREFIXES) and the LRE
    // declares xmlns:b="urn:z" (blocks the inherited b entry). The re-fix:
    // prefix a occupied (href urn:b != urn:c) and the href search for urn:c
    // misses -> declare_new_prefix generates a_1.
    let xsl = sheet_ns(
        r##"  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="b"/>
  <xsl:namespace-alias stylesheet-prefix="b" result-prefix="c"/>
  <xsl:template match="/"><a:foo xmlns:b="urn:z"/></xsl:template>"##,
        " xmlns:a=\"urn:a\" xmlns:b=\"urn:b\" xmlns:c=\"urn:c\" \
             exclude-result-prefixes=\"c\"",
    );
    let out = run(&xsl, "<r><c>text</c></r>").unwrap();
    assert_eq!(
        ser(&out),
        "<a_1:foo xmlns:b=\"urn:z\" xmlns:a=\"urn:b\" xmlns:a_1=\"urn:c\"/>\n"
    );
}

#[test]
fn re_fix_single_alias_is_a_noop() {
    // CONTROL: single alias a->b (no chain). The re-fix resolves href urn:b
    // -> no further alias -> the re-resolution re-finds the binding decl ->
    // a no-op.
    let xsl = sheet_ns(
        r##"  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="b"/>
  <xsl:template match="/"><a:foo/></xsl:template>"##,
        " xmlns:a=\"urn:a\" xmlns:b=\"urn:b\"",
    );
    let out = run(&xsl, "<r><c>text</c></r>").unwrap();
    assert_eq!(ser(&out), "<a:foo xmlns:a=\"urn:b\" xmlns:b=\"urn:b\"/>\n");
}

#[test]
fn re_fix_parent_path_shadows_the_prefix() {
    // Template "/" emits <out> (first level) then apply-templates to a
    // template whose LRE <a:foo/> is FIRST level with insert = the <out>
    // copy. The re-fix: prefix a in scope (<out>'s xmlns:a="urn:b", href
    // urn:b != urn:c), the copy has no attributes yet -> xmlNewNs shadows
    // the prefix on the inner element.
    let xsl = sheet_ns(
        r##"  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="b"/>
  <xsl:namespace-alias stylesheet-prefix="b" result-prefix="c"/>
  <xsl:template match="/"><out><xsl:apply-templates select="r/c"/></out></xsl:template>
  <xsl:template match="c"><a:foo/></xsl:template>"##,
        " xmlns:a=\"urn:a\" xmlns:b=\"urn:b\" xmlns:c=\"urn:c\"",
    );
    let out = run(&xsl, "<r><c>text</c></r>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:a=\"urn:b\" xmlns:b=\"urn:c\" xmlns:c=\"urn:c\">\
             <a:foo xmlns:a=\"urn:c\"/></out>\n"
    );
}

#[test]
fn re_fix_ancestor_hit_rebinds_the_prefix() {
    // Prefix a EXCLUDED from inheritance, so <out> carries only
    // xmlns:b="urn:c" + xmlns:c="urn:c". The inner <a:foo/> binding adds its
    // OWN xmlns:a="urn:b". The re-fix: prefix a occupied -> the href search
    // for urn:c walks UP and hits <out>'s xmlns:b="urn:c" -> rebind to b.
    let xsl = sheet_ns(
        r##"  <xsl:namespace-alias stylesheet-prefix="a" result-prefix="b"/>
  <xsl:namespace-alias stylesheet-prefix="b" result-prefix="c"/>
  <xsl:template match="/"><out><xsl:apply-templates select="r/c"/></out></xsl:template>
  <xsl:template match="c"><a:foo/></xsl:template>"##,
        " xmlns:a=\"urn:a\" xmlns:b=\"urn:b\" xmlns:c=\"urn:c\" \
             exclude-result-prefixes=\"a\"",
    );
    let out = run(&xsl, "<r><c>text</c></r>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:b=\"urn:c\" xmlns:c=\"urn:c\">\
             <b:foo xmlns:a=\"urn:b\"/></out>\n"
    );
}

#[test]
fn document_base_follows_an_xml_base_on_a_literal_result_ancestor() {
    // A4: an LRE between the instruction and the stylesheet root.
    let body = r#"<xsl:template match="/"><wrap xml:base="sub/"><xsl:copy-of select="document('data.xml')"/></wrap></xsl:template>"#;
    assert_eq!(
        doc_base_run("m214e-lre", "", body),
        "<wrap xml:base=\"sub/\"><data>SUB</data></wrap>\n"
    );
}

#[test]
fn the_default_rules_still_copy_text_when_the_state_is_ok() {
    // CONTROL on the guard's CONDITION: with `ctxt->state == XSLT_STATE_OK`
    // the walk runs and the text child is copied (:1937 → xsltCopyText). A
    // guard raised by ANY state would pass the test above and fail here.
    assert_eq!(default_walk(false), "text");
}

// ------------------------------------------------------------------
// The LRE namespace binding is the WHOLE xsltGetSpecialNamespace (namespaces.c:462-558), not "reuse
// the in-scope declaration for that prefix". A stylesheet's default declaration binds every
// unprefixed descendant, so an LRE inside `xsl:element/@namespace` is bound to the OUTER default ns
// and needs its own declaration when the href differs. Every expectation below was probed against
// the oracle (19 shapes).
// ------------------------------------------------------------------

#[test]
fn lre_under_a_different_default_ns_gets_its_own_declaration() {
    // Xalan namespace38: `<yyy/>` is bound to urn:xyz by the declaration on
    // `out`, foo is in urn:abc → a fresh xmlns="urn:xyz" on the copy.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out xmlns="urn:xyz"><xsl:element namespace="urn:abc" name="foo"><yyy/></xsl:element></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns=\"urn:xyz\"><foo xmlns=\"urn:abc\">\
             <yyy xmlns=\"urn:xyz\"/></foo></out>\n"
    );
}

#[test]
fn lre_under_a_plain_literal_parent_reuses_the_parent_declaration() {
    // The plain-LRE shape (no xsl:element): `<inner/>` is bound to urn:p by
    // `plain`'s own declaration and the fast path matches → no declaration.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out xmlns="urn:d"><plain xmlns="urn:p"><inner/></plain></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns=\"urn:d\"><plain xmlns=\"urn:p\"><inner/></plain></out>\n"
    );
}

#[test]
fn lre_attribute_in_the_xslt_namespace_is_skipped() {
    // templates.c:707-716 — an attribute whose namespace IS the XSLT
    // namespace is skipped entirely, so neither the declaration nor the
    // attribute reaches the result (the `xml` arm of the same `match`).
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out xsl:size="big" keep="y"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out keep=\"y\"/>\n");
}

#[test]
fn the_href_search_wins_over_a_generated_prefix() {
    // Condition 4 fails: the href IS in scope (under another prefix), so
    // xmlSearchNsByHref returns that declaration and NO prefix is
    // generated (probe d2 — the shape that proves the branch is not
    // over-broad).
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><foo xmlns:a="urn:test:a" xmlns:b="urn:test:b"><bar a:a="val-a"><xsl:attribute xmlns:a="urn:test:b" name="a:b">val-b</xsl:attribute></bar></foo></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<foo xmlns:a=\"urn:test:a\" xmlns:b=\"urn:test:b\"><bar \
             a:a=\"val-a\" b:b=\"val-b\"/></foo>\n"
    );
}

// --- The call-site prefix resolver ------------------------------

#[test]
fn site_ns_answers_only_from_the_call_site_scope() {
    // [`SiteNs`] answers from the instruction's in-scope list ONLY — the
    // innermost declaration wins, as `xmlGetNsList` orders it. libxslt's
    // `nsHash` fallback is dead in 1.1.45 (`xsltGatherNamespaces` runs
    // before `style->doc` is set, xslt.c:6616 vs :6664), so the gathered
    // table must NOT answer: probes p2b/p6 (the oracle FAILS where a
    // principal-only or sibling-only declaration is used) are locked by
    // `tests/cases/p2b-principal-decl-in-import/` and `p6-sibling-decl/`.
    let scope: NsScope = Arc::from(vec![
        ("p".to_string(), "urn:inner".to_string()),
        ("q".to_string(), "urn:q".to_string()),
    ]);
    let ns = SiteNs {
        scope: Some(scope),
        sink: None,
    };
    assert_eq!(ns.lookup("p"), Some("urn:inner"), "the innermost wins");
    assert_eq!(ns.lookup("q"), Some("urn:q"));
    assert_eq!(ns.lookup("z"), None, "the gathered table must not answer");
    // No scope installed: NOTHING answers — libxslt's `xmlGetNsList` of a
    // node with no declarations is an empty list, not the gathered table.
    let bare = SiteNs {
        scope: None,
        sink: None,
    };
    assert_eq!(bare.lookup("p"), None);
    assert_eq!(bare.lookup("z"), None);
}

/// preproc.c:1188-1191 — `xsl:copy-of`.
#[test]
fn engine_start_copy_of_prints_the_block_then_the_pair() {
    let xsl =
        sheet(r#"  <xsl:template match="/"><out><xsl:copy-of select="a b"/></out></xsl:template>"#);
    assert_eq!(
        engine_error_text(&xsl),
        "XPath error : Invalid expression\na b\n  ^\n\
             compilation error: element copy-of\n\
             xsl:copy-of : could not compile select expression 'a b'"
    );
}

// ------------------------------------------------------------------
// An INCLUDED literal-result root's implicit template is
// walked at the `xsl:include` element's position.
//
// `xsltParseStylesheetInclude` (imports.c:265) runs `xsltParseStylesheetProcess`, which takes the
// literal_result branch (xslt.c:6519-6544) and builds the `match="/"` template DIRECTLY there — so
// its payload belongs at the include. The include's OWN `top_level` is empty, so
// `splice_include_top_level` used to contribute nothing and the spine-miss fallback printed the
// body AFTER the principal's whole top level. The fold now pushes a
// `TopLevelKind::LiteralResultTemplate` entry for the included document's node. Probed, `q04`.
// ------------------------------------------------------------------

/// Probe q02 — the included literal-result root's body prints BETWEEN the
/// principal's two templates, in the include's position.
#[test]
fn engine_start_prints_an_included_literal_root_at_the_include_position() {
    let dir = doc_scratch(
        "m216cz3bf25b-lre",
        &[
            (
                "inc.xsl",
                r#"<?xml version="1.0"?>
<out xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xsl:version="1.0"><xsl:value-of select="a b"/></out>
"#,
            ),
            (
                "style.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="//a"><p1><xsl:value-of select="a b"/></p1></xsl:template>
  <xsl:include href="inc.xsl"/>
  <xsl:template match="//b"><p2><xsl:value-of select="a b"/></p2></xsl:template>
</xsl:stylesheet>
"#,
            ),
        ],
    );
    let lines = context_lines(&engine_error_in(&dir));
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[0].contains("style.xsl"), "{}", lines[0]);
    // The middle one is the included file's — the stamp on the
    // folded template's `owner_url` names it.
    assert!(
        lines[1].contains("inc.xsl") && lines[1].ends_with("element value-of"),
        "{}",
        lines[1]
    );
    assert!(lines[2].contains("style.xsl"), "{}", lines[2]);
}

/// Probe q04 — a literal-result root reached through TWO includes prints at
/// the INNER include's position: `splice_include_top_level` recurses into the
/// intermediate file's own `xsl:include` entry.
#[test]
fn engine_start_prints_a_nested_included_literal_root_at_its_position() {
    let dir = doc_scratch(
        "m216cz3bf25b-lre-nested",
        &[
            (
                "deep.xsl",
                r#"<?xml version="1.0"?>
<out xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xsl:version="1.0"><xsl:value-of select="a b"/></out>
"#,
            ),
            (
                "mid.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:include href="deep.xsl"/>
</xsl:stylesheet>
"#,
            ),
            (
                "style.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="//a"><p1><xsl:value-of select="a b"/></p1></xsl:template>
  <xsl:include href="mid.xsl"/>
  <xsl:template match="//b"><p2><xsl:value-of select="a b"/></p2></xsl:template>
</xsl:stylesheet>
"#,
            ),
        ],
    );
    let lines = context_lines(&engine_error_in(&dir));
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[0].contains("style.xsl"), "{}", lines[0]);
    assert!(
        lines[1].contains("deep.xsl") && lines[1].ends_with("element value-of"),
        "{}",
        lines[1]
    );
    assert!(lines[2].contains("style.xsl"), "{}", lines[2]);
}

/// The spine entry is a `LiteralResultTemplate`, NOT a
/// `Template`: the fold's `elem` is the included document's NODE, so
/// everything that reads `xsl:` attributes off a top-level TEMPLATE node (the
/// alias pass, `Stylesheet::templates()`) must not see it. The body's own
/// payload still names the included file.
#[test]
fn the_include_fold_marks_an_included_literal_root_as_not_a_template() {
    let dir = doc_scratch(
        "m216cz3bf25b-spine",
        &[
            (
                "inc.xsl",
                r#"<?xml version="1.0"?>
<out xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xsl:version="1.0"><o/></out>
"#,
            ),
            (
                "style.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="//a"><p1><o/></p1></xsl:template>
  <xsl:include href="inc.xsl"/>
  <xsl:template match="//b"><p2><o/></p2></xsl:template>
</xsl:stylesheet>
"#,
            ),
        ],
    );
    let base = dir.join("style.xsl").to_string_lossy().into_owned();
    let bytes = std::fs::read(dir.join("style.xsl")).unwrap();
    let doc =
        crate::parse::parse_at(&bytes, Some(&base), crate::parse::XSLT_PARSE_OPTIONS).unwrap();
    let style = Stylesheet::compile_at(doc, Some(&base)).unwrap();
    // Exactly ONE literal-result spine entry, sitting between the principal's
    // two templates (the include's position).
    let lre: Vec<&(TopLevelKind, NodeId)> = style
        .top_level
        .iter()
        .filter(|&&(k, _)| k == TopLevelKind::LiteralResultTemplate)
        .collect();
    assert_eq!(lre.len(), 1, "{:?}", style.top_level);
    let kinds: Vec<TopLevelKind> = style
        .top_level
        .iter()
        .filter(|&&(k, _)| {
            matches!(
                k,
                TopLevelKind::Template | TopLevelKind::LiteralResultTemplate
            )
        })
        .map(|&(k, _)| k)
        .collect();
    assert_eq!(
        kinds,
        vec![
            TopLevelKind::Template,
            TopLevelKind::LiteralResultTemplate,
            TopLevelKind::Template
        ],
        "{:?}",
        style.top_level
    );
    // `templates()` still lists only the two real `xsl:template` elements.
    assert_eq!(style.templates().count(), 2, "{:?}", style.top_level);
    // The folded template itself IS registered, with the include's URL.
    let folded = style
        .registry
        .templates
        .iter()
        .find(|t| t.elem == lre[0].1)
        .unwrap_or_else(|| panic!("no folded template for {:?}", lre[0].1));
    assert!(
        folded
            .owner_url
            .as_deref()
            .is_some_and(|u| u.ends_with("inc.xsl")),
        "{:?}",
        folded.owner_url
    );
}

#[test]
fn the_context_window_runs_past_the_gt_on_the_same_line() {
    // in-same-line: `<doc/>` follows the `>` on the same line, so the window
    // is the whole line and the caret still sits just past the `>` (col 36).
    let s = "<?xml version=\"1.0\"?>\n<!DOCTYPE doc SYSTEM \"nope-ext.dtd\"> <doc/>\n";
    assert_eq!(
        ctx(s),
        (
            "<!DOCTYPE doc SYSTEM \"nope-ext.dtd\"> <doc/>".to_string(),
            format!("{}^", " ".repeat(36))
        )
    );
}

/// `--huge` allows any depth: reading, stripping, copying and writing must not need more stack
/// for a deeper document.
#[test]
fn a_very_deep_document_needs_little_stack() {
    const DEPTH: usize = 50_000;
    let work = || {
        let xml = format!("{}x{}", "<a> ".repeat(DEPTH), "</a>".repeat(DEPTH));
        let options = crate::parse::ParseOptions {
            huge: true,
            ..crate::parse::XSLT_PARSE_OPTIONS
        };
        let mut doc = crate::parse::parse_at(xml.as_bytes(), None, options).unwrap();
        let style = compile(&sheet(
            r#"<xsl:strip-space elements="*"/><xsl:template match="/"><xsl:copy-of select="."/></xsl:template>"#,
        ));
        let out = apply_stylesheet(&style, &mut doc, &[]).unwrap();
        let tags = DEPTH * "<a></a>".len();
        for public in [None, Some("-//W3C//DTD XHTML 1.0 Strict//EN")] {
            let options = crate::serialize::SaveOptions {
                omit_xml_declaration: true,
                doctype_public: public.map(str::to_string),
                doctype_system: public.map(str::to_string),
                ..Default::default()
            };
            let written = crate::serialize::serialize_document(&out, &options);
            assert!(written.len() > tags, "{public:?}");
        }
        let options = crate::serialize::HtmlSaveOptions {
            doctype: None,
            format: true,
        };
        let html = crate::serialize::serialize_html(&out, &options);
        assert_eq!(html.len(), tags + " x\n".len());
    };
    let thread = std::thread::Builder::new().stack_size(1024 * 1024);
    thread.spawn(work).unwrap().join().unwrap();
}
