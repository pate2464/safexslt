//! Tests: result nodes.

use super::*;

#[test]
fn attribute_default_rule_copies_values() {
    let xsl =
        sheet(r#"  <xsl:template match="/"><xsl:apply-templates select="doc/@*"/></xsl:template>"#);
    let out = run(&xsl, r#"<doc x="v"/>"#).unwrap();
    assert_eq!(text_of(&out), "v");
}

#[test]
fn a_text_first_constructor_names_the_node_text() {
    // libxml2 NAMES a text node "text" (`xmlStringText`), so the judge answers `element text` where
    // our tree leaves the name empty (`probe2.py` s3-seq-msg — an `xsl:message` body, whose content
    // IS a sequence constructor).
    let e = stopped_at_depth(
        r#"  <xsl:template match="/">T<xsl:apply-templates select="."/></xsl:template>"#,
        3,
    );
    assert!(
        e.to_string().starts_with("runtime error: element text\n"),
        "{e}"
    );
}

#[test]
fn the_preprocessor_hides_a_comment_first_constructor() {
    // libxslt unlinks the comments and the ignorable blanks from a template body while parsing
    // (compile.rs `preprocess_element`), so the first node the guard sees is the instruction AFTER
    // the comment — exactly what the judge answers.
    let e = stopped_at_depth(
        r#"  <xsl:template match="/"><!--c--><xsl:apply-templates select="."/></xsl:template>"#,
        3,
    );
    assert!(
        e.to_string()
            .starts_with("runtime error: element apply-templates\n"),
        "{e}"
    );
}

#[test]
fn element_static_name() {
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><xsl:element name="foo"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<foo/>\n");
}

#[test]
fn element_xml_prefix_is_skipped() {
    // e8/e9/s2: a STATIC name whose prefix's first 3 bytes are case-
    // insensitively "xml" (xml/xmlns/XML/xmlfoo) emits nothing (has_name=0);
    // the siblings still land correctly (the insert point is untouched).
    for name in ["xml:foo", "xmlns:foo", "XML:foo", "xmlfoo:bar"] {
        let xsl = sheet_ns(
            &format!(
                r#"<xsl:template match="/"><a/><xsl:element name="{name}" namespace="urn:x"/><b/></xsl:template>"#
            ),
            "",
        );
        let out = run(&xsl, "<doc/>").unwrap();
        assert_eq!(ser(&out), "<a/><b/>\n", "name={name:?}");
    }
}

#[test]
fn element_short_xml_like_prefix_is_not_skipped() {
    // probe4: "xm"/"x" are NOT skipped (fewer than 3 bytes, or the 3rd
    // differs) — they emit with their namespace.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><xsl:element name="xm:foo" namespace="urn:x"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<xm:foo xmlns:xm=\"urn:x\"/>\n");
}

#[test]
fn element_dynamic_name_is_never_skipped() {
    // probe4 dy-xml: a DYNAMIC "xml:foo" is split at RUNTIME, so the
    // compile-time skip never applies → <foo xmlns="urn:x"/> (the xml
    // prefix is stripped because namespace="urn:x" is set).
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><xsl:variable name="v">xml:foo</xsl:variable><xsl:element name="{$v}" namespace="urn:x"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<foo xmlns=\"urn:x\"/>\n");
}

#[test]
fn element_dynamic_name_from_name_function() {
    // e23/bug-35: name="{name()}" → the context node's local name.
    let xsl = sheet_ns(
        r#"<xsl:template match="c"><xsl:element name="{name()}"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<r><c/></r>").unwrap();
    assert_eq!(ser(&out), "<c/>\n");
}

#[test]
fn element_bound_prefix() {
    // e11: p:foo with p declared on the stylesheet root.
    let xsl = sheet(r#"<xsl:template match="/"><xsl:element name="p:foo"/></xsl:template>"#);
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<p:foo xmlns:p=\"urn:p\"/>\n");
}

#[test]
fn element_dynamic_bound_prefix() {
    // e14: a dynamic name with a declared prefix.
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:variable name="v">p:foo</xsl:variable><xsl:element name="{$v}"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<p:foo xmlns:p=\"urn:p\"/>\n");
}

#[test]
fn element_undeclare_default_ns() {
    // e19: namespace="" with a parent carrying a default ns → xmlns="".
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><root xmlns="urn:d"><xsl:element name="foo" namespace=""/></root></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<root xmlns=\"urn:d\"><foo xmlns=\"\"/></root>\n"
    );
}

#[test]
fn element_nested_with_children() {
    // e22: nested xsl:element + a text child.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><xsl:element name="foo">text<xsl:element name="bar"/></xsl:element></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<foo>text<bar/></foo>\n");
}

#[test]
fn element_sibling_order_and_insert_restore() {
    // r9: an xsl:element between LREs keeps order — the insert point is
    // restored so the following sibling lands at the right place.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><a/><xsl:element name="b"/><c/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<a/><b/><c/>\n");
}

#[test]
fn element_inherits_stylesheet_default_ns() {
    // e16: the stylesheet default ns + an unprefixed name, no @namespace.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><xsl:element name="foo"/></xsl:template>"#,
        " xmlns=\"urn:default\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<foo xmlns=\"urn:default\"/>\n");
}

#[test]
fn the_principal_set_merges_every_style_below_it() {
    // CONTROL: owner 0 already scanned the whole chain (its "subtree" WAS
    // chain.len()); the fix must keep that shape and order.
    let dir = attr_scratch("attr-principal-whole-chain");
    std::fs::write(
            dir.join("a.xsl"),
            sheet(r#"  <xsl:attribute-set name="s"><xsl:attribute name="p1">P</xsl:attribute></xsl:attribute-set>"#),
        )
        .unwrap();
    std::fs::write(
            dir.join("b.xsl"),
            sheet(r#"  <xsl:attribute-set name="s"><xsl:attribute name="p2">Q</xsl:attribute></xsl:attribute-set>"#),
        )
        .unwrap();
    std::fs::write(
            dir.join("style.xsl"),
            import_sheet(
                &["a.xsl", "b.xsl"],
                r#"  <xsl:attribute-set name="s"><xsl:attribute name="t1">T</xsl:attribute></xsl:attribute-set>
  <xsl:template match="/"><e xsl:use-attribute-sets="s"/></xsl:template>"#,
            ),
        )
        .unwrap();
    let out = run_attr_scratch(&dir, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<e t1=\"T\" p2=\"Q\" p1=\"P\"/>\n");
}

// --- Literal result elements ---------------------------------

#[test]
fn lre_copies_attributes_and_text() {
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out a="1" b="2">text</out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out a=\"1\" b=\"2\">text</out>\n");
}

#[test]
fn lre_empty_element() {
    let xsl = sheet_ns(r#"  <xsl:template match="/"><out/></xsl:template>"#, "");
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out/>\n");
}

#[test]
fn lre_nested_elements() {
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><a><b>deep</b></a></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<a><b>deep</b></a>\n");
}

// ------------------------------------------------------------------
// The HOST-EXTENSION LOOKUP hook: `element-available()` answers
// through `xsltExtElementLookup` (functions.c:983), the SAME lookup the
// dispatch runs, so the miss arm consults [`HostExtLookupHook`].
// ------------------------------------------------------------------

#[test]
fn element_available_consults_the_host_lookup_hook_on_its_miss_arm() {
    // A name the NATIVE registry misses goes to the hook: `e:wrap` is there
    // → true, `e:nope` is not → false. The XSLT-instruction arm answers from
    // transform.c:6396's table WITHOUT consulting the hook, and the URI rides
    // as the prefix's binding (functions.c:968-981).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><r><xsl:value-of select="element-available('e:wrap')"/><xsl:text>|</xsl:text><xsl:value-of select="element-available('e:nope')"/><xsl:text>|</xsl:text><xsl:value-of select="element-available('xsl:if')"/></r></xsl:template>"#,
        r#" xmlns:e="urn:elk""#,
    );
    let style = compile(&xsl);
    let doc = src("<doc/>");
    let mut ctx = TransformContext::new(&style, &doc).unwrap();
    let seen: Arc<std::sync::Mutex<Vec<(String, String)>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen_hook = Arc::clone(&seen);
    let hook: HostExtLookupHook = Arc::new(move |name: &str, uri: &str| {
        seen_hook
            .lock()
            .unwrap()
            .push((name.to_string(), uri.to_string()));
        name == "wrap"
    });
    ctx.host_ext_lookup = Some(hook);
    ctx.run().unwrap();
    assert_eq!(text_of(&ctx.output.borrow()), "true|false|true");
    assert_eq!(
        seen.lock().unwrap().as_slice(),
        &[
            ("wrap".to_string(), "urn:elk".to_string()),
            ("nope".to_string(), "urn:elk".to_string())
        ],
        "the XSLT arm never reaches the hook"
    );
}

#[test]
fn element_available_without_the_hook_keeps_the_native_road() {
    // `None` (every CLI/library run) — the native EXSLT table answers and an
    // unknown name is false, exactly as before (extensions.c:1710-1711: a NULL
    // URI is NULL, so an unprefixed name never reaches a registry either).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><r><xsl:value-of select="element-available('d:debug')"/><xsl:text>|</xsl:text><xsl:value-of select="element-available('nope')"/></r></xsl:template>"#,
        r#" xmlns:d="http://xmlsoft.org/XSLT/namespace""#,
    );
    let style = compile(&xsl);
    let doc = src("<doc/>");
    let ctx = TransformContext::new(&style, &doc).unwrap();
    ctx.run().unwrap();
    assert_eq!(text_of(&ctx.output.borrow()), "true|false");
}

