//! Tests: copying.

use super::*;

// `xsltApplyOneTemplate`'s engine half is the public entry
// point the capi export rides. These pin its three live arms:
// the body runs at the insert point, CHECK_STOPPED skips it, an empty body is
// a no-op.
#[test]
fn apply_one_template_runs_the_body_at_the_insert_point() {
    let style = compile(&sheet(
        r#"<xsl:template match="/"><o>hello</o></xsl:template>"#,
    ));
    let input = src("<r/>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    // transform.c:3345 — the sequence constructor runs over `list`, the
    // sequence constructor's nodes, writing at `ctxt->insert`.
    let elem = style.registry.templates[0].elem;
    let body = style.doc.children(elem);
    assert!(!body.is_empty());
    ctx.apply_one_template(input.root(), body).unwrap();
    // The insert point is the RESULT root (runtime.rs:5604), so the body's
    // element landed THERE — the context node lives in the INPUT document.
    assert_eq!(ser(&ctx.output.borrow()), "<o>hello</o>\n");
}

// The LIVE-CONTEXT channel. The capi's run is
// monolithic, so the only way a host C callback made DURING the run can reach
// the suspended `TransformContext` (what `xsltApplyOneTemplate` needs) is to
// be handed it here. These pin the channel's two live arms: it fires exactly
// once with the run's OWN context, and it never fires for a run whose globals
// fail (the context is dropped before the fire).
#[test]
fn the_live_context_sink_hands_the_runs_own_context() {
    let style = compile(&sheet(
        r#"<xsl:template match="nomatch"><o>hi</o></xsl:template>"#,
    ));
    // transform.c:3345 — the body is the declaration element's DIRECT
    // children (the road, `host_sequence_body`'s shape).
    let elem = style.registry.templates[0].elem;
    let body = style.doc.children(elem).to_vec();
    let calls = std::sync::Arc::new(std::sync::Mutex::new(0usize));
    let seen = std::sync::Arc::clone(&calls);
    let sink: LiveContextSink = std::sync::Arc::new(move |stage, ctx: &TransformContext<'_>| {
        if stage == RunStage::End {
            return;
        }
        *seen.lock().unwrap() += 1;
        // The context's insert is the RESULT root of THIS run, so a body
        // applied through it lands in the very tree the walk serialises —
        // proof the sink was handed the run's OWN context and not a copy.
        ctx.apply_one_template(ctx.node.get(), &body).unwrap();
    });
    let mut doc = src("<r/>");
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
        Some(sink),
        // No host-extension hook on the sink tests.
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
    // ONE fire per run — not one per template application.
    assert_eq!(*calls.lock().unwrap(), 1);
    // The template matches NOTHING, so the walk writes nothing and the only
    // node in the result is the sink's — it reached the run's result tree.
    assert_eq!(ser(&out), "<o>hi</o>\n");
}

#[test]
fn default_rules_copy_text_drop_elements_comments_pis() {
    // The built-in rules (probed ): an element with no template
    // is NOT copied (only its children are processed), text IS copied,
    // comments/PIs are dropped.
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:apply-templates/></xsl:template>"#);
    let out = run(&xsl, "<doc><a>text</a><!--c--><?pi p?></doc>").unwrap();
    assert_eq!(text_of(&out), "text");
}

#[test]
fn walk_reaches_instructions_nested_in_other_elements() {
    // xslt.c:5052 recurses through every element child, so a bad select
    // inside xsl:for-each is rejected even though for-each itself is
    // NotImplemented at runtime.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:for-each select="doc"><xsl:apply-templates select="1+"/></xsl:for-each></xsl:template>"#,
    );
    assert!(matches!(
        TransformContext::new(&compile(&xsl), &src("<doc/>")),
        Err(Error::Stylesheet(_))
    ));
}

#[test]
fn literal_result_stylesheet_walks_its_body() {
    // The implicit template's elem is the document node (xslt.c:6542),
    // so the body is the whole stylesheet content — the walk descends
    // into the literal result element and finds the instruction...
    let xsl = r#"<?xml version="1.0"?>
<doc xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xsl:version="1.0"><xsl:apply-templates select="a"/></doc>
"#;
    let style = Stylesheet::compile(parse(xsl.as_bytes()).unwrap()).unwrap();
    let doc = src("<doc><a>hi</a></doc>");
    let ctx = TransformContext::new(&style, &doc);
    assert!(ctx.is_ok());
    // The body's literal result element IS copied now — the run
    // completes. (The apply-templates inside selects nothing: "a" is a
    // child of <doc>, not of the document node.)
    let ctx = ctx.unwrap();
    assert!(ctx.run().is_ok());
    // A bad select inside the literal element is still rejected at start.
    let xsl2 = r#"<?xml version="1.0"?>
<doc xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xsl:version="1.0"><xsl:apply-templates select="1+"/></doc>
"#;
    let style2 = Stylesheet::compile(parse(xsl2.as_bytes()).unwrap()).unwrap();
    assert!(matches!(
        TransformContext::new(&style2, &src("<doc/>")),
        Err(Error::Stylesheet(_))
    ));
}

#[test]
fn element_namespace_attribute_dynamic() {
    // e2/bug-136: static name + dynamic namespace="{@n}".
    let xsl = sheet_ns(
        r#"<xsl:template match="item"><xsl:element name="foobar" namespace="{@n}"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<test><item n='urn:x'/></test>").unwrap();
    assert_eq!(ser(&out), "<foobar xmlns=\"urn:x\"/>\n");
}

#[test]
fn element_xmlns_uri_is_forbidden() {
    // e15: namespace = the xmlns URI → runtime error (the C's message says
    // "xsl:attribute" — a libxslt copy-paste bug).
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><xsl:element name="foo" namespace="http://www.w3.org/2000/xmlns/"/></xsl:template>"#,
        "",
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn element_xml_namespace_forces_xml_prefix() {
    // e21: namespace = the XML NS → <xml:foo/> (hidden binding, no decl).
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><xsl:element name="foo" namespace="http://www.w3.org/XML/1998/namespace"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<xml:foo/>\n");
}

#[test]
fn element_dynamic_empty_ns_undeclares() {
    // e20: namespace="{@missing}" → "" → the undeclare branch.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><root xmlns="urn:d"><xsl:element name="foo" namespace="{@missing}"/></root></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<root xmlns=\"urn:d\"><foo xmlns=\"\"/></root>\n"
    );
}

#[test]
fn element_prefixed_name_drops_prefix_when_ns_empty() {
    // s1: a prefixed name with an empty namespace drops the prefix — the
    // element is created with the LOCAL name only. Top-level (parent = the
    // document node) → the undeclare branch finds no element parent → no
    // declaration. (s7, with a parent default ns, undeclares instead — that
    // shape is a difftest case.)
    let xsl =
        sheet(r#"<xsl:template match="/"><xsl:element name="p:foo" namespace=""/></xsl:template>"#);
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<foo/>\n");
}

#[test]
fn element_xmlns_prefix_renames_to_ns_1() {
    // s3: a dynamic "xmlns:" prefix binds as "ns_1" (never "xmlns").
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><xsl:variable name="v">xmlns:foo</xsl:variable><xsl:element name="{$v}" namespace="urn:x"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<ns_1:foo xmlns:ns_1=\"urn:x\"/>\n");
}

#[test]
fn the_earlier_style_wins_regardless_of_priority() {
    // Cross-style priority conflicts do NOT happen: pattern.c:2483-2485
    // returns out of the chain loop, so the PRINCIPAL's `foo` (priority 0)
    // beats the import's `*` (priority 5) — the import is never consulted.
    // Earlier, the principal-only lookup missed `foo` and the
    // import's high-priority `*` applied instead.
    let dir = attr_scratch("chain-lookup-priority");
    std::fs::write(
        dir.join("inc.xsl"),
        sheet(r#"  <xsl:template match="*" priority="5">IMPORT</xsl:template>"#),
    )
    .unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["inc.xsl"],
            r#"  <xsl:template match="/">
    <out><xsl:apply-templates/></out>
  </xsl:template>
  <xsl:template match="foo">PRINCIPAL</xsl:template>"#,
        ),
    )
    .unwrap();
    // `<foo/>` is a DIRECT child of the document node, so it is the
    // candidate the `/` template's apply-templates visits.
    let out = run_attr_scratch(&dir, "<foo/>").unwrap();
    assert_eq!(ser(&out), "<out>PRINCIPAL</out>\n");
}

#[test]
fn the_last_declared_import_wins_between_imports() {
    // Precedence (xsltNextImport, imports.c:297-310): the LAST declared
    // import comes first, so its template is found before inc1's.
    let dir = attr_scratch("chain-lookup-order");
    std::fs::write(
        dir.join("inc1.xsl"),
        sheet(r#"  <xsl:template match="foo">FIRST</xsl:template>"#),
    )
    .unwrap();
    std::fs::write(
        dir.join("inc2.xsl"),
        sheet(r#"  <xsl:template match="foo">SECOND</xsl:template>"#),
    )
    .unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["inc1.xsl", "inc2.xsl"],
            r#"  <xsl:template match="/"><out><xsl:apply-templates/></out></xsl:template>"#,
        ),
    )
    .unwrap();
    let out = run_attr_scratch(&dir, "<doc><foo/></doc>").unwrap();
    assert_eq!(ser(&out), "<out>SECOND</out>\n");
}

#[test]
fn an_imported_template_carries_its_own_style_namespaces() {
    // The body runs from the OWNING style (transform.c:2923 `templ->style`):
    // the import's root declares `q`, and the literal result element inside
    // the imported template picks up the inherited declaration from the
    // import's stylesheet tree, not the principal's.
    let dir = attr_scratch("chain-lookup-ns");
    std::fs::write(
            dir.join("inc.xsl"),
            format!(
                "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"{XSLT}\" \
                 xmlns:q=\"urn:q\">\n  <xsl:template match=\"foo\"><q:out>Q</q:out></xsl:template>\n\
                 </xsl:stylesheet>\n"
            ),
        )
        .unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["inc.xsl"],
            r#"  <xsl:template match="/"><out><xsl:apply-templates/></out></xsl:template>"#,
        ),
    )
    .unwrap();
    let out = run_attr_scratch(&dir, "<doc><foo/></doc>").unwrap();
    assert_eq!(ser(&out), "<out><q:out xmlns:q=\"urn:q\">Q</q:out></out>\n");
}

