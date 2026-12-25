//! Tests: templates.

use super::*;

#[test]
fn apply_one_template_accepts_an_empty_body() {
    let style = compile(&sheet(r#"<xsl:template match="/"/>"#));
    let input = src("<r/>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    let elem = style.registry.templates[0].elem;
    let body = style.doc.children(elem);
    assert!(body.is_empty());
    // transform.c:3322 — `list == NULL` returns; an empty body reaches the
    // same place through the `body.is_empty()` arm (runtime.rs:7683).
    ctx.apply_one_template(input.root(), body).unwrap();
    let out = ctx.output.borrow();
    assert!(out.children(out.root()).is_empty());
}

#[test]
fn select_restricts_the_node_list() {
    let xsl =
        sheet(r#"  <xsl:template match="/"><xsl:apply-templates select="doc/a"/></xsl:template>"#);
    let out = run(&xsl, "<doc><a>x</a><b>y</b></doc>").unwrap();
    assert_eq!(text_of(&out), "x");
}

#[test]
fn select_yields_document_order() {
    let xsl =
        sheet(r#"  <xsl:template match="/"><xsl:apply-templates select="doc/*"/></xsl:template>"#);
    let out = run(&xsl, "<doc><a>x</a><b>y</b></doc>").unwrap();
    assert_eq!(text_of(&out), "xy");
}

#[test]
fn mode_selects_templates() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:apply-templates select="doc/foo" mode="m"/></xsl:template>
  <xsl:template match="foo" mode="m">M</xsl:template>
  <xsl:template match="foo">F</xsl:template>"#,
    );
    let out = run(&xsl, "<doc><foo/></doc>").unwrap();
    // mode="m" reaches only the mode template; the mode-less one stays out.
    assert_eq!(text_of(&out), "M");
}

#[test]
fn prefixed_mode_resolves() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:apply-templates select="doc/foo" mode="p:m"/></xsl:template>
  <xsl:template match="foo" mode="p:m">M</xsl:template>"#,
    );
    let out = run(&xsl, "<doc><foo/></doc>").unwrap();
    assert_eq!(text_of(&out), "M");
}

#[test]
fn body_text_is_copied_in_order() {
    let xsl = sheet(
        r#"  <xsl:template match="/">A<xsl:apply-templates select="doc/b"/>B</xsl:template>"#,
    );
    let out = run(&xsl, "<doc><a>x</a><b>y</b></doc>").unwrap();
    assert_eq!(text_of(&out), "AyB");
}

#[test]
fn text_children_can_match_templates() {
    // default_process's text-child branch: the lookup runs first (with
    // the parent's context values); a match applies the template, no
    // match copies the text.
    let xsl = sheet(
        r#"  <xsl:template match="/">R<xsl:apply-templates/></xsl:template>
  <xsl:template match="text()">T</xsl:template>"#,
    );
    let out = run(&xsl, "<r>hi</r>").unwrap();
    assert_eq!(text_of(&out), "RT");
}

#[test]
fn empty_node_list_produces_no_output() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:apply-templates select="doc/zzz"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc><a>x</a></doc>").unwrap();
    assert_eq!(text_of(&out), "");
}

