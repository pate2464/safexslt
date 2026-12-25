//! Tests: func elements.

use super::*;

#[test]
fn function_available_sees_a_func_function_definition() {
    // `exsltFuncInit` (functions.c:141-172) turns every
    // `func:function` DEFINITION into a registered XPath function
    // (`xsltRegisterExtFunction`, :78), so `function-available()` answers
    // true for it — exslt/functions/function.6. The CALL is handled elsewhere, so a
    // defined function is still unknown to [`CtxtFns::lookup`].
    let xsl = sheet_ns(
        r#"  <func:function name="f:total">
    <xsl:param name="n" select="0"/>
    <func:result select="$n"/>
</func:function>
  <xsl:template match="/"><o><xsl:value-of select="function-available('f:total')"/><xsl:if test="function-available('f:jabberwocky')"/>x</o></xsl:template>"#,
        " xmlns:func=\"http://exslt.org/functions\" xmlns:f=\"f.uri\" extension-element-prefixes=\"func\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "truex");
}

#[test]
fn func_result_outside_a_func_function_fails_the_load() {
    // functions.c:619-632 — the ancestor walk reaches the top of the tree
    // (libxslt's XML_DOCUMENT_NODE / xsl:stylesheet check) without passing
    // a `func:function` → style->errors++ → the load FAILS.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><func:result select="1"/></xsl:template>"#,
        " xmlns:func=\"http://exslt.org/functions\" extension-element-prefixes=\"func\"",
    );
    // libxslt raises this at LOAD time (`style->errors++`); our engine
    // compiles the instructions at ENGINE START (`TransformContext::build`
    // → `compile_instructions`), so the failure surfaces from the run.
    assert!(matches!(run(&xsl, "<doc/>"), Err(Error::Stylesheet(_))));
}

#[test]
fn func_result_with_a_non_fallback_sibling_fails_the_load() {
    // functions.c:600-610 — only `xsl:fallback` may follow (bug-174).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><func:result select="1"/><junk/></xsl:template>"#,
        " xmlns:func=\"http://exslt.org/functions\" extension-element-prefixes=\"func\"",
    );
    // libxslt raises this at LOAD time (`style->errors++`); our engine
    // compiles the instructions at ENGINE START (`TransformContext::build`
    // → `compile_instructions`), so the failure surfaces from the run.
    assert!(matches!(run(&xsl, "<doc/>"), Err(Error::Stylesheet(_))));
}

#[test]
fn func_result_within_a_variable_binding_fails_the_load() {
    // functions.c:646-654 — an `xsl:variable`/`xsl:param` ancestor.
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><xsl:variable name="v"><func:result select="1"/></xsl:variable></xsl:template>"#,
        " xmlns:func=\"http://exslt.org/functions\" extension-element-prefixes=\"func\"",
    );
    // libxslt raises this at LOAD time (`style->errors++`); our engine
    // compiles the instructions at ENGINE START (`TransformContext::build`
    // → `compile_instructions`), so the failure surfaces from the run.
    assert!(matches!(run(&xsl, "<doc/>"), Err(Error::Stylesheet(_))));
}

#[test]
fn func_result_inside_a_func_function_loads_clean() {
    // The body IS walked now (`compile_instructions` →
    // `walk_body`, libexslt/functions.c:528 `xsltParseTemplateContent`),
    // so its `func:result` goes through `check_func_result` and passes —
    // the ancestor walk stops at the `func:function` (:635-637). The
    // definition itself must still compile.
    let xsl = sheet_ns(
        r#"  <func:function name="f:total">
    <xsl:param name="n" select="0"/>
    <func:result select="$n"/>
</func:function>
  <xsl:template match="/"><o>ok</o></xsl:template>"#,
        " xmlns:func=\"http://exslt.org/functions\" xmlns:f=\"f.uri\" extension-element-prefixes=\"func\"",
    );
    let style = compile(&xsl);
    assert_eq!(style.func_defs.len(), 1);
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "ok");
}