#[test]
fn lre_own_namespace_declaration() {
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><foo:bar xmlns:foo="urn:foo">x</foo:bar></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<foo:bar xmlns:foo=\"urn:foo\">x</foo:bar>\n");
}

#[test]
fn lre_inherited_namespace_declaration() {
    // foo is declared on the stylesheet root → inheritedNs adds it to the
    // first-level LRE (probed: <foo:bar xmlns:foo="urn:foo">).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><foo:bar>x</foo:bar></xsl:template>"#,
        " xmlns:foo=\"urn:foo\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<foo:bar xmlns:foo=\"urn:foo\">x</foo:bar>\n");
}

#[test]
fn lre_inherited_unused_namespace() {
    // libxslt adds EVERY inherited declaration, even unused ones (probed:
    // xmlns:p on the root appears on the first-level LRE).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out/></xsl:template>"#,
        " xmlns:p=\"urn:p\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out xmlns:p=\"urn:p\"/>\n");
}

#[test]
fn lre_inherited_default_namespace() {
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out/></xsl:template>"#,
        " xmlns=\"urn:sd\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out xmlns=\"urn:sd\"/>\n");
}

#[test]
fn lre_nested_inherited_namespace_only_on_first_level() {
    // The inherited declaration lands on the FIRST-level LRE; the nested
    // foo:bar relies on the result-tree scope (probed).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><a><foo:bar>x</foo:bar></a></xsl:template>"#,
        " xmlns:foo=\"urn:foo\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<a xmlns:foo=\"urn:foo\"><foo:bar>x</foo:bar></a>\n"
    );
}

#[test]
fn lre_prefixed_attribute_namespace() {
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out foo:attr="v" xmlns:foo="urn:foo">t</out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:foo=\"urn:foo\" foo:attr=\"v\">t</out>\n"
    );
}

// --- The LRE path skips XSLT_NAMESPACE declarations ------- (xsltCopyNamespaceList,
// namespaces.c:770). All expected outputs probed against the oracle.

#[test]
fn lre_own_xsl_namespace_declaration_skipped() {
    // A NESTED LRE declaring xmlns:xsl — the skip applies at every depth
    // (probe lre-nested-xsl-decl: <out><inner>x</inner></out>).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><inner xmlns:xsl="http://www.w3.org/1999/XSL/Transform">x</inner></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out><inner>x</inner></out>\n");
}

#[test]
fn lre_root_xsl_namespace_declaration_skipped() {
    // The literal-result ROOT (REC/test-2.3-1 shape): xmlns:xsl is
    // skipped, xsl:version (an XSLT-ns attribute) is skipped by
    // copy_attributes, only the default ns remains (probe
    // lre-root-xsl-decl).
    let xsl = r#"<?xml version="1.0"?>
<html xsl:version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns="http://www.w3.org/TR/xhtml1/strict"><head><title>T</title></head><body><p>Total: <xsl:value-of select="expense-report/total"/></p></body></html>
"#;
    let out = run(xsl, "<expense-report><total>1234</total></expense-report>").unwrap();
    assert_eq!(
        ser(&out),
        "<html xmlns=\"http://www.w3.org/TR/xhtml1/strict\"><head><title>T</title></head><body><p>Total: 1234</p></body></html>\n"
    );
}

#[test]
fn xsl_copy_keeps_xsl_namespace_declaration() {
    // The ASYMMETRY: the non-LRE path
    // (xsltCopyNamespaceListInternal, transform.c:1461) does NOT skip —
    // xsl:copy of a source element declaring xmlns:xsl keeps it. Do not
    // "fix" copy_element_shallow to match the LRE path.
    let xsl = sheet_ns(
        r#"  <xsl:template match="root"><xsl:copy><xsl:apply-templates select="@*|node()"/></xsl:copy></xsl:template>"#,
        "",
    );
    let out = run(
        &xsl,
        "<root xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\"><child/></root>",
    )
    .unwrap();
    // <child/> matches no template → the built-in rules drop it (its
    // children are processed; there are none).
    assert_eq!(
        ser(&out),
        "<root xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\"/>\n"
    );
}

#[test]
fn lre_dedup_default_namespace_same_href() {
    // D4: the default ns dedups too (prefix "" in scope, same href).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out xmlns="urn:d"><inner xmlns="urn:d">x</inner></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out xmlns=\"urn:d\"><inner>x</inner></out>\n");
}

#[test]
fn lre_default_namespace_shadow_kept() {
    // E1: default ns with a different href is kept (shadowing).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out xmlns="urn:d"><inner xmlns="urn:e">x</inner></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns=\"urn:d\"><inner xmlns=\"urn:e\">x</inner></out>\n"
    );
}

// ------------------------------------------------------------------
// exclude-result-prefixes. Every expected output below was probed against the oracle (probe2.py
// ctrlA-ctrlF).
// ------------------------------------------------------------------

#[test]
fn erp_excluded_prefix_not_inherited() {
    // test-7.1.1-2 / bug-6- shape: the root's excluded prefix does NOT
    // leak onto the first-level LRE (xslt.c:1139-1142). Control: without
    // the exclusion it does (the pre-erp behaviour).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out>SUCCESS</out></xsl:template>"#,
        " xmlns:doc=\"urn:doc\" exclude-result-prefixes=\"doc\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out>SUCCESS</out>\n");
    let xsl2 = sheet_ns(
        r#"  <xsl:template match="/"><out>SUCCESS</out></xsl:template>"#,
        " xmlns:doc=\"urn:doc\"",
    );
    let out2 = run(&xsl2, "<doc/>").unwrap();
    assert_eq!(ser(&out2), "<out xmlns:doc=\"urn:doc\">SUCCESS</out>\n");
}

#[test]
fn erp_excluded_default_decl_not_inherited() {
    // ctrlA/ctrlB: the "#default" token excludes the default-ns decl from
    // the inherited list (a PREFIXED LRE isolates it from the binding
    // re-add — an unprefixed LRE would carry it anyway via its binding).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><p:out xmlns:p="urn:p">x</p:out></xsl:template>"#,
        " xmlns=\"urn:def\" exclude-result-prefixes=\"#default\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<p:out xmlns:p=\"urn:p\">x</p:out>\n");
    let xsl2 = sheet_ns(
        r#"  <xsl:template match="/"><p:out xmlns:p="urn:p">x</p:out></xsl:template>"#,
        " xmlns=\"urn:def\"",
    );
    let out2 = run(&xsl2, "<doc/>").unwrap();
    assert_eq!(
        ser(&out2),
        "<p:out xmlns:p=\"urn:p\" xmlns=\"urn:def\">x</p:out>\n"
    );
}

#[test]
fn erp_own_decl_different_href_kept() {
    // ctrlE/B3: the exclusion is HREF-based, not prefix-based — the same
    // prefix with a different (non-excluded) URI is kept.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out xmlns:foo="urn:other">x</out></xsl:template>"#,
        " xmlns:foo=\"urn:foo\" exclude-result-prefixes=\"foo\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out xmlns:foo=\"urn:other\">x</out>\n");
}

#[test]
fn erp_literal_result_root_keeps_own_excluded_decl() {
    // B4: the decl-move exempts the ROOT (`root != cur`, xslt.c:3573) —
    // a literal-result root keeps its own excluded decl. The
    // xsl:-qualified attribute itself is skipped by copy_attributes
    // (XSLT-ns attribute). Probe A5b/B4.
    let xsl = r#"<?xml version="1.0"?>
<out xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:doc="urn:doc"
     xsl:version="1.0" xsl:exclude-result-prefixes="doc">x</out>
"#;
    let out = run(xsl, "<r/>").unwrap();
    assert_eq!(ser(&out), "<out xmlns:doc=\"urn:doc\">x</out>\n");
}

#[test]
fn erp_node_level_attr_does_not_affect_inheritance() {
    // test-7.1.1-3 shape: an xsl:exclude-result-prefixes on an LRE (the
    // per-node site, xslt.c:3564) is NOT ported — and per the C it cannot
    // affect the inherited list anyway (the scoped push is popped before
    // xsltGetInheritedNsList runs; probe C3: the decl still leaks onto
    // <out>). The attribute itself is an XSLT-ns attribute → skipped.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out xsl:exclude-result-prefixes="doc">SUCCESS</out></xsl:template>"#,
        " xmlns:doc=\"urn:doc\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out xmlns:doc=\"urn:doc\">SUCCESS</out>\n");
}

// ------------------------------------------------------------------
// Extension elements + xsl:fallback. Every expected output below was probed against the oracle.
// ------------------------------------------------------------------

#[test]
fn extension_element_with_fallback_runs_its_children() {
    // bug-220 / probe A: the fallback's children run INSTEAD of the
    // extension element (transform.c:2855-2866); the element's own
    // children (ext:f) are skipped.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><r><ext:e><xsl:fallback><fallback/></xsl:fallback><ext:f/></ext:e></r></xsl:template>"#,
        " xmlns:ext=\"urn:ext\" extension-element-prefixes=\"ext\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r><fallback/></r>\n");
}

#[test]
fn extension_runs_every_fallback_child() {
    // probe H: EVERY xsl:fallback child runs, in order (:2857-2866).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><r><ext:e><xsl:fallback>one</xsl:fallback><xsl:fallback>two</xsl:fallback></ext:e></r></xsl:template>"#,
        " xmlns:ext=\"urn:ext\" extension-element-prefixes=\"ext\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r>onetwo</r>\n");
}

// ------------------------------------------------------------------
// The HOST-EXTENSION hook (the ext-ELEMENT dispatch's engine
// side): when the native EXSLT registry misses a marked extension element,
// the engine consults [`HostExtHook`] BEFORE the fallback/error road.
// ------------------------------------------------------------------