#[test]
fn bad_select_is_rejected_at_engine_start() {
    // The template is never invoked, but libxslt compiles every select at
    // load (preproc.c:1618-1623) → the whole stylesheet fails; the
    // engine-start walk reproduces that rejection.
    let xsl =
        sheet(r#"  <xsl:template match="never"><xsl:apply-templates select="1+"/></xsl:template>"#);
    assert!(matches!(
        TransformContext::new(&compile(&xsl), &src("<doc/>")),
        Err(Error::Stylesheet(_))
    ));
}

#[test]
fn the_profiler_counts_template_calls_behind_the_flag() {
    // With the `profile` bit on, `TransformContext::build`
    // creates the state (transform.c:5879-5881 `ctxt->profile = 1`) and
    // `apply_xslt_template` enters/exits it (transform.c:3137-3143/3254-3275).
    // The TABLE is handled elsewhere; this pins the COUNTERS end-to-end.
    crate::profile::set_profile(true);
    let style = compile(&sheet(r#"<xsl:template match="/"><out/></xsl:template>"#));
    let doc = src("<doc/>");
    let ctx = TransformContext::new(&style, &doc).unwrap();
    // The state exists behind the flag.
    assert!(ctx.profiler.borrow().is_some());
    ctx.run().unwrap();
    // The root template ran once → exactly one counted application.
    let calls = ctx
        .profiler
        .borrow()
        .as_ref()
        .expect("created")
        .total_calls();
    assert_eq!(calls, 1);
    crate::profile::set_profile(false);
}

#[test]
fn the_profiling_table_is_formatted_at_the_end_of_the_walk() {
    // transform.c:6166 `xsltSaveProfiling(ctxt, profile)` reads
    // the counters this code threads and writes the table. The ROW ORDER
    // follows the wall-clock time column, so this pins the STRUCTURE:
    // one block per template that ran, the call counts, and the index section.
    crate::profile::set_profile(true);
    let style = compile(&sheet(concat!(
        r#"<xsl:template match="/"><w><xsl:call-template name="t2"/></w></xsl:template>"#,
        r#"<xsl:template name="t2"><n/></xsl:template>"#,
    )));
    let doc = src("<doc/>");
    let ctx = TransformContext::new(&style, &doc).unwrap();
    ctx.run().unwrap();
    let table = ctx.profiling_table().expect("the flag is on");
    // Both templates ran once — the Total row's CALLS column is 2.
    assert!(
        table.contains("Total                                2"),
        "{table}"
    );
    // One `-----` block per listed template (xsltutils.c:2373).
    let bar = "-".repeat(47);
    assert_eq!(table.matches(bar.as_str()).count(), 2);
    // The index section names both: the bare `/` through `pretty_templ_match`
    // and `t2` through `templ->name`.
    assert!(table.contains(" t2 ("), "{table}");
    assert!(table.contains("Index by function name\n"), "{table}");
    crate::profile::set_profile(false);
}

#[test]
fn unresolvable_mode_prefix_is_rejected() {
    // xsltGetQNameURI2 (xsltutils.c:953-966): no namespace bound to the
    // prefix → errors++. ("p" IS declared by sheet().)
    let xsl =
        sheet(r#"  <xsl:template match="/"><xsl:apply-templates mode="q:m"/></xsl:template>"#);
    assert!(matches!(
        TransformContext::new(&compile(&xsl), &src("<doc/>")),
        Err(Error::Stylesheet(_))
    ));
}

#[test]
fn the_dump_prints_name_match_and_mode_as_three_clauses() {
    // extra.c:62-70 — one `name %s ` clause per NON-NULL field, in the order
    // name, match, mode, each followed by a space. `templ->match` is the RAW
    // `@match` (xslt.c:5452), so `/` prints verbatim (probe2 W7:
    // `#0 name t name / `).
    with_dump_ctx(
        r#"<xsl:template name="t" match="/" mode="m"><xsl:call-template name="t"/></xsl:template>"#,
        |ctx| {
            ctx.templ_stack.borrow_mut().push((0, 0));
            assert_eq!(
                ctx.xslt_debug_dump(),
                "Templates:\n#0 name t name / name m \nVariables:\n"
            );
        },
    );
}

#[test]
fn the_dump_caps_each_block_at_fifteen_lines() {
    // extra.c:60/:74 — `i < 15`: a 20-deep recursion answers 15 lines per
    // block, counted from the TOP (probe3 `d-seq-20` / `v-cap16`).
    with_dump_ctx(
        r#"<xsl:template match="/"><xsl:apply-templates select="."/></xsl:template>"#,
        |ctx| {
            let mut stack = ctx.templ_stack.borrow_mut();
            for _ in 0..20 {
                stack.push((0, 0));
            }
            drop(stack);
            let mut vars = ctx.local_stack.borrow_mut();
            for i in 0..20 {
                vars.push(dump_elem(&format!("v{i}"), VarKind::Variable));
            }
            drop(vars);
            let dump = ctx.xslt_debug_dump();
            // 1 header + 15 template lines + 1 header + 15 slots × TWO lines
            // (`#%d\n` then `name \n`, extra.c:79/:94).
            assert_eq!(dump.lines().count(), 47, "{dump}");
            assert!(dump.starts_with("Templates:\n#0 name / \n"), "{dump}");
            assert!(
                dump.contains("#14 name / \nVariables:\n#0\nvar v19 \n"),
                "{dump}"
            );
        },
    );
}

#[test]
fn the_chain_prints_uncapped_under_one_slot() {
    // extra.c:81 — the inner `while (cur != NULL)` has NO cap; the `i < 15`
    // bound (:74) counts SLOTS only. A 16-entry chain prints all 16 under
    // its one slot (the C's inner loop runs to `cur == NULL`).
    with_dump_ctx(
        r#"<xsl:template match="/"><xsl:call-template name="t"/></xsl:template>"#,
        |ctx| {
            let mut stack = ctx.local_stack.borrow_mut();
            let mut head = dump_elem("w0", VarKind::WithParam);
            let tail = (1..16).map(|i| dump_elem(&format!("w{i}"), VarKind::WithParam));
            head.chain = (tail.collect::<Vec<_>>().into(), 0);
            stack.push(head);
            drop(stack);
            let dump = ctx.xslt_debug_dump();
            // "Templates:\n" + "Variables:\n" + "#0\n" + 16 entry lines.
            assert_eq!(dump.lines().count(), 19, "{dump}");
            assert!(dump.contains("#0\nw0 \nw1 \n"), "{dump}");
            assert!(dump.ends_with("w15 \n"), "{dump}");
        },
    );
}

#[test]
fn deep_but_finite_recursion_still_produces_output() {
    // The same stack budget must not turn a LEGAL deep chain into a
    // failure: 200 nested elements, each applying templates to its own
    // child, is far below 3000 and must serialise.
    let mut nested = String::new();
    for _ in 0..200 {
        nested.push_str("<n>");
    }
    nested.push_str("leaf");
    for _ in 0..200 {
        nested.push_str("</n>");
    }
    let xsl = sheet(r#"  <xsl:template match="n"><xsl:apply-templates/></xsl:template>"#);
    let out =
        crate::transform(xsl.as_bytes(), "rec.xsl", nested.as_bytes(), "in.xml", &[]).unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "<?xml version=\"1.0\"?>\nleaf\n"
    );
}

// ------------------------------------------------------------------
// The attribute-set attrs MERGE. An imported style is parsed as
// its own style, so its set children are PRECOMPILED AT LOAD
// (xslt.c:6233/171/6565) — the arena merge makes those NodeIds valid in
// the shared tables. xsltResolveAttrSet merges a same-named set from
// xsltNextImport(style) into the resolved set with first-wins dedup and
// REMOVES it from the import's table (attributes.c:629-647), and every
// surviving imported set is MOVED into the TOP table (attributes.c:684) —
// the runtime reads only that table (attributes.c:1206-1208).
// ------------------------------------------------------------------

#[test]
fn same_named_imported_set_merges_into_the_principal() {
    // bug-131 shape: the principal declares `s` (a=FROM-MAIN); the import
    // declares the SAME name with a=FROM-IMPORT and b=ONLY-IMPORT. The
    // merge keeps the principal's `a` (first wins) and APPENDS `b`.
    let dir = attr_scratch("attr-merge");
    std::fs::write(
        dir.join("inc.xsl"),
        sheet(
            r#"  <xsl:attribute-set name="s">
    <xsl:attribute name="a">FROM-IMPORT</xsl:attribute>
    <xsl:attribute name="b">ONLY-IMPORT</xsl:attribute>
  </xsl:attribute-set>"#,
        ),
    )
    .unwrap();
    std::fs::write(
            dir.join("style.xsl"),
            import_sheet(
                &["inc.xsl"],
                r#"  <xsl:attribute-set name="s"><xsl:attribute name="a">FROM-MAIN</xsl:attribute></xsl:attribute-set>
  <xsl:template match="/"><xsl:element name="e" use-attribute-sets="s"/></xsl:template>"#,
            ),
        )
        .unwrap();
    let out = run_attr_scratch(&dir, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<e a=\"FROM-MAIN\" b=\"ONLY-IMPORT\"/>\n");
}

#[test]
fn an_import_only_set_is_moved_into_the_top_table() {
    // bug-190 shape: the set is declared ONLY in the import. The move
    // (attributes.c:684) puts it in the TOP table, which is the only one the
    // runtime reads — earlier, the element got no attributes at all.
    let dir = attr_scratch("attr-move");
    std::fs::write(
            dir.join("inc.xsl"),
            sheet(r#"  <xsl:attribute-set name="s"><xsl:attribute name="a">FROM-IMPORT</xsl:attribute></xsl:attribute-set>"#),
        )
        .unwrap();
    std::fs::write(
            dir.join("style.xsl"),
            import_sheet(
                &["inc.xsl"],
                r#"  <xsl:template match="/"><xsl:element name="e" use-attribute-sets="s"/></xsl:template>"#,
            ),
        )
        .unwrap();
    let out = run_attr_scratch(&dir, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<e a=\"FROM-IMPORT\"/>\n");
}

#[test]
fn a_sibling_import_set_loses_the_name_collision() {
    // attributes.c:684 moves with xmlHashAddEntry2, which FAILS on an
    // existing key → asctx.error: the losing set is freed and nothing later
    // is resolved or moved. It does NOT increment style->errors, so the load
    // still SUCCEEDS. The chain is [P, LAST-declared import, ...], so the
    // last declared import (b.xsl) wins and a.xsl's same-named set drops.
    let dir = attr_scratch("attr-collide");
    std::fs::write(
            dir.join("a.xsl"),
            sheet(r#"  <xsl:attribute-set name="s"><xsl:attribute name="x">A</xsl:attribute></xsl:attribute-set>"#),
        )
        .unwrap();
    std::fs::write(
        dir.join("b.xsl"),
        sheet(
            r#"  <xsl:attribute-set name="s">
    <xsl:attribute name="x">B</xsl:attribute>
    <xsl:attribute name="y">B2</xsl:attribute>
  </xsl:attribute-set>"#,
        ),
    )
    .unwrap();
    std::fs::write(
            dir.join("style.xsl"),
            import_sheet(
                &["a.xsl", "b.xsl"],
                r#"  <xsl:template match="/"><xsl:element name="e" use-attribute-sets="s"/></xsl:template>"#,
            ),
        )
        .unwrap();
    let out = run_attr_scratch(&dir, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<e x=\"B\" y=\"B2\"/>\n");
}

// --- The merge scope is the WHOLE rest of the chain ------------
// `xsltNextImport` (imports.c:297-310) is the pre-order DFS successor:
// `cur->imports`, else `cur->next`, else the first ANCESTOR with a `next`.
// So `xsltResolveAttrSet`'s merge loop (attributes.c:629-647) reaches EVERY
// chain position below the owner, not just the owner's own import subtree.

#[test]
fn sibling_import_sets_union_in_precedence_order() {
    // attribset46 shape: two SIBLING imports (neither imports anything) both
    // declare `s`. The chain is [P, b, a] (last declared first), so b is the
    // merge target and a's non-conflicting `foo` must be APPENDED. Earlier, the scope was b's own
    // (empty) subtree and `foo` was dropped.
    let dir = attr_scratch("attr-sibling-union");
    std::fs::write(
        dir.join("a.xsl"),
        sheet(
            r#"  <xsl:attribute-set name="s">
    <xsl:attribute name="baz">one</xsl:attribute>
    <xsl:attribute name="foo">ten</xsl:attribute>
  </xsl:attribute-set>"#,
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("b.xsl"),
        sheet(
            r#"  <xsl:attribute-set name="s">
    <xsl:attribute name="baz">two</xsl:attribute>
    <xsl:attribute name="poo">twenty</xsl:attribute>
  </xsl:attribute-set>"#,
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["a.xsl", "b.xsl"],
            r#"  <xsl:template match="/"><e xsl:use-attribute-sets="s"/></xsl:template>"#,
        ),
    )
    .unwrap();
    let out = run_attr_scratch(&dir, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<e baz=\"two\" poo=\"twenty\" foo=\"ten\"/>\n");
}

#[test]
fn three_sibling_import_sets_union_in_chain_order() {
    // Every style below the target contributes: [P, i3, i2, i1] → a3, a2, a1.
    let dir = attr_scratch("attr-three-siblings");
    for (file, attr) in [
        ("i1.xsl", ("a1", "1")),
        ("i2.xsl", ("a2", "2")),
        ("i3.xsl", ("a3", "3")),
    ] {
        std::fs::write(
                dir.join(file),
                sheet(&format!(
                    "  <xsl:attribute-set name=\"s\"><xsl:attribute name=\"{}\">{}</xsl:attribute></xsl:attribute-set>",
                    attr.0, attr.1
                )),
            )
            .unwrap();
    }
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["i1.xsl", "i2.xsl", "i3.xsl"],
            r#"  <xsl:template match="/"><e xsl:use-attribute-sets="s"/></xsl:template>"#,
        ),
    )
    .unwrap();
    let out = run_attr_scratch(&dir, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<e a3=\"3\" a2=\"2\" a1=\"1\"/>\n");
}

#[test]
fn a_sibling_below_a_nested_import_is_merged() {
    // Document order x, w; w imports y → the chain is [P, w, y, x]. w's OWN
    // subtree covers y ONLY, so x — a SIBLING reached through
    // `w->parent->next` (imports.c:304-308) — used to be missed: the old
    // scope gave `w1 y1` and then x's set lost the name collision at the
    // move (attributes.c:684). libxslt appends it: `w1 y1 x1`.
    let dir = attr_scratch("attr-sibling-after-nested");
    std::fs::write(
        dir.join("w.xsl"),
        sheet(
            r#"  <xsl:import href="y.xsl"/>
  <xsl:attribute-set name="s"><xsl:attribute name="w1">W</xsl:attribute></xsl:attribute-set>"#,
        ),
    )
    .unwrap();
    std::fs::write(
            dir.join("y.xsl"),
            sheet(r#"  <xsl:attribute-set name="s"><xsl:attribute name="y1">Y</xsl:attribute></xsl:attribute-set>"#),
        )
        .unwrap();
    std::fs::write(
            dir.join("x.xsl"),
            sheet(r#"  <xsl:attribute-set name="s"><xsl:attribute name="x1">X</xsl:attribute></xsl:attribute-set>"#),
        )
        .unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["x.xsl", "w.xsl"],
            r#"  <xsl:template match="/"><e xsl:use-attribute-sets="s"/></xsl:template>"#,
        ),
    )
    .unwrap();
    let out = run_attr_scratch(&dir, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<e w1=\"W\" y1=\"Y\" x1=\"X\"/>\n");
}

#[test]
fn a_nested_import_only_set_still_merges() {
    // CONTROL: the whole chain is one nested subtree, so the old subtree
    // scope was already right here — the fix must not break it.
    let dir = attr_scratch("attr-nested-only");
    std::fs::write(
        dir.join("x.xsl"),
        sheet(
            r#"  <xsl:import href="y.xsl"/>
  <xsl:attribute-set name="s"><xsl:attribute name="x1">X</xsl:attribute></xsl:attribute-set>"#,
        ),
    )
    .unwrap();
    std::fs::write(
            dir.join("y.xsl"),
            sheet(r#"  <xsl:attribute-set name="s"><xsl:attribute name="y1">Y</xsl:attribute></xsl:attribute-set>"#),
        )
        .unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["x.xsl"],
            r#"  <xsl:template match="/"><e xsl:use-attribute-sets="s"/></xsl:template>"#,
        ),
    )
    .unwrap();
    let out = run_attr_scratch(&dir, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<e x1=\"X\" y1=\"Y\"/>\n");
}

#[test]
fn imported_key_is_usable_from_a_principal_template() {
    // The import declares the key; the principal uses key(). Chain-wide keys
    // (xsltCountKeys, transform.c:5745-5752) make the definition findable.
    let dir = attr_scratch("chain-key");
    std::fs::write(
        dir.join("inc.xsl"),
        sheet(r#"  <xsl:key name="k" match="item" use="@id"/>"#),
    )
    .unwrap();
    std::fs::write(
            dir.join("style.xsl"),
            import_sheet(
                &["inc.xsl"],
                r#"  <xsl:template match="/"><out><xsl:value-of select="key('k','2')"/></out></xsl:template>"#,
            ),
        )
        .unwrap();
    let out =
        run_attr_scratch(&dir, "<doc><item id=\"1\"/><item id=\"2\">TWO</item></doc>").unwrap();
    assert_eq!(ser(&out), "<out>TWO</out>\n");
}

#[test]
fn a_bad_instruction_in_an_imported_template_rejects_the_run() {
    // compile_instructions walks the chain (libxslt precompiles every
    // imported template body at LOAD — xsltParseStylesheetImportedDoc →
    // xsltParseTemplateContent): an unparsable select in an import rejects
    // the run exactly as for the principal. Earlier, the imported
    // body was not walked, so this would have succeeded.
    let dir = attr_scratch("chain-bad-import");
    std::fs::write(
        dir.join("inc.xsl"),
        sheet(r#"  <xsl:template match="node()"><xsl:value-of select="(((("/></xsl:template>"#),
    )
    .unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["inc.xsl"],
            r#"  <xsl:template match="/"><out/></xsl:template>"#,
        ),
    )
    .unwrap();
    assert!(run_attr_scratch(&dir, "<doc/>").is_err());
}

// ------------------------------------------------------------------
// Chain-aware lookup + apply — get_template/find_template walk
// the precedence chain, the FIRST matching style wins, and the template
// body runs from the style that DECLARED it (pattern.c:2295-2492,
// imports.c:415-421, transform.c:2923).
// ------------------------------------------------------------------

#[test]
fn imported_template_matches_and_is_applied() {
    // The import declares the only `foo` template. Earlier, the
    // principal-only lookup missed it and the built-in rules applied (the
    // element would NOT be copied).
    let dir = attr_scratch("chain-lookup");
    std::fs::write(
        dir.join("inc.xsl"),
        sheet(r#"  <xsl:template match="foo">FROM-IMPORT</xsl:template>"#),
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
    assert_eq!(ser(&out), "<out>FROM-IMPORT</out>\n");
}

#[test]
fn a_named_template_from_an_import_is_called() {
    // xsltFindTemplate walks the chain (imports.c:415-421) — a name declared
    // only in the import resolves, and the call runs THAT style's body.
    let dir = attr_scratch("chain-call");
    std::fs::write(
        dir.join("inc.xsl"),
        sheet(r#"  <xsl:template name="t">CALLED</xsl:template>"#),
    )
    .unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["inc.xsl"],
            r#"  <xsl:template match="/"><out><xsl:call-template name="t"/></out></xsl:template>"#,
        ),
    )
    .unwrap();
    let out = run_attr_scratch(&dir, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out>CALLED</out>\n");
}

#[test]
fn apply_imports_finds_the_template_of_an_import() {
    // The principal's `foo` wins the match, then apply-imports EXCLUDES the
    // principal's style and finds the import's `foo` (:4689-4690).
    let dir = attr_scratch("apply-imports");
    std::fs::write(
        dir.join("inc.xsl"),
        sheet(r#"  <xsl:template match="foo">IMPORTED</xsl:template>"#),
    )
    .unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["inc.xsl"],
            r#"  <xsl:template match="/">
    <out><xsl:apply-templates/></out>
  </xsl:template>
  <xsl:template match="foo">MAIN<xsl:apply-imports/></xsl:template>"#,
        ),
    )
    .unwrap();
    let out = run_attr_scratch(&dir, "<foo/>").unwrap();
    assert_eq!(ser(&out), "<out>MAINIMPORTED</out>\n");
}

#[test]
fn apply_imports_with_nothing_below_uses_the_built_in_rules() {
    // transform.c:4704-4707 — no template below the current style → the
    // built-in rules run (the element is NOT copied, its text is).
    let dir = attr_scratch("apply-imports-builtin");
    std::fs::write(dir.join("inc.xsl"), sheet("")).unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["inc.xsl"],
            r#"  <xsl:template match="foo"><out><xsl:apply-imports/></out></xsl:template>"#,
        ),
    )
    .unwrap();
    let out = run_attr_scratch(&dir, "<foo>txt</foo>").unwrap();
    assert_eq!(ser(&out), "<out>txt</out>\n");
}

#[test]
fn apply_imports_nested_excludes_each_style_in_turn() {
    // main imports imp1, imp1 imports imp2 → chain [main, imp1, imp2]. The outer apply-imports
    // excludes main and finds imp1, setting the rule to it; imp1's body's apply-imports then
    // excludes imp1 and finds imp2. (oracle probed)
    let dir = attr_scratch("apply-imports-nested");
    std::fs::write(
        dir.join("imp2.xsl"),
        sheet(r#"  <xsl:template match="a">IMP2</xsl:template>"#),
    )
    .unwrap();
    std::fs::write(
        dir.join("imp1.xsl"),
        import_sheet(
            &["imp2.xsl"],
            r#"  <xsl:template match="a">IMP1<xsl:apply-imports/></xsl:template>"#,
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["imp1.xsl"],
            r#"  <xsl:template match="/">
    <out><xsl:apply-templates select="//a"/></out>
  </xsl:template>
  <xsl:template match="a">MAIN<xsl:apply-imports/></xsl:template>"#,
        ),
    )
    .unwrap();
    let out = run_attr_scratch(&dir, "<doc><a>b</a></doc>").unwrap();
    assert_eq!(ser(&out), "<out>MAINIMP1IMP2</out>\n");
}

#[test]
fn lre_inherited_shadows_ancestor_different_href() {
    // E6/E7: the inherited block's xmlSearchNs sees ANCESTOR decls, but
    // xmlNewNs only rejects against the copy's OWN nsDef — an ancestor
    // decl with a different href does NOT block the inherited decl (E6),
    // the same href does (E7).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out xmlns:foo="urn:a"><xsl:apply-templates select="r"/></out></xsl:template>
  <xsl:template match="r"><inner/></xsl:template>"#,
        " xmlns:foo=\"urn:b\"",
    );
    let out = run(&xsl, "<r/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:foo=\"urn:a\"><inner xmlns:foo=\"urn:b\"/></out>\n"
    );
    let xsl2 = sheet_ns(
        r#"  <xsl:template match="/"><out xmlns:foo="urn:a"><xsl:apply-templates select="r"/></out></xsl:template>
  <xsl:template match="r"><inner/></xsl:template>"#,
        " xmlns:foo=\"urn:a\"",
    );
    let out2 = run(&xsl2, "<r/>").unwrap();
    assert_eq!(ser(&out2), "<out xmlns:foo=\"urn:a\"><inner/></out>\n");
}

#[test]
fn an_excluding_include_does_not_strip_an_earlier_include_s_declaration() {
    // The exclusion stack accumulates across includes and is never
    // popped (imports.c:259-263), and the inherited-namespace list is built
    // at each template's PARSE (xslt.c:5419) — so a template in an include
    // parsed BEFORE an excluding include still inherits the declaration.
    // The docbook corpus is exactly this: the autoidx module (included early)
    // keeps `xmlns:xlink` although later modules exclude it, and the excluding
    // module's OWN template does not inherit it.
    let dir = attr_scratch("excl-cut-runtime");
    std::fs::write(
        dir.join("mod1.xsl"),
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:x="urn:x">
  <xsl:template name="t1"><div>x</div></xsl:template>
</xsl:stylesheet>
"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("mod2.xsl"),
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:x="urn:x"
    exclude-result-prefixes="x">
  <xsl:template name="t2"><div>y</div></xsl:template>
</xsl:stylesheet>
"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:include href="mod1.xsl"/>
  <xsl:include href="mod2.xsl"/>
  <xsl:template match="/"><a><xsl:call-template name="t1"/><xsl:call-template name="t2"/></a></xsl:template>
</xsl:stylesheet>
"#,
    )
    .unwrap();
    let out = run_attr_scratch(&dir, "<r/>").unwrap();
    assert_eq!(
        ser(&out),
        "<a><div xmlns:x=\"urn:x\">x</div><div>y</div></a>\n"
    );
}

// --- Call-template / with-param ---------------------------------

#[test]
fn call_template_invokes_named_template() {
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:call-template name="foo"/></xsl:template><xsl:template name="foo">CALLED</xsl:template>"#,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "CALLED");
}

#[test]
fn call_template_prefixed_name_resolves() {
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:call-template name="p:foo"/></xsl:template><xsl:template name="p:foo">PFX</xsl:template>"#,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "PFX");
}

#[test]
fn call_template_missing_name_is_rejected_at_engine_start() {
    // xsltGetQNameProperty mandatory=1 (preproc.c:1571) — a missing @name
    // is style->errors++ → the whole stylesheet fails at load.
    let xsl = sheet(r#"<xsl:template match="/"><xsl:call-template/></xsl:template>"#);
    assert!(matches!(
        TransformContext::new(&compile(&xsl), &src("<doc/>")),
        Err(Error::Stylesheet(_))
    ));
}

/// The first `xsl:call-template` element under `root`, in document order.
fn first_call_node(doc: &Document, root: NodeId) -> Option<NodeId> {
    for &c in doc.children(root) {
        let n = doc.get(c);
        if n.kind == NodeKind::Element && n.name == "call-template" {
            return Some(c);
        }
        if let Some(found) = first_call_node(doc, c) {
            return Some(found);
        }
    }
    None
}

#[test]
fn call_template_caches_its_resolved_template_at_engine_start() {
    // libxslt's `comp->templ` cache (transform.c:4744-4747 — the lookup runs
    // ONCE, on the first call): the named registries and the chain are fixed
    // at load, so TransformContext::new resolves every call there and the
    // runtime reads the cache — no per-call registries Vec, chain scan, or
    // lookup-key allocation.
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:call-template name="t"/></xsl:template><xsl:template name="t">X</xsl:template>"#,
    );
    let style = compile(&xsl);
    let input = src("<doc/>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    let inst = first_call_node(&style.doc, style.doc.root()).unwrap();
    let hit = ctx.calls[&inst]
        .templ
        .expect("the resolvable name caches its template");
    // The OWNING style is the principal (position 0), and the cached index
    // names the template — not the match="/" rule.
    assert_eq!(hit.0, 0);
    assert_eq!(style.registry.templates[hit.1].name.as_deref(), Some("t"));
}

#[test]
fn call_template_caches_none_for_a_name_no_template_carries() {
    // The C's `comp->templ` stays NULL when the name is nowhere in the chain
    // (transform.c:4744-4757), so EVERY call re-logs — the cached None logs
    // the same text on every call.
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:call-template name="nope"/></xsl:template><xsl:template name="t">X</xsl:template>"#,
    );
    let style = compile(&xsl);
    let input = src("<doc/>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    let inst = first_call_node(&style.doc, style.doc.root()).unwrap();
    assert!(ctx.calls[&inst].templ.is_none());
}

#[test]
fn a_call_template_name_declared_in_both_styles_resolves_to_the_principal() {
    // xsltFindTemplate's FIRST-wins over the chain (imports.c:415-421 — the
    // principal is walked first); the engine-start cache keeps that order.
    let dir = attr_scratch("chain-call-precedence");
    std::fs::write(
        dir.join("inc.xsl"),
        sheet(r#"  <xsl:template name="t">FROM-IMPORT</xsl:template>"#),
    )
    .unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["inc.xsl"],
            r#"  <xsl:template match="/"><out><xsl:call-template name="t"/></out></xsl:template>
  <xsl:template name="t">FROM-PRINCIPAL</xsl:template>"#,
        ),
    )
    .unwrap();
    let out = run_attr_scratch(&dir, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out>FROM-PRINCIPAL</out>\n");
}

#[test]
fn collect_with_params_collects_in_reverse_and_skips_misplaced_elements() {
    // transform.c:4766-4799 — the call-template child walk: a misplaced
    // element is a WARNING that KEEPS GOING (unlike apply-templates, where a
    // non-xsl element ends the walk), and the with-params land in REVERSE
    // document order (libxslt prepends, :4786-4787 — the leading-param
    // substitution takes the first match, so the LAST source declaration
    // wins). The walk reads the arena's child slice in place — the C reads
    // `inst->children` directly and the stylesheet doc is read-only during
    // the transform.
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:call-template name="t"><xsl:with-param name="p" select="'1'"/><misplaced/><xsl:with-param name="q" select="'2'"/></xsl:call-template></xsl:template><xsl:template name="t"><o/></xsl:template>"#,
    );
    let style = compile(&xsl);
    let input = src("<doc/>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    let inst = first_call_node(&style.doc, style.doc.root()).unwrap();
    let params = ctx.collect_with_params(inst).unwrap();
    assert_eq!(params.len(), 2);
    // Reversed document order: the last declaration comes first.
    assert_eq!(&*params[0].name, "q");
    assert_eq!(&*params[1].name, "p");
}

#[test]
fn strip_space_from_an_import_strips() {
    // The gate AND the walk run over the import chain: a declaration in an
    // IMPORT alone opens xsltApplyStripSpaces (imports.c:328-333).
    let dir = attr_scratch("strip-import");
    write_import(&dir, "inc.xsl", "<xsl:strip-space elements=\"*\"/>");
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(&["inc.xsl"], IDENTITY_TPL),
    )
    .unwrap();
    let doc = run_attr_scratch(&dir, "<doc> <a>keep</a> </doc>").unwrap();
    assert_eq!(text_of(&doc), "keep");
}

#[test]
fn main_preserve_entry_beats_import_strip_all() {
    // Per style in precedence order an ENTRY match wins (imports.c:369-374):
    // main's preserve entry on `a` fires before the import's stripAll.
    let dir = attr_scratch("strip-precedence");
    write_import(&dir, "inc.xsl", "<xsl:strip-space elements=\"*\"/>");
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["inc.xsl"],
            &format!("<xsl:preserve-space elements=\"a\"/>{}", IDENTITY_TPL),
        ),
    )
    .unwrap();
    let doc = run_attr_scratch(&dir, "<doc> <a> </a> <b> </b> </doc>").unwrap();
    // doc/b text stripped by the import's stripAll; a's " " preserved.
    assert_eq!(text_of(&doc), " ");
}

#[test]
fn main_strip_all_beats_import_preserve_entry() {
    // imports.c:375-376 — stripAll == 1 RETURNS before the chain continues,
    // so the import's preserve entry on `a` never gets consulted.
    let dir = attr_scratch("strip-stripall-wins");
    write_import(&dir, "inc.xsl", "<xsl:preserve-space elements=\"a\"/>");
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["inc.xsl"],
            &format!("<xsl:strip-space elements=\"*\"/>{}", IDENTITY_TPL),
        ),
    )
    .unwrap();
    let doc = run_attr_scratch(&dir, "<doc><a> </a></doc>").unwrap();
    assert_eq!(text_of(&doc), "");
}

