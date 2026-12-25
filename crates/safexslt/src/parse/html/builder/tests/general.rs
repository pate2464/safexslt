//! Tests: general.

use super::*;

/// The document of a file that `--encoding ascii` says is ASCII.
fn ascii(bytes: &[u8]) -> Result<Document, Error> {
    html_parse_bytes(bytes, Some("ascii"), HintRoad::File)
}

#[test]
fn ascii_without_any_text_is_refused() {
    // The first byte is wrong already: the first look for text fails.
    assert!(ascii(&[0xe9, b'T']).is_err());
    // Blanks alone: the text runs out before the document has started.
    let mut p: Vec<u8> = std::iter::repeat_n(b' ', 300).collect();
    p.push(0xe9);
    assert!(ascii(&p).is_err());
}

#[test]
fn ascii_short_prefix_is_empty() {
    // Prefix below the chunk boundary: C0=0 -> empty document (probe G/P10).
    let doc = ascii(b"abc\xe9").unwrap();
    assert!(!tree_str(&doc).contains('a'), "{:?}", tree_str(&doc));
}

#[test]
fn ascii_truncated_name_end_to_end() {
    // probe T1: A*749 + "<div>" + A*246 + E9 -> E[di], not E[div].
    let mut bytes = vec![b'A'; 749];
    bytes.extend_from_slice(b"<div>");
    bytes.extend_from_slice(&vec![b'A'; 246]);
    bytes.push(0xe9);
    let doc = ascii(&bytes).unwrap();
    let s = tree_str(&doc);
    assert!(s.contains("E[di]"), "{s}");
    assert!(!s.contains("E[div]"), "{s}");
}

#[test]
fn ascii_pure_ascii_parses_whole() {
    // No high byte: the conversion is the identity.
    let doc = ascii(b"<p>hi</p>").unwrap();
    let s = tree_str(&doc);
    assert!(s.contains("E[p]"), "{s}");
    assert!(s.contains("T[hi]"), "{s}");
}

#[test]
fn name_push_counters() {
    let mut ctx = HtmlCtx::new();
    assert_eq!(ctx.html, 1);
    ctx.name_push("html");
    assert_eq!(ctx.html, 1); // "html" touches neither counter
    ctx.name_push("head");
    assert_eq!(ctx.html, 3);
    ctx.name_push("title");
    assert_eq!(ctx.html, 3);
    ctx.name_push("body");
    assert_eq!(ctx.html, 10);
    ctx.name_push("div");
    assert_eq!(ctx.html, 10);
    assert_eq!(ctx.name(), Some("div"));
    assert_eq!(ctx.name_pop().as_deref(), Some("div"));
    assert_eq!(ctx.name(), Some("body"));
    assert_eq!(ctx.name_pop().as_deref(), Some("body"));
    assert_eq!(ctx.name(), Some("title"));
    // The counter survives the pops (ctxt->html never goes back down).
    assert_eq!(ctx.html, 10);
    ctx.name_pop();
    ctx.name_pop();
    assert_eq!(ctx.name_pop().as_deref(), Some("html"));
    assert_eq!(ctx.name_pop(), None);
    // htmlnamePop on an empty stack returns NULL, no panic.
    let mut empty = HtmlCtx::new();
    assert_eq!(empty.name_pop(), None);
}

#[test]
fn tree_start_depth_halt() {
    let mut ctx = HtmlCtx::new();
    for i in 0..257 {
        assert!(
            ctx.tree_start(&format!("e{i}")).is_some(),
            "element {i} opens"
        );
    }
    // The 258th: nodeNr 257 > 256 → halt, element refused.
    assert!(ctx.tree_start("deep").is_none());
    assert!(ctx.halted);
    assert_eq!(ctx.nodes.len(), 257);
}

#[test]
fn tree_end_on_empty_is_none() {
    let mut ctx = HtmlCtx::new();
    assert_eq!(ctx.tree_end(), None);
    ctx.tree_start("p");
    let popped = ctx.tree_end().expect("popped");
    assert_eq!(ctx.doc.get(popped).name, "p");
    assert_eq!(ctx.cur(), None);
}

