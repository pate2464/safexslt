//! Tests: sort.

use super::*;

#[test]
fn the_sort_key_logs_the_unbound_node_test_line_per_node() {
    // xsltutils.c:1075-1139 — the sort key is evaluated PER NODE and a NULL key does NOT unwind, so
    // the line is logged once PER node: two `<a>` nodes -> two lines. Sort.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:for-each select="doc/a"><xsl:sort select="q:a"/><o/></xsl:for-each></xsl:template>"#,
    );
    let e = run(&xsl, "<doc><a>1</a><a>2</a></doc>").unwrap_err();
    let text = e.verbatim();
    assert_eq!(
        text.matches(UNBOUND_NODE_TEST_LINE).count(),
        2,
        "one line per node: {text}"
    );
}

#[test]
fn apply_imports_works_under_an_apply_templates_sort() {
    // transform.c:5069-5075 — the "current template rule" is cleared around the sort EXPRESSION
    // only and restored (:5075) BEFORE the body loop (:5085-5103), so an apply-imports inside the
    // matched template still sees the current rule. (oracle probed)
    let dir = attr_scratch("apply-imports-sort");
    std::fs::write(
        dir.join("inc.xsl"),
        sheet(r#"  <xsl:template match="a">IMPORTED</xsl:template>"#),
    )
    .unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["inc.xsl"],
            r#"  <xsl:template match="/">
    <out><xsl:apply-templates select="//a"><xsl:sort select="."/></xsl:apply-templates></out>
  </xsl:template>
  <xsl:template match="a">MAIN<xsl:apply-imports/></xsl:template>"#,
        ),
    )
    .unwrap();
    let out = run_attr_scratch(&dir, "<doc><a>b</a></doc>").unwrap();
    assert_eq!(ser(&out), "<out>MAINIMPORTED</out>\n");
}

#[test]
fn sort_text_ascending_and_descending() {
    // Probe 09 (byte order without a lang) / probe 03.
    let asc = apply_driver("<xsl:sort select=\"v\"/>", "v", "l/i", "i");
    assert_eq!(text_of(&run(&asc, LANG_XML).unwrap()), "[A][B][a][b]");
    let desc = apply_driver(
        "<xsl:sort select=\"v\" order=\"descending\"/>",
        "v",
        "l/i",
        "i",
    );
    assert_eq!(text_of(&run(&desc, LANG_XML).unwrap()), "[b][a][B][A]");
}

#[test]
fn sort_number_ascending_and_descending() {
    // Probes 05/06 — NaN sorts FIRST ascending, LAST descending; " 5 "
    // parses to 5 (blanks allowed), "1e2" to 100.
    let asc = apply_driver(
        "<xsl:sort select=\"v\" data-type=\"number\"/>",
        "v",
        "nums/n",
        "n",
    );
    assert_eq!(
        text_of(&run(&asc, NUM_XML).unwrap()),
        "[abc][-3][ 5 ][9][10][1e2]"
    );
    let desc = apply_driver(
        "<xsl:sort select=\"v\" data-type=\"number\" order=\"descending\"/>",
        "v",
        "nums/n",
        "n",
    );
    assert_eq!(
        text_of(&run(&desc, NUM_XML).unwrap()),
        "[1e2][10][9][ 5 ][-3][abc]"
    );
}

#[test]
fn sort_invalid_static_values_warn_only() {
    // Probe 07: a bogus data-type defaults to TEXT (byte order: space <
    // '-' < '1' < '9' < 'a'). Probe 21: a bogus order defaults to
    // ascending. The static value stays non-NULL, so the runtime never
    // re-reads it — no error.
    let xsl = apply_driver(
        "<xsl:sort select=\"v\" data-type=\"bogus\"/>",
        "v",
        "nums/n",
        "n",
    );
    assert_eq!(
        text_of(&run(&xsl, NUM_XML).unwrap()),
        "[ 5 ][-3][10][1e2][9][abc]"
    );
    let xsl2 = apply_driver("<xsl:sort select=\"v\" order=\"bogus\"/>", "v", "l/i", "i");
    assert_eq!(text_of(&run(&xsl2, LANG_XML).unwrap()), "[A][B][a][b]");
}

