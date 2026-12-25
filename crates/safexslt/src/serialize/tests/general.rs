//! Tests: general.

use super::*;

// ------------------------------------------------------------------
// The method="text" dump (xsltutils.c:1616-1655).
// ------------------------------------------------------------------

#[test]
fn text_dump_descends_and_concatenates() {
    // The walk reaches text at every depth; element names contribute
    // nothing (:1622 tests the node TYPE only).
    assert_eq!(t(b"<r><a>x</a>mid<b><c>y</c></b></r>"), "xmidy");
}

#[test]
fn text_dump_skips_attributes_comments_pis_and_namespaces() {
    // Attributes hang off `attrs`, not `children`; comments/PIs are not
    // text nodes; namespace declarations live in `ns_defs`.
    assert_eq!(
        t(b"<r xmlns:p=\"urn:p\" a=\"1\">t<!--c--><?pi d?><p:e/></r>"),
        "t"
    );
}

#[test]
fn text_dump_of_text_only_result() {
    // No element names, no declaration: the whole output is the text.
    assert_eq!(t(b"<r>hello</r>"), "hello");
}

#[test]
fn text_dump_with_no_text_nodes_is_empty() {
    assert_eq!(t(b"<r a=\"1\"><e/></r>"), "");
    assert_eq!(t(b"<r/>"), "");
}

#[test]
fn text_dump_walks_top_level_siblings() {
    // Two top-level text nodes concatenate; the climb past a sibling-less
    // node lands on the next sibling (:1641-1653). The parser refuses extra
    // top-level content, so the tree is built by hand (a result tree CAN
    // carry several top-level children — the stylesheet emits them).
    let mut doc = Document::new();
    let a = doc.new_element(doc.root(), "a");
    doc.push_text(a, "x");
    doc.push_comment(doc.root(), "c");
    let b = doc.new_element(doc.root(), "b");
    doc.push_text(b, "y");
    doc.push_text(doc.root(), "tail");
    assert_eq!(String::from_utf8(serialize_text(&doc)).unwrap(), "xytail");
}

#[test]
fn declaration_default() {
    let doc = doc_with_root();
    assert_eq!(
        s(&doc, &SaveOptions::default()),
        "<?xml version=\"1.0\"?>\n<root/>\n"
    );
}

#[test]
fn declaration_variants() {
    let doc = doc_with_root();
    let opts = SaveOptions {
        encoding: Some("windows-1251".to_string()),
        standalone: Some(true),
        ..Default::default()
    };
    assert_eq!(
        s(&doc, &opts),
        "<?xml version=\"1.0\" encoding=\"windows-1251\" standalone=\"yes\"?>\n<root/>\n"
    );
    let opts = SaveOptions {
        standalone: Some(false),
        ..opts.clone()
    };
    assert_eq!(
        s(&doc, &opts),
        "<?xml version=\"1.0\" encoding=\"windows-1251\" standalone=\"no\"?>\n<root/>\n"
    );
    let opts = SaveOptions {
        omit_xml_declaration: true,
        ..opts
    };
    assert_eq!(s(&doc, &opts), "<root/>\n");
}

#[test]
fn empty_document_writes_nothing() {
    // xsltutils.c:1573: result->children == NULL → 0 bytes, no declaration.
    let doc = Document::new();
    assert!(serialize_document(&doc, &SaveOptions::default()).is_empty());
}

#[test]
fn probe_a_nonascii_attr_and_text() {
    // Oracle probe A: `<root attr="café">text café more</root>` →
    // `<?xml version="1.0"?>\n<root attr="caf&#xE9;">text caf\xc3\xa9 more</root>\n`
    let mut doc = Document::new();
    let root = doc.new_element(doc.root(), "root");
    let attr = doc.set_attribute(root, "attr", "café");
    doc.push_text(root, "text café more");
    let out = serialize_document(&doc, &SaveOptions::default());
    let expected =
        b"<?xml version=\"1.0\"?>\n<root attr=\"caf&#xE9;\">text caf\xc3\xa9 more</root>\n";
    assert_eq!(out, expected);
    assert!(attr.node > 0);
}

