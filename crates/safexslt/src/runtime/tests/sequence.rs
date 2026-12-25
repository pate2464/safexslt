//! Tests: sequence.

use super::*;

#[test]
fn the_sequence_guard_entry_names_the_first_node_of_the_constructor() {
    // transform.c:2359 passes `list`, the sequence constructor's FIRST node, so
    // xsltPrintErrorContext's `runtime error:` line comes FIRST (xsltutils.c:780) and the message's
    // trailing \n is stripped ([`strip_eol`]). The stylesheet carries no URL here, so the line is
    // the bare element arm (xsltutils.c:722-723). S1, our probes t1.
    let e = stopped_at_depth(
        r#"  <xsl:template match="/"><xsl:apply-templates select="."/></xsl:template>"#,
        3,
    );
    assert_eq!(
        e.to_string(),
        "runtime error: element apply-templates\n\
             xsltApplySequenceConstructor: A potential infinite template recursion was detected.\n\
             You can adjust xsltMaxDepth (--maxdepth) in order to raise the maximum number of nested \
             template calls and variables/params (currently set to 3)."
    );
}

#[test]
fn extension_prefix_declaration_is_not_inherited() {
    // probe A2: xslt.c:1131-1133 — the extension-prefix declaration is NOT
    // inherited (bug-220's <r> carries no xmlns:ext) while other root
    // declarations still land on the first-level LRE.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><r><ext:e><xsl:fallback>FB</xsl:fallback></ext:e></r></xsl:template>"#,
        " xmlns:ext=\"urn:ext\" xmlns:keep=\"urn:keep\" extension-element-prefixes=\"ext\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r xmlns:keep=\"urn:keep\">FB</r>\n");
}

#[test]
fn extension_marks_follow_the_style_that_parsed_the_body() {
    // `walk_body` records the mark with the tokens of the
    // style that PARSED the body (xslt.c:5022-5023 → `xsltStylePreCompute` →
    // preproc.c:2357-2365 `inst->psvi = xsltExtMarker`), so the import's
    // `func:result` IS marked and the principal's own same-prefix element is
    // NOT — a union of the chain's tokens would mark both (and dispatch the
    // principal's as an extension element, which libxslt copies instead).
    let style = import_mark_pair(
        "ext-mark-parse",
        IMPORT_TOKENS,
        PRINCIPAL_NO_TOKEN,
        r#"<xsl:template match="/"><o><func:other/></o></xsl:template>"#,
    );
    let sets = compile_instructions(&style).unwrap();

    // The import's `func:result` carries the mark.
    let imp = style.import_chain().into_iter().nth(1).expect("the import");
    let def = &imp.func_defs[0];
    let res = style
        .doc
        .children(def.node)
        .iter()
        .copied()
        .find(|&n| style.doc.get(n).name == "result")
        .expect("the imported func:result");
    assert!(sets.ext_marks.contains(&res));

    // The principal's own `func:other` in the SAME prefix does not.
    let tmpl = style.registry.templates[0].elem;
    let o = style
        .doc
        .children(tmpl)
        .iter()
        .copied()
        .find(|&n| style.doc.get(n).name == "o")
        .expect("<o>");
    let other = style
        .doc
        .children(o)
        .iter()
        .copied()
        .find(|&n| style.doc.get(n).name == "other")
        .expect("func:other");
    assert!(!sets.ext_marks.contains(&other));
    assert_eq!(sets.ext_marks.len(), 1);
}

#[test]
fn extension_with_empty_fallback_produces_nothing() {
    // probe J: an EMPTY xsl:fallback still counts as found — no error, no
    // output from the element.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><r><ext:e><xsl:fallback/></ext:e></r></xsl:template>"#,
        " xmlns:ext=\"urn:ext\" extension-element-prefixes=\"ext\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r/>\n");
}

#[test]
fn direct_fallback_is_uncompiled_and_emits_nothing() {
    // probe Q: a DIRECT xsl:fallback is never compiled (preproc.c:2328
    // check-only, psvi NULL) → transform.c:2741-2756 applies its
    // xsl:fallback children (none here); "was not compiled" is
    // stderr-only — success, the fallback's text is not emitted.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><r><xsl:fallback>FB</xsl:fallback></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r/>\n");
}

