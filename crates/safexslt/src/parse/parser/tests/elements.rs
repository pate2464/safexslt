//! Tests: elements.

use super::*;

/// parser.c:9600 — the ATTRIBUTE road carries an extra `for %s` argument
/// (`atts[i+1]`, `atts[i]`, `localname`), and `cur` is where the attribute
/// loop stopped, not where the value ended (probe T2: column 10, the `/`).
#[test]
fn an_undefined_attribute_prefix_names_the_attribute_and_the_element() {
    let (code, rows) = ns_block("<r a:b=\"1\"></c>\n");
    assert_eq!(code, "TAG_NAME_MISMATCH");
    assert_eq!(
        rows,
        vec![
            "namespace error : Namespace prefix a for b on r is not defined".to_string(),
            "<r a:b=\"1\"></c>".to_string(),
            "          ^".to_string(),
            "Entity: line 1: parser error : Opening and ending tag mismatch: r line 1 and c"
                .to_string(),
            "<r a:b=\"1\"></c>".to_string(),
            "               ^".to_string(),
        ]
    );
}

/// parser.c:8872 — the END tag takes `xmlParseNameAndCompare` when the START tag had NO prefix, so
/// a malformed end name raises NOTHING. PROBED E3: `<r><a></a:b:c></r>` answers ONE block, the
/// mismatch — while E6 (`<r><p:a></p:b:c></r>`, a prefixed start tag) answers the QName block in
/// front of it.
#[test]
fn an_unprefixed_start_tag_hides_the_end_tag_s_malformed_qname() {
    let (code, rows) = ns_block("<r><a></a:b:c></r>\n");
    assert_eq!(code, "TAG_NAME_MISMATCH");
    assert_eq!(rows.len(), 3, "the end tag raised no namespace block");
    assert_eq!(
        rows[0],
        "Entity: line 1: parser error : Opening and ending tag mismatch: a line 1 and a:b:c"
    );
}

/// `Opening and ending tag mismatch: %s line %d and %s` (parser.c:9448, our code
/// `TAG_NAME_MISMATCH`). PROBED B1/B3/B4/B5/B6/B11 and `probe2.py` C1/C7/C8/C9: the three arguments
/// are `ctxt->name` (the start tag's LOCAL name), `tag->line` (the line its `<` sat on) and the end
/// tag's name — the RAW Nmtoken when the start tag had no prefix, the LOCAL name when it did, or
/// `unparsable`. The raise is AFTER `NEXT1`, so the caret sits one past the end tag's `>` and the
/// block's line is counted there too.
#[test]
fn the_end_tag_mismatch_block_names_both_tags() {
    let block = |s: &str| match parse(s.as_bytes()) {
        Err(Error::XmlBlock(code, rows)) => (code, rows),
        other => panic!("expected XmlBlock, got {other:?} for {s:?}"),
    };

    // B1 — `<a></b>`: "a", line 1, "b". `</b>`'s `>` is at column 9, so the
    // caret sits at column 10.
    let (code, rows) = block("<r><a></b></r>");
    assert_eq!(code, "TAG_NAME_MISMATCH");
    assert_eq!(
        rows,
        vec![
            "Entity: line 1: parser error : Opening and ending tag mismatch: a line 1 and b"
                .to_string(),
            "<r><a></b></r>".to_string(),
            "          ^".to_string(),
        ]
    );

    // C1 — the start tag has NO prefix, so `xmlParseNameAndCompare` reports
    // the WHOLE raw Nmtoken ("a:b"), not its local part. `>` is at column 11.
    let (_, rows) = block("<r><a></a:b></r>");
    assert_eq!(
        rows,
        vec![
            "Entity: line 1: parser error : Opening and ending tag mismatch: a line 1 and a:b"
                .to_string(),
            "<r><a></a:b></r>".to_string(),
            "            ^".to_string(),
        ]
    );

    // B11 — the same road with a double colon: the raw name is "a:b:c".
    let (_, rows) = block("<r><a></a:b:c></r>");
    assert_eq!(
        rows[0],
        "Entity: line 1: parser error : Opening and ending tag mismatch: a line 1 and a:b:c"
    );
    assert_eq!(rows[2], "              ^"); // `>` at column 13 → caret at 14

    // B3 — the start tag HAS a prefix, so the C reports the LOCAL name "b".
    let (_, rows) = block("<r><p:a xmlns:p=\"urn:p\"></p:b></r>");
    assert_eq!(
        rows[0],
        "Entity: line 1: parser error : Opening and ending tag mismatch: a line 1 and b"
    );

    // B4 — the LOCAL names match but the PREFIXES differ: the C still raises,
    // and reports the local name "a" (`xmlParseQNameAndCompare`, parser.c:8541).
    let (_, rows) = block("<r><p:a xmlns:p=\"urn:p\"></a></r>");
    assert_eq!(
        rows[0],
        "Entity: line 1: parser error : Opening and ending tag mismatch: a line 1 and a"
    );

    // B6 — no name at all after `</`: the C substitutes "unparsable"
    // (parser.c:9446). `>` is at column 5 → caret at 6.
    let (_, rows) = block("<a></>");
    assert_eq!(
            rows,
            vec![
                "Entity: line 1: parser error : Opening and ending tag mismatch: a line 1 and unparsable"
                    .to_string(),
                "<a></>".to_string(),
                "      ^".to_string(),
            ]
        );

    // B5 — the block's LINE is counted at `cur` (line 3, `</b>`'s own line)
    // while the message's line is `tag->line` (2, where `<a>` sits).
    let (_, rows) = block("<r>\n<a>\n</b>\n</r>");
    assert_eq!(
        rows,
        vec![
            "Entity: line 3: parser error : Opening and ending tag mismatch: a line 2 and b"
                .to_string(),
            "</b>".to_string(),
            "    ^".to_string(),
        ]
    );

    // C7 — a start tag that SPANS lines is still blamed for the line of its
    // `<` (parser.c:9769 captures `ctxt->input->line` before the tag), even
    // though the block's own line is 2.
    let (_, rows) = block("<r><a\n  x=\"1\"></b></r>");
    assert_eq!(
        rows,
        vec![
            "Entity: line 2: parser error : Opening and ending tag mismatch: a line 1 and b"
                .to_string(),
            "  x=\"1\"></b></r>".to_string(),
            "            ^".to_string(),
        ]
    );
}

