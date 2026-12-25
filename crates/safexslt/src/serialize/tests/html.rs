//! Tests: html.

use super::*;

#[test]
fn html_doctype_arm_shapes() {
    // A7/A8/A9/A4: PUBLIC writes the system id ONLY when non-NULL; the
    // SYSTEM arm is suppressed for "about:legacy-compat"; ">\n" always.
    assert_eq!(
        hdt(&parse(b"<doc/>").unwrap(), Some("-//X//EN"), None),
        "<!DOCTYPE html PUBLIC \"-//X//EN\">\n<doc></doc>\n"
    );
    assert_eq!(
        hdt(&parse(b"<doc/>").unwrap(), None, Some("x.dtd")),
        "<!DOCTYPE html SYSTEM \"x.dtd\">\n<doc></doc>\n"
    );
    assert_eq!(
        hdt(&parse(b"<doc/>").unwrap(), Some("-//X//EN"), Some("x.dtd")),
        "<!DOCTYPE html PUBLIC \"-//X//EN\" \"x.dtd\">\n<doc></doc>\n"
    );
    // A4 (version=5): system id "about:legacy-compat" → SYSTEM suppressed.
    assert_eq!(
        hdt(
            &parse(b"<doc/>").unwrap(),
            None,
            Some("about:legacy-compat")
        ),
        "<!DOCTYPE html>\n<doc></doc>\n"
    );
    // No doctype at all.
    assert_eq!(hf(&parse(b"<doc/>").unwrap()), "<doc></doc>\n");
}

#[test]
fn html_structure_newlines() {
    // B3: block with 2 element children → newline after <div> and before
    // </div>; the inner span is childless (`></span>`) and gets a sibling
    // newline (parent div, name[0]='d').
    assert_eq!(
        hf(&parse(b"<doc><div><span/><p/></div></doc>").unwrap()),
        "<doc><div>\n<span></span><p></p>\n</div></doc>\n"
    );
    // B2: block with ONE child → no newlines (children == last).
    assert_eq!(
        hf(&parse(b"<doc><div><span/></div></doc>").unwrap()),
        "<doc><div><span></span></div></doc>\n"
    );
    // B8: text first child → no descend newline; last is element → pre-close
    // newline. B9: text last child → no pre-close newline.
    assert_eq!(
        hf(&parse(b"<doc><div>text<span/></div></doc>").unwrap()),
        "<doc><div>text<span></span>\n</div></doc>\n"
    );
    assert_eq!(
        hf(&parse(b"<doc><div><span/>text</div></doc>").unwrap()),
        "<doc><div>\n<span></span>text</div></doc>\n"
    );
    // B12: top-level siblings of a block element concatenate with a newline
    // between them (parent named element).
    assert_eq!(
        hf(&parse(b"<doc><div>a</div><div>b</div></doc>").unwrap()),
        "<doc><div>a</div>\n<div>b</div></doc>\n"
    );
}

#[test]
fn html_inline_and_p_suppress_newlines() {
    // B6: inline run + block — span/em are inline (no sibling newlines).
    assert_eq!(
        hf(&parse(b"<doc><span>a</span><em>b</em><div>c</div></doc>").unwrap()),
        "<doc><span>a</span><em>b</em><div>c</div></doc>\n"
    );
    // G7/G13: p/pre with 2 non-text children — own name starts with 'p' →
    // no descend/pre-close newlines.
    assert_eq!(
        hf(&parse(b"<doc><p><span/><em/></p></doc>").unwrap()),
        "<doc><p><span></span><em></em></p></doc>\n"
    );
    assert_eq!(
        hf(&parse(b"<doc><pre><span/><em/></pre></doc>").unwrap()),
        "<doc><pre><span></span><em></em></pre></doc>\n"
    );
    // G6: unknown element (info NULL) with 2 children → no newlines.
    assert_eq!(
        hf(&parse(b"<doc><foo><bar/><baz/></foo></doc>").unwrap()),
        "<doc><foo><bar></bar><baz></baz></foo></doc>\n"
    );
    // G9: element with a default-namespace binding → info NULL → no newlines.
    assert_eq!(
        hf(&parse(b"<doc><div xmlns=\"urn:d\"><span/><p/></div></doc>").unwrap()),
        "<doc><div xmlns=\"urn:d\"><span></span><p></p></div></doc>\n"
    );
}