#[test]
fn strip_space_in_a_nested_import_strips() {
    // The chain is the whole precedence subtree (xsltNextImport walks
    // cur->next/parent): a declaration two levels down still applies.
    let dir = attr_scratch("strip-nested");
    write_import(&dir, "leaf.xsl", "<xsl:strip-space elements=\"*\"/>");
    std::fs::write(dir.join("mid.xsl"), import_sheet(&["leaf.xsl"], "")).unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(&["mid.xsl"], IDENTITY_TPL),
    )
    .unwrap();
    let doc = run_attr_scratch(&dir, "<doc> <a>keep</a> </doc>").unwrap();
    assert_eq!(text_of(&doc), "keep");
}

// ------------------------------------------------------------------
// Keyed template matching (xsltGetTemplate's keyed_match, pattern.c:2449-2480). Oracle probed
// P1-P8.
// ------------------------------------------------------------------

#[test]
fn a_key_template_matches_the_key_value_node() {
    // P1 / REC-test-12.2-2: no key() FUNCTION is called anywhere — the
    // lookup itself triggers the lazy computation (hasTemplKeyPatterns &&
    // pending → compute all), the flag lands on the matched node and the
    // key bucket is scanned for it.
    let xsl = sheet(
        r#"<xsl:key name="idkey" match="div" use="@id"/>
  <xsl:template match="/"><r><xsl:apply-templates select="doc/div"/></r></xsl:template>
  <xsl:template match="key('idkey','lookup')">Success</xsl:template>"#,
    );
    let out = run(&xsl, "<doc><div id='lookup'/><div id='unwanted'/></doc>").unwrap();
    assert_eq!(text_of(&out), "Success");
}

