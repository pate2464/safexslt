//! What the corrected mode changes in instructions, next to the answers of libxslt.

use super::*;
use safexslt_xpath::mode::Mode;

/// The error of a stylesheet with this template, or its messages if it runs.
fn message(body: &str) -> String {
    let template = format!("<xsl:template match='/'>{body}</xsl:template>");
    let (result, messages) = crate::stderr::capture(|| run(&sheet(&template), "<l/>"));
    match result {
        Ok(_) => messages,
        Err(error) => format!("{messages}{error}"),
    }
}

#[test]
fn parameters_stand_at_the_start() {
    let param = "<xsl:param name='p' select='1'/>";
    let misplaced = [
        format!("text{param}"),
        format!("<b/>{param}"),
        format!("<xsl:text>x</xsl:text>{param}"),
        format!("<b>{param}</b>"),
    ];
    let in_place = [format!("{param}<!-- c --> {param}"), format!("{param}text")];
    assert!(!message(&misplaced[0]).contains("start of a template"));
    let _mode = Mode::Fixed.enter();
    for body in &misplaced {
        let message = message(body);
        assert!(message.contains("start of a template"), "{body}: {message}");
    }
    for body in &in_place {
        let message = message(body);
        assert!(
            !message.contains("start of a template"),
            "{body}: {message}"
        );
    }
}

#[test]
fn single_braces_are_errors() {
    let run_it = |body: &str| {
        run(
            &sheet(&format!("<xsl:template match='/'>{body}</xsl:template>")),
            "<l/>",
        )
    };
    let (literal, instruction) = (
        "<b a='x{1}y}z'/>",
        "<xsl:element name='b' namespace='u}v'/>",
    );
    let quiet = |body: &str| crate::stderr::capture(|| run_it(body)).0;
    assert!(quiet(literal).is_ok(), "{:?}", quiet(literal));
    assert!(quiet(instruction).is_ok(), "{:?}", quiet(instruction));
    let _mode = Mode::Fixed.enter();
    assert!(quiet(literal).is_err() && quiet(instruction).is_err());
    assert!(quiet("<b a='x}}y'/>").is_ok());
}

#[test]
fn messages_name_the_right_thing() {
    let order = "<xsl:for-each select='*'><xsl:sort case-order='junk'/></xsl:for-each>";
    let element = "<xsl:element name='b' namespace='http://www.w3.org/2000/xmlns/'/>";
    assert!(message(order).contains("invalid value (null) for order"));
    assert!(message(element).contains("xsl:attribute: Namespace"));
    let _mode = Mode::Fixed.enter();
    assert!(message(order).contains("invalid value junk for case-order"));
    assert!(message(element).contains("xsl:element: Namespace"));
}

#[test]
fn functions_call_themselves_as_often_as_templates() {
    let xsl = sheet_ns(
        r#"<func:function name="f:sum"><xsl:param name="n"/>
  <xsl:choose><xsl:when test="$n = 0"><func:result select="0"/></xsl:when>
  <xsl:otherwise><func:result select="1 + f:sum($n - 1)"/></xsl:otherwise></xsl:choose>
</func:function><xsl:template match="/"><xsl:value-of select="f:sum(300)"/></xsl:template>"#,
        r#" xmlns:func="http://exslt.org/functions" xmlns:f="urn:f" extension-element-prefixes="func""#,
    );
    let text = on_deep_stack(move || {
        let _mode = Mode::Fixed.enter();
        text_of(&run(&xsl, "<l/>").unwrap())
    });
    assert_eq!(text, "300");
}

#[test]
fn an_id_in_an_entity_belongs_to_the_document() {
    let input = "<!DOCTYPE l [<!ENTITY e \"<b xml:id='i'/>\">]><l>&e;<c/></l>";
    let xsl = sheet(
        "<xsl:template match='/'><xsl:value-of select=\"count(id('i')/following::*)\"/></xsl:template>",
    );
    assert_eq!(text_of(&run(&xsl, input).unwrap()), "0");
    let _mode = Mode::Fixed.enter();
    assert_eq!(text_of(&run(&xsl, input).unwrap()), "1");
}

/// The text of `select` in both modes, with a variable `v` that holds `x<b>y</b>`.
fn both(select: &str, input: &str) -> [String; 2] {
    let xsl = sheet_ns(
        &format!(
            "<xsl:strip-space elements='*'/><xsl:variable name='v'>x<b>y</b></xsl:variable>\
             <xsl:template match='/'><xsl:value-of select=\"{select}\"/></xsl:template>"
        ),
        " xmlns:date='http://exslt.org/dates-and-times'",
    );
    [Mode::Exact, Mode::Fixed].map(|mode| {
        let _mode = mode.enter();
        text_of(&run(&xsl, input).unwrap())
    })
}

