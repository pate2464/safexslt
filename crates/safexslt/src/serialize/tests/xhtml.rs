//! Tests: xhtml.

use super::*;

#[test]
fn is_xhtml_ids_matches_the_six_ids_exactly() {
    // tree.c:8850 — public OR system, `xmlStrEqual` (case-SENSITIVE).
    assert!(is_xhtml_ids(Some(XH_STRICT), None));
    assert!(is_xhtml_ids(
        None,
        Some("http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd")
    ));
    assert!(is_xhtml_ids(
        Some("-//W3C//DTD XHTML 1.0 Frameset//EN"),
        None
    ));
    assert!(is_xhtml_ids(
        None,
        Some("http://www.w3.org/TR/xhtml1/DTD/xhtml1-frameset.dtd")
    ));
    assert!(is_xhtml_ids(
        Some("-//W3C//DTD XHTML 1.0 Transitional//EN"),
        None
    ));
    assert!(is_xhtml_ids(
        None,
        Some("http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd")
    ));
    // Probe p08/p09 — anything else stays on the XML path.
    assert!(!is_xhtml_ids(Some("-//W3C//DTD HTML 4.01//EN"), None));
    assert!(!is_xhtml_ids(Some(""), Some("")));
    assert!(!is_xhtml_ids(
        Some("-//W3C//DTD XHTML 1.0 strict//EN"),
        None
    ));
    assert!(!is_xhtml_ids(
        None,
        Some("http://www.w3.org/TR/xhtml1/DTD/STRICT.dtd")
    ));
}

#[test]
fn xhtml_doctype_switches_the_element_dump() {
    // Probe p01 — the heldout case, byte for byte.
    let doc = parse(
        b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title/></head>\
              <body><br/><p/><img src=\"a\"/></body></html>",
    )
    .unwrap();
    assert_eq!(
        x(&doc),
        "<?xml version=\"1.0\"?>\n\
             <!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Strict//EN\" \"\">\n\
             <html xmlns=\"http://www.w3.org/1999/xhtml\">\
             <head><meta http-equiv=\"Content-Type\" \
             content=\"text/html; charset=UTF-8\" /><title></title></head>\
             <body><br /><p></p><img src=\"a\" /></body></html>\n"
    );
    // Control: a NON-matching id keeps the plain XML dump.
    let plain = SaveOptions {
        doctype_public: Some("-//W3C//DTD HTML 4.01//EN".to_string()),
        ..Default::default()
    };
    assert!(s(&doc, &plain).contains("<title/>"));
    assert!(s(&doc, &plain).contains("<br/>"));
}

#[test]
fn xhtml_empty_element_list_and_the_namespace_gate() {
    // `xhtmlIsEmpty` (:1243): the thirteen names, and an element in a
    // non-XHTML namespace is never "empty".
    let doc = parse(
        b"<r xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:u=\"urn:u\">\
              <area/><br/><base/><basefont/><col/><frame/><hr/><img/><input/>\
              <isindex/><link/><meta/><param/><brx/><b/><p/><u:img/><u:br/></r>",
    )
    .unwrap();
    let out = x(&doc);
    for e in [
        "area", "br", "base", "basefont", "col", "frame", "hr", "img", "input", "isindex", "link",
        "meta", "param",
    ] {
        assert!(
            out.contains(&format!("<{e} />")),
            "missing `<{e} />`: {out}"
        );
    }
    for e in ["brx", "b", "p"] {
        assert!(
            out.contains(&format!("<{e}></{e}>")),
            "missing `<{e}></{e}>`: {out}"
        );
    }
    // Probe p52 — a PREFIXED binding never gets " />", whatever the name.
    assert!(out.contains("<u:img></u:img>"));
    assert!(out.contains("<u:br></u:br>"));
    // Probe p53 — an element in NO namespace at all still gets " />".
    let bare = parse(b"<r xmlns=\"http://www.w3.org/1999/xhtml\"><img/></r>").unwrap();
    assert!(x(&bare).contains("<img />"));
    // Probe p96 — a non-XHTML DEFAULT namespace does not.
    let other = parse(b"<r xmlns=\"urn:other\"><br/></r>").unwrap();
    assert!(x(&other).contains("<br></br>"));
}