#[test]
fn a_high_priority_generic_template_beats_a_key_template() {
    // P8 — the conflict loop applies to the key bucket too: priority 2 >
    // the key template's 0.5, so the generic wins even when the key
    // template would match.
    let xsl = sheet(
        r#"<xsl:key name="k" match="div" use="@id"/>
  <xsl:template match="key('k','lookup')">KEYMATCH</xsl:template>
  <xsl:template match="*" priority="2">GENERIC</xsl:template>
  <xsl:template match="/"><r><xsl:apply-templates select="doc/div"/></r></xsl:template>"#,
    );
    let out = run(&xsl, "<doc><div id='lookup'/></doc>").unwrap();
    assert_eq!(text_of(&out), "GENERIC");
}

#[test]
fn format_number_named_formats_cross_the_import_chain() {
    // probes P14/P15 — `xsltDecimalFormatGetByQName` walks the chain
    // (xslt.c:397-406), so a NAMED format declared in an import is
    // reachable from the principal, while an import's UNNAMED declaration
    // edits the import's OWN default only and is
    // never reached by the 2-arg form.
    let dir = attr_scratch("format-number-chain");
    std::fs::write(
        dir.join("inc.xsl"),
        sheet(r#"<xsl:decimal-format name="ifmt" decimal-separator="@"/>"#),
    )
    .unwrap();
    std::fs::write(
            dir.join("style.xsl"),
            import_sheet(
                &["inc.xsl"],
                r#"  <xsl:template match="/"><r><xsl:value-of select="format-number(1.5,'0.0','ifmt')"/><xsl:text>|</xsl:text><xsl:value-of select="format-number(1.5,'0.0')"/></r></xsl:template>"#,
            ),
        )
        .unwrap();
    let out = run_attr_scratch(&dir, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "1@5|1.5");

    // the same shape with an UNNAMED import declaration
    let dir2 = attr_scratch("format-number-chain-unnamed");
    std::fs::write(
        dir2.join("inc.xsl"),
        sheet(r##"<xsl:decimal-format decimal-separator="#"/>"##),
    )
    .unwrap();
    std::fs::write(
            dir2.join("style.xsl"),
            import_sheet(
                &["inc.xsl"],
                r#"  <xsl:template match="/"><r><xsl:value-of select="format-number(1.5,'0.0')"/></r></xsl:template>"#,
            ),
        )
        .unwrap();
    let out = run_attr_scratch(&dir2, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "1.5");
}

// ------------------------------------------------------------------
// current() (xsltCurrentFunction, functions.c:1058-1075). The oracle probes live in our probes
// (probe6 K-*/M-* settle WHICH node current() is; probe2 P6/P7/P19/P26 cover the key, global and
// body sites). This code adds the predicate seam: current() reads tctxt->node, which a filter never
// moves, so it answers the XSLT node inside a predicate too.
// ------------------------------------------------------------------

#[test]
fn current_in_a_template_body_is_the_context_node() {
    // probe P26 — the body's context node is the matched node. The
    // string-length discriminator over <r><a>1</a><a>22</a></r> (a(1)="1",
    // a(2)="22", r="122") proves it is the MATCHED a, not the parent.
    let xsl = sheet_ns(
        r#"<xsl:template match="a"><v><xsl:value-of select="string-length(current())"/><xsl:value-of select="count(current())"/></v></xsl:template>
  <xsl:template match="/"><out><xsl:apply-templates select="r/a"/></out></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<r><a>1</a><a>22</a></r>").unwrap();
    assert_eq!(ser(&out), "<out><v>11</v><v>21</v></out>\n");
}

#[test]
fn direct_pattern_current_under_apply_templates_is_the_candidate() {
    // transform.c:5090 — apply-templates moves tctxt->node to the candidate
    // BEFORE the lookup, so here current() IS the candidate and the =1
    // pattern matches a(1) ("1"). The =3 pattern would NOT match here
    // (current() = a(1), not r) — the control that pins the seam.
    let xsl = sheet_ns(
        r#"<xsl:template match="/"><out><xsl:apply-templates select="r/a"/></out></xsl:template>
  <xsl:template match="a[1][string-length(current())=1]"><hit/></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<r><a>1</a><a>22</a></r>").unwrap();
    assert_eq!(ser(&out), "<out><hit/>22</out>\n");
}

#[test]
fn document_base_follows_an_xml_base_on_the_template() {
    // A3: a deeper ancestor — the walk starts at the INSTRUCTION, not at the
    // stylesheet root, so an `xml:base` below the root is seen too.
    let body = r#"<xsl:template match="/" xml:base="sub/"><xsl:copy-of select="document('data.xml')"/></xsl:template>"#;
    assert_eq!(doc_base_run("m214e-tpl", "", body), "<data>SUB</data>\n");
}

#[test]
fn document_base_of_an_imported_instruction_resolves_in_the_import_url() {
    // probe C2: the imported template's `document('data.xml')`
    // resolves against `tctxt->inst->doc` — the IMPORT's own document, whose
    // URL is `sub/import.xsl` — so it loads `sub/data.xml` (SUB), not the
    // principal's `data.xml` (TOP). Before the fix the base was the
    // principal's URL and we loaded TOP.
    assert_eq!(
        import_doc_base(
            "m214e2-import",
            &[("style.xsl", ""), ("sub/import.xsl", IMPORT_PAGE_R)]
        ),
        "<r><data>SUB</data></r>\n"
    );
}

#[test]
fn a_nested_import_resolves_against_its_own_url() {
    // refresh_docs recursion: principal → sub/import.xsl →
    // sub/deep/import2.xsl, and the document() lives in import2. Its base is
    // import2's url (`sub/deep/`), so it loads `sub/deep/data.xml` (DEEP).
    assert_eq!(
        import_doc_base(
            "m214e2-nested",
            &[
                ("style.xsl", ""),
                ("sub/import.xsl", ""),
                ("sub/deep/import2.xsl", IMPORT_PAGE_R),
            ]
        ),
        "<r><data>DEEP</data></r>\n"
    );
}

#[test]
fn a_key_in_an_import_resolves_against_the_import_url() {
    // probe K1: keys.c:687 pins `ctxt->inst = keyDef->inst`
    // around BOTH the match and the use evaluation. The key is DECLARED in
    // the import but INITIATED under the calling (principal) template, so
    // without the declaring style's position the key value came out TOP and
    // `key('k','SUB')` missed.
    assert_eq!(
        import_doc_base(
            "m214e3-k",
            &[("style.xsl", PRINC_KEY_R), ("sub/import.xsl", IMP_KEY)]
        ),
        "<r>KEY-SUB</r>\n"
    );
}

#[test]
fn the_parse_order_walks_the_imports_before_the_principal() {
    // xslt.c:6156-6170's FIRST top-level loop parses every
    // `xsl:import` COMPLETELY (imports.c:171 → xslt.c:6565-6580 → the
    // imported style's OWN `xsltParseStylesheetTop`, which runs ITS import
    // loop first) before the second loop (xslt.c:6172) touches anything else,
    // so the walk is the imports' subtrees in DOCUMENT order and the
    // principal LAST. The INDEX stays the CHAIN
    // (precedence) position: `import_chain` reverses the imports
    // (imports.c:173-174 PREPENDS), so `a` and `b` carry 2 and 1 — the walk
    // position and the index are DIFFERENT things.
    let dir = sibling_import_dir("m216cz3bf26-order", "", "", "");
    let style = compile_chain_dir(&dir);
    let chain = style.import_chain();
    let order = parse_order(&chain);
    assert_eq!(order.len(), 3);
    assert!(std::ptr::eq(order[0].1, &style.imports[0]), "a.xsl first");
    assert!(std::ptr::eq(order[1].1, &style.imports[1]), "b.xsl second");
    assert!(std::ptr::eq(order[2].1, &style), "the principal last");
    assert_eq!(
        order.iter().map(|&(i, _)| i).collect::<Vec<_>>(),
        vec![2, 1, 0]
    );
    // The CHAIN (precedence) order is unchanged: principal, then the imports
    // in REVERSE document order.
    assert!(std::ptr::eq(chain[0], &style));
    assert!(std::ptr::eq(chain[1], &style.imports[1]));
    assert!(std::ptr::eq(chain[2], &style.imports[0]));
}

#[test]
fn an_imports_bad_select_prints_before_the_principals_own() {
    // probe p01: the judge answers the IMPORT's payload
    // FIRST, then the principal's. Both sides fail (rc 5, empty stdout), so
    // this is a stderr witness: the payload ORDER inside the load error is
    // what changed. `a b`/`c d`/`e f` are "trailing tokens" errors.
    let dir = sibling_import_dir(
        "m216cz3bf26-payload",
        r#"  <xsl:template match="r"><xsl:value-of select="e f"/></xsl:template>"#,
        r#"  <xsl:template match="a"><xsl:value-of select="a b"/></xsl:template>"#,
        r#"  <xsl:template match="b"><xsl:value-of select="c d"/></xsl:template>"#,
    );
    let style = compile_chain_dir(&dir);
    let err = match compile_instructions(&style) {
        Ok(_) => panic!("the load must fail"),
        Err(e) => e,
    };
    let text = err.verbatim().to_string();
    let at = |needle: &str| {
        text.find(needle)
            .unwrap_or_else(|| panic!("{needle} missing:\n{text}"))
    };
    assert!(at("'a b'") < at("'c d'"), "{text}");
    assert!(at("'c d'") < at("'e f'"), "{text}");
}

#[test]
fn the_key_list_stays_in_chain_order_when_the_walk_is_imports_first() {
    // The payload walk is imports-first, but `sets.keys`
    // keeps CHAIN order — keys.c:554-604 `xsltInitAllDocKeys` walks
    // `style = ctxt->style` then `xsltNextImport` (the PRECEDENCE chain), so
    // a duplicate-named key's shared table is filled principal-first no
    // matter where the walk met it. Here: [principal, b, a] = Chain(0..2).
    let dir = sibling_import_dir(
        "m216cz3bf26-keys",
        r#"  <xsl:key name="pk" match="r" use="@n"/>"#,
        r#"  <xsl:key name="ak" match="a" use="@n"/>"#,
        r#"  <xsl:key name="bk" match="b" use="@n"/>"#,
    );
    let style = compile_chain_dir(&dir);
    let sets = compile_instructions(&style).unwrap();
    let names: Vec<&str> = sets.keys.iter().map(|k| k.name.as_str()).collect();
    assert_eq!(names, vec!["pk", "bk", "ak"]);
    let owners: Vec<DeclOwner> = sets.keys.iter().map(|k| k.owner.clone()).collect();
    assert_eq!(
        owners,
        vec![
            DeclOwner::Chain(0),
            DeclOwner::Chain(1),
            DeclOwner::Chain(2)
        ]
    );
}

#[test]
fn an_included_template_body_resolves_against_the_include_url() {
    // probe T1: the same mechanism covers a template BODY — transform.c:2399
    // sets `ctxt->inst` to a node of the INCLUDED document.
    assert_eq!(
        include_case(
            "m214e4-t",
            "  <xsl:include href=\"sub/inc.xsl\"/>",
            "sub/inc.xsl",
            r#"<xsl:template match="page"><r><xsl:value-of select="string(document('data.xml'))"/></r></xsl:template>"#
        ),
        "<r>SUB</r>\n"
    );
}

#[test]
fn an_include_of_an_import_resolves_against_the_included_file_url() {
    // probe K1: the include folds into the IMPORTED style
    // (`fold_chain_includes`), so its global's chain position is the import's
    // — but its declaring FILE is `sub/deep/inc.xsl`, whose directory holds
    // DEEP. The chain position alone would have given SUB.
    let dir = attr_scratch("m214e4-k1");
    std::fs::write(dir.join("data.xml"), TOP_DOC).unwrap();
    std::fs::create_dir_all(dir.join("sub").join("deep")).unwrap();
    std::fs::write(dir.join("sub").join("data.xml"), SUB_DOC).unwrap();
    std::fs::write(dir.join("sub").join("deep").join("data.xml"), DEEP_DOC).unwrap();
    let sheet = |body: &str| {
        format!(
            "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" \
                 xmlns:xsl=\"{XSLT}\">\n{body}\n</xsl:stylesheet>\n"
        )
    };
    std::fs::write(
        dir.join("style.xsl"),
        sheet(&format!(
            "  <xsl:import href=\"sub/imp.xsl\"/>\n  {PRINC_GLOBAL_R}"
        )),
    )
    .unwrap();
    std::fs::write(
        dir.join("sub").join("imp.xsl"),
        sheet("  <xsl:include href=\"deep/inc.xsl\"/>"),
    )
    .unwrap();
    std::fs::write(
        dir.join("sub").join("deep").join("inc.xsl"),
        sheet(INC_GLOBAL),
    )
    .unwrap();
    assert_eq!(
        ser(&run_attr_scratch(&dir, "<page/>").unwrap()),
        "<r>DEEP</r>\n"
    );
}

#[test]
fn an_imported_styles_prefix_resolves_at_its_own_instruction() {
    // bug-8-'s shape: `my` is declared on the IMPORT's root, so it is in scope at the imported
    // instruction and NOWHERE in the principal's gathered table — the select resolves only through
    // [`TransformContext::site_ns`]. Probed p1; the difftest lock is
    // `tests/cases/imported-prefix-resolve/`.
    let dir = attr_scratch("m217c-imported-prefix");
    std::fs::write(
            dir.join("inner.xsl"),
            format!(
                "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"{XSLT}\" xmlns:my=\"urn:my\">\n  <xsl:template match=\"my:document\">Big <xsl:apply-templates select=\"my:item\"/></xsl:template>\n</xsl:stylesheet>\n"
            ),
        )
        .unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["inner.xsl"],
            r#"  <xsl:template match="/"><xsl:apply-templates/></xsl:template>"#,
        ),
    )
    .unwrap();
    let out = run_attr_scratch(
        &dir,
        "<document xmlns=\"urn:my\"><item>Success</item></document>",
    )
    .unwrap();
    assert_eq!(text_of(&out), "Big Success");
}

/// preproc.c:1618-1621 — `xsl:apply-templates`.
#[test]
fn engine_start_apply_templates_prints_the_block_then_the_pair() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><out><xsl:apply-templates select="a b"/></out></xsl:template>"#,
    );
    assert_eq!(
        engine_error_text(&xsl),
        "XPath error : Invalid expression\na b\n  ^\n\
             compilation error: element apply-templates\n\
             XSLT-apply-templates: could not compile select expression 'a b'"
    );
}