/// The three invalid-value arms of `xsltSortComp` record a
/// `style->warnings++` diagnostic (preproc.c:705/720/735): NON-fatal, with the
/// C's exact wording, and the DEFAULT is used (number=0 / descending=0 /
/// lower_first=0). The case-order arm prints `comp->order`, NOT
/// `comp->case_order` (:733 — a libxslt quirk), so it names the ORDER value,
/// or "(null)" when order is absent (glibc prints a NULL `%s` as "(null)").
#[test]
fn sort_invalid_static_values_record_warnings() {
    // data-type: bogus → "no support for data-type", number stays 0.
    let doc = parse(
            sheet(
                r#"<xsl:template match="/"><xsl:apply-templates><xsl:sort select="v" data-type="bogus"/></xsl:apply-templates></xsl:template>"#,
            )
            .as_bytes(),
        )
        .unwrap();
    let mut pending = PendingDiags::default();
    let comp = compile_sort(&doc, None, find_elem(&doc, "sort"), &mut pending).unwrap();
    assert_eq!(
        pending_msgs(&pending),
        vec!["xsltSortComp: no support for data-type = bogus".to_string()]
    );
    assert!(pending.lines.iter().all(|l| !l.fatal));
    assert!(!comp.number); // the default (text) is used

    // order: bogus → "invalid value ... for order", descending stays 0.
    let doc2 = parse(
            sheet(
                r#"<xsl:template match="/"><xsl:apply-templates><xsl:sort select="v" order="bogus"/></xsl:apply-templates></xsl:template>"#,
            )
            .as_bytes(),
        )
        .unwrap();
    let mut pending2 = PendingDiags::default();
    let comp2 = compile_sort(&doc2, None, find_elem(&doc2, "sort"), &mut pending2).unwrap();
    assert_eq!(
        pending_msgs(&pending2),
        vec!["xsltSortComp: invalid value bogus for order".to_string()]
    );
    assert!(pending2.lines.iter().all(|l| !l.fatal));
    assert!(!comp2.descending);

    // case-order: bogus, NO order → the arm names ORDER, which is absent →
    // "(null)" (preproc.c:733 passes comp->order; glibc prints NULL as "(null)").
    let doc3 = parse(
            sheet(
                r#"<xsl:template match="/"><xsl:apply-templates><xsl:sort select="v" case-order="bogus"/></xsl:apply-templates></xsl:template>"#,
            )
            .as_bytes(),
        )
        .unwrap();
    let mut pending3 = PendingDiags::default();
    compile_sort(&doc3, None, find_elem(&doc3, "sort"), &mut pending3).unwrap();
    assert_eq!(
        pending_msgs(&pending3),
        vec!["xsltSortComp: invalid value (null) for order".to_string()]
    );

    // case-order: bogus, WITH a valid order → the arm names the ORDER value.
    let doc4 = parse(
            sheet(
                r#"<xsl:template match="/"><xsl:apply-templates><xsl:sort select="v" order="ascending" case-order="bogus"/></xsl:apply-templates></xsl:template>"#,
            )
            .as_bytes(),
        )
        .unwrap();
    let mut pending4 = PendingDiags::default();
    compile_sort(&doc4, None, find_elem(&doc4, "sort"), &mut pending4).unwrap();
    assert_eq!(
        pending_msgs(&pending4),
        vec!["xsltSortComp: invalid value ascending for order".to_string()]
    );

    // Valid static values record NOTHING and set the flags.
    let doc5 = parse(
            sheet(
                r#"<xsl:template match="/"><xsl:apply-templates><xsl:sort select="v" data-type="number" order="descending" case-order="lower-first"/></xsl:apply-templates></xsl:template>"#,
            )
            .as_bytes(),
        )
        .unwrap();
    let mut pending5 = PendingDiags::default();
    let comp5 = compile_sort(&doc5, None, find_elem(&doc5, "sort"), &mut pending5).unwrap();
    assert!(pending5.lines.is_empty());
    assert!(comp5.number);
    assert!(comp5.descending);
}

