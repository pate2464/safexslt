//! Tests: numbering.

use super::*;

// ------------------------------------------------------------------
// xsl:number — end-to-end (compile in TransformContext::new, runtime via apply_stylesheet; probe
// data: our probes).
// ------------------------------------------------------------------

#[test]
fn number_value_and_static_format() {
    let xsl = sheet(
        r#"<xsl:template match="/"><r><xsl:number value="7" format="1. "/></r></xsl:template>"#,
    );
    let out = run(&xsl, "<r/>").unwrap();
    assert_eq!(text_of(&out), "7. ");
}

#[test]
fn number_value_edges() {
    // Negative → 0 (clamped); garbage → NaN; separator WITHOUT a size →
    // grouping inactive (the preproc.c:1494-1496 quirk).
    let xsl = sheet(
        r#"<xsl:template match="/"><r><xsl:number value="-1"/><t>|</t><xsl:number value="number('abc')"/><t>|</t><xsl:number value="7" grouping-separator="."/></r></xsl:template>"#,
    );
    let out = run(&xsl, "<r/>").unwrap();
    assert_eq!(text_of(&out), "0|NaN|7");
}

#[test]
fn number_grouping_needs_both_attributes() {
    let xsl = sheet(
        r#"<xsl:template match="/"><r><xsl:number value="1234567" grouping-separator="."/><t>.</t><xsl:number value="1234567" grouping-separator="." grouping-size="3"/></r></xsl:template>"#,
    );
    let out = run(&xsl, "<r/>").unwrap();
    assert_eq!(text_of(&out), "1234567.1.234.567");
}