#[test]
fn allow_pc_data_table() {
    assert_eq!(tables::ALLOW_PCDATA.len(), 53);
    for n in ["a", "b", "body", "div", "p", "td"] {
        assert!(tables::ALLOW_PCDATA.contains(&n), "{n} allows PCDATA");
    }
    for n in ["html", "head", "table", "ul", "nosuch"] {
        assert!(!tables::ALLOW_PCDATA.contains(&n), "{n} does not");
    }
}

#[test]
fn pi_content_keeps_the_trailing_question_mark() {
    // probes c15/c16.html: `<?XML foo?>` → P[XML=foo?] (the target is
    // CASE-SENSITIVE — htmlParseName, not htmlParseHTMLName), and
    // `<?foo bar baz?>` → P[foo=bar baz?].
    let mut ctx = HtmlCtx::with_input("<?XML foo?>");
    ctx.parse_pi();
    assert!(!ctx.fatal);
    assert_eq!(ctx.pos, 11);
    assert_eq!(dump_root_nodes(&ctx), "P[XML=foo?]|");

    let mut ctx = HtmlCtx::with_input("<?foo bar baz?>");
    ctx.parse_pi();
    assert!(!ctx.fatal);
    assert_eq!(dump_root_nodes(&ctx), "P[foo=bar baz?]|");
}

#[test]
fn pi_missing_space_is_recorded_but_does_not_stop_the_parse() {
    // `<?xml?>` — SPACE_REQUIRED ("space expected") is recorded, then the
    // content is read from the '?': P[xml=?].
    for (input, expected) in [("<?xml?>", "P[xml=?]|"), ("<?foo?>", "P[foo=?]|")] {
        let mut ctx = HtmlCtx::with_input(input);
        ctx.parse_pi();
        assert!(ctx.fatal, "{input}");
        assert_eq!(dump_root_nodes(&ctx), expected, "{input}");
    }
}

#[test]
fn pi_null_and_empty_content_are_different_nodes() {
    // probe c14.html: `<?foo>` → content NULL (serializes `<?foo?>`);
    // `<?foo >` and `<?foo ?>` → a non-NULL content ("", "?").
    let root = {
        let mut ctx = HtmlCtx::with_input("<?foo>");
        ctx.parse_pi();
        assert!(!ctx.fatal);
        assert_eq!(dump_root_nodes(&ctx), "P[foo]|");
        ctx.doc
            .get(ctx.doc.children(ctx.doc.root())[0])
            .value
            .clone()
    };
    assert_eq!(root, None);

    for (input, value, expected) in [
        ("<?foo >", Some(""), "P[foo=]|"),
        ("<?foo ?>", Some("?"), "P[foo=?]|"),
    ] {
        let mut ctx = HtmlCtx::with_input(input);
        ctx.parse_pi();
        assert!(!ctx.fatal, "{input}");
        assert_eq!(dump_root_nodes(&ctx), expected, "{input}");
        let node = ctx.doc.children(ctx.doc.root())[0];
        assert_eq!(ctx.doc.get(node).value.as_deref(), value, "{input}");
    }
}

#[test]
fn pi_without_a_target_emits_no_node() {
    // `<?0?>` (probe c9.html) — htmlParseName rejects the first byte;
    // `<?`, `<? ` and `<?foo` (a name running to END OF INPUT) do too.
    for input in ["<?", "<? ", "<?>", "<?0?>", "<?foo", "<?>"] {
        let mut ctx = HtmlCtx::with_input(input);
        ctx.parse_pi();
        assert!(ctx.fatal, "{input}");
        assert!(ctx.doc.children(ctx.doc.root()).is_empty(), "{input}");
    }
    // The cursor stays just past `<?` — PI_NOT_STARTED consumed SKIP(2).
    let mut ctx = HtmlCtx::with_input("<?0?>");
    ctx.parse_pi();
    assert_eq!(ctx.pos, 2);
}

#[test]
fn pi_that_never_ends_emits_no_node() {
    // `<?foo bar` — the content runs to the end of the input without a '>'.
    let mut ctx = HtmlCtx::with_input("<?foo bar");
    ctx.parse_pi();
    assert!(ctx.fatal);
    assert!(ctx.doc.children(ctx.doc.root()).is_empty());
    assert_eq!(ctx.pos, 9); // the whole content was consumed
}