// ------------------------------------------------------------------
// The ENGINE-START `xsltGetQNameURI2` sites
// (`xsl:call-template @name`, `xsl:apply-templates @mode`) record the
// `xsltTransformError` PAIR — the context line AND the message. Every row
// was probed against the REAL xsltproc (`own/call`,
// `-call-missing`, `-call-badqname`, `-applyonly`, `-apply-badqname`,
// `-apply-order`, `-order`, `-inc`).
// ------------------------------------------------------------------

/// preproc.c:1571 → `xsltGetQNameURI2` with the style: the unbound prefix is
/// the DICTIONARY pair (xsltutils.c:953-958), not the bare
/// `xsltGenericError` line — probe `own/call`.
#[test]
fn engine_start_call_template_records_the_unbound_prefix_pair() {
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:call-template name="zz:k"/></xsl:template>"#);
    assert_eq!(
        engine_error_text(&xsl),
        "compilation error: element call-template\n\
             No namespace bound to prefix 'zz'."
    );
}

/// preproc.c:1275-1279 — the missing-`@name` arm is a pair too (probe
/// `own/call-missing-2`), so the context line names the element.
#[test]
fn engine_start_call_template_missing_name_records_the_pair() {
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:call-template/></xsl:template>"#);
    assert_eq!(
        engine_error_text(&xsl),
        "compilation error: element call-template\n\
             The attribute 'name' is missing."
    );
}

