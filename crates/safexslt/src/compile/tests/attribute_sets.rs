//! Tests: attribute sets.

use super::*;

/// attributes.c:388-395: an invalid `@name` pair carries the
/// RAW value and the C's trailing period (probed a3 `a b` / a4 `:x`). The
/// arm RETURNS, so the children are NEVER walked (probed `b5.xsl`: a `<foo/>`
/// child adds nothing), and the load fails (xslt.c:6715 reads the count of errors at the END).
#[test]
fn an_attribute_set_with_an_invalid_name_records_one_pair() {
    let (r, diags) = compile_with_diags(&attrset_sheet(
        r#"<xsl:attribute-set name="a b"><foo/></xsl:attribute-set>"#,
    ));
    assert!(r.is_err());
    assert_eq!(
        diag_msgs(&diags),
        vec!["xsl:attribute-set : The name 'a b' is not a valid QName."]
    );
    assert!(diags[0].context);
    assert_eq!(diags[0].name, "attribute-set");
}

/// The three CHILD arms (attributes.c:445-455) carry NO
/// `errors++` and the loop CONTINUES: four offending children print four
/// pairs and the load SUCCEEDS (probed a7/a8/a10/b10, rc 0; `b8.xsl` for the
/// across-elements shape). A foreign `o:attribute` prints its LOCAL name
/// (a11) and an XSLT non-`attribute` keeps the prefix (b10).
#[test]
fn an_attribute_set_with_bad_children_records_one_pair_each() {
    let (r, diags) = compile_with_diags(&attrset_sheet(
        r#"<xsl:attribute-set name="s" xmlns:o="urn:o">
    <foo/>text<xsl:output/><xsl:text>hi</xsl:text><o:attribute/></xsl:attribute-set>"#,
    ));
    assert!(r.is_ok());
    assert_eq!(
        diag_msgs(&diags),
        vec![
            "xsl:attribute-set : unexpected child foo",
            "xsl:attribute-set : child of unexpected type",
            "xsl:attribute-set : unexpected child xsl:output",
            "xsl:attribute-set : unexpected child xsl:text",
            "xsl:attribute-set : unexpected child attribute",
        ]
    );
    // the text child's context line names it `text`.
    assert_eq!(diags[1].name, "text");
    assert_eq!(diags[4].name, "attribute");
}

/// attributes.c:507-527: the `use-attribute-sets` arms. The
/// tokeniser splits on ASCII blanks (probed b4 `a b c` and b9 `"  "` are
/// SILENT), an invalid token carries the C's period (b1 `a:b:c`, b2 `:x`), an
/// unbound prefix does not (a14), and the arm RETURNS — a good token BEFORE a
/// bad one still prints only the bad one.
#[test]
fn an_attribute_set_with_bad_use_attribute_sets_records_and_stops() {
    let (r, diags) = compile_with_diags(&attrset_sheet(
        r#"<xsl:attribute-set name="s" use-attribute-sets="a :x"/>"#,
    ));
    assert!(r.is_err());
    assert_eq!(
        diag_msgs(&diags),
        vec!["xsl:attribute-set : The name ':x' in use-attribute-sets is not a valid QName."]
    );
    let (r, diags) = compile_with_diags(&attrset_sheet(
        r#"<xsl:attribute-set name="s" use-attribute-sets="zz:t"/>"#,
    ));
    assert!(r.is_err());
    assert_eq!(
        diag_msgs(&diags),
        vec!["xsl:attribute-set : No namespace found for QName 'zz:t' in use-attribute-sets"]
    );
    let (r, diags) = compile_with_diags(&attrset_sheet(
        r#"<xsl:attribute-set name="s" use-attribute-sets="a b c"/>"#,
    ));
    assert!(r.is_ok());
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// Several offending declarations record in DOCUMENT order and
/// the walk CONTINUES past every arm (probed a16: name pair, then the two
/// child pairs of the NEXT element, then b12's unbound prefix).
#[test]
fn several_bad_attribute_sets_record_in_document_order() {
    let (r, diags) = compile_with_diags(&attrset_sheet(
        r#"<xsl:attribute-set name="a b"/>
  <xsl:attribute-set name="s"><foo/></xsl:attribute-set>
  <xsl:attribute-set name="t" use-attribute-sets=":x"/>"#,
    ));
    assert!(r.is_err());
    assert_eq!(
        diag_msgs(&diags),
        vec![
            "xsl:attribute-set : The name 'a b' is not a valid QName.",
            "xsl:attribute-set : unexpected child foo",
            "xsl:attribute-set : The name ':x' in use-attribute-sets is not a valid QName.",
        ]
    );
    assert_eq!(
        diags.iter().map(|d| d.line).collect::<Vec<_>>(),
        vec![3, 4, 5]
    );
}

/// A clean declaration records NOTHING, so the unconditional
/// print in [`crate::pipeline::compile_with_report`] cannot add a byte.
#[test]
fn a_clean_attribute_set_records_nothing() {
    let (r, diags) = compile_with_diags(&attrset_sheet(
        r#"<xsl:attribute-set name="s"><xsl:attribute name="w">1</xsl:attribute>
    <xsl:attribute name="c">red</xsl:attribute></xsl:attribute-set>"#,
    ));
    assert!(r.is_ok());
    assert!(diags.is_empty(), "got: {diags:?}");
}
