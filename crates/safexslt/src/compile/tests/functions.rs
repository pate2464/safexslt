//! Tests: functions.

use super::*;

#[test]
fn func_content_walk_is_raw_on_undeclared_body() {
    // functions.c:538-543 walks `inst->children` RAW. Without
    // extension-element-prefixes the body keeps its leading blank text
    // (the foreign-skip applies), so the walk stops at the text: nargs=0,
    // content = the text node. With the prefix declared, preprocessing
    // cleans the body and the params count (pinned by
    // func_function_definitions_are_collected: nargs=2).
    //
    // The params func is now the SECOND definition — the FIRST function's body is placement-checked
    // (its `xsl:param` would be rejected: the judge answers "element param only allowed within a
    // template, variable or param", rc 5), while the trivial first function REGISTERS
    // (functions.c:560) and exempts the second's body. The undeclared-body shape below is
    // unchanged, so the raw content walk is still what this pins.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions" xmlns:f="f.uri">
  <func:function name="f:zero"><func:result>0</func:result></func:function>
  <func:function name="f:total">
    <xsl:param name="n" select="0"/>
    <func:result select="$n"/>
  </func:function>
  <xsl:template match="/"><o/></xsl:template>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    assert_eq!(s.func_defs.len(), 2);
    let d = &s.func_defs[1];
    assert_eq!(d.nargs, 0);
    let content = d.content.expect("content is the leading text node");
    assert_eq!(s.doc.get(content).kind, NodeKind::Text);
}

#[test]
fn first_func_body_is_placement_checked() {
    // The registration at functions.c:560 happens AFTER the body walk at
    // :528, so the FIRST gated function's body meets the check with an
    // empty escape: every checked instruction is rejected. Probe `fif`:
    // the judge answers the pair, rc 5.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:func="http://exslt.org/functions">
<func:function name="func:a">
  <xsl:if test="a"><func:result>1</func:result></xsl:if>
  <func:result>2</func:result>
</func:function>
<xsl:template match="/"><r/></xsl:template>
</xsl:stylesheet>
"#;
    let m = compile_msg(xsl);
    assert!(
        m.contains("line 4 element if")
            && m.contains("element if only allowed within a template, variable or param"),
        "{m}"
    );
}

#[test]
fn second_func_body_escapes_after_the_first_registers() {
    // The first registration puts the functions URI into `extInfos`
    // (:560), so a LATER function's body exempts every instruction
    // (preproc.c:141-144 — the ancestor func element's href is looked up
    // in extInfos). Probe `two`: the judge compiles it.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:func="http://exslt.org/functions">
<func:function name="func:a"><func:result>1</func:result></func:function>
<func:function name="func:b">
  <xsl:if test="a"><func:result>2</func:result></xsl:if>
  <func:result>3</func:result>
</func:function>
<xsl:template match="/"><r/></xsl:template>
</xsl:stylesheet>
"#;
    let s = compile(xsl).unwrap();
    assert_eq!(s.func_defs.len(), 2);
}

#[test]
fn placement_pair_precedes_the_same_numbers_payload() {
    // The dispatch order (preproc.c:2263-2265): the placement check runs BEFORE xsltNumberComp, so
    // for one offending xsl:number the placement pair precedes its pattern payload — and a template
    // pair EARLIER in the document precedes both. Probe `f`: the judge answers template pair,
    // placement pair, then raw+number pair.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:func="http://exslt.org/functions">
<xsl:template match="a[">
  <r/>
</xsl:template>
<func:function name="func:total">
  <xsl:number count="c["/>
  <func:result>1</func:result>
</func:function>
</xsl:stylesheet>
"#;
    let m = compile_msg(xsl);
    let at = |needle: &str| {
        m.find(needle)
            .unwrap_or_else(|| panic!("{needle:?} missing from:\n{m}"))
    };
    assert!(at("failed to compile 'a['") < at("element number only allowed within"));
    assert!(at("element number only allowed within") < at("failed to compile 'c['"));
}

#[test]
fn gated_out_func_neither_walks_nor_registers() {
    // The gate failures (functions.c:509-525) are non-fatal early returns
    // BEFORE the body walk (:528): a colon-less first function is skipped
    // entirely, so it never registers and the SECOND function's body is
    // still placement-checked. Probe `nongate`: the judge answers the
    // second function's pair (line 9 there; line 7 in this layout).
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xmlns:func="http://exslt.org/functions">
<func:function name="nocolon">
  <xsl:if test="a"><func:result>1</func:result></xsl:if>
</func:function>
<func:function name="func:b">
  <xsl:if test="a"><func:result>2</func:result></xsl:if>
</func:function>
<xsl:template match="/"><r/></xsl:template>
</xsl:stylesheet>
"#;
    let m = compile_msg(xsl);
    assert!(
        m.contains("line 7 element if")
            && m.contains("element if only allowed within a template, variable or param"),
        "{m}"
    );
    assert!(
        !m.contains("line 4 element if"),
        "the gated-out function's body is never walked: {m}"
    );
}

