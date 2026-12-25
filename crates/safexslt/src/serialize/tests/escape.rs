//! Tests: escape.

use super::*;

#[test]
fn text_escapes_cr_only() {
    // Probe D: `a&#13;b` (CR char) → `a&#13;b`; \n and \t pass through.
    let mut doc = Document::new();
    let root = doc.new_element(doc.root(), "root");
    doc.push_text(root, "a\rb\n\tc");
    assert_eq!(
        s(&doc, &SaveOptions::default()),
        "<?xml version=\"1.0\"?>\n<root>a&#13;b\n\tc</root>\n"
    );
}

#[test]
fn attr_escapes_ws_refs() {
    // Probe E: `a="x&#10;y&#9;z"` → `x&#10;y&#9;z` (charrefs expand at
    // parse time to LF/TAB, the serializer re-escapes them).
    let mut doc = Document::new();
    let root = doc.new_element(doc.root(), "root");
    doc.set_attribute(root, "a", "x\ny\tz");
    assert_eq!(
        s(&doc, &SaveOptions::default()),
        "<?xml version=\"1.0\"?>\n<root a=\"x&#10;y&#9;z\"/>\n"
    );
}

#[test]
fn attr_escapes_gt_and_quotes_and_amp() {
    // Probes I/X/Z: the parser unescapes `&gt;` `&quot;` `&amp;` `&lt;`
    // into the tree value; the serializer re-escapes the real characters.
    let mut doc = Document::new();
    let root = doc.new_element(doc.root(), "root");
    doc.set_attribute(root, "a", "x>y\"z&w<v");
    assert_eq!(
        s(&doc, &SaveOptions::default()),
        "<?xml version=\"1.0\"?>\n<root a=\"x&gt;y&quot;z&amp;w&lt;v\"/>\n"
    );
}

#[test]
fn href_quoting_rules() {
    // xmlBufWriteQuotedString: href with a `"` but no `'` → single-quoted;
    // with BOTH → double-quoted + &quot;. (Unreachable via the parser —
    // URI validation rejects quotes — built by hand.)
    let mut doc = Document::new();
    let root = doc.new_element(doc.root(), "root");
    doc.add_namespace(root, "a", "x\"y");
    doc.add_namespace(root, "b", "x'y");
    doc.add_namespace(root, "c", "x\"y'z\"w");
    assert_eq!(
        s(&doc, &SaveOptions::default()),
        "<?xml version=\"1.0\"?>\n<root xmlns:a='x\"y' xmlns:b=\"x'y\" xmlns:c=\"x&quot;y'z&quot;w\"/>\n"
    );
}

#[test]
fn doctype_ids_are_quoted_but_never_escaped() {
    // `xmlBufWriteQuotedString` only QUOTES: probe F1 (`&` raw), F4
    // (non-ASCII raw UTF-8), (the three quoting shapes).
    let doc = parse(b"<doc/>").unwrap();
    assert_eq!(
        s(&doc, &doctype_opts(None, Some("a&b.dtd"))),
        "<?xml version=\"1.0\"?>\n<!DOCTYPE doc SYSTEM \"a&b.dtd\">\n<doc/>\n"
    );
    assert_eq!(
        s(&doc, &doctype_opts(None, Some("a\"b.dtd"))),
        "<?xml version=\"1.0\"?>\n<!DOCTYPE doc SYSTEM 'a\"b.dtd'>\n<doc/>\n"
    );
    assert_eq!(
        s(&doc, &doctype_opts(None, Some("a'b\"c.dtd"))),
        "<?xml version=\"1.0\"?>\n<!DOCTYPE doc SYSTEM \"a'b&quot;c.dtd\">\n<doc/>\n"
    );
    assert_eq!(
        s(&doc, &doctype_opts(Some("a'b"), Some("x.dtd"))),
        "<?xml version=\"1.0\"?>\n<!DOCTYPE doc PUBLIC \"a'b\" \"x.dtd\">\n<doc/>\n"
    );
}

#[test]
fn html_attr_quoting() {
    // E9/U-quot: a `"` but no `'` → single-quoted.
    assert_eq!(
        hf(&parse(b"<doc><a href=\"x&quot;y\">z</a></doc>").unwrap()),
        "<doc><a href='x\"y'>z</a></doc>\n"
    );
    // E10/G10: both quotes → double-quoted with `&quot;`.
    assert_eq!(
        hf(&parse(b"<doc><a href=\"x&quot;y'z\">z</a></doc>").unwrap()),
        "<doc><a href=\"x&quot;y'z\">z</a></doc>\n"
    );
    assert_eq!(
        hf(&parse(b"<doc><a title=\"x&quot;y'z\">z</a></doc>").unwrap()),
        "<doc><a title=\"x&quot;y'z\">z</a></doc>\n"
    );
    // G12/T-space: non-URI attribute keeps spaces raw (no URI escape).
    assert_eq!(
        hf(&parse(b"<doc><a title=\" a\">z</a></doc>").unwrap()),
        "<doc><a title=\" a\">z</a></doc>\n"
    );
}

/// The attribute escaper walks BYTES: a keep pair is its ONE byte, so with no `doc->encoding` it
/// becomes the hex ref of that byte and with one it goes out raw (probed a15
/// `a="x&#xED;&#xB0;&#x80;y"` vs a06 `a="\xed\xb0\x80"`).
#[test]
fn escape_attr_treats_a_keep_pair_as_its_byte() {
    let value = format!(
        "x{}{}{}y",
        raw_marker_keep(0xED),
        raw_marker_keep(0xB0),
        raw_marker_keep(0x80)
    );
    let mut out = Vec::new();
    escape_attr(&value, &mut out, false);
    assert_eq!(String::from_utf8(out).unwrap(), "x&#xED;&#xB0;&#x80;y");
    let mut out = Vec::new();
    escape_attr(&value, &mut out, true);
    assert_eq!(out, b"x\xED\xB0\x80y");
    // A DEMOTE marker is NOT unwrapped here: it was demoted at parse time.
    let mut out = Vec::new();
    escape_attr(&format!("{}a", raw_marker(0xE9)), &mut out, false);
    assert_eq!(String::from_utf8(out).unwrap(), "&#x10FFFE;&#xE9;a");
}