#[test]
fn the_host_ext_hook_runs_a_host_transform_at_the_live_insert_point() {
    // transform.c:2828-2906 — the hook IS the registered module's transform
    // callback: it receives the element node, the context node and the ns
    // URI, writes into `ctxt->insert` (the LIVE result point) and returns
    // `Some(Ok(()))` — the engine then skips the element's children and
    // carries on (:2906). No "failed to find extension" is logged.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><r><ext:e>own children</ext:e></r></xsl:template>"#,
        " xmlns:ext=\"urn:ext\" extension-element-prefixes=\"ext\"",
    );
    let style = compile(&xsl);
    let doc = src("<doc/>");
    let mut ctx = TransformContext::new(&style, &doc).unwrap();
    let seen: Arc<std::sync::Mutex<Vec<(String, String, String)>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen_hook = Arc::clone(&seen);
    let hook: HostExtHook = Arc::new(move |c: &TransformContext, _ctx_node, cur, href| {
        let name = c.style.doc.get(cur).name.clone();
        let ctx_name = c.style.doc.get(_ctx_node).name.clone();
        seen_hook
            .lock()
            .unwrap()
            .push((name, href.to_string(), ctx_name));
        // Write into the LIVE insert point — what a host C callback does with
        // `ctxt->insert` (this code exposes it across the boundary).
        let insert = c.insert.get();
        c.output.borrow_mut().push_text(insert, "host");
        Some(Ok(()))
    });
    ctx.host_ext = Some(hook);
    ctx.run().unwrap();
    // The hook's write landed at the element's position; the element's own
    // children were skipped.
    assert_eq!(ser(&ctx.output.borrow()), "<r>host</r>\n");
    let seen = seen.lock().unwrap();
    // The context node is the INPUT document root (transform.c:6001 — the
    // run starts there), whose name is empty; the element itself is `e` in
    // the `urn:ext` URI.
    assert_eq!(
        seen.as_slice(),
        &[("e".to_string(), "urn:ext".to_string(), String::new())],
        "{seen:?}"
    );
    // The fallback/error road never fired — nothing was logged.
    assert!(ctx.doc_failures.borrow().log.is_empty());
}

#[test]
fn a_host_ext_hook_that_returns_none_keeps_the_fallback_road() {
    // `None` — the element is NOT in the host registry either, so the fallback/error road runs
    // unchanged (transform.c:2843-2873): the
    // xsl:fallback's children execute.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><r><ext:e><xsl:fallback>FB</xsl:fallback></ext:e></r></xsl:template>"#,
        " xmlns:ext=\"urn:ext\" extension-element-prefixes=\"ext\"",
    );
    let style = compile(&xsl);
    let doc = src("<doc/>");
    let mut ctx = TransformContext::new(&style, &doc).unwrap();
    let hook: HostExtHook = Arc::new(|_c, _n, _cur, _href| None);
    ctx.host_ext = Some(hook);
    ctx.run().unwrap();
    assert_eq!(ser(&ctx.output.borrow()), "<r>FB</r>\n");
}

#[test]
fn unregistered_prefix_is_a_plain_literal_result() {
    // probe U: the prefix is declared but NOT registered → plain LRE copy.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><ex:test xmlns:ex="urn:ext"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<ex:test xmlns:ex=\"urn:ext\"/>\n");
}

// ------------------------------------------------------------------
// An xsl-namespace element whose name is NOT a known
// instruction (preproc.c:2335-2339 warns, psvi stays NULL) takes the
// uncompiled path — transform.c:2741-2756 applies its xsl:fallback
// children; "was not compiled" is stderr-only, so even an unknown element
// WITHOUT a fallback is NOT an error (contrast the extension arm, which
// errors when no fallback is found).
// ------------------------------------------------------------------

#[test]
fn unknown_xsl_element_with_fallback_runs_its_children() {
    // bug-60 shape: <xsl:foo-of> is unknown → its xsl:fallback children run
    // INSTEAD of the element; the element's own non-fallback children are
    // skipped (transform.c:2756 goto skip_children).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><r><xsl:foo-of><xsl:fallback>FB</xsl:fallback><own/></xsl:foo-of></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r>FB</r>\n");
}

#[test]
fn unknown_xsl_element_runs_every_fallback() {
    // EVERY xsl:fallback child runs, in order (transform.c:2857-2866 via
    // xsltApplyFallbacks).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><r><xsl:bogus><xsl:fallback>one</xsl:fallback><xsl:fallback>two</xsl:fallback></xsl:bogus></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r>onetwo</r>\n");
}

#[test]
fn split_answers_a_node_set_and_casts_every_argument_type() {
    // split.1's shapes; strings.c:155 — xmlXPathPopString casts every type
    // (oracle: split(12.5) → "12.5", tokenize(//doc, ' ') uses the
    // string-value).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:copy-of select="str:split('a, simple, list', ', ')"/><xsl:copy-of select="str:split('data math str')"/><xsl:copy-of select="str:split(//doc)"/></out></xsl:template>"#,
        STR,
    );
    assert_eq!(
        ser(&run(&xsl, "<doc><p>x y</p></doc>").unwrap()),
        "<out><token>a</token><token>simple</token><token>list</token><token>data</token><token>math</token><token>str</token><token>x</token><token>y</token></out>\n"
    );
    // The empty string answers an EMPTY node-set (no tokens at all).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:copy-of select="str:split('', ',')"/><xsl:copy-of select="str:tokenize('', ' ')"/><xsl:value-of select="count(str:split('', ','))"/></out></xsl:template>"#,
        STR,
    );
    assert_eq!(ser(&run(&xsl, "<doc/>").unwrap()), "<out>0</out>\n");
}

#[test]
fn replace_scan_inserts_an_empty_patterns_replacement_per_character() {
    // strings.c:737-745 — the `i_empty` arm: the replacement is emitted
    // after every run of characters that was NOT part of a match, but NOT
    // at position 0 (`start < src`) and NOT at the very end (the loop stops
    // at the NUL; the tail add at :764 has no insertion arm).
    assert_eq!(
        replace_scan("foo", &str_vec(&[""]), &str_vec(&["baz"])),
        "fbazobazo"
    );
    assert_eq!(
        replace_scan("foo", &str_vec(&[""]), &str_vec(&["X"])),
        "fXoXo"
    );
    assert_eq!(
        replace_scan("ab", &str_vec(&[""]), &str_vec(&["XY"])),
        "aXYb"
    );
    // The advance is per CHARACTER (:747, xmlUTF8Strsize(src, 1)).
    assert_eq!(replace_scan("aé", &str_vec(&[""]), &str_vec(&["X"])), "aXé");
    // :682-683 takes the FIRST empty pattern; :709-710 disables the WHOLE
    // insertion when ITS replacement is empty — a later non-empty one does
    // not revive it (oracle: search {'',''} with replace {'','W'} leaves
    // 'abc' unchanged).
    assert_eq!(
        replace_scan("foo", &str_vec(&["", ""]), &str_vec(&["", "W"])),
        "foo"
    );
    // An empty pattern mixed with real ones — :672-707's per-index loop.
    assert_eq!(
        replace_scan("abc", &str_vec(&["a", "", "c"]), &str_vec(&["X", "Y", "Z"])),
        "XbZ"
    );
}

#[test]
fn replace_takes_per_argument_node_sets() {
    // strings.c:613-630 / :685-701 — the search argument decides `n`; the
    // replace argument supplies one replacement per pattern and NOTHING for
    // the patterns beyond its own length. Oracle answers: "XbZ" (p={a,'',c}
    // q={X,Y,Z}), "Zb" (p={a,'',c}, replace='Z' → only the first slot),
    // "aXc" (search='b', q={X,Y,Z} → the first node) and "Xb" (q shortened
    // to {X}).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:copy-of select="str:replace('abc', //p, //q)"/><xsl:copy-of select="str:replace('abc', //p, 'Z')"/><xsl:copy-of select="str:replace('abc', 'b', //q)"/></out></xsl:template>"#,
        STR,
    );
    let input = "<doc><p>a</p><p/><p>c</p><q>X</q><q>Y</q><q>Z</q></doc>";
    assert_eq!(ser(&run(&xsl, input).unwrap()), "<out>XbZZbaXc</out>\n");
    // Fewer replace nodes than search nodes — the extra slots are NULL.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:copy-of select="str:replace('abc', //p, //q)"/></out></xsl:template>"#,
        STR,
    );
    let input = "<doc><p>a</p><p/><p>c</p><q>X</q></doc>";
    assert_eq!(ser(&run(&xsl, input).unwrap()), "<out>Xb</out>\n");
}

#[test]
fn replace_with_an_empty_node_set_answers_the_string_or_deletes() {
    // strings.c:643-645 — an EMPTY search node-set (n <= 0) answers the
    // string ITSELF; an EMPTY replace node-set leaves every slot NULL, so
    // the match is DELETED (rlen 0). Oracle: "abc" and "ac".
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:copy-of select="str:replace('abc', str:tokenize('',' '), 'X')"/><xsl:copy-of select="str:replace('abc','b',str:tokenize('',' '))"/></out></xsl:template>"#,
        STR,
    );
    assert_eq!(ser(&run(&xsl, "<doc/>").unwrap()), "<out>abcac</out>\n");
}

#[test]
fn replace_casts_every_argument_type_to_its_string_value() {
    // strings.c:637 — `xmlXPathPopString` on the first argument casts every
    // type. Oracle: 12.5 → "12X", true() → "tXue", //doc → "Xbc".
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:copy-of select="str:replace(12.5,'.5','X')"/><xsl:copy-of select="str:replace(true(),'r','X')"/><xsl:copy-of select="str:replace(//doc,'a','X')"/></out></xsl:template>"#,
        STR,
    );
    assert_eq!(
        ser(&run(&xsl, "<doc>abc</doc>").unwrap()),
        "<out>12XtXueXbc</out>\n"
    );
}