/// The START-tag road splits a malformed QName the same way, so `a:b:` becomes prefix "a" / local
/// "b:": the undefined-prefix namespace message names "b:" and the mismatch's FIRST argument is the
/// split local. PROBED N6 and our probes.
#[test]
fn a_malformed_start_tag_splits_its_prefix_and_local() {
    let (code, rows) = ns_block("<r><a:b:></r>\n");
    assert_eq!(code, "TAG_NAME_MISMATCH");
    assert_eq!(
        rows,
        vec![
            "namespace error : Failed to parse QName 'a:b:'".to_string(),
            "<r><a:b:></r>".to_string(),
            "       ^".to_string(),
            "namespace error : Namespace prefix a on b: is not defined".to_string(),
            "<r><a:b:></r>".to_string(),
            "        ^".to_string(),
            "Entity: line 1: parser error : Opening and ending tag mismatch: b: line 1 and r"
                .to_string(),
            "<r><a:b:></r>".to_string(),
            "             ^".to_string(),
            "Entity: line 2: parser error : Premature end of data in tag r line 1".to_string(),
            "".to_string(),
            "^".to_string(),
        ]
    );
}

/// The START-TAG road's THREE unported attribute messages. PROBED A7/W1-W8 and `probe2.py` S1-S12,
/// T1-T4: every shape below was SEEN on the judge, byte-for-byte.
///
/// The C's control flow (parser-2.11.9.c): `xmlParseAttribute2` fatals
/// (:8968-8971 AttValue / :9130-9134 the name) and hands back NULL, so
/// `xmlParseStartTag2` fatals XML_ERR_INTERNAL_ERROR and BREAKS out of the
/// attribute loop (:9302-9306) WITHOUT consuming the `>`; `xmlParseElementStart`
/// then either closes the tag on `/>` / `>` (:10053-10086) or fatals
/// "Couldn't find end of Start Tag" (:10087-10090) and returns -1, which
/// `xmlParseContentInternal`'s loop IGNORES (:9893).
#[test]
fn a_failed_attribute_records_its_block_and_keeps_parsing() {
    let block = |s: &str| match parse(s.as_bytes()) {
        Err(Error::XmlBlock(code, rows)) => (code, rows),
        other => panic!("expected XmlBlock, got {other:?} for {s:?}"),
    };

    // A7 — `<r>\n<a/>\n<b/>\n<c attr=\n</r>\n`: THREE blocks, ALL at `cur` =
    // the `<` of `</r>` (offset 23), because `SKIP_BLANKS` after the `=` ate
    // the LF (:8607 in the 2.16 tree / :9154 here). The middle block is the
    // `xmlFatalErr(code, info)` road, so it carries a BLANK row.
    let (code, rows) = block("<r>\n<a/>\n<b/>\n<c attr=\n</r>\n");
    assert_eq!(code, "ATTRIBUTE_NOT_STARTED");
    assert_eq!(
            rows,
            vec![
                "Entity: line 5: parser error : AttValue: \" or ' expected".to_string(),
                "</r>".to_string(),
                "^".to_string(),
                "Entity: line 5: parser error : internal error: xmlParseStartTag: problem parsing attributes"
                    .to_string(),
                String::new(),
                "</r>".to_string(),
                "^".to_string(),
                "Entity: line 5: parser error : Couldn't find end of Start Tag c line 4".to_string(),
                "</r>".to_string(),
                "^".to_string(),
            ]
        );

    // W2 — no LF after the `=`, so `cur` stays mid-line on line 4.
    let (_, rows) = block("<r>\n<a/>\n<b/>\n<c attr=</r>");
    assert_eq!(
        rows[0],
        "Entity: line 4: parser error : AttValue: \" or ' expected"
    );
    assert_eq!(rows[1], "<c attr=</r>");
    assert_eq!(rows[2], "        ^");
    assert_eq!(rows[4], String::new());
    assert_eq!(
        rows[7],
        "Entity: line 4: parser error : Couldn't find end of Start Tag c line 4"
    );

    // W8 — the ATTRIBUTE NAME is what fails (`error parsing attribute name`
    // is a `xmlFatalErrMsg`, so NO blank row), then the same internal-error
    // block and the same "Couldn't find end of Start Tag".
    let (_, rows) = block("<r>\n<c =\n</r>");
    assert_eq!(
            rows,
            vec![
                "Entity: line 2: parser error : error parsing attribute name".to_string(),
                "<c =".to_string(),
                "   ^".to_string(),
                "Entity: line 2: parser error : internal error: xmlParseStartTag: problem parsing attributes"
                    .to_string(),
                String::new(),
                "<c =".to_string(),
                "   ^".to_string(),
                "Entity: line 2: parser error : Couldn't find end of Start Tag c line 2".to_string(),
                "<c =".to_string(),
                "   ^".to_string(),
            ]
        );

    // T3 — `<c b=\n/>`: the tag DOES close on `/>`, so only TWO blocks and
    // no "Couldn't find end of Start Tag" (:10053-10077).
    let (_, rows) = block("<c b=\n/>");
    // block 1 = 3 rows (`xmlFatalErrMsg`), block 2 = 4 rows (the blank).
    assert_eq!(rows.len(), 7);
    assert_eq!(
        rows[3],
        "Entity: line 2: parser error : internal error: xmlParseStartTag: problem parsing attributes"
    );
    assert_eq!(rows[4], String::new());

    // W6 — the failed tag is NESTED and the document still has content after
    // it: the walk carries on from the same offset, closes `</r>` and then
    // finds `<t>` as Extra content (parser.c:9893 ignores the -1).
    let (_, rows) = block("<r>\n<c attr=\n</r>\n<t>z</t>\n</r>");
    // 3 blocks (3 + 4 + 3 rows) then the Extra-content block.
    assert_eq!(rows.len(), 13);
    assert_eq!(
        rows[10],
        "Entity: line 4: parser error : Extra content at the end of the document"
    );
}