#[test]
fn sort_multi_key_ascending() {
    // Probe 02/41b: the deeper level decides ties.
    let xsl = apply_driver(
        "<xsl:sort select=\"v\"/><xsl:sort select=\"w\"/>",
        "w",
        "l/i",
        "i",
    );
    assert_eq!(text_of(&run(&xsl, STAB_XML).unwrap()), "[1][2][3]");
}

#[test]
fn sort_descending_ties_keep_document_order() {
    // Probe 41: the index tie-break (:1387-1389) is NOT negated by desc —
    // b/3 first (v descending), then the a/1, a/2 tie broken by w
    // ascending → 3, 1, 2.
    let xsl = apply_driver(
        "<xsl:sort select=\"v\" order=\"descending\"/><xsl:sort select=\"w\"/>",
        "w",
        "l/i",
        "i",
    );
    assert_eq!(text_of(&run(&xsl, STAB_XML).unwrap()), "[3][1][2]");
}

#[test]
fn sort_without_select_uses_the_current_node() {
    // preproc.c:743-751 — the default select is "." (the string-value):
    // STAB's i nodes are "a1", "a2", "b3" → sorted → w: 1, 2, 3.
    let xsl = apply_driver("<xsl:sort/>", "w", "l/i", "i");
    assert_eq!(text_of(&run(&xsl, STAB_XML).unwrap()), "[1][2][3]");
}

#[test]
fn sort_empty_keys_keep_document_order() {
    // Probe 36: select="nonexistent" → every key is "" → all tie.
    let xsl = apply_driver("<xsl:sort select=\"nonexistent\"/>", "v", "nums/n", "n");
    assert_eq!(
        text_of(&run(&xsl, NUM_XML).unwrap()),
        "[10][9][abc][-3][ 5 ][1e2]"
    );
}

#[test]
fn sort_boolean_key_is_nan_not_one() {
    // Probe 07c: ConvertString FIRST — "true" does not parse as a number
    // → every key is NaN → all tie → document order (NOT as_number's 1.0).
    let xsl = apply_driver(
        "<xsl:sort select=\"true()\" data-type=\"number\"/>",
        "v",
        "nums/n",
        "n",
    );
    assert_eq!(
        text_of(&run(&xsl, NUM_XML).unwrap()),
        "[10][9][abc][-3][ 5 ][1e2]"
    );
}

#[test]
fn sort_number_keys_roundtrip_through_strings() {
    // Probe 07d: "Infinity"/"NaN"/"-Infinity" strings do not parse back
    // (parse_number rejects a non-digit start) → every key is NaN →
    // document order.
    let xsl = apply_driver(
        "<xsl:sort select=\".\" data-type=\"number\"/>",
        ".",
        "inf/i",
        "i",
    );
    let out = run(&xsl, "<inf><i>Infinity</i><i>NaN</i><i>-Infinity</i></inf>").unwrap();
    assert_eq!(text_of(&out), "[Infinity][NaN][-Infinity]");
}

#[test]
fn sort_keys_see_the_list_size_and_one_based_proximity() {
    // :1076-1077 — contextSize = list size, proximity = i+1 during the
    // key evaluation: select="last()-position()" yields 2, 1, 0 → the
    // ascending sort reverses the list.
    let xsl = apply_driver(
        "<xsl:sort select=\"last()-position()\" data-type=\"number\"/>",
        ".",
        "l/i",
        "i",
    );
    let out = run(&xsl, "<l><i>1</i><i>2</i><i>3</i></l>").unwrap();
    assert_eq!(text_of(&out), "[3][2][1]");
}

#[test]
fn sort_unresolvable_lang_falls_back_to_strcmp() {
    // Probes 14/15 — an unresolvable or empty lang → byte order (no language has these names), and
    // the no-lang case too.
    let xsl = apply_driver("<xsl:sort select=\"v\" lang=\"xx-yy\"/>", "v", "l/i", "i");
    assert_eq!(text_of(&run(&xsl, LANG_XML).unwrap()), "[A][B][a][b]");
    let xsl2 = apply_driver("<xsl:sort select=\"v\" lang=\"\"/>", "v", "l/i", "i");
    assert_eq!(text_of(&run(&xsl2, LANG_XML).unwrap()), "[A][B][a][b]");
}