#[test]
fn cdata_unbound_lines_blank_runs_and_odd_tokens() {
    // `xmlIsBlank_ch` is 0x20/0x09-0x0A/0x0D, and runs of them are ONE
    // separator (probed m4: spaces, a tab and a newline all split).
    assert_eq!(
        cdata_unbound_lines("  uu:c\t\tvv:d\r\n  ", nothing_bound),
        vec![
            "uu:c : no namespace bound to prefix uu".to_string(),
            "vv:d : no namespace bound to prefix vv".to_string()
        ]
    );
    // An EMPTY local part (:886-888 prints `qname` ":" "" ) and a token with
    // TWO colons keep the WHOLE value in front.
    assert_eq!(
        cdata_unbound_lines("zz: zz:aa:bb", nothing_bound),
        vec![
            "zz: : no namespace bound to prefix zz".to_string(),
            "zz:aa:bb : no namespace bound to prefix zz".to_string()
        ]
    );
}

#[test]
fn cdata_matches_exact_name_ns_pair() {
    // xmlHashLookup2(target->name, target->ns ? href : NULL) (:913-918) —
    // the pair must match EXACTLY: the name-only entry does not catch the
    // namespaced element.
    let xsl = sheet(
        r#"<xsl:output cdata-section-elements="out"/><xsl:template match="/"><r xmlns:q="urn:q"><q:out>x</q:out><out>y</out></r></xsl:template>"#,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    let r = out.children(out.root())[0];
    let qout = out.children(r)[0];
    let plain = out.children(r)[1];
    let qt = out.children(qout)[0];
    let pt = out.children(plain)[0];
    assert!(
        !out.get(qt).cdata,
        "namespaced element must NOT match the name-only entry"
    );
    assert!(out.get(pt).cdata);
}

// ------------------------------------------------------------------
// The RUNTIME AVT (`xsltEvalAttrValueTemplate`, templates.c:281-441) on the document element's
// attributes. Every probe below is from our probes against the oracle.
// ------------------------------------------------------------------

#[test]
fn avt_href_expressions_are_evaluated() {
    // templates.c:336-353 — `{1}` is an XPath expression,
    // evaluated against the INPUT tree with the STYLESHEET's prefix map,
    // so the file is named after its value.
    let path = tmp_path("1x");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xt:document href="../../target/extdoc-ut-{1}x.xml">d</xt:document></r></xsl:template>"#,
        XT,
    );
    run(&xsl, "<doc/>").unwrap();
    assert!(read_path(&path).starts_with("<?xml"));
}

#[test]
fn avt_href_escaped_braces_stay_literal() {
    // templates.c:297-303 — `{{x}}` is the LITERAL "{x}", which
    // the URL then escapes. This is the route the old literal-only test
    // took for an unescaped `{x}`; now `{x}` evaluates instead.
    // The escaping is UNDONE at the open
    // (xmlIO-2.11.9.c:2638-2650), so the file on disk carries the braces.
    let escaped = "../../target/extdoc-ut-%7Bx%7D.xml";
    let path = "../../target/extdoc-ut-{x}.xml";
    let _guard = FileGuard(path.to_string());
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xt:document href="../../target/extdoc-ut-{{x}}.xml">d</xt:document></r></xsl:template>"#,
        XT,
    );
    run(&xsl, "<doc/>").unwrap();
    assert!(read_path(path).starts_with("<?xml"));
    assert!(
        !std::path::Path::new(escaped).exists(),
        "the escaped name must NOT be written: {escaped}"
    );
}

#[test]
fn an_import_still_wins_over_a_later_chain_style() {
    // the include rule must NOT leak into the
    // import chain. An imported doc is its own style, walked AFTER the
    // principal with FIRST-WINS (variables.c:1287/:1338, general/bug-62),
    // so the principal's value wins even though the import registers later.
    let dir = import_chain_dir(
        "m226e-import-guard",
        &[
            (
                "style.xsl",
                r#"<xsl:param name="p" select="'P'"/>
<xsl:template match="/"><out><xsl:value-of select="$p"/></out></xsl:template>"#,
            ),
            ("sub/imp.xsl", r#"<xsl:param name="p" select="'IMP'"/>"#),
        ],
    );
    let style = compile_chain_dir(&dir);
    let gc = build_global_chain(&style.import_chain());
    assert_eq!(gc.len(), 1);
    assert_eq!(gc[0].0, DeclOwner::Chain(0));
    assert_eq!(text_of(&run_attr_scratch(&dir, "<page/>").unwrap()), "P");
}

#[test]
fn xptr_ns_resolver_reads_the_registration_map() {
    // The borrowed resolver the XPointer evaluator runs over.
    let mut ns = BTreeMap::new();
    ns.insert("t".to_string(), "urn:t".to_string());
    let r = XptrNs(&ns);
    assert_eq!(r.lookup("t"), Some("urn:t"));
    assert_eq!(r.lookup("x"), None);
}

// ------------------------------------------------------------------
// xsl:copy. Every expected output below was probed against the oracle (our probes runs the SAME
// stylesheets and inputs through the real libxslt) — not guessed from the C source.
// ------------------------------------------------------------------

#[test]
fn copy_identity_transform_matches_the_oracle() {
    // The canonical identity stylesheet (tests/cases/identity): one
    // template covers element/attribute/text/comment/PI — the whole
    // xsltCopy switch in one run.
    let xsl = sheet(
        r#"  <xsl:template match="@*|node()"><xsl:copy><xsl:apply-templates select="@*|node()"/></xsl:copy></xsl:template>"#,
    );
    let out = run(
        &xsl,
        "<doc a=\"1\"><item>hello</item><!-- c --><?pi data?></doc>",
    )
    .unwrap();
    assert_eq!(
        ser(&out),
        "<doc a=\"1\"><item>hello</item><!-- c --><?pi data?></doc>\n"
    );
}

#[test]
fn copy_attr_dedups_by_name_and_uri_last_wins() {
    // xmlSetNsProp dedup (transform.c:1196-1199): two attributes with the same local name and the
    // same namespace URI collapse to ONE in the result — the LAST copy wins and carries its prefix
    // binding. The cross-prefix redefinition is ERROR-level (fatal in the main document, TOLERATED
    // inside general-entity content), so the inputs ride an entity. Probed against the oracle (our
    // probes cross-prefix and probe2.py rev-qp/three/diff-uri).
    let xsl = sheet(
        r#"  <xsl:template match="@*|node()"><xsl:copy><xsl:apply-templates select="@*|node()"/></xsl:copy></xsl:template>"#,
    );
    let ent = |body: &str| format!("<!DOCTYPE doc [\n<!ENTITY e \"{body}\">\n]>\n<w>&e;</w>");
    // same local name + same URI -> one attribute, the LAST prefix wins
    let out = run(
        &xsl,
        &ent("<r xmlns:p='urn:u' xmlns:q='urn:u' p:x='1' q:x='2'/>"),
    )
    .unwrap();
    assert_eq!(
        ser(&out),
        "<w><r xmlns:p=\"urn:u\" xmlns:q=\"urn:u\" q:x=\"2\"/></w>\n"
    );
    // different URIs -> no dedup, both kept
    let out = run(
        &xsl,
        &ent("<r xmlns:p='urn:u' xmlns:q='urn:v' p:x='1' q:x='2'/>"),
    )
    .unwrap();
    assert_eq!(
        ser(&out),
        "<w><r xmlns:p=\"urn:u\" xmlns:q=\"urn:v\" p:x=\"1\" q:x=\"2\"/></w>\n"
    );
    // same local name, one bound one unbound -> ns-presence differs, kept
    let out = run(&xsl, &ent("<r xmlns:p='urn:u' p:x='1' x='2'/>")).unwrap();
    assert_eq!(
        ser(&out),
        "<w><r xmlns:p=\"urn:u\" p:x=\"1\" x=\"2\"/></w>\n"
    );
}

#[test]
fn copy_pi_preserves_the_content_form() {
    // xmlNewDocPI passes node->content VERBATIM (transform.c:3975):
    // `<?pi?>` (NULL content) and `<?pi ?>` (empty content) stay distinct
    // through the copy — the serializer distinguishes them.
    let xsl = sheet(
        r#"  <xsl:template match="*|processing-instruction()"><xsl:copy><xsl:apply-templates/></xsl:copy></xsl:template>"#,
    );
    let out = run(&xsl, "<doc><?pi?></doc>").unwrap();
    assert_eq!(ser(&out), "<doc><?pi?></doc>\n");
    let out = run(&xsl, "<doc><?pi ?></doc>").unwrap();
    assert_eq!(ser(&out), "<doc><?pi ?></doc>\n");
}

#[test]
fn copy_text_arm_merges_into_the_insert_point() {
    // xsltCopyText (:3933) — the content merges into a preceding text
    // sibling (push_text).
    let xsl = sheet(
        r#"  <xsl:template match="doc"><xsl:apply-templates select="text()"/></xsl:template>
  <xsl:template match="text()"><xsl:copy/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc>hello</doc>").unwrap();
    assert_eq!(text_of(&out), "hello");
}

#[test]
fn copy_element_carries_own_declarations_and_bindings() {
    // p:doc declares p="urn:p"; p:item redeclares p="urn:q" — the copy of
    // p:item keeps its own declaration (the parent copy has the OTHER
    // href, so it is not in scope) and binds to it (:1358-1396).
    let xsl = sheet(
        r#"  <xsl:template match="*"><xsl:copy><xsl:apply-templates/></xsl:copy></xsl:template>"#,
    );
    let out = run(
        &xsl,
        "<p:doc xmlns:p=\"urn:p\"><p:item xmlns:p=\"urn:q\">x</p:item></p:doc>",
    )
    .unwrap();
    assert_eq!(
        ser(&out),
        "<p:doc xmlns:p=\"urn:p\"><p:item xmlns:p=\"urn:q\">x</p:item></p:doc>\n"
    );
}

#[test]
fn copy_reuses_an_in_scope_declaration() {
    // b redeclares t="urn:t" — already in scope above the copy with the
    // same href → xsltCopyNamespaceListInternal skips it (:1487-1492).
    let xsl = sheet(
        r#"  <xsl:template match="*"><xsl:copy><xsl:apply-templates/></xsl:copy></xsl:template>"#,
    );
    let out = run(&xsl, "<a xmlns:t=\"urn:t\"><b xmlns:t=\"urn:t\">x</b></a>").unwrap();
    assert_eq!(ser(&out), "<a xmlns:t=\"urn:t\"><b>x</b></a>\n");
}

#[test]
fn copy_attribute_occupied_prefix_gets_a_unique_one() {
    // The attr is bound to t="urn:q" but the target r declares
    // t="urn:t" itself → the prefix is occupied and no in-scope decl
    // carries that href → declare_new_prefix generates t_1
    // (namespaces.c:444-457/560-587). Probed: the oracle emits
    // `t_1:attr="v"` — the attr's LOCAL name with the new prefix.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><r xmlns:t="urn:t"><xsl:apply-templates select="//e/@*"/></r></xsl:template>
  <xsl:template match="@*"><xsl:copy/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<e xmlns:t=\"urn:q\" t:attr=\"v\"/>").unwrap();
    assert_eq!(
        ser(&out),
        "<r xmlns:t=\"urn:t\" xmlns:t_1=\"urn:q\" t_1:attr=\"v\"/>\n"
    );
}

#[test]
fn copy_attribute_reuses_the_in_scope_href() {
    // Same setup, but u="urn:q" is in scope on the target → the desperate
    // xmlSearchNsByHref (:455) finds it and the attr binds to u instead of
    // generating a new prefix.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><r xmlns:t="urn:t" xmlns:u="urn:q"><xsl:apply-templates select="//e/@*"/></r></xsl:template>
  <xsl:template match="@*"><xsl:copy/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<e xmlns:t=\"urn:q\" t:attr=\"v\"/>").unwrap();
    assert_eq!(
        ser(&out),
        "<r xmlns:t=\"urn:t\" xmlns:u=\"urn:q\" u:attr=\"v\"/>\n"
    );
}

