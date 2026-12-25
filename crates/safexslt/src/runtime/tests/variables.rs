//! Tests: variables.

use super::*;

#[test]
fn eval_host_xpath_resolves_prefixes_only_through_the_caller_list() {
    let style = compile(&sheet(
        r#"<xsl:variable name="g" select="5"/><xsl:template match="/"/>"#,
    ));
    let input = src("<r xmlns:p='urn:p'><p:a/></r>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    let r = input.children(input.root())[0];
    // The nsHash is ALWAYS NULL in libxslt 1.1.45, so the
    // caller's list is the ONLY prefix source — the plain road (None) fails
    // a prefixed step even though the stylesheet declares `p`.
    assert!(ctx.eval_host_xpath(r, "count(//p:a)", None).is_err());
    // The Ns road's list answers it (the capi maps the host xmlNsPtr through
    // the copy-IN side table and hands the (prefix, href) pairs here).
    let mut list = BTreeMap::new();
    list.insert("p".to_string(), "urn:p".to_string());
    let v = ctx.eval_host_xpath(r, "count(//p:a)", Some(&list)).unwrap();
    assert!(matches!(v, Value::Number(n) if n == 1.0));
}

#[test]
fn the_dump_walks_both_stacks_top_down() {
    // extra.c:60/:74 — `j = templNr - 1` / `varsNr - 1` DESCEND while `i` ascends, so the INNERMOST
    // template and the TOP variable print FIRST (`#0 name t`, `#1 name t`, `#2 name /`).
    with_dump_ctx(
        r#"<xsl:template match="/"><xsl:call-template name="t"/></xsl:template>
<xsl:template name="t"><xsl:variable name="v" select="1"/></xsl:template>"#,
        |ctx| {
            ctx.templ_stack.borrow_mut().push((0, 0));
            ctx.templ_stack.borrow_mut().push((0, 1));
            ctx.local_stack
                .borrow_mut()
                .push(dump_elem("v", VarKind::Variable));
            assert_eq!(
                ctx.xslt_debug_dump(),
                "Templates:\n#0 name t \n#1 name / \nVariables:\n#0\nvar v \n"
            );
        },
    );
}

#[test]
fn a_caller_with_param_prints_no_kind_prefix() {
    // extra.c:82-88 has only two arms — XSLT_FUNC_PARAM and
    // XSLT_FUNC_VARIABLE — and a caller with-param's comp is NEITHER, so its
    // LOCAL name prints bare (probe2 W1: slot `#3` answers `p1 `).
    with_dump_ctx(
        r#"<xsl:template match="/"><xsl:call-template name="t"/></xsl:template>"#,
        |ctx| {
            ctx.templ_stack.borrow_mut().push((0, 0));
            let mut stack = ctx.local_stack.borrow_mut();
            stack.push(dump_elem("p1", VarKind::WithParam));
            stack.push(dump_elem("v", VarKind::Variable));
            stack.push(dump_elem("p", VarKind::Param));
            drop(stack);
            // Top-down: the LAST push (`p`, a param) answers `#0`.
            assert_eq!(
                ctx.xslt_debug_dump(),
                "Templates:\n#0 name / \nVariables:\n\
                     #0\nparam p \n#1\nvar v \n#2\np1 \n"
            );
        },
    );
}

#[test]
fn the_dump_prints_the_with_param_chain_under_its_slot() {
    // extra.c:81-106: the inner `while (cur != NULL)` walks the element's `next` CHAIN, so a pushed
    // with-param prints the caller's list tail BARE under the SAME slot (`#4` answers `p2 ` then
    // `p1 `). The tail entry is NOT a slot of its own in the C — but our flat model gives it one
    // (the leading loop pushed it for the earlier param), so it prints again under its own `#1`,
    // exactly as W2's `#5` answers `p1 `.
    with_dump_ctx(
        r#"<xsl:template match="/"><xsl:call-template name="t"/></xsl:template>"#,
        |ctx| {
            ctx.templ_stack.borrow_mut().push((0, 0));
            let mut stack = ctx.local_stack.borrow_mut();
            stack.push(dump_elem("p1", VarKind::WithParam));
            let mut head = dump_elem("p2", VarKind::WithParam);
            head.chain = (vec![dump_elem("p1", VarKind::WithParam)].into(), 0);
            stack.push(head);
            drop(stack);
            // Top-down: `head` (p2, chain [p1]) answers #0 and prints BOTH;
            // the tail's own slot answers #1.
            assert_eq!(
                ctx.xslt_debug_dump(),
                "Templates:\n#0 name / \nVariables:\n#0\np2 \np1 \n#1\np1 \n"
            );
        },
    );
}

#[test]
fn a_matched_with_param_carries_the_caller_chain() {
    // W2 (probe1): two with-params, the template declares
    // both. The Vec IS the chain in reverse document order ([p2, p1]);
    // param p1 matches the TAIL (index 1) → empty chain, param p2 matches
    // the HEAD (index 0) → chain [p1]. The C pushes the matched element
    // with `next` INTACT (transform.c:3201), so its slot prints `p2 ` then
    // `p1 ` under one slot (w2-vars `#4`). [`Self::leading_params`] is
    // called DIRECTLY because a guarded RUN unwinds the stack on the way
    // out — the C's xsltTemplateParamsCleanup runs regardless of the state
    // (transform.c:3228) — so the stack is empty once run() returns (the
    // dump itself is pinned at guard time by the builder test and probe1).
    let xsl = sheet(
        r#"<xsl:template name="t"><xsl:param name="p1"/><xsl:param name="p2"/><xsl:call-template name="t"/></xsl:template>"#,
    );
    let style = compile(&xsl);
    let doc = src("<doc/>");
    let ctx = TransformContext::new(&style, &doc).unwrap();
    let tmpl = ctx.chain[0]
        .registry
        .templates
        .iter()
        .find(|t| t.name.as_deref() == Some("t"))
        .unwrap();
    let body = style.doc.children(tmpl.elem);
    let with_params: WithParams = vec![
        dump_elem("p2", VarKind::WithParam),
        dump_elem("p1", VarKind::WithParam),
    ]
    .into();
    let seq_start = ctx.leading_params(body, &with_params).unwrap();
    assert_eq!(seq_start, 2, "both params consumed");
    let stack = ctx.local_stack.borrow();
    assert_eq!(stack.len(), 2, "{stack:?}");
    // Param p1 matched the TAIL (index 1) → empty chain.
    assert_eq!(&*stack[0].name, "p1");
    assert_eq!(stack[0].kind, VarKind::WithParam);
    assert_eq!(stack[0].caller_tail().len(), 0, "{:?}", stack[0]);
    // Param p2 matched the HEAD (index 0) → chain [p1].
    assert_eq!(&*stack[1].name, "p2");
    assert_eq!(stack[1].caller_tail().len(), 1, "{:?}", stack[1]);
    assert_eq!(&*stack[1].caller_tail()[0].name, "p1");
    // The element itself owns nothing: the caller's entry keeps the fragment.
    assert!(stack[1].fragments.is_empty(), "{:?}", stack[1]);
}

#[test]
fn apply_imports_inside_a_local_variable_body_uses_the_enclosing_rule() {
    // A local variable's sequence constructor runs with the ENCLOSING template's current rule, so
    // apply-imports works. (oracle probed)
    let dir = attr_scratch("apply-imports-localvar");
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
    <out><xsl:apply-templates select="//a"/></out>
  </xsl:template>
  <xsl:template match="a"><xsl:variable name="v"><xsl:apply-imports/></xsl:variable><r><xsl:value-of select="$v"/></r></xsl:template>"#,
            ),
        )
        .unwrap();
    let out = run_attr_scratch(&dir, "<doc><a>b</a></doc>").unwrap();
    assert_eq!(ser(&out), "<out><r>IMPORTED</r></out>\n");
}