/// A failed attribute must NOT leave the parse spinning: the
/// element is never pushed, so the caller's content loop breaks on the `</`
/// (nameNr is back to the parent's) instead of re-entering `parse_element`.
#[test]
fn a_failed_start_tag_never_re_enters_the_content_loop() {
    // `<r><c b=x></r>`: after the break `cur` is the `x`, so the content loop
    // reads it as CHARACTER DATA and then closes `</r>` — the tree still
    // carries `r`, and the document is rejected on the recorded diag.
    let e = parse("<r><c b=x></r>".as_bytes()).unwrap_err();
    match e {
        Error::XmlBlock(code, _) => assert_eq!(code, "ATTRIBUTE_NOT_STARTED"),
        other => panic!("expected XmlBlock, got {other:?}"),
    }
}

#[test]
fn attributes_basic() {
    let doc = ok("<a x=\"1\" y='2'>t</a>");
    let a = root_element(&doc);
    assert_eq!(doc.attributes(a).len(), 2);
    assert_eq!(doc.get(doc.attributes(a)[0]).name, "x");
    assert_eq!(doc.get(doc.attributes(a)[0]).value.as_deref(), Some("1"));
    assert_eq!(doc.get(doc.attributes(a)[1]).name, "y");
    assert_eq!(doc.attribute(a, "x"), Some(doc.attributes(a)[0]));
}

#[test]
fn attribute_errors() {
    err("<a x>"); // no value
    err("<a x=>"); // no quote
    err("<a x=\"1\""); // unterminated
    err("<a x=\"a<b\">"); // '<' in value
    err("<a x=\"1\"x=\"2\">"); // not whitespace-separated
    err("<a x=\"1\" x=\"1\"></a>"); // duplicate (handled by element errors below)
}

/// The start-tag lists are Parser scratch buffers REUSED across tags, not a
/// fresh `Vec` per tag: each tag clears them at entry and drains them into
/// nodes at the element, so a document with several sibling tags carrying
/// attributes and declarations builds the same tree as one tag at a time —
/// no leftover lands on a later element, and a repeated attribute NAME on a
/// SIBLING tag is not a duplicate (the dedup list is per tag).
#[test]
fn tag_scratch_lists_are_reused_across_tags_without_leaking() {
    let doc = ok(
        "<r xmlns:p=\"urn:p\" a=\"1\"><s b=\"2\" xmlns:q=\"urn:q\" p:c=\"3\">t</s><u a=\"4\"/></r>",
    );
    let r = root_element(&doc);
    // r: its own attribute and declaration only.
    assert_eq!(doc.attributes(r).len(), 1);
    assert_eq!(doc.get(doc.attributes(r)[0]).name, "a");
    assert_eq!(doc.get(doc.attributes(r)[0]).value.as_deref(), Some("1"));
    assert_eq!(doc.namespace_declarations(r).len(), 1);
    assert_eq!(doc.get(doc.namespace_declarations(r)[0]).name, "p");
    // s: its own attribute (b) and declaration (q); the prefixed attribute
    // c resolves through ANCESTOR r's declaration — the reused buffers must
    // not disturb the prefix scope.
    let s = doc.children(r)[0];
    assert_eq!(doc.attributes(s).len(), 2);
    assert_eq!(doc.get(doc.attributes(s)[0]).name, "b");
    let c = doc.attributes(s)[1];
    assert_eq!(doc.get(c).name, "c");
    assert_eq!(doc.namespace_uri(c), Some("urn:p"));
    assert_eq!(doc.namespace_declarations(s).len(), 1);
    assert_eq!(doc.get(doc.namespace_declarations(s)[0]).name, "q");
    // u: repeats r's attribute NAME — the per-tag dedup list makes it NOT a
    // duplicate; a scratch list that survived across tags would reject it.
    let u = doc.children(r)[1];
    assert_eq!(doc.attributes(u).len(), 1);
    assert_eq!(doc.get(doc.attributes(u)[0]).name, "a");
    assert_eq!(doc.get(doc.attributes(u)[0]).value.as_deref(), Some("4"));
}

#[test]
fn duplicate_attribute_fatal() {
    err("<a x=\"1\" x=\"2\"/>");
    err("<a x:p=\"1\" x:p=\"2\"/>");
}

#[test]
fn duplicate_attribute_key_is_the_prefix_local_pair() {
    // The dedup compares the (prefix, local) pair against the collected
    // attributes — the malformed-QName fallback produces an unprefixed local
    // that STARTS with ':' (":x"), which the old `format!("{p}:{local}")` key
    // also caught; the pair must catch it too, and a different pair must not.
    err("<a :x=\"1\" :x=\"2\"/>");
    // `:x` (unprefixed, local ":x") and `y:x` (prefix y, local x) are
    // different pairs — the undefined y prefix is a TOLERATED namespace
    // error, so the document parses.
    ok("<a :x=\"1\" y:x=\"2\"/>");
}

/// [`Parser::line_at`] — the LAZY line the start tag's error messages compute:
/// 1 plus the LFs from the start of the input, the line [`Parser::line`] gives
/// at the tag's `<` (probes B5/C7 pin the multi-line shapes).
#[test]
fn line_at_matches_the_eager_line() {
    let p = Parser::new("a\nb\nc".chars().collect(), None, XSLT_PARSE_OPTIONS);
    assert_eq!(p.line_at(0), 1);
    assert_eq!(p.line_at(2), 2, "pos 2 sits after one LF");
    assert_eq!(p.line_at(4), 3);
}

/// The text of an entity has lines of its own, which don't count in the document. Its nodes have
/// the line in the file of an external entity, and none in an internal one.
#[test]
fn the_text_of_an_entity_has_its_own_lines() {
    let dir = scratch("ent_lines");
    write_file(&dir, "f.ent", "\n<x/>\n&i;\n<y/>\n");
    let base = dir.join("doc.xml");
    let doc = parse_at(
        b"<!DOCTYPE r [\n<!ENTITY i \"\n<i/>\n\"><!ENTITY f SYSTEM \"f.ent\">]>\n<r>&i;\n<a/>&f;<b/></r>",
        base.to_str(),
        XSLT_PARSE_OPTIONS,
    )
    .unwrap();
    let lines: Vec<(String, u32)> = doc
        .children(root_element(&doc))
        .iter()
        .map(|&n| doc.get(n))
        .filter(|n| n.kind == NodeKind::Element)
        .map(|n| (n.name.clone(), n.line))
        .collect();
    let expected = [("i", 0), ("a", 6), ("x", 2), ("i", 0), ("y", 4), ("b", 6)];
    assert_eq!(lines, expected.map(|(name, line)| (name.to_string(), line)));
}