#[test]
fn pi_null_vs_empty_content() {
    // Probe S: `<?pi?>` → `<?pi?>`, `<?p2 ?>` → `<?p2 ?>`.
    let mut doc = Document::new();
    let root = doc.new_element(doc.root(), "root");
    doc.push_pi(root, "pi", None);
    doc.push_pi(root, "p2", Some(""));
    doc.push_pi(root, "p3", Some("data"));
    assert_eq!(
        s(&doc, &SaveOptions::default()),
        "<?xml version=\"1.0\"?>\n<root><?pi?><?p2 ?><?p3 data?></root>\n"
    );
}

#[test]
fn doclevel_comment_newline_rule() {
    // Probe Q: `<!--before--><root/> <!--after-->` →
    // `<?xml version="1.0"?>\n<!--before-->\n<root/><!--after-->\n` —
    // a top-level comment with a following sibling gets a newline; the
    // last one does not (the trailing \n comes from xsltutils.c:1717).
    let mut doc = Document::new();
    doc.push_comment(doc.root(), "before");
    doc.new_element(doc.root(), "root");
    doc.push_comment(doc.root(), "after");
    assert_eq!(
        s(&doc, &SaveOptions::default()),
        "<?xml version=\"1.0\"?>\n<!--before-->\n<root/><!--after-->\n"
    );
}

#[test]
fn indent_no_suppresses_newlines() {
    // Probe r: indent="no" + document-level comments →
    // `<?xml version="1.0"?>\n<!--b--><doc/><!--a-->` — the declaration's
    // own newline stays (:1695), the comment-sibling (:1711) and trailing
    // (:1717) newlines are gated on indent != 0. Probe u: omit + indent=no
    // → no declaration either.
    let mut doc = Document::new();
    doc.push_comment(doc.root(), "b");
    doc.new_element(doc.root(), "doc");
    doc.push_comment(doc.root(), "a");
    let opts = SaveOptions {
        emit_newlines: false,
        ..Default::default()
    };
    assert_eq!(
        s(&doc, &opts),
        "<?xml version=\"1.0\"?>\n<!--b--><doc/><!--a-->"
    );
    let opts = SaveOptions {
        emit_newlines: false,
        omit_xml_declaration: true,
        ..Default::default()
    };
    assert_eq!(s(&doc, &opts), "<!--b--><doc/><!--a-->");
}

#[test]
fn ns_decls_before_attrs_and_xml_prefix_hidden() {
    // Probe G: `xmlns="urn:d" xmlns:q="urn:q" q:a="1" a="2"
    // xml:space="preserve"` — ns declarations first (nsDef list), then
    // attributes in tree order; the xml-prefixed attribute keeps its
    // prefix from the hidden binding and the hidden decl is never dumped.
    let mut doc = Document::new();
    let root = doc.new_element(doc.root(), "root");
    let def = doc.add_namespace(root, "", "urn:d");
    let q = doc.add_namespace(root, "q", "urn:q");
    doc.set_namespace(root, Some(def));
    let xmlns = doc.xml_namespace();
    let qa = doc.set_attribute(root, "a", "1");
    doc.set_namespace(qa, Some(q));
    doc.set_attribute(root, "a", "2");
    let xs = doc.set_attribute(root, "space", "preserve");
    doc.set_namespace(xs, Some(xmlns));
    doc.push_text(root, "t");
    assert_eq!(
        s(&doc, &SaveOptions::default()),
        "<?xml version=\"1.0\"?>\n<root xmlns=\"urn:d\" xmlns:q=\"urn:q\" q:a=\"1\" a=\"2\" xml:space=\"preserve\">t</root>\n"
    );
}

#[test]
fn nested_default_ns_redeclaration() {
    // Probe V.
    let mut doc = Document::new();
    let root = doc.new_element(doc.root(), "root");
    let d1 = doc.add_namespace(root, "", "urn:d");
    doc.set_namespace(root, Some(d1));
    let c = doc.new_element(root, "c");
    let d2 = doc.add_namespace(c, "", "urn:e");
    doc.set_namespace(c, Some(d2));
    doc.push_text(c, "t");
    assert_eq!(
        s(&doc, &SaveOptions::default()),
        "<?xml version=\"1.0\"?>\n<root xmlns=\"urn:d\"><c xmlns=\"urn:e\">t</c></root>\n"
    );
}