#[test]
fn unprefixed_element_matches_the_default_token() {
    // probe T: an unprefixed element compares against "#default"
    // regardless of which URI its default-ns binding carries → extension.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><f xmlns="urn:shadow"/></xsl:template>"#,
        " xmlns=\"urn:d\" extension-element-prefixes=\"#default\"",
    );
    assert!(matches!(run(&xsl, "<doc/>"), Err(Error::Runtime(_))));
}

#[test]
fn unknown_xsl_element_fallback_can_nest_instructions() {
    // The fallback's children run through the FULL sequence constructor, so
    // a known instruction inside the fallback works (xsl:text moved at
    // compile time, xsl:value-of evaluated).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><r><xsl:bogus><xsl:fallback><xsl:text>T</xsl:text><xsl:value-of select="'V'"/></xsl:fallback></xsl:bogus></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r>TV</r>\n");
}

#[test]
fn unknown_xsl_element_top_level_is_still_rejected() {
    // An unknown xsl element at the TOP level is a different path
    // (xslt.c:6246 errors++ unless forwards_compatible) — it never reaches
    // the runtime fallback dispatch. compile.rs rejects it.
    let xsl = sheet_ns(r#"  <xsl:bogus/>"#, "");
    let doc = parse(xsl.as_bytes()).unwrap();
    assert!(Stylesheet::compile(doc).is_err());
}

// ------------------------------------------------------------------
// Module registry — debug element + node-set function. Every expected output below was probed
// against the oracle.
// ------------------------------------------------------------------

#[test]
fn debug_element_produces_no_output() {
    // probe 1 (namespaces/extra2 shape): marked debug → the module runs,
    // produces NO result nodes → empty result (zero bytes).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><libxml:debug/></xsl:template>"#,
        " xmlns=\"http://www.w3.org/TR/xhtml1/strict\" xmlns:libxml=\"http://xmlsoft.org/XSLT/namespace\" extension-element-prefixes=\"libxml\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert!(ser(&out).is_empty());
}

#[test]
fn debug_element_nested_in_lre_runs() {
    // probe 11: the extension arm fires at ANY depth → `<r/>`.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><r><libxml:debug/></r></xsl:template>"#,
        " xmlns:libxml=\"http://xmlsoft.org/XSLT/namespace\" extension-element-prefixes=\"libxml\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r/>\n");
}

#[test]
fn node_set_function_passes_node_sets_through() {
    // probe 6: a node-set argument is unchanged.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="count(xt:node-set(//a))"/></out></xsl:template>"#,
        " xmlns:xt=\"http://www.jclark.com/xt\"",
    );
    let out = run(&xsl, "<doc><a>1</a><a>2</a></doc>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:xt=\"http://www.jclark.com/xt\">2</out>\n"
    );
}

#[test]
fn node_set_function_rejects_wrong_arity() {
    // probes 7/12: XPATH_INVALID_ARITY → the transform fails.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="xt:node-set()"/></out></xsl:template>"#,
        " xmlns:xt=\"http://www.jclark.com/xt\"",
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn replace_rejects_wrong_arity() {
    // strings.c:606-609 — `xmlXPathSetArityError`, the bare marker; the oracle fails BOTH runs with
    // "Invalid number of arguments".
    for body in ["str:replace('a','b')", "str:replace('a','b','c','d')"] {
        let xsl = sheet_ns(
            &format!(
                r#"  <xsl:template match="/"><out><xsl:value-of select="{body}"/></out></xsl:template>"#
            ),
            STR,
        );
        assert!(
            run(&xsl, "<doc/>").is_err(),
            "expected a failure for {body}"
        );
    }
}

#[test]
fn a_nomkdir_refusal_skips_the_element_and_creates_no_directory() {
    // `--nomkdir` forbids CREATE_DIRECTORY only (:637-640): a name whose
    // directory is MISSING is refused (security.c:315-325, "Directory
    // creation for %s refused" — the WHOLE name, probed), an EXISTING one
    // goes through (:310-312).
    let dir = std::path::Path::new("../../target/sec-ut-nomkdir");
    let _guard = DirGuard(dir.to_path_buf());
    std::fs::create_dir_all(dir).unwrap();
    let missing = "../../target/sec-ut-nomkdir/sub/out.xml";
    let sec = SecurityPrefs {
        create_dir: crate::parse::parser::SecCheck::Forbid,
        ..SecurityPrefs::default()
    };
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{missing}"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    let err = run_sec(&xsl, "<doc/>", &sec).unwrap_err();
    assert!(err.verbatim().contains("write rights for"), "{err:?}");
    assert!(
        !dir.join("sub").exists(),
        "the refused directory must NOT be created"
    );
    // The SAME block over a directory that EXISTS is allowed: the
    // CREATE_DIRECTORY check only fires for a missing one (:311-312).
    let kept = "../../target/sec-ut-nomkdir/out.xml";
    let _guard2 = FileGuard(kept.to_string());
    let xsl2 = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><xt:document href="{kept}"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    run_sec(&xsl2, "<doc/>", &sec).unwrap();
    assert!(std::path::Path::new(&kept).is_file());
}

// ------------------------------------------------------------------
// cdata-section-elements (transform.c:909-928 / 1015-1060).
// ------------------------------------------------------------------

#[test]
fn cdata_section_elements_wrap_copied_text() {
    // Literal text + value-of into `out` merge into ONE CDATA node
    // (xsltAddTextString, :923-926 / :1037-1045); the `]]>` run inside
    // the content splits the dump (xmlsave.c).
    let xsl = sheet(
        r#"<xsl:output cdata-section-elements="out"/><xsl:template match="/"><result><out>a &amp;&amp; b<xsl:value-of select="doc/@t"/>]]&gt;c</out></result></xsl:template>"#,
    );
    let out = run(&xsl, "<doc t=\"X&lt;Y\"/>").unwrap();
    assert_eq!(
        ser(&out),
        "<result xmlns:p=\"urn:p\"><out><![CDATA[a && bX<Y]]]]><![CDATA[>c]]></out></result>\n"
    );
}

#[test]
fn cdata_section_empty_value_of_makes_no_node() {
    // xsltValueOf guards `if (value[0] != 0)` (:4562) — an empty select
    // pushes NOTHING, so `out` stays childless (NOT `<![CDATA[]>`; only
    // the unconditional callers like xsl:number can make empty CDATA).
    let xsl = sheet(
        r#"<xsl:output cdata-section-elements="out"/><xsl:template match="/"><out><xsl:value-of select="doc/@missing"/></out></xsl:template>"#,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out xmlns:p=\"urn:p\"/>\n");
}

#[test]
fn avt_href_absolute_steps_see_the_input_tree() {
    // probe c4/d4/d8 — an absolute step resolves against the INPUT tree.
    let path = tmp_path("qx");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xt:document href="../../target/extdoc-ut-{//doc/@a}x.xml">d</xt:document></r></xsl:template>"#,
        XT,
    );
    run(&xsl, "<doc a=\"q\"/>").unwrap();
    assert!(read_path(&path).starts_with("<?xml"));
}

#[test]
fn avt_href_context_node_is_the_document_root_for_a_root_template() {
    // probe c6/d1/d2 — a template matching "/" runs with the DOCUMENT node
    // as its context node (XSLT 1.0: "/" selects the root node), so `@a`
    // and `name()` are empty and `count(.)` is 1.
    let path = tmp_path("x");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xt:document href="../../target/extdoc-ut-{name()}x.xml">d</xt:document></r></xsl:template>"#,
        XT,
    );
    run(&xsl, "<doc a=\"q\"/>").unwrap();
    assert!(read_path(&path).starts_with("<?xml"));
}

#[test]
fn avt_href_context_node_is_the_current_node_when_applying() {
    // probe d7 — under xsl:apply-templates the AVT context node is the node
    // being processed (the C's ctxt->node, templates.c:149), so `name()` is
    // "c" and not the root template's document node.
    let path = tmp_path("cn");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><xsl:apply-templates select="//c"/></xsl:template><xsl:template match="c"><xt:document href="../../target/extdoc-ut-{name()}n.xml">d</xt:document></xsl:template>"#,
        XT,
    );
    run(&xsl, "<r><c/></r>").unwrap();
    assert!(read_path(&path).starts_with("<?xml"));
}