#[test]
fn copy_undeclared_default_ns_stays_undeclared() {
    // The source f declares xmlns="" itself; under the bound g the C's
    // undeclare path finds it already undeclared on the copy and adds
    // NOTHING (namespaces.c:358-383) — the old code would have added a
    // second xmlns="".
    let xsl = sheet_ns(
        r#"  <xsl:template match="f"><xsl:copy/></xsl:template>
  <xsl:template match="/"><g xmlns="urn:g"><xsl:apply-templates select="//f"/></g></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<e xmlns=\"urn:e\"><f xmlns=\"\">x</f></e>").unwrap();
    assert_eq!(ser(&out), "<g xmlns=\"urn:g\"><f xmlns=\"\"/></g>\n");
}

#[test]
fn copy_of_a_document_node_copies_nothing() {
    // xsltCopy on a DOCUMENT context node copies nothing (:3935-3937) but
    // still runs the instruction's children (:4000-4009).
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:copy><x>text</x></xsl:copy></xsl:template>"#);
    let out = run(&xsl, "<e/>").unwrap();
    assert_eq!(ser(&out), "<x>text</x>\n");
}

// ------------------------------------------------------------------
// xsl:copy-of
// ------------------------------------------------------------------

#[test]
fn copy_of_copies_an_element_deep() {
    // xsltCopyOf (:4454) → xsltCopyTree: the whole subtree (element,
    // attributes, children, text).
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:copy-of select="doc"/></xsl:template>"#);
    let out = run(&xsl, "<doc a=\"1\"><child>text</child></doc>").unwrap();
    assert_eq!(ser(&out), "<doc a=\"1\"><child>text</child></doc>\n");
}

#[test]
fn copy_of_a_document_node_copies_its_children() {
    // :4446-4450 — a DOCUMENT node copies its children (not itself).
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:copy-of select="/"/></xsl:template>"#);
    let out = run(&xsl, "<doc><a/> <b/></doc>").unwrap();
    assert_eq!(ser(&out), "<doc><a/> <b/></doc>\n");
}