#[test]
fn attribute_value_normalization() {
    // literal tab/LF/CR → space; CRLF → one space; no collapsing.
    let doc = ok("<a x=\"a\tb\">t</a>");
    let a = root_element(&doc);
    assert_eq!(doc.get(doc.attributes(a)[0]).value.as_deref(), Some("a b"));

    let doc = ok("<a x=\"a\r\nb\">t</a>");
    let a = root_element(&doc);
    assert_eq!(doc.get(doc.attributes(a)[0]).value.as_deref(), Some("a b"));

    let doc = ok("<a x=\"a  b\">t</a>");
    let a = root_element(&doc);
    // spaces are kept (no DTD → no collapse).
    assert_eq!(doc.get(doc.attributes(a)[0]).value.as_deref(), Some("a  b"));

    // a character reference is NOT re-normalized: &#9; stays a tab.
    let doc = ok("<a x=\"a&#9;b\">t</a>");
    let a = root_element(&doc);
    assert_eq!(doc.get(doc.attributes(a)[0]).value.as_deref(), Some("a\tb"));
}

#[test]
fn attribute_value_scan_ahead_fast_path() {
    // A value with nothing the per-character loop would special-case before
    // its closing quote is copied whole in one exactly-sized allocation;
    // every answer must match the loop it replaces.
    let value = |s: &str| {
        let doc = ok(s);
        doc.get(doc.attributes(root_element(&doc))[0]).value.clone()
    };
    // A long pure value: past 32 bytes, where the loop grew its buffer
    // three times (8 → 16 → 32).
    let long = "abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-_./:";
    assert_eq!(
        value(&format!("<a x=\"{}\"/>", long)).as_deref(),
        Some(long)
    );
    // Empty value.
    assert_eq!(value("<a x=\"\"/>").as_deref(), Some(""));
    // The other quote character is not special inside this value.
    assert_eq!(value("<a x=\"it's\"/>").as_deref(), Some("it's"));
    // Characters >= 0x80 are pushed verbatim by both paths.
    assert_eq!(value("<a x=\"café→ü\"/>").as_deref(), Some("café→ü"));
    // '&' routes to the loop: entity expansion, inserted verbatim.
    assert_eq!(value("<a x=\"a&amp;b\"/>").as_deref(), Some("a&b"));
    // Character references too — never re-normalized.
    assert_eq!(value("<a x=\"a&#38;b\"/>").as_deref(), Some("a&b"));
    // Whitespace routes to the loop: tab becomes a space, runs kept (no DTD).
    assert_eq!(value("<a x=\"a b\tc\"/>").as_deref(), Some("a b c"));
    // A normalizing (declared) type with a pure value: nothing to collapse.
    let doc = ok("<!DOCTYPE a [<!ATTLIST a i ID #IMPLIED>]><a i=\"x\"/>");
    assert_eq!(
        doc.get(doc.attributes(root_element(&doc))[0])
            .value
            .as_deref(),
        Some("x")
    );
}

#[test]
fn namespaces_basic() {
    let doc = ok("<a xmlns=\"urn:d\"><b/></a>");
    let a = root_element(&doc);
    assert_eq!(doc.namespace_uri(a), Some("urn:d"));
    let b = doc.children(a)[0];
    assert_eq!(doc.get(b).name, "b");
    assert_eq!(doc.namespace_uri(b), Some("urn:d"));
}

#[test]
fn namespaces_prefixed_and_local_names() {
    let doc = ok("<x:r xmlns:x=\"urn:x\" xmlns=\"urn:d\" a=\"1\">t</x:r>");
    let r = root_element(&doc);
    // a bound prefix stores the local name.
    assert_eq!(doc.get(r).name, "r");
    assert_eq!(doc.namespace_uri(r), Some("urn:x"));
    // the unprefixed attribute does not inherit the default namespace.
    let attr = doc.attributes(r)[0];
    assert_eq!(doc.get(attr).name, "a");
    assert_eq!(doc.namespace_uri(attr), None);
    // both declarations are kept.
    assert_eq!(doc.namespace_declarations(r).len(), 2);
}

#[test]
fn namespaces_undefined_prefix_keeps_qname() {
    // main document: undefined prefix is an ERROR → TOLERATED, libxml2 logs
    // to stderr but continues parsing. The node keeps the full qualified
    // name with no binding.
    let doc = ok("<x:r/>");
    let r = root_element(&doc);
    assert_eq!(doc.get(r).name, "x:r");
    assert_eq!(doc.namespace_uri(r), None);

    let doc = ok("<a x:attr=\"1\"/>");
    let a = root_element(&doc);
    let attr = doc.attributes(a)[0];
    assert_eq!(doc.get(attr).name, "x:attr");
    assert_eq!(doc.namespace_uri(attr), None);

    // inside entity content the error is tolerated and
    // the node keeps the full qualified name with no binding.
    let doc = ok("<!DOCTYPE a [<!ENTITY e \"<x:r>INT</x:r>\">]><a>&e;</a>");
    let a = root_element(&doc);
    let r = doc.children(a)[0];
    assert_eq!(doc.get(r).name, "x:r");
    assert_eq!(doc.namespace_uri(r), None);
    // ... and so is the attribute (probe 102-style).
    let doc = ok("<!DOCTYPE a [<!ENTITY e \"<r x:attr='1'/>\">]><a>&e;</a>");
    let a = root_element(&doc);
    let r = doc.children(a)[0];
    let attr = doc.attributes(r)[0];
    assert_eq!(doc.get(attr).name, "x:attr");
    assert_eq!(doc.namespace_uri(attr), None);
}

#[test]
fn namespaces_attribute_prefix() {
    let doc = ok("<a xmlns:p=\"urn:p\" p:attr=\"v\"/>");
    let a = root_element(&doc);
    let attr = doc.attributes(a)[0];
    assert_eq!(doc.get(attr).name, "attr"); // local name, bound
    assert_eq!(doc.namespace_uri(attr), Some("urn:p"));

    // undefined attribute prefix: ERROR → TOLERATED, libxml2 logs to stderr
    // but continues parsing. The attribute keeps the full QName.
    let doc = ok("<a p:attr=\"v\"/>");
    let a = root_element(&doc);
    let attr = doc.attributes(a)[0];
    assert_eq!(doc.get(attr).name, "p:attr");
    assert_eq!(doc.namespace_uri(attr), None);

    // inside entity content it is tolerated and keeps the full QName.
    let doc = ok("<!DOCTYPE a [<!ENTITY e \"<a p:attr='v'/>\">]><a>&e;</a>");
    let root = root_element(&doc);
    let inner = doc.children(root)[0];
    let attr = doc.attributes(inner)[0];
    assert_eq!(doc.get(attr).name, "p:attr");
    assert_eq!(doc.namespace_uri(attr), None);
}