#[test]
fn a_variable_equals_all_its_text() {
    assert_eq!(both("$v = 'xy'", "<l/>"), ["false", "true"]);
    assert_eq!(both("$v != 'xy'", "<l/>"), ["true", "false"]);
    assert_eq!(both("$v = /l", "<l>xy</l>"), ["false", "true"]);
    assert_eq!(both("$v = $v", "<l/>"), ["true", "true"]);
}

#[test]
fn infinity_keeps_the_text_around_it() {
    let positive = "format-number(1 div 0, '$0 x')";
    let negative = "format-number(-1 div 0, '0;(0)')";
    assert_eq!(both(positive, "<l/>"), ["Infinity", "$Infinity x"]);
    assert_eq!(both(negative, "<l/>"), ["-Infinity", "(Infinity)"]);
}

#[test]
fn sums_have_the_zone_of_the_date() {
    let add = |date: &str| both(&format!("date:add('{date}', 'PT1S')"), "<l/>");
    let (local, utc) = ("2004-01-01T00:00:01", "2004-01-01T00:00:01Z");
    assert_eq!(add("2004-01-01T00:00:00"), [utc, local]);
    assert_eq!(add("2004-01-01T00:00:00Z"), [utc, utc]);
    assert_eq!(add("2004-01-01T00:00:00+00:00"), [utc, utc]);
}

#[test]
fn the_document_keeps_its_spaces() {
    let input = "<l><a> </a><a xml:space='preserve'> <b xml:space='default'> </b></a></l>";
    assert_eq!(both("count(//text())", input), ["0", "1"]);
}

#[test]
fn blanks_only_separate_ids() {
    let input = "<l><a xml:id='p'/><a xml:id='q'/></l>";
    assert_eq!(both("count(id(' p  q '))", input), ["1", "2"]);
    assert_eq!(both("count(id('p q'))", input), ["2", "2"]);
}

/// The text that these templates write, in exact and in fixed mode.
fn both_texts(templates: &str, input: &str) -> [String; 2] {
    let xsl = sheet_ns(templates, " xmlns:e='http://exslt.org/common'");
    [Mode::Exact, Mode::Fixed].map(|mode| {
        let _mode = mode.enter();
        text_of(&run(&xsl, input).unwrap())
    })
}

#[test]
fn the_current_node_stays_behind_apply_imports() {
    let templates = "<xsl:template match='l'><xsl:apply-imports/>\
        <xsl:value-of select='name()'/><xsl:value-of select='name(current())'/></xsl:template>\
        <xsl:template match='b'>-</xsl:template>";
    assert_eq!(both_texts(templates, "<l><b/></l>"), ["-lb", "-ll"]);
}

#[test]
fn an_attribute_has_no_children() {
    let templates = "<xsl:template match='l'><xsl:apply-templates select='@*'/></xsl:template>\
        <xsl:template match='@*'>[<xsl:apply-templates/>]</xsl:template>\
        <xsl:template match='text()'>t:<xsl:value-of select='.'/></xsl:template>";
    assert_eq!(both_texts(templates, "<l a='1'/>"), ["[t:1]", "[]"]);
}

#[test]
fn every_text_counts_as_a_text() {
    let templates = "<xsl:output cdata-section-elements='c'/>\
        <xsl:variable name='v'>a<xsl:text disable-output-escaping='yes'>b</xsl:text><c>c</c></xsl:variable>\
        <xsl:template match='/'><xsl:for-each select='e:node-set($v)//text()'>\
        <xsl:number level='any'/></xsl:for-each></xsl:template>";
    assert_eq!(both_texts(templates, "<l/>"), ["111", "123"]);
}

#[test]
fn a_comment_comes_after_what_stands_before_it() {
    let input = "<r><b><d/></b><!--c--></r>";
    let order = "<xsl:template match='/'><xsl:for-each select='//comment()|//d'>\
        <xsl:value-of select='concat(name(), .)'/></xsl:for-each></xsl:template>";
    assert_eq!(both_texts(order, input), ["cd", "dc"]);
    // The original only makes this mistake in documents that were loaded.
    let copied = order.replace("//", "e:node-set($v)//").replace(
        "<xsl:for-each",
        "<xsl:variable name='v'><xsl:copy-of select='/'/></xsl:variable><xsl:for-each",
    );
    assert_eq!(both_texts(&copied, input), ["dc", "dc"]);
}