#[test]
fn avt_href_empty_expression_result_keeps_the_surrounding_text() {
    // probe b1/b7 — an expression whose string value is "" still makes the
    // accumulator non-NULL (xmlStrcat has no empty guard), so the literal
    // text around it survives.
    let path = tmp_path("");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xt:document href="../../target/extdoc-ut-{//nope}.xml">d</xt:document></r></xsl:template>"#,
        XT,
    );
    run(&xsl, "<doc/>").unwrap();
    assert!(read_path(&path).starts_with("<?xml"));
}

#[test]
fn lre_descends_into_instructions() {
    // A value-of inside the LRE is evaluated in the template's context
    // (the descend/insert mechanics, transform.c:2984-2990).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:value-of select="doc/a"/></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc><a>hi</a></doc>").unwrap();
    assert_eq!(ser(&out), "<out>hi</out>\n");
}

#[test]
fn prefixed_mode_attribute_name_matches() {
    // xsltGetCNsProp (xsltutils.c:105-106): an attribute BOUND to the
    // XSLT namespace matches too — `xsl:mode="m"` (prefixed attribute
    // name) is equivalent to the binding-less `mode="m"` used by the
    // other tests. compile.rs's plain_attr (xmlGetNsProp semantics,
    // binding-less only) would miss the prefixed form.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:apply-templates select="doc/foo" xsl:mode="m"/></xsl:template>
  <xsl:template match="foo" mode="m">M</xsl:template>"#,
    );
    let out = run(&xsl, "<doc><foo/></doc>").unwrap();
    assert_eq!(text_of(&out), "M");
}

// --- xsl:value-of -----------------------------------------------