#[test]
fn copy_of_an_attribute_node() {
    // :4451-4453 — an ATTRIBUTE node is shallow-copied onto the insert.
    let xsl =
        sheet(r#"  <xsl:template match="/"><w><xsl:copy-of select="doc/@a"/></w></xsl:template>"#);
    let out = run(&xsl, "<doc a=\"v\"/>").unwrap();
    // <w> is a literal result element, so it inherits the stylesheet's
    // xmlns:p declaration (the XSLT ns is excluded from the result).
    assert_eq!(ser(&out), "<w xmlns:p=\"urn:p\" a=\"v\"/>\n");
}

#[test]
fn copy_of_scalars_cast_to_string() {
    // :4483-4495 — a non-node-set, non-RTF result is cast to string.
    let cases = [("'hello'", "hello"), ("4.5", "4.5"), ("true()", "true")];
    for (sel, expected) in cases {
        let xsl = sheet(&format!(
            r#"  <xsl:template match="/"><xsl:copy-of select="{sel}"/></xsl:template>"#
        ));
        let out = run(&xsl, "<doc/>").unwrap();
        assert_eq!(text_of(&out), expected, "select={sel:?}");
    }
}

#[test]
fn copy_of_an_empty_node_set_writes_nothing() {
    // :4436 — an empty node list copies nothing.
    let xsl =
        sheet(r#"  <xsl:template match="/"><xsl:copy-of select="doc/nothing"/></xsl:template>"#);
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "");
}

#[test]
fn copy_of_a_scalar_is_escaped() {
    // The scalar branch (:4494) writes with noescape = 0 — NO DOE. A text
    // NODE keeps its source marker, but a scalar string is always escaped.
    let xsl =
        sheet(r#"  <xsl:template match="/"><xsl:copy-of select="doc/text()"/></xsl:template>"#);
    let out = run(&xsl, "<doc>&lt;raw&gt;</doc>").unwrap();
    assert_eq!(ser(&out), "&lt;raw&gt;\n");
}

#[test]
fn copy_of_merges_adjacent_text() {
    // push_text_marked merges adjacent unmarked text in the result tree.
    let xsl =
        sheet(r#"  <xsl:template match="/"><xsl:copy-of select="doc/text()"/></xsl:template>"#);
    let out = run(&xsl, "<doc>a<t/>b</doc>").unwrap();
    assert_eq!(text_of(&out), "ab");
}

#[test]
fn copy_of_copies_comments_and_pis_in_a_subtree() {
    // :1641-1642 fall through to xmlDocCopyNode — the PI/comment is copied
    // verbatim (name + content).
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:copy-of select="doc"/></xsl:template>"#);
    let out = run(&xsl, "<doc><!--c--><?pi p?><e/></doc>").unwrap();
    assert_eq!(ser(&out), "<doc><!--c--><?pi p?><e/></doc>\n");
}

#[test]
fn copy_of_keeps_colliding_attributes_no_dedup() {
    // xsltCopyAttrListNoOverwrite (:1290-1297) uses xmlNewNsProp — NO
    // dedup. Two attributes with the same local name but different
    // namespaces are BOTH kept (the asymmetry vs xmlSetNsProp).
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:copy-of select="doc"/></xsl:template>"#);
    let out = run(
        &xsl,
        "<doc xmlns:a=\"urn:a\" xmlns:b=\"urn:b\" a:x=\"1\" b:x=\"2\"/>",
    )
    .unwrap();
    let s = ser(&out);
    assert!(s.contains("x=\"1\""), "missing first attr: {s}");
    assert!(s.contains("x=\"2\""), "missing second attr: {s}");
}

#[test]
fn copy_of_keeps_an_xsl_namespace_declaration() {
    // The PLAN NOTE: copy-of does NOT skip XSLT_NAMESPACE declarations — it
    // goes through xsltCopyNamespaceListInternal (no skip), unlike the LRE
    // path. Probed: copy-of of a source declaring xmlns:xsl KEEPS it.
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:copy-of select="doc"/></xsl:template>"#);
    let out = run(
        &xsl,
        "<doc xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\"/>",
    )
    .unwrap();
    assert!(
        ser(&out).contains("http://www.w3.org/1999/XSL/Transform"),
        "xsl decl dropped: {}",
        ser(&out)
    );
}

#[test]
fn copy_of_a_nested_element_copies_in_scope_namespaces() {
    // :1710-1767 — a top-level node-set entry that is NESTED in the source
    // (its parent is an element) picks up its ancestors' in-scope
    // declarations via xmlGetNsList (innermost-first, prefix-deduped).
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:copy-of select="//b"/></xsl:template>"#);
    let out = run(&xsl, "<a xmlns:x=\"urn:x\"><b/></a>").unwrap();
    assert!(
        ser(&out).contains("urn:x"),
        "in-scope ns lost: {}",
        ser(&out)
    );
}

#[test]
fn copy_namespace_node_scenarios() {
    // xsltShallowCopyNsNode (transform.c:1517-1607). The xsl:copy CONTEXT-NODE road is unreachable
    // from a stylesheet template today (probed: no pattern matches a namespace node and the default
    // rules drop them), so the arm is tested directly — but the xsl:copy-of road IS reachable
    // (probed: `select="…namespace::*"` feeds ns nodes straight to :1659, and the children arm
    // there LOGS and continues). for-each select="namespace::*" or exsl:node-set can also put a
    // namespace node in the context.
    let xsl = sheet(r#"  <xsl:template match="doc"/>"#);
    let style = compile(&xsl);
    let input = src("<a xmlns:t=\"urn:t\" xmlns=\"urn:d\"/>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    let inst = style.registry.templates[0].elem;
    let a = input.first_child(input.root()).unwrap();
    let ns_t = input.namespace_decl(a, "t").unwrap();
    let ns_d = input.namespace_decl(a, "").unwrap();
    let root = ctx.output.borrow().root();

    // (a) a fresh unbound element gets the declaration (:1599).
    let w = ctx.output.borrow_mut().new_element(root, "w");
    ctx.insert.set(w);
    ctx.copy_node(ns_t, inst).unwrap();
    assert_eq!(ctx.output.borrow().resolve_namespace(w, "t"), Some("urn:t"));

    // (b) the same prefix with the same href already on the element →
    // nothing (:1582-1583).
    let w2 = ctx.output.borrow_mut().new_element(root, "w2");
    ctx.output.borrow_mut().add_namespace(w2, "t", "urn:t");
    ctx.insert.set(w2);
    ctx.copy_node(ns_t, inst).unwrap();
    assert_eq!(ctx.output.borrow().namespace_declarations(w2).len(), 1);

    // (c) the same prefix with a DIFFERENT href → occupied → nothing (the
    // MSXML behaviour the C comment documents, :1549/:1601-1606).
    let w3 = ctx.output.borrow_mut().new_element(root, "w3");
    ctx.output.borrow_mut().add_namespace(w3, "t", "urn:q");
    ctx.insert.set(w3);
    ctx.copy_node(ns_t, inst).unwrap();
    let decls = ctx.output.borrow().namespace_declarations(w3).to_vec();
    assert_eq!(decls.len(), 1);
    assert_eq!(
        ctx.output.borrow().get(decls[0]).value.as_deref(),
        Some("urn:q")
    );

    // (d) in scope above the element with the equal href → nothing
    // (:1590-1592).
    let v = ctx.output.borrow_mut().new_element(root, "v");
    ctx.output.borrow_mut().add_namespace(v, "t", "urn:t");
    let w4 = ctx.output.borrow_mut().new_element(v, "w4");
    ctx.insert.set(w4);
    ctx.copy_node(ns_t, inst).unwrap();
    assert_eq!(ctx.output.borrow().namespace_declarations(w4).len(), 0);

    // (e) the default ns on an UNBOUND element → nothing (:1552-1562).
    let w5 = ctx.output.borrow_mut().new_element(root, "w5");
    ctx.insert.set(w5);
    ctx.copy_node(ns_d, inst).unwrap();
    assert_eq!(ctx.output.borrow().namespace_declarations(w5).len(), 0);

    // (f) the default ns on a BOUND element → not skipped; nothing in
    // scope declares "" → a fresh declaration.
    let w6 = ctx.output.borrow_mut().new_element(root, "w6");
    let bind = ctx.output.borrow_mut().add_namespace(w6, "b", "urn:b");
    ctx.output.borrow_mut().set_namespace(w6, Some(bind));
    ctx.insert.set(w6);
    ctx.copy_node(ns_d, inst).unwrap();
    let decls = ctx.output.borrow().namespace_declarations(w6).to_vec();
    assert_eq!(decls.len(), 2);
    assert_eq!(ctx.output.borrow().get(decls[1]).name, "");
    assert_eq!(
        ctx.output.borrow().get(decls[1]).value.as_deref(),
        Some("urn:d")
    );
}

#[test]
fn avt_keeps_literal_text_around_the_expression() {
    let xsl = sheet_ns(
        r#"<xsl:variable name="x" select="'v'"/>
<xsl:template match="/"><foo a="pre{$x}mid{$x}post"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<foo a=\"prevmidvpost\"/>\n");
}

#[test]
fn avt_escaped_braces_stay_literal() {
    // probe p1 (bug-26-) and p2-b126-d/e/f.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><foo a="{{escaped curly brackets}}"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<foo a=\"{escaped curly brackets}\"/>\n");

    let xsl = sheet_ns(
        r#"<xsl:variable name="x" select="'val'"/>
<xsl:template match="/"><foo e="{{{$x}}}"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<foo e=\"{val}\"/>\n");

    let xsl = sheet_ns(
        r#"<xsl:variable name="x" select="'val'"/>
<xsl:template match="/"><foo d="{{$x}}"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<foo d=\"{$x}\"/>\n");
}

#[test]
fn avt_uses_the_context_node_not_the_literal_element() {
    // probe p13/r11: `@x` reads the CONTEXT node's attributes (the C sets
    // `xpathCtxt->node = ctxt->node`, templates.c:149) — the LRE's own
    // attributes are NOT visible, and the document node has no name.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><foo x="1" y="{@x}" a="{name()}"/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<foo x=\"1\" y=\"\" a=\"\"/>\n");
}

// --- xsl:for-each / xsl:if / xsl:choose ---------------------------

#[test]
fn for_each_runs_the_body_once_per_selected_node() {
    let xsl = sheet(
        r#"  <xsl:template match="/">
    <xsl:for-each select="doc/*"><xsl:value-of select="name()"/>:<xsl:value-of select="."/></xsl:for-each>
  </xsl:template>"#,
    );
    let out = run(&xsl, "<doc><a>x</a><b>y</b></doc>").unwrap();
    assert_eq!(text_of(&out), "a:xb:y");
}

#[test]
fn if_true_runs_the_body_and_false_does_not() {
    let xsl = sheet(
        r#"  <xsl:template match="/">[<xsl:if test="count(doc/a)"><xsl:value-of select="'Y'"/></xsl:if>]</xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc><a/></doc>").unwrap()), "[Y]");
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "[]");
}

#[test]
fn stray_otherwise_with_a_literal_result_parent_is_rejected() {
    // CORRECTED. This test previously asserted a stray
    // xsl:otherwise is NOT fatal, reasoning only from the transform.c:
    // 2741-2756 uncompiled path (preproc.c:2280-2283 "never compiled"). It
    // missed the FIRST line of that arm — preproc.c:2281
    // xsltCheckParentElement(style, inst, "choose", NULL) runs at
    // stylesheet-PARSE time: a literal-result parent like <r> is not in the
    // XSLT namespace, so the parent check fails (and there is no extension
    // ancestor) → style->errors++ → the load fails. The oracle confirms the
    // reject (xalan conditionalerr12: "element otherwise is not allowed
    // within that context").
    let xsl = sheet(
        r#"  <xsl:template match="/"><r><xsl:otherwise>O</xsl:otherwise></r></xsl:template>"#,
    );
    assert!(matches!(
        TransformContext::new(&compile(&xsl), &src("<doc/>")),
        Err(Error::Stylesheet(_))
    ));
}

#[test]
fn pi_dynamic_name_is_evaluated_with_ns_null() {
    // transform.c:4329 — the runtime name read uses ns=NULL (the
    // element-asymmetry REVERSED). `{$v}` → v's string-value.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><xsl:variable name="v" select="'dyn'"/><root><xsl:processing-instruction name="{$v}">x</xsl:processing-instruction></root></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<root><?dyn x?></root>\n");
}

#[test]
fn attribute_namespace_generates_the_ns_1_prefix() {
    // probe 06 — an unprefixed name with @namespace gets "ns_1".
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xsl:attribute name="a" namespace="urn:n">v</xsl:attribute></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r xmlns:ns_1=\"urn:n\" ns_1:a=\"v\"/>\n");
}

#[test]
fn attribute_xml_prefix_is_dropped_for_a_foreign_namespace() {
    // probe 24 — attributes.c:930-931: prefix "xml" → NULL → "ns_1".
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xsl:attribute name="xml:a" namespace="urn:n">v</xsl:attribute></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r xmlns:ns_1=\"urn:n\" ns_1:a=\"v\"/>\n");
}

#[test]
fn attribute_empty_namespace_leaves_it_unbound() {
    // probes 20/34 — nsName NULL → ns NULL: a default namespace in scope
    // does NOT apply to an unprefixed attribute (XML Namespaces).
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r xmlns="urn:d"><xsl:attribute name="a" namespace="">v</xsl:attribute></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r xmlns=\"urn:d\" a=\"v\"/>\n");
}

#[test]
fn attribute_prefixed_static_name_and_namespace_still_work() {
    // probes A/C — a STATIC prefixed read is name-only at compile time, so
    // both a foreign-bound @name and a foreign-bound @namespace are seen.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xsl:attribute f:name="a" f:namespace="urn:n">v</xsl:attribute></r></xsl:template>"#,
        " xmlns:f=\"urn:f\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<r xmlns:f=\"urn:f\" xmlns:ns_1=\"urn:n\" ns_1:a=\"v\"/>\n"
    );
}

#[test]
fn attribute_prefixed_dynamic_namespace_is_unbound() {
    // probe D — has_ns is set at COMPILE time, but the runtime read misses
    // the foreign-bound attribute → nsName stays NULL → no binding.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><xsl:variable name="v" select="'urn:n'"/><r><xsl:attribute name="a" f:namespace="{$v}">v</xsl:attribute></r></xsl:template>"#,
        " xmlns:f=\"urn:f\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r xmlns:f=\"urn:f\" a=\"v\"/>\n");
}

#[test]
fn attribute_namespace_forbids_the_xmlns_uri() {
    // probe 22 — attributes.c:922-927.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><r><xsl:attribute name="a" namespace="http://www.w3.org/2000/xmlns/">v</xsl:attribute></r></xsl:template>"#,
        "",
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn attribute_dynamic_xml_namespace_forces_the_xml_prefix() {
    // probes J/K — the XML NS URI forces prefix "xml"; a dynamic non-XML ns
    // drops an "xml" prefix to NULL → "ns_1".
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><xsl:variable name="v" select="'http://www.w3.org/XML/1998/namespace'"/><r><xsl:attribute name="a" namespace="{$v}">v</xsl:attribute></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r xml:a=\"v\"/>\n");

    let xsl2 = sheet_ns(
        r#"<xsl:template match="/"><xsl:variable name="v" select="'urn:n'"/><r><xsl:attribute name="xml:a" namespace="{$v}">v</xsl:attribute></r></xsl:template>"#,
        "",
    );
    let out2 = run(&xsl2, "<doc/>").unwrap();
    assert_eq!(ser(&out2), "<r xmlns:ns_1=\"urn:n\" ns_1:a=\"v\"/>\n");
}

#[test]
fn a_zero_segment_avt_still_wins_over_an_earlier_rejection() {
    // The other direction (probe `reject-then-avt`): the global's rejection is
    // logged FIRST, so the AVT site's OWN text is the LAST entry and wins —
    // the new `avt_seq` comparison must not let the older rejection through.
    let xsl = sheet(
        r#"  <xsl:variable name="g" select="document('da ta.xml')"/>
  <xsl:template match="/"><out foo="{}"/></xsl:template>"#,
    );
    // The reported text is the WHOLE log: the global's rejection FIRST, the AVT site's own text
    // LAST. The judge answers exactly those two rows in that order.
    //
    // The rejection now carries its `runtime error:` context line
    // from `ctxt->inst` (the `xsl:variable`). The ZERO-SEGMENT AVT site's OWN
    // text does NOT yet carry one — that is still missing (the
    // judge answers `… line 4 element out` before it, probe5 `avt-after-reject`).
    // This test pins the ORDER it always owned: rejection FIRST, AVT LAST.
    match run(&xsl, "<doc/>") {
        Err(Error::Runtime(text)) => {
            let rej = text
                .find("document() : failed to parse URI 'da ta.xml'")
                .expect("the rejection is reported");
            let avt = text
                .find("Internal error: Failed to evaluate the AVT")
                .expect("the AVT site is reported");
            assert!(
                text.contains("element variable\ndocument() : failed to parse URI 'da ta.xml'"),
                "the rejection carries its context line, got {text:?}"
            );
            assert!(rej < avt, "the rejection must come first, got {text:?}");
        }
        other => panic!("expected the ERROR site, got {other:?}"),
    }
}