#[test]
fn html_format_off_is_flat() {
    // G1: indent="no" → format=false → no structural newlines, but the
    // trailing document newline is still written.
    assert_eq!(
        hn(&parse(b"<doc><div><span/><p/></div></doc>").unwrap()),
        "<doc><div><span></span><p></p></div></doc>\n"
    );
}

#[test]
fn html_empty_elements_and_save_end_tag() {
    // C1: empty elements (br/img/hr) → open tag only.
    assert_eq!(
        hf(&parse(b"<doc><br/><img src=\"x\"/><hr/></doc>").unwrap()),
        "<doc><br><img src=\"x\"><hr></doc>\n"
    );
    // C2: li is saveEndTag (not empty) and childless → `<li>` is NEVER closed.
    assert_eq!(
        hf(&parse(b"<doc><li/></doc>").unwrap()),
        "<doc><li></doc>\n"
    );
    // C3: li WITH a child is closed normally.
    assert_eq!(
        hf(&parse(b"<doc><li>t</li></doc>").unwrap()),
        "<doc><li>t</li></doc>\n"
    );
    // C5: html/body childless → `></html>` / `></body>` (saveEndTag
    // excluded); html is a block, so a sibling newline follows it.
    assert_eq!(
        hf(&parse(b"<doc><html/><body/></doc>").unwrap()),
        "<doc><html></html>\n<body></body></doc>\n"
    );
    // C10/G14: unknown empty element with an attr → `></div>`; param is
    // empty → open tag only, and its `name` attr is NOT URI-escaped (parent
    // is param, not `a`).
    assert_eq!(
        hf(&parse(b"<doc><div a=\"\"/></doc>").unwrap()),
        "<doc><div a=\"\"></div></doc>\n"
    );
    assert_eq!(
        hf(&parse(b"<doc><param name=\"a b\" value=\"v\"/></doc>").unwrap()),
        "<doc><param name=\"a b\" value=\"v\"></doc>\n"
    );
}

#[test]
fn html_boolean_attrs() {
    // C6/C7/Z-bool: a boolean attribute dumps as a bare name (case-insensitive).
    assert_eq!(
        hf(&parse(b"<doc><option selected=\"selected\">x</option></doc>").unwrap()),
        "<doc><option selected>x</option></doc>\n"
    );
    assert_eq!(
        hf(&parse(b"<doc><input disabled=\"disabled\"/></doc>").unwrap()),
        "<doc><input disabled></doc>\n"
    );
    assert_eq!(
        hf(&parse(b"<doc><option SELECTED=\"selected\">z</option></doc>").unwrap()),
        "<doc><option SELECTED>z</option></doc>\n"
    );
    // Z-empty: an empty non-boolean attribute keeps `=""`.
    assert_eq!(
        hf(&parse(b"<doc><a href=\"\">z</a></doc>").unwrap()),
        "<doc><a href=\"\">z</a></doc>\n"
    );
}