#[test]
fn extension_detection_is_prefix_based_not_uri_based() {
    // probe S: the token matches the bound PREFIX even when the element
    // rebinds it to a different URI → extension → error. A URI-based check
    // (wire-2a) would copy this as an LRE.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><ex:f xmlns:ex="urn:totally-different"/></xsl:template>"#,
        " xmlns:ex=\"urn:ext\" extension-element-prefixes=\"ex\"",
    );
    assert!(matches!(run(&xsl, "<doc/>"), Err(Error::Runtime(_))));
}

#[test]
fn uncompiled_child_inside_if_emits_nothing() {
    // xsl:if IS a known instruction (preproc.c:2224) and this code implements
    // it, so this now pins what its body does with an `xsl:fallback` child:
    // the fallback is itself never compiled, so transform.c:2741-2756
    // applies the fallback's OWN children (none here) and emits nothing.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><r><xsl:if test="1"><xsl:fallback>FB</xsl:fallback></xsl:if></r></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<r/>\n");
}

#[test]
fn bug60_unknown_instruction_with_text_fallback() {
    // general/bug-60 verbatim (the corpus typo "occoured" is the oracle's):
    // <xsl:foo-of> unknown → fallback text emitted; the LRE's xsl:version
    // attribute is an XSLT-ns attribute → skipped (templates.c:712-716).
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet xmlns:xsl="http://www.w3.org/1999/XSL/Transform" version="1.0">
<xsl:template match="/">
<result xsl:version="6.1">
    <xsl:foo-of select="/Fuhrpark">
	<xsl:fallback>
	    <xsl:text>An error occoured, foo-of not known</xsl:text>
	</xsl:fallback>
    </xsl:foo-of>
</result>
</xsl:template>
</xsl:stylesheet>
"#;
    let out = run(xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<result>An error occoured, foo-of not known</result>\n"
    );
}

#[test]
fn for_each_empty_selection_emits_nothing() {
    // transform.c:5492 — an empty list skips the loop.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:for-each select="doc/zz"><xsl:value-of select="."/></xsl:for-each>END</xsl:template>"#,
    );
    let out = run(&xsl, "<doc><a>x</a></doc>").unwrap();
    assert_eq!(text_of(&out), "END");
}

#[test]
fn for_each_sets_the_context_node_and_a_one_based_proximity() {
    // transform.c:5550/5558 — the selected node becomes ctxt->node and the
    // proximity position is i+1, so `.` and `position()` track the loop.
    let xsl = sheet(
        r#"  <xsl:template match="/">
    <xsl:for-each select="doc/*"><xsl:value-of select="position()"/><xsl:value-of select="."/>;</xsl:for-each>
  </xsl:template>"#,
    );
    let out = run(&xsl, "<doc><a>x</a><b>y</b><c>z</c></doc>").unwrap();
    assert_eq!(text_of(&out), "1x;2y;3z;");
}

#[test]
fn for_each_sets_the_context_size_for_the_whole_loop() {
    // transform.c:5541 — contextSize = list->nodeNr BEFORE the loop, so
    // `last()` is the list size on every iteration.
    let xsl = sheet(
        r#"  <xsl:template match="/">
    <xsl:for-each select="doc/*"><xsl:value-of select="last()"/></xsl:for-each>
  </xsl:template>"#,
    );
    let out = run(&xsl, "<doc><a/><b/><c/></doc>").unwrap();
    assert_eq!(text_of(&out), "333");
}

#[test]
fn for_each_restores_the_context_after_the_loop() {
    // transform.c:5570-5577 — the node / proximity / size come back, so a
    // LATER instruction still sees the CALLER's values: the loop sets
    // contextSize=2, and position() must be back to the apply-templates'
    // proximity (1) afterwards.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:apply-templates select="doc/a"/></xsl:template>
  <xsl:template match="a">
    <xsl:for-each select="../*"><xsl:value-of select="position()"/></xsl:for-each>
    <xsl:value-of select="position()"/><xsl:value-of select="last()"/>
  </xsl:template>"#,
    );
    // The loop runs over doc/* (2 nodes) → "12"; without the restore the
    // trailing position()/last() would still read the loop's 2/2.
    let out = run(&xsl, "<doc><a>1</a><b>2</b></doc>").unwrap();
    assert_eq!(text_of(&out), "1211");
}

#[test]
fn for_each_bad_select_is_rejected_at_engine_start() {
    // preproc.c:1789-1795 — a failing compile rejects the load, even when
    // the instruction is nested inside another element.
    let xsl = sheet(
        r#"  <xsl:template match="/"><r><xsl:for-each select="1+"/><xsl:value-of select="."/></r></xsl:template>"#,
    );
    assert!(matches!(
        TransformContext::new(&compile(&xsl), &src("<doc/>")),
        Err(Error::Stylesheet(_))
    ));
}