#[test]
fn namespaces_xml_prefix() {
    let doc = ok("<a xml:space=\"preserve\" xml:lang=\"en\"/>");
    let a = root_element(&doc);
    for &attr in doc.attributes(a) {
        assert_eq!(doc.namespace_uri(attr), Some(XML_NS_URI));
    }
    assert_eq!(doc.get(doc.attributes(a)[0]).name, "space");
    assert_eq!(doc.get(doc.attributes(a)[1]).name, "lang");
}

#[test]
fn namespaces_duplicate_declaration_fatal() {
    err("<a xmlns:x=\"urn:1\" xmlns:x=\"urn:2\"/>");
    err("<a xmlns=\"urn:1\" xmlns=\"urn:2\"/>");
    // redeclaring an ancestor's prefix on a descendant is fine.
    ok("<a xmlns:x=\"urn:1\"><b xmlns:x=\"urn:2\"/></a>");
}

/// The in-scope declaration stack (libxml2's `nsTab`, parser.c:1593): a
/// declaration is visible from its element down to its descendants, and
/// leaves the scope when the element closes — the end tag (parser.c:9730) or
/// a self-closing `/>` (parser.c:10068-10069). The innermost declaration
/// wins (rebinding), exactly like `xmlGetNamespace` (parser.c:8751).
#[test]
fn ns_stack_innermost_wins_and_declarations_pop_at_the_close() {
    let doc = ok("<r xmlns:t=\"urn:outer\"><s xmlns:t=\"urn:inner\" t:q=\"1\"/><u t:q=\"2\"/></r>");
    let r = root_element(&doc);
    let s = doc.children(r)[0];
    let u = doc.children(r)[1];
    // s sees its OWN inner declaration...
    let q = doc.attributes(s)[0];
    assert_eq!(doc.get(q).name, "q");
    assert_eq!(doc.namespace_uri(q), Some("urn:inner"));
    // ...u sees the OUTER one again — s's declaration left the scope when
    // s closed, so the stack scan falls through to r's.
    let q2 = doc.attributes(u)[0];
    assert_eq!(doc.get(q2).name, "q");
    assert_eq!(doc.namespace_uri(q2), Some("urn:outer"));
}

/// A self-closing tag's declarations pop when the element closes
/// (parser.c:10068-10069), so a SIBLING never resolves through them — the
/// stack must not keep them after `/>`.
#[test]
fn self_closing_declarations_do_not_leak_to_siblings() {
    let doc = ok("<r><a xmlns:t=\"urn:t\"/><b t:q=\"1\"/></r>");
    let r = root_element(&doc);
    // a declared t on itself — the declaration node stays on a.
    assert_eq!(doc.namespace_declarations(doc.children(r)[0]).len(), 1);
    // b's t:q is NOT bound: a is a sibling, not an ancestor, so the full
    // QName stays and there is no binding. A leaked stack entry would bind
    // urn:t and store the local name "q".
    let q = doc.attributes(doc.children(r)[1])[0];
    assert_eq!(doc.get(q).name, "t:q");
    assert_eq!(doc.namespace_uri(q), None);
}

#[test]
fn namespaces_reserved_declarations_ignored() {
    // xmlns:xml is never kept as a declaration; the xml prefix stays predefined.
    ok("<a xmlns:xml=\"http://www.w3.org/XML/1998/namespace\" xml:space=\"preserve\"/>");
    // an empty default namespace is kept (probe 26 — the reserved-URI
    // checks only run for a non-empty URI, parser.c:9322).
    let doc = ok("<a xmlns=\"\"/>");
    let a = root_element(&doc);
    assert_eq!(doc.namespace_declarations(a).len(), 1);
    // The reserved-URI violations are ERROR-level xmlNsErr —
    // TOLERATED, libxml2 logs to stderr but continues parsing. The
    // declarations are still dropped exactly as libxml2 does (goto next_attr).
    let doc = ok("<a xmlns:x=\"\"/>"); // empty prefixed ns (:9402)
    assert_eq!(doc.namespace_declarations(root_element(&doc)).len(), 0);

    let doc = ok("<a xmlns=\"http://www.w3.org/XML/1998/namespace\"/>"); // :9338
    assert_eq!(doc.namespace_declarations(root_element(&doc)).len(), 0);

    let doc = ok("<a xmlns:p=\"http://www.w3.org/XML/1998/namespace\"/>"); // :9381
    assert_eq!(doc.namespace_declarations(root_element(&doc)).len(), 0);

    let doc = ok("<a xmlns:xml=\"urn:x\"/>"); // wrong URI for the xml prefix (:9370)
    assert_eq!(doc.namespace_declarations(root_element(&doc)).len(), 0);

    let doc = ok("<a xmlns:xmlns=\"urn:x\"/>"); // xmlns prefix redefinition (:9388)
    assert_eq!(doc.namespace_declarations(root_element(&doc)).len(), 0);

    let doc = ok("<a xmlns=\"http://www.w3.org/2000/xmlns/\"/>"); // :9347
    assert_eq!(doc.namespace_declarations(root_element(&doc)).len(), 0);

    let doc = ok("<a xmlns:p=\"http://www.w3.org/2000/xmlns/\"/>"); // :9396
    assert_eq!(doc.namespace_declarations(root_element(&doc)).len(), 0);

    // inside entity content these are tolerated, but the declarations are
    // still dropped exactly as libxml2 does (goto next_attr).
    let doc = ok("<!DOCTYPE a [<!ENTITY e \"<z xmlns:p='' xmlns:q='urn:ok'/>\">]><a>&e;</a>");
    let a = root_element(&doc);
    let z = doc.children(a)[0];
    assert_eq!(doc.get(z).name, "z");
    assert_eq!(doc.namespace_declarations(z).len(), 1);
    assert_eq!(doc.get(doc.namespace_declarations(z)[0]).name, "q");
}

