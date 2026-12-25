//! Tests: globals.

use super::*;

// The host XPath-eval engine half (templates.c:57-110/:126-194):
// the capi reads the comp expr's SOURCE and re-evaluates it here at the
// caller's context node with the transform's globals bound.
#[test]
fn eval_host_xpath_binds_the_globals_at_the_caller_node() {
    let style = compile(&sheet(
        r#"<xsl:variable name="g" select="5"/><xsl:template match="/"/>"#,
    ));
    let input = src("<r/>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    // utils.c:21's own shape: `c->node = r` (the root ELEMENT — the arena
    // root stands for the doc, the element is its first child), and `$g`
    // resolves through the eagerly-computed global table.
    let r = input.children(input.root())[0];
    let v = ctx
        .eval_host_xpath(r, "concat($g, name(/*))", None)
        .unwrap();
    assert!(matches!(v, Value::Str(ref s) if s == "5r"));
    // utils.c:22's predicate: `$g > 4` → true.
    let p = ctx.eval_host_xpath(r, "$g > 4", None).unwrap();
    assert!(matches!(p, Value::Bool(true)));
    // A failing expression answers Err — the C's xmlXPathCompiledEval NULL
    // (templates.c:98/:166); the capi owns the STOPPED flip.
    assert!(ctx.eval_host_xpath(r, "1+", None).is_err());
}

// The capi's standalone global road reads the computed
// globals through `global_snapshot` and the chain length through
// `globals_len` (the counterpart of libxslt's `ctxt->globalVars` hash
// after `xsltEvalGlobalVariables` ran — variables.c:1288-1339/:1346-1354).
#[test]
fn global_snapshot_answers_the_computed_globals() {
    let style = compile(&sheet(
        r#"<xsl:variable name="g" select="5"/>
<xsl:variable name="h" select="$g + 1"/>
<xsl:template match="/"/>"#,
    ));
    let input = src("<r/>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    // The chain carries BOTH declarations (the count the C's hash fill
    // would produce).
    assert_eq!(ctx.globals_len(), 2);
    let snap = ctx.global_snapshot();
    assert_eq!(snap.len(), 2, "both globals computed at build");
    assert_eq!(snap[0].0, "g");
    assert_eq!(snap[0].1, None, "an unprefixed name carries no URI");
    assert!(matches!(snap[0].2, Value::Number(n) if n == 5.0));
    assert_eq!(snap[1].0, "h");
    // The forward reference resolved through the on-demand road — the
    // eager pass computed it at build (variables.c:1346-1354).
    assert!(matches!(snap[1].2, Value::Number(n) if n == 6.0));
}

#[test]
fn globals_len_counts_the_deduped_chain() {
    // 11b-2 — a same-document duplicate REPLACES the earlier
    // entry IN PLACE, so the chain (and the count the C's hash fill would
    // produce — `xmlHashLookup2` first-wins at variables.c:1300-1303)
    // carries ONE entry per (name, ns_uri), and the survivor is the LAST
    // declaration. PARAMS are the shape that reaches it: two same-document
    // VARIABLES fail the redefinition check (:15120-15127, and compile.rs's
    // registration check) — params are never flagged (variables.c:
    // 1407-1408 requires BOTH entries to be variables; the test at
    // build_global_chain_dedups_same_document_to_one_entry pins the same
    // shape on the chain itself).
    let style = compile(&sheet(
        r#"<xsl:param name="a" select="'1'"/>
<xsl:param name="a" select="'3'"/>
<xsl:template match="/"/>"#,
    ));
    let input = src("<r/>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    assert_eq!(ctx.globals_len(), 1);
    let snap = ctx.global_snapshot();
    assert_eq!(snap.len(), 1);
    assert!(matches!(snap[0].2, Value::Str(ref s) if s == "3"));
}

// The capi's STANDALONE global road builds the context WITH the params the
// host stored (transform.c:6017-6021 — the hash is filled with the params
// BEFORE the declaration walk), so the snapshot carries the params' values
// and a shadowed declaration is never evaluated (variables.c:1300-1303).
#[test]
fn a_param_shadows_the_declaration_in_the_snapshot() {
    let style = compile(&sheet(
        r#"<xsl:param name="p" select="'decl'"/><xsl:template match="/"/>"#,
    ));
    let input = src("<r/>");
    let params = [Param::xpath("p", "'cli'")];
    let ctx = TransformContext::new_with_params(&style, &input, &params).unwrap();
    // The chain still carries the declaration (the count the C's hash fill
    // would produce); the eval pass skipped it, so the snapshot holds only
    // the param — FIRST (transform.c:6017-6021 fills the params before the
    // walk), and the declaration's key is absent (variables.c:1300-1303).
    assert_eq!(ctx.globals_len(), 1);
    let snap = ctx.global_snapshot();
    assert_eq!(snap.len(), 1, "the declaration is skipped, the param rides");
    assert_eq!(snap[0].0, "p");
    assert_eq!(snap[0].1, None);
    assert!(matches!(snap[0].2, Value::Str(ref s) if s == "cli"));
}

/// A context as a C host gets it when it only wants the global variables.
fn for_host<'a>(
    style: &'a Stylesheet,
    input: &'a Document,
    params: &[Param],
) -> TransformContext<'a> {
    let hooks = HostHooks::default();
    TransformContext::for_host(style, input, params, hooks, Globals::Keep).unwrap()
}

// The capi's STANDALONE global road KEEPS the context when a
// global FAILS: libxslt's `xsltEvalGlobalVariables` keeps the walk going past
// the failure (variables.c:1346-1356 — no `?`, `return(0)`) and keeps every
// computed value, flipping the state to STOPPED (:1173).
#[test]
fn the_retained_road_keeps_the_computed_globals_past_a_failure() {
    let style = compile(&sheet(
        r#"<xsl:variable name="g1" select="$nope"/>
<xsl:variable name="g2" select="7"/>
<xsl:template match="/"/>"#,
    ));
    let input = src("<r/>");
    // The retaining road answers Ok even with a failing global.
    let ctx = for_host(&style, &input, &[]);
    // The failing global stopped the walk (:1173) — the C's state.
    assert!(ctx.is_stopped());
    // The walk kept going (:1346-1356): the LATER global is computed and rides
    // the snapshot; the failed one does not (the C keeps its entry with
    // computed = 0, and a lookup of it answers NULL either way).
    let snap = ctx.global_snapshot();
    assert_eq!(snap.len(), 1);
    assert_eq!(snap[0].0, "g2");
    assert!(matches!(snap[0].2, Value::Number(n) if n == 7.0));
    // The NON-retaining road still propagates the same failure — the CLI road
    // is unchanged.
    assert!(TransformContext::new_with_params(&style, &input, &[]).is_err());
}

// The REDEFINITION arm on the STANDALONE road: a VARIABLE walked onto a
// hash entry of the SAME document. The C logs the pair, raises the state
// OK→ERROR and the walk CONTINUES with the winning declaration's value
// stored (variables.c:1320-1334); the standalone road keeps the context and
// flags the redefinition, the CLI road still rejects.
#[test]
fn the_standalone_road_keeps_past_a_redefinition_and_flags_it() {
    // variableerr12's shape — variable FIRST, param SECOND. The eval walk is
    // REVERSE document order (style->variables is PREPENDED,
    // variables.c:1419-1420), so the PARAM is walked FIRST and lands in the
    // hash; the VARIABLE is the flagged duplicate (it is a variable of the
    // hash entry's OWN document). The param WINS (first-wins).
    let style = compile(&sheet(
        r#"<xsl:variable name="v" select="'VAR'"/>
<xsl:param name="v" select="'PAR'"/>
<xsl:template match="/"/>"#,
    ));
    let input = src("<r/>");
    // The retaining road answers Ok even with the redefinition.
    let ctx = for_host(&style, &input, &[]);
    // The redefinition is flagged; no global failed, so the walk is NOT stopped.
    assert!(ctx.has_error());
    assert!(!ctx.is_stopped());
    // The param wins (LAST in document order), so the snapshot carries its value.
    let snap = ctx.global_snapshot();
    assert_eq!(snap.len(), 1);
    assert_eq!(snap[0].0, "v");
    assert!(matches!(snap[0].2, Value::Str(ref s) if s == "PAR"));
    // A run on the command line goes on too, and fails at its end.
    let ctx = TransformContext::new_with_params(&style, &input, &[]).unwrap();
    assert!(!ctx.is_stopped());
    assert!(matches!(
        run_params(
            &sheet(
                r#"<xsl:variable name="v" select="'VAR'"/><xsl:param name="v" select="'PAR'"/>
<xsl:template match="/"/>"#
            ),
            "<r/>",
            &[]
        ),
        Err(Error::Runtime(_))
    ));
}

// A param-then-variable pair is NOT a redefinition: the VARIABLE is walked
// FIRST (reverse order) and lands in the hash, and the PARAM duplicate is never
// flagged (variables.c:1320-1321 requires the duplicate to be a VARIABLE). The
// state stays OK and the variable's value wins (variableerr11's shape).
#[test]
fn a_param_then_variable_is_not_a_redefinition() {
    let style = compile(&sheet(
        r#"<xsl:param name="v" select="'PAR'"/>
<xsl:variable name="v" select="'VAR'"/>
<xsl:template match="/"/>"#,
    ));
    let input = src("<r/>");
    let ctx = for_host(&style, &input, &[]);
    assert!(!ctx.has_error());
    assert!(!ctx.is_stopped());
    // The variable wins (LAST in document order).
    let snap = ctx.global_snapshot();
    assert_eq!(snap.len(), 1);
    assert!(matches!(snap[0].2, Value::Str(ref s) if s == "VAR"));
    // The CLI road ACCEPTS it too (no rejection) — variableerr11 passes today.
    assert!(TransformContext::new_with_params(&style, &input, &[]).is_ok());
}

// A REDEFINITION and a FAILING global together: the C raises the state OK→ERROR
// during the hash fill (:1320-1334) and then STOPPED during the evaluation
// (:1173) — the LAST write decides, so the walk ends STOPPED. The standalone
// road keeps BOTH signals: the redefinition stays flagged and the walk stopped,
// and the capi flips STOPPED (its `is_stopped` arm runs first).
#[test]
fn a_redefinition_and_a_failing_global_both_fire() {
    let style = compile(&sheet(
        r#"<xsl:variable name="v" select="'VAR'"/>
<xsl:param name="v" select="'PAR'"/>
<xsl:variable name="g" select="$nope"/>
<xsl:template match="/"/>"#,
    ));
    let input = src("<r/>");
    let ctx = for_host(&style, &input, &[]);
    assert!(ctx.is_stopped());
    // The param still wins and is stored; the failing global is not.
    let snap = ctx.global_snapshot();
    assert_eq!(snap.len(), 1);
    assert_eq!(snap[0].0, "v");
    assert!(matches!(snap[0].2, Value::Str(ref s) if s == "PAR"));
}

#[test]
fn a_declared_variable_blocks_the_param() {
    // variables.c:1536-1550 — "do not overwrite variables with parameters
    // from the command line": a declared VARIABLE of the same key makes the
    // param pass store NOTHING, so the snapshot carries the variable.
    let style = compile(&sheet(
        r#"<xsl:variable name="v" select="'var'"/><xsl:template match="/"/>"#,
    ));
    let input = src("<r/>");
    let params = [Param::xpath("v", "'cli'")];
    let ctx = TransformContext::new_with_params(&style, &input, &params).unwrap();
    let snap = ctx.global_snapshot();
    assert_eq!(snap.len(), 1);
    assert_eq!(snap[0].0, "v");
    assert!(matches!(snap[0].2, Value::Str(ref s) if s == "var"));
}

#[test]
fn literal_and_namespaced_params_ride_the_snapshot() {
    // The LITERAL road (variables.c:1648-1650) stores the value UNCHANGED,
    // and `{urn:p}z` splits to (z, urn:p) (:1495-1506) — the same key the
    // `p:z` declaration would carry, so both params ride and the declared
    // `n` (no select → RTF "") is shadowed away.
    let style = compile(&sheet(r#"<xsl:param name="n"/><xsl:template match="/"/>"#));
    let input = src("<r/>");
    let params = [Param::literal("n", "raw"), Param::literal("{urn:p}z", "ns")];
    let ctx = TransformContext::new_with_params(&style, &input, &params).unwrap();
    let snap = ctx.global_snapshot();
    assert_eq!(snap.len(), 2);
    assert_eq!(snap[0].0, "n");
    assert!(matches!(snap[0].2, Value::Str(ref s) if s == "raw"));
    assert_eq!(snap[1].0, "z");
    assert_eq!(snap[1].1.as_deref(), Some("urn:p"));
    assert!(matches!(snap[1].2, Value::Str(ref s) if s == "ns"));
}

#[test]
fn a_repeated_param_keeps_the_first_value() {
    // variables.c:1527-1530/:1660-1665 — a repeated param logs and does NOT
    // overwrite (xmlHashAddEntry2 with update==0, hash.c:438-446), so the
    // FIRST value is the hash's entry.
    let style = compile(&sheet(r#"<xsl:param name="p"/><xsl:template match="/"/>"#));
    let input = src("<r/>");
    let params = [Param::literal("p", "first"), Param::literal("p", "second")];
    let ctx = TransformContext::new_with_params(&style, &input, &params).unwrap();
    let snap = ctx.global_snapshot();
    assert_eq!(snap.len(), 1);
    assert!(matches!(snap[0].2, Value::Str(ref s) if s == "first"));
}

// ------------------------------------------------------------------
// Chain-aware engine start — imported globals/keys become
// usable from principal templates (xsltEvalGlobalVariables chain walk,
// variables.c:1288-1339; xsltCountKeys, transform.c:5745-5752).
// ------------------------------------------------------------------

#[test]
fn imported_global_is_usable_from_a_principal_template() {
    // The import declares $g; the principal's template references it. Earlier, the principal-only
    // lookup failed ("has not been declared").
    let dir = attr_scratch("chain-global");
    std::fs::write(
        dir.join("inc.xsl"),
        sheet(r#"  <xsl:variable name="g" select="'from-import'"/>"#),
    )
    .unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["inc.xsl"],
            r#"  <xsl:template match="/"><out><xsl:value-of select="$g"/></out></xsl:template>"#,
        ),
    )
    .unwrap();
    let out = run_attr_scratch(&dir, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out>from-import</out>\n");
}

#[test]
fn imported_rtf_global_is_usable_from_a_principal_template() {
    // An imported global WITHOUT @select (RTF body) — eval_globals runs the
    // chain's RTF globals too (eval_global_body → eval_rtf).
    let dir = attr_scratch("chain-rtf-global");
    std::fs::write(
        dir.join("inc.xsl"),
        sheet(r#"  <xsl:variable name="g">rtf-value</xsl:variable>"#),
    )
    .unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["inc.xsl"],
            r#"  <xsl:template match="/"><out><xsl:value-of select="$g"/></out></xsl:template>"#,
        ),
    )
    .unwrap();
    let out = run_attr_scratch(&dir, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out>rtf-value</out>\n");
}

#[test]
fn principal_global_wins_over_an_import_same_name() {
    // bug-62 shape: FIRST-WINS by (name, ns_uri) — the principal is walked
    // first (variables.c:1288), so its declaration wins; no redefinition
    // error (every import is a distinct document).
    let dir = attr_scratch("chain-global-win");
    std::fs::write(
        dir.join("inc.xsl"),
        sheet(r#"  <xsl:variable name="g" select="'old-value'"/>"#),
    )
    .unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["inc.xsl"],
            r#"  <xsl:variable name="g" select="'the-value'"/>
  <xsl:template match="/"><out><xsl:value-of select="$g"/></out></xsl:template>"#,
        ),
    )
    .unwrap();
    let out = run_attr_scratch(&dir, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<out>the-value</out>\n");
}

#[test]
fn apply_imports_inside_a_global_variable_body_has_no_current_rule() {
    // Global variables are evaluated at transform start (eval_globals, transform.c:6026) BEFORE any
    // template rule runs, so currentTemplateRule is NULL and apply-imports errors. (oracle probed)
    let dir = attr_scratch("apply-imports-globalvar");
    std::fs::write(
        dir.join("inc.xsl"),
        sheet(r#"  <xsl:template match="a">IMPORTED</xsl:template>"#),
    )
    .unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        import_sheet(
            &["inc.xsl"],
            r#"  <xsl:variable name="v"><xsl:apply-imports/></xsl:variable>
  <xsl:template match="/"><out>done</out></xsl:template>"#,
        ),
    )
    .unwrap();
    assert!(run_attr_scratch(&dir, "<doc><a>b</a></doc>").is_err());
}

// --- Variables / params ------------------------------------------

#[test]
fn global_variable_resolves_in_select() {
    // A top-level xsl:variable is evaluated at transform start; a select
    // referencing it resolves through the global table.
    let xsl = sheet(
        r#"  <xsl:variable name="g" select="doc/a"/>
  <xsl:template match="/"><xsl:apply-templates select="$g"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc><a>x</a><b>y</b></doc>").unwrap();
    assert_eq!(text_of(&out), "x");
}

#[test]
fn global_param_resolves_in_select() {
    // A top-level xsl:param behaves like a global variable (its default is
    // evaluated at start; no user params ).
    let xsl = sheet(
        r#"  <xsl:param name="p" select="doc/a"/>
  <xsl:template match="/"><xsl:apply-templates select="$p"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc><a>x</a><b>y</b></doc>").unwrap();
    assert_eq!(text_of(&out), "x");
}

#[test]
fn local_variable_references_global() {
    let xsl = sheet(
        r#"  <xsl:variable name="g" select="doc/a"/>
  <xsl:template match="/">
    <xsl:variable name="v" select="$g"/>
    <xsl:apply-templates select="$v"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc><a>x</a><b>y</b></doc>").unwrap();
    assert_eq!(text_of(&out), "x");
}

#[test]
fn global_forward_reference_is_evaluated_on_demand() {
    // b references a declared LATER. libxslt evaluates globals in document
    // order, so b is evaluated first and triggers an on-demand evaluation
    // of a (xsltGlobalVariableLookup :1922-1928).
    let xsl = sheet(
        r#"  <xsl:variable name="b" select="$a"/>
  <xsl:variable name="a" select="doc/a"/>
  <xsl:template match="/"><xsl:apply-templates select="$b"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc><a>x</a></doc>").unwrap();
    assert_eq!(text_of(&out), "x");
}

#[test]
fn global_variable_with_empty_xsl_text_is_an_empty_string() {
    // The move leaves the variable body empty → "" (the empty-RTF decision
    // reads the POST-move children).
    let xsl = sheet(
        r#"  <xsl:variable name="v"><xsl:text/></xsl:variable>
  <xsl:template match="/"><xsl:value-of select="$v"/></xsl:template>"#,
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(text_of(&out), "");
}

#[test]
fn global_variable_with_xsl_text_content_is_rtf() {
    // Non-empty body after the move → result tree fragment: the
    // moved text runs into the fragment at transform start (variables.c:
    // 1191-1247), and $v casts like the fragment node-set.
    let xsl = sheet(
        r#"  <xsl:variable name="v"><xsl:text>hi</xsl:text></xsl:variable>
  <xsl:template match="/"><xsl:value-of select="$v"/></xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "hi");
}

#[test]
fn global_rtf_without_content_is_the_empty_string() {
    // :1192-1193 — elem->tree == NULL → xmlXPathNewCString(""), NOT a
    // fragment (so an empty declaration casts as "" everywhere).
    let xsl = sheet(
        r#"<xsl:variable name="v"/>
<xsl:template match="/"><xsl:value-of select="'['"/><xsl:value-of select="$v"/><xsl:value-of select="']'"/></xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "[]");
}

#[test]
fn global_rtf_number_and_boolean_casts() {
    // The fragment value routes through the node-set casts.
    let xsl = sheet(
        r#"<xsl:variable name="v">42</xsl:variable>
<xsl:template match="/"><xsl:value-of select="$v div 2"/>|<xsl:value-of select="boolean($v)"/></xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "21|true");
}

#[test]
fn global_rtf_body_runs_with_the_document_node_as_context() {
    // :1222 — xsltApplyOneTemplate(ctxt, ctxt->node, ...) with ctxt->node =
    // the input DOCUMENT node (transform.c:6001), so the body's selects are
    // rooted at the document: `doc/a` finds the element.
    let xsl = sheet(
        r#"<xsl:variable name="v"><xsl:value-of select="doc/a"/></xsl:variable>
<xsl:template match="/"><xsl:value-of select="$v"/></xsl:template>"#,
    );
    assert_eq!(
        text_of(&run(&xsl, "<doc><a>inner</a></doc>").unwrap()),
        "inner"
    );
}

#[test]
fn global_rtf_body_gets_no_inherited_namespaces() {
    // templ == NULL (:1222) → the inheritedNs block (transform.c:2923) never
    // fires, so a first-level literal result element carries NO stylesheet
    // declarations. Contrast with the template path, where
    // the same LRE does inherit them.
    let xsl = sheet_ns(
        r#"<xsl:variable name="v"><a>text</a></xsl:variable>
<xsl:template match="/"><xsl:copy-of select="$v"/></xsl:template>"#,
        " xmlns:q=\"urn:q\"",
    );
    // copy-of is separate — check the fragment tree directly instead.
    let style = compile(&xsl);
    let doc = src("<doc/>");
    let ctx = TransformContext::new(&style, &doc).unwrap();
    let frags = ctx.fragments.borrow();
    let frag = &frags[0];
    let kids = frag.children(frag.root());
    let copied = kids[0];
    assert_eq!(frag.get(copied).name, "a");
    assert!(
        frag.namespace_declarations(copied).is_empty(),
        "no declarations expected on a fragment LRE"
    );
}

#[test]
fn global_rtf_body_sees_earlier_globals() {
    // eval_globals pushes each slot as it is computed, so an RTF body's
    // references resolve against the globals declared BEFORE it.
    let xsl = sheet(
        r#"<xsl:variable name="g" select="'in'"/>
<xsl:variable name="v"><xsl:value-of select="$g"/></xsl:variable>
<xsl:template match="/"><xsl:value-of select="$v"/></xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "in");
}

#[test]
fn select_global_sees_an_earlier_rtf_global() {
    // The reverse direction: the RTF is computed first and its value is
    // stored into GlobalEval.values, so a LATER select's on-demand lookup
    // finds it.
    let xsl = sheet(
        r#"<xsl:variable name="v">hi</xsl:variable>
<xsl:variable name="w" select="concat($v, '!')"/>
<xsl:template match="/"><xsl:value-of select="$w"/></xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "hi!");
}

#[test]
fn forward_reference_to_an_rtf_global_is_evaluated_on_demand() {
    // B (select) forward-references a
    // (RTF). libxslt evaluates a on demand from xsltGlobalVariableLookup
    // (variables.c:1928), so b = the string-value of a's RTF ("rtf"). The
    // interior-mutable engine lets the &self resolver run a's sequence
    // constructor (eval_rtf) even though a is evaluated later in document
    // order.
    let xsl = sheet(
        r#"<xsl:variable name="b" select="$a"/>
<xsl:variable name="a">rtf</xsl:variable>
<xsl:template match="/"><xsl:value-of select="$b"/></xsl:template>"#,
    );
    assert_eq!(text_of(&run(&xsl, "<doc/>").unwrap()), "rtf");
}

#[test]
fn build_global_chain_dedups_same_document_to_one_entry() {
    // A same-document duplicate REPLACES the earlier entry IN PLACE
    // (the chain length counts DISTINCT (name, ns_uri)), and the survivor is
    // the LAST declaration — its node is the second xsl:param, not the first.
    let xsl = sheet(
        r#"<xsl:param name="a" select="'1'"/>
<xsl:param name="a" select="'3'"/>
<xsl:template match="/"/> "#,
    );
    let style = compile(&xsl);
    let chain = style.import_chain();
    let gchain = build_global_chain(&chain);
    assert_eq!(gchain.len(), 1);
    assert_eq!(gchain[0].1.node, style.globals[1].node);
}

#[test]
fn include_globals_are_spliced_at_the_include_position() {
    // probe s1: the principal declares `a` BEFORE the include and
    // the include declares it too. libxslt parses the included root through
    // the PARENT style (imports.c:265), so the include's declaration
    // registers AT the include element's position and — `xsltRegisterGlobalVariable`
    // PREPENDS (variables.c:1419-1420) — is the LAST one the eval walk
    // reaches, so the INCLUDE's value wins. Appending the include's globals
    // at the END made the principal win instead.
    let dir = include_dir(
        "m226e-splice",
        r#"<xsl:param name="a" select="'P_BEFORE'"/>
<xsl:include href="inc.xsl"/>
<xsl:template match="/"><out><xsl:value-of select="$a"/></out></xsl:template>"#,
        &[("inc.xsl", r#"<xsl:param name="a" select="'INC'"/>"#)],
    );
    let style = compile_chain_dir(&dir);
    // The merged list is in DOCUMENT order: the principal's own first, the
    // include's at its `xsl:include` position — here the same thing, so the
    // order alone does not decide; the next assertion does.
    assert_eq!(
        global_shapes(&style),
        vec![
            ("a".to_string(), None),
            ("a".to_string(), Some("inc.xsl".to_string()))
        ]
    );
    let gc = build_global_chain(&style.import_chain());
    assert_eq!(gc.len(), 1);
    // The survivor is the INCLUDE's declaration (its node, not the
    // principal's) and carries that file's URL as owner.
    assert_eq!(gc[0].1.node, style.globals[1].node);
    assert!(matches!(gc[0].0, DeclOwner::Url(_)));
    assert_eq!(text_of(&run_attr_scratch(&dir, "<page/>").unwrap()), "INC");
}

#[test]
fn nested_include_globals_interleave_at_their_position() {
    // probe s6: P_BEFORE / INC1 / INC2 -> the nested file's
    // declaration is registered LAST, so it wins. The fold recurses into
    // `inc.includes` at each `xsl:include` entry's position.
    let dir = include_dir(
        "m226e-nested",
        r#"<xsl:param name="a" select="'P_BEFORE'"/>
<xsl:include href="inc.xsl"/>
<xsl:template match="/"><out><xsl:value-of select="$a"/></out></xsl:template>"#,
        &[
            (
                "inc.xsl",
                r#"<xsl:param name="a" select="'INC1'"/>
<xsl:include href="inc2.xsl"/>"#,
            ),
            ("inc2.xsl", r#"<xsl:param name="a" select="'INC2'"/>"#),
        ],
    );
    let style = compile_chain_dir(&dir);
    assert_eq!(
        global_shapes(&style),
        vec![
            ("a".to_string(), None),
            ("a".to_string(), Some("inc.xsl".to_string())),
            ("a".to_string(), Some("inc2.xsl".to_string())),
        ]
    );
    let gc = build_global_chain(&style.import_chain());
    assert_eq!(gc.len(), 1);
    assert_eq!(gc[0].1.node, style.globals[2].node);
    assert_eq!(text_of(&run_attr_scratch(&dir, "<page/>").unwrap()), "INC2");
}

#[test]
fn global_rtf_body_reaches_apply_templates() {
    // The body's instructions are dispatched by the sequence constructor,
    // so apply-templates inside a global RTF body copies into the fragment.
    let xsl = sheet(
        r#"<xsl:variable name="v"><xsl:apply-templates select="doc/a"/></xsl:variable>
<xsl:template match="/"><xsl:value-of select="$v"/></xsl:template>"#,
    );
    assert_eq!(
        text_of(&run(&xsl, "<doc><a>inner</a></doc>").unwrap()),
        "inner"
    );
}

#[test]
fn current_in_a_global_variable_sees_the_document_node() {
    // variables.c:1128 — initialContextNode is the input document node, so
    // name(current()) is "" and the ROOT branch never fires.
    let xsl = sheet(
        r#"<xsl:variable name="v" select="name(current())"/>
  <xsl:template match="/"><out><xsl:if test="$v=''">DOC</xsl:if><xsl:if test="$v='root'">ROOT</xsl:if></out></xsl:template>"#,
    );
    let out = run(&xsl, "<root/>").unwrap();
    assert_eq!(text_of(&out), "DOC");
}

#[test]
fn a_global_select_sees_the_instructions_xml_base() {
    // variables.c:1106-1108 — a global's select runs with `ctxt->inst` = the
    // `<xsl:param>` element, so its ancestor chain carries the base.
    let body = r#"<xsl:param name="p" select="document('data.xml')"/>
<xsl:template match="/"><xsl:copy-of select="$p"/></xsl:template>"#;
    assert_eq!(
        doc_base_run("m214e-global", " xml:base=\"sub/\"", body),
        "<data>SUB</data>\n"
    );
}

#[test]
fn a_rejected_later_global_body_runs() {
    // The witness `a_message_in_a_later_global_beats_an_earlier_rejection` lost: a non-terminating
    // message is no longer in the reported text. This pins the same rule through a SECOND
    // REJECTION, which IS logged: if a rejected global stopped the walk (CHECK_STOPPED tests
    // STOPPED, not ERROR — xsltInternals.h:1811), only `da ta1.xml` would be there. The judge
    // prints both rows in walk order.
    let body = concat!(
        r#"<xsl:variable name="g0" select="document('da ta1.xml')"/>"#,
        r#"<xsl:variable name="g1" select="document('da ta2.xml')"/>"#,
        r#"<xsl:template match="/"><out/></xsl:template>"#,
    );
    let msg = err_3("b1-global-2", body);
    assert!(msg.contains("da ta1.xml"), "got {msg}");
    assert!(
        msg.contains("da ta2.xml"),
        "g1's select must have run, got {msg}"
    );
}

#[test]
fn a_global_in_an_import_resolves_against_the_import_url() {
    // probe G1: variables.c:1105-1108 pins `ctxt->inst =
    // comp->inst` — the DECLARING node — so an imported global's
    // `document()` resolves in the import's URL (`sub/data.xml` = SUB).
    // Before the fix the global ran at engine start with `inst_owner` =
    // `Chain(0)` (or on demand under the CALLER's style) and we loaded TOP.
    assert_eq!(
        import_doc_base(
            "m214e3-g",
            &[
                ("style.xsl", PRINC_GLOBAL_R),
                ("sub/import.xsl", IMP_GLOBAL)
            ]
        ),
        "<r>SUB</r>\n"
    );
}

#[test]
fn a_nested_imports_global_resolves_against_its_own_url() {
    // probe G3: the GRANDCHILD declares the global, so its url (`sub/deep/`)
    // is the base → `sub/deep/data.xml` (DEEP). The chain position must be
    // 2, not the principal's 0 and not the middle import's 1.
    assert_eq!(
        import_doc_base(
            "m214e3-gn",
            &[
                ("style.xsl", PRINC_GLOBAL_R),
                ("sub/import.xsl", ""),
                ("sub/deep/import2.xsl", IMP_GLOBAL),
            ]
        ),
        "<r>DEEP</r>\n"
    );
}

#[test]
fn an_imported_rtf_global_resolves_against_the_import_url() {
    // The RTF branch does NOT set `ctxt->inst` in the C (variables.c:1191),
    // but its sequence-constructor loop does (transform.c:2399) and every
    // node there belongs to the DECLARING style. This code therefore pins
    // `inst_owner` around BOTH branches of `eval_global_body`.
    assert_eq!(
        import_doc_base(
            "m214e3-grtf",
            &[
                ("style.xsl", PRINC_GLOBAL_COPY),
                ("sub/import.xsl", IMP_GLOBAL_RTF)
            ]
        ),
        "<data>SUB</data>\n"
    );
}

#[test]
fn a_global_and_a_key_record_their_declaring_chain_position() {
    // `compile_instructions` walks the chain WITH the
    // index and `build_global_chain` carries it, so both artifacts name the
    // style that declared them. The principal's stay at 0.
    let dir = import_chain_dir(
        "m214e3-pos",
        &[
            ("style.xsl", "<xsl:key name='pk' match='page' use='@n'/>"),
            (
                "sub/import.xsl",
                concat!(
                    "<xsl:key name='ik' match='page' use='@n'/>",
                    r#"<xsl:variable name="ig" select="1"/>"#,
                ),
            ),
        ],
    );
    let style = compile_chain_dir(&dir);
    let sets = compile_instructions(&style).unwrap();
    assert_eq!(sets.keys.len(), 2);
    assert_eq!(sets.keys[0].owner, DeclOwner::Chain(0));
    assert_eq!(sets.keys[1].owner, DeclOwner::Chain(1));
    let gc = build_global_chain(&style.import_chain());
    assert_eq!(gc.len(), 1);
    assert_eq!(gc[0].0, DeclOwner::Chain(1));
    assert_eq!(gc[0].1.name, "ig");
}

#[test]
fn an_included_global_resolves_against_the_include_url() {
    // probe I1: imports.c:252-269 parses the included root with
    // `style->doc = include->doc` installed, so `comp->inst` is a node of
    // the INCLUDED document and `document('data.xml')` resolves against
    // `sub/inc.xsl` → `sub/data.xml` (SUB). Before the fix the global kept
    // chain position 0 and we loaded `data.xml` (TOP).
    assert_eq!(
        include_case(
            "m214e4-g",
            &format!("  <xsl:include href=\"sub/inc.xsl\"/>\n  {PRINC_GLOBAL_R}"),
            "sub/inc.xsl",
            INC_GLOBAL
        ),
        "<r>SUB</r>\n"
    );
}

#[test]
fn an_included_global_under_an_xml_base_walks_the_included_document() {
    // probe I3: the include's ROOT carries `xml:base="sub/"`, so the walk
    // finds it and combines it with the INCLUDED file's URL →
    // `sub/sub/data.xml`. Before the fix we combined it with the principal's
    // URL and loaded `sub/data.xml` (SUB).
    //
    // The probe used to observe the resolution through the transform
    // FAILING (a missing load), which is no longer a signal: a failed load is
    // now libxml2's I/O warning and an EMPTY node-set (functions.c:140-144), so
    // the run succeeds either way. `sub/sub/data.xml` therefore EXISTS here
    // with its own value, and the assertion names the file that was really
    // opened — SUBSUB, not SUB and not TOP.
    let dir = attr_scratch("m214e4-i3");
    std::fs::write(dir.join("data.xml"), TOP_DOC).unwrap();
    std::fs::create_dir_all(dir.join("sub").join("sub")).unwrap();
    std::fs::write(dir.join("sub").join("data.xml"), SUB_DOC).unwrap();
    std::fs::write(dir.join("sub").join("sub").join("data.xml"), SUBSUB_DOC).unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        format!(
            "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" \
                 xmlns:xsl=\"{XSLT}\">\n  <xsl:include href=\"sub/inc.xsl\"/>\n  \
                 {PRINC_GLOBAL_R}\n</xsl:stylesheet>\n"
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("sub").join("inc.xsl"),
        format!(
            "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" \
                 xml:base=\"sub/\" xmlns:xsl=\"{XSLT}\">\n{INC_GLOBAL}\n\
                 </xsl:stylesheet>\n"
        ),
    )
    .unwrap();
    assert_eq!(
        ser(&run_attr_scratch(&dir, "<page/>").unwrap()),
        "<r>SUBSUB</r>\n"
    );
}

#[test]
fn an_included_global_key_and_template_record_the_include_url() {
    // the fold stamps every artifact of an included file
    // with that file's URL, while the principal's own stay `None` and
    // resolve through the chain position.
    let dir = attr_scratch("m214e4-pos");
    std::fs::write(dir.join("data.xml"), TOP_DOC).unwrap();
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub").join("data.xml"), SUB_DOC).unwrap();
    std::fs::write(
        dir.join("style.xsl"),
        format!(
            "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" \
                 xmlns:xsl=\"{XSLT}\">\n  <xsl:include href=\"sub/inc.xsl\"/>\n  \
                 <xsl:template match=\"page\"/>\n</xsl:stylesheet>\n"
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("sub").join("inc.xsl"),
        format!(
            "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" \
                 xmlns:xsl=\"{XSLT}\">\n{INC_GLOBAL}\n{INC_KEY}\n\
                 <xsl:template match=\"other\"/>\n</xsl:stylesheet>\n"
        ),
    )
    .unwrap();
    let style = compile_chain_dir(&dir);
    let sets = compile_instructions(&style).unwrap();
    assert_eq!(sets.keys.len(), 1);
    match &sets.keys[0].owner {
        DeclOwner::Url(u) => assert!(u.ends_with("inc.xsl"), "{u}"),
        other => panic!("expected the include's URL, got {other:?}"),
    }
    let gc = build_global_chain(&style.import_chain());
    assert_eq!(gc.len(), 1);
    match &gc[0].0 {
        DeclOwner::Url(u) => assert!(u.ends_with("inc.xsl"), "{u}"),
        other => panic!("expected the include's URL, got {other:?}"),
    }
    // The principal's own template keeps `None`; the included one carries the
    // include's URL. Registration follows the MERGED document
    // order, and the `xsl:include` element comes FIRST here, so the included
    // template is registered first.
    assert_eq!(style.registry.templates.len(), 2);
    let u = style.registry.templates[0]
        .owner_url
        .as_deref()
        .expect("the included template carries its file's URL");
    assert!(u.ends_with("inc.xsl"), "{u}");
    assert!(style.registry.templates[1].owner_url.is_none());
}

#[test]
fn url_owners_compare_by_content_not_by_allocation() {
    // `check_global_redefinitions` compares owners with `==` to decide
    // whether two declarations live in the SAME document — and every
    // `decl_owner` call allocates its OWN Arc, so two globals of the SAME
    // included file carry different allocations of one URL. The comparison
    // must be by CONTENT (`Arc<str>` compares the str it points to), or an
    // included variable redeclaring another would slip through the check.
    let a = DeclOwner::Url(Arc::from("sub/inc.xsl"));
    let b = DeclOwner::Url("sub/inc.xsl".to_string().into());
    assert_eq!(a, b);
    assert_ne!(a, DeclOwner::Url(Arc::from("sub/other.xsl")));
    assert_ne!(a, DeclOwner::Chain(0));
}

#[test]
fn the_xml_prefix_still_answers_without_a_scope() {
    // The ONE exception, and it sits BEFORE the namespace list
    // (xpath.c:4011-4012): the lowercase "xml" prefix resolves with no scope
    // installed too. No key is registered in the XML namespace, so the run
    // SUCCEEDS with an empty node-set — the special case must not be lost
    // when the gathered-table fallback goes away.
    let style = compile(KEY_PARAM_SHEET);
    let mut doc = src("<doc><a v=\"x\"/></doc>");
    let params = [Param::xpath("v", "key('xml:k','x')")];
    let out = apply_stylesheet(&style, &mut doc, &params)
        .expect("the xml prefix resolves, so the run must succeed");
    assert_eq!(text_of(&out), "[]", "an unknown key is an empty node-set");
}

#[test]
fn an_imported_styles_global_variable_resolves_at_its_own_declaration() {
    // The GLOBAL-variable site builds its [`Evaluator`] inside
    // `with_ns_scope(def.node)`, so a prefix declared on the imported
    // `<xsl:variable>` element itself answers (keys.c-style
    // `xmlGetNsList(inst)`). The principal gathers no `my` (an IMPORT's
    // declarations are never folded in), so before the wiring the
    // select was unbound.
    let dir = attr_scratch("m217c2a-global");
    std::fs::write(
            dir.join("inner.xsl"),
            format!(
                "<?xml version=\"1.0\"?>\n<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"{XSLT}\">\n  <xsl:variable name=\"v\" select=\"my:item\" xmlns:my=\"urn:my\"/>\n  <xsl:template match=\"*\"><out><xsl:value-of select=\"$v\"/></out></xsl:template>\n</xsl:stylesheet>\n"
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
    let out = run_attr_scratch(&dir, "<item xmlns=\"urn:my\">T</item>").unwrap();
    assert_eq!(text_of(&out), "T");
}

/// Probe r37 — an included GLOBAL's body is walked in that file too, so its
/// payload names the included file (this code splices the declaration into the
/// principal's `globals`, but this code stamps `owner_url`).
#[test]
fn engine_start_names_an_included_global_body_file() {
    let dir = doc_scratch(
        "m216cz3bf25-glob",
        &[
            (
                "inc.xsl",
                r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:variable name="v"><o><xsl:value-of select="1+"/></o></xsl:variable>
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

// The capi's RTF global road reads the container through this accessor —
// libxslt's counterpart is xsltCreateRVT (variables.c:65-102): one
// xmlNewDoc(NULL) per RTF, registered in the persistRVT chain (:1208) and
// freed at context teardown (transform.c:757).
#[test]
fn fragment_document_answers_the_rtf_container() {
    let style = compile(&sheet(
        r#"<xsl:variable name="t">42</xsl:variable>
<xsl:template match="/"/>"#,
    ));
    let input = src("<r/>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    let snap = ctx.global_snapshot();
    assert_eq!(snap.len(), 1);
    let id = match &snap[0].2 {
        Value::Rtf(nodes) => nodes[0].doc,
        _ => panic!("the RTF global must be a fragment"),
    };
    let frag = ctx.fragment_document(id).expect("the fragment must answer");
    // The body's result: one text node "42".
    let kids = frag.children(frag.root());
    assert_eq!(kids.len(), 1);
    assert_eq!(frag.get(kids[0]).value.as_deref(), Some("42"));
    // The input and an unregistered id answer None — the capi asks for ids
    // it may not carry, so this road does not panic like `doc_root`.
    assert!(ctx.fragment_document(PRIMARY_DOC).is_none());
    assert!(ctx.fragment_document(99).is_none());
}