#[test]
fn undefined_prefix_name_verbatim() {
    // An element whose prefix is undefined stores the full qualified name
    // with no binding (tolerated inside entity content) — dumped
    // verbatim, no prefix added.
    let mut doc = Document::new();
    let root = doc.new_element(doc.root(), "root");
    let z = doc.new_element(root, "z:el");
    doc.set_attribute(z, "z:a", "1");
    assert_eq!(
        s(&doc, &SaveOptions::default()),
        "<?xml version=\"1.0\"?>\n<root><z:el z:a=\"1\"/></root>\n"
    );
}

#[test]
fn empty_elements() {
    // Probe W: `<a><b><c/><d>e</d></b></a>` (d is INSIDE b).
    let mut doc = Document::new();
    let a = doc.new_element(doc.root(), "a");
    let b = doc.new_element(a, "b");
    doc.new_element(b, "c");
    let d = doc.new_element(b, "d");
    doc.push_text(d, "e");
    assert_eq!(
        s(&doc, &SaveOptions::default()),
        "<?xml version=\"1.0\"?>\n<a><b><c/><d>e</d></b></a>\n"
    );
}

#[test]
fn attr_hex_refs_for_multibyte_chars() {
    // 2-byte (é), 3-byte (中), 4-byte (😀) — UPPERCASE unpadded hex refs
    // (xmlSerializeHexCharRef).
    let mut doc = Document::new();
    let root = doc.new_element(doc.root(), "root");
    doc.set_attribute(root, "a", "é中😀");
    assert_eq!(
        s(&doc, &SaveOptions::default()),
        "<?xml version=\"1.0\"?>\n<root a=\"&#xE9;&#x4E2D;&#x1F600;\"/>\n"
    );
}

#[test]
fn attr_nonchar_is_per_byte_hex_refs() {
    // U+FFFE is not IS_CHAR → the C code emits a hex ref of the RAW byte
    // and advances one, so each UTF-8 byte becomes its own ref
    // (xmlsave.c:2068-2075). Unreachable via the parser (it rejects
    // noncharacters) — built by hand. Nuance: the LAST byte
    // sits at the string end, where `cur[1] != 0` is false → raw
    // pass-through (xmlsave.c:2029), so the output ends with a raw 0xBE
    // byte, not a hex ref.
    let mut doc = Document::new();
    let root = doc.new_element(doc.root(), "root");
    doc.set_attribute(root, "a", "\u{FFFE}");
    let out = serialize_document(&doc, &SaveOptions::default());
    let mut expected: Vec<u8> = b"<?xml version=\"1.0\"?>\n<root a=\"&#xEF;&#xBF;".to_vec();
    expected.push(0xBE); // raw pass-through at the string end
    expected.extend_from_slice(b"\"/>\n");
    assert_eq!(out, expected);
    // Mid-string the trailing byte IS hex-refed (next byte != NUL):
    let mut doc2 = Document::new();
    let root2 = doc2.new_element(doc2.root(), "root");
    doc2.set_attribute(root2, "a", "\u{FFFE}y");
    assert_eq!(
        s(&doc2, &SaveOptions::default()),
        "<?xml version=\"1.0\"?>\n<root a=\"&#xEF;&#xBF;&#xBE;y\"/>\n"
    );
}

#[test]
fn roundtrip_via_parser() {
    // End-to-end: parse (XSLT options) + serialize reproduces the oracle
    // probe output byte-for-byte.
    let input = b"<?xml version=\"1.0\"?>\n<root a=\"1\" b=\"x &lt; y &quot;q&quot;\">text &amp; more<!--c--><empty/><?pi data?><p:el xmlns:p=\"urn:p\">nested</p:el></root>\n";
    let doc = parse(input).unwrap();
    let out = serialize_document(&doc, &SaveOptions::default());
    let expected = b"<?xml version=\"1.0\"?>\n<root a=\"1\" b=\"x &lt; y &quot;q&quot;\">text &amp; more<!--c--><empty/><?pi data?><p:el xmlns:p=\"urn:p\">nested</p:el></root>\n";
    assert_eq!(out, expected);
}