#[test]
fn value_of_outputs_node_string_value() {
    let xsl = sheet(r#"<xsl:template match="/"><xsl:value-of select="doc/foo"/></xsl:template>"#);
    let out = run(&xsl, "<doc><foo>bar</foo></doc>").unwrap();
    assert_eq!(text_of(&out), "bar");
}

#[test]
fn value_of_outputs_scalar_results() {
    // A number result → format_number; a string result → verbatim.
    let xsl = sheet(r#"<xsl:template match="/"><xsl:value-of select="42"/>|</xsl:template>"#);
    // The literal "|" text is copied; the value-of adds "42" before it.
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "42|");
    let xsl2 = sheet(r#"<xsl:template match="/"><xsl:value-of select="'hi'"/></xsl:template>"#);
    let out2 = run(&xsl2, "<doc/>").unwrap();
    assert_eq!(text_of(&out2), "hi");
}

#[test]
fn value_of_empty_node_set_outputs_nothing() {
    // :4562 — value[0] == 0 → nothing is copied.
    let xsl = sheet(r#"<xsl:template match="/"><xsl:value-of select="doc/zzz"/></xsl:template>"#);
    let out = run(&xsl, "<doc><a>x</a></doc>").unwrap();
    assert_eq!(text_of(&out), "");
}

#[test]
fn value_of_takes_document_order_first_node() {
    // A multi-node result casts to the FIRST node's string-value (the
    // evaluator's sort put them in document order).
    let xsl = sheet(r#"<xsl:template match="/"><xsl:value-of select="doc/a"/></xsl:template>"#);
    let out = run(&xsl, "<doc><a>first</a><a>second</a></doc>").unwrap();
    assert_eq!(text_of(&out), "first");
}

#[test]
fn value_of_uses_the_context_node() {
    // apply-templates reaches match="foo"; the template's value-of "." is
    // the context node (foo), whose string-value is copied.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:apply-templates select="doc/foo"/></xsl:template>
  <xsl:template match="foo"><xsl:value-of select="."/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc><foo>bar</foo></doc>").unwrap();
    assert_eq!(text_of(&out), "bar");
}

#[test]
fn value_of_missing_select_is_rejected() {
    // xsltValueOfComp :1242-1246 — @select absent → style->errors++ → the
    // load fails (reproduced at engine start).
    let xsl = sheet(r#"<xsl:template match="/"><xsl:value-of/></xsl:template>"#);
    assert!(matches!(
        TransformContext::new(&compile(&xsl), &src("<doc/>")),
        Err(Error::Stylesheet(_))
    ));
}

#[test]
fn value_of_bad_select_is_rejected_at_engine_start() {
    // :1248-1253 — a bad expression → style->errors++ → the load fails.
    let xsl = sheet(r#"<xsl:template match="/"><xsl:value-of select="1+"/></xsl:template>"#);
    assert!(matches!(
        TransformContext::new(&compile(&xsl), &src("<doc/>")),
        Err(Error::Stylesheet(_))
    ));
}

#[test]
fn xsl_text_comment_child_is_ignored() {
    // Probed: <!--c-->B inside xsl:text → "B" — the comment is moved out
    // (xslt.c:4966 tolerates it) and the sequence constructor ignores it.
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:text><!--c-->B</xsl:text></xsl:template>"#);
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "B");
}

// --- disable-output-escaping ------------------------------------
// The marker (`xmlStringTextNoenc`) is set at LOAD time for xsl:text
// (compile.rs, xslt.c:4977-4978) and carried by a compiled value-of
// (preproc.c:1227-1239); the sequence constructor copies it into marked
// output text (transform.c:2729/2826 → xsltCopyText) and the serializer
// writes marked text RAW (oracle 2.11.9 xmlsave.c:927-938). Expectations
// below were probed against the real libxslt.

#[test]
fn doe_value_of_writes_raw() {
    // Probe P1: DOE="yes" → the value `<&>` is written unescaped.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out><xsl:value-of select="'&lt;&amp;>'" disable-output-escaping="yes"/></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<r/>").unwrap();
    assert_eq!(ser(&out), "<out><&></out>\n");
}

#[test]
fn doe_value_of_prefixed_attribute_matches() {
    // Probe P2: xsltGetCNsProp(style, inst, ..., XSLT_NAMESPACE) matches a
    // PREFIXED attribute too (the asymmetry vs xsl:text).
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out><xsl:value-of select="'&lt;'" xsl:disable-output-escaping="yes"/></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<r/>").unwrap();
    assert_eq!(ser(&out), "<out><</out>\n");
}

#[test]
fn doe_value_of_over_a_node_set_writes_raw() {
    // Probe P2b: the marker is per-output-text, not per-value-kind.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out><xsl:value-of select="r/a" disable-output-escaping="yes"/></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<r><a>&lt;&amp;></a></r>").unwrap();
    assert_eq!(ser(&out), "<out><&></out>\n");
}

#[test]
fn doe_value_of_invalid_values_stay_escaped() {
    // Probes P4c/P17: warning-only validation — "maybe" and "no" are
    // accepted with NO raw output (case-sensitive: "YES" too).
    for val in ["maybe", "no", "YES"] {
        let xsl = sheet_ns(
            &format!(
                r#"<xsl:template match="/"><out><xsl:value-of select="'&lt;'" disable-output-escaping="{val}"/></out></xsl:template>"#
            ),
            "",
        );
        let out = run(&xsl, "<r/>").unwrap();
        assert_eq!(ser(&out), "<out>&lt;</out>\n", "DOE='{val}'");
    }
}

#[test]
fn doe_value_of_empty_outputs_nothing() {
    // Probe P16: transform.c:4562 — value[0] == 0 → nothing is copied.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out><xsl:value-of select="//none" disable-output-escaping="yes"/></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<r/>").unwrap();
    assert_eq!(ser(&out), "<out/>\n");
}

#[test]
fn doe_text_prefixed_attribute_stays_escaped() {
    // Probe P3: xslt.c:4945 — xmlGetNsProp(cur, ..., NULL) matches
    // BINDING-LESS attributes only, so a prefixed DOE does NOT match.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out><xsl:text xsl:disable-output-escaping="yes">&lt;</xsl:text></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<r/>").unwrap();
    assert_eq!(ser(&out), "<out>&lt;</out>\n");
}

// -----------------------------------------------------------------
// Attribute value templates on literal result elements. Every expectation below is an oracle probe.
// -----------------------------------------------------------------

#[test]
fn avt_substitutes_an_expression() {
    // probe p2-b126-b / p10.
    let xsl = sheet_ns(
        r#"<xsl:variable name="x" select="'val'"/>
<xsl:template match="/"><foo attr="{$x}"/><bar a="1" b="{count(//i)}"><i/><i/></bar></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc><i/><i/></doc>").unwrap();
    assert_eq!(
        ser(&out),
        "<foo attr=\"val\"/><bar a=\"1\" b=\"2\"><i/><i/></bar>\n"
    );
}

#[test]
fn avt_with_an_unmatched_brace_is_rejected() {
    // probe p3/q8: style->errors++ → the stylesheet does not load. Our AVT
    // compilation happens at engine start, so the rejection surfaces as a
    // run error (observationally identical).
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><foo a="{x"/></xsl:template>"#,
        "",
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn avt_stray_brace_after_a_valid_expression_keeps_only_the_expression() {
    // probe r2: `{…}y}z` → just the expression's value.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><foo a="{'v'}y}z"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<foo a=\"v\"/>\n");
}

#[test]
fn avt_empty_node_set_is_the_empty_string() {
    // probe p9/p18/r7.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><foo a="{//nonexistent}"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<foo a=\"\"/>\n");
}

#[test]
fn avt_resolves_prefixes_from_the_stylesheet() {
    // probe r4: a prefix the stylesheet does not declare cannot be
    // resolved — the run fails exactly like an ordinary select.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><foo a="{count(/q:*)}"/></xsl:template>"#,
        "",
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn avt_on_a_plain_foreign_element_is_compiled() {
    // xslt.c:5030-5047 — a foreign element that is NOT an extension
    // element still gets its attributes precompiled: an unmatched `{`
    // rejects the run. The extension-element exclusion itself
    // is pinned by the attrvt unit test (our engine cannot run a foreign
    // extension element end to end without a registered module).
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><d:foo a="{unterminated"/></r></xsl:template>"#,
        " xmlns:d=\"urn:d\"",
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

// ---- xsl:comment / xsl:processing-instruction ----

#[test]
fn comment_emits_its_text_content() {
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><root><xsl:comment>hello</xsl:comment></root></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<root><!--hello--></root>\n");
}

#[test]
fn comment_with_no_children_is_a_null_content_comment() {
    // xsltEvalTemplateString returns NULL when the instruction has no
    // children (templates.c:223) → xmlNewComment(NULL) → the serializer
    // writes NOTHING (xmlsave.c:1722). The `<root>` still HAS a child (the
    // NULL-content comment node), so it is not self-closed: `<root></root>`.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><root><xsl:comment/></root></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<root></root>\n");
}

#[test]
fn comment_content_is_a_sequence_constructor_not_an_avt() {
    // Probed: `{$v}` is emitted LITERALLY (transform.c:4274 — the content is
    // xsltEvalTemplateString, no brace substitution).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><xsl:variable name="v" select="'Q'"/><root><xsl:comment>{$v}</xsl:comment></root></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<root><!--{$v}--></root>\n");
}

#[test]
fn comment_leading_dash_is_allowed() {
    // Only a TRAILING '-' or any "--" is rejected (transform.c:4278-4279);
    // a leading '-' is fine.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><root><xsl:comment>-a</xsl:comment></root></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<root><!---a--></root>\n");
}

#[test]
fn pi_static_name_and_content() {
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><root><xsl:processing-instruction name="foo">bar</xsl:processing-instruction></root></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<root><?foo bar?></root>\n");
}

#[test]
fn pi_static_name_without_content() {
    // No children → NULL content → `<?foo?>` (no blank; serialize.rs:200).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><root><xsl:processing-instruction name="foo"/></root></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<root><?foo?></root>\n");
}

#[test]
fn pi_without_a_name_is_inert() {
    // comp->has_name == 0 (no @name at compile) → transform.c:4326 returns
    // immediately; nothing is emitted.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><root><xsl:processing-instruction/></root></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<root/>\n");
}

#[test]
fn compile_pi_static_dynamic_and_absent() {
    // compile_pi (preproc.c:1146): absent @name → has_name=false; a '{' in
    // the value → has_name=true, name=None; otherwise the static value.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:processing-instruction name="s"/><xsl:processing-instruction name="{$v}"/><xsl:processing-instruction/></xsl:template>"#,
    );
    let style = compile(&xsl);
    let sets = compile_instructions(&style).unwrap();
    assert_eq!(sets.pis.len(), 3);
    let vals: Vec<CompiledPi> = sets.pis.values().cloned().collect();
    assert!(
        vals.iter()
            .any(|p| p.has_name && p.name.as_deref() == Some("s"))
    );
    assert!(vals.iter().any(|p| p.has_name && p.name.is_none()));
    assert!(vals.iter().any(|p| !p.has_name && p.name.is_none()));
}

#[test]
fn attribute_static_name_and_value() {
    // probe 01
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xsl:attribute name="a">v</xsl:attribute></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r a=\"v\"/>\n");
}

#[test]
fn attribute_without_children_is_the_empty_string() {
    // probe 02 — attributes.c:1016-1021 (NOT the template-string path).
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xsl:attribute name="a"/></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r a=\"\"/>\n");
}

#[test]
fn attribute_bound_prefix_is_used() {
    // probe 03 — the compile-time search binds p:a to urn:p.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xsl:attribute name="p:a">v</xsl:attribute></r></xsl:template>"#,
        " xmlns:p=\"urn:p\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r xmlns:p=\"urn:p\" p:a=\"v\"/>\n");
}

#[test]
fn attribute_shadowed_prefix_gets_a_fresh_one() {
    // probe 07 — p is bound to urn:p, @namespace says urn:n → p_1.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xsl:attribute name="p:a" namespace="urn:n">v</xsl:attribute></r></xsl:template>"#,
        " xmlns:p=\"urn:p\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<r xmlns:p=\"urn:p\" xmlns:p_1=\"urn:n\" p_1:a=\"v\"/>\n"
    );
}

#[test]
fn attribute_dynamic_name() {
    // probe 09 — the runtime AVT reads @name with XSLT_NAMESPACE.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><xsl:variable name="v" select="'a'"/><r><xsl:attribute name="{$v}">v</xsl:attribute></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r a=\"v\"/>\n");
}

#[test]
fn attribute_duplicate_names_dedup_last_wins() {
    // probe 12 — xmlSetNsProp updates the first attribute in place.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xsl:attribute name="a">1</xsl:attribute><xsl:attribute name="a">2</xsl:attribute></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r a=\"2\"/>\n");
}

#[test]
fn attribute_duplicate_names_with_different_uris_are_kept() {
    // probe 13 — the dedup key is (local name, ns URI).
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xsl:attribute name="a" namespace="urn:1">1</xsl:attribute><xsl:attribute name="a" namespace="urn:2">2</xsl:attribute></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<r xmlns:ns_1=\"urn:1\" xmlns:ns_1_1=\"urn:2\" ns_1:a=\"1\" ns_1_1:a=\"2\"/>\n"
    );
}

#[test]
fn attribute_complex_body_uses_the_template_string() {
    // probe 16 — more than one child (or a non-text child) → the sequence
    // constructor runs into a throwaway element.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xsl:attribute name="a"><xsl:value-of select="doc/b"/></xsl:attribute></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc><b>BB</b></doc>").unwrap();
    assert_eq!(ser(&out), "<r a=\"BB\"/>\n");
}

#[test]
fn attribute_single_non_text_child_is_also_complex() {
    // probe 28 — one COMMENT child is not a text child → the complex path,
    // whose string-value is "" (comments contribute nothing).
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xsl:attribute name="a"><xsl:comment>c</xsl:comment></xsl:attribute></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r a=\"\"/>\n");
}

#[test]
fn attribute_doe_marker_is_copied_but_escaped() {
    // probe 18 — attribute serialization NEVER checks the marker.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xsl:attribute name="a"><xsl:text disable-output-escaping="yes">&amp;</xsl:text></xsl:attribute></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r a=\"&amp;\"/>\n");
    let a = out.attributes(first_elem(&out))[0];
    // attributes.c:1072-1073 copies the marker onto the value's text child.
    assert!(out.get(a).noenc);
}

#[test]
fn attribute_xml_prefixed_name_uses_the_hidden_binding() {
    // probe 23 — NO compile-time xml-prefix SKIP (xsl:element has one).
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xsl:attribute name="xml:space">preserve</xsl:attribute></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r xml:space=\"preserve\"/>\n");
}

#[test]
fn attribute_lre_attributes_come_first() {
    // probe E/F — the literal result element's own attributes are copied
    // before the sequence constructor runs.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><xsl:variable name="v" select="'x'"/><r b="{$v}"><xsl:attribute name="a">v</xsl:attribute></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r b=\"x\" a=\"v\"/>\n");
}

#[test]
fn attribute_dynamic_name_must_be_a_valid_qname() {
    // probes H/I — an invalid or empty dynamic name is a RUNTIME error
    // (the compile-time check cannot see through the AVT).
    for val in ["a b", ""] {
        let xsl = sheet_ns(
            &format!(
                r#"<xsl:template match="/"><xsl:variable name="v" select="'{val}'"/><r><xsl:attribute name="{{$v}}">v</xsl:attribute></r></xsl:template>"#
            ),
            "",
        );
        assert!(
            run(&xsl, "<doc/>").is_err(),
            "name='{{$v}}' with v='{val}' must fail"
        );
    }
}

#[test]
fn attribute_compiled_fields() {
    // compile_attribute: static vs dynamic name, the compile-time prefix
    // search filling has_ns, and NO use-attribute-sets read.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xsl:attribute name="a">1</xsl:attribute><xsl:attribute name="{$v}">2</xsl:attribute><xsl:attribute name="p:a">3</xsl:attribute></r></xsl:template>"#,
        " xmlns:p=\"urn:p\"",
    );
    let style = compile(&xsl);
    let sets = compile_instructions(&style).unwrap();
    assert_eq!(sets.attributes.len(), 3);
    let vals: Vec<CompiledAttribute> = sets.attributes.values().cloned().collect();
    assert!(
        vals.iter()
            .any(|c| c.has_name && c.name.as_deref() == Some("a"))
    );
    assert!(vals.iter().any(|c| c.has_name && c.name.is_none()));
    // the compile-time search sets ns=urn:p and has_ns for p:a
    assert!(
        vals.iter().any(|c| c.name.as_deref() == Some("p:a")
            && c.has_ns
            && c.ns.as_deref() == Some("urn:p"))
    );
}