#[test]
fn literal_result_stylesheet_skips_the_otherwise_parent_check() {
    // preproc.c:169-171 — style->literal_result skips the parent check, so
    // a stray otherwise does NOT reject the load (the context builds).
    let xsl = r#"<?xml version="1.0"?>
<doc xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xsl:version="1.0"><xsl:otherwise>x</xsl:otherwise></doc>
"#;
    let style = Stylesheet::compile(parse(xsl.as_bytes()).unwrap()).unwrap();
    let doc = src("<doc/>");
    assert!(TransformContext::new(&style, &doc).is_ok());
}

#[test]
fn strip_space_prefixed_is_namespace_aware() {
    // p:a (urn:p) is stripped; the unprefixed a (no namespace) is not —
    // the (name, URI) lookup is namespace-aware.
    let xsl = sheet(&format!(
        "<xsl:strip-space elements=\"p:a\"/>{}",
        IDENTITY_TPL
    ));
    let doc = run(
        &xsl,
        "<doc xmlns:p=\"urn:p\"><p:a> <p:b>x</p:b> </p:a><a> <b>y</b> </a></doc>",
    )
    .unwrap();
    // p:a stripped → "x"; unprefixed a kept → " y ".
    assert_eq!(text_of(&doc), "x y ");
}

#[test]
fn later_declared_import_wins_the_chain() {
    // libxslt PREPENDS imports (imports.c:173-174), so the precedence
    // chain is main, i2, i1 — the LAST-declared import is consulted first.
    let dir = attr_scratch("strip-chain-order");
    write_import(&dir, "i1.xsl", "<xsl:preserve-space elements=\"*\"/>");
    write_import(&dir, "i2.xsl", "<xsl:strip-space elements=\"*\"/>");
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(&["i1.xsl", "i2.xsl"], IDENTITY_TPL),
    )
    .unwrap();
    let doc = run_attr_scratch(&dir, "<doc> </doc>").unwrap();
    assert_eq!(text_of(&doc), "");
}

#[test]
fn key_returns_the_matched_nodes_in_document_order() {
    let xsl = sheet(
        r#"<xsl:key name="by-n" match="i" use="@n"/>
  <xsl:template match="/"><r><xsl:for-each select="key('by-n','2')"><p><xsl:value-of select="."/></p></xsl:for-each></r></xsl:template>"#,
    );
    let out = run(&xsl, "<r><i n='1'>a</i><i n='2'>b</i><i n='2'>c</i></r>").unwrap();
    assert_eq!(text_of(&out), "bc");
}