#[test]
fn cross_prefix_attribute_redefined() {
    // XML_NS_ERR_ATTRIBUTE_REDEFINED (parser.c:9619-9624, ERROR):
    // TOLERATED, libxml2 logs to stderr but continues parsing.
    let doc = ok("<a xmlns:p=\"u\" xmlns:q=\"u\" p:x=\"1\" q:x=\"2\"/>");
    assert_eq!(doc.attributes(root_element(&doc)).len(), 2);

    let doc = ok("<a xmlns:p=\"u\"><b xmlns:q=\"u\" p:x=\"1\" q:x=\"2\"/></a>");
    let b = doc.children(root_element(&doc))[0];
    assert_eq!(doc.attributes(b).len(), 2);

    // different URIs are fine
    ok("<a xmlns:p=\"u\" xmlns:q=\"v\" p:x=\"1\" q:x=\"2\"/>");

    // declarations are collected before the check loop → order-independent
    let doc = ok("<a p:x=\"1\" xmlns:p=\"u\" q:x=\"2\" xmlns:q=\"u\"/>");
    assert_eq!(doc.attributes(root_element(&doc)).len(), 2);

    ok("<a b:x=\"1\" xmlns:b=\"u\"/>");
    // unprefixed attributes never trigger it
    ok("<a xmlns:p=\"u\" p:x=\"1\" x=\"2\"/>");

    // inside entity content the error is tolerated
    let doc =
        ok("<!DOCTYPE a [<!ENTITY e \"<r xmlns:p='u' xmlns:q='u' p:x='1' q:x='2'/>\">]><a>&e;</a>");
    let a = root_element(&doc);
    let r = doc.children(a)[0];
    assert_eq!(doc.attributes(r).len(), 2);
}

#[test]
fn end_tag_mismatch() {
    err("<a></b>");
    err("<a:b></a:c>");
    err("<a></a:b>"); // probe 10: prefix mismatch
    err("<a></a:b:c>"); // probe 67: malformed end-tag QName
    err("<a></a");
    // trailing blanks before '>' are fine (parser.c:9560 SKIP_BLANKS).
    ok("<a></a >");
}

#[test]
fn multiple_root_elements_fatal() {
    err("<a/><b/>");
    err("<a/> trailing text");
}

#[test]
fn empty_element_and_self_closing() {
    let doc = ok("<a/>");
    let a = root_element(&doc);
    assert_eq!(doc.children(a).len(), 0);
    assert_eq!(doc.string_value(a), "");
}

#[test]
fn special_attr_values_normalized() {
    // parser.c:4065: a non-CDATA declared type normalizes the value while
    // it is read — leading/trailing spaces dropped, runs collapsed, tabs
    // become spaces.
    let doc = ok("<!DOCTYPE a [<!ATTLIST a i ID #IMPLIED>]><a i=\"  x   y\t z  \"/>");
    assert_eq!(
        doc.get(doc.attributes(root_element(&doc))[0])
            .value
            .as_deref(),
        Some("x y z")
    );
    // Without a declaration the value is untouched (parser.c:4043).
    let doc = ok("<a i=\"  x   y  \"/>");
    assert_eq!(
        doc.get(doc.attributes(root_element(&doc))[0])
            .value
            .as_deref(),
        Some("  x   y  ")
    );
}

#[test]
fn special_attr_qname_must_match() {
    // The lookup is an exact QName match against the raw DTD names
    // (xmlStrQEqual): document p:i does NOT match DTD "i", and vice versa.
    let doc = ok("<!DOCTYPE a [<!ATTLIST a i ID #IMPLIED>]><a xmlns:p=\"urn:p\" p:i=\"  x  \"/>");
    assert_eq!(
        doc.get(doc.attributes(root_element(&doc))[0])
            .value
            .as_deref(),
        Some("  x  ")
    );
    let doc = ok("<!DOCTYPE a [<!ATTLIST a p:i ID #IMPLIED>]><a xmlns:p=\"urn:p\" p:i=\"  x  \"/>");
    assert_eq!(
        doc.get(doc.attributes(root_element(&doc))[0])
            .value
            .as_deref(),
        Some("x")
    );
}

#[test]
fn special_attr_element_must_match() {
    // The element QName must match too: the declaration is for element "a".
    let doc = ok("<!DOCTYPE a [<!ATTLIST a i ID #IMPLIED>]><b i=\"  x  \"/>");
    assert_eq!(
        doc.get(doc.attributes(root_element(&doc))[0])
            .value
            .as_deref(),
        Some("  x  ")
    );
}

#[test]
fn special_attr_cdata_not_normalized() {
    // CDATA entries are cleaned from attsSpecial before the document
    // element is parsed (parser.c:10493) → no normalization.
    let doc = ok("<!DOCTYPE a [<!ATTLIST a c CDATA \"d\">]><a c=\"  p   q  \"/>");
    let a = root_element(&doc);
    // The explicit c also suppresses the default (same name, no prefix).
    assert_eq!(doc.attributes(a).len(), 1);
    assert_eq!(
        doc.get(doc.attributes(a)[0]).value.as_deref(),
        Some("  p   q  ")
    );
}

#[test]
fn id_undefined_prefix_attribute_not_registered() {
    // The split-QName table (dtd->attributes) does NOT match an
    // undefined-prefix document attribute against a prefixed DTD
    // declaration — unlike attsSpecial (which drives normalization and
    // DOES match). The ID is therefore not registered.
    // inside entity content the undefined prefix is tolerated
    let doc =
        ok("<!DOCTYPE a [<!ATTLIST b p:x ID #IMPLIED><!ENTITY e \"<b p:x='1'/>\">]><a>&e;</a>");
    assert_eq!(id_attr(&doc, "1"), None);
    // ... but the value IS normalized (attsSpecial matched), and
    // the undefined-prefix attribute stores its full qualified name.
    let doc = ok(
        "<!DOCTYPE a [<!ATTLIST b p:x ID #IMPLIED><!ENTITY e \"<b p:x='  1  2 '/>\">]><a>&e;</a>",
    );
    let root = root_element(&doc);
    let b = doc.children(root)[0];
    let ax = doc.attributes(b)[0];
    assert_eq!(doc.get(ax).name, "p:x");
    assert_eq!(doc.get(ax).value.as_deref(), Some("1 2"));
}