/// preproc.c:1227-1238: `xsl:value-of`'s `disable-output-escaping` arm is a `style->warnings++`
/// diagnostic (:1237), and it is read BEFORE `@select` (:1227 vs :1240), so its line lands in FRONT
/// of a missing-`select` pair. The arm compares the RAW attribute value (`xsltGetCNsProp` does not
/// evaluate AVTs), so an EMPTY value and a DYNAMIC one warn too; "yes"/"no"/absent warn nothing and
/// the load is unaffected (probed: exit 0, `<o1>a</o1>` …).
#[test]
fn value_of_doe_records_a_warning() {
    let compile = |attrs: &str| {
        let body = if attrs.is_empty() {
            r#"<xsl:template match="/"><xsl:value-of select="'a'"/></xsl:template>"#.to_string()
        } else {
            format!(
                r#"<xsl:template match="/"><xsl:value-of select="'a'" {attrs}/></xsl:template>"#
            )
        };
        let doc = parse(sheet(&body).as_bytes()).unwrap();
        let mut pending = PendingDiags::default();
        let inst = find_elem(&doc, "value-of");
        let res = compile_value_of(
            &doc,
            None,
            inst,
            &mut Default::default(),
            Some(&mut pending),
        );
        (res, pending)
    };
    // A bogus value: ONE non-fatal warning, `noescape` stays 0.
    let (res, pending) = compile(r#"disable-output-escaping="maybe""#);
    assert!(res.is_ok());
    assert_eq!(
        pending_msgs(&pending),
        vec!["xsl:value-of : disable-output-escaping allows only yes or no".to_string()]
    );
    assert!(pending.lines.iter().all(|l| !l.fatal));
    assert!(!res.unwrap().noescape);
    // "yes" / "no" / absent: NOTHING is recorded.
    for ok in [
        r#"disable-output-escaping="yes""#,
        r#"disable-output-escaping="no""#,
    ] {
        let (res, pending) = compile(ok);
        assert!(res.is_ok());
        assert!(pending.lines.is_empty(), "{ok} must not warn");
    }
    let (res, pending) = compile("");
    assert!(res.is_ok());
    assert!(pending.lines.is_empty(), "an absent DOE must not warn");
    // An EMPTY value and a DYNAMIC one warn (the C sees the raw text).
    for bad in [
        r#"disable-output-escaping="""#,
        r#"disable-output-escaping="{v}""#,
    ] {
        let (res, pending) = compile(bad);
        assert!(res.is_ok());
        assert_eq!(
            pending_msgs(&pending),
            vec!["xsl:value-of : disable-output-escaping allows only yes or no".to_string()],
            "{bad} must warn once"
        );
    }
    // A prefix BOUND to the XSLT namespace matches (`xsltGetCNsProp`).
    let (res, pending) = compile(r#"xsl:disable-output-escaping="MAYBE""#);
    assert!(res.is_ok());
    assert_eq!(pending_msgs(&pending).len(), 1);

    // A MISSING `@select` with a bogus DOE: the C's order — the warning
    // (:1237) FIRST, then the "select is missing" pair (:1244, fatal).
    // `compile_value_of` does NOT record that pair itself — the caller's
    // `pending.arm(...)` does, AFTER the call returns — so mirroring the
    // caller here is what pins the order.
    let doc = parse(
            sheet(
                r#"<xsl:template match="/"><xsl:value-of disable-output-escaping="maybe"/></xsl:template>"#,
            )
            .as_bytes(),
        )
        .unwrap();
    let mut pending = PendingDiags::default();
    let res = compile_value_of(
        &doc,
        None,
        find_elem(&doc, "value-of"),
        &mut Default::default(),
        Some(&mut pending),
    );
    assert!(res.is_err(), "a missing @select is fatal");
    assert_eq!(
        pending.lines.len(),
        1,
        "the DOE warning is recorded before the bail"
    );
    assert!(!pending.lines[0].fatal, "the DOE warning is not fatal");
    assert!(
        pending.record(res.unwrap_err()).is_ok(),
        "an Error::Stylesheet is recorded, not propagated"
    );
    assert_eq!(pending.lines.len(), 2);
    assert!(pending.lines[1].fatal, "the missing-select pair is");
    assert!(
        pending.lines[1]
            .text
            .ends_with("xsl:value-of : select is missing")
    );
}

#[test]
fn both_avt_null_shapes_carry_the_same_context_line() {
    // templates.c:809-830 has ONE `xsltTransformError(ctxt, NULL, attr->parent, …)` call for BOTH
    // NULL shapes of `xsltEvalAVT`, so the STOPPED road (`{$nope}`, rc 10) and the ZERO-SEGMENT
    // road (`{}`, rc 9) must print the SAME pair. They reach it by two different roads — one
    // through [`DocFailures::note_avt_error`], one straight out of [`Self::stop_site`] — so this
    // test is what keeps [`render_avt`] the single builder they share. Probed `st-alone` /
    // `zs-alone`: the judge answers the same two lines on both.
    let pair = "element out\nInternal error: Failed to evaluate the AVT of attribute 'foo'.";
    let stopped = sheet(r#"  <xsl:template match="/"><out foo="{$nope}">x</out></xsl:template>"#);
    match run(&stopped, "<doc/>") {
        Err(Error::Stopped(text)) => assert!(
            text.ends_with(pair) && text.starts_with("runtime error:"),
            "the STOPPED road carries the pair, got {text:?}"
        ),
        other => panic!("expected the STOPPED site, got {other:?}"),
    }
    let zero = sheet(r#"  <xsl:template match="/"><out foo="{}">x</out></xsl:template>"#);
    match run(&zero, "<doc/>") {
        Err(Error::Runtime(text)) => assert!(
            text.ends_with(pair) && text.starts_with("runtime error:"),
            "the ZERO-SEGMENT road carries the pair, got {text:?}"
        ),
        other => panic!("expected the ERROR site, got {other:?}"),
    }
}

#[test]
fn the_walk_goes_on_past_a_zero_segment_avt_site() {
    // `goto error` (templates.c:826) only RETURNS NULL and BOTH callers ignore it (transform.c:2576
    // / :2975 — no `goto error`, no `style->errors++`), and `CHECK_STOPPED` fires only for STOPPED
    // (xsltInternals.h:1811). Under this ERROR state the walk therefore CONTINUES, so a
    // `document()` URI rejection AFTER the site is still recorded and is the LAST logged entry —
    // which is what wins. Before this step the AVT text was reported and the rejection never
    // happened at all.
    let xsl = sheet(
        r#"  <xsl:template match="/"><out foo="{}"/><xsl:copy-of select="document('da ta.xml')"/></xsl:template>"#,
    );
    match run(&xsl, "<doc/>") {
        Err(Error::Runtime(text)) => assert!(
            text.contains("failed to parse URI"),
            "the rejection recorded AFTER the site must win, got {text:?}"
        ),
        other => panic!("expected the ERROR site, got {other:?}"),
    }
}

#[test]
fn strip_space_named_element_only() {
    // Only the declared element is stripped; others keep their whitespace.
    let xsl = sheet(&format!(
        "<xsl:strip-space elements=\"a\"/>{}",
        IDENTITY_TPL
    ));
    let doc = run(&xsl, "<doc><a> <b>x</b> </a><c> <b>y</b> </c></doc>").unwrap();
    // a stripped → "x"; c kept → " y ". Document order: "x" + " y ".
    assert_eq!(text_of(&doc), "x y ");
}

#[test]
fn a_node_whose_use_yields_the_same_value_twice_is_indexed_once() {
    // Xalan idkey59 — `use="x | z"` where BOTH are 25: the div matches the
    // value "25" through TWO nodes, but xmlXPathNodeSetAdd prevents
    // duplicates (xpath.c:2810-2814), so it is listed under "25" exactly
    // once. Without the dedup the count would be 3 and the list "aab".
    let xsl = sheet(
        r#"<xsl:key name="k" match="d" use="x | z"/>
  <xsl:template match="/"><r><v><xsl:value-of select="count(key('k','25'))"/></v><xsl:for-each select="key('k','25')"><t><xsl:value-of select="@t"/></t></xsl:for-each></r></xsl:template>"#,
    );
    let out = run(
        &xsl,
        "<r><d t='a'><x>25</x><z>25</z></d><d t='b'><x>25</x></d></r>",
    )
    .unwrap();
    assert_eq!(text_of(&out), "2ab");
}

#[test]
fn the_stylesheet_tree_is_keyable_through_document_empty() {
    // Xalan idkey50: `document('')` re-parses the stylesheet (its URL is not
    // on ctxt->docList), so the key is built against the STYLESHEET's own
    // tree — the top-level lookup-table elements.
    let dir = doc_scratch("m225b-self-key", &[]);
    let xsl = sheet(
        r#"<xsl:key name="nb" match="p:bind" use="@b"/>
  <p:bind uri="u-http" b="HTTP"/>
  <p:bind uri="u-soap" b="SOAP"/>
  <xsl:template match="/r"><o><xsl:for-each select="document('')"><v><xsl:value-of select="key('nb','HTTP')/@uri"/></v><w><xsl:value-of select="count(key('nb','SOAP'))"/></w></xsl:for-each><x><xsl:value-of select="count(key('nb','SOAP'))"/></x></o></xsl:template>"#,
    );
    std::fs::write(dir.join("style.xsl"), xsl).unwrap();
    let out = run_attr_scratch(&dir, "<r/>").unwrap();
    // Inside the for-each both values come from the STYLESHEET's table; the
    // trailing <x> is back at the INPUT's, which has no <p:bind> at all.
    assert_eq!(text_of(&out), "u-http10");
}

#[test]
fn a_stylesheet_that_is_no_file_still_finds_its_own_document() {
    // functions.c:120-150: read from memory or standard input, so there is nothing to load.
    let xsl = sheet(
        r#"<p:e>own</p:e><xsl:template match="/"><o><xsl:value-of select="document('')/*/p:e"/>|<xsl:value-of select="count(document('')|document(''))"/>|<xsl:value-of select="count(document('other'))"/></o></xsl:template>"#,
    );
    let mut doc = parse(xsl.as_bytes()).unwrap();
    doc.url = Some("no/such/style.xsl".to_string());
    let style = Stylesheet::compile(doc).unwrap();
    let out = apply_stylesheet(&style, &mut src("<r/>"), &[]).unwrap();
    assert_eq!(text_of(&out), "own|1|0");
}

#[test]
fn an_unknown_key_yields_an_empty_node_set() {
    let xsl = sheet(
        r#"<xsl:key name="k" match="i" use="@n"/>
  <xsl:template match="/"><r><v><xsl:value-of select="count(key('k','nope'))"/></v><v>[<xsl:value-of select="key('k','nope')"/>]</v></r></xsl:template>"#,
    );
    let out = run(&xsl, "<r><i n='1'>a</i></r>").unwrap();
    assert_eq!(text_of(&out), "0[]");
}

#[test]
fn a_prefix_declared_only_on_the_key_element_is_not_bound() {
    // Probe M3: the GATHERED table (xsltGatherNamespaces, transform.c:673)
    // contributes NOTHING at the reference side — only the call site counts.
    let xsl = sheet_ns(
        r#"  <xsl:key name="p:k" xmlns:p="urn:key" match="i" use="@n"/>
  <xsl:template match="/"><r><v><xsl:value-of select="count(key('p:k','1'))"/></v></r></xsl:template>"#,
        "",
    );
    assert!(run(&xsl, "<r><i n='1'/></r>").is_err());
}

#[test]
fn position_inside_use_is_always_one() {
    // keys.c:768-769 sets contextSize/proximityPosition ONCE, before the
    // loop — so `position()` in `use` is 1 for EVERY matched node, even
    // though the SPEC says the node list is "just x". libxslt wins.
    let xsl = sheet(
        r#"<xsl:key name="k" match="i" use="concat(name(), position())"/>
  <xsl:template match="/"><r><v><xsl:value-of select="count(key('k','i1'))"/></v><v><xsl:value-of select="count(key('k','i2'))"/></v></r></xsl:template>"#,
    );
    let out = run(&xsl, "<r><i/><i/></r>").unwrap();
    assert_eq!(text_of(&out), "20");
}

#[test]
fn element_available_extension_elements_and_unknowns() {
    // functions.c:983 — the extension-module element table; debug/output are
    // registered, an unknown name and an unprefixed name are
    // false (probed E5/E7 — xsltExtElementLookup(name, NULL) is NULL).
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xsl:value-of select="element-available('d:debug')"/><xsl:text>|</xsl:text><xsl:value-of select="element-available('s:output')"/><xsl:text>|</xsl:text><xsl:value-of select="element-available('foo')"/><xsl:text>|</xsl:text><xsl:value-of select="element-available('debug')"/></r></xsl:template>"#,
        r#" xmlns:d="http://xmlsoft.org/XSLT/namespace" xmlns:s="http://icl.com/saxon""#,
    );
    let out = run(&xsl, "<root/>").unwrap();
    assert_eq!(text_of(&out), "true|true|false|false");
}

#[test]
fn element_available_rejects_wrong_arity_and_unbound_prefixes() {
    // functions.c:944-949 (InvalidArity) and :976-980 (unbound prefix →
    // transform fails).
    let arity0 = sheet(
        r#"<xsl:template match="/"><r><xsl:value-of select="element-available()"/></r></xsl:template>"#,
    );
    assert!(run(&arity0, "<root/>").is_err());
    let unbound = sheet(
        r#"<xsl:template match="/"><r><xsl:value-of select="element-available('nope:foo')"/></r></xsl:template>"#,
    );
    assert!(run(&unbound, "<root/>").is_err());
}

#[test]
fn the_unregistered_function_pair_precedes_the_site() {
    // xpath.c:13181-13186 — the DEBUG line FIRST, then the raise's table line (:614), then the
    // site's own pair. Answer all five.
    let xsl = sheet(
        r#"<xsl:template match="/"><out><xsl:value-of select="nope()"/></out></xsl:template>"#,
    );
    assert_eq!(
        reported_text(run(&xsl, "<doc/>").unwrap_err()),
        "xmlXPathCompOpEval: function nope not found\n\
             XPath error : Unregistered function\n\
             runtime error: element value-of\nXPath evaluation returned no result."
    );
}

#[test]
fn the_core_arity_line_precedes_the_site_pair() {
    // `concat()` at the wrong arity is libxml2's OWN `CHECK_ARITY` (xpath.c:8515) raising through
    // `xmlXPathErr`, so the table line (:617) lands at the raise, BEFORE the site's pair. Probed
    // `invalid-arity`, `probe2.py` `vo-arity` / `vo-arity0` (`last(1,2)`) and `probe3.py`
    // `core-arity`.
    let xsl = sheet(
        r#"<xsl:template match="/"><out><xsl:value-of select="concat()"/></out></xsl:template>"#,
    );
    assert_eq!(
        reported_text(run(&xsl, "<doc/>").unwrap_err()),
        "XPath error : Invalid number of arguments\n\
             runtime error: element value-of\nXPath evaluation returned no result."
    );
}

#[test]
fn the_core_type_line_precedes_the_site_pair() {
    // The CHECK_TYPE twin (:8519) — `count('a')` takes NODESET ||
    // XSLT_TREE, so a string argument is XPATH_INVALID_TYPE and the table
    // line (:616) precedes the pair. Probed `probe1.py` `invalid-type`,
    // `probe2.py` `vo-type` / `num-type` and `probe3.py` `core-type`.
    let xsl = sheet(
        r#"<xsl:template match="/"><out><xsl:value-of select="count('a')"/></out></xsl:template>"#,
    );
    assert_eq!(
        reported_text(run(&xsl, "<doc/>").unwrap_err()),
        "XPath error : Invalid type\n\
             runtime error: element value-of\nXPath evaluation returned no result."
    );
}

#[test]
fn a_core_arity_line_is_printed_only_once_per_evaluation() {
    // `xmlXPathErr` reports the FIRST error of a parser context only
    // (:719-720), and every `select` gets a fresh one. Our sink sits at
    // `Evaluator::eval`, so the nested shape must NOT print a second line —
    // it would if the line were written at the raise site instead.
    // The xpath crate no longer RE-EVALUATES the arguments on
    // the failure path (`note_pushed` → `pushed_args` classifies the values
    // `eval_function` already evaluated), so this pin now guards the sink
    // alone — the engine side is pinned by the xpath crate's
    // `the_arguments_are_evaluated_exactly_once`.
    let xsl = sheet(
        r#"<xsl:template match="/"><out><xsl:value-of select="concat(concat(), 'x')"/></out></xsl:template>"#,
    );
    let text = reported_text(run(&xsl, "<doc/>").unwrap_err());
    assert_eq!(
        text.matches("XPath error : Invalid number of arguments")
            .count(),
        1,
        "expected exactly one arity line, got {text:?}"
    );
}

// ------------------------------------------------------------------
// The REGISTERED sites that raise through libxml2's `xmlXPathErr` (directly, or through the
// `xmlXPathSetArityError` / `xmlXPathSetTypeError` macros, xpathInternals.h:57-77 → `xmlXPatherror`
// → `xmlXPathErr`, xpath.c:790-793) DO print the table line; the ones that assign `ctxt->error`
// print NOTHING. Measured (40 shapes) — every shape below is one of its.
// ------------------------------------------------------------------

#[test]
fn the_format_number_default_arm_prints_the_arity_line() {
    // functions.c:680 — libxslt's ONE real `xmlXPathErr(ctxt,
    // XPATH_INVALID_ARITY)`. `format-number` takes 2 or 3 arguments, so a
    // fourth lands in the `default` arm with NO xsltTransformError on top.
    let xsl = sheet(
        r#"<xsl:template match="/"><out><xsl:value-of select="format-number(1,'a','b','c')"/></out></xsl:template>"#,
    );
    assert_eq!(
        reported_text(run(&xsl, "<doc/>").unwrap_err()),
        "XPath error : Invalid number of arguments\n\
             runtime error: element value-of\nXPath evaluation returned no result."
    );
}

#[test]
fn lre_prefixed_under_a_different_href_redeclares_the_prefix() {
    // Xalan namespace39: the same, with a prefix — the in-scope baz decl
    // carries a different href, so `baz` is declared again on the copy.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out xmlns:baz="urn:xyz"><xsl:element namespace="urn:abc" name="baz:foo"><baz:yyy/></xsl:element></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:baz=\"urn:xyz\"><baz:foo xmlns:baz=\"urn:abc\">\
             <baz:yyy xmlns:baz=\"urn:xyz\"/></baz:foo></out>\n"
    );
}

#[test]
fn lre_under_an_undeclared_parent_still_gets_its_own_declaration() {
    // Xalan namespace61: foo is undeclared (xmlns="") so the parent-binding
    // fast path cannot fire; the in-scope search finds foo's EMPTY default
    // decl, the href differs, and a fresh one is created (:548).
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out xmlns="urn:tg"><xsl:element namespace="" name="foo"><yyy/></xsl:element></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns=\"urn:tg\"><foo xmlns=\"\"><yyy xmlns=\"urn:tg\"/>\
             </foo></out>\n"
    );
}

#[test]
fn lre_under_a_prefixed_parent_gets_the_default_declaration() {
    // Xalan namespace63: the parent carries a PREFIXED ns, so neither the
    // fast path nor the in-scope default search matches → a fresh default
    // decl on the copy.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out><xsl:element name="q:foo" namespace="urn:tg" xmlns="urn:other"><yyy/></xsl:element></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out><q:foo xmlns:q=\"urn:tg\"><yyy xmlns=\"urn:other\"/>\
             </q:foo></out>\n"
    );
}