#[test]
fn driver_second_leading_marks_loop() {
    // g8.html: TWO comments before the element — the element is APPENDED
    // after both (xmlAddSibling walks to the last sibling, tree.c:3279).
    let ctx = parse("<!-- c --><!-- d --><p>x</p>\n");
    assert_eq!(
        dump_tree(&ctx),
        "C[ c ]C[ d ]<html><body><p>T[x]</p>T[\n]</body></html>"
    );
    // g7.html: DOCTYPE, blanks, comment, then the content.
    let ctx = parse("<!DOCTYPE html>\n<!-- c -->\n<p>x</p>\n");
    assert_eq!(
        dump_tree(&ctx),
        "C[ c ]<html><body><p>T[x]</p>T[\n]</body></html>"
    );
    // g5.html: a comment then TEXT before any element → the implied p.
    let ctx = parse("<!-- c --> text <p>x</p>\n");
    assert_eq!(
        dump_tree(&ctx),
        "C[ c ]<html><body><p>T[text ]</p><p>T[x]</p>T[\n]</body></html>"
    );
}

#[test]
fn driver_default_int_subset() {
    // htmlParseDocument :5055-5062 — no DOCTYPE → the default "html" 4.0
    // Transitional subset; a DOCTYPE's own identifiers win (first one only).
    let ctx = parse("<p>x</p>");
    let d = ctx.int_subset.expect("the default subset is built");
    assert_eq!(d.name.as_deref(), Some("html"));
    assert_eq!(d.public_id.as_deref(), Some(DEFAULT_PUBLIC_ID));
    assert_eq!(d.system_id.as_deref(), Some(DEFAULT_SYSTEM_ID));

    let ctx = parse("<!DOCTYPE html PUBLIC \"p\" \"s\"><p>x</p>");
    let d = ctx.int_subset.expect("the parsed subset");
    assert_eq!(d.name.as_deref(), Some("html"));
    assert_eq!(d.public_id.as_deref(), Some("p"));
    assert_eq!(d.system_id.as_deref(), Some("s"));

    // HTML_PARSE_NODEFDTD suppresses the default (unreachable for xsltproc).
    let mut ctx = HtmlCtx::with_input("<p>x</p>");
    ctx.options = HTML_PARSE_NODEFDTD;
    ctx.parse_document();
    assert_eq!(ctx.int_subset, None);
}

#[test]
fn driver_content_loop_branches() {
    // c3.html `<x` at EOF: GT_REQUIRED, the element still opens.
    let ctx = parse("<x");
    assert_eq!(dump_tree(&ctx), "<html><body><x></x></body></html>");
    // c4/c5.html `<:foo>` / `<_foo>`: the look-ahead branch accepts ':' and
    // '_', but the element branch does NOT — the '<' goes to characters()
    // (dropped: no open element) and the rest becomes text.
    let ctx = parse("<:foo>");
    assert_eq!(dump_tree(&ctx), "<html><body><p>T[:foo>]</p></body></html>");
    let ctx = parse("<_foo>");
    assert_eq!(dump_tree(&ctx), "<html><body><p>T[_foo>]</p></body></html>");
    // c6.html: text before and after the element.
    let ctx = parse("text<p>x</p>more");
    assert_eq!(
        dump_tree(&ctx),
        "<html><body><p>T[text]</p><p>T[x]</p>T[more]</body></html>"
    );
    // c7.html `<p>a<b>c</p>d`: the end tag implicitly closes b (a
    // END_TAG_MISMATCH name → fatal recorded) and d lands under body.
    let ctx = parse("<p>a<b>c</p>d");
    assert!(ctx.fatal);
    assert_eq!(
        dump_tree(&ctx),
        "<html><body><p>T[a]<b>T[c]</b></p>T[d]</body></html>"
    );
    // c8.html: a reference before any element implies the skeleton.
    let ctx = parse("&amp;<p>x</p>");
    assert_eq!(
        dump_tree(&ctx),
        "<html><body><p>T[&]</p><p>T[x]</p></body></html>"
    );
    // c2.html: a well-formed document keeps its skeleton — and the trailing
    // blank is DROPPED (html is closed, so ctxt->node == NULL → xmlSAX2Text
    // returns; probe: no T[\n] after E[html]).
    let ctx = parse("<html><head><title>t</title></head><body>b</body></html>\n");
    assert_eq!(
        dump_tree(&ctx),
        "<html><head><title>T[t]</title></head><body>T[b]</body></html>"
    );
}

