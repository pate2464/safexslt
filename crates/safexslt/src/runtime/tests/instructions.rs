//! Tests: instructions.

use super::*;

#[test]
fn invalid_mode_qnames_are_rejected() {
    // xmlValidateQName (tree.c:390): empty, ":m", "xml:", "a:b:c", a
    // digit start and embedded space are all invalid → errors++.
    for bad in ["", ":m", "xml:", "a:b:c", "1m", "m n"] {
        let xsl = sheet(&format!(
            r#"  <xsl:template match="/"><xsl:apply-templates mode="{bad}"/></xsl:template>"#
        ));
        assert!(
            matches!(
                TransformContext::new(&compile(&xsl), &src("<doc/>")),
                Err(Error::Stylesheet(_))
            ),
            "mode={bad:?} should be rejected"
        );
    }
}

#[test]
fn an_invalid_standalone_indent_or_omit_lets_the_walk_continue() {
    // transform.c:3592/:3609/:3626 — the same WARNING shape for the other
    // three attributes: the fresh style keeps its default, the file goes out
    // as plain XML and the WALK reaches the next element (probe14 C1/C2/C3:
    // the judge answers rc 9 with BOTH files).
    for (name, attr, msg) in [
        (
            "standalone",
            r#"standalone="maybe""#,
            "invalid value for standalone: maybe",
        ),
        (
            "indent",
            r#"indent="maybe""#,
            "invalid value for indent: maybe",
        ),
        (
            "omit",
            r#"omit-xml-declaration="maybe""#,
            "invalid value for omit-xml-declaration: maybe",
        ),
    ] {
        let own = tmp_path(&format!("docattr-walk-{name}"));
        let _own_guard = FileGuard(own.clone());
        let child = tmp_path(&format!("docattr-walk-{name}-child"));
        let _child_guard = FileGuard(child.clone());
        let xsl = sheet_ns(
            &format!(
                r#"<xsl:template match="/"><r><xt:document href="{own}" {attr}><d>d</d></xt:document><xt:document href="{child}"><d>d</d></xt:document></r></xsl:template>"#
            ),
            XT,
        );
        let err = run(&xsl, "<doc/>").unwrap_err();
        assert!(
            err.verbatim().contains(msg),
            "{attr} must log {msg:?}, got {err:?}"
        );
        assert_eq!(read_path(&own), "<?xml version=\"1.0\"?>\n<d>d</d>\n");
        assert!(read_path(&child).contains("<d>d</d>"));
    }
}

#[test]
fn xptr_compile_block_keeps_the_cascade_order() {
    // A body that fails to COMPILE raises through the SAME sink as every other cascade part, so the
    // lines come out in PART order. F01-f06 measured the old shape: our block printed BEFORE
    // `parser error : unsupported scheme 'foo'`, the reverse of the judge (same rc 0, same stdout,
    // order alone differing).
    let doc = src("<root><a n=\"1\">ATXT</a><b>BXT</b></root>");
    // `1+` stops at the body's NUL, so `int1 == strlen(str1)` and the dump
    // block is off — ONE bare line, exactly what the arm used to print.
    let (nodes, raises, _) = xptr_over(&doc, "foo(bar)xpointer(1+)");
    assert!(nodes.is_empty());
    assert_eq!(
        raises.iter().flat_map(|r| r.lines()).collect::<Vec<_>>(),
        vec![
            "parser error : unsupported scheme 'foo'",
            "XPath error : Invalid expression",
        ]
    );
    // A body whose parser offset sits INSIDE it still gets the expression and
    // caret lines: `compile_raise` renders the block `emit_eval_xpath_error`
    // wrote, only later in the sink.
    let (_, raises, _) = xptr_over(&doc, "foo(bar)xpointer(())");
    assert_eq!(
        raises.iter().flat_map(|r| r.lines()).collect::<Vec<_>>(),
        vec![
            "parser error : unsupported scheme 'foo'",
            "XPath error : Invalid expression",
            "()",
            " ^",
        ]
    );
    // The message is the parse error's OWN table entry, not always
    // "Invalid expression": `$` is a variable-reference error (probe1 f02).
    let (_, raises, _) = xptr_over(&doc, "foo(bar)xpointer($)");
    assert_eq!(
        raises.iter().flat_map(|r| r.lines()).collect::<Vec<_>>(),
        vec![
            "parser error : unsupported scheme 'foo'",
            "XPath error : Expected $ for variable reference",
        ]
    );
}

#[test]
fn a_direct_pattern_with_a_valid_expression_still_matches() {
    // checked against the real one — the positive control: the re-evaluation succeeds and
    // the candidate is in the result node-set, so the custom template wins.
    let xsl = sheet(
        r#"<xsl:template match="i[generate-id()][1]"><hit>X</hit></xsl:template>
  <xsl:template match="/"><v><xsl:apply-templates select="//i"/></v></xsl:template>"#,
    );
    let out = run(&xsl, "<r><i>a</i><i>b</i></r>").unwrap();
    // only the FIRST i is in `//i[generate-id()][1]`; the second falls back
    // to the built-in rule and copies its text.
    assert_eq!(text_of(&out), "Xb");
}