#[test]
fn func_body_text_after_a_param_keeps_the_param_chain() {
    // :539-543 — the leading-param walk runs on the MOVED tree, so a
    // param followed by an (empty) `xsl:text` still counts as THE param
    // and `content` is the moved text node.
    let xsl = sheet_ns(
        r#"  <func:function name="f:p">
    <xsl:param name="p" select="'P'"/>
    <xsl:text/>
    <func:result select="concat($p, '!')"/>
</func:function>
  <xsl:template match="/"><o><xsl:value-of select="f:p()"/></o></xsl:template>"#,
        FUNC_F_NS,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "P!");
}

#[test]
fn node_set_function_over_an_rtf_variable() {
    // probe 4: count(node-set($rtf)) = 1 (the fragment ROOT is one node) and string() concatenates
    // the fragment's text → "112".
    let xsl = sheet_ns(
        r#"  <xsl:variable name="v"><a>1</a><b>2</b></xsl:variable>
  <xsl:template match="/"><out><xsl:value-of select="count(saxon:node-set($v))"/><xsl:value-of select="string(saxon:node-set($v))"/></out></xsl:template>"#,
        " xmlns:saxon=\"http://icl.com/saxon\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(
        ser(&out),
        "<out xmlns:saxon=\"http://icl.com/saxon\">112</out>\n"
    );
}

#[test]
fn replace_takes_an_rtf_argument_as_a_one_node_node_set() {
    // xpathInternals.h:202-205 — `xmlXPathStackIsNodeSet` accepts
    // XPATH_XSLT_TREE, so a fragment variable is a node-set of the
    // container root (our Value::Rtf). Oracle: all three shapes answer
    // "aXc" — as the SEARCH (its string-value is the pattern), as the
    // REPLACE (the first slot) and as the STRING (xmlXPathPopString, :637).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><xsl:variable name="t1">b</xsl:variable><xsl:variable name="t2">X</xsl:variable><xsl:variable name="t3">abc</xsl:variable><out><xsl:copy-of select="str:replace('abc', $t1, 'X')"/><xsl:copy-of select="str:replace('abc','b',$t2)"/><xsl:copy-of select="str:replace($t3,'b','X')"/></out></xsl:template>"#,
        STR,
    );
    assert_eq!(ser(&run(&xsl, "<doc/>").unwrap()), "<out>aXcaXcaXc</out>\n");
}

#[test]
fn write_select_variable_works() {
    // probe E round 4: variables resolve even with the empty resolver.
    let path = tmp_path("wvar");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:template match="/"><xsl:variable name="v" select="'{path}'"/><r><redirect:write select="$v">w</redirect:write></r></xsl:template>"#
        ),
        REDIRECT,
    );
    run(&xsl, "<doc/>").unwrap();
    assert!(read_path(&path).starts_with("<?xml"));
}

#[test]
fn avt_href_variable_is_resolved() {
    // probe c5 — a top-level variable is in scope.
    let path = tmp_path("xz");
    let _guard = FileGuard(path.clone());
    let xsl = sheet_ns(
        r#"<xsl:variable name="v" select="'x'"/><xsl:template match="/"><r><xt:document href="../../target/extdoc-ut-{$v}z.xml">d</xt:document></r></xsl:template>"#,
        XT,
    );
    run(&xsl, "<doc/>").unwrap();
    assert!(read_path(&path).starts_with("<?xml"));
}