#[test]
fn xhtml_head_meta_is_injected_only_for_a_top_level_html() {
    // p01/p91/p92: injected for a top-level html's head; an EMPTY head is
    // written `<head>meta</head>`.
    let empty_head =
        parse(b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><head/><body/></html>").unwrap();
    assert!(x(&empty_head).contains(&format!("<head>{META_UTF8}</head>")));
    // p13/p14/h04: the parent must be named "html" AND be top-level.
    let nested = parse(
        b"<div xmlns=\"http://www.w3.org/1999/xhtml\">\
              <html><head><title/></head></html></div>",
    )
    .unwrap();
    assert!(!x(&nested).contains("Content-Type"));
    let wrong_parent = parse(
        b"<html xmlns=\"http://www.w3.org/1999/xhtml\">\
              <body><head><title/></head></body></html>",
    )
    .unwrap();
    assert!(!x(&wrong_parent).contains("Content-Type"));
    // p15/p16/p19: an existing Content-Type meta suppresses the injection
    // (case-insensitively, and `xmlHasProp` ignores the namespace).
    let suppress: &[&[u8]] = &[
        b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><head>\
              <meta http-equiv=\"Content-Type\" content=\"text/html\"/></head></html>",
        b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><head>\
              <meta http-equiv=\"content-type\" content=\"x\"/></head></html>",
        b"<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:m=\"urn:m\"><head>\
              <meta m:http-equiv=\"Content-Type\"/></head></html>",
    ];
    for &src in suppress {
        let doc = parse(src).unwrap();
        assert!(
            !x(&doc).contains("charset=UTF-8"),
            "{:?}",
            std::str::from_utf8(src)
        );
    }
    // p17/p18/p20: another http-equiv, no http-equiv, or an UPPERCASE
    // element name all still get the injection.
    let inject: &[&[u8]] = &[
        b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><head>\
              <meta http-equiv=\"X-Frame\" content=\"x\"/></head></html>",
        b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><meta name=\"y\"/></head></html>",
        b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><head>\
              <META http-equiv=\"Content-Type\"/></head></html>",
    ];
    for &src in inject {
        let doc = parse(src).unwrap();
        assert!(
            x(&doc).contains("charset=UTF-8"),
            "{:?}",
            std::str::from_utf8(src)
        );
    }
}

#[test]
fn xhtml_c8_promotes_name_to_id() {
    // C.8 (:1348-1364) — only on the nine "named" elements, and never when
    // an `id` is present or the attribute is namespace-bound.
    for e in [
        "a", "p", "div", "img", "map", "applet", "form", "frame", "iframe",
    ] {
        let doc = parse(
            format!("<r xmlns=\"http://www.w3.org/1999/xhtml\"><{e} name=\"n\"/></r>").as_bytes(),
        )
        .unwrap();
        assert!(
            x(&doc).contains(&format!("<{e} name=\"n\" id=\"n\"")),
            "{e}: {}",
            x(&doc)
        );
    }
    // p34 — a `span` is not in the list.
    let span = parse(b"<r xmlns=\"http://www.w3.org/1999/xhtml\"><span name=\"n\"/></r>").unwrap();
    assert!(!x(&span).contains(" id=\"n\""));
    // p31 — an existing id wins.
    let both =
        parse(b"<r xmlns=\"http://www.w3.org/1999/xhtml\"><a id=\"i\" name=\"n\"/></r>").unwrap();
    assert_eq!(x(&both).matches(" id=\"i\"").count(), 1);
    assert!(!x(&both).contains(" id=\"n\""));
    // p45 — a namespace-bound `name` is not tracked at all.
    let nsed = parse(
        b"<r xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:u=\"urn:u\">\
              <a u:name=\"n\"/></r>",
    )
    .unwrap();
    assert!(!x(&nsed).contains(" id=\"n\""));
    // The promoted value is escaped like any attribute content.
    let esc =
        parse(b"<r xmlns=\"http://www.w3.org/1999/xhtml\"><a name=\"a&lt;b&amp;c\"/></r>").unwrap();
    assert!(x(&esc).contains(" id=\"a&lt;b&amp;c\""));
}

#[test]
fn xhtml_c7_mirrors_lang_and_xml_lang() {
    // p41/p42/p44 — one of the two gains the other's spelling.
    let plain = parse(b"<r xmlns=\"http://www.w3.org/1999/xhtml\"><p lang=\"en\"/></r>").unwrap();
    assert!(x(&plain).contains("<p lang=\"en\" xml:lang=\"en\">"));
    let xml = parse(b"<r xmlns=\"http://www.w3.org/1999/xhtml\"><p xml:lang=\"en\"/></r>").unwrap();
    assert!(x(&xml).contains("<p xml:lang=\"en\" lang=\"en\">"));
    // p43 — BOTH present: nothing is written.
    let both =
        parse(b"<r xmlns=\"http://www.w3.org/1999/xhtml\"><p lang=\"e\" xml:lang=\"f\"/></r>")
            .unwrap();
    let out = x(&both);
    assert!(!out.contains("xml:lang=\"e\"") && !out.contains(" lang=\"f\""));
}

#[test]
fn xhtml_empty_boolean_attribute_takes_its_own_name() {
    // 2.11.9-only arm (:1334-1341): an EMPTY, non-namespaced boolean
    // attribute dumps `name="name"`. Probes b01-b13.
    let doc = parse(
        b"<r xmlns=\"http://www.w3.org/1999/xhtml\"><input disabled=\"\" \
              checked=\"\" readonly=\"\" nowrap=\"x\" value=\"\"/></r>",
    )
    .unwrap();
    let out = x(&doc);
    assert!(out.contains("disabled=\"disabled\""), "{out}");
    assert!(out.contains("checked=\"checked\""), "{out}");
    assert!(out.contains("readonly=\"readonly\""), "{out}");
    // A NON-empty value keeps its own value; a non-boolean empty one too.
    assert!(out.contains("nowrap=\"x\""), "{out}");
    assert!(out.contains("value=\"\""), "{out}");
    // p08 — a namespaced boolean attribute is left alone.
    let nsed = parse(
        b"<r xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:u=\"urn:u\">\
              <input u:disabled=\"\"/></r>",
    )
    .unwrap();
    assert!(x(&nsed).contains("u:disabled=\"\""));
}

#[test]
fn xhtml_html_root_gains_the_default_namespace() {
    // A.3.1.1 3/ (:1466-1473) — only with NO namespace AND NO declarations.
    let bare = parse(b"<html><head><title/></head></html>").unwrap();
    assert_eq!(
        x(&bare)
            .matches(" xmlns=\"http://www.w3.org/1999/xhtml\"")
            .count(),
        1
    );
    // h01 — a declaration on the root suppresses the injected one.
    let decl = parse(b"<html xmlns:foo=\"urn:f\"><head><title/></head></html>").unwrap();
    assert!(x(&decl).contains("xmlns:foo=\"urn:f\""));
    assert!(!x(&decl).contains(" xmlns=\"http://www.w3.org/1999/xhtml\""));
    // p12 — a PREFIXED html is bound, so the injection does not apply.
    let pref =
        parse(b"<h:html xmlns:h=\"http://www.w3.org/1999/xhtml\"><h:head/></h:html>").unwrap();
    assert!(!x(&pref).contains(" xmlns=\""));
}

#[test]
fn xhtml_indent_format_matches_the_xml_path() {
    // p62 — indent="yes" indents, the meta at the head's child level.
    let doc = parse(
        b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><title/></head>\
              <body><br/><p/></body></html>",
    )
    .unwrap();
    let mut o = doctype_opts(Some(XH_STRICT), None);
    o.indent_format = true;
    let expected = format!(
        "<?xml version=\"1.0\"?>\n\
             <!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Strict//EN\" \"\">\n\
             <html xmlns=\"http://www.w3.org/1999/xhtml\">\n  \
             <head>\n    {META_UTF8}\n    <title></title>\n  </head>\n  \
             <body>\n    <br />\n    <p></p>\n  </body>\n</html>\n"
    );
    assert_eq!(s(&doc, &o), expected);
    // p61 — a TEXT child unformats the subtree (XHTML checks TEXT only).
    let texty = parse(b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><p>t</p></body></html>")
        .unwrap();
    let mut o2 = doctype_opts(Some(XH_STRICT), None);
    o2.indent_format = true;
    assert_eq!(
        s(&texty, &o2),
        "<?xml version=\"1.0\"?>\n\
             <!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Strict//EN\" \"\">\n\
             <html xmlns=\"http://www.w3.org/1999/xhtml\">\n  \
             <body>\n    <p>t</p>\n  </body>\n</html>\n"
    );
}

#[test]
fn xhtml_needs_an_element_root_and_a_doctype() {
    // transform.c:6087/6140 — the subset (and with it the XHTML path)
    // exists only when there is an element root AND an id is set.
    let mut text_only = Document::new();
    let root = text_only.root();
    text_only.push_text(root, "just text");
    let out = x(&text_only);
    assert!(!out.contains("<!DOCTYPE"));
    assert!(!out.contains("Content-Type"));
    // No ids at all: the plain XML path.
    let doc = parse(b"<html xmlns=\"http://www.w3.org/1999/xhtml\"><br/></html>").unwrap();
    let plain = s(&doc, &SaveOptions::default());
    assert!(!plain.contains("<!DOCTYPE"));
    assert!(plain.contains("<br/>"));
}