/// preproc.c:1284-1289 — the invalid-QName arm carries the C's trailing
/// period (probe `own/call-badqname`).
#[test]
fn engine_start_call_template_invalid_qname_records_the_period() {
    let xsl = sheet(r#"  <xsl:template match="/"><xsl:call-template name="a b"/></xsl:template>"#);
    assert_eq!(
        engine_error_text(&xsl),
        "compilation error: element call-template\n\
             The value 'a b' of the attribute 'name' is not a valid QName."
    );
}

/// preproc.c:1610 → `xsltGetQNameProperty` for `@mode` (NOT mandatory), so an
/// unbound prefix is the same DICTIONARY pair (probe `own/applyonly`).
#[test]
fn engine_start_apply_templates_records_the_unbound_mode_pair() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><out><xsl:apply-templates mode="zz:m"/></out></xsl:template>"#,
    );
    assert_eq!(
        engine_error_text(&xsl),
        "compilation error: element apply-templates\n\
             No namespace bound to prefix 'zz'."
    );
}

/// An absent `@mode` records NOTHING — `mandatory=0` (preproc.c:1610), so a
/// clean sheet stays silent (the sibling rows above are the failures).
#[test]
fn engine_start_apply_templates_without_a_mode_records_nothing() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><out><xsl:apply-templates select="a"/></out></xsl:template>"#,
    );
    assert!(run(&xsl, "<doc/>").is_ok());
}