#[test]
fn func_function_writing_to_the_result_tree_fails() {
    // functions.c:475-482 — the body's result-tree writes land on the
    // `fake` node; a non-empty fake is "cannot write to result tree while
    // executing a function". bug-215's `<xsl:element name="elem"/>` body:
    // before the fake swap the element reached the REAL result tree and the
    // transform wrongly SUCCEEDED.
    let xsl = sheet_ns(
        r#"  <func:function name="f:w">
    <xsl:element name="elem"/>
    <func:result select="'x'"/>
</func:function>
  <xsl:template match="/"><o><xsl:value-of select="f:w()"/></o></xsl:template>"#,
        FUNC_F_NS,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

// bug-201 (a param whose default select calls the function itself) needs the
// 64 MiB transform-stack thread to recurse to `max_depth` without overflow,
// so it is covered by the difftest case `general/bug-201`, not a unit test.

#[test]
fn func_function_from_an_import_is_callable() {
    // The DEFINITION lives in an imported stylesheet, the CALL is in the
    // principal. The import-chain merge (`compile.rs
    // merge_chain_func_defs`, run AFTER `merge_imports`) clones the def with
    // its MERGED-arena NodeIds, so one doc walk covers it.
    //
    // BOTH roots declare the `func` extension token, so this shape worked
    // even earlier, (the principal's table happened to hold the token
    // too). The variant below — the token ONLY in the import — is what
    // exslt/functions function.7 and general/bug-137 need.
    let dir = attr_scratch("func-import-call");
    std::fs::write(
        dir.join("imp.xsl"),
        format!(
            "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" \
                 xmlns:xsl=\"{XSLT}\"{FUNC_F_NS}>\n<func:function name=\"f:hello\">\n\
                 <func:result select=\"'hi'\"/>\n</func:function>\n</xsl:stylesheet>\n"
        ),
    )
    .unwrap();
    std::fs::write(
            dir.join("style.xsl"),
            format!(
                "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" \
                 xmlns:xsl=\"{XSLT}\"{FUNC_F_NS}>\n  <xsl:import href=\"imp.xsl\"/>\n  \
                 <xsl:template match=\"/\"><o><xsl:value-of select=\"f:hello()\"/></o></xsl:template>\n\
                 </xsl:stylesheet>\n"
            ),
        )
        .unwrap();
    let out = run_attr_scratch(&dir, "<doc><a/><b/></doc>").unwrap();
    assert_eq!(text_of(&out), "hi");
}

#[test]
fn func_function_from_an_import_whose_token_the_principal_lacks() {
    // exslt/functions function.7 and general/bug-137's shape: the
    // DEFINITION and its `func:result` live in an imported document that
    // declares `extension-element-prefixes="func"`, and the PRINCIPAL
    // declares no token at all. libxslt parses the import as its OWN style
    // (xslt.c:6565 → `xsltNewStylesheetInternal`, whose `nsDefs` start empty
    // at xslt.c:776), so the import's tokens mark its own elements and the
    // dispatch reads the compile-time `cur->psvi` (transform.c:2828-2841).
    // Before the fix the runtime re-ran the check against the PRINCIPAL's
    // table, found no token, took the literal-result arm, wrote to the
    // `fake` node and the call failed.
    let style = import_mark_pair(
        "func-import-mark",
        IMPORT_TOKENS,
        PRINCIPAL_NO_TOKEN,
        r#"<xsl:template match="/"><o><xsl:value-of select="f:hello()"/></o></xsl:template>"#,
    );
    let mut doc = src("<doc/>");
    let out = apply_stylesheet(&style, &mut doc, &[]).unwrap();
    assert_eq!(text_of(&out), "hi");
}

// --- The caller's PASSED arguments (:393-395 / :421-426) -----

#[test]
fn func_function_passed_argument_overwrites_the_default() {
    // :421-426 — `if (i < nargs) { param->computed = 1; ... param->value =
    // args[i]; }`: the caller's value is written OVER the default's (the C
    // frees the default's object first). Earlier, the default won
    // and the argument was dropped on the floor.
    let xsl = sheet_ns(
        r#"  <func:function name="f:p">
    <xsl:param name="n" select="42"/>
    <func:result select="$n"/>
</func:function>
  <xsl:template match="/"><o><xsl:value-of select="f:p(7)"/></o></xsl:template>"#,
        FUNC_F_NS,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "7");
}

#[test]
fn func_function_param_without_a_default_takes_the_argument() {
    // exslt/functions function.3's shape: `<xsl:param name="size"/>` with
    // NO @select and NO body defaults to the EMPTY STRING (xsltEvalVariable
    // :942-943 — `variable->tree == NULL`), and the caller's argument
    // replaces it, so `substring(.,1,$size)` cuts 3 characters.
    let xsl = sheet_ns(
        r#"  <func:function name="f:initial">
    <xsl:param name="size"/>
    <func:result select="substring('Hello',1,$size)"/>
</func:function>
  <xsl:template match="/"><o><xsl:value-of select="f:initial(3)"/></o></xsl:template>"#,
        FUNC_F_NS,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "Hel");
}

#[test]
fn func_function_arguments_are_positional_in_declaration_order() {
    // :393-395 pops the caller's values off the XPath stack in REVERSE into
    // `args[i]`, and libxml2 pushes them in SOURCE order (xpath.c:10956-10967
    // chains one XPATH_OP_ARG per argument, the first deepest), so the
    // reverse-pop restores source order: `args[i]` IS the (i+1)-th argument
    // as written. :421-426 then walks the param chain in DECLARATION order
    // (:402-406), so param i takes argument i — the strings shape.
    let xsl = sheet_ns(
        r#"  <func:function name="f:two">
    <xsl:param name="a"/>
    <xsl:param name="b"/>
    <func:result select="concat($a, $b)"/>
</func:function>
  <xsl:template match="/"><o><xsl:value-of select="f:two('x', 'y')"/></o></xsl:template>"#,
        FUNC_F_NS,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "xy");
}

#[test]
fn func_function_fewer_arguments_than_params_keeps_the_defaults() {
    // :421 `if (i < nargs)` — only the params the caller actually passed are
    // overwritten; the rest keep their default (exslt/functions function.9's
    // `mg:function(., .)` leaves `t2`/`tr`/`trd` at their defaults).
    let xsl = sheet_ns(
        r#"  <func:function name="f:two">
    <xsl:param name="a" select="'A'"/>
    <xsl:param name="b" select="'B'"/>
    <func:result select="concat($a, $b)"/>
</func:function>
  <xsl:template match="/"><o><xsl:value-of select="f:two('x')"/></o></xsl:template>"#,
        FUNC_F_NS,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "xB");
}

#[test]
fn func_function_called_with_too_many_arguments_fails() {
    // :322-328 — `nargs > func->nargs` → XPATH_INVALID_ARITY, no value
    // pushed, so the call FAILS.
    let xsl = sheet_ns(
        r#"  <func:function name="f:p">
    <xsl:param name="n"/>
    <func:result select="$n"/>
</func:function>
  <xsl:template match="/"><o><xsl:value-of select="f:p(1,2)"/></o></xsl:template>"#,
        FUNC_F_NS,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn func_function_with_only_params_returns_without_pushing() {
    // :329-339 — `paramNode = func->content->prev` (:330-333), so a
    // definition whose EVERY child is an `xsl:param` has `paramNode == NULL`
    // with `nargs != 0`: libxslt logs "nargs != 0 and param == NULL" and
    // RETURNS — without pushing a value AND without popping the caller's
    // arguments (:393-395 is below). libxml2 wants one value there
    // (xpath.c:11009-11011, `ctxt->valueNr != frame + 1`): a single argument
    // is one and becomes the answer, two are an error.
    let xsl = sheet_ns(
        r#"  <func:function name="f:p">
    <xsl:param name="n"/>
</func:function>
  <xsl:template match="/"><o><xsl:value-of select="f:p(1)"/></o></xsl:template>"#,
        FUNC_F_NS,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "1");
    let two = xsl
        .replace(
            "<xsl:param name=\"n\"/>",
            "<xsl:param name=\"n\"/><xsl:param name=\"m\"/>",
        )
        .replace("f:p(1)", "f:p(1,2)");
    assert!(run(&two, "<doc/>").is_err());
}

#[test]
fn func_function_param_default_is_evaluated_and_bound() {
    // :387-431 — a param's default select is evaluated in the caller's scope
    // and pushed, so the body's `func:result` reads it. Earlier, the
    // leading params were skipped and `$n` was undefined (the result was
    // swallowed → empty).
    let xsl = sheet_ns(
        r#"  <func:function name="f:p">
    <xsl:param name="n" select="42"/>
    <func:result select="$n"/>
</func:function>
  <xsl:template match="/"><o><xsl:value-of select="f:p()"/></o></xsl:template>"#,
        FUNC_F_NS,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "42");
}

#[test]
fn func_result_selecting_a_body_variable_fragment_survives_the_scope_exit() {
    // functions.c:768 — the select branch runs
    // `xsltFlagRVTs(ctxt, ret, XSLT_RVT_FUNC_RESULT)`, and
    // `xsltFreeStackElem` (variables.c:580-584) does NOT release a
    // FUNC_RESULT-flagged fragment, so the function's own scope exit
    // (:446) leaves the tree intact for the caller to read. bug-213:
    // reclaiming it here returned an empty fragment.
    let xsl = sheet_ns(
        r#"  <func:function name="f:r">
    <xsl:variable name="v"><xsl:text>frag</xsl:text></xsl:variable>
    <func:result select="$v"/>
</func:function>
  <xsl:template match="/"><o><xsl:value-of select="f:r()"/></o></xsl:template>"#,
        FUNC_F_NS,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "frag");
}

// --- The CONTENT branch's `ctxt->output` quirk --------------
//
// libxslt's `exsltFuncResultElem` CONTENT branch (functions.c:769-806)
// swaps ONLY `ctxt->insert` (:789-793) and leaves `ctxt->output` on the
// caller's tree, while the variable RTF path swaps BOTH (variables.c:
// 974-980). An exhaustive grep of every `ctxt->output` READ in libxslt
// (templates.c:232; transform.c:928, :1050, :4036, :4120, :4122 and the
// `copy->doc = ctxt->output` fixups at :1346/:1683/:2488) shows the field
// is used for ONE thing: the DOCUMENT a newly created node belongs to.
// `node->doc` is read by libxml2 only when a tree is freed or copied into
// another document (`xmlDocCopyNode(node, insert->doc, 0)` re-points it at
// the parent's doc), so the divergence is memory-only and cannot be
// observed through xsltproc's stdout or a written file. These tests pin the
// CONTENT branch's OUTPUT, which is what a future fragment-lifetime change must not break;
// own/content-kinds and
// own/content-docout pin it against the oracle.

#[test]
fn func_result_content_branch_serializes_every_child_node() {
    // functions.c:769-806 — text, an `xsl:text` and an element child all
    // land in the fragment; the caller's `copy-of` walks them.
    let xsl = sheet_ns(
        r#"  <func:function name="f:c">
    <func:result>CT<xsl:text>|</xsl:text><e a="1">E</e></func:result>
</func:function>
  <xsl:template match="/"><o><xsl:copy-of select="f:c()"/></o></xsl:template>"#,
        FUNC_F_NS,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    // `xmlns:f` rides on the root because FUNC_F_NS declares it.
    assert_eq!(ser(&out), "<o xmlns:f=\"f.uri\">CT|<e a=\"1\">E</e></o>\n");
}

#[test]
fn func_result_content_branch_inside_a_variable_rtf_body() {
    // The call runs while `ctxt->output` is ALREADY a fragment (the
    // variables.c:980 swap), so the CONTENT branch's un-swapped `output`
    // points at that fragment rather than the result tree. The serialized
    // result must not depend on which of the two it is.
    let xsl = sheet_ns(
        r#"  <func:function name="f:c">
    <func:result>CT</func:result>
</func:function>
  <xsl:template match="/"><o><xsl:variable name="v">W<xsl:value-of select="f:c()"/></xsl:variable><xsl:value-of select="$v"/></o></xsl:template>"#,
        FUNC_F_NS,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<o xmlns:f=\"f.uri\">WCT</o>\n");
}

#[test]
fn func_result_content_branch_nested_calls_keep_distinct_fragments() {
    // Each CONTENT branch calls `xsltCreateRVT` (functions.c:777) for its
    // OWN container, so the inner call's fragment is a separate document
    // from the outer one; the outer's text reads the inner's value.
    let xsl = sheet_ns(
        r#"  <func:function name="f:i">
    <func:result>I</func:result>
</func:function>
  <func:function name="f:o">
    <func:result>O<xsl:value-of select="f:i()"/></func:result>
</func:function>
  <xsl:template match="/"><o><xsl:copy-of select="f:o()"/></o></xsl:template>"#,
        FUNC_F_NS,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<o xmlns:f=\"f.uri\">OI</o>\n");
}

#[test]
fn func_result_content_branch_fragment_outlives_the_call_scope() {
    // The container is flagged `XSLT_RVT_FUNC_RESULT` (:787) and
    // [`Self::reclaim_fragment`] refuses it (variables.c:580-584), so the
    // fragment survives the function's scope exit (:446-450) and stays
    // readable from the caller's variable in a nested scope.
    let xsl = sheet_ns(
        r#"  <func:function name="f:c">
    <func:result>CT</func:result>
</func:function>
  <xsl:template match="/"><o><xsl:variable name="v" select="f:c()"/><xsl:for-each select="/doc/i"><xsl:value-of select="$v"/><xsl:text>.</xsl:text></xsl:for-each></o></xsl:template>"#,
        FUNC_F_NS,
    );
    let out = run(&xsl, "<doc><i>1</i><i>2</i></doc>").unwrap();
    assert_eq!(ser(&out), "<o xmlns:f=\"f.uri\">CT.CT.</o>\n");
}

#[test]
fn func_result_content_kinds_sheet_succeeds() {
    // Non-vacuity lock for own/content-kinds: the difftest counts a
    // case as passing when BOTH sides fail, so this test proves our side
    // actually SUCCEEDS on that stylesheet (every consumer of a CONTENT
    // fragment: value-of, copy-of, a variable's @select, exsl:node-set, a
    // for-each selection, a predicate).
    let kinds = r#"  <func:function name="f:k">
    <func:result>TEXT<xsl:copy-of select="/doc/c"/><x:el a="1">attr</x:el><nested><xsl:value-of select="f:i()"/></nested><xsl:copy-of select="/doc/i[2]"/></func:result>
</func:function>
  <func:function name="f:i"><func:result>INNER</func:result></func:function>"#;
    let ns = r#" xmlns:func="http://exslt.org/functions" xmlns:f="f.uri"
                xmlns:exsl="http://exslt.org/common" xmlns:x="urn:x"
                extension-element-prefixes="func exsl""#;
    let inp = "<doc><c>cd</c><i>one</i><i>two</i></doc>";
    // Every consumer of a CONTENT-branch fragment, one stylesheet each, so
    // a failure names the consumer instead of the whole sheet.
    for (label, body) in [
        (
            "value-of",
            r#"<r><a><xsl:value-of select="f:k()"/></a></r>"#,
        ),
        ("copy-of", r#"<r><b><xsl:copy-of select="f:k()"/></b></r>"#),
        (
            "var-select",
            r#"<r><c><xsl:variable name="v" select="f:k()"/><xsl:value-of select="$v"/><xsl:text>|</xsl:text><xsl:copy-of select="$v"/></c></r>"#,
        ),
        (
            "node-set",
            r#"<r><d><xsl:for-each select="exsl:node-set(f:k())/*"><xsl:value-of select="name()"/><xsl:text>,</xsl:text></xsl:for-each></d></r>"#,
        ),
        (
            "node-set-predicate",
            r#"<r><f><xsl:value-of select="exsl:node-set(f:k())//*[contains(@a,'1')]/@a"/></f></r>"#,
        ),
    ] {
        let xsl = sheet_ns(
            &format!("{kinds}\n  <xsl:template match=\"/\">{body}</xsl:template>"),
            ns,
        );
        match run(&xsl, inp) {
            Ok(out) => assert!(!text_of(&out).is_empty(), "{label}: empty"),
            Err(e) => panic!("{label}: {e}"),
        }
    }
}

#[test]
fn func_result_content_rtf_path_step_is_rejected() {
    // A CONTENT branch stores `xmlXPathNewValueTree(container)`
    // (functions.c:795), whose type is XPATH_XSLT_TREE (xpath.c:3217-3226):
    // a result tree fragment, not a node-set. A path STEP taken straight on
    // one is rejected — own/rtf-path pins the oracle's side of that.
    let xsl = sheet_ns(
        r#"  <func:function name="f:k">
    <func:result><e a="1">E</e></func:result>
</func:function>
  <xsl:template match="/"><r><xsl:for-each select="f:k()/*"><xsl:value-of select="name()"/></xsl:for-each></r></xsl:template>"#,
        FUNC_F_NS,
    );
    assert!(run(&xsl, "<doc/>").is_err());
}

#[test]
fn func_result_content_pi_and_inline_ns_declaration() {
    // Bisects the two shapes own/content-kinds also carries: a
    // processing instruction and an `xmlns:` declared ON a literal result
    // element inside the `func:result`. This code removes comments,
    // PIs and blank text from a DECLARED func body's content, so the PI
    // must simply vanish; an inline default/prefix declaration is a
    // namespace binding the fragment keeps.
    let ns = r#" xmlns:func="http://exslt.org/functions" xmlns:f="f.uri"
                extension-element-prefixes="func""#;
    let inp = "<doc/>";
    for (label, result) in [
        ("pi", "PI<?pi data?>END"),
        ("inline-ns", "<x:el a=\"1\" xmlns:x=\"urn:x\">attr</x:el>"),
    ] {
        let xsl = sheet_ns(
            &format!(
                "  <func:function name=\"f:k\">\n    <func:result>{result}</func:result>\n</func:function>\n  <xsl:template match=\"/\"><r><xsl:copy-of select=\"f:k()\"/><xsl:value-of select=\"f:k()\"/></r></xsl:template>"
            ),
            ns,
        );
        match run(&xsl, inp) {
            Ok(out) => {
                let text = text_of(&out);
                assert!(
                    text.contains("END") || text.contains("attr"),
                    "{label}: {text:?}"
                );
            }
            Err(e) => panic!("{label}: {e}"),
        }
    }
}

#[test]
fn func_function_body_with_a_bad_select_fails_the_load() {
    // functions.c:528 — `xsltParseTemplateContent(style, inst)` runs on the
    // `func:function` element BEFORE it is registered, so the body's
    // instructions are precomputed exactly like a template's. A broken
    // `xsl:variable` @select is style->errors++ (probe m34a2a
    // bad-var-select: libxslt rc=1 even though the function is never
    // called). Earlier, we loaded it clean.
    let xsl = func_body_sheet(r#"<xsl:variable name="v" select="((("/><func:result select="$v"/>"#);
    assert!(matches!(run(&xsl, "<doc/>"), Err(Error::Stylesheet(_))));
}

#[test]
fn func_function_body_with_a_bad_for_each_fails_the_load() {
    // Same walk, a different instruction: `xsl:for-each` @select
    // (probe m34a2a bad-foreach-select).
    let xsl = func_body_sheet(
        r#"<xsl:for-each select="((("><xsl:value-of select="."/></xsl:for-each><func:result select="1"/>"#,
    );
    assert!(matches!(run(&xsl, "<doc/>"), Err(Error::Stylesheet(_))));
}

#[test]
fn func_function_body_with_a_bad_param_fails_the_load() {
    // The LEADING `xsl:param`s are walked too — libxslt's
    // `xsltParseTemplateContent` precomputes every child, params included
    // (probe m34a2a bad-param-select).
    let xsl = func_body_sheet(r#"<xsl:param name="p" select="((("/><func:result select="$p"/>"#);
    assert!(matches!(run(&xsl, "<doc/>"), Err(Error::Stylesheet(_))));
}

#[test]
fn func_function_body_with_a_bad_avt_fails_the_load() {
    // The `else` arm of `walk_body` compiles a literal result element's
    // attributes for AVTs (xslt.c:5030-5047) — the body holds literal
    // result elements too (probe m34a2a bad-avt).
    let xsl = func_body_sheet(r#"<a x="{(((" /><func:result select="1"/>"#);
    assert!(matches!(run(&xsl, "<doc/>"), Err(Error::Stylesheet(_))));
}

#[test]
fn func_function_body_result_with_a_sibling_fails_the_load() {
    // functions.c:600-610 — `exsltFuncResultComp`'s sibling check, reached
    // through the body walk (probe m34a2a result-followed).
    let xsl = func_body_sheet(r#"<func:result select="1"/><xsl:value-of select="2"/>"#);
    assert!(matches!(run(&xsl, "<doc/>"), Err(Error::Stylesheet(_))));
}

#[test]
fn func_function_body_result_inside_a_result_fails_the_load() {
    // functions.c:638-644 — a second `func:result` on the ancestor walk
    // (probe m34a2a result-in-result).
    let xsl = func_body_sheet(r#"<func:result><func:result select="1"/></func:result>"#);
    assert!(matches!(run(&xsl, "<doc/>"), Err(Error::Stylesheet(_))));
}

#[test]
fn func_function_body_stray_otherwise_is_allowed() {
    // probe m34a2a stray-otherwise: libxslt rc=0 for a stray
    // `xsl:otherwise` inside a `func:function` body, while the SAME element
    // in a template body is an error. `check_parent_element` escapes when
    // an ANCESTOR is an extension element, and the body's `func:function`
    // is one — so both sides accept it.
    let xsl = func_body_sheet(r#"<xsl:otherwise><func:result select="1"/></xsl:otherwise>"#);
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "ok");
}

#[test]
fn func_function_body_instructions_land_in_the_tables() {
    // White-box: the walk really populates the instruction tables, so the
    // CALL can find the body's params and its `func:result`.
    let xsl = func_body_sheet(
        r#"<xsl:param name="p" select="1"/><xsl:variable name="v" select="2"/><func:result select="$p"/>"#,
    );
    let style = compile(&xsl);
    let sets = compile_instructions(&style).unwrap();
    let def = &style.func_defs[0];
    // the leading param and the body variable are BOTH compiled — the walk
    // covers every child of the `func:function`, params included.
    let kids: Vec<NodeId> = style.doc.children(def.node).to_vec();
    let bindings: Vec<NodeId> = kids
        .iter()
        .copied()
        .filter(|&k| sets.variables.contains_key(&k))
        .collect();
    assert_eq!(bindings.len(), 2);
    assert_eq!(sets.variables.len(), 2);
    // and the body's `func:result` was reached: it is an extension element,
    // so `check_func_result` ran on it without rejecting it.
    assert!(kids.iter().any(|&k| style.doc.get(k).name == "result"));
}

#[test]
fn func_result_select_is_precompiled() {
    // functions.c:678-682 — `xmlGetNsProp(inst, "select", NULL)` then
    // `xsltXPathCompileFlags(style, sel, 0)`, stored in the per-node psvi
    // (`exsltInitElemPreComp`, :671-672). An earlier change put that in
    // `InstructionSets::func_results`; before it NOTHING was read here.
    let xsl = func_body_sheet(r#"<func:result select="count(//a)"/>"#);
    let style = compile(&xsl);
    let sets = compile_instructions(&style).unwrap();
    let kids = func_result_nodes(&style);
    assert_eq!(kids.len(), 1);
    let comp = sets
        .func_results
        .get(&kids[0])
        .expect("a compiled func:result");
    assert!(comp.select.is_some());
}

#[test]
fn func_result_with_a_broken_select_still_loads() {
    // functions.c:680 — `xsltXPathCompileFlags` returns NULL and raises NO `style->errors`
    // (xsltutils.c:2549-2579), and :680 does not check, so a broken `@select` is SILENT: the load
    // succeeds and the runtime falls through to the content / empty-string branch (:729/:769/:807).
    // Probed result-bad-select: the oracle accepts it (rc 0). Contrast `compile_value_of`, whose
    // `@select` IS mandatory and fatal.
    let xsl = func_body_sheet(r#"<func:result select="((("/>"#);
    let style = compile(&xsl);
    let sets = compile_instructions(&style).unwrap();
    let kids = func_result_nodes(&style);
    assert_eq!(kids.len(), 1);
    assert!(sets.func_results.get(&kids[0]).unwrap().select.is_none());
    // and the load really succeeds — the definition is registered and the
    // template runs.
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "ok");
}

#[test]
fn func_result_select_is_binding_less_only() {
    // functions.c:678 — `xmlGetNsProp(inst, "select", NULL)` matches a
    // BINDING-LESS attribute only, so a PREFIXED `func:select` is not found
    // and `ret->select` stays NULL (:673): the runtime takes the content
    // branch instead. Contrast `cns_prop` (xsltGetCNsProp), which matches
    // both — that is why `xsl:value-of/@select` reads a prefixed attribute.
    let xsl = func_body_sheet(r#"<func:result func:select="1"/>"#);
    let style = compile(&xsl);
    let sets = compile_instructions(&style).unwrap();
    let kids = func_result_nodes(&style);
    assert_eq!(kids.len(), 1);
    assert!(sets.func_results.get(&kids[0]).unwrap().select.is_none());
}

#[test]
fn func_result_without_or_with_an_empty_select_compiles_to_none() {
    // :673 `ret->select = NULL` when the attribute is ABSENT; an EMPTY value
    // is still read (:678 answers "") but `xmlXPathCtxtCompile("")` fails, so
    // it is None too — both take the content / empty-string branch.
    for body in [r#"<func:result/>"#, r#"<func:result select=""/>"#] {
        let xsl = func_body_sheet(body);
        let style = compile(&xsl);
        let sets = compile_instructions(&style).unwrap();
        let kids = func_result_nodes(&style);
        assert_eq!(kids.len(), 1);
        assert!(sets.func_results.get(&kids[0]).unwrap().select.is_none());
    }
}

#[test]
fn func_result_validity_runs_before_the_select_is_read() {
    // functions.c:594-655 precedes :676-682, so a `func:result` that is NOT
    // a descendant of a `func:function` is rejected even when its `@select`
    // is fine — the select is never compiled for it (no table entry).
    let xsl = sheet_ns(
        r#"  <xsl:template match="/"><func:result select="1"/></xsl:template>"#,
        FUNC_NS,
    );
    let style = compile(&xsl);
    assert!(compile_instructions(&style).is_err());
}

#[test]
fn a_func_function_body_failure_is_not_logged_again() {
    // libexslt logs at ONE of its five `TransformError` sites, and
    // `exsltFuncFunctionFunction` DISCARDS the body's answer:
    // `xsltApplyOneTemplate` returns VOID (transform.c:3316) and its only gate
    // is `CHECK_STOPPED` (:3324), so a failing `func:function` body logs its OWN
    // pair and the function still pushes `data->result` (:458-467) — the outer
    // `value-of` sees a value and logs NOTHING.
    //
    // Answers TWO pairs and our probes answers the same shape BYTE FOR BYTE; ours answered THREE,
    // the extra `… element value-of` + "XPath evaluation returned no result." being the OUTER
    // call's pair (this test locked that divergence until j-c-b removed it).
    //
    // The run STILL FAILS — through the STATE the body's own site raised, not
    // through a propagated `Err`: transform.c:6171-6174 nulls the result for ANY
    // state != OK, and `apply_stylesheet_with_opts` reads it at the end of the
    // run (rc 10, empty stdout, "no result for").
    let func = concat!(
        "<?xml version=\"1.0\"?>\n",
        "<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\"",
        " xmlns:func=\"http://exslt.org/functions\"",
        " extension-element-prefixes=\"func\">\n",
        "<xsl:template match=\"/\"><out><xsl:value-of select=\"func:b()\"/></out></xsl:template>\n",
        "<func:function name=\"func:b\"><xsl:value-of select=\"$nope\"/>",
        "<func:result select=\"'r'\"/></func:function>\n",
        "</xsl:stylesheet>\n"
    );
    let err = run(func, "<doc/>").unwrap_err();
    assert_eq!(
        reported_text(err),
        "runtime error: element value-of\nVariable 'nope' has not been declared.\n\
             XPath error : Undefined variable\n\
             runtime error: element value-of\nXPath evaluation returned no result."
    );
}

#[test]
fn a_func_result_with_select_and_content_logs_its_bare_lines() {
    // libexslt functions.c:738-744 — a `func:result` with a @select AND content answers a BARE
    // `xsltGenericError` line ("func:result content must be empty if the function has a select
    // attribute") and THEN sets `data->error = 1`. The call's :455-456 `goto error` SKIPS the
    // `valuePush` (:479), so the FUNC op trips XPATH_STACK_ERROR and libxml2 prints its own line —
    // the SAME shape as the `wrote` arm, and the reason both lines come before the caller's pair.
    // a probe.
    let xsl = sheet_ns(
        r#"  <func:function name="func:sc">
    <func:result select="'1'">c</func:result>
</func:function>
  <xsl:template match="/"><out><xsl:value-of select="func:sc()"/></out></xsl:template>"#,
        " xmlns:func=\"http://exslt.org/functions\" extension-element-prefixes=\"func\"",
    );
    let err = run(&xsl, "<doc/>").unwrap_err();
    assert_eq!(
        reported_text(err),
        "func:result content must be empty if the function has a select attribute\n\
             XPath error : Stack usage error\n\
             runtime error: element value-of\nXPath evaluation returned no result."
    );
}

#[test]
fn a_second_func_result_in_a_multi_node_loop_logs_its_bare_line() {
    // functions.c:715-720 — the "already instanciated" guard. The load check only rejects a
    // `func:result` as a SIBLING of another, so one inside a TWO-node `xsl:for-each` instantiates
    // it TWICE and the second hits the guard: a BARE `xsltGenericError` line, then `data->error =
    // 1` → the call's :455 `goto error` SKIPS the `valuePush` (:479) → libxml2's stack line (2.11.9
    // xpath.c:13197-13199). a probe; its ONE-node control `rr-one` answers
    // `<out>x1</out>` at rc 0 on BOTH sides (the guard never fires).
    let xsl = sheet_ns(
        r#"  <func:function name="func:r">
    <xsl:for-each select="//a"><func:result select="concat('x',position())"/></xsl:for-each>
</func:function>
  <xsl:template match="/"><out><xsl:value-of select="func:r()"/></out></xsl:template>"#,
        " xmlns:func=\"http://exslt.org/functions\" extension-element-prefixes=\"func\"",
    );
    let err = run(&xsl, "<doc><a>1</a><a>2</a></doc>").unwrap_err();
    assert_eq!(
        reported_text(err),
        "func:result already instanciated\n\
             XPath error : Stack usage error\n\
             runtime error: element value-of\nXPath evaluation returned no result."
    );
}

#[test]
fn the_stack_line_is_not_doubled_on_the_function_module_road() {
    // An earlier change took the two explicit `note_bare_line("XPath error : Stack usage error")`
    // calls off the `func:function` road and let the evaluator's sink write the line, so this pins
    // the COUNT at one beside libexslt's own bare line (libexslt functions.c:474-480). The judge
    // answers one each too: a probe / `vo-rc4` / `copyof-test0`.
    let xsl = sheet_ns(
        r#"  <func:function name="func:w">
    <xsl:element name="elem"/>
    <func:result select="'x'"/>
</func:function>
  <xsl:template match="/"><out><xsl:value-of select="func:w()"/></out></xsl:template>"#,
        " xmlns:func=\"http://exslt.org/functions\" extension-element-prefixes=\"func\"",
    );
    let text = reported_text(run(&xsl, "<doc/>").unwrap_err());
    assert_eq!(
        text.matches("XPath error : Stack usage error").count(),
        1,
        "expected exactly one stack line, got {text:?}"
    );
}

/// A `func:function` body is precomputed at ITS position
/// too (functions.c:528), so a bad select inside one written between a key
/// and a template prints between them.
#[test]
fn engine_start_prints_a_func_function_body_block_at_its_document_position() {
    let xsl = sheet_ns(
        r#"<xsl:key name="k" match="i a" use="@@"/>
  <func:function name="f:total"><o><xsl:value-of select="1+"/></o></func:function>
  <xsl:template match="/"><out><xsl:value-of select="a b"/></out></xsl:template>"#,
        FUNC_NS,
    );
    let text = engine_error_text(&xsl);
    let key = text.find("'match' pattern").expect("the key payload");
    let func = text.find("'1+'").expect("the func:function body payload");
    let templ = text.find("'a b'").expect("the template payload");
    assert!(key < func && func < templ, "{text}");
}

/// Probe r32 — a `func:function` body is precomputed at LOAD (functions.c:528)
/// and its node lives in the INCLUDED document, so the stamp
/// on `FuncDef` names that file.
#[test]
fn engine_start_names_an_included_func_function_body_file() {
    let dir = doc_scratch(
        "m216cz3bf25-func",
        &[
            (
                "inc.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:f="http://exslt.org/functions"
  extension-element-prefixes="f">
  <f:function name="f:g"><o><xsl:value-of select="1+"/></o></f:function>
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
    let lines = context_lines(&engine_error_in(&dir));
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].contains("inc.xsl"), "{}", lines[0]);
    assert!(lines[1].contains("style.xsl"), "{}", lines[1]);
}