#[test]
fn func_function_with_a_bad_name_is_ignored_not_fatal() {
    // functions.c:509-515 — "func:function: not a QName" is an
    // `xsltGenericError` with NO `style->errors++`, so the load SUCCEEDS
    // and the definition is simply never registered. `xmlSplitQName2`
    // (tree.c:229-240) rejects a colon-less value, a leading colon and a
    // trailing one.
    for bad in ["total", ":total", "f:", ""] {
        let xsl = format!(
            r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  xmlns:f="f.uri"
  extension-element-prefixes="func">
  <func:function name="{bad}"/>
</xsl:stylesheet>"#
        );
        let s = compile(&xsl).unwrap();
        assert!(s.func_defs.is_empty(), "'{bad}' must not register");
    }
}

#[test]
fn duplicate_func_function_is_fatal() {
    // functions.c:570-576 — `xmlHashAddEntry2` refuses a duplicate
    // (`ns->href`, local name) → `xsltTransformError` + `style->errors++`
    // → the stylesheet load FAILS. This is the ONLY fatal check here.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  xmlns:f="f.uri"
  extension-element-prefixes="func">
  <func:function name="f:total"/>
  <func:function name="f:total"/>
</xsl:stylesheet>"#;
    assert!(compile(xsl).is_err());
}

#[test]
fn func_defs_need_the_module_registered() {
    // xslt.c:6202-6205 — a `func:function` top-level definition fires only when
    // the host registered the functions module (`exsltFuncRegister`,
    // functions.c:830-832 registers `function` in the top-level table). A hook
    // that answers false leaves the definitions OUT — a call to them then fails
    // as an unknown function; one that answers true registers them. NO hook (the
    // CLI, library callers) keeps every name on, as `exsltRegisterAll` leaves them.
    let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:func="http://exslt.org/functions"
  xmlns:f="f.uri"
  extension-element-prefixes="func">
  <func:function name="f:sq"><func:result>0</func:result></func:function>
  <xsl:template match="/"><o/></xsl:template>
</xsl:stylesheet>"#;
    let off: crate::runtime::ExtRegHook = std::sync::Arc::new(|_n: &str, _u: &str| false);
    let doc = crate::parse::parse_at(
        xsl.as_bytes(),
        Some("style.xsl"),
        crate::parse::XSLT_PARSE_OPTIONS,
    )
    .unwrap();
    let s = crate::compile::Stylesheet::compile_at_with_diags(
        doc,
        Some("style.xsl"),
        &mut Vec::new(),
        None,
        Some(off),
    )
    .unwrap();
    assert!(
        s.func_defs.is_empty(),
        "an unregistered module registers no func:function"
    );

    let on: crate::runtime::ExtRegHook = std::sync::Arc::new(|_n: &str, _u: &str| true);
    let doc = crate::parse::parse_at(
        xsl.as_bytes(),
        Some("style.xsl"),
        crate::parse::XSLT_PARSE_OPTIONS,
    )
    .unwrap();
    let s = crate::compile::Stylesheet::compile_at_with_diags(
        doc,
        Some("style.xsl"),
        &mut Vec::new(),
        None,
        Some(on),
    )
    .unwrap();
    assert_eq!(
        s.func_defs.len(),
        1,
        "a registered module registers the definition"
    );
}

/// A bad `xsl:number` inside a `func:function` body: `exsltFuncFunctionComp` runs
/// `xsltParseTemplateContent` (functions.c:528) during the top-level walk, so the pair is written
/// too : template pair (line 3) FIRST, func body's number pair (line 7) SECOND. (The judge ALSO
/// prints the placement message `element number only allowed within a template, variable or param`
/// between them — `xsltCheckInstructionElement`, a gap (not ported); this test covers the payload
/// half only.)
#[test]
fn a_bad_count_in_a_func_body_records_both_pairs() {
    let dir = scratch("m216cz3be4zb-func");
    write_xsl(
        &dir,
        "style.xsl",
        concat!(
            "<?xml version=\"1.0\"?>\n",
            "<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xmlns:func=\"http://exslt.org/functions\">\n",
            "<xsl:template match=\"a[\">\n",
            "  <r/>\n",
            "</xsl:template>\n",
            "<func:function name=\"func:total\">\n",
            "  <xsl:number count=\"c[\"/>\n",
            "  <func:result>1</func:result>\n",
            "</func:function>\n",
            "</xsl:stylesheet>\n",
        ),
    );
    let err = compile_err(&dir);
    let at = |needle: &str| {
        err.find(needle)
            .unwrap_or_else(|| panic!("{needle:?} missing from:\n{err}"))
    };
    assert!(at("line 3 element template") < at("failed to compile 'a['"));
    assert!(at("failed to compile 'a['") < at("line 7 element number"));
    assert!(at("line 7 element number") < at("failed to compile 'c['"));
}