#[test]
fn raw_cur_scanners_stop_at_a_middle_nul() {
    // Every scanner that reads the RAW `CUR` treats a MIDDLE NUL byte as the end of the resource —
    // the C's `CUR != 0` tests (htmlSkipBogusComment :2545, htmlParseDocTypeDecl's bogus scan
    // :3713, the literals :2999/:3054, htmlParseAttValue :2757, htmlParseStartTag's dumps
    // :3988/:4106 and its attribute loop :4044, htmlParseEndTag's GT skip :4186). The cursor stays
    // ON the NUL and the content loop's fifth case (:4908) then ENDS the parse — everything after
    // it is dropped. Probed (27 shapes, real xsltproc --html): 9 differed before the fix, 0 after.
    //
    // t01: `<p\0>x</p>` — the attribute loop stops at the NUL, the start
    // tag never closes → GT_REQUIRED pops the stacks (the ELEMENT stays
    // in the tree) and "x</p>" is never parsed.
    let ctx = parse("<p\x00>x</p>");
    assert!(ctx.fatal); // GT_REQUIRED
    assert_eq!(dump_tree(&ctx), "<html><body><p></p></body></html>");
    // The implied skeleton is html>body>p, so the element is at [0][0][0].
    fn p_of(ctx: &HtmlCtx) -> NodeId {
        let root = ctx.doc.root();
        let html = ctx.doc.children(root)[0];
        let body = ctx.doc.children(html)[0];
        ctx.doc.children(body)[0]
    }
    // t02: `<p a\0b="x">y</p>` — htmlParseHTMLName stops at the NUL, so
    // "a" is a VALUELESS attribute ("a" is not one of the 13 boolean
    // names, so it keeps NO value); the loop stops at the NUL too.
    let ctx = parse("<p a\x00b=\"x\">y</p>");
    assert!(ctx.fatal);
    assert_eq!(dump_tree(&ctx), "<html><body><p></p></body></html>");
    let attrs = ctx.doc.attributes(p_of(&ctx));
    assert_eq!(attrs.len(), 1);
    assert_eq!(ctx.doc.get(attrs[0]).name, "a");
    assert_eq!(ctx.doc.get(attrs[0]).value.as_deref(), None);
    // t03: `<p a="x\0y">z</p>` — the quoted value stops at the NUL: the
    // value is the prefix "x", ATTRIBUTE_NOT_FINISHED, "z</p>" is dropped.
    let ctx = parse("<p a=\"x\0y\">z</p>");
    assert!(ctx.fatal);
    assert_eq!(dump_tree(&ctx), "<html><body><p></p></body></html>");
    let attrs = ctx.doc.attributes(p_of(&ctx));
    assert_eq!(attrs.len(), 1);
    assert_eq!(ctx.doc.get(attrs[0]).name, "a");
    assert_eq!(ctx.doc.get(attrs[0]).value.as_deref(), Some("x"));
    // t04: `<p a=x\0y>z</p>` — the UNQUOTED value stops too, but the C
    // returns a non-NULL buffer → no error from the value itself.
    let ctx = parse("<p a=x\0y>z</p>");
    assert!(ctx.fatal); // the start tag's GT_REQUIRED, not the value
    assert_eq!(dump_tree(&ctx), "<html><body><p></p></body></html>");
    let attrs = ctx.doc.attributes(p_of(&ctx));
    assert_eq!(attrs.len(), 1);
    assert_eq!(ctx.doc.get(attrs[0]).value.as_deref(), Some("x"));
    // e01: `<div><p>x</p\0>tail</div>` — the end tag's GT skip stops at
    // the NUL: p pops, "tail</div>" is dropped (the probe's judge keeps
    // the text "x" and the empty p).
    let ctx = parse("<div><p>x</p\x00>tail</div>");
    assert!(ctx.fatal);
    assert_eq!(
        dump_tree(&ctx),
        "<html><body><div><p>T[x]</p></div></body></html>"
    );
    // g02: `<!bogus\0>tail` — htmlSkipBogusComment stops at the NUL:
    // nothing is implied and "tail" is dropped → the document is EMPTY.
    let ctx = parse("<!bogus\x00>tail");
    assert!(ctx.fatal);
    assert!(ctx.doc.children(ctx.doc.root()).is_empty());
    // t09: `<\0foo>bar` — the NUL after `<` is NOT a letter, so the content
    // loop takes the "any other `<`" branch (:4890: characters("<") + NEXT,
    // no error) and then ends at the NUL → EMPTY, NOT fatal. (htmlParseStartTag's
    // bogus-tag dump (:3988) is unreachable from xsltproc's road — its caller
    // guarantees a letter after `<` — but the fix ports the C's `CUR != 0`
    // there anyway.)
    let ctx = parse("<\x00foo>bar");
    assert!(!ctx.fatal);
    assert!(ctx.doc.children(ctx.doc.root()).is_empty());
    // d06: `<!DOCTYPE html SYSTEM "a\0b"><p>x</p>` — the literal scan
    // stops at the NUL (LITERAL_NOT_FINISHED), the bogus-content scan
    // stops there too → "<p>x</p>" is dropped → EMPTY.
    let ctx = parse("<!DOCTYPE html SYSTEM \"a\0b\"><p>x</p>");
    assert!(ctx.fatal);
    assert!(ctx.doc.children(ctx.doc.root()).is_empty());
    // d07: `<!DOCTYPE na\x00me><p>x</p>` — the DOCTYPE name truncates at
    // the NUL (htmlParseName's complex path), the bogus scan stops there
    // → EMPTY.
    let ctx = parse("<!DOCTYPE na\x00me><p>x</p>");
    assert!(ctx.fatal);
    assert!(ctx.doc.children(ctx.doc.root()).is_empty());
}