#[test]
fn if_casts_the_test_result_to_a_boolean() {
    // xsltPreCompEvalToBoolean (:399) — a number, a string and a node-set
    // all go through xmlXPathCastToBoolean.
    let cases = [
        ("0", "<doc/>", ""),
        ("1", "<doc/>", "Y"),
        ("''", "<doc/>", ""),
        ("'x'", "<doc/>", "Y"),
        ("doc/zz", "<doc><a/></doc>", ""),
        ("doc/a", "<doc><a/></doc>", "Y"),
    ];
    for (test, input, expect) in cases {
        let xsl = sheet(&format!(
            "  <xsl:template match=\"/\"><xsl:if test=\"{test}\">Y</xsl:if></xsl:template>"
        ));
        assert_eq!(text_of(&run(&xsl, input).unwrap()), expect, "test={test}");
    }
}

#[test]
fn choose_takes_the_first_true_when() {
    let xsl = sheet(
        r#"  <xsl:template match="/">
    <xsl:choose>
      <xsl:when test="count(doc/a) > 1">MANY</xsl:when>
      <xsl:when test="count(doc/a) = 1">ONE</xsl:when>
      <xsl:otherwise>NONE</xsl:otherwise>
    </xsl:choose>
  </xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc><a/><a/></doc>").unwrap()), "MANY");
    assert_eq!(text_of(&run(&xsl, "<doc><a/></doc>").unwrap()), "ONE");
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "NONE");
}

