use super::*;

const HEAD: &str = r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
    xmlns:str="http://exslt.org/strings" xmlns:exsl="http://exslt.org/common" xmlns:dyn="http://exslt.org/dynamic"
    xmlns:func="http://exslt.org/functions" xmlns:f="urn:f" extension-element-prefixes="str exsl dyn func f">
  <xsl:output omit-xml-declaration="yes"/>"#;

/// Run `body` for the document node; the result as text and how many fragments there are at the end.
fn run(top: &str, body: &str) -> (String, usize) {
    let style =
        format!("{HEAD}{top}<xsl:template match='/'>{body}</xsl:template></xsl:stylesheet>");
    let style = compile(&style);
    let items = "<i/>".repeat(100);
    let input = src(&format!("<r>{items}</r>"));
    let ctx = TransformContext::new(&style, &input).unwrap();
    ctx.run().unwrap();
    assert_eq!(ctx.local_fragments.len(), 0);
    assert!(ctx.func_result_frags.borrow().is_empty());
    let output = ctx.output.borrow();
    let text = output.string_value(output.root());
    (text, ctx.fragments.borrow().len())
}

#[test]
fn what_functions_make_ends_with_the_instruction() {
    let made = r#"<func:function name="f:made"><xsl:variable name="v"><q>1</q></xsl:variable>
        <func:result select="exsl:node-set($v)/q"/></func:function>
        <func:function name="f:content"><func:result><q>1</q></func:result></func:function>"#;
    for call in [
        "str:tokenize('1')",
        "exsl:node-set('1')",
        "dyn:map(/r, '1')",
        "f:made()",
        "f:content()",
    ] {
        let direct =
            format!("<xsl:for-each select='r/i'><xsl:value-of select=\"{call}\"/></xsl:for-each>");
        let kept = format!(
            "<xsl:for-each select='r/i'><xsl:variable name='k' select=\"{call}\"/><xsl:if test='$k'/><xsl:value-of select='$k'/></xsl:for-each>"
        );
        for body in [direct, kept] {
            let (text, fragments) = run(made, &body);
            assert_eq!(text, "1".repeat(100), "{call}");
            assert!(fragments <= 3, "{call}: {fragments}");
        }
    }
}

#[test]
fn a_global_keeps_what_it_names() {
    let top = r#"<xsl:variable name="g" select="str:tokenize('a b')"/>
        <xsl:variable name="n" select="count(str:tokenize('a b'))"/>"#;
    let body = "<xsl:value-of select=\"str:tokenize('x')\"/><xsl:value-of select='$g[2]'/><xsl:value-of select='$n'/>";
    let (text, fragments) = run(top, body);
    assert_eq!(text, "xb2");
    assert_eq!(fragments, 2);
}

#[test]
fn a_function_without_content_leaves_no_node() {
    let top = "<func:function name='f:one'><func:result select='1'/></func:function>";
    let style = format!(
        "{HEAD}{top}<xsl:template match='/'><xsl:for-each select='r/i'><xsl:if test='f:one() = 2'>x</xsl:if></xsl:for-each></xsl:template></xsl:stylesheet>"
    );
    let style = compile(&style);
    let input = src("<r><i/><i/><i/></r>");
    let ctx = TransformContext::new(&style, &input).unwrap();
    let before = ctx.output.borrow().nodes.len();
    ctx.run().unwrap();
    assert_eq!(ctx.output.borrow().nodes.len(), before);
}