#[test]
fn html_attr_uri_escaping() {
    // E1/U-space: href on `a` → space %20.
    assert_eq!(
        hf(&parse(b"<doc><a href=\"a b\">x</a></doc>").unwrap()),
        "<doc><a href=\"a%20b\">x</a></doc>\n"
    );
    // E3: href on a non-`a` element is STILL a URI attr (href/action/src).
    assert_eq!(
        hf(&parse(b"<doc><div href=\"a b\"/></doc>").unwrap()),
        "<doc><div href=\"a%20b\"></div></doc>\n"
    );
    // E6/W-name-div: `name` is URI only on an `a` parent.
    assert_eq!(
        hf(&parse(b"<doc><div name=\"n 1\"/></doc>").unwrap()),
        "<doc><div name=\"n 1\"></div></doc>\n"
    );
    assert_eq!(
        hf(&parse(b"<doc><a name=\"n 1\">x</a></doc>").unwrap()),
        "<doc><a name=\"n%201\">x</a></doc>\n"
    );
    // U-e9/U2: non-ASCII and 0x7F → UPPERCASE %XX.
    assert_eq!(
        hf(&parse("<doc><a href=\"café\">z</a></doc>".as_bytes()).unwrap()),
        "<doc><a href=\"caf%C3%A9\">z</a></doc>\n"
    );
    assert_eq!(
        hf(&parse(b"<doc><a href=\"a&#127;b\">z</a></doc>").unwrap()),
        "<doc><a href=\"a%7Fb\">z</a></doc>\n"
    );
    // E8/G11: leading blanks skipped; whitespace-only → empty.
    assert_eq!(
        hf(&parse(b"<doc><a href=\" a b \">z</a></doc>").unwrap()),
        "<doc><a href=\"a%20b%20\">z</a></doc>\n"
    );
    assert_eq!(
        hf(&parse(b"<doc><a href=\" \">z</a></doc>").unwrap()),
        "<doc><a href=\"\">z</a></doc>\n"
    );
    // E11/E12/X: namespaced attr or namespaced parent → NOT URI-escaped.
    assert_eq!(
        hf(&parse(b"<doc><p:a xmlns:p=\"urn:p\" href=\"a b\"/></doc>").unwrap()),
        "<doc><p:a xmlns:p=\"urn:p\" href=\"a b\"></p:a></doc>\n"
    );
    // Y-HREF: attribute name matched case-insensitively.
    assert_eq!(
        hf(&parse(b"<doc><a HREF=\"a b\">z</a></doc>").unwrap()),
        "<doc><a HREF=\"a%20b\">z</a></doc>\n"
    );
}

#[test]
fn html_comments_pis_namespaces() {
    // F1: comment + PI dumped raw.
    assert_eq!(
        hf(&parse(b"<doc><!--c--><?pi d?></doc>").unwrap()),
        "<doc><!--c--><?pi d></doc>\n"
    );
    // F4: PI with no content → `<?pi>`.
    assert_eq!(
        hf(&parse(b"<doc><?pi?></doc>").unwrap()),
        "<doc><?pi></doc>\n"
    );
    // F2: namespaced element keeps its prefix + declaration, info NULL.
    assert_eq!(
        hf(&parse(b"<doc><p:div xmlns:p=\"urn:p\"><p:sub/></p:div></doc>").unwrap()),
        "<doc><p:div xmlns:p=\"urn:p\"><p:sub></p:sub></p:div></doc>\n"
    );
    // F3: default namespace declaration.
    assert_eq!(
        hf(&parse(b"<doc xmlns=\"urn:d\"><sub/></doc>").unwrap()),
        "<doc xmlns=\"urn:d\"><sub></sub></doc>\n"
    );
}

#[test]
fn html_top_level_siblings_concatenate() {
    // Two TOP-LEVEL elements: their parent is the document (name NULL) →
    // no sibling newline between them; one trailing "\n".
    let mut doc = Document::new();
    let a = doc.new_element(doc.root(), "a");
    doc.new_element(a, "x");
    let b = doc.new_element(doc.root(), "b");
    doc.new_element(b, "y");
    assert_eq!(hf(&doc), "<a><x></x></a><b><y></y></b>\n");
}

#[test]
fn html_empty_document_writes_newline() {
    // Faithful to HTMLtree.c:769-771 (document node, no children → "\n").
    // The pipeline's empty-result gate fires before this in practice.
    let doc = Document::new();
    assert_eq!(
        serialize_html(
            &doc,
            &HtmlSaveOptions {
                doctype: None,
                format: true
            }
        ),
        b"\n"
    );
    // With a doctype: the doctype's own ">\n" PLUS the document-case "\n"
    // (HTMLtree.c:759-771) — two newlines. Unreachable via the pipeline
    // (empty result → zero bytes first), but pinned faithfully.
    let out = serialize_html(
        &doc,
        &HtmlSaveOptions {
            doctype: Some(HtmlDoctype {
                name: "html".to_string(),
                public: None,
                system: Some("x.dtd".into()),
            }),
            format: true,
        },
    );
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "<!DOCTYPE html SYSTEM \"x.dtd\">\n\n"
    );
}