#[test]
fn lre_with_the_same_href_in_scope_gets_no_declaration() {
    // The reuse case (Xalan namespace's "same" shape): foo and yyy are both
    // in urn:d → the fast path returns foo's declaration, nothing is added.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out xmlns="urn:d"><xsl:element namespace="urn:d" name="foo"><yyy/></xsl:element></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out xmlns=\"urn:d\"><foo><yyy/></foo></out>\n");
}

#[test]
fn lre_with_its_own_default_declaration_is_not_redeclared() {
    // The copy's OWN declaration is found by the own-decl search (:425-443)
    // before the parent path — no second xmlns is added.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out xmlns="urn:d"><xsl:element namespace="urn:a" name="foo"><yyy xmlns="urn:e"/></xsl:element></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns=\"urn:d\"><foo xmlns=\"urn:a\"><yyy xmlns=\"urn:e\"/>\
             </foo></out>\n"
    );
}

#[test]
fn lre_bound_to_the_outer_default_adds_it_after_its_own_prefixed_decl() {
    // `<yyy xmlns:e="urn:e"/>` declares a PREFIX, so it stays bound to the
    // outer default urn:d → the fresh decl is APPENDED after xmlns:e
    // (xmlNewNs appends, tree.c:792).
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out xmlns="urn:d"><xsl:element namespace="urn:a" name="foo"><yyy xmlns:e="urn:e"/></xsl:element></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns=\"urn:d\"><foo xmlns=\"urn:a\"><yyy xmlns:e=\"urn:e\" \
             xmlns=\"urn:d\"/></foo></out>\n"
    );
}