#[test]
fn sort_lang_resolvable_collates_case_folded() {
    // Probes 08/10 — a resolvable lang collates a,B,b,A → a,A,b,B
    // (case-folded primary, lower-before-upper tertiary).
    for lang in ["de", "en", "de-DE", "en-US", "fr"] {
        // Linux knows the installed locales only.
        if cfg!(target_os = "linux") && crate::collate::Collation::for_language(lang).is_none() {
            continue;
        }
        let xsl = apply_driver(
            &format!("<xsl:sort select=\"v\" lang=\"{lang}\"/>"),
            "v",
            "l/i",
            "i",
        );
        assert_eq!(
            text_of(&run(&xsl, LANG_XML).unwrap()),
            "[a][A][b][B]",
            "{lang}"
        );
    }
}

#[test]
fn sort_lang_folds_diacritics() {
    // Probes 11/13 — a,ä,b with a resolvable lang; ä folds to a at the
    // primary level and stays AFTER the bare a at the secondary level.
    let xml = "<l><i><v>a</v></i><i><v>\u{00E4}</v></i><i><v>b</v></i></l>";
    for lang in ["de", "en"] {
        let xsl = apply_driver(
            &format!("<xsl:sort select=\"v\" lang=\"{lang}\"/>"),
            "v",
            "l/i",
            "i",
        );
        assert_eq!(
            text_of(&run(&xsl, xml).unwrap()),
            "[a][\u{00E4}][b]",
            "{lang}"
        );
    }
    // Probe 12 — no lang: byte order (ä is UTF-8 C3 A4, after 'b').
    let plain = apply_driver("<xsl:sort select=\"v\"/>", "v", "l/i", "i");
    assert_eq!(text_of(&run(&plain, xml).unwrap()), "[a][b][\u{00E4}]");
}

#[test]
fn sort_lang_de_orders_german_names() {
    // REC/test-10-3 — Märtens, Möller, Mueller under lang="de"; the byte
    // order without a lang puts Mueller first.
    let xml = "<l><i><v>Mueller</v></i><i><v>M\u{00E4}rtens</v></i><i><v>M\u{00F6}ller</v></i></l>";
    let de = apply_driver("<xsl:sort select=\"v\" lang=\"de\"/>", "v", "l/i", "i");
    assert_eq!(
        text_of(&run(&de, xml).unwrap()),
        "[M\u{00E4}rtens][M\u{00F6}ller][Mueller]"
    );
    let plain = apply_driver("<xsl:sort select=\"v\"/>", "v", "l/i", "i");
    assert_eq!(
        text_of(&run(&plain, xml).unwrap()),
        "[Mueller][M\u{00E4}rtens][M\u{00F6}ller]"
    );
}

#[test]
fn sort_lang_avt_value_drives_the_collation() {
    // Probe 39 — a dynamic @lang is evaluated at runtime and its VALUE
    // decides the collation (an earlier version evaluated it and threw it away).
    let xml = "<l><i><v>a</v></i><i><v>A</v></i></l>";
    let dyn_lang = apply_driver("<xsl:sort select=\"v\" lang=\"{'de'}\"/>", "v", "l/i", "i");
    assert_eq!(text_of(&run(&dyn_lang, xml).unwrap()), "[a][A]");
    // An unresolvable dynamic value keeps the byte order.
    let bad = apply_driver("<xsl:sort select=\"v\" lang=\"{'xx'}\"/>", "v", "l/i", "i");
    assert_eq!(text_of(&run(&bad, xml).unwrap()), "[A][a]");
}

#[test]
fn sort_avt_order_descends() {
    // Probe 37: a dynamic @order is evaluated at runtime (name-only
    // match, the caller's context node/size).
    let xsl = apply_driver(
        "<xsl:sort select=\"v\" order=\"{'descending'}\"/>",
        "v",
        "l/i",
        "i",
    );
    assert_eq!(text_of(&run(&xsl, LANG_XML).unwrap()), "[b][a][B][A]");
}