#[test]
fn html_parse_entry_returns_the_document() {
    let doc = html_parse("<p>x</p>");
    let root = doc.root();
    let kids = doc.children(root).to_vec();
    assert_eq!(kids.len(), 1);
    assert_eq!(doc.get(kids[0]).name, "html");
}

// ---- The lone-low surrogate's invalid UTF-8 -----------------

/// [`to_string`]'s keep road: every well-formed run stays and each byte the tree cannot hold rides
/// on as its own KEEP marker, so the attribute road can put the byte back. A01-a05 are the judge
/// shapes (`A[x\xed\xb0\x80y]`, rc 0).
#[test]
fn to_string_keeps_what_the_tree_cannot_hold() {
    // Well-formed input is untouched.
    assert_eq!(to_string(b"ab".to_vec()), "ab");
    assert_eq!(to_string("café".as_bytes().to_vec()), "café");
    // The lone-low surrogate's three bytes, between two valid runs.
    assert_eq!(
        to_string(vec![b'a', 0xED, 0xB0, 0x80, b'b']),
        format!("a{}{}{}b", keep(0xED), keep(0xB0), keep(0x80))
    );
    // A bad byte in the middle of a valid UTF-8 run.
    assert_eq!(
        to_string(vec![0xC3, 0xA9, 0xFF, 0xC3, 0xA9]),
        format!("\u{e9}{}\u{e9}", keep(0xFF))
    );
    // Nothing but bad bytes.
    assert_eq!(
        to_string(vec![0xED, 0xA0, 0x80]),
        format!("{}{}{}", keep(0xED), keep(0xA0), keep(0x80))
    );
    assert_eq!(to_string(Vec::new()), "");
    // The markers are the tree's own: what comes back out is the byte.
    let s = to_string(vec![b'a', 0xED, 0xB0, 0x80, b'b']);
    assert_eq!(
        crate::serialize::strip_keep_markers(&s).as_deref(),
        Some("ab")
    );
}