#[test]
fn indent_format_nested() {
    // Probe T1: `<r><a><b/></a></r>` → 2-space steps, newline after every
    // opening tag, indent before every closing tag.
    let mut doc = Document::new();
    let r = doc.new_element(doc.root(), "r");
    let a = doc.new_element(r, "a");
    doc.new_element(a, "b");
    assert_eq!(
        s(&doc, &indent_opts()),
        "<?xml version=\"1.0\"?>\n<r>\n  <a>\n    <b/>\n  </a>\n</r>\n"
    );
}

#[test]
fn indent_format_text_subtree_is_flat() {
    // Probes T2/T10/T11: a DIRECT text child makes the whole subtree
    // unformatted — flat inside, indented around it.
    let mut doc = Document::new();
    let r = doc.new_element(doc.root(), "r");
    let a = doc.new_element(r, "a");
    doc.push_text(a, "text");
    doc.new_element(a, "b");
    assert_eq!(
        s(&doc, &indent_opts()),
        "<?xml version=\"1.0\"?>\n<r>\n  <a>text<b/></a>\n</r>\n"
    );
    // T11: the text sits one level deeper — only THAT element is flat.
    let mut doc2 = Document::new();
    let r2 = doc2.new_element(doc2.root(), "r");
    let a2 = doc2.new_element(r2, "a");
    let b2 = doc2.new_element(a2, "b");
    doc2.push_text(b2, "text");
    assert_eq!(
        s(&doc2, &indent_opts()),
        "<?xml version=\"1.0\"?>\n<r>\n  <a>\n    <b>text</b>\n  </a>\n</r>\n"
    );
}

#[test]
fn indent_format_whitespace_text_is_flat() {
    // Probe T3: whitespace text counts as a TEXT child — a pretty-printed
    // input stays flat under indent="yes" (the text nodes are verbatim).
    let doc = parse(b"<r>\n  <a/>\n</r>").unwrap();
    assert_eq!(
        s(&doc, &indent_opts()),
        "<?xml version=\"1.0\"?>\n<r>\n  <a/>\n</r>\n"
    );
}

#[test]
fn indent_format_pi_and_comment_children() {
    // Probe P1: PI and comment children are indented like elements
    // (:941-945/:969-973) and get the post-node newline.
    let doc = parse(b"<r><?pi data?><!--c--><a/></r>").unwrap();
    assert_eq!(
        s(&doc, &indent_opts()),
        "<?xml version=\"1.0\"?>\n<r>\n  <?pi data?>\n  <!--c-->\n  <a/>\n</r>\n"
    );
}

#[test]
fn indent_format_top_level_siblings_concatenate() {
    // Probe D1/D6: no newline after a top-level child (each is the `root`
    // of its own dump call — the walk returns at `cur == root`).
    let mut doc = Document::new();
    doc.new_element(doc.root(), "a");
    doc.new_element(doc.root(), "b");
    doc.new_element(doc.root(), "c");
    assert_eq!(
        s(&doc, &indent_opts()),
        "<?xml version=\"1.0\"?>\n<a/><b/><c/>\n"
    );
}

#[test]
fn indent_format_omit_declaration() {
    // Probe T9: indent works without the declaration line.
    let mut doc = Document::new();
    let r = doc.new_element(doc.root(), "r");
    doc.new_element(r, "a");
    let opts = SaveOptions {
        indent_format: true,
        omit_xml_declaration: true,
        ..Default::default()
    };
    assert_eq!(s(&doc, &opts), "<r>\n  <a/>\n</r>\n");
}

#[test]
fn indent_format_depth_cap() {
    // Probe D7: indent_size 2 × indent_nr 30 = MAX_INDENT 60 — levels
    // past 30 all get 60 spaces. r=0, l0=1 … l31=32, x=33.
    let mut doc = Document::new();
    let mut cur = doc.new_element(doc.root(), "r");
    for i in 0..32 {
        cur = doc.new_element(cur, &format!("l{i}"));
    }
    doc.new_element(cur, "x");
    let out = s(&doc, &indent_opts());
    let lines: Vec<&str> = out.lines().collect();
    let x_line = lines.iter().find(|l| l.ends_with("<x/>")).unwrap();
    assert_eq!(x_line.len() - x_line.trim_start().len(), 60);
    let l30 = lines.iter().find(|l| l.ends_with("<l30>")).unwrap();
    assert_eq!(l30.len() - l30.trim_start().len(), 60);
    let l28 = lines.iter().find(|l| l.ends_with("<l28>")).unwrap();
    assert_eq!(l28.len() - l28.trim_start().len(), 58);
}