#[test]
fn sort_avt_order_from_a_variable() {
    // Probe 46: {$o} reads the caller's local variable.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:variable name="o" select="'descending'"/><ul><xsl:apply-templates select="l/i"><xsl:sort select="v" order="{$o}"/></xsl:apply-templates></ul></xsl:template>
  <xsl:template match="i"><li>[<xsl:value-of select="v"/>]</li></xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, LANG_XML).unwrap()), "[b][a][B][A]");
}

#[test]
fn sort_avt_datatype_number() {
    // Probe 38: a dynamic @data-type.
    let xsl = apply_driver(
        "<xsl:sort select=\"v\" data-type=\"{'number'}\"/>",
        "v",
        "nums/n",
        "n",
    );
    assert_eq!(
        text_of(&run(&xsl, NUM_XML).unwrap()),
        "[abc][-3][ 5 ][9][10][1e2]"
    );
}

#[test]
fn sort_avt_invalid_value_fails() {
    // The DYNAMIC path raises the context state on an invalid value
    // (xsltutils.c:771 → state=ERROR → the transform fails) — unlike the
    // static path's warning-only default.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:variable name="dt" select="'bogus'"/><ul><xsl:apply-templates select="nums/n"><xsl:sort select="v" data-type="{$dt}"/></xsl:apply-templates></ul></xsl:template>
  <xsl:template match="n"><li>[<xsl:value-of select="v"/>]</li></xsl:template>"#,
    );
    assert!(run(&xsl, NUM_XML).is_err());
}

#[test]
fn sort_avt_unmatched_brace_fails() {
    // Probes 44/45: the unmatched '{' in a dynamic attribute raises the
    // context state (templates.c:319) → the transform fails.
    let xsl = apply_driver("<xsl:sort select=\"v\" lang=\"{'}'\"/>", "v", "l/i", "i");
    assert!(run(&xsl, LANG_XML).is_err());
    let xsl2 = apply_driver(
        "<xsl:sort select=\"v\" order=\"{'descending'\"/>",
        "v",
        "l/i",
        "i",
    );
    assert!(run(&xsl2, LANG_XML).is_err());
}

#[test]
fn sort_with_param_after_the_first_sort_is_passed() {
    // Probe 31: the inner walk (:5030-5066) collects with-params that
    // come AFTER the first sort.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:apply-templates select="l/i"><xsl:sort select="v"/><xsl:with-param name="p" select="'PASSED'"/></xsl:apply-templates></xsl:template>
  <xsl:template match="i"><xsl:param name="p" select="'DEFAULT'"/>[<xsl:value-of select="$p"/>]</xsl:template>"#,
    );
    assert_eq!(
        text_of(&run(&xsl, LANG_XML).unwrap()),
        "[PASSED][PASSED][PASSED][PASSED]"
    );
}