#[test]
fn choose_without_a_matching_when_or_otherwise_emits_nothing() {
    // transform.c:5268 — the `exit` label.
    let xsl = sheet(
        r#"  <xsl:template match="/">[<xsl:choose><xsl:when test="false()">A</xsl:when></xsl:choose>]</xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "[]");
}

#[test]
fn choose_tests_run_against_the_context_node() {
    // The sequence constructor hands xsltChoose the template's context node
    // (:5139), and the tests evaluate against it (:5209).
    let xsl = sheet(
        r#"  <xsl:template match="doc">
    <xsl:choose>
      <xsl:when test="@x">HAS</xsl:when>
      <xsl:otherwise>NONE</xsl:otherwise>
    </xsl:choose>
  </xsl:template>
  <xsl:template match="/"><xsl:apply-templates select="doc"/></xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "NONE");
    assert_eq!(text_of(&run(&xsl, r#"<doc x="1"/>"#).unwrap()), "HAS");
}

#[test]
fn choose_requires_when_first() {
    // transform.c:5163 (XSLT_REFACTORED is off) — the content model IS
    // checked at transform time.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:choose><xsl:text>x</xsl:text><xsl:when test="true()">A</xsl:when></xsl:choose></xsl:template>"#,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

/// preproc.c:2335-2339, the unknown-instruction arm.
/// `walk_body`'s catch-all records `xsltStylePreCompute: unknown xsl:%s`
/// (non-fatal) for an XSLT-namespace element whose local name is not in
/// [`XSLT_PRECOMP_NAMES`]; the live guard is `!pending.newer_version`
/// (the `style == NULL` disjunct is vacuous — see the const's doc).
#[test]
fn unknown_instruction_records_the_warning() {
    // The probe's shape verbatim: the pair on stderr, exit 0, empty stdout.
    let style = compile(&sheet(
        r#"  <xsl:template match="/"><xsl:bogus/></xsl:template>"#,
    ));
    let mut sets = InstructionSets::default();
    let mut pending = PendingDiags::default();
    let tmpl = find_elem(&style.doc, "template");
    walk_body(&style.doc, None, tmpl, &mut sets, &style, &mut pending, &[]).unwrap();
    assert_eq!(
        pending_msgs(&pending),
        vec!["xsltStylePreCompute: unknown xsl:bogus".to_string()]
    );
    assert!(
        !pending.lines[0].fatal,
        "the arm is warnings++, not errors++"
    );

    // A NESTED unknown warns too — the clean-up walk descends into every
    // element's children (xslt.c:5052), probe `unknown-nested.xsl`.
    let style = compile(&sheet(
        r#"<xsl:template match="/"><xsl:if test="1"><xsl:bogus/></xsl:if></xsl:template>"#,
    ));
    let mut sets = InstructionSets::default();
    let mut pending = PendingDiags::default();
    let tmpl = find_elem(&style.doc, "template");
    walk_body(&style.doc, None, tmpl, &mut sets, &style, &mut pending, &[]).unwrap();
    assert_eq!(
        pending_msgs(&pending),
        vec!["xsltStylePreCompute: unknown xsl:bogus".to_string()]
    );
}

#[test]
fn otherwise_inside_choose_is_accepted() {
    // A well-formed xsl:choose / xsl:when / xsl:otherwise compiles, and the
    // otherwise runs when no when matches (the parent check passes).
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:choose><xsl:when test="false()">no</xsl:when><xsl:otherwise>yes</xsl:otherwise></xsl:choose></xsl:template>"#,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "yes");
}

#[test]
fn a_union_use_keeps_first_occurrence_order_across_values() {
    // idkey59's shape across several values: each div is indexed under every
    // distinct use-string once, in first-occurrence (document) order.
    // d1: x=25,y=39,z=25 → "25"(d1 once), "39"; d2: x=44,y=25,z=46 → "44",
    // "25"(d2 after d1), "46". So "25"→[d1,d2] and "44"→[d2].
    let xsl = sheet(
        r#"<xsl:key name="k" match="d" use="x | y | z"/>
  <xsl:template match="/"><r><xsl:for-each select="key('k','25')"><t><xsl:value-of select="@t"/></t></xsl:for-each>|<xsl:for-each select="key('k','44')"><t><xsl:value-of select="@t"/></t></xsl:for-each></r></xsl:template>"#,
    );
    let out = run(
        &xsl,
        "<r><d t='1'><x>25</x><y>39</y><z>25</z></d><d t='2'><x>44</x><y>25</y><z>46</z></d></r>",
    )
    .unwrap();
    assert_eq!(text_of(&out), "12|2");
}

#[test]
fn key_is_lazy_and_tables_are_computed_once() {
    // keys.c:459-462 — the first access computes every table; later reads
    // reuse them (nbKeysComputed == nbKeys short-circuits).
    let xsl = sheet(
        r#"<xsl:key name="k" match="i" use="@n"/>
  <xsl:template match="/"><r><xsl:if test="key('k','1')"/><xsl:if test="key('k','1')"/><v><xsl:value-of select="count(key('k','1'))"/></v></r></xsl:template>"#,
    );
    let out = run(&xsl, "<r><i n='1'>a</i><i n='1'>b</i></r>").unwrap();
    assert_eq!(text_of(&out), "2");
}

#[test]
fn a_nested_document_switch_keys_the_innermost_document() {
    // functions.c:519-546 resolves per CALL, so the innermost for-each's
    // context node decides — not the outermost one.
    let dir = doc_scratch(
        "m225b-nested",
        &[("bib.xml", BIB_XML), ("other.xml", OTHER_XML)],
    );
    let xsl = sheet(
        r#"<xsl:key name="k" match="entry" use="@n"/>
  <xsl:template match="/r"><o><xsl:for-each select="document('bib.xml')"><xsl:for-each select="document('other.xml')"><v><xsl:value-of select="key('k','1')"/></v></xsl:for-each></xsl:for-each></o></xsl:template>"#,
    );
    std::fs::write(dir.join("style.xsl"), xsl).unwrap();
    let out = run_attr_scratch(&dir, "<r/>").unwrap();
    assert_eq!(text_of(&out), "other");
}

#[test]
fn unparsed_entity_uri_reads_the_context_nodes_document() {
    // functions.c:600 reads `ctxt->context->doc`, and every road
    // that installs a context node re-points it to that node's OWN document
    // (transform.c:5094 apply-templates / :5554 for-each, variables.c:862,
    // keys.c:689, and libxml2 2.11.9 xpath.c:11647 — the node-set filter,
    // "Also set the xpath document in case things like key() are evaluated
    // in the predicate"). So a `document('res.xml')` context node answers
    // the LOADED resource's table — inside a PREDICATE too — while the
    // template body (context node = the input root) still answers the
    // input's. Exercises both branches of `entity_uri_in`: the fragment
    // slot (the for-each) and `PRIMARY_DOC` (the trailing `<a>`).
    let dir = entity_doc_scratch(
        "m210c3x-doc",
        r#"<xsl:variable name="d" select="document('res.xml')"/>
<xsl:template match="/"><r><xsl:for-each select="$d//res"><v><xsl:value-of select="unparsed-entity-uri('img')"/></v></xsl:for-each><xsl:text>|</xsl:text><xsl:for-each select="$d//res[unparsed-entity-uri('img')]">P</xsl:for-each><xsl:text>|</xsl:text><a><xsl:value-of select="unparsed-entity-uri('img')"/></a></r></xsl:template>"#,
    );
    let out = run_attr_scratch(&dir, "<doc/>").unwrap();
    // The predicate's truth is base-independent (the res table's URI is
    // non-empty, the input's table has no `img` at all); the URI itself is
    // resolved against res.xml's URL, so the absolute path rides in front:
    // match the tail.
    let text = text_of(&out);
    assert!(text.ends_with("/res.png|P|"), "unexpected result {text:?}");
}

#[test]
fn current_in_for_each_is_the_loop_node() {
    // templates.c:80 — the loop node. The NAMES prove which node is current
    // (parent r would give "rr" here).
    let xsl = sheet(
        r#"<xsl:template match="/"><out><xsl:for-each select="r/*"><v><xsl:value-of select="name(current())"/></v></xsl:for-each></out></xsl:template>"#,
    );
    let out = run(&xsl, "<r><b>x</b><a>y</a></r>").unwrap();
    assert_eq!(text_of(&out), "ba");
}

/// preproc.c:1789-1795 — `xsl:for-each`.
#[test]
fn engine_start_for_each_prints_the_block_then_the_pair() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><out><xsl:for-each select="a b">x</xsl:for-each></out></xsl:template>"#,
    );
    assert_eq!(
        engine_error_text(&xsl),
        "XPath error : Invalid expression\na b\n  ^\n\
             compilation error: element for-each\n\
             xsl:for-each : could not compile select expression 'a b'"
    );
}

/// preproc.c:1697-1700 / :1743-1746 — `xsl:if` and `xsl:when`.
#[test]
fn engine_start_if_and_when_print_the_block_then_the_pair() {
    let if_xsl = sheet(
        r#"  <xsl:template match="/"><out><xsl:if test="a b">x</xsl:if></out></xsl:template>"#,
    );
    assert_eq!(
        engine_error_text(&if_xsl),
        "XPath error : Invalid expression\na b\n  ^\n\
             compilation error: element if\n\
             xsl:if : could not compile test expression 'a b'"
    );
    let when_xsl = sheet(
        r#"  <xsl:template match="/"><out><xsl:choose><xsl:when test="a b">x</xsl:when></xsl:choose></out></xsl:template>"#,
    );
    assert_eq!(
        engine_error_text(&when_xsl),
        "XPath error : Invalid expression\na b\n  ^\n\
             compilation error: element when\n\
             xsl:when : could not compile test expression 'a b'"
    );
}

/// Probe r25 — `xsl:for-each` and `xsl:if` in the same body.
#[test]
fn engine_start_prints_one_block_per_broken_instruction() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><out><xsl:for-each select="1+"/><xsl:if test="a b"/></out></xsl:template>"#,
    );
    assert_eq!(
        engine_error_text(&xsl),
        "XPath error : Invalid expression\n\
             compilation error: element for-each\n\
             xsl:for-each : could not compile select expression '1+'\n\
             XPath error : Invalid expression\na b\n  ^\n\
             compilation error: element if\n\
             xsl:if : could not compile test expression 'a b'"
    );
}

#[test]
fn an_element_of_the_top_level_is_refused_in_a_template() {
    // The template never runs: the stylesheet itself is wrong (preproc.c:2284-2325).
    let refused = |element: &str| {
        let body = format!(
            r#"<xsl:template match="/">ok</xsl:template><xsl:template match="never"><r>{element}</r></xsl:template>"#
        );
        match run(&sheet(&body), "<doc/>") {
            Err(Error::Stylesheet(text)) => text.lines().last().unwrap_or("").to_string(),
            other => panic!("{element}: {:?}", other.map(|_| ())),
        }
    };
    for name in [
        "template",
        "output",
        "preserve-space",
        "strip-space",
        "key",
        "attribute-set",
        "namespace-alias",
        "include",
        "import",
        "decimal-format",
    ] {
        assert_eq!(
            refused(&format!("<xsl:{name}/>")),
            format!("element {name} only allowed as child of stylesheet")
        );
    }
    for name in ["stylesheet", "transform"] {
        assert_eq!(
            refused(&format!("<xsl:{name}/>")),
            format!("element {name} only allowed only as root element")
        );
    }
    assert_eq!(
        refused(r#"<xsl:with-param name="p"/>"#),
        "element with-param is not allowed within that context"
    );
}