#[test]
fn the_call_site_declaration_wins_over_the_key_element() {
    // Probes K8/K11: the call-site href beats the <xsl:key> element's, so
    // the lookup misses and the count is 0 (NOT 1).
    let xsl = sheet_ns(
        r#"  <xsl:key name="p:k" xmlns:p="urn:key" match="i" use="@n"/>
  <xsl:template match="/" xmlns:p="urn:site"><r><v><xsl:value-of select="count(key('p:k','1'))"/></v></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<r><i n='1'/></r>").unwrap();
    assert_eq!(text_of(&out), "0");
}

// ---- generate-id() (functions.c:709-833) ----

#[test]
fn generate_id_assigns_sequential_ids_and_reuses_them() {
    // functions.c:776-798 — the first node to receive an id gets id1, the
    // next id2, and a repeat call on an already-id'd node reuses its id.
    let xsl = sheet(
        r#"<xsl:template match="/"><r><xsl:value-of select="generate-id(/)"/><xsl:text> </xsl:text><xsl:value-of select="generate-id(/root)"/><xsl:text> </xsl:text><xsl:value-of select="generate-id(/)"/></r></xsl:template>"#,
    );
    let out = run(&xsl, "<root/>").unwrap();
    assert_eq!(text_of(&out), "id1 id2 id1");
}

#[test]
fn generate_id_namespace_redirects_to_the_parent_with_a_hex_prefix() {
    // functions.c:754-766 + :808-828 — a namespace node's id is its
    // PARENT's id, suffixed "ns" + UPPER hex of each UTF-8 byte of the
    // prefix. "d" = 0x64 → "64". /root is reached only through the redirect,
    // so it is the first id'd node → id1.
    let xsl = sheet(
        r#"<xsl:template match="/"><r><xsl:value-of select="generate-id(root/namespace::d)"/></r></xsl:template>"#,
    );
    let out = run(&xsl, "<root xmlns:d=\"urn:d\"/>").unwrap();
    assert_eq!(text_of(&out), "id1ns64");
}

#[test]
fn generate_id_of_an_inherited_namespace_node_uses_the_collecting_element() {
    // REC test-12.4-1: functions.c:765 `cur = ns->next` — the
    // duplicate's host is the element that COLLECTED the namespace axis,
    // not the element that declared it. urn:d is declared on /doc but
    // collected under /doc/elem: elem takes id1 on the first call, the ns
    // redirect reuses it ("id1ns64" — "d" = 0x64) and the counter is NOT
    // consumed, so /doc takes id2 on the third call. (The old
    // declaring-element fallback answered "id2ns64" here and burned id2.)
    let xsl = sheet(
        r#"<xsl:template match="/"><r><xsl:value-of select="generate-id(/doc/elem)"/><xsl:text> </xsl:text><xsl:value-of select="generate-id(/doc/elem/namespace::d)"/><xsl:text> </xsl:text><xsl:value-of select="generate-id(/doc)"/></r></xsl:template>"#,
    );
    let out = run(&xsl, "<doc xmlns:d=\"urn:d\"><elem/></doc>").unwrap();
    assert_eq!(text_of(&out), "id1 id1ns64 id2");
}

// ---- system-property() / element-available() / function-available()
// (functions.c:844/938/1005; oracle probed) ----

#[test]
fn system_property_returns_the_constants_for_the_xslt_namespace() {
    // functions.c:904-917 — vendor/version/vendor-url only when the prefix
    // resolves to the XSLT namespace.
    let xsl = sheet(
        r#"<xsl:template match="/"><r><xsl:value-of select="system-property('xsl:version')"/><xsl:text>|</xsl:text><xsl:value-of select="system-property('xsl:vendor')"/><xsl:text>|</xsl:text><xsl:value-of select="system-property('xsl:vendor-url')"/></r></xsl:template>"#,
    );
    let out = run(&xsl, "<root/>").unwrap();
    assert_eq!(text_of(&out), "1.0|libxslt|http://xmlsoft.org/XSLT/");
}

#[test]
fn availability_functions_do_not_see_a_sibling_declared_prefix() {
    // The three availability callers resolve the prefix
    // with xmlXPathNsLookup against the CALL SITE's in-scope list, NOT the
    // gathered table (functions.c:869, 976, 1029). `p` declared on a
    // SIBLING <xsl:template> IS gathered (xsltGatherNamespaces walks the
    // whole document) but is NOT an ancestor of the instruction, so it is
    // not bound → xsltTransformError → the transform fails. The difftest
    // case own/sysprop-sib-decl pins this for system-property.
    let sib = r#"<xsl:template match="zz" xmlns:p="urn:p"/>"#;
    for select in [
        "system-property('p:vendor')",
        "element-available('p:foo')",
        "function-available('p:foo')",
    ] {
        let xsl = sheet_ns(
            &format!(
                r#"<xsl:template match="/"><r><xsl:value-of select="{select}"/></r></xsl:template>{sib}"#
            ),
            "",
        );
        assert!(
            run(&xsl, "<doc/>").is_err(),
            "{} should not bind a sibling-declared p",
            select
        );
    }
}

#[test]
fn element_available_xslt_instructions_are_available_and_top_level_are_not() {
    // transform.c:6396 registers the 24 XSLT instruction elements per
    // context under the XSLT namespace; the top-level elements
    // (template/output/import/include/key/strip-space) are NOT registered,
    // so they report unavailable (probed: apply-templates/if → true,
    // template/output → false). This is why extensions/list prints
    // "=== 24 Standard elements:".
    let xsl = sheet(
        r#"<xsl:template match="/"><r><xsl:value-of select="element-available('xsl:apply-templates')"/><xsl:text>|</xsl:text><xsl:value-of select="element-available('xsl:if')"/><xsl:text>|</xsl:text><xsl:value-of select="element-available('xsl:template')"/><xsl:text>|</xsl:text><xsl:value-of select="element-available('xsl:output')"/></r></xsl:template>"#,
    );
    let out = run(&xsl, "<root/>").unwrap();
    assert_eq!(text_of(&out), "true|true|false|false");
}

#[test]
fn element_available_unprefixed_names_use_the_default_namespace_at_inst() {
    // functions.c:969-975 — `xmlSearchNs(inst->doc, inst, NULL)`: the
    // DEFAULT namespace in scope at inst decides an unprefixed name.
    // bug-200's shape (general/bug-200.xsl + probe D3): the template
    // carries xmlns=XSLT, so inst (the template element, pattern.c:979)
    // has the XSLT URI as its default and 'choose'/'apply-templates'
    // resolve in the registered table → the pattern matches.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet xmlns:xsl="http://www.w3.org/1999/XSL/Transform" version="1.0">
  <template xmlns="http://www.w3.org/1999/XSL/Transform" match="*[element-available('choose')]">
    <text>found</text>
  </template>
</xsl:stylesheet>"#;
    let out = run(xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "found");
    // The same default reached from an INSTRUCTION (inst = the
    // xsl:value-of node, walking up to the template): 'apply-templates'
    // is registered → true, while an unregistered name stays false. The
    // body uses only PREFIXED instructions — an unprefixed literal in the
    // XSLT namespace is an unknown XSLT element (a separate divergence).
    let xsl2 = r#"<?xml version="1.0"?>
<xsl:stylesheet xmlns:xsl="http://www.w3.org/1999/XSL/Transform" version="1.0">
  <xsl:template xmlns="http://www.w3.org/1999/XSL/Transform" match="/">
    <xsl:value-of select="element-available('apply-templates')"/><xsl:text>|</xsl:text><xsl:value-of select="element-available('output')"/>
  </xsl:template>
</xsl:stylesheet>"#;
    let out2 = run(xsl2, "<doc/>").unwrap();
    assert_eq!(text_of(&out2), "true|false");
}

#[test]
fn a_bad_qname_attribute_name_falls_through_to_the_namespace_arm() {
    // The FALL-THROUGH is the discriminator: a plain `return` would print only the FIRST pair. 26 —
    // the judge answers BOTH pairs for the name "a:" (invalid QName, then :947's unbound prefix,
    // since xsltSplitQName yields name "" and prefix "a").
    let child = tmp_path("m215db-attr-fallthrough");
    let _guard = FileGuard(child.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><r><a><xsl:attribute name="{{'a:'}}">v</xsl:attribute>text</a><xt:document href="{child}"><d>d</d></xt:document></r></xsl:template>"#
        ),
        XT,
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert!(
        err.verbatim().contains(
            "xsl:attribute: The effective name 'a:' is not a valid QName.\n\
                 runtime error: "
        ),
        "the second pair must FOLLOW the first, got {err:?}"
    );
    assert!(
        err.verbatim().contains(
            "xsl:attribute: The QName 'a:' has no namespace binding in scope in the \
                 stylesheet; this is an error, since the namespace was not specified by \
                 the instruction itself."
        ),
        "expected :947's pair after the fall-through, got {err:?}"
    );
    assert!(
        read_path(&child).contains("<d>d</d>"),
        "the write AFTER the failing xsl:attribute must still happen"
    );
}

#[test]
fn an_element_child_write_runs_past_an_unbound_prefix() {
    // The FALL-THROUGH discriminator: a plain `return` at :4186-4199 would skip the sequence
    // constructor, so a write INSIDE the element's children would never run. R2: the judge answers
    // rc 9 + files=['out.xml'] — the children DO run.
    let child = tmp_path("elem-children");
    let _guard = FileGuard(child.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><out><xsl:element name="{{'zz:b'}}"><xt:document href="{child}"><d>d</d></xt:document></xsl:element></out></xsl:template>"#
        ),
        XT,
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert!(
        err.verbatim().contains(
            "xsl:element: The QName 'zz:b' has no namespace binding in scope in the \
                 stylesheet; this is an error, since the namespace was not specified by \
                 the instruction itself."
        ),
        "expected :4186-4199's pair, got {err:?}"
    );
    assert!(
        read_path(&child).contains("<d>d</d>"),
        "the write INSIDE the failing element's children must still happen"
    );
}

#[test]
fn an_invalid_qname_element_name_falls_through_to_the_namespace_arm() {
    // transform.c:4096-4101 is the `xsl:element` twin of attributes.c:854-859: LOG AND FALL-THROUGH
    // ("we fall through to catch any further errors, if possible"). The FALL-THROUGH is the
    // discriminator: a plain `return` would print only the FIRST pair. R3 — the judge answers BOTH
    // pairs for the name "zz:" (invalid QName, then :4186-4199's unbound prefix, since
    // xsltSplitQName yields name "" and prefix "zz").
    let child = tmp_path("elem-badqname");
    let _guard = FileGuard(child.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><out><xsl:element name="{{'zz:'}}"><k>1</k></xsl:element><xt:document href="{child}"><d>d</d></xt:document></out></xsl:template>"#
        ),
        XT,
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert!(
        err.verbatim().contains(
            "xsl:element: The effective name 'zz:' is not a valid QName.\n\
                 runtime error: "
        ),
        "the second pair must FOLLOW the first, got {err:?}"
    );
    assert!(
        err.verbatim().contains(
            "xsl:element: The QName 'zz:' has no namespace binding in scope in the \
                 stylesheet; this is an error, since the namespace was not specified by \
                 the instruction itself."
        ),
        "expected :4186-4199's pair after the fall-through, got {err:?}"
    );
    assert!(
        read_path(&child).contains("<d>d</d>"),
        "the write AFTER the failing xsl:element must still happen"
    );
}

#[test]
fn an_unknown_extensions_own_children_are_skipped_when_no_fallback_is_found() {
    // The RETURN-vs-FALL-THROUGH discriminator (the rule,
    // element form): the C's `goto skip_children` (:2906) skips the element's
    // OWN children, so a write INSIDE them must NOT run while the sibling
    // write after the element MUST. probe13 E1/E3 pin the sibling; this pins
    // the children. The pair still raises the STATE, so the run fails.
    let inner = tmp_path("m215db-ext-inner");
    let _guard = FileGuard(inner.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><out><xt:unknown><xt:document href="{inner}"><d>d</d></xt:document></xt:unknown></out></xsl:template>"#
        ),
        XT,
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert!(
        err.verbatim()
            .contains("xsltApplySequenceConstructor: failed to find extension unknown"),
        "expected :2870-2872's text, got {err:?}"
    );
    assert!(
        !std::path::Path::new(&inner).exists(),
        "the extension element's OWN children must be SKIPPED (:2906)"
    );
}

#[test]
fn unparsed_entity_uri_returns_the_system_uri() {
    // probe 1: the internal NDATA declaration's system URI.
    // Probe 9: a node-set arg is CONVERTED (functions.c:586-592) — the
    // attribute's string-value names the entity.
    let decl = "<!DOCTYPE doc [<!NOTATION GIF SYSTEM 'gif.exe'><!ENTITY test SYSTEM 'test.jpg' NDATA GIF><!ATTLIST doc e CDATA #IMPLIED>]>";
    let xsl = sheet(
        r#"<xsl:template match="/"><r><xsl:value-of select="unparsed-entity-uri('test')"/><xsl:text>|</xsl:text><xsl:value-of select="unparsed-entity-uri(doc/@e)"/></r></xsl:template>"#,
    );
    let out = run(&xsl, &format!("{decl}<doc e=\"test\"/>")).unwrap();
    assert_eq!(text_of(&out), "test.jpg|test.jpg");
}

#[test]
fn unparsed_entity_uri_in_a_namespace_context_keeps_the_enclosing_document() {
    // transform.c:5553 re-points `xpctxt->doc` only for a NON-namespace node, so a context node
    // that IS one keeps the document the enclosing road installed — the INPUT here — and reads ITS
    // table (which has no `img`). The element loop right after still answers the resource's, so the
    // pair is discriminating. Probed p1/p7 (judge `input.png` twice, we used to answer `res.png`
    // second).
    let dir = entity_ns_scratch(
        "m210c3y-ns",
        r#"<xsl:variable name="d" select="document('res.xml')"/>
<xsl:template match="/"><r><xsl:for-each select="$d//res/namespace::*"><v><xsl:value-of select="unparsed-entity-uri('img')"/></v></xsl:for-each><xsl:text>|</xsl:text><xsl:for-each select="$d//res"><w><xsl:value-of select="unparsed-entity-uri('img')"/></w></xsl:for-each></r></xsl:template>"#,
    );
    let out = run_attr_scratch(&dir, "<doc/>").unwrap();
    let text = text_of(&out);
    // The namespace context answers "" (the input's table), then the
    // separator, then the resource's URI.
    assert!(text.starts_with('|'), "unexpected result {text:?}");
    assert!(text.ends_with("/res.png"), "unexpected result {text:?}");
}

#[test]
fn a_nested_namespace_loop_reads_the_outer_documents_table() {
    // transform.c:5553 — the INNER loop's nodes are the INPUT's namespace nodes, but the OUTER loop
    // already installed the resource's document, and the guard leaves it alone: the read answers
    // the resource's table (probed: judge `res.png`).
    let dir = entity_ns_scratch(
        "m210c3y-nested",
        r#"<xsl:variable name="d" select="document('res.xml')"/>
<xsl:variable name="root" select="/"/>
<xsl:template match="/"><r><xsl:for-each select="$d//res"><xsl:for-each select="$root//doc/namespace::*"><v><xsl:value-of select="unparsed-entity-uri('img')"/></v></xsl:for-each></xsl:for-each></r></xsl:template>"#,
    );
    let out = run_attr_scratch(&dir, "<doc/>").unwrap();
    let text = text_of(&out);
    assert!(text.ends_with("/res.png"), "unexpected result {text:?}");
}

/// libxml2 keeps the line of an element that it copies (tree.c:4342).
#[test]
fn a_copied_element_keeps_its_line() {
    let xsl = sheet_ns(
        "<xsl:variable name='v'><xsl:copy-of select='//i'/><xsl:element name='e'/>\n<l/></xsl:variable>\
         <xsl:template match='/'><xsl:for-each select='e:node-set($v)//*|e:node-set($v)//@a'>\
         <xsl:value-of select=\"concat(name(), s:line-number(), ' ')\"/></xsl:for-each></xsl:template>",
        " xmlns:e='http://exslt.org/common' xmlns:s='http://icl.com/saxon'",
    );
    let result = run(&xsl, "<r>\n\n<i a='1'/></r>").unwrap();
    assert_eq!(text_of(&result), "i3 a3 e0 l4 ");
}

/// A literal element in no namespace can't undo the default namespace that it declares itself.
#[test]
fn an_element_cannot_undo_its_own_default_namespace() {
    let xsl = sheet_ns(
        "<xsl:namespace-alias stylesheet-prefix='al' result-prefix='#default'/>\
         <xsl:template match='/'><x><al:o xmlns='urn:e'/></x></xsl:template>",
        " xmlns:al='urn:al'",
    );
    let (result, messages) = crate::stderr::capture(|| run(&xsl, "<l/>"));
    let error = result.err().map(|e| e.to_string()).unwrap_or_default();
    assert!(
        (messages + &error).contains("Cannot undeclare the default namespace"),
        "{error}"
    );
}