/// Every arm of `decode_tail`, with the encoding's own rules.
#[test]
fn decode_tail_decodes_each_switch() {
    // Utf8Raw installs NO handler — the tail is raw UTF-8 (:1136-1139), and
    // the first invalid sequence hands the rest to ISO-8859-1.
    assert_eq!(
        decode_tail(b"AB\xC3\xA9CD\x80EF", &Switch::Utf8Raw),
        "AB\u{e9}CD\u{80}EF".to_string()
    );
    // A real encoder: one byte per character.
    assert_eq!(
        decode_tail(b"AB\xC3\xA9CD", &Switch::Encoded(Encoding::Iso88591)),
        "AB\u{c3}\u{a9}CD".to_string()
    );
    assert_eq!(
        decode_tail(b"ABCD", &Switch::Encoded(Encoding::Ascii)),
        "ABCD".to_string()
    );
    // NoChange and Stop add nothing.
    assert_eq!(decode_tail(b"AB", &Switch::NoChange), "".to_string());
    assert_eq!(decode_tail(b"AB", &Switch::Stop), "".to_string());
}

/// The text in front of what can't be converted, and where there is too little left of it.
pub(super) fn converted(enc: Encoding, bytes: &[u8]) -> Option<(String, usize)> {
    broken::convert(enc, bytes).map(|broken| (broken.text(), broken.runs_out()))
}

/// A surrogate without its other half ends the text, and the parser stops 249 bytes before that.
#[test]
fn a_bad_pair_keeps_the_text_before_it() {
    let bad = [0x00, 0xD8, 0x41, 0x00]; // HIGH then 'A' (LE)
    let le = |text: &str| converted(Encoding::Utf16Le, &[&u16(text, true)[..], &bad].concat());
    // The pair comes first: no text at all.
    assert_eq!(le(""), Some((String::new(), 0)));
    // A short text runs out at once.
    assert_eq!(le("\u{413e}hi"), Some(("\u{413e}hi".to_string(), 0)));
    // 254 bytes: the first five of them can be read.
    let text = format!("\u{413e}<abc>{}", "Z".repeat(246));
    assert_eq!(le(&text), Some((text.clone(), 5)));
    // 250 bytes: one is left, which is a part of the first character.
    let text = format!("\u{413e}<p>{}", "A".repeat(244));
    assert_eq!(le(&text), Some((text.clone(), 3)));
    // Without a wrong pair nothing is broken.
    assert_eq!(converted(Encoding::Utf16Le, &u16("abc", true)), None);
}

/// a02/b03/b04/a11/a17 — `xml:id` registers UNCONDITIONALLY: a non-NCName
/// value only raises the stderr warning (SAX2.c:1409-1414).
#[test]
fn html_id_xml_id_registers_even_when_not_an_ncname() {
    assert_eq!(
        id_table("<div xml:id=\"foo\">x</div>"),
        vec![("foo".to_string(), "div".to_string())]
    );
    assert_eq!(
        id_table("<div xml:id=\"1abc\">x</div>"),
        vec![("1abc".to_string(), "div".to_string())]
    );
    assert_eq!(
        id_table("<div xml:id=\"a:b\">x</div>"),
        vec![("a:b".to_string(), "div".to_string())]
    );
    // A value with a blank is ONE key; id()'s tokenization hides it.
    assert_eq!(
        id_table("<div xml:id=\"foo bar\">x</div>"),
        vec![("foo bar".to_string(), "div".to_string())]
    );
    // a17: the scanner lowercases, so XML:ID reaches the byte compare.
    assert_eq!(
        id_table("<div XML:ID=\"foo\">x</div>"),
        vec![("foo".to_string(), "div".to_string())]
    );
}