// ------------------------------------------------------------------
// The interior-mutability audit. A `match` / `if let` scrutinee
// holds its `Ref` for the WHOLE expression, so an arm (or body) that
// reaches `borrow_mut()` on the same cell panics with "RefCell already
// borrowed". Every site below was the real crash or a latent one.
// ------------------------------------------------------------------

#[test]
fn lre_attribute_whose_prefix_is_not_in_scope_gets_a_declaration() {
    // Xalan lre10: `ext` is declared on the STYLESHEET ROOT only, so it is
    // NOT in scope on the literal-result copy — the lookup returns None and
    // the declaration must be ADDED. The old code matched on
    // `self.output.borrow()`'s return value, whose guard stayed alive across
    // the None arm's `borrow_mut()` → panic. Probed against the oracle.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out ext:size="big" english="to leave"/></xsl:template>"#,
        " xmlns:ext=\"urn:ext\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:ext=\"urn:ext\" ext:size=\"big\" english=\"to leave\"/>\n"
    );
}

#[test]
fn lre_attribute_whose_prefix_is_already_in_scope_reuses_it() {
    // The SAME path with the prefix already in scope on the copy (the LRE
    // declares it itself): the Some arm is taken, so no mutation happens —
    // this is the shape that never panicked and must keep working.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out xmlns:ext="urn:ext" ext:size="big"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out xmlns:ext=\"urn:ext\" ext:size=\"big\"/>\n");
}

// ------------------------------------------------------------------
// The ATTRIBUTE-COLLISION branch of `acquire_result_ns` (namespaces.c:502-521). An earlier change
// fixed its RefCell borrow pattern blind: none of the 2865 difftest cases reaches it. our probes
// (18 shapes) now REACHES it 8 times, every one byte-identical to the oracle, and the 7 shapes that
// reach `declare_new_prefix` PANIC with the pre-fix scrutinee form.
//
// The four conditions: the target's own declarations do not occupy the
// prefix; the parent has an in-scope declaration for it with a DIFFERENT
// href; the target already carries an attribute bound to that prefix; and
// the href is nowhere in scope.
// ------------------------------------------------------------------

#[test]
fn a_colliding_attribute_prefix_gets_a_generated_declaration() {
    // The C comment at namespaces.c:502-521, verbatim: `bar` already has
    // `a:a` bound to `a`, the parent declares `a`→urn:test:a, and we acquire
    // `a`→urn:test:b. The new declaration would shadow a prefix in use, so
    // libxslt generates `a_1` (probe c1; panics with the pre-fix form).
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><foo xmlns:a="urn:test:a"><bar a:a="val-a"><xsl:attribute xmlns:a="urn:test:b" name="a:b">val-b</xsl:attribute></bar></foo></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<foo xmlns:a=\"urn:test:a\"><bar xmlns:a_1=\"urn:test:b\" \
             a:a=\"val-a\" a_1:b=\"val-b\"/></foo>\n"
    );
}

#[test]
fn two_colliding_attributes_generate_a_1_then_a_2() {
    // The second collision must SKIP `a_1` — declare_new_prefix probes the
    // whole ancestor axis (namespaces.c:566-575), and the first generated
    // declaration is now in scope on the target.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><foo xmlns:a="urn:test:a"><bar a:a="val-a"><xsl:attribute xmlns:a="urn:test:b" name="a:b">val-b</xsl:attribute><xsl:attribute xmlns:a="urn:test:c" name="a:d">val-d</xsl:attribute></bar></foo></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<foo xmlns:a=\"urn:test:a\"><bar xmlns:a_1=\"urn:test:b\" \
             xmlns:a_2=\"urn:test:c\" a:a=\"val-a\" a_1:b=\"val-b\" \
             a_2:d=\"val-d\"/></foo>\n"
    );
}

#[test]
fn a_generated_prefix_skips_one_an_ancestor_already_declares() {
    // `a_1` is in scope on the PARENT before anything is generated, so the
    // counter lands on `a_2`.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><foo xmlns:a="urn:test:a" xmlns:a_1="urn:test:z"><bar a:a="val-a"><xsl:attribute xmlns:a="urn:test:b" name="a:b">val-b</xsl:attribute></bar></foo></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<foo xmlns:a=\"urn:test:a\" xmlns:a_1=\"urn:test:z\"><bar \
             xmlns:a_2=\"urn:test:b\" a:a=\"val-a\" a_2:b=\"val-b\"/></foo>\n"
    );
}

#[test]
fn a_target_with_no_colliding_attribute_redeclares_the_prefix() {
    // Condition 3 fails: the collision loop finds no attribute bound to the
    // prefix, so the code falls through to :548 and declares `a` AGAIN on
    // the target, shadowing the parent's.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><foo xmlns:a="urn:test:a"><bar><xsl:attribute xmlns:a="urn:test:b" name="a:b">val-b</xsl:attribute></bar></foo></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<foo xmlns:a=\"urn:test:a\"><bar xmlns:a=\"urn:test:b\" \
             a:b=\"val-b\"/></foo>\n"
    );
}