#[test]
fn number_level_single_default() {
    // No @value, no @level → the compile-time default "single"
    // (preproc.c:1500-1505); flat siblings → positions (test-7.7-2).
    let xsl = sheet(r#"<xsl:template match="a"><p><xsl:number/></p></xsl:template>"#);
    let out = run(&xsl, "<r><a/><a/></r>").unwrap();
    assert_eq!(text_of(&out), "12");
}

#[test]
fn number_level_multiple_flat() {
    // Ancestor-or-self walk: flat siblings each contribute one entry
    // (1 + preceding matches) → "1", "2", "3".
    let xsl =
        sheet(r#"<xsl:template match="a"><p><xsl:number level="multiple"/></p></xsl:template>"#);
    let out = run(&xsl, "<r><a/><a/><a/></r>").unwrap();
    assert_eq!(text_of(&out), "123");
}

#[test]
fn number_level_multiple_nested() {
    // Nested a's: the outer numbers 1, the inner ones 1.1 / 1.2 (two
    // matching ancestors → the innermost-first array, reversed).
    let xsl = sheet(
        r#"<xsl:template match="a"><p><xsl:number level="multiple"/></p><xsl:apply-templates/></xsl:template>"#,
    );
    let out = run(&xsl, "<r><a><a/><a/></a></r>").unwrap();
    assert_eq!(text_of(&out), "11.11.2");
}

#[test]
fn number_level_any_counts_backward() {
    let xsl = sheet(r#"<xsl:template match="a"><p><xsl:number level="any"/></p></xsl:template>"#);
    let out = run(&xsl, "<r><a/><b/><a/></r>").unwrap();
    assert_eq!(text_of(&out), "12");
}

#[test]
fn number_level_any_zero_when_nothing_matches() {
    // GetAnyLevel ALWAYS returns exactly one amount — 0 here → "0"
    // (probe any-zero; numbers.c:667).
    let xsl = sheet(
        r#"<xsl:template match="a"><p><xsl:number level="any" count="zzz"/></p></xsl:template>"#,
    );
    let out = run(&xsl, "<r><a/></r>").unwrap();
    assert_eq!(text_of(&out), "0");
}

#[test]
fn number_from_breaks_before_counting() {
    // count="a|r" matches r too; from="r" stops the walk AT r before
    // counting it → "1.1" instead of "1.1.1". (select="r/a/a" targets the
    // innermost a — `//a[2]` would mean "the 2nd a child of each parent".)
    let xsl = sheet(
        r#"<xsl:template match="/"><r><xsl:apply-templates select="r/a/a"/></r></xsl:template><xsl:template match="a"><p><xsl:number level="multiple" count="a|r" from="r"/></p></xsl:template>"#,
    );
    let out = run(&xsl, "<r><a><a/></a></r>").unwrap();
    assert_eq!(text_of(&out), "1.1");
}

#[test]
fn number_dynamic_format_avt() {
    // format present WITH '{' → re-evaluated at runtime through the AVT
    // machinery (numbers.c:787 — the path).
    let xsl = sheet(
        r#"<xsl:template match="/"><r><xsl:variable name="f" select="'1. '"/><xsl:number value="7" format="{$f}"/></r></xsl:template>"#,
    );
    let out = run(&xsl, "<r/>").unwrap();
    assert_eq!(text_of(&out), "7. ");
}

#[test]
fn number_bad_level_falls_back_to_single() {
    // An invalid @level is warning-only; with no @value the compile-time
    // default sets "single".
    let xsl = sheet(r#"<xsl:template match="a"><p><xsl:number level="bogus"/></p></xsl:template>"#);
    let out = run(&xsl, "<r><a/><a/></r>").unwrap();
    assert_eq!(text_of(&out), "12");
}

#[test]
fn number_tokens_roman_alpha() {
    let xsl = sheet(
        r#"<xsl:template match="/"><r><xsl:number value="1990" format="I"/><t>|</t><xsl:number value="27" format="a"/><t>|</t><xsl:number value="27" format="A"/><t>|</t><xsl:number value="500" format="i"/><t>|</t><xsl:number value="5001" format="i"/></r></xsl:template>"#,
    );
    let out = run(&xsl, "<r/>").unwrap();
    // 5001 > 5000 → the decimal fallback; 500 lower-case → "d" (bug-187).
    assert_eq!(text_of(&out), "MCMXC|aa|AA|d|5001");
}

#[test]
fn number_value_position_in_for_each() {
    // position() evaluates with the for-each context node (s3 smoke). The
    // template matches `r` so select="i" sees the i children.
    let xsl = sheet(
        r#"<xsl:template match="r"><r><xsl:for-each select="i"><p><xsl:number value="position()" format="1. "/><xsl:value-of select="."/></p></xsl:for-each></r></xsl:template>"#,
    );
    let out = run(&xsl, "<r><i>3</i><i>1</i><i>2</i></r>").unwrap();
    assert_eq!(text_of(&out), "1. 32. 13. 2");
}

// ------------------------------------------------------------------
// The CALL-SITE scope on the two paths an earlier change left unwired. `xsl:number/@value` runs
// under the instruction's own list (transform.c:4622-4640 installs `comp->nsList` around the WHOLE
// xsltNumberFormat), and the matcher's PREDICATE / DIRECT evaluations use the pattern OWNER's list
// (pattern.c:913 / :1082 → templates.c:81, pattern.c:563). Oracle probed P1/P2/P4/N1.
// ------------------------------------------------------------------

#[test]
fn a_number_value_key_reference_resolves_at_the_instruction() {
    // transform.c:4633 — the xsl:number element's declarations are installed,
    // so `p` → urn:site and the urn:key table is NOT found: the count is 0.
    let xsl = sheet_ns(
        r#"  <xsl:key name="p:k" xmlns:p="urn:key" match="i" use="@n"/>
  <xsl:template match="/"><v xmlns:p="urn:site"><xsl:number value="count(key('p:k','1'))"/></v></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<r><i n='1'/></r>").unwrap();
    assert_eq!(text_of(&out), "0");
}

#[test]
fn a_number_count_pattern_key_reference_resolves_at_the_instruction() {
    // preproc.c:1432 compiles `@count` with the xsl:number element as the
    // pattern owner, so the predicate's key() reference uses THAT scope:
    // p → urn:site here, which is NOT the key's urn:key, so the reference
    // misses and every count is 0 (with the gathered table it would be 1).
    // difftest case number-count-callsite.
    let xsl = sheet_ns(
        r#"  <xsl:key name="p:k" xmlns:p="urn:key" match="i" use="@n"/>
  <xsl:template match="/"><xsl:apply-templates select="//i"/></xsl:template>
  <xsl:template match="i"><v xmlns:p="urn:site"><xsl:number level="any" count="i[key('p:k','2')]" from="r"/></v></xsl:template>"#,
        "",
    );
    let out = run(&xsl, "<r><i n='1'>a</i><i n='2'>b</i></r>").unwrap();
    assert_eq!(text_of(&out), "00");
}

#[test]
fn a_writing_function_is_swallowed_by_xsl_number() {
    // `xsltGenericError` raises NO state, so the run's failure comes from the CALLER's site — and
    // `xsl:number` swallows every engine error (numbers.c:808 leaves amount 0 and inserts NOTHING).
    // Propagating it as a `TransformError` would fail a run the judge renders. Rc 0, `<n></n>`, and
    // the TWO bare lines are still logged.
    let xsl = sheet_ns(
        r#"  <func:function name="func:w">
    <xsl:element name="elem"/>
    <func:result select="'x'"/>
</func:function>
  <xsl:template match="/"><n><xsl:number value="func:w()"/></n></xsl:template>"#,
        " xmlns:func=\"http://exslt.org/functions\" extension-element-prefixes=\"func\"",
    );
    let out = run(&xsl, "<doc/>").unwrap();
    assert_eq!(ser(&out), "<n></n>\n");
}