/// a03/a04/a09/a12/b07/b12 — `name` registers only on an `a` element.
#[test]
fn html_id_name_registers_only_on_an_anchor() {
    assert_eq!(
        id_table("<a name=\"bar\">x</a>"),
        vec![("bar".to_string(), "a".to_string())]
    );
    assert_eq!(
        id_table("<p><a name=\"bar\">y</a></p>"),
        vec![("bar".to_string(), "a".to_string())]
    );
    // a09: `<A NAME>` — both names lowercased by the scanners.
    assert_eq!(
        id_table("<A NAME=\"bar\">x</A>"),
        vec![("bar".to_string(), "a".to_string())]
    );
    assert!(id_table("<p name=\"bar\">x</p>").is_empty());
    assert!(id_table("<span name=\"q\">x</span>").is_empty());
}

/// a05/a06/b13/b14 — the SAX2.c gate: a valueless attribute has NO text
/// child, an empty value is refused by `xmlAddID` (valid.c:2676).
#[test]
fn html_id_refuses_empty_and_absent_values() {
    assert!(id_table("<div id=\"\">x</div>").is_empty());
    assert!(id_table("<a name=\"\">x</a>").is_empty());
    // `<div id>` — value NULL, not a boolean attribute, so no text child.
    assert!(id_table("<div id>x</div>").is_empty());
    // b13: a single blank IS registered — only value[0] == 0 is refused.
    assert_eq!(
        id_table("<div id=\" \">x</div>"),
        vec![(" ".to_string(), "div".to_string())]
    );
}

/// a07/a10/a18/b10/b18 — a duplicate value keeps the FIRST registration.
#[test]
fn html_id_keeps_the_first_registration() {
    assert_eq!(
        id_table("<div id=\"foo\">a</div><div id=\"foo\">b</div>"),
        vec![("foo".to_string(), "div".to_string())]
    );
    assert_eq!(
        id_table("<div id=\"x\">a</div><a name=\"x\">b</a>"),
        vec![("x".to_string(), "div".to_string())]
    );
    // Two DIFFERENT values on one element both register.
    assert_eq!(
        id_table("<div id=\"foo\" xml:id=\"baz\">x</div>"),
        vec![
            ("baz".to_string(), "div".to_string()),
            ("foo".to_string(), "div".to_string())
        ]
    );
}

/// b05/b06 — xmlIsID's HTML branch (valid.c:2780-2785) returns BEFORE
/// xmlGetDtdAttrDesc, so the DTD is never consulted for an HTML document:
/// an ATTLIST ... ID/IDREF declaration registers NOTHING, while the
/// branch's own names still register through the same DOCTYPE.
#[test]
fn html_id_ignores_the_dtd() {
    assert!(
        id_table("<!DOCTYPE html [<!ATTLIST div foo ID #IMPLIED>]><div foo=\"bar\">x</div>")
            .is_empty()
    );
    assert!(
        id_table("<!DOCTYPE html [<!ATTLIST div foo IDREF #IMPLIED>]><div foo=\"bar\">x</div>")
            .is_empty()
    );
    assert_eq!(
        id_table("<!DOCTYPE html [<!ATTLIST div foo ID #IMPLIED>]><div id=\"bar\">x</div>"),
        vec![("bar".to_string(), "div".to_string())]
    );
}

#[test]
fn html_lines_are_counted_from_the_first_line() {
    // The judge's own answers for this input (probe `style3.xsl`, difftest
    // case own/html-lines): an element answers the line its start
    // tag ENDS on, a comment/PI the line its `-->`/`?>` ends on, a text run
    // the line its LAST character is on.
    let doc = html_parse(
        "<html>\n\
             <body>\n\
             <!-- a comment\n\
                  over two lines -->\n\
             <?pi data?>\n\
             <p class=\"a\n\
             b\" id=\"y\">text\n\
             more</p>\n\
             <div>after</div>\n\
             </body>\n\
             </html>\n",
    );
    assert_eq!(
        line_dump(&doc),
        concat!(
            "R=0",
            "E[html]=1",
            "T[\n]=2",
            "E[body]=2",
            "T[\n]=3",
            "C=4",
            "T[\n]=5",
            "P[pi]=5",
            "T[\n]=6",
            "E[p]=7",
            "T[text\nmore]=8",
            "A[class]=7",
            "A[id]=7",
            "T[\n]=9",
            "E[div]=9",
            "T[after]=9",
            "T[\n]=10",
            "T[\n]=11"
        )
    );
}