#[test]
fn id_element_qname_must_match() {
    // Document element is prefix-bound; the DTD declares the bare name.
    let doc = ok("<!DOCTYPE d [<!ATTLIST para label ID #IMPLIED>]>\
             <d xmlns:p=\"urn:p\"><p:para label=\"W1\"/></d>");
    assert_eq!(id_attr(&doc, "W1"), None);
    // Reverse: DTD declares a prefixed element, document uses the bare name.
    let doc = ok("<!DOCTYPE d [<!ATTLIST p:para label ID #IMPLIED>]>\
             <d><para label=\"W1\"/></d>");
    assert_eq!(id_attr(&doc, "W1"), None);
}

#[test]
fn idref_prefixed_element_stored_name_quirk() {
    // xmlIsRef looks the declaration up under the element's STORED name
    // (valid.c:2677) — the local name for a prefix-bound element — so a
    // prefixed ATTLIST declaration is NOT found for IDREFs. xmlIsID uses
    // the full QName (valid.c:2360), so the same declaration DOES work
    // for IDs. libxml2's inconsistency, reproduced as-is.
    let doc = ok("<!DOCTYPE d [<!ATTLIST p:a x IDREF #IMPLIED>]>\
             <d xmlns:p=\"urn:p\"><p:a x=\"1\"/></d>");
    assert_eq!(id_attr(&doc, "1"), None);
    assert!(doc.get_refs("1").is_empty());
    // With ID type instead, xmlIsID's full-QName lookup finds it.
    let doc = ok("<!DOCTYPE d [<!ATTLIST p:a x ID #IMPLIED>]>\
             <d xmlns:p=\"urn:p\"><p:a x=\"1\"/></d>");
    let a = doc.children(root_element(&doc))[0];
    assert_eq!(id_attr(&doc, "1"), Some(doc.attribute(a, "x").unwrap()));
}

#[test]
fn undeclared_general_attribute_rule() {
    // A non-root attribute reference with a PE
    // ref → tolerated; the value skips the reference. (probed
    // p10/p11): the tolerated reference now adds an ENTITY_REF node to the
    // PARENT, BEFORE the element — xmlSAX2Reference → xmlAddChild
    // (ctxt->node = parent while the child's attributes parse, SAX2.c:2518).
    let doc = ok("<!DOCTYPE r [<!ENTITY % pe \"\"> %pe;]><r><b x=\"&e;\">t</b></r>");
    let r = root_element(&doc);
    let kids = doc.children(r);
    assert_eq!(kids.len(), 2);
    assert_eq!(doc.get(kids[0]).kind, NodeKind::EntityRef);
    assert_eq!(doc.get(kids[0]).name, "e");
    assert!(doc.get(kids[0]).value.is_none());
    let b = kids[1];
    assert_eq!(doc.get(b).kind, NodeKind::Element);
    assert_eq!(doc.get(b).name, "b");
    assert_eq!(
        doc.get(doc.attribute(b, "x").unwrap()).value.as_deref(),
        Some("")
    );
    assert_eq!(doc.string_value(b), "t");
    // value-of hides the entity ref, so r's string-value is just "t".
    assert_eq!(doc.string_value(r), "t");
}

#[test]
fn undeclared_general_attribute_ref_node_shapes() {
    // The ENTITY_REF node from a tolerated ATTRIBUTE reference is raised ONLY by the start-tag
    // caller (AttrRefCtx::StartTag), and only when ctxt->node is non-NULL. Each shape below was
    // probed against the real xsltproc with xsl:copy-of.

    // ROOT element: ctxt->node == NULL while its attributes parse → NO node
    // (probed rootattr.xml). The document root keeps only <r>; r keeps its
    // text.
    let doc = ok("<!DOCTYPE r SYSTEM \"nonexistent.dtd\"><r x=\"&e;\">t</r>");
    let r = root_element(&doc);
    let kids = doc.children(r);
    assert_eq!(kids.len(), 1);
    assert_eq!(doc.get(kids[0]).kind, NodeKind::Text);
    assert_eq!(
        doc.get(doc.attribute(r, "x").unwrap()).value.as_deref(),
        Some("")
    );

    // TWO references in one attribute → two nodes, in order, both in the
    // parent before the element.
    let doc = ok("<!DOCTYPE r SYSTEM \"nonexistent.dtd\"><r><b x=\"&e;&f;\">t</b></r>");
    let r = root_element(&doc);
    let kids = doc.children(r);
    assert_eq!(kids.len(), 3);
    assert_eq!(doc.get(kids[0]).kind, NodeKind::EntityRef);
    assert_eq!(doc.get(kids[0]).name, "e");
    assert_eq!(doc.get(kids[1]).kind, NodeKind::EntityRef);
    assert_eq!(doc.get(kids[1]).name, "f");
    assert_eq!(doc.get(kids[2]).kind, NodeKind::Element);

    // TEXT before the element stays put; the ref lands between the text and
    // the element.
    let doc = ok("<!DOCTYPE r SYSTEM \"nonexistent.dtd\"><r>pre<b x=\"&e;\">t</b></r>");
    let r = root_element(&doc);
    let kids = doc.children(r);
    assert_eq!(kids.len(), 3);
    assert_eq!(doc.get(kids[0]).kind, NodeKind::Text);
    assert_eq!(doc.get(kids[0]).value.as_deref(), Some("pre"));
    assert_eq!(doc.get(kids[1]).kind, NodeKind::EntityRef);
    assert_eq!(doc.get(kids[2]).kind, NodeKind::Element);

    // DTD att-value (ATTLIST default): inSubset != 0 → NO node, but the
    // tolerated default still inserts as "".
    let doc = ok("<!DOCTYPE r SYSTEM \"nonexistent.dtd\" \
             [<!ATTLIST b x CDATA \"&e;\">]><r><b>t</b></r>");
    let r = root_element(&doc);
    assert_eq!(doc.children(r).len(), 1); // no EntityRef in r
    let b = doc.children(r)[0];
    assert_eq!(doc.get(b).kind, NodeKind::Element);
    assert_eq!(
        doc.get(doc.attribute(b, "x").unwrap()).value.as_deref(),
        Some("")
    );

    // Nested reference inside a declared entity's replacement text:
    // xmlParseStringEntityRef never raises sax->reference → NO node, and the
    // value is "".
    let doc = ok("<!DOCTYPE r SYSTEM \"nonexistent.dtd\" \
             [<!ENTITY d \"&e;\">]><r><b x=\"&d;\">t</b></r>");
    let r = root_element(&doc);
    assert_eq!(doc.children(r).len(), 1); // no EntityRef in r
    let b = doc.children(r)[0];
    assert_eq!(doc.get(b).kind, NodeKind::Element);
    assert_eq!(
        doc.get(doc.attribute(b, "x").unwrap()).value.as_deref(),
        Some("")
    );
}