#[test]
fn local_variable_resolves_in_select() {
    let xsl = sheet(
        r#"  <xsl:template match="/">
    <xsl:variable name="v" select="doc/a"/>
    <xsl:apply-templates select="$v"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc><a>x</a><b>y</b></doc>").unwrap();
    assert_eq!(text_of(&out), "x");
}

#[test]
fn local_variable_references_earlier_local() {
    // A variable's select sees the locals already pushed (its own name is
    // not yet on the stack — xsltBuildVariable evaluates before pushing).
    let xsl = sheet(
        r#"  <xsl:template match="/">
    <xsl:variable name="v1" select="doc/a"/>
    <xsl:variable name="v2" select="$v1"/>
    <xsl:apply-templates select="$v2"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc><a>x</a></doc>").unwrap();
    assert_eq!(text_of(&out), "x");
}

#[test]
fn an_unbound_param_prefix_keeps_the_local_name_and_lets_the_walk_continue() {
    // variables.c:1510-1517, the SAME class: an unbound prefix
    // logs and CARRIES ON with `href` left NULL, so the entry lands in
    // `globalVars` under the LOCAL name. probe19 X13 pins that: with
    // `<xsl:param name="foo">` declared, `--param zz:foo 'cli'` writes
    // `<v>cli</v>` — the PARAM wins, because variables.c:1305-1319 skips a
    // declaration whose key is already in the hash. A sheet that kept the raw
    // `zz:foo` would answer `<v>decl</v>` instead.
    let child = tmp_path("m215db5b-unbound");
    let _guard = FileGuard(child.clone());
    let xsl = sheet_ns(
        &format!(
            r#"<xsl:param name="foo" select="'decl'"/>
<xsl:template match="/"><xt:document href="{child}"><v><xsl:value-of select="$foo"/></v></xt:document></xsl:template>"#
        ),
        XT,
    );
    let params = [Param::xpath("zz:foo", "'cli'")];
    let err = run_params(&xsl, "<doc/>", &params).unwrap_err();
    let text = err.verbatim();
    assert!(
        text.contains("runtime error\nuser param : no namespace bound to prefix zz"),
        "expected the pair under its BARE context line, got {text:?}"
    );
    let written = read_path(&child);
    assert!(
        written.contains("<v>cli</v>"),
        "the param must land under the LOCAL name and shadow the declaration, \
             got {written:?}"
    );
}

#[test]
fn a_literal_param_is_stored_unevaluated() {
    // variables.c:1648-1650: the `eval == 0` arm (the C API's
    // `xsltQuoteOneUserParam`) SKIPS the compile/evaluate block and stores
    // the value UNCHANGED as a string. The value below holds BOTH quote
    // characters, which the XPath road cannot express
    // (`quote_stringparam` answers `None` for it), so it is the one shape
    // only the literal road carries — the XPath road would log
    // "Evaluating user parameter p failed" and STOP the run instead.
    let xsl = sheet(
        r#"<xsl:param name="p" select="'decl'"/>
<xsl:template match="/"><v><xsl:value-of select="$p"/></v></xsl:template>"#,
    );
    let out = run_params(&xsl, "<doc/>", &[Param::literal("p", "it's \"both\"")]).unwrap();
    assert_eq!(text_of(&out), "it's \"both\"");
}

#[test]
fn leading_param_is_evaluated_and_visible() {
    let xsl = sheet(
        r#"  <xsl:template match="/">
    <xsl:param name="p" select="doc/a"/>
    <xsl:apply-templates select="$p"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc><a>x</a><b>y</b></doc>").unwrap();
    assert_eq!(text_of(&out), "x");
}

#[test]
fn text_before_leading_param_is_dropped() {
    // The libxslt quirk (transform.c:3160): `list` only advances on params,
    // so text before/among the leading params is skipped from the sequence
    // constructor. Here "TEXT" is dropped and "MORE" is copied.
    let xsl = sheet(
        r#"  <xsl:template match="/">TEXT<xsl:param name="p" select="1"/>MORE</xsl:template>"#,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "MORE");
}

#[test]
fn local_variable_scope_is_popped_on_exit() {
    // A variable is visible only within its template scope; after the
    // template returns the stack is restored (no leakage between siblings).
    let xsl = sheet(
        r#"  <xsl:template match="/">
    <xsl:variable name="v" select="doc/a"/>
    <xsl:apply-templates select="$v"/>
    <xsl:apply-templates select="doc/b"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc><a>x</a><b>y</b></doc>").unwrap();
    // $v is in scope for both applies; the second select is positional.
    assert_eq!(text_of(&out), "xy");
}

#[test]
fn call_template_with_param_satisfies_template_param() {
    // transform.c:3192-3206 — a caller with-param of the same (name,
    // ns_uri) satisfies the template param; the template's own select is
    // not evaluated (there is none here).
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:call-template name="foo"><xsl:with-param name="p" select="doc/a"/></xsl:call-template></xsl:template><xsl:template name="foo"><xsl:param name="p"/><xsl:apply-templates select="$p"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc><a>x</a><b>y</b></doc>").unwrap();
    assert_eq!(text_of(&out), "x");
}

#[test]
fn call_template_param_without_match_uses_own_select() {
    // No with-param → the template's own @select is evaluated (push_local).
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:call-template name="foo"/></xsl:template><xsl:template name="foo"><xsl:param name="p" select="doc/a"/><xsl:apply-templates select="$p"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc><a>x</a></doc>").unwrap();
    assert_eq!(text_of(&out), "x");
}

#[test]
fn duplicate_with_param_last_declaration_wins() {
    // libxslt prepends the with-params (reverse doc order, transform.c:
    // 4786) and the substitution scan takes the first list match → the
    // LAST source declaration wins.
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:call-template name="foo"><xsl:with-param name="p" select="doc/a"/><xsl:with-param name="p" select="doc/b"/></xsl:call-template></xsl:template><xsl:template name="foo"><xsl:param name="p"/><xsl:apply-templates select="$p"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc><a>x</a><b>y</b></doc>").unwrap();
    assert_eq!(text_of(&out), "y");
}

#[test]
fn with_param_content_select_is_rejected_like_the_oracle() {
    // (transform.c:4899, oracle probed): the with-param CONTENT builds a fragment (the same
    // xsltEvalVariable path), but `select="$p"` requires a plain XPATH_NODESET — the RTF value is
    // rejected with the oracle's message, NOT processed as fragment nodes. Note the template needs
    // its own `<xsl:param name="p"/>`: C only substitutes a caller with-param for a LEADING param
    // of the same name (transform.c:3192), an unmatched one is dropped ($p undefined → the run
    // fails).
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:call-template name="foo"><xsl:with-param name="p"><x/></xsl:with-param></xsl:call-template></xsl:template><xsl:template name="foo"><xsl:param name="p"/><xsl:apply-templates select="$p"/></xsl:template>"#,
    );
    // The site also raises the state (transform.c:4906), so
    // the rejection is now reported as `Error::Stopped` with libxslt's text.
    match run(&xsl, "<doc/>") {
        Err(Error::Stopped(text)) => assert!(
            text.contains("did not evaluate to a node set"),
            "unexpected message: {text:?}"
        ),
        other => panic!("expected the select rejection, got {other:?}"),
    }
}

#[test]
fn apply_templates_with_param_reaches_selected_template() {
    // transform.c:4996-5080 — apply-templates with-params are passed to
    // process_one_node for each selected node; the match="b" template's
    // leading param is satisfied by the caller's with-param.
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:apply-templates select="doc/b"><xsl:with-param name="p" select="doc/a"/></xsl:apply-templates></xsl:template><xsl:template match="b"><xsl:param name="p"/><xsl:apply-templates select="$p"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc><a>x</a><b>y</b></doc>").unwrap();
    assert_eq!(text_of(&out), "x");
}

#[test]
fn with_param_for_undeclared_template_param_is_ignored() {
    // A with-param whose name the template never declares is simply never
    // substituted — no redefinition, no error.
    let xsl = sheet(
        r#"<xsl:template match="/"><xsl:call-template name="foo"><xsl:with-param name="q" select="doc/a"/></xsl:call-template></xsl:template><xsl:template name="foo">OK</xsl:template>"#,
    );
    let out = run(&xsl, "<doc><a>x</a></doc>").unwrap();
    assert_eq!(text_of(&out), "OK");
}

#[test]
fn value_of_references_a_variable() {
    let xsl = sheet(
        r#"  <xsl:template match="/">
    <xsl:variable name="v" select="doc/foo"/>
    <xsl:value-of select="$v"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc><foo>val</foo></doc>").unwrap();
    assert_eq!(text_of(&out), "val");
}

#[test]
fn xsl_text_before_a_leading_param_is_dropped() {
    // Probed quirk: the moved text node sits BEFORE the xsl:param, and
    // leading_params skips text without advancing the sequence start
    // (transform.c:3160-3218) → "hi" is dropped, "MORE" survives.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:text>hi</xsl:text><xsl:param name="p" select="1"/>MORE</xsl:template>"#,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "MORE");
}

#[test]
fn local_variable_with_empty_xsl_text_is_an_empty_string() {
    // Same move inside a template body: the local variable's body is
    // emptied → "" instead of NotImplemented.
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:variable name="v"><xsl:text/></xsl:variable><xsl:value-of select="$v"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "");
}

#[test]
fn doe_end_to_end_call_template_rtf() {
    // Probe P13 (the bug-90 shape): a with-param RTF feeds a value-of with
    // DOE="yes" between two marked xsl:text wrappers — the whole chain
    // (RTF string-value → marked output text → raw serializer) end to end.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><out><xsl:call-template name="wrap">
    <xsl:with-param name="c"><xsl:value-of select="//site"/></xsl:with-param>
    </xsl:call-template></out></xsl:template>
  <xsl:template name="wrap"><xsl:param name="c"/><xsl:text disable-output-escaping="yes">&lt;![CDATA[</xsl:text><xsl:value-of select="$c" disable-output-escaping="yes"/><xsl:text disable-output-escaping="yes">]]&gt;</xsl:text></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<r><site>a&amp;b&lt;c</site></r>").unwrap();
    assert_eq!(ser(&out), "<out><![CDATA[a&b<c]]></out>\n");
}

#[test]
fn the_rvt_cache_caps_at_40_and_the_other_slots_are_used_again() {
    // variables.c:356 — nbRVT < 40: at most 40 cleared slots are cached. The other five of a body with 45
    // variables wait apart, so that a second run of the body needs no new ones.
    let mut body = String::new();
    for i in 0..45 {
        body.push_str(&format!(r#"<xsl:variable name="v{i}">x</xsl:variable>"#));
    }
    let xsl = sheet(&format!(
        r#"<xsl:template match="/"><xsl:apply-templates/><xsl:apply-templates/></xsl:template>
        <xsl:template match="doc">{body}<xsl:value-of select="$v44"/></xsl:template>"#
    ));
    let style = compile(&xsl);
    let doc = src("<doc/>");
    let ctx = TransformContext::new(&style, &doc).unwrap();
    ctx.run().unwrap();
    assert_eq!(text_of(&ctx.output.borrow()), "xx");
    assert_eq!(ctx.frag_free.borrow().len(), MAX_RVT_CACHE);
    assert_eq!(ctx.frag_spare.borrow().len(), 5);
    assert_eq!(ctx.fragments.borrow().len(), 45);
}

#[test]
fn dup_param_same_name_last_wins() {
    // libxslt PREPENDS each global
    // registration (variables.c:1419-1420), so `style->variables` is
    // REVERSE document order and `xsltEvalGlobalVariables` fills the hash
    // from the head — the LAST declaration of a (name, ns_uri) wins.
    // param + param: the SECOND value is emitted.
    let xsl = sheet(
        r#"<xsl:param name="v" select="'ABC'"/>
<xsl:param name="v" select="'XYZ'"/>
<xsl:template match="/"><xsl:value-of select="$v"/></xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "XYZ");
}

#[test]
fn dup_param_then_variable_last_wins() {
    // Param first, variable second — the
    // variable (the LAST declaration) wins. The registration-time
    // redefinition check flags only variable+variable (variables.c:1407),
    // so param+variable is accepted and evaluated.
    let xsl = sheet(
        r#"<xsl:param name="v" select="'ABC'"/>
<xsl:variable name="v" select="'XYZ'"/>
<xsl:template match="/"><xsl:value-of select="$v"/></xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "XYZ");
}

#[test]
fn dup_variable_then_param_is_rejected_at_eval_time() {
    // Variable first, param second,
    // ONE document. An earlier guard used to accept this and print the
    // param's value; the eval-time check (variables.c:1320-1334) rejects it:
    // the param (last in document order) lands in the hash first, then the
    // VARIABLE is walked as a same-document duplicate → "Global variable v
    // already defined" → the run fails. (The "last declaration wins"
    // rule still holds for every shape that is NOT rejected — param+param,
    // param+variable.)
    let xsl = sheet(
        r#"<xsl:variable name="v" select="'ABC'"/>
<xsl:param name="v" select="'XYZ'"/>
<xsl:template match="/"><xsl:value-of select="$v"/></xsl:template>"#,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn a_principal_declaration_after_the_include_wins() {
    // probe s2 — the direction that agreed BEFORE the fix by
    // accident (append-at-end + first-wins). It must keep agreeing for the
    // right reason: the include registers first, the principal LAST, so the
    // principal wins. A fix that made includes always win would flip this.
    let dir = include_dir(
        "m226e-prin-after",
        r#"<xsl:include href="inc.xsl"/>
<xsl:param name="a" select="'P_AFTER'"/>
<xsl:template match="/"><out><xsl:value-of select="$a"/></out></xsl:template>"#,
        &[("inc.xsl", r#"<xsl:param name="a" select="'INC'"/>"#)],
    );
    let style = compile_chain_dir(&dir);
    // The include's declaration is now FIRST in the merged list.
    assert!(global_shapes(&style)[0].1.is_some());
    assert!(global_shapes(&style)[1].1.is_none());
    let gc = build_global_chain(&style.import_chain());
    assert_eq!(gc.len(), 1);
    assert_eq!(gc[0].1.node, style.globals[1].node);
    assert!(matches!(gc[0].0, DeclOwner::Chain(0)));
    assert_eq!(
        text_of(&run_attr_scratch(&dir, "<page/>").unwrap()),
        "P_AFTER"
    );
}

#[test]
fn a_three_way_duplicate_across_an_include_takes_the_last() {
    // probe s3: P1 / INC / P2 -> the LAST registered (P2) wins.
    // This is also the discriminator against "last-wins WITHOUT splicing":
    // appending the include's globals at the END and taking the last would
    // print the include's value here.
    let dir = include_dir(
        "m226e-three-way",
        r#"<xsl:param name="a" select="'P1'"/>
<xsl:include href="inc.xsl"/>
<xsl:param name="a" select="'P2'"/>
<xsl:template match="/"><out><xsl:value-of select="$a"/></out></xsl:template>"#,
        &[("inc.xsl", r#"<xsl:param name="a" select="'INC'"/>"#)],
    );
    let style = compile_chain_dir(&dir);
    assert_eq!(
        global_shapes(&style),
        vec![
            ("a".to_string(), None),
            ("a".to_string(), Some("inc.xsl".to_string())),
            ("a".to_string(), None),
        ]
    );
    let gc = build_global_chain(&style.import_chain());
    assert_eq!(gc.len(), 1);
    assert_eq!(gc[0].1.node, style.globals[2].node);
    assert_eq!(text_of(&run_attr_scratch(&dir, "<page/>").unwrap()), "P2");
}

#[test]
fn an_included_param_wins_over_an_earlier_principal_variable() {
    // probe s10: the principal's VARIABLE comes first, the
    // include's PARAM later -> the param is registered LAST and lands in
    // the hash first, so the variable is never flagged ("already defined"
    // needs inst->doc == def->comp->inst->doc, variables.c:1326-1328, and
    // the documents differ) -> the PARAM's value wins.
    let dir = include_dir(
        "m226e-var-then-param",
        r#"<xsl:variable name="v" select="'PV'"/>
<xsl:include href="inc.xsl"/>
<xsl:template match="/"><out><xsl:value-of select="$v"/></out></xsl:template>"#,
        &[("inc.xsl", r#"<xsl:param name="v" select="'IV'"/>"#)],
    );
    let style = compile_chain_dir(&dir);
    let gc = build_global_chain(&style.import_chain());
    assert_eq!(gc.len(), 1);
    assert_eq!(gc[0].1.node, style.globals[1].node);
    assert_eq!(text_of(&run_attr_scratch(&dir, "<page/>").unwrap()), "IV");
}

#[test]
fn an_included_variable_wins_over_an_earlier_principal_param() {
    // probe s8: the mirror — the principal's PARAM first, the
    // include's VARIABLE later -> the VARIABLE's value wins. (A
    // variable+variable pair is a REGISTRATION-time error even across an
    // include, variables.c:1405-1416 — that rejection happens elsewhere.)
    let dir = include_dir(
        "m226e-param-then-var",
        r#"<xsl:param name="p" select="'PP'"/>
<xsl:include href="inc.xsl"/>
<xsl:template match="/"><out><xsl:value-of select="$p"/></out></xsl:template>"#,
        &[("inc.xsl", r#"<xsl:variable name="p" select="'IV'"/>"#)],
    );
    let style = compile_chain_dir(&dir);
    let gc = build_global_chain(&style.import_chain());
    assert_eq!(gc.len(), 1);
    assert_eq!(gc[0].1.node, style.globals[1].node);
    assert_eq!(text_of(&run_attr_scratch(&dir, "<page/>").unwrap()), "IV");
}

// --- The eval-time "Global variable already defined" check --------

#[test]
fn var_var_across_the_import_chain_is_accepted() {
    // probe s6: variable+variable across the IMPORT chain is NOT a
    // redefinition — the declarations live in different STYLES (an imported
    // doc is parsed as its own style, xslt.c:6565), so the registration
    // check (per style) does not fire, and at eval the import's variable is
    // a duplicate whose document DIFFERS from the hash entry's ("Redefinition
    // of variables from a different stylesheet should not generate a message",
    // variables.c:1322-1325) -> ACCEPTED, the principal wins (first-wins,
    // general/bug-62).
    let dir = import_chain_dir(
        "var-var-import",
        &[
            (
                "style.xsl",
                r#"<xsl:variable name="v" select="'P'"/>
<xsl:template match="/"><out><xsl:value-of select="$v"/></out></xsl:template>"#,
            ),
            ("imp.xsl", r#"<xsl:variable name="v" select="'IMP'"/>"#),
        ],
    );
    assert_eq!(text_of(&run_attr_scratch(&dir, "<page/>").unwrap()), "P");
}

#[test]
fn three_way_var_param_var_is_rejected() {
    // probe s7: P_var / I_param / P_param in document order. The
    // eval walk (REVERSE document order) lands P_param in the hash first;
    // I_param is a param (no flag); P_var is a VARIABLE of the SAME document
    // as the hash entry -> "Global variable v already defined". A check that
    // compared each declaration only against its IMMEDIATE neighbour would
    // miss this (P_var's neighbour I_param is a different document) — the
    // comparison is against the FIRST-WALKED declaration (the hash entry,
    // variables.c:1305-1331).
    let dir = include_dir(
        "m227d-three-way",
        r#"<xsl:variable name="v" select="'PV'"/>
<xsl:include href="inc.xsl"/>
<xsl:param name="v" select="'PP'"/>
<xsl:template match="/"><out><xsl:value-of select="$v"/></out></xsl:template>"#,
        &[("inc.xsl", r#"<xsl:param name="v" select="'IV'"/>"#)],
    );
    assert!(run_attr_scratch(&dir, "<page/>").is_err());
}

#[test]
fn var_param_inside_an_include_is_rejected() {
    // probe s8: the include's OWN document declares variable-then-
    // param. Both registrations go into the PARENT's list and both
    // `inst->doc` are the INCLUDE's document — the param (last in document
    // order) lands in the hash first, the variable is walked as a
    // SAME-document duplicate -> reject (variables.c:1326-1331).
    let dir = include_dir(
        "m227d-var-param-in-inc",
        "<xsl:include href=\"inc.xsl\"/>\n<xsl:template match=\"/\"/> ",
        &[(
            "inc.xsl",
            r#"<xsl:variable name="v" select="'IV'"/>
<xsl:param name="v" select="'IP'"/>"#,
        )],
    );
    assert!(run_attr_scratch(&dir, "<page/>").is_err());
}

#[test]
fn var_param_inside_an_import_is_rejected() {
    // probe s9: the mirror across the style boundary — the IMPORT's
    // own document declares variable-then-param; its list is walked as a
    // unit (the import is its own style) and both documents are the import's
    // -> reject.
    let dir = import_chain_dir(
        "m227d-var-param-in-imp",
        &[
            ("style.xsl", "<xsl:template match=\"/\"/> "),
            (
                "imp.xsl",
                r#"<xsl:variable name="v" select="'IV'"/>
<xsl:param name="v" select="'IP'"/>"#,
            ),
        ],
    );
    assert!(run_attr_scratch(&dir, "<page/>").is_err());
}

#[test]
fn forward_reference_from_an_rtf_body_is_evaluated_on_demand() {
    // a's RTF body
    // forward-references b (RTF). The body's variable lookup (CtxtVars →
    // lookup_global) resolves b ON DEMAND (xsltGlobalVariableLookup,
    // variables.c:1928) even though b is evaluated later in document order,
    // so a's RTF = "rtf". The select half is pinned by
    // `forward_reference_to_an_rtf_global_is_evaluated_on_demand`.
    let xsl = sheet(
        r#"<xsl:variable name="a"><xsl:value-of select="$b"/></xsl:variable>
<xsl:variable name="b">rtf</xsl:variable>
<xsl:template match="/"><xsl:value-of select="$a"/></xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "rtf");
}

#[test]
fn value_of_an_rtf_variable_casts_its_string_value() {
    // / oracle probe: value-of select="$v" on an RTF variable takes
    // the node-set cast path (xmlXPathCastToString :5749 accepts
    // XPATH_XSLT_TREE) → the fragment's string-value.
    let xsl = sheet(
        r#"<xsl:variable name="v"><a>hi</a></xsl:variable>
<xsl:template match="/"><xsl:value-of select="$v"/></xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "hi");
}

#[test]
fn count_and_sum_of_an_rtf_variable_work() {
    // :8517-8518 / :9541-9542 — count() and sum() accept XPATH_XSLT_TREE.
    let xsl = sheet(
        r#"<xsl:variable name="v"><n>5</n></xsl:variable>
<xsl:template match="/">[<xsl:value-of select="count($v)"/>|<xsl:value-of select="sum($v)"/>]</xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "[1|5]");
}

#[test]
fn rtf_equality_and_predicate_operands_work() {
    // :6672 (node-set equality takes XSLT_TREE) and :14007 (predicate
    // conversion) — oracle probe: count(doc/a[$v]) = 1 for a non-empty
    // RTF; the string-value equality doc/n = $v is true for "5" = "5".
    let xsl = sheet(
        r#"<xsl:variable name="v"><n>5</n></xsl:variable>
<xsl:template match="/">[<xsl:value-of select="doc/n = $v"/>|<xsl:value-of select="count(doc/a[$v])"/>]</xsl:template>"#,
    );
    assert_eq!(
        text_of(&run(&xsl, "<doc><a>x</a><n>5</n></doc>").unwrap()),
        "[true|1]"
    );
}

#[test]
fn walking_an_rtf_with_axis_steps_is_rejected() {
    // CHECK_TYPE0(XPATH_NODESET) on the COLLECT basis (:12005) — the
    // oracle fails `select="$v//a"` (probe: "Failed to evaluate"), which is
    // xsltValueOf's NULL-result arm (transform.c:4566-4568).
    let xsl = sheet(
        r#"<xsl:variable name="v"><a>hi</a></xsl:variable>
<xsl:template match="/"><xsl:value-of select="$v//a"/></xsl:template>"#,
    );
    // The XPath engine fails, so xsltValueOf takes transform.c:4566-4568 —
    // This code raises the state and reports libxslt's own text.
    // xsltTransformError prints the context line FIRST
    // (xsltutils.c:780) — no stylesheet URL here, so the line drops and the
    // branch is name-only (xsltutils.c:724-725).
    // The C's trailing `\n` is stripped — the CLI adds one
    // only when the text is not already newline-terminated, so no byte changes.
    // libxml2's OWN table line now precedes the pair — the raise
    // went through `xmlXPathErr` (xpath.c:12005 → :705), so the C prints
    // `XPath error : Invalid type` AT THE RAISE (probe3 `rtf-axis`, which is
    // byte-identical to the judge). Re-pointed, not deleted.
    match run(&xsl, "<doc/>") {
        Err(Error::Stopped(text)) => assert_eq!(
            text,
            "XPath error : Invalid type\nruntime error: element value-of\nXPath evaluation returned no result."
        ),
        other => panic!("expected the STOPPED site, got {other:?}"),
    }
}

#[test]
fn filtering_or_unioning_an_rtf_is_rejected() {
    // Filter (:13335) and union (:13045) require a plain XPATH_NODESET —
    // oracle probes: `$v[1]` and `$v|doc/a` both fail. Both fail inside
    // xsl:value-of's select, so this code reports them as STOPPED sites.
    let xsl1 = sheet(
        r#"<xsl:variable name="v"><a>hi</a></xsl:variable>
<xsl:template match="/"><xsl:value-of select="$v[1]"/></xsl:template>"#,
    );
    assert!(matches!(run(&xsl1, "<doc/>"), Err(Error::Stopped(_))));
    let xsl2 = sheet(
        r#"<xsl:variable name="v"><a>hi</a></xsl:variable>
<xsl:template match="/"><xsl:value-of select="count(doc/a|$v)"/></xsl:template>"#,
    );
    assert!(matches!(
        run(&xsl2, "<doc><a>x</a></doc>"),
        Err(Error::Stopped(_))
    ));
}

#[test]
fn number_vars_in_count_pattern() {
    // numbers.c:850 — variables ARE allowed in count/from patterns
    // (bug-214). a[$v] = a[1]: a1 matches → "1"; a2 (position 2) does not
    // → single level, amount 0 → nothing inserted.
    let xsl = sheet(
        r#"<xsl:template match="a"><xsl:variable name="v" select="1"/><p><xsl:number count="a[$v]"/></p></xsl:template>"#,
    );
    let out = run(&xsl, "<r><a/><a/></r>").unwrap();
    assert_eq!(text_of(&out), "1");
}

#[test]
fn a_prefix_declared_on_a_non_ancestor_is_not_bound() {
    // Probe M1: p on a top-level xsl:variable is gathered but is NOT an
    // ancestor of the call site → "not bound".
    let xsl = sheet_ns(
        r#"  <xsl:key name="p:k" xmlns:p="urn:key" match="i" use="@n"/>
  <xsl:variable name="v" xmlns:p="urn:var"/>
  <xsl:template match="/"><r><v><xsl:value-of select="count(key('p:k','1'))"/></v></r></xsl:template>"#,
        "",
    );
    assert!(run(&xsl, "<r><i n='1'/></r>").is_err());
}

#[test]
fn a_call_templates_param_is_evaluated_when_the_state_is_ok() {
    // CONTROL: the same stylesheet WITHOUT the silent stop evaluates the param,
    // the rejection is logged and wins (a rejected uri raises
    // `ctxt->state = ERROR`, so the result is nulled and the transform fails).
    // Without this, the test above could pass on a shape that never reaches
    // the param at all.
    let msg = called_param(false);
    assert!(
        msg.contains("failed to parse URI 'da ta1.xml'"),
        "got {msg}"
    );
}

#[test]
fn a_command_line_parameter_resolves_no_prefix_at_all() {
    // `xmlXPathNsLookup` (xpath.c:4014-4024) reads
    // `ctxt->namespaces` and THEN `ctxt->nsHash`; an earlier change proved the hash is
    // ALWAYS NULL in libxslt 1.1.45, and the command-line-parameter site
    // puts `namespaces = NULL` ("There is really no in scope namespace for
    // parameters on the command line"). [`TransformContext::call_site_prefix_uri`]
    // used to fall back to the GATHERED table there, so a `p` declared on the
    // stylesheet ROOT resolved and the run SUCCEEDED where libxslt fails.
    // Difftest lock `tests/cases/param-key-pfx/` — the oracle:
    // "key() : prefix p is not bound".
    let style = compile(KEY_PARAM_SHEET);
    let mut doc = src("<doc><a v=\"x\"/></doc>");
    let params = [Param::xpath("v", "key('p:k','x')")];
    match apply_stylesheet(&style, &mut doc, &params) {
        Err(_) => {}
        Ok(out) => panic!(
            "the unbound prefix must fail the run, got {}",
            text_of(&out)
        ),
    }
    // The SAME stylesheet with an UNPREFIXED key name runs fine — the
    // failure above is the PREFIX, not the parameter or the key table.
    let mut doc = src("<doc><a v=\"x\"/></doc>");
    let params = [Param::xpath("v", "'literal'")];
    let out = apply_stylesheet(&style, &mut doc, &params)
        .expect("an unprefixed parameter value must run");
    assert_eq!(text_of(&out), "[literal]");
}

// ------------------------------------------------------------------
// A MISPLACED `xsl:param` — libxslt fails the run, it does not
// drop the element.
//
// The parse-time "removal" loop the old task note pointed at
// (xslt.c:5100-5113, "ignoring misplaced param element") is DEAD CODE:
// the loop above it (xslt.c:5090-5096) stops at the first XSLT element
// that is NOT a param, so `cur` reaching the removal loop is either NULL
// or a non-param XSLT element — its body can never run. What libxslt
// really does is precompute EVERY XSLT element in the template body,
// because xsltParseTemplateContent's clean-up loop DESCENDS into every
// element's children (xslt.c:5052-5057). A param that is not a LEADING
// param of its template therefore gets a psvi whose `func` is NULL
// (XSLT_FUNC_PARAM shares the WITHPARAM/VARIABLE/WHEN case at
// preproc.c:355-358, which leaves `cur->func` unset), and the runtime's
// non-refactored dispatch falls to `xsltTransformError(... "Unexpected
// XSLT element 'param'")` (transform.c:2798-2800) → state=ERROR → the
// transform fails. Our engine fails at the same shapes, so the two agree;
// cases in tests/cases lock it (all nine
// param shapes are both-fail, the two controls both succeed).
// ------------------------------------------------------------------

/// The leading-param loop still binds and the body still runs.
#[test]
fn leading_param_of_a_template_is_bound_and_usable() {
    let xsl = sheet(
        r#"  <xsl:template match="doc"><xsl:param name="p" select="'L'"/><xsl:if test="true()">A</xsl:if><xsl:value-of select="$p"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "AL");
}

#[test]
fn a_misplaced_param_records_the_unexpected_element_entry() {
    // transform.c:2798-2801: the non-leading param reaches the dispatch with func == NULL
    // (preproc.c:355-358) and is neither "variable" nor "message" → xsltTransformError logs the
    // `runtime error:` context line + `Unexpected XSLT element 'param'.` (xsltutils.c:780). The
    // site RECORDS and goes ON, so the run finishes `Ok` under the ERROR state and apply_stylesheet
    // reports the recorded entry — rc 9 on the CLI (xsltproc.c:391-392). The test doc carries no
    // URL, so the context line is the name-only form (the judge's full shape, `runtime error: file
    // <url> line <n> element param`, is pinned).
    let xsl = sheet(
        r#"  <xsl:template match="doc"><xsl:if test="true()">A</xsl:if><xsl:param name="p" select="'P'"/><out/></xsl:template>"#,
    );
    match run(&xsl, "<doc/>") {
        Err(Error::Runtime(text)) => assert_eq!(
            text,
            "runtime error: element param\nUnexpected XSLT element 'param'."
        ),
        other => panic!("expected the Runtime unexpected-element error, got {other:?}"),
    }
}

/// preproc.c:1850-1853 / :1922-1925 / :1366-1370 — a LOCAL
/// `xsl:variable` / `xsl:param` / `xsl:with-param`: libxml2's block first, then
/// the pair, whose wording names the instruction (probed
/// `own/case-v01`, `-w01`; the with-param line carries NO trailing
/// period, unlike the other two).
#[test]
fn engine_start_local_variable_and_param_print_the_block_then_the_pair() {
    let var_xsl = sheet(
        r#"  <xsl:template match="/"><xsl:variable name="v" select="a b"/><out/></xsl:template>"#,
    );
    assert_eq!(
        engine_error_text(&var_xsl),
        "XPath error : Invalid expression\na b\n  ^\n\
             compilation error: element variable\n\
             XSLT-variable: Failed to compile the XPath expression 'a b'."
    );
    let param_xsl = sheet(
        r#"  <xsl:template match="/"><xsl:param name="v" select="a b"/><out/></xsl:template>"#,
    );
    assert_eq!(
        engine_error_text(&param_xsl),
        "XPath error : Invalid expression\na b\n  ^\n\
             compilation error: element param\n\
             XSLT-param: could not compile select expression 'a b'."
    );
    let wparam_xsl = sheet(
        r#"  <xsl:template match="/"><xsl:call-template name="t"><xsl:with-param name="v" select="a b"/></xsl:call-template></xsl:template>
  <xsl:template name="t"><out/></xsl:template>"#,
    );
    assert_eq!(
        engine_error_text(&wparam_xsl),
        "XPath error : Invalid expression\na b\n  ^\n\
             compilation error: element with-param\n\
             XSLT-with-param: Failed to compile select expression 'a b'"
    );
}

// ------------------------------------------------------------------
// The LOCAL `xsl:variable` / `xsl:param` / `xsl:with-param`
// arms. Every row below was probed against the REAL xsltproc
// (`own/case-v01`, `-v02`, `-v05`, `-p01`, `-p03`, `-w01`).
// ------------------------------------------------------------------

/// preproc.c:1865-1873 — the variable children arm LOOPS: TWO bad children
/// answer TWO pairs, and `@select="1"` compiles, so no block comes first.
#[test]
fn local_variable_children_arm_prints_one_pair_per_bad_child() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:variable name="v" select="1"><a/><b/></xsl:variable></xsl:template>"#,
    );
    let pair = "compilation error: element variable\n\
                    XSLT-variable: There must be no child nodes, since the attribute 'select' \
                    was specified.";
    assert_eq!(engine_error_text(&xsl), format!("{pair}\n{pair}"));
}

/// Probe v05 — the invalid-QName arm (:1284-1289) also falls through, and its
/// message carries the trailing period the C's format string has.
#[test]
fn a_local_variable_with_an_invalid_qname_name_records_the_period() {
    let xsl =
        sheet(r#"  <xsl:template match="/"><xsl:variable name="a b" select="1"/></xsl:template>"#);
    assert_eq!(
        engine_error_text(&xsl),
        "compilation error: element variable\n\
             The value 'a b' of the attribute 'name' is not a valid QName."
    );
}

/// [`check_bodies`] runs the engine-start walk in
/// CAPTURE mode: it counts the template-body `style->warnings++` arms over
/// the PRINCIPAL, prints NOTHING, and runs no transform.
#[test]
fn count_engine_warnings_counts_the_principal_body_arms() {
    // A bogus `xsl:sort` data-type (preproc.c:705) is ONE warning arm.
    let style = compile(&sheet(
        r#"<xsl:template match="/"><xsl:apply-templates><xsl:sort select="v" data-type="bogus"/></xsl:apply-templates></xsl:template>"#,
    ));
    assert_eq!(check_bodies(&style).warnings, 1);

    // The local `xsl:param` children arm (preproc.c:1933) is another.
    let style = compile(&sheet(
        r#"<xsl:template match="/"><xsl:param name="p" select="'x'"><a/></xsl:param><out/></xsl:template>"#,
    ));
    assert_eq!(check_bodies(&style).warnings, 1);

    // A clean sheet counts ZERO.
    let style = compile(&sheet(r#"<xsl:template match="/"><out/></xsl:template>"#));
    assert_eq!(check_bodies(&style).warnings, 0);
}

/// Probe p03 — the warning is printed WHERE IT HAPPENS, so a warning recorded
/// before a later fatal pair stays in FRONT of it.
#[test]
fn a_param_children_warning_lands_in_front_of_a_later_pair() {
    let xsl = sheet(
        r#"  <xsl:template match="/"><xsl:param name="p" select="'x'"><a/></xsl:param><xsl:variable name="v" select="1+"/></xsl:template>"#,
    );
    let text = engine_error_text(&xsl);
    assert!(
        text.find("XSLT-param: The content should be empty") < text.find("XPath error :"),
        "{text}"
    );
}

// The `xsl:import` / `xsl:include` road's variant: it NEVER consults the NONET bit, because those
// roads hand the loader XSLT_PARSE_OPTIONS (documents.c:400 → xsltDocDefaultLoaderFunc →
// xmlCtxtUseOptions on a FRESH context, documents.c:84), which carries NO NONET — the CLI's
// `--nonet` lives in the `options` global and only reaches the POSITIONALS and the `document()`
// road. So even with the bit installed the rows are the PLAIN http shape, never the refusal. PROBED
// roads C-import-nonet / D-include-nonet.
#[test]
fn the_no_nonet_variant_never_consults_the_bit() {
    crate::nonet::set_nonet(true);
    // The http road keeps BOTH plain rows (the http row + the warning), NOT
    // the refusal that `load_failure_lines` would answer with the bit on.
    assert_eq!(
        load_failure_lines_no_nonet("http://example.invalid/x.xml"),
        vec![
            "error : No such file or directory".to_string(),
            "warning: failed to load external entity \"http://example.invalid/x.xml\"".to_string(),
        ]
    );
    // ftp and a local path: the loader warning alone, exactly as without the
    // bit (the refusal is a `load_failure_lines`-only shape).
    assert_eq!(
        load_failure_lines_no_nonet("ftp://example.invalid/x.xml"),
        vec![loader_warning("ftp://example.invalid/x.xml")]
    );
    assert_eq!(
        load_failure_lines_no_nonet("nope-doc.xml"),
        vec![loader_warning("nope-doc.xml")]
    );
    crate::nonet::set_nonet(false);
}

/// A body with an error fails the check, with the lines of every error in it.
#[test]
fn check_bodies_reports_every_error_of_a_body() {
    let body =
        "<xsl:template match='/'><xsl:value-of select='1 +'/><xsl:if test=')'/></xsl:template>";
    let check = check_bodies(&compile(&sheet(body)));
    assert!(check.failed);
    assert_eq!(check.lines.len(), 2);
    assert!(check.lines[1].contains("could not compile test expression ')'"));
    assert!(
        !check_bodies(&compile(&sheet(
            "<xsl:template match='/'><a/></xsl:template>"
        )))
        .failed
    );
}