#[test]
fn the_compiled_test_carries_the_in_scope_namespace_list() {
    // libxslt builds the list at COMPILE time for EVERY XSLT item
    // (preproc.c:2343-2354 — `cur->nsList = xmlGetNsList(inst->doc, inst)`)
    // and xsltPreCompEvalToBoolean (transform.c:424) only assigns the
    // pointer per eval. Our compiled test carries it, so the runtime
    // installs it without a per-eval lookup — the list must be exactly the
    // one the engine builds for the same node, the ancestor declarations
    // included (the walk reaches the TEMPLATE's and the sheet root's).
    let xsl = sheet(
        r#"<xsl:template match="/" xmlns:q="urn:q"><xsl:choose><xsl:when test="true()"><y/></xsl:when></xsl:choose></xsl:template>"#,
    );
    let style = compile(&xsl);
    let input = src("<doc/>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    let (&when, comp) = ctx.tests.iter().next().expect("the when compiled");
    assert_eq!(comp.ns, ctx.in_scope_prefixes(when));
    assert!(
        comp.ns
            .iter()
            .any(|(prefix, href)| prefix == "q" && href == "urn:q")
    );
    assert!(
        comp.ns
            .iter()
            .any(|(prefix, href)| prefix == "p" && href == "urn:p")
    );
}

#[test]
fn a_when_test_resolves_a_prefix_declared_on_an_ancestor() {
    // The test evaluates under the list stored ON the compiled test — `p`
    // is declared on the TEMPLATE, an ANCESTOR of the xsl:when, so the
    // list's ancestor walk reaches it. Without it the prefix is unbound
    // and the run fails; the positive control proves the walk.
    let xsl = sheet(
        r#"<xsl:template match="/" xmlns:p="urn:p"><xsl:choose><xsl:when test="//p:mark">yes</xsl:when><xsl:otherwise>no</xsl:otherwise></xsl:choose></xsl:template>"#,
    );
    assert_eq!(
        text_of(&run(&xsl, "<doc xmlns:p=\"urn:p\"><p:mark/></doc>").unwrap()),
        "yes"
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "no");
}

#[test]
fn the_compiled_value_of_carries_the_in_scope_namespace_list() {
    // preproc.c:2343-2355 builds the list for EVERY XSLT item ("needed for
    // XPath expressions") and transform.c:368 assigns it per eval; the
    // compiled value-of carries it, so the runtime installs it without a
    // per-eval memo lookup. The list must be exactly the one the engine
    // builds for the same node — the ancestor declarations included (the
    // walk reaches the TEMPLATE's and the sheet root's).
    let xsl = sheet(
        r#"<xsl:template match="/" xmlns:q="urn:q"><r><xsl:value-of select="q:mark"/></r></xsl:template>"#,
    );
    let style = compile(&xsl);
    let input = src("<doc/>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    let (&vo, comp) = ctx
        .value_of_map
        .iter()
        .next()
        .expect("the value-of compiled");
    assert_eq!(comp.ns, ctx.in_scope_prefixes(vo));
    assert!(
        comp.ns
            .iter()
            .any(|(prefix, href)| prefix == "q" && href == "urn:q")
    );
    assert!(
        comp.ns
            .iter()
            .any(|(prefix, href)| prefix == "p" && href == "urn:p")
    );
}

#[test]
fn the_value_of_classification_gates_the_resolvers() {
    // The evaluator consults `funcs` ONLY at a function dispatch and
    // `prefixes` ONLY at a prefixed name, so the engine-start classification
    // may skip both — but it must catch EVERY nesting road (predicate,
    // argument, path base), or the runtime would skip a resolver the eval
    // reaches. `xml` counts as prefixed even though the evaluator
    // special-cases it without a lookup: conservative, never wrong.
    let cases: &[(&str, bool, bool)] = &[
        // select, needs_funcs, needs_prefix
        (r#"<xsl:value-of select="."/>"#, false, false),
        (r#"<xsl:value-of select="concat('a','b')"/>"#, true, false),
        (r#"<xsl:value-of select="$v"/>"#, false, false),
        (r#"<xsl:value-of select="p:mark"/>"#, false, true),
        (r#"<xsl:value-of select="p:*"/>"#, false, true),
        (r#"<xsl:value-of select="//p:x[p:y]"/>"#, false, true),
        (r#"<xsl:value-of select="count(//p:x)"/>"#, true, true),
        (r#"<xsl:value-of select="a[b(.)]"/>"#, true, false),
        (r#"<xsl:value-of select="$p:v"/>"#, false, true),
        (r#"<xsl:value-of select="exsl:node-set($x)"/>"#, true, true),
        (r#"<xsl:value-of select="xml:lang"/>"#, false, true),
    ];
    for (body, funcs, prefix) in cases {
        let xsl = sheet(&format!(r#"<xsl:template match="/">{body}</xsl:template>"#));
        let style = compile(&xsl);
        let input = src("<doc/>");
        let ctx = TransformContext::new(&style, &input).unwrap();
        let comp = ctx.value_of_map.values().next().expect("compiled");
        assert_eq!(
            (comp.needs_funcs, comp.needs_prefix),
            (*funcs, *prefix),
            "select of {body}"
        );
    }
}

#[test]
fn a_value_of_resolves_a_prefix_declared_on_an_ancestor() {
    // The install road: `p` is declared on the TEMPLATE, an ancestor of the
    // xsl:value-of; the compiled entry's own list carries it and the eval
    // resolves the node test. Without the install the prefix is unbound.
    let xsl = sheet(
        r#"<xsl:template match="/" xmlns:p="urn:p"><v><xsl:value-of select="//p:mark"/></v></xsl:template>"#,
    );
    assert_eq!(
        text_of(&run(&xsl, "<doc xmlns:p=\"urn:p\"><p:mark>HIT</p:mark></doc>").unwrap()),
        "HIT"
    );
}

#[test]
fn the_value_of_skip_road_still_reads_variables() {
    // A select with no prefixed name and no function call takes the SKIP
    // branch — no ns install, no resolver build — but a variable reference
    // must still resolve: the variable resolver stays installed.
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:variable name="v" select="'x'"/><v><xsl:value-of select="$v"/></v></xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "x");
}