/// An IMPORTED style's own body arms are NOT counted for the
/// principal (imports.c:171 parses each import as a fresh style, so its
/// `warnings++` arms land on ITS counter — the same scoping an earlier change gave
/// the parse-phase road).
#[test]
fn count_engine_warnings_skips_an_imported_styles_arms() {
    let dir = import_chain_dir(
        "m43c2e-warn-scope",
        &[
            (
                "style.xsl",
                r#"<xsl:template match="/"><out/></xsl:template>"#,
            ),
            (
                "imp.xsl",
                r#"<xsl:template match="i"><xsl:apply-templates><xsl:sort select="v" data-type="bogus"/></xsl:apply-templates></xsl:template>"#,
            ),
        ],
    );
    let style = compile_chain_dir(&dir);
    // The import's bogus sort is recorded but NOT counted; the principal's
    // clean template adds nothing.
    assert_eq!(check_bodies(&style).warnings, 0);

    // With a warning arm in the PRINCIPAL too, only ITS count lands.
    let dir2 = import_chain_dir(
        "m43c2e-warn-scope-both",
        &[
            (
                "style.xsl",
                r#"<xsl:template match="/"><xsl:apply-templates><xsl:sort select="v" data-type="bogus"/></xsl:apply-templates></xsl:template>"#,
            ),
            (
                "imp.xsl",
                r#"<xsl:template match="i"><xsl:apply-templates><xsl:sort select="v" data-type="bogus"/></xsl:apply-templates></xsl:template>"#,
            ),
        ],
    );
    let style2 = compile_chain_dir(&dir2);
    assert_eq!(check_bodies(&style2).warnings, 1);
}