// -- ParseOptions integration ------------------------------

#[test]
fn xslt_parse_options_are_all_on() {
    // libxslt/xslt.h:54 — NOENT | DTDLOAD | DTDATTR | NOCDATA.
    let o = XSLT_PARSE_OPTIONS;
    assert!(o.noent && o.dtdload && o.dtdattr && o.nocdata);
}

#[test]
fn line_numbers_of_elements_attributes_and_misc_nodes() {
    // The shape of the oracle probe `target/probe-m34c2/p2.xml`, checked
    // against the real xsltproc (libxml2 2.11.9): an element and its
    // attributes answer the line their START TAG ENDS on — not the line it
    // opens on (SAX2.c:918-926 stamps when the node lands in its parent,
    // which is after `xmlParseStartTag` ate the `>`), and a comment/PI the
    // line their `-->`/`?>` ends on. The document node has none.
    let src = [
        "<?xml version=\"1.0\"?>",           // 1
        "<!DOCTYPE doc [",                   // 2
        "<!ENTITY ent \"line1&#10;line2\">", // 3
        "]>",                                // 4
        "<doc",                              // 5
        "  a=\"1\"",                         // 6
        "  xmlns:n=\"urn:n\">",              // 7
        "  <!-- comment",                    // 8
        "       more -->",                   // 9
        "  <?pi c?>",                        // 10
        "</doc>",                            // 11
    ]
    .join("\n");
    let doc = ok(&src);
    assert_eq!(doc.get(doc.root()).line, 0, "the document node has no line");
    let d = root_element(&doc);
    assert_eq!(
        doc.get(d).line,
        7,
        "<doc> opens on line 5, its tag ends on 7"
    );
    let a = doc.attribute(d, "a").expect("attribute a");
    assert_eq!(
        doc.get(a).line,
        7,
        "an attribute answers its element's line"
    );
    let n = doc
        .namespace_declarations(d)
        .iter()
        .copied()
        .find(|&c| doc.get(c).name == "n")
        .expect("namespace declaration n");
    assert_eq!(doc.get(n).line, 7);
    assert_eq!(doc.get(child_of_kind(&doc, d, NodeKind::Comment)).line, 9);
    assert_eq!(doc.get(child_of_kind(&doc, d, NodeKind::Pi)).line, 10);
    // Text answers the line it ENDS on: SAX2.c:2583-2590 stamps
    // `lastChild->line` after the chars callback, so the blank run between
    // the start tag (line 7) and the comment (line 8) is on line 8.
    assert_eq!(doc.get(child_of_kind(&doc, d, NodeKind::Text)).line, 8);
}

#[test]
fn stamps_count_every_newline() {
    // A plain multi-line document is the common shape (a DocBook closure
    // stamps ~79k nodes): every node but the document node carries the running line.
    let src = "<a>\n  <b/>\n  <c/>\n</a>\n";
    let doc = ok(src);
    assert_eq!(doc.get(doc.root()).line, 0, "the document node has no line");
    let a = root_element(&doc);
    assert_eq!(doc.get(a).line, 1, "<a> ends on line 1");
    let kids = doc.children(a);
    let b = kids
        .iter()
        .copied()
        .find(|&k| doc.get(k).name == "b")
        .expect("element b");
    let c = kids
        .iter()
        .copied()
        .find(|&k| doc.get(k).name == "c")
        .expect("element c");
    assert_eq!(doc.get(b).line, 2);
    assert_eq!(doc.get(c).line, 3);
}

// ---- The attribute-value accumulation cap ----

/// The message of the block libxml2 prints for a parse that stopped on `s`.
fn stop_message(s: &str) -> String {
    match parse(s.as_bytes()) {
        Err(Error::XmlBlock(_, rows)) => rows.first().cloned().unwrap_or_default(),
        Err(Error::Xml(m)) => m,
        Err(other) => panic!("expected a parser error, got {other}"),
        Ok(_) => panic!("expected an error, parsed ok"),
    }
}

/// An attribute value is kept when the file up to its end has no more than the cap.
#[test]
fn an_attribute_value_at_the_cap_is_kept() {
    let len = crate::parse::TEXT_MAX - "<a v=\"\"/>".len();
    let s = format!("<a v=\"{}\"/>\n", "x".repeat(len));
    let doc = ok(&s);
    let a = root_element(&doc);
    let attr = doc.attributes(a)[0];
    assert_eq!(doc.get(attr).value.as_deref().map(str::len), Some(len));
}

/// One byte past the cap is refused. The judge's attribute road dies in xmlParserGrow ("Huge input
/// lookup", parserInternals.c:331-337); the AttValue cap only answers when the lookup does not fire
/// first. Probed.
#[test]
fn an_attribute_value_one_past_the_cap_is_refused() {
    let s = format!("<a v=\"{}\"/>\n", "x".repeat(crate::parse::TEXT_MAX + 1));
    assert!(stop_message(&s).contains("Huge input lookup"));
}

/// `--huge` lifts the attribute cap to XML_MAX_HUGE_LENGTH (1e9) and disables
/// the lookup check, so the judge answers rc 0 on a value past TEXT_MAX.
#[test]
fn huge_lifts_the_attribute_cap() {
    let opts = ParseOptions {
        huge: true,
        ..crate::parse::XSLT_PARSE_OPTIONS
    };
    let s = format!("<a v=\"{}\"/>\n", "x".repeat(crate::parse::TEXT_MAX + 1));
    let doc = crate::parse::parse_at(s.as_bytes(), None, opts)
        .unwrap_or_else(|e| panic!("expected ok under --huge, got {e}"));
    let a = root_element(&doc);
    let attr = doc.attributes(a)[0];
    assert_eq!(
        doc.get(attr).value.as_deref().map(str::len),
        Some(crate::parse::TEXT_MAX + 1)
    );
}