#[test]
fn meta_created_as_first_child_of_head() {
    // B1: the meta lands BEFORE the title (xmlAddPrevSibling on the first
    // child); B2: an empty head gets it as the only child (flat dump —
    // children == last suppresses the newlines).
    assert_eq!(
        meta_dump(
            b"<html><head><title>x</title></head><body><p>y</p></body></html>",
            "UTF-8"
        ),
        "<html>\n<head>\n<meta http-equiv=\"Content-Type\" \
             content=\"text/html; charset=UTF-8\">\n<title>x</title>\n</head>\n\
             <body><p>y</p></body>\n</html>\n"
    );
    assert_eq!(
        meta_dump(b"<html><head/></html>", "UTF-8"),
        "<html><head><meta http-equiv=\"Content-Type\" \
             content=\"text/html; charset=UTF-8\"></head></html>\n"
    );
}

#[test]
fn meta_skipped_without_a_head() {
    // B3: no head among the html children → return -1, nothing changes.
    assert_eq!(
        meta_dump(b"<html><body><p>y</p></body></html>", "UTF-8"),
        "<html><body><p>y</p></body></html>\n"
    );
    // No html/head/meta at the top level either (B12's comment is skipped,
    // but here there is nothing to land on).
    assert_eq!(
        meta_dump(b"<doc><p>x</p></doc>", "UTF-8"),
        "<doc><p>x</p></doc>\n"
    );
}

#[test]
fn meta_updated_only_on_a_real_change() {
    // B4: content lacks the encoding → updated in place (position kept).
    let input = b"<html><head><meta http-equiv=\"Content-Type\" \
                     content=\"text/html; charset=UTF-8\"/></head></html>";
    assert_eq!(
        meta_dump(input, "ISO-8859-1"),
        "<html><head><meta http-equiv=\"Content-Type\" \
             content=\"text/html; charset=ISO-8859-1\"></head></html>\n"
    );
    // B5: content already contains the encoding (case-insensitive) → kept.
    assert_eq!(
        meta_dump(input, "utf-8"),
        "<html><head><meta http-equiv=\"Content-Type\" \
             content=\"text/html; charset=UTF-8\"></head></html>\n"
    );
    // B11: the http-equiv VALUE match is case-insensitive ("content-type").
    assert_eq!(
        meta_dump(
            b"<html><head><meta http-equiv=\"content-type\" \
                  content=\"text/html; charset=UTF-8\"/></head></html>",
            "ISO-8859-1"
        ),
        "<html><head><meta http-equiv=\"content-type\" \
             content=\"text/html; charset=ISO-8859-1\"></head></html>\n"
    );
}

#[test]
fn meta_without_http_equiv_does_not_match_and_a_new_one_is_created() {
    // B6: a meta with only content is not a match → a NEW meta is created
    // as the first child; the old one stays. Newlines: head has 2 children
    // → descend + pre-close fire; the first meta gets a sibling newline.
    assert_eq!(
        meta_dump(
            b"<html><head><meta content=\"text/html\"/></head></html>",
            "UTF-8"
        ),
        "<html><head>\n<meta http-equiv=\"Content-Type\" \
             content=\"text/html; charset=UTF-8\">\n<meta content=\"text/html\">\n\
             </head></html>\n"
    );
}

#[test]
fn meta_landing_rules() {
    // B8: html/head names match case-insensitively.
    assert_eq!(
        meta_dump(b"<HTML><HEAD><TITLE>x</TITLE></HEAD></HTML>", "UTF-8"),
        "<HTML><HEAD>\n<meta http-equiv=\"Content-Type\" \
             content=\"text/html; charset=UTF-8\">\n<TITLE>x</TITLE>\n</HEAD></HTML>\n"
    );
    // B9: a top-level head (no html) lands on found_head.
    assert_eq!(
        meta_dump(b"<head><title>x</title></head>", "UTF-8"),
        "<head>\n<meta http-equiv=\"Content-Type\" \
             content=\"text/html; charset=UTF-8\">\n<title>x</title>\n</head>\n"
    );
    // B10: head not the first child of html — loop 2 scans all children.
    assert_eq!(
        meta_dump(
            b"<html><body/><head><title>x</title></head></html>",
            "UTF-8"
        ),
        "<html>\n<body></body>\n<head>\n<meta http-equiv=\"Content-Type\" \
             content=\"text/html; charset=UTF-8\">\n<title>x</title>\n</head>\n</html>\n"
    );
    // B12: a leading comment is skipped by loop 1 (not an element).
    assert_eq!(
        meta_dump(
            b"<!--c--><html><head><title>x</title></head></html>",
            "UTF-8"
        ),
        "<!--c--><html><head>\n<meta http-equiv=\"Content-Type\" \
             content=\"text/html; charset=UTF-8\">\n<title>x</title>\n</head></html>\n"
    );
}