#[test]
fn indent_format_default_is_flat() {
    // Probe T8: the DEFAULT (-1, indent_format=false) stays flat even
    // for nested elements — only an explicit indent="yes" indents.
    let mut doc = Document::new();
    let r = doc.new_element(doc.root(), "r");
    let a = doc.new_element(r, "a");
    doc.new_element(a, "b");
    assert_eq!(
        s(&doc, &SaveOptions::default()),
        "<?xml version=\"1.0\"?>\n<r><a><b/></a></r>\n"
    );
}

#[test]
fn cdata_dump_plain_and_empty() {
    let mut doc = Document::new();
    let r = doc.new_element(doc.root(), "r");
    doc.push_text_result(r, "plain & <raw>", false, true, false);
    assert_eq!(s(&doc, &no_decl()), "<r><![CDATA[plain & <raw>]]></r>\n");
    // Empty content → the fixed 12-byte literal (xmlsave.c:989-990:
    // opener + closer).
    let mut doc2 = Document::new();
    let r2 = doc2.new_element(doc2.root(), "r");
    doc2.push_text_result(r2, "", false, true, false);
    assert_eq!(s(&doc2, &no_decl()), "<r><![CDATA[]]></r>\n");
}

#[test]
fn cdata_dump_splits_on_close_sequence() {
    // Every `]]>` ends a segment: `end += 2` closes the section after
    // the two `]`, the `>` starts the next one (xmlsave.c:994-1001).
    // The pieces round-trip: "a]]>b" parses back as "a]]" + ">b".
    let mut doc = Document::new();
    let r = doc.new_element(doc.root(), "r");
    doc.push_text_result(r, "a]]>b", false, true, false);
    assert_eq!(
        s(&doc, &no_decl()),
        "<r><![CDATA[a]]]]><![CDATA[>b]]></r>\n"
    );
    // Trailing `]]` (no `>`): ONE section, bytes verbatim.
    let mut doc2 = Document::new();
    let r2 = doc2.new_element(doc2.root(), "r");
    doc2.push_text_result(r2, "x]]", false, true, false);
    assert_eq!(s(&doc2, &no_decl()), "<r><![CDATA[x]]]]></r>\n");
    // Two consecutive close sequences.
    let mut doc3 = Document::new();
    let r3 = doc3.new_element(doc3.root(), "r");
    doc3.push_text_result(r3, "]]>]]>", false, true, false);
    assert_eq!(
        s(&doc3, &no_decl()),
        "<r><![CDATA[]]]]><![CDATA[>]]]]><![CDATA[>]]></r>\n"
    );
}

#[test]
fn cdata_child_counts_as_text_for_indent() {
    // The child-scan (xmlsave.c: TEXT||CDATA||ENTITY_REF → format=0) sees
    // the cdata node as TEXT (it IS a Text-kind node): the element
    // stays unformatted exactly like a plain-text child, and the CDATA
    // section dumps where the text would.
    let mut doc1 = Document::new();
    let r1 = doc1.new_element(doc1.root(), "r");
    doc1.new_element(r1, "a");
    doc1.push_text(r1, "raw");
    let mut doc2 = Document::new();
    let r2 = doc2.new_element(doc2.root(), "r");
    doc2.new_element(r2, "a");
    doc2.push_text_result(r2, "raw", false, true, false);
    let o1 = s(&doc1, &indent_opts());
    let o2 = s(&doc2, &indent_opts());
    assert_eq!(o2, o1.replace("raw", "<![CDATA[raw]]>"));
    assert!(o2.contains("<![CDATA[raw]]>"), "{o2}");
}

#[test]
fn doctype_public_and_system() {
    // Probe D1: both ids → `PUBLIC "pub" "sys"`, on its own line.
    let doc = parse(b"<doc/>").unwrap();
    assert_eq!(
        s(&doc, &doctype_opts(Some("-//X//EN"), Some("x.dtd"))),
        "<?xml version=\"1.0\"?>\n<!DOCTYPE doc PUBLIC \"-//X//EN\" \"x.dtd\">\n<doc/>\n"
    );
}