#[test]
fn for_each_leading_sorts_work() {
    // Probes 29/30/41 through xsl:for-each — the same engine, the body
    // starts after the leading sorts.
    let xsl = sheet(
        r#"  <xsl:template match="/"><ul><xsl:for-each select="l/i"><xsl:sort select="v" order="descending"/><xsl:sort select="w"/><li>[<xsl:value-of select="w"/>]</li></xsl:for-each></ul></xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, STAB_XML).unwrap()), "[3][1][2]");
}

#[test]
fn sort_empty_and_single_node_lists_are_ok() {
    // Probes 34/35 — and the ≤1-node early return (:1210-1211) means the
    // AVT attributes are NEVER evaluated for such a list: a broken dynamic
    // @data-type stays unobserved.
    let xsl = apply_driver("<xsl:sort select=\"v\"/>", "v", "nums/n", "n");
    assert!(run(&xsl, "<nums/>").is_ok());
    let out = run(&xsl, "<nums><n><v>7</v></n></nums>").unwrap();
    assert_eq!(text_of(&out), "[7]");
    let broken = apply_driver(
        "<xsl:sort select=\"v\" data-type=\"{'bogus'\"/>",
        "v",
        "nums/n",
        "n",
    );
    assert!(run(&broken, "<nums><n><v>7</v></n></nums>").is_ok());
}

#[test]
fn fifteen_sorts_succeed_without_sorting() {
    // Probe 28: nbsorts >= XSLT_MAX_SORT → xsltDefaultSortFunction
    // returns WITHOUT sorting (:1200-1202) — document order, success.
    let sorts = "<xsl:sort select=\"v\"/>".repeat(15);
    let xsl = apply_driver(&sorts, "v", "nums/n", "n");
    let out = run(&xsl, NUM_XML).unwrap();
    assert_eq!(text_of(&out), "[10][9][abc][-3][ 5 ][1e2]");
}

#[test]
fn sixteen_sorts_fail_with_libxlts_two_different_states() {
    // Probes 26/27 + the 16th sort fails on BOTH paths, but
    // libxslt gives them DIFFERENT states — the same split as the
    // non-node-set select (:4906 stops vs :5477 does not).
    //
    // apply-templates (transform.c:5054-5060): `xsltTransformError` with
    // libxslt's OWN text (the collected count, "this processor's
    // settings.") AND `ctxt->state = XSLT_STATE_STOPPED` → rc 10.
    // for-each (:5523-5528): a DIFFERENT text ("maximum (%d) allowed by
    // this processor.") and `goto error` WITHOUT touching the state → rc 9.
    // Do NOT harmonise the two.
    // BOTH arms are log entries now, and the run arm prints the
    // WHOLE log, so each carries the `runtime error:` context line of the node
    // the C passes: `cur`, the 16th `xsl:sort` element (transform.c:5055 /
    // :5524) — NOT the apply-templates / for-each instruction `ctxt->inst`
    // names. The format string's trailing `\n` is stripped.
    let sorts = "<xsl:sort select=\"v\"/>".repeat(16);
    let xsl = apply_driver(&sorts, "v", "nums/n", "n");
    match run(&xsl, NUM_XML) {
        Err(Error::Stopped(text)) => assert_eq!(
            text,
            "runtime error: element sort\nThe number (15) of xsl:sort instructions \
                 exceeds the maximum allowed by this processor's settings.",
            "libxslt's own text under the xsl:sort's context line"
        ),
        other => panic!("expected the STOPPED site, got {other:?}"),
    }
    let xsl2 = sheet(&format!(
        r#"  <xsl:template match="/"><xsl:for-each select="nums/n">{sorts}<li/></xsl:for-each></xsl:template>"#
    ));
    match run(&xsl2, NUM_XML) {
        Err(Error::Runtime(text)) => assert_eq!(
            text,
            "runtime error: element sort\nThe number of xsl:sort instructions exceeds \
                 the maximum (15) allowed by this processor."
        ),
        other => panic!("expected the ERROR site, got {other:?}"),
    }
}

#[test]
fn a_failing_sort_select_is_an_empty_stopped_site() {
    // xsltutils.c:1092 + :1135-1137: when the compiled select
    // evaluates to NULL, `ctxt->state = XSLT_STATE_STOPPED; results[i] =
    // NULL;` with NO `xsltTransformError`. So this is an EMPTY-STOPPED site
    // — the twin of xsl:if / xsl:when's `res == -1` — and the
    // run error `apply_stylesheet` notes afterwards is CONSUMED without
    // taking a log place. Before this step the raw XPath error rode out as
    // `Runtime` (rc 9) WITH our own text; libxslt prints nothing and exits
    // 10. `$nope` is an undeclared variable → the eval fails.
    // The site still logs NOTHING, but the run arm prints the WHOLE log, and the sort key's
    // undeclared `$nope` made the lookup hook log its pair BEFORE this site. The context line names
    // `sort`, NOT apply-templates: xsltutils.c:1075 pins `ctxt->inst = sort` for the whole key loop
    // (restored at :1140). ONE pair PER NODE, not one: libxslt's key loop goes ON after a NULL key
    // (xsltutils.c:1135-1137 `results[i] = NULL`), so the hook fires for every node. Answer TWO and
    // THREE pairs and `sort-key-undef` (2 `a` nodes) two; this sheet's NUM_XML holds SIX `n`
    // elements, so the log is the pair repeated six times.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:apply-templates select="nums/n"><xsl:sort select="$nope"/></xsl:apply-templates></xsl:template>
  <xsl:template match="n"><li/></xsl:template>"#,
    );
    let six = vec![hook_pair("sort"); 6].join("\n");
    match run(&xsl, NUM_XML) {
        Err(Error::Stopped(text)) => {
            assert_eq!(text, six, "one pair PER node is the log")
        }
        other => panic!("expected the STOPPED site, got {other:?}"),
    }
}