/// The reverse of r22: a bad select in an EARLIER
/// template stays first, so the walk is document order in both directions.
#[test]
fn engine_start_prints_an_earlier_templates_block_before_a_later_key() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><out><xsl:value-of select="1+"/></out></xsl:template>
<xsl:key name="k" match="i a" use="@@"/>"#,
    );
    let text = engine_error_text(&xsl);
    assert!(text.find("'1+'") < text.find("'match' pattern"), "{text}");
    assert!(
        text.contains("'use' expression compilation failed"),
        "{text}"
    );
}

/// The same include seen from the OTHER side: the
/// principal's template is written first, so it stays first.
#[test]
fn engine_start_prints_a_principals_template_before_an_included_root() {
    let dir = doc_scratch(
        "m216cz3bf24-inc2",
        &[
            (
                "inc.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="i"><o><xsl:value-of select="a b"/></o></xsl:template>
</xsl:stylesheet>
"#,
            ),
            (
                "style.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><out><xsl:value-of select="1+"/></out></xsl:template>
  <xsl:include href="inc.xsl"/>
</xsl:stylesheet>
"#,
            ),
        ],
    );
    let text = engine_error_in(&dir);
    assert!(text.contains("'1+'"), "{text}");
    assert!(text.contains("'a b'"), "{text}");
    assert!(text.find("'1+'") < text.find("'a b'"), "{text}");
}

#[test]
fn collect_apply_children_collects_params_in_reverse_and_the_sort_group() {
    // transform.c:4996-5080 — the child walk: text is skipped, a non-xsl
    // element ENDS the walk, with-params are collected in REVERSE document
    // order (libxslt prepends, :5017-5018 — the leading-param substitution
    // takes the first match, so the LAST source declaration wins), and the
    // first xsl:sort opens the inner walk over ALL remaining children (probe
    // 31: a with-param after the sort IS passed). The walk reads the arena's
    // child slice in place — the C reads `inst->children` directly and the
    // stylesheet doc is read-only during the transform.
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:apply-templates select="doc/a"><xsl:sort select="doc/b"/><xsl:with-param name="p" select="'1'"/><xsl:with-param name="q" select="'2'"/></xsl:apply-templates></xsl:template>"#,
    );
    let style = compile(&xsl);
    let input = src("<doc><a>x</a><b>y</b></doc>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    let templ = style.registry.templates[0].elem;
    let inst = style
        .doc
        .children(templ)
        .iter()
        .copied()
        .find(|&c| style.doc.get(c).name == "apply-templates")
        .unwrap();
    let (params, sort_group) = ctx.collect_apply_children(inst).unwrap();
    let group = sort_group.expect("the sort opens a group");
    assert_eq!(group.len(), 1);
    assert_eq!(style.doc.get(group[0]).name, "sort");
    assert_eq!(params.len(), 2);
    // Reversed document order: the last declaration comes first.
    assert_eq!(&*params[0].name, "q");
    assert_eq!(&*params[1].name, "p");
}