#[test]
fn doctype_system_only() {
    // Probe D2: no public id → the SYSTEM arm (:682-685).
    let doc = parse(b"<doc/>").unwrap();
    assert_eq!(
        s(&doc, &doctype_opts(None, Some("x.dtd"))),
        "<?xml version=\"1.0\"?>\n<!DOCTYPE doc SYSTEM \"x.dtd\">\n<doc/>\n"
    );
}

#[test]
fn doctype_public_only_writes_an_empty_system_id() {
    // Probes D3/F8: `xmlCreateIntSubset` leaves SystemID NULL and
    // `xmlBufWriteQuotedString(NULL)` writes `""` — the PUBLIC arm always
    // writes BOTH ids.
    let doc = parse(b"<doc/>").unwrap();
    assert_eq!(
        s(&doc, &doctype_opts(Some("-//X//EN"), None)),
        "<?xml version=\"1.0\"?>\n<!DOCTYPE doc PUBLIC \"-//X//EN\" \"\">\n<doc/>\n"
    );
}

#[test]
fn doctype_empty_ids_count_as_set() {
    // Checked against the real xsltproc: libxslt tests the POINTERS, so an empty string is
    // still "set" — only an absent attribute is NULL.
    let doc = parse(b"<doc/>").unwrap();
    assert_eq!(
        s(&doc, &doctype_opts(Some(""), Some("x.dtd"))),
        "<?xml version=\"1.0\"?>\n<!DOCTYPE doc PUBLIC \"\" \"x.dtd\">\n<doc/>\n"
    );
    assert_eq!(
        s(&doc, &doctype_opts(None, Some(""))),
        "<?xml version=\"1.0\"?>\n<!DOCTYPE doc SYSTEM \"\">\n<doc/>\n"
    );
    assert_eq!(
        s(&doc, &doctype_opts(Some(""), Some(""))),
        "<?xml version=\"1.0\"?>\n<!DOCTYPE doc PUBLIC \"\" \"\">\n<doc/>\n"
    );
}

#[test]
fn doctype_without_ids_is_absent() {
    // Checked against the real xsltproc: neither id set → no DTD node is created at all.
    let doc = parse(b"<doc/>").unwrap();
    assert_eq!(
        s(&doc, &SaveOptions::default()),
        "<?xml version=\"1.0\"?>\n<doc/>\n"
    );
}

#[test]
fn doctype_newline_is_gated_on_indent() {
    // Probe D5 (indent="no" → concatenated) and D6 (default and "yes" →
    // newline, xsltutils.c:1711 `child->type == XML_DTD_NODE`).
    let doc = parse(b"<doc/>").unwrap();
    let mut no_indent = doctype_opts(None, Some("x.dtd"));
    no_indent.emit_newlines = false;
    assert_eq!(
        s(&doc, &no_indent),
        "<?xml version=\"1.0\"?>\n<!DOCTYPE doc SYSTEM \"x.dtd\"><doc/>"
    );
    let mut indent = doctype_opts(None, Some("x.dtd"));
    indent.indent_format = true;
    let nested = parse(b"<doc><a/></doc>").unwrap();
    assert_eq!(
        s(&nested, &indent),
        "<?xml version=\"1.0\"?>\n<!DOCTYPE doc SYSTEM \"x.dtd\">\n<doc>\n  <a/>\n</doc>\n"
    );
}

#[test]
fn doctype_needs_an_element_root() {
    // Probe E3: `xmlDocGetRootElement` (transform.c:6087) guards the whole
    // block, so a text-only RESULT keeps its declaration and gets no doctype
    // (an `xsl:value-of`-only template produces exactly that shape).
    let mut doc = Document::new();
    doc.push_text(doc.root(), "plain");
    let out = s(&doc, &doctype_opts(None, Some("x.dtd")));
    assert_eq!(out, "<?xml version=\"1.0\"?>\nplain\n");
    // Probe D4: an EMPTY result is zero bytes — the empty-child check in
    // serialize_document fires before any doctype could be written.
    let empty = Document::new();
    assert!(serialize_document(&empty, &doctype_opts(None, Some("x.dtd"))).is_empty());
}