#[test]
fn a_failed_sort_level_never_computes_the_next_one() {
    // xsltutils.c:1290-1291 (`xsltDefaultSortFunction`): `results = resultsTab[0]; if (results ==
    // NULL) goto cleanup;` — a level whose keys are NULL goes to cleanup, so the DEEPER `xsl:sort`
    // is never computed and adds nothing to the log. The judge answers the FIRST level's pairs only
    // (TWO nodes → two `nope` pairs, and NO `nope2` line beside them).
    let xsl = sheet(
        r#"  <xsl:template match="/"><out><xsl:apply-templates select="l/i"><xsl:sort select="$nope"/><xsl:sort select="$nope2"/></xsl:apply-templates></out></xsl:template>
  <xsl:template match="i"><li/></xsl:template>"#,
    );
    let two = vec![hook_pair("sort"); 2].join("\n");
    match run(&xsl, "<l><i/><i/></l>") {
        Err(Error::Stopped(text)) => {
            assert_eq!(text, two, "the deeper level is never computed")
        }
        other => panic!("expected the STOPPED site, got {other:?}"),
    }
}

#[test]
fn a_failing_sort_select_stays_silent_behind_an_earlier_rejection() {
    // The no-log-place rule: a rejection that happened BEFORE
    // the sort must stay the last logged event, because the sort's stop logs
    // nothing. Same shape as
    // `a_silent_stop_leaves_an_earlier_rejection_as_the_last_logged_event`.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:for-each select="$nope"><xsl:sort select="$nope2"/></xsl:for-each></xsl:template>"#,
    );
    // The for-each select fails FIRST (:5486-5488, a `stop_site` that DOES
    // take a log place), so the sort is never reached: the reported text is
    // the for-each one, not empty.
    // The for-each site is a LOG entry now, so its pair carries
    // `inst`'s context line and the hook's pair precedes it.
    match run(&xsl, NUM_XML) {
        Err(Error::Stopped(text)) => assert_eq!(
            text,
            format!(
                "{}\nruntime error: element for-each\n\
                     Failed to evaluate the 'select' expression.",
                hook_pair("for-each")
            ),
            "the for-each site logs first; the silent sort stop never runs"
        ),
        other => panic!("expected the STOPPED site, got {other:?}"),
    }
}

#[test]
fn sort_bad_select_rejects_the_load() {
    // Probes 23/24: a failing (or empty) select expression is
    // style->errors++ → the stylesheet does not load.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:apply-templates select="l/i"><xsl:sort select="((("/></xsl:apply-templates></xsl:template>"#,
    );
    assert!(matches!(
        TransformContext::new(&compile(&xsl), &src("<doc/>")),
        Err(Error::Stylesheet(_))
    ));
    let xsl2 = sheet(
        r#"  <xsl:template match="/"><xsl:apply-templates select="l/i"><xsl:sort select=""/></xsl:apply-templates></xsl:template>"#,
    );
    assert!(matches!(
        TransformContext::new(&compile(&xsl2), &src("<doc/>")),
        Err(Error::Stylesheet(_))
    ));
}