#[test]
fn a_generated_prefix_name_also_generates_its_own_suffix() {
    // The acquired prefix is itself `ns_1` (an unprefixed QName with
    // @namespace, attributes.c:995) and an attribute already uses it, so the
    // generated prefix is `ns_1_1`.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><foo xmlns:ns_1="urn:test:a"><bar ns_1:q="v"><xsl:attribute name="b" namespace="urn:test:b">val-b</xsl:attribute></bar></foo></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<foo xmlns:ns_1=\"urn:test:a\"><bar xmlns:ns_1_1=\"urn:test:b\" \
             ns_1:q=\"v\" ns_1_1:b=\"val-b\"/></foo>\n"
    );
}

#[test]
fn an_ancestor_declaration_still_collides_with_a_target_attribute() {
    // The in-scope declaration is on a GRANDPARENT, not the parent: the
    // ancestor-axis search (namespaces.c:488) still finds it, so the
    // collision still happens (probe d5 — a parent-only search would emit
    // `xmlns:a="urn:test:b"` on `bar` instead of `a_1`).
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><top xmlns:a="urn:test:a"><foo><bar a:a="val-a"><xsl:attribute xmlns:a="urn:test:b" name="a:b">val-b</xsl:attribute></bar></foo></top></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<top xmlns:a=\"urn:test:a\"><foo><bar \
             xmlns:a_1=\"urn:test:b\" a:a=\"val-a\" a_1:b=\"val-b\"/></foo></top>\n"
    );
}

#[test]
fn base_target_maps_an_attribute_and_a_pi_to_their_parent() {
    // functions.c:315-334 — `document()`'s SECOND argument supplies the base
    // URI, taken from its FIRST node; :321-324 replaces an ATTRIBUTE or a
    // processing-instruction target with its PARENT, because neither has a
    // base of its own. `xalan/reluri/reluri10` only reaches the
    // document-node shape, so the substitution had no lock.
    let doc = src(r#"<doc><e a="v"><?pi p?></e><f/></doc>"#);
    let root_el = doc
        .children(doc.root())
        .iter()
        .copied()
        .find(|n| doc.kind(*n) == Kind::Element)
        .expect("the root element");
    let e = doc
        .children(root_el)
        .iter()
        .copied()
        .find(|n| doc.kind(*n) == Kind::Element)
        .expect("an element child");
    let pi = doc
        .children(e)
        .iter()
        .copied()
        .find(|n| doc.kind(*n) == Kind::Pi)
        .expect("a processing instruction child of e");
    let attr = doc.attributes(e)[0];
    assert_eq!(base_target(&doc, Some(&[e])), Some(e));
    assert_eq!(base_target(&doc, Some(&[attr])), Some(e));
    assert_eq!(base_target(&doc, Some(&[pi])), Some(e));
    // functions.c:315 — no node-set at all (one-argument call) or an EMPTY
    // one (:316-317) means no target: the caller falls through to the
    // stylesheet instruction's base (`one_arg_base`).
    assert_eq!(base_target(&doc, None), None);
    assert_eq!(base_target(&doc, Some(&[])), None);
}

#[test]
fn an_event_after_the_zero_segment_avt_entry_beats_it() {
    // The walk goes ON past the site, so whatever is logged AFTER it is the LAST entry the C's log
    // holds and wins. Probed: `avt-then-reject` reports the parse URI, while `reject-then-avt` and
    // `msg-then-avt` report the AVT text.
    let mut later = DocFailures::default();
    later.note_avt_error("AVT", None);
    later.note_parse("da ta.xml", None);
    assert_eq!(
        later.recorded_error(true).unwrap().verbatim(),
        "document() : failed to parse URI 'da ta.xml'"
    );

    let mut earlier = DocFailures::default();
    earlier.note_parse("da ta.xml", None);
    earlier.note_avt_error("AVT", None);
    assert_eq!(earlier.recorded_error(true).unwrap().verbatim(), "AVT");
}

/// preproc.c:1248-1253 — `xsl:value-of`, caret block present (`a b` raises
/// at offset 2 < 3).
#[test]
fn engine_start_value_of_prints_the_block_then_the_pair() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><out><xsl:value-of select="a b"/></out></xsl:template>"#,
    );
    assert_eq!(
        engine_error_text(&xsl),
        "XPath error : Invalid expression\na b\n  ^\n\
             compilation error: element value-of\n\
             xsl:value-of : could not compile select expression 'a b'"
    );
}

/// The caret block does NOT fire when the raise offset is not < strlen:
/// `1+` raises at the end (probe t12 — the judge answers the bare line).
#[test]
fn engine_start_value_of_drops_the_caret_at_the_end_of_the_expression() {
    let xsl =
        sheet(r#"  <xsl:template match="/"><out><xsl:value-of select="1+"/></out></xsl:template>"#);
    assert_eq!(
        engine_error_text(&xsl),
        "XPath error : Invalid expression\n\
             compilation error: element value-of\n\
             xsl:value-of : could not compile select expression '1+'"
    );
}

/// attrvt.c:282-287 — an attribute-value template; the pair's node is
/// `attr->parent`, the literal result ELEMENT (probe t11: `element a`).
#[test]
fn engine_start_avt_prints_the_block_then_the_pair() {
    let xsl = sheet(r#"  <xsl:template match="/"><a x="{a b}">ok</a></xsl:template>"#);
    assert_eq!(
        engine_error_text(&xsl),
        "XPath error : Invalid expression\na b\n  ^\n\
             compilation error: element a\n\
             Attribute 'x': Failed to compile the expression 'a b' in the AVT."
    );
}

// ------------------------------------------------------------------
// The walk CONTINUES past a failed compile.
//
// preproc.c:2191-2360 `xsltStylePreCompute` DISCARDS every comp function's return value and
// xslt.c:5030-5060's loop just moves to the next child, so `style->errors++` never stops the
// precompute — a stylesheet with TWO bad selects prints TWO blocks + TWO pairs and
// `xsltParseStylesheetUser` (xslt.c:6715) rejects the load once, at the END. Every expected row
// below was probed against the REAL xsltproc; the `({kind})` suffix is OUR wording.
// ------------------------------------------------------------------

/// Probe r16 — two bad `xsl:value-of` in ONE template, in document order.
#[test]
fn engine_start_prints_two_blocks_for_two_bad_selects() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><out><xsl:value-of select="1+"/><xsl:value-of select="a b"/></out></xsl:template>"#,
    );
    assert_eq!(
        engine_error_text(&xsl),
        "XPath error : Invalid expression\n\
             compilation error: element value-of\n\
             xsl:value-of : could not compile select expression '1+'\n\
             XPath error : Invalid expression\na b\n  ^\n\
             compilation error: element value-of\n\
             xsl:value-of : could not compile select expression 'a b'"
    );
}

/// Probe r23 — a bad AVT on the literal-result element AND a bad select in
/// its child: the attribute precompiles BEFORE the child is walked
/// (xslt.c:5037-5046), so the AVT's block is first.
#[test]
fn engine_start_prints_the_avt_block_before_the_child_select_block() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><a n="{1+}"><xsl:value-of select="a b"/></a></xsl:template>"#,
    );
    let text = engine_error_text(&xsl);
    assert!(
        text.contains("Failed to compile the expression '1+' in the AVT"),
        "{text}"
    );
    assert!(text.contains("select expression 'a b'"), "{text}");
    assert!(text.find("AVT") < text.find("'a b'"), "{text}");
}

/// Probe r28/r30 — an included root's key, its AVT and its `xsl:value-of`
/// all name the INCLUDED file, while the principal's template keeps its own.
#[test]
fn engine_start_names_the_included_files_context_line() {
    let dir = doc_scratch(
        "m216cz3bf25-inc",
        &[
            (
                "inc.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:key name="k" match="i a" use="@@"/>
  <xsl:template match="i"><a n="{1+}"><o><xsl:value-of select="a b"/></o></a></xsl:template>
</xsl:stylesheet>
"#,
            ),
            (
                "style.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:include href="inc.xsl"/>
  <xsl:template match="/"><out><xsl:value-of select="a b"/></out></xsl:template>
</xsl:stylesheet>
"#,
            ),
        ],
    );
    let text = engine_error_in(&dir);
    let lines = context_lines(&text);
    // Document order: the key's `match`, its `use`, the AVT (its node is the
    // literal element, attrvt.c:283-284) and the template's select — the
    // first FOUR are the include's, the fifth is the principal's.
    assert_eq!(lines.len(), 5, "{text}");
    for (i, expect) in [
        "element key",
        "element key",
        "element a",
        "element value-of",
    ]
    .into_iter()
    .enumerate()
    {
        assert!(
            lines[i].contains("inc.xsl") && lines[i].ends_with(expect),
            "line {i}: {}",
            lines[i]
        );
    }
    assert!(lines[4].contains("style.xsl"), "{}", lines[4]);
    assert!(
        !lines[4].contains("inc.xsl"),
        "the principal's own payload must keep its file: {}",
        lines[4]
    );
}