#[test]
fn meta_top_level_landing_with_no_head_cannot_create() {
    // Probe E1/E2: the loop-1 meta landing keeps head = NULL — a
    // NON-matching meta is scanned but the create path is skipped (:268
    // requires head); a MATCHING meta is still updated in place. (Two
    // top-level elements cannot come from one parsed document, so the tree
    // is built by hand — a template emitting two top-level nodes reaches
    // exactly this shape.)
    let mut doc = parse(b"<doc/>").unwrap();
    let meta = doc.prepend_element(doc.root(), "meta");
    doc.set_attribute(meta, "content", "x");
    html_set_meta_encoding(&mut doc, "UTF-8");
    assert_eq!(hf(&doc), "<meta content=\"x\"><doc></doc>\n");

    let mut doc = parse(b"<doc/>").unwrap();
    let meta = doc.prepend_element(doc.root(), "meta");
    doc.set_attribute(meta, "http-equiv", "Content-Type");
    doc.set_attribute(meta, "content", "text/html; charset=UTF-8");
    html_set_meta_encoding(&mut doc, "ISO-8859-1");
    assert_eq!(
        hf(&doc),
        "<meta http-equiv=\"Content-Type\" \
                             content=\"text/html; charset=ISO-8859-1\"><doc></doc>\n"
    );
}

#[test]
fn meta_newcontent_truncates_at_99_chars() {
    // Probe E5: snprintf(newcontent, 100, ...) — "text/html; charset=" is
    // 19 chars, so a 100-char encoding is cut at 80 characters (99 total).
    let long = "A".repeat(100);
    let out = meta_dump(b"<html><head/></html>", &long);
    let content = out
        .split("content=\"text/html; charset=")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    assert_eq!(content.len(), 80);
    assert!(content.chars().all(|c| c == 'A'));
}

#[test]
fn meta_html_child_without_head_scans_and_creates_into_html() {
    // Probe E3/E4: loop 2's meta landing — head = the html element
    // (cur->parent), the scan starts AT the meta among the html children.
    // A non-matching meta → create as the FIRST child of HTML (no head
    // exists); a matching meta → updated in place.
    assert_eq!(
        meta_dump(b"<html><meta content=\"x\"/><body/></html>", "UTF-8"),
        "<html>\n<meta http-equiv=\"Content-Type\" \
             content=\"text/html; charset=UTF-8\">\n<meta content=\"x\">\n\
             <body></body>\n</html>\n"
    );
    assert_eq!(
        meta_dump(
            b"<html><meta http-equiv=\"Content-Type\" \
                  content=\"text/html; charset=UTF-8\"/><body/></html>",
            "ISO-8859-1"
        ),
        "<html>\n<meta http-equiv=\"Content-Type\" \
             content=\"text/html; charset=ISO-8859-1\">\n<body></body>\n</html>\n"
    );
}

#[test]
fn html_valueless_attribute_dumps_as_a_bare_name() {
    // HTMLtree.c:687 `cur->children != NULL` — an attribute with NO value dumps as a bare name.
    // That is what the HTML reader builds for `<p foo>`; an EMPTY value keeps `=""` because libxml2
    // still gives it a text child. Probed: `<p foo><input disabled><img src="x" alt>` → all three
    // bare.
    let mut doc = Document::new();
    let root = doc.root();
    let docel = doc.new_element(root, "doc");
    let p = doc.new_element(docel, "p");
    doc.set_attribute_opt(p, "foo", None);
    doc.set_attribute(p, "bar", "");
    let out = hf(&doc);
    assert!(out.contains("<p foo bar=\"\">"), "{out}");
    // The XML method keeps `=""` for both (xmlAttrDumpOutput :737 writes
    // `name="` unconditionally).
    let xml = s(&doc, &SaveOptions::default());
    assert!(xml.contains("foo=\"\""), "{xml}");
    assert!(xml.contains("bar=\"\""), "{xml}");
}