#[test]
fn doctype_name_is_the_root_qualified_name() {
    // Probes D7 (`p:doc`), D8 (default namespace → `doc`), E13 (`DOC`):
    // transform.c:6091-6094 takes the prefixed QName when the root carries
    // a prefix, else the stored name.
    let prefixed = parse(b"<p:doc xmlns:p=\"urn:p\"/>").unwrap();
    assert_eq!(
        s(&prefixed, &doctype_opts(None, Some("x.dtd"))),
        "<?xml version=\"1.0\"?>\n<!DOCTYPE p:doc SYSTEM \"x.dtd\">\n<p:doc xmlns:p=\"urn:p\"/>\n"
    );
    let defaulted = parse(b"<doc xmlns=\"urn:d\"/>").unwrap();
    assert_eq!(
        s(&defaulted, &doctype_opts(None, Some("x.dtd"))),
        "<?xml version=\"1.0\"?>\n<!DOCTYPE doc SYSTEM \"x.dtd\">\n<doc xmlns=\"urn:d\"/>\n"
    );
    let upper = parse(b"<DOC/>").unwrap();
    assert_eq!(
        s(&upper, &doctype_opts(None, Some("x.dtd"))),
        "<?xml version=\"1.0\"?>\n<!DOCTYPE DOC SYSTEM \"x.dtd\">\n<DOC/>\n"
    );
}

#[test]
fn doctype_precedes_a_leading_comment() {
    // transform.c:6142-6158's "hack" unlinks the children, creates the DTD
    // (which becomes `children`), then re-links the old list AFTER it — so
    // the DOCTYPE is always first, ahead of any document-level comment.
    let doc = parse(b"<!--b--><doc/><!--a-->").unwrap();
    assert_eq!(
        s(&doc, &doctype_opts(None, Some("x.dtd"))),
        "<?xml version=\"1.0\"?>\n<!DOCTYPE doc SYSTEM \"x.dtd\">\n<!--b-->\n<doc/><!--a-->\n"
    );
}

#[test]
fn doctype_with_omit_xml_declaration() {
    // Checked against the real xsltproc: the DOCTYPE replaces the declaration's slot — it is still
    // written first, and the trailing newline is unaffected.
    let mut opts = doctype_opts(None, Some("x.dtd"));
    opts.omit_xml_declaration = true;
    let doc = parse(b"<doc/>").unwrap();
    assert_eq!(s(&doc, &opts), "<!DOCTYPE doc SYSTEM \"x.dtd\">\n<doc/>\n");
}

#[test]
fn serialize_writes_the_identity_road_bytes_back() {
    // The tree holds what `identity_text` builds (a marker); the judge's tree
    // holds the RAW byte, so the output must too (probe1 D-utf8-identity:
    // `T[\xe9]`, probe3 i-identity-feff: `T[\xfe\xff]`).
    let mut doc = Document::new();
    let root = doc.root();
    let p = doc.new_element(root, "p");
    doc.push_text(p, &format!("caf{}", raw_marker(0xE9)));
    let out = serialize_document(&doc, &SaveOptions::default());
    let needle: &[u8] = b"<p>caf\xe9</p>";
    assert!(out.windows(needle.len()).any(|w| w == needle), "{out:?}");
    // method="text" writes the same raw bytes, with no escaping at all.
    assert_eq!(serialize_text(&doc), b"caf\xe9");
    // The HTML method too (HTMLtree.c's dump goes through the same buffer).
    let html = serialize_html(
        &doc,
        &HtmlSaveOptions {
            doctype: None,
            format: true,
        },
    );
    assert!(html.windows(needle.len()).any(|w| w == needle), "{html:?}");
    // A document with NO marker is untouched by the collapse.
    let mut plain = Document::new();
    let r = plain.root();
    let q = plain.new_element(r, "p");
    plain.push_text(q, "café");
    assert_eq!(
        serialize_document(&plain, &SaveOptions::default()),
        b"<?xml version=\"1.0\"?>\n<p>caf\xc3\xa9</p>\n".to_vec()
    );
}