#[test]
fn sort_with_a_child_rejects_the_load() {
    // Probe 22: "xsl:sort : is not empty" (a whitespace child was already
    // removed by preprocessing — probe 22b — so it does NOT trigger it).
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:apply-templates select="l/i"><xsl:sort select="v"><xsl:text>x</xsl:text></xsl:sort></xsl:apply-templates></xsl:template>"#,
    );
    assert!(matches!(
        TransformContext::new(&compile(&xsl), &src("<doc/>")),
        Err(Error::Stylesheet(_))
    ));
    let xsl2 = sheet(
        r#"  <xsl:template match="/"><xsl:apply-templates select="l/i"><xsl:sort select="v"> </xsl:sort></xsl:apply-templates></xsl:template>"#,
    );
    assert!(run(&xsl2, LANG_XML).is_ok());
}

#[test]
fn stray_sort_rejects_the_load() {
    // Probes 42/43/33: "element sort is not allowed within that context"
    // — a sort whose DIRECT parent is not apply-templates/for-each.
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:sort select="."/><ul/></xsl:template>"#);
    assert!(matches!(
        TransformContext::new(&compile(&xsl), &src("<doc/>")),
        Err(Error::Stylesheet(_))
    ));
    let xsl2 = sheet(
        r#"  <xsl:template match="/"><xsl:choose><xsl:when test="true()"><xsl:sort select="."/></xsl:when></xsl:choose></xsl:template>"#,
    );
    assert!(matches!(
        TransformContext::new(&compile(&xsl2), &src("<doc/>")),
        Err(Error::Stylesheet(_))
    ));
    let xsl3 = sheet(
        r#"  <xsl:template match="/"><xsl:call-template name="t"><xsl:sort select="."/></xsl:call-template></xsl:template>
  <xsl:template name="t"><xsl:value-of select="'x'"/></xsl:template>"#,
    );
    assert!(matches!(
        TransformContext::new(&compile(&xsl3), &src("<doc/>")),
        Err(Error::Stylesheet(_))
    ));
}

#[test]
fn literal_result_stylesheet_skips_the_sort_parent_check() {
    // preproc.c:169-171 — style->literal_result skips the check: the sort
    // compiles, and the run reports it and fails at its end.
    let xsl = r#"<?xml version="1.0"?>
<doc xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xsl:version="1.0"><xsl:sort select="."/></doc>
"#;
    Stylesheet::compile(parse(xsl.as_bytes()).unwrap()).unwrap();
    assert!(matches!(run(xsl, "<doc/>"), Err(Error::Runtime(_))));
}

#[test]
fn current_in_a_sort_select_is_the_list_node() {
    // xsltutils.c:1075-1079 — every sort key is evaluated with the LIST node
    // as the context node. Ascending by string-length reorders 22,1 into
    // 1,22 (two equal keys would leave the document order alone).
    let xsl = sheet(
        r#"<xsl:template match="/"><out><xsl:apply-templates select="r/a"><xsl:sort select="string-length(current())"/></xsl:apply-templates></out></xsl:template>"#,
    );
    let out = run(&xsl, "<r><a>22</a><a>1</a></r>").unwrap();
    assert_eq!(text_of(&out), "122");
}

/// preproc.c:752-758 — `xsl:sort`, whose message keeps the C's own
/// `xsltSortComp:` wording.
#[test]
fn engine_start_sort_prints_the_block_then_the_pair() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><out><xsl:for-each select="a"><xsl:sort select="a b"/></xsl:for-each></out></xsl:template>"#,
    );
    assert_eq!(
        engine_error_text(&xsl),
        "XPath error : Invalid expression\na b\n  ^\n\
             compilation error: element sort\n\
             xsltSortComp: could not compile select expression 'a b'"
    );
}

/// The children arm's SEVERITY: only the VARIABLE arm
/// (:1865-1873) is `style->errors++` (the load fails); the PARAM arm (:1933)
/// and the WITH-PARAM arm (:1377) are `style->warnings++`, so a warnings count
/// reads them. `PendingDiags` flattens a line to text, so the counter is pinned
/// here — the task is what makes the capi read it.
#[test]
fn children_arm_severity_names_the_counter() {
    assert_eq!(VarKind::Variable.children_arm().1, DiagSeverity::Error);
    assert_eq!(VarKind::Param.children_arm().1, DiagSeverity::Warning);
    assert_eq!(VarKind::WithParam.children_arm().1, DiagSeverity::Warning);
}
