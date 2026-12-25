//! Tests: tags.

use super::*;

#[test]
fn check_implied_skeleton_for_p() {
    let mut ctx = HtmlCtx::new();
    ctx.check_implied("p");
    assert_eq!(ctx.names, vec!["html".to_string(), "body".to_string()]);
    assert_eq!(ctx.html, 10);
    assert_eq!(dump_root(&ctx), "<html><body></body></html>");
    assert_eq!(
        ctx.cur().map(|c| ctx.doc.get(c).name.clone()),
        Some("body".to_string())
    );
}

#[test]
fn check_implied_head_elements() {
    let mut ctx = HtmlCtx::new();
    ctx.check_implied("title");
    assert_eq!(ctx.names, vec!["html".to_string(), "head".to_string()]);
    assert_eq!(ctx.html, 3);
    // A second head element: html >= 3 → no second head.
    ctx.check_implied("meta");
    assert_eq!(ctx.names.len(), 2);
    // After head exists, a BLOCK element finds "head" in the scan → no body.
    ctx.check_implied("p");
    assert_eq!(ctx.names, vec!["html".to_string(), "head".to_string()]);
}

#[test]
fn check_implied_newtag_rules() {
    // "html" never generates anything.
    let mut ctx = HtmlCtx::new();
    ctx.check_implied("html");
    assert!(ctx.names.is_empty());
    // "body"/"head" as newtag: html is generated, then the early return.
    ctx.check_implied("head");
    assert_eq!(ctx.names, vec!["html".to_string()]);
    // frameset/frame/noframes: html only, never body.
    let mut ctx2 = HtmlCtx::new();
    ctx2.check_implied("frameset");
    assert_eq!(ctx2.names, vec!["html".to_string()]);
    // An explicit body later: html already there, body pushed by the scan.
    ctx2.check_implied("p");
    assert_eq!(ctx2.names, vec!["html".to_string(), "body".to_string()]);
    // body seen (html >= 10) → never again.
    ctx2.check_implied("div");
    assert_eq!(ctx2.names.len(), 2);
}

#[test]
fn check_implied_no_implied_option() {
    let mut ctx = HtmlCtx::new();
    ctx.options = HTML_PARSE_NOIMPLIED;
    ctx.check_implied("p");
    assert!(ctx.names.is_empty());
}

#[test]
fn auto_close_closes_head_for_p() {
    let mut ctx = HtmlCtx::new();
    ctx.name_push("html");
    ctx.tree_start("html");
    ctx.name_push("head");
    ctx.tree_start("head");
    // {"head","p"} is in the table (HTMLparser.c:1179) — p closes head;
    // nothing closes html (no ("html", x) pairs exist).
    ctx.auto_close(Some("p"));
    assert_eq!(ctx.names, vec!["html".to_string()]);
    assert_eq!(
        ctx.cur().map(|c| ctx.doc.get(c).name.clone()),
        Some("html".to_string())
    );
    // A tag that closes nothing leaves the stack alone.
    ctx.name_push("div");
    ctx.tree_start("div");
    ctx.auto_close(Some("span"));
    assert_eq!(ctx.names, vec!["html".to_string(), "div".to_string()]);
}

#[test]
fn auto_close_on_end_pops_everything() {
    let mut ctx = HtmlCtx::new();
    ctx.check_implied("p");
    ctx.name_push("p");
    ctx.tree_start("p");
    ctx.auto_close(None);
    assert!(ctx.names.is_empty());
    assert!(ctx.nodes.is_empty());
    assert_eq!(ctx.cur(), None);
    // Empty stack: a no-op.
    ctx.auto_close(None);
    assert!(ctx.names.is_empty());
}

#[test]
fn auto_close_on_close_with_mismatch() {
    // `<div><b>x</div>` (probe em_close.html): the div end tag implicitly
    // closes b — an endTag==3 element → fatal recorded, b popped.
    let mut ctx = HtmlCtx::new();
    ctx.check_implied("div");
    ctx.name_push("div");
    ctx.tree_start("div");
    ctx.name_push("b");
    ctx.tree_start("b");
    ctx.auto_close_on_close("div");
    assert!(ctx.fatal);
    assert_eq!(
        ctx.names,
        vec!["html".to_string(), "body".to_string(), "div".to_string()]
    );
    assert_eq!(
        ctx.cur().map(|c| ctx.doc.get(c).name.clone()),
        Some("div".to_string())
    );
}

#[test]
fn auto_close_on_close_no_mismatch_for_p() {
    // p is NOT endTag==3: closing it implicitly raises nothing.
    let mut ctx = HtmlCtx::new();
    ctx.check_implied("p");
    ctx.name_push("p");
    ctx.tree_start("p");
    ctx.name_push("em");
    ctx.tree_start("em");
    ctx.auto_close_on_close("p");
    assert!(ctx.fatal); // em IS endTag==3
    // A FRESH context: the html counter persists in the C (never reset),
    // so the old one would refuse to imply body again (html >= 10).
    let mut ctx = HtmlCtx::new();
    ctx.check_implied("div");
    ctx.name_push("div");
    ctx.tree_start("div");
    ctx.name_push("p");
    ctx.tree_start("p");
    ctx.auto_close_on_close("div");
    assert!(!ctx.fatal); // p is NOT endTag==3
    assert_eq!(
        ctx.names,
        vec!["html".to_string(), "body".to_string(), "div".to_string()]
    );
}

#[test]
fn auto_close_on_close_priority_rules() {
    // A HIGHER-priority element above the match blocks the whole close.
    let mut ctx = HtmlCtx::new();
    ctx.check_implied("div");
    ctx.name_push("div");
    ctx.tree_start("div");
    ctx.name_push("table"); // priority 190 > div's 150
    ctx.tree_start("table");
    ctx.auto_close_on_close("div");
    assert_eq!(
        ctx.names,
        vec![
            "html".to_string(),
            "body".to_string(),
            "div".to_string(),
            "table".to_string(),
        ]
    ); // untouched — table blocks the close
    assert!(!ctx.fatal);
    // Lower-or-equal priorities close: [html, body, table, td] closed by </table>?
    // priority(table)=190; td=160 <= 190 → closes; body=200 > 190 → the scan
    // stops BEFORE body... but table matched first (i=1): td at i=2 closes.
    let mut ctx2 = HtmlCtx::new();
    ctx2.check_implied("table");
    ctx2.name_push("table");
    ctx2.tree_start("table");
    ctx2.name_push("td");
    ctx2.tree_start("td");
    ctx2.auto_close_on_close("table");
    assert_eq!(
        ctx2.names,
        vec!["html".to_string(), "body".to_string(), "table".to_string()]
    );
    // An unmatched name: the C returns without closing (i < 0).
    ctx2.auto_close_on_close("nosuch");
    assert_eq!(ctx2.names.len(), 3);
}

#[test]
fn tree_start_second_html_nests_inside_the_first() {
    // Probe two_html.html: `<html>a</html><p>b</p>` → html#2 goes UNDER
    // html#1 (parent == NULL, first child is an element → xmlAddChild).
    let mut ctx = HtmlCtx::new();
    assert!(ctx.tree_start("html").is_some());
    ctx.tree_end();
    assert_eq!(ctx.cur(), None);
    let second = ctx.tree_start("html").expect("second html opens");
    let root = ctx.doc.root();
    let kids = ctx.doc.children(root);
    assert_eq!(kids.len(), 1);
    assert_eq!(ctx.doc.get(kids[0]).name, "html");
    // html#2 is a child of html#1.
    assert_eq!(ctx.doc.children(kids[0]).to_vec(), vec![second]);
    assert_eq!(ctx.doc.get(second).parent, Some(kids[0]));
}

#[test]
fn end_tag_mismatch_table() {
    assert_eq!(tables::END_TAG_MISMATCH.len(), 14);
    for n in [
        "b", "big", "center", "em", "font", "i", "s", "small", "strike", "strong", "sub", "sup",
        "tt", "u",
    ] {
        assert!(tables::END_TAG_MISMATCH.contains(&n), "{n} is endTag==3");
    }
    for n in ["div", "p", "td", "li", "nosuch"] {
        assert!(!tables::END_TAG_MISMATCH.contains(&n), "{n} is not");
    }
}

#[test]
fn start_tag_opens_the_implied_skeleton() {
    let (ctx, tag) = start("<p>");
    assert_eq!(tag, StartTag::Opened);
    assert!(!ctx.fatal);
    assert_eq!(
        ctx.names,
        vec!["html".to_string(), "body".to_string(), "p".to_string()]
    );
    // The scan stops AT the '>' — htmlParseElementInternal consumes it.
    assert_eq!(ctx.pos, 2);
    assert_eq!(dump_root_attrs(&ctx), "<html><body><p></p></body></html>");
}

#[test]
fn start_tag_needs_a_lt_and_a_halt_is_error() {
    // CUR != '<' → -1 with NO error raised (htmlParseStartTag :3972).
    let (ctx, tag) = start("x");
    assert_eq!(tag, StartTag::Error);
    assert_eq!(ctx.pos, 0);
    assert!(!ctx.fatal);
    assert!(ctx.names.is_empty());
    // instate == EOF (the nodePush depth halt) → -1 immediately.
    let mut halted = HtmlCtx::with_input("<p>");
    halted.halted = true;
    assert_eq!(halted.parse_start_tag(), StartTag::Error);
    assert_eq!(halted.pos, 0);
}

#[test]
fn start_tag_bogus_name_dumps_to_the_gt() {
    // XML_ERR_NAME_REQUIRED, then "Dump the bogus tag like browsers do":
    // up to the '>' (NOT consumed) or the end of the input.
    let (ctx, tag) = start("<0x>");
    assert_eq!(tag, StartTag::Error);
    assert!(ctx.fatal);
    assert_eq!(ctx.pos, 3);
    assert!(ctx.names.is_empty());
    assert!(ctx.doc.children(ctx.doc.root()).is_empty());
    // The same at the very end of the input: the whole rest is dumped.
    let (ctx2, tag2) = start("< 0");
    assert_eq!(tag2, StartTag::Error);
    assert_eq!(ctx2.pos, 3);
}

#[test]
fn start_tag_bogus_attribute_is_dumped() {
    // The bogus-attribute dump (:4093-4099) stops at the next blank, the
    // '>' or the '/>' — here it runs to the '>' and the tag still opens.
    let (ctx, tag) = start("<p 1foo=\"x\">");
    assert_eq!(tag, StartTag::Opened);
    assert!(ctx.fatal);
    assert_eq!(ctx.pos, 11); // AT the '>' (index 11 of the 12-char input)
    assert_eq!(dump_root_attrs(&ctx), "<html><body><p></p></body></html>");
}

#[test]
fn start_tag_attribute_forms() {
    // quoted, unquoted (stops at the blank) and valueless.
    let (ctx, tag) = start("<p a=\"1\" b=2 c>");
    assert_eq!(tag, StartTag::Opened);
    assert_eq!(
        open_attrs(&ctx),
        vec![
            ("a".to_string(), Some("1".to_string())),
            ("b".to_string(), Some("2".to_string())),
            ("c".to_string(), None),
        ]
    );
    assert_eq!(ctx.pos, 14); // AT the '>'
    assert_eq!(
        dump_root_attrs(&ctx),
        "<html><body><p a=\"1\" b=\"2\" c></p></body></html>"
    );
    // Entities are expanded by the value scanner (probe ent.html:
    // `title="a&amp;b"` → the tree holds "a&b").
    let (ctx2, _) = start("<p title=\"a&amp;b\">");
    assert_eq!(open_attrs(&ctx2)[0].1.as_deref(), Some("a&b"));
}

#[test]
fn start_tag_boolean_attributes_take_their_name() {
    // SAX2.c:1138-1143 + HTMLtree.c:305: a valueless BOOLEAN attribute's
    // value IS its name; a valueless NON-boolean one stays NULL (probe
    // val.html: `<p foo><input disabled>` → `foo` and `disabled` bare).
    let (ctx, _) = start("<input disabled readonly foo>");
    assert_eq!(
        open_attrs(&ctx),
        vec![
            ("disabled".to_string(), Some("disabled".to_string())),
            ("readonly".to_string(), Some("readonly".to_string())),
            ("foo".to_string(), None),
        ]
    );
    // htmlParseHTMLName lowercases, so DISABLED still matches the table.
    let (ctx2, _) = start("<input DISABLED>");
    assert_eq!(open_attrs(&ctx2)[0].1.as_deref(), Some("disabled"));
    // An EMPTY value is NOT the same thing: `<p foo="">` keeps "".
    let (ctx3, _) = start("<p foo=\"\">");
    assert_eq!(open_attrs(&ctx3)[0].1.as_deref(), Some(""));
}

#[test]
fn start_tag_redefined_attribute_is_dropped_but_the_scan_continues() {
    // `goto failed` (:4072) jumps INSIDE the loop, after its SKIP_BLANKS: the pair is not added,
    // the next attributes still are. Probed: `<p a="1" a="2" b="3">` → `a="1" b="3"`.
    let (ctx, _) = start("<p a=\"1\" a=\"2\" b=\"3\">");
    assert!(ctx.fatal); // XML_ERR_ATTRIBUTE_REDEFINED
    assert_eq!(
        open_attrs(&ctx),
        vec![
            ("a".to_string(), Some("1".to_string())),
            ("b".to_string(), Some("3".to_string())),
        ]
    );
    // A redefined valueless attribute is dropped the same way.
    let (ctx2, _) = start("<p c c>");
    assert!(ctx2.fatal);
    assert_eq!(open_attrs(&ctx2), vec![("c".to_string(), None)]);
}

#[test]
fn start_tag_misplaced_html_is_discarded() {
    // Probed: `<div><html>x</html></div>` → `<html><body><div>x</div></body></html>` — the tag is
    // discarded but auto-close, the implied skeleton and the depth bump still ran.
    let (ctx, tags) = start_all("<div><html>");
    assert_eq!(tags, vec![StartTag::Opened, StartTag::Discarded]);
    assert!(ctx.fatal);
    assert_eq!(ctx.depth, 1);
    assert_eq!(
        ctx.names,
        vec!["html".to_string(), "body".to_string(), "div".to_string()]
    );
    assert_eq!(
        dump_root_attrs(&ctx),
        "<html><body><div></div></body></html>"
    );
    // A TOP-LEVEL <html> is not misplaced (nameNr == 0).
    let (ctx2, tags2) = start_all("<html>");
    assert_eq!(tags2, vec![StartTag::Opened]);
    assert!(!ctx2.fatal);
    assert_eq!(ctx2.names, vec!["html".to_string()]);
}

#[test]
fn start_tag_misplaced_head_and_body() {
    // A top-level <head> is NOT misplaced: htmlCheckImplied pushes "html"
    // first, so nameNr == 1 and the C's `nameNr != 1` test passes.
    let (ctx, tags) = start_all("<head>");
    assert_eq!(tags, vec![StartTag::Opened]);
    assert!(!ctx.fatal);
    assert_eq!(ctx.names, vec!["html".to_string(), "head".to_string()]);
    assert_eq!(ctx.html, 3);
    // Inside body it IS misplaced.
    let (ctx2, tags2) = start_all("<body><head>");
    assert_eq!(tags2, vec![StartTag::Opened, StartTag::Discarded]);
    assert!(ctx2.fatal);
    assert_eq!(ctx2.depth, 1);
    assert_eq!(ctx2.names, vec!["html".to_string(), "body".to_string()]);
    // A second <body>: ("body","body") is NOT in START_CLOSE, so the open
    // body stays, and depth is bumped ONCE PER match — three bodies, two
    // extra matches, depth 2.
    let (ctx3, tags3) = start_all("<body><body><body>");
    assert_eq!(
        tags3,
        vec![StartTag::Opened, StartTag::Discarded, StartTag::Discarded]
    );
    assert_eq!(ctx3.depth, 2);
    assert_eq!(ctx3.names.len(), 2);
}

#[test]
fn start_tag_stops_at_the_empty_element_slash() {
    // The loop condition excludes '/>' (:4045) — htmlParseElementInternal
    // (b-iii) consumes it and closes the element.
    let (ctx, tag) = start("<br/>");
    assert_eq!(tag, StartTag::Opened);
    assert_eq!(ctx.pos, 3);
    assert_eq!(dump_root_attrs(&ctx), "<html><body><br></br></body></html>");
    // A lone '/' at the END of the input is not a '/>' (NXT(1) is the NUL,
    // not '>'), so the loop runs once more: `a` is a valid valueless
    // attribute and the '/' itself is bogus-dumped to the end.
    let (ctx2, tag2) = start("<p a/");
    assert_eq!(tag2, StartTag::Opened);
    assert_eq!(open_attrs(&ctx2), vec![("a".to_string(), None)]);
    assert_eq!(ctx2.pos, 5);
}

#[test]
fn start_tag_meta_records_its_charset_event() {
    // `meta` feeds htmlCheckMeta (:4121), which b-viii-b-ii turned from a
    // stub into a recorded event the driver acts on.
    let (ctx, tag) = start("<meta charset=\"utf-8\">");
    assert_eq!(tag, StartTag::Opened);
    assert_eq!(
        dump_root_attrs(&ctx),
        "<html><head><meta charset=\"utf-8\"></meta></head></html>"
    );
    assert_eq!(open_attrs(&ctx)[0].1.as_deref(), Some("utf-8"));
    let (pos, name) = ctx.meta_event.expect("the charset attribute fires");
    assert_eq!(name, "utf-8");
    // htmlCheckMeta runs at :4121, after the attribute loop left CUR on the
    // '>' — so the recorded offset IS that '>'.
    assert_eq!(&ctx.input[pos..pos + 1], ">");
}

#[test]
fn start_tag_halted_element_gets_no_attributes() {
    // xmlSAX2StartElement returns BEFORE the attribute loop when nodePush
    // fails (SAX2.c:1685-1692), so a refused element keeps none.
    let mut ctx = HtmlCtx::with_input("<p a=\"1\">");
    for _ in 0..(PARSER_MAX_DEPTH + 1) {
        ctx.nodes.push(ctx.doc.root());
    }
    assert_eq!(ctx.parse_start_tag(), StartTag::Opened);
    assert!(ctx.halted);
    assert_eq!(
        ctx.names,
        vec!["html".to_string(), "body".to_string(), "p".to_string()]
    );
    assert!(ctx.doc.nodes.iter().all(|n| n.kind != NodeKind::Attribute));
}

#[test]
fn parse_attribute_forms() {
    let mut ctx = HtmlCtx::with_input("x=\"1\"");
    assert_eq!(
        ctx.parse_attribute(),
        Some(Attribute {
            name: "x".to_string(),
            value: Some("1".to_string()),
        })
    );
    assert_eq!(ctx.pos, 5);
    assert!(!ctx.fatal);
    // No '=' → the value stays NULL and the cursor sits after the name.
    let mut bare = HtmlCtx::with_input("x");
    assert_eq!(
        bare.parse_attribute(),
        Some(Attribute {
            name: "x".to_string(),
            value: None,
        })
    );
    assert_eq!(bare.pos, 1);
    // Blanks on both sides of the '=' (htmlParseAttribute :3772-3777).
    let mut spaced = HtmlCtx::with_input("x = \"1\"");
    assert_eq!(
        spaced.parse_attribute(),
        Some(Attribute {
            name: "x".to_string(),
            value: Some("1".to_string()),
        })
    );
    assert_eq!(spaced.pos, 7);
    // An invalid first char: NAME_REQUIRED, fatal, nothing consumed.
    let mut bad = HtmlCtx::with_input("1x");
    assert_eq!(bad.parse_attribute(), None);
    assert!(bad.fatal);
    assert_eq!(bad.pos, 0);
    // An unterminated quote: fatal ATTRIBUTE_NOT_FINISHED, value kept.
    let mut unterm = HtmlCtx::with_input("x=\"1");
    let attr = unterm.parse_attribute().expect("the name parses");
    assert_eq!(attr.value.as_deref(), Some("1"));
    assert!(unterm.fatal);
}

// ---- End tag + element ---------------------------------
//
// Probed (real xsltproc --html + the identity sheet): endtag, unexpected, depth, mis2, block,
// attrs, bogus, gt, emptytag, empty2, htmlclose, pclose, dischar, unknown. Text is b-iv, so the
// tests that need to skip text set `pos` by hand.

#[test]
fn end_tag_pops_the_matching_top() {
    // Probe endtag.html: `<p>x</p>` → html>body>p.
    let mut ctx = HtmlCtx::with_input("<p></p>");
    ctx.parse_element_internal(); // p opens, '>' consumed
    assert_eq!(ctx.pos, 3);
    assert_eq!(ctx.name(), Some("p"));
    assert!(ctx.parse_end_tag()); // </p> pops — ret 1
    assert!(!ctx.fatal);
    assert_eq!(ctx.pos, 7);
    assert_eq!(ctx.name(), Some("body"));
    // Closing pops the STACK — the tree keeps the nodes.
    assert_eq!(dump_root(&ctx), "<html><body><p></p></body></html>");
}

#[test]
fn end_tag_unexpected_is_fatal_no_pop() {
    // Probe unexpected.html: `<div><p>x</span></div>` — `</span>` is not
    // on the stack → "Unexpected end tag", recorded, nothing pops.
    let mut ctx = HtmlCtx::with_input("<div></span>");
    ctx.parse_element_internal(); // div opens (html>body>div)
    assert!(!ctx.parse_end_tag());
    assert!(ctx.fatal); // XML_ERR_TAG_NAME_MISMATCH
    assert_eq!(ctx.name(), Some("div"));
    assert_eq!(ctx.pos, 12);
}

#[test]
fn end_tag_misplaced_html_only_drops_depth() {
    // Probe depth.html: `<div><html></html>` — the misplaced <html> is
    // discarded (depth=1); </html> decrements depth instead of popping.
    let mut ctx = HtmlCtx::with_input("<div><html></html>");
    ctx.parse_element_internal(); // div (html>body>div)
    ctx.parse_element_internal(); // <html>: discarded, depth=1
    assert!(ctx.fatal); // XML_HTML_STRUCURE_ERROR
    assert_eq!(ctx.depth, 1);
    assert_eq!(ctx.name(), Some("div")); // html was NOT pushed
    assert!(!ctx.parse_end_tag()); // </html>: depth-- → ret 0
    assert_eq!(ctx.depth, 0);
    assert_eq!(ctx.name(), Some("div")); // nothing popped
}

#[test]
fn end_tag_priority_blocked_is_a_recorded_mismatch() {
    // Probe block.html: `<div><table>x</div>` — table (priority 190)
    // blocks div's (150) auto-close, so the end tag is ignored: the
    // mismatch "div and table" is recorded and NOTHING pops.
    let mut ctx = HtmlCtx::with_input("<div><table></div>");
    ctx.parse_element_internal(); // div
    ctx.parse_element_internal(); // table
    assert!(!ctx.parse_end_tag()); // </div>: blocked by table
    assert!(ctx.fatal);
    assert_eq!(ctx.name(), Some("table")); // nothing popped
}

#[test]
fn end_tag_autoclose_on_close_via_the_end_tag() {
    // Probe em_close.html (b-i): `<div><b>x</div>` — the div end tag
    // implicitly closes b (endTag==3 → mismatch recorded), then pops div.
    let mut ctx = HtmlCtx::with_input("<div><b></div>");
    ctx.parse_element_internal(); // div
    ctx.parse_element_internal(); // b
    assert!(ctx.parse_end_tag()); // </div> pops b then div — ret 1
    assert!(ctx.fatal); // b is endTag==3 (auto_close_on_close)
    assert_eq!(ctx.name(), Some("body")); // BOTH b and div popped
    assert_eq!(
        dump_root(&ctx),
        "<html><body><div><b></b></div></body></html>"
    );
}

#[test]
fn end_tag_bogus_name_is_silent() {
    // Probe bogus.html: `</0>` — htmlParseHTMLName returns NULL and the C
    // returns 0 WITHOUT an error; only '</' is consumed (the '0' becomes
    // text in b-iv).
    let mut ctx = HtmlCtx::with_input("</0>tail");
    assert!(!ctx.parse_end_tag());
    assert!(!ctx.fatal); // NO error raised (probe: empty stderr)
    assert_eq!(ctx.pos, 2); // '</' consumed, '0' left for the text
}

#[test]
fn end_tag_requires_lt_slash() {
    // The defensive LTSLASH_REQUIRED check (the content loop tests first).
    let mut ctx = HtmlCtx::with_input("x");
    assert!(!ctx.parse_end_tag());
    assert!(ctx.fatal);
    assert_eq!(ctx.pos, 0);
    let mut ctx2 = HtmlCtx::with_input("<");
    assert!(!ctx2.parse_end_tag()); // NXT(1) is None, not '/'
    assert!(ctx2.fatal);
    assert_eq!(ctx2.pos, 0);
}

#[test]
fn end_tag_gt_required_skips_to_the_gt_and_still_pops() {
    // Probe attrs.html: `<p>x</p foo>` — after the name, blanks then 'f':
    // GT_REQUIRED recorded, skip to '>' (then consume), and the end tag
    // STILL pops p.
    let mut ctx = HtmlCtx::with_input("<p>x</p foo>");
    ctx.parse_element_internal(); // p opens, pos=3 ('x')
    ctx.pos = 4; // AT the '<' (text 'x' is b-iv)
    assert!(ctx.parse_end_tag()); // ret true — p popped
    assert!(ctx.fatal); // XML_ERR_GT_REQUIRED "End tag : expected '>'"
    assert_eq!(ctx.pos, 12);
    assert_eq!(ctx.name(), Some("body"));
}

#[test]
fn end_tag_at_eof_without_gt_still_pops() {
    // `</p` at the very end: GT_REQUIRED recorded, the skip loop stops at
    // the end, no '>' to consume — and the pop still happens.
    let mut ctx = HtmlCtx::with_input("<p></p");
    ctx.parse_element_internal(); // p opens, pos=3
    assert!(ctx.parse_end_tag());
    assert!(ctx.fatal); // GT_REQUIRED
    assert_eq!(ctx.name(), Some("body"));
    assert_eq!(ctx.pos, 6); // '</p' fully consumed, no '>' to eat
}

#[test]
fn element_slash_gt_closes_a_non_empty_element() {
    // Probe emptytag.html: `<p a="1"/>` — p is NOT DTD-empty, but the
    // '/>' branch closes it right after the start tag.
    let mut ctx = HtmlCtx::with_input("<p a=\"1\"/>");
    ctx.parse_element_internal();
    assert!(!ctx.fatal);
    assert_eq!(ctx.name(), Some("body")); // p popped
    assert_eq!(ctx.pos, 10);
    assert_eq!(dump_root(&ctx), "<html><body><p></p></body></html>");
    // The attribute is on the p node.
    let root = ctx.doc.root();
    let html = ctx.doc.children(root)[0];
    let body = ctx.doc.children(html)[0];
    let p = ctx.doc.children(body)[0];
    let attrs = ctx.doc.attributes(p);
    assert_eq!(attrs.len(), 1);
    assert_eq!(ctx.doc.get(attrs[0]).name, "a");
    assert_eq!(ctx.doc.get(attrs[0]).value.as_deref(), Some("1"));
}

#[test]
fn element_discarded_slash_gt_closes_the_top() {
    // Probe dischar.html: `<div><head/>` — head is DISCARDED (misplaced),
    // but ElementInternal continues with name = the TOP ("div"), so the
    // '/>' closes DIV — the C's quirk (2.11.9 has no discard guard).
    let mut ctx = HtmlCtx::with_input("<div><head/>");
    ctx.parse_element_internal(); // div (html>body>div)
    ctx.parse_element_internal(); // <head/>: discarded, depth=1
    assert!(ctx.fatal); // XML_HTML_STRUCURE_ERROR misplaced head
    assert_eq!(ctx.depth, 1);
    assert_eq!(ctx.name(), Some("body")); // div popped by the '/>' branch
    assert_eq!(ctx.pos, 12);
    assert_eq!(dump_root(&ctx), "<html><body><div></div></body></html>");
}

#[test]
fn element_gt_required_at_eof_autocloses() {
    // Probe gt.html: `<p` — the start tag opens p, then the input ends:
    // GT_REQUIRED recorded, p popped, finish_element_parsing → CUR==0 →
    // auto_close_on_end empties the stack. The tree keeps p.
    let mut ctx = HtmlCtx::with_input("<p");
    ctx.parse_element_internal();
    assert!(ctx.fatal); // XML_ERR_GT_REQUIRED
    assert!(ctx.names.is_empty());
    assert_eq!(dump_root(&ctx), "<html><body><p></p></body></html>");
}

#[test]
fn element_unknown_tag_is_recorded_but_opened() {
    // Probe unknown.html: `<nosuch>x</nosuch>` — "Tag nosuch invalid"
    // recorded, the element still opens and the end tag pops it.
    let mut ctx = HtmlCtx::with_input("<nosuch></nosuch>");
    ctx.parse_element_internal();
    assert!(ctx.fatal); // XML_HTML_UNKNOWN_TAG
    assert_eq!(ctx.name(), Some("nosuch"));
    assert!(ctx.parse_end_tag());
    assert_eq!(ctx.name(), Some("body"));
}

#[test]
fn element_dtd_empty_closes_after_the_gt() {
    // `<br>` (no slash): the DTD-empty branch closes it right after '>'.
    let mut ctx = HtmlCtx::with_input("<br>");
    ctx.parse_element_internal();
    assert!(!ctx.fatal);
    assert_eq!(ctx.name(), Some("body"));
    assert_eq!(ctx.pos, 4);
    assert_eq!(dump_root(&ctx), "<html><body><br></br></body></html>");
    // A NON-empty element stays open.
    let mut ctx2 = HtmlCtx::with_input("<p>");
    ctx2.parse_element_internal();
    assert_eq!(ctx2.name(), Some("p"));
}

#[test]
fn element_internal_halted_returns_immediately() {
    // instate == XML_PARSER_EOF (the nodePush depth halt): the C returns
    // before htmlParseStartTag — nothing is parsed.
    let mut ctx = HtmlCtx::with_input("<p>");
    ctx.halted = true;
    ctx.parse_element_internal();
    assert!(ctx.names.is_empty());
    assert_eq!(ctx.pos, 0);
}

#[test]
fn finish_element_parsing_only_at_eof() {
    let mut ctx = HtmlCtx::with_input("<p> x");
    ctx.parse_element_internal(); // p opens, pos=3 (' ')
    ctx.finish_element_parsing(); // mid-input: nothing
    assert_eq!(ctx.names.len(), 3);
    ctx.pos = 5; // EOF
    ctx.finish_element_parsing();
    assert!(ctx.names.is_empty());
}

#[test]
fn check_paragraph_opens_html_body_p_at_top_level() {
    // Probe text.html: `hello world` → `<html><body><p>hello world</p>`.
    let mut ctx = HtmlCtx::with_input("hello world");
    assert!(ctx.check_paragraph());
    assert_eq!(
        ctx.names,
        vec!["html".to_string(), "body".to_string(), "p".to_string()]
    );
    assert_eq!(ctx.html, 10);
    ctx.sax_characters("hello world");
    assert_eq!(
        dump_root_text(&ctx),
        "<html><body><p>hello world</p></body></html>"
    );
}

#[test]
fn check_paragraph_is_a_noop_inside_an_open_element() {
    let mut ctx = HtmlCtx::new();
    ctx.name_push("p");
    ctx.tree_start("p");
    assert!(!ctx.check_paragraph());
    assert_eq!(ctx.names, vec!["p".to_string()]);
    // "head" implies a p — and auto_close closes the open head first.
    let mut ctx2 = HtmlCtx::new();
    ctx2.check_implied("head");
    ctx2.name_push("head");
    ctx2.tree_start("head");
    assert!(ctx2.check_paragraph());
    assert_eq!(
        ctx2.names,
        vec!["html".to_string(), "body".to_string(), "p".to_string()]
    );
    // Probe textinhead.html: `<head>x</head>` → html>[head, body>p>x].
    assert_eq!(
        dump_root_text(&ctx2),
        "<html><head></head><body><p></p></body></html>"
    );
}

#[test]
fn char_data_chunk_boundary_opens_the_paragraph() {
    // Probe big1000.html (`<html>` + 1001 blanks + `<p>x</p>`): the first
    // 1000-BYTE chunk ends with CUR == ' ' (not '<') → are_blanks is false
    // → check_paragraph fires → body + p, and the whole run lands in p.
    let input = format!("<html>{}<p>x</p>", " ".repeat(1001));
    let mut ctx = HtmlCtx::with_input(&input);
    ctx.parse_element_internal(); // html, pos=6
    ctx.parse_char_data();
    assert_eq!(
        ctx.names,
        vec!["html".to_string(), "body".to_string(), "p".to_string()]
    );
    assert_eq!(ctx.pos, 6 + 1001);
    let p = ctx.cur().expect("p is open");
    // ONE coalesced text node holding all 1001 blanks.
    assert_eq!(text_kids(&ctx, p), vec![" ".repeat(1001)]);
}

#[test]
fn sax_characters_without_an_open_element_is_dropped() {
    // xmlSAX2Text: `ctxt->node == NULL` → return.
    let mut ctx = HtmlCtx::new();
    ctx.sax_characters("orphan");
    assert!(ctx.doc.children(ctx.doc.root()).is_empty());
}

#[test]
fn comment_incorrectly_closed_by_bang_gt() {
    // `<!--a--!>` — the window catches '!--' + '>' before 'a' is followed by
    // another '-', so the content stops at "a" and the node IS emitted.
    let mut ctx = HtmlCtx::with_input("<!--a--!>");
    ctx.parse_comment();
    assert!(ctx.fatal);
    assert_eq!(dump_root_nodes(&ctx), "C[a]|");
    assert_eq!(ctx.pos, 9);
}

#[test]
fn comment_attach_to_the_open_element() {
    // probe c18.html: `<head><!-- h --></head>` → the comment is head's child.
    let mut ctx = HtmlCtx::with_input("<head><!-- h --></head>");
    assert_eq!(ctx.parse_start_tag(), StartTag::Opened);
    ctx.pos += 1; // htmlParseElementInternal consumes the '>'
    ctx.parse_comment();
    assert!(!ctx.fatal);
    assert_eq!(dump_root_nodes(&ctx), "E[html]|E[head]|C[ h ]|");
}

#[test]
fn pi_attach_to_the_open_element() {
    let mut ctx = HtmlCtx::with_input("<p><?x y?></p>");
    assert_eq!(ctx.parse_start_tag(), StartTag::Opened);
    ctx.pos += 1;
    ctx.parse_pi();
    assert!(!ctx.fatal);
    assert_eq!(dump_root_nodes(&ctx), "E[html]|E[body]|E[p]|P[x=y?]|");
}

#[test]
fn stdin_identity_attribute_values_reencode_the_raw_byte() {
    // htmlParseHTMLAttribute re-encodes every char it reads
    // (HTMLparser.c:2832-2857), so an attribute value holds U+00E9 where a
    // TEXT node keeps the raw byte 0xE9 — probe8 attr-e9: value-of answers
    // `caf\xc3\xa9` and the dump writes `title="caf&#xE9;"`.
    fn find(doc: &Document, node: NodeId, name: &str) -> Option<NodeId> {
        if doc.get(node).name == name {
            return Some(node);
        }
        doc.children(node)
            .iter()
            .copied()
            .find_map(|c| find(doc, c, name))
    }
    let doc = html_parse_bytes(
        b"<p title=\"caf\xe9\">x</p>\n",
        Some("UTF-8"),
        HintRoad::Stdin,
    )
    .expect("the road decodes");
    let p = find(&doc, doc.root(), "p").expect("the p element");
    let title = doc.attribute(p, "title").expect("the title attribute");
    assert_eq!(doc.get(title).value.as_deref(), Some("caf\u{E9}"));
    // The TEXT node keeps the RAW byte as a marker instead (probe6 a-one:
    // `T[\xe9]`) — the two roads disagree on purpose.
    let text_doc = html_parse_bytes(b"<p>\xe9</p>\n", Some("UTF-8"), HintRoad::Stdin)
        .expect("the road decodes");
    let p = find(&text_doc, text_doc.root(), "p").expect("the p element");
    let text = text_doc
        .children(p)
        .iter()
        .copied()
        .find(|&c| text_doc.get(c).kind == crate::tree::NodeKind::Text)
        .expect("the text node");
    assert_eq!(
        text_doc.get(text).value.as_deref(),
        Some(crate::serialize::raw_marker(0xE9).as_str())
    );
}

#[test]
fn a_bad_byte_in_a_start_tag_mutes_the_later_callbacks() {
    // The start tag's bogus-attribute dump advances with the C's
    // `NEXT` = `xmlNextChar` (HTMLparser.c:309), and landing on a byte the
    // reader could not decode raises INVALID_CHAR — `__xmlErrEncoding`
    // (parserInternals.c:132-152) for a byte that is not proper UTF-8,
    // `xmlErrEncodingInt` (:188-206) for a value IS_CHAR rejects. BOTH set
    // **`disableSAX = 1`** when `recovery == 0` (always false for xsltproc)
    // and leave `instate` ALONE, so the parse CONTINUES.
    //
    // What goes silent is exactly the `!ctxt->disableSAX` guard: char data
    // (:3212 / :3241), comments (:3566), PIs (:3373 / :3438), the script/style
    // run still open at the end (:3161) and the content loop's stray `<`
    // (:4891). What does NOT: `startElement` (:4128), `endElement` (:4241) and
    // `htmlParseReference`'s `characters` (:4287-4305).
    //
    // Judge, a probe: `<p\xe9>x</p><q>y</q>` → `E[html]|E[body]|E[p]|E[q]|` — four
    // elements and ZERO text nodes.
    use crate::tree::NodeKind;
    let muted = identity_kinds(b"<p\xe9>x</p><q>y</q>\n");
    assert_eq!(
        muted.iter().filter(|&&k| k == NodeKind::Element).count(),
        4,
        "html, body, p and q all still fire: {muted:?}"
    );
    assert!(
        !muted.contains(&NodeKind::Text) && !muted.contains(&NodeKind::Comment),
        "every later character-data and comment callback is muted: {muted:?}"
    );
    // A COMMENT and a PI behind the tag are muted the same way (probe4
    // t-comment-after / t-pi-after), and a NESTED element keeps its name but
    // loses its text (t-nested-text).
    assert_eq!(
        identity_kinds(b"<p\xe9><!--c-->x</p>\n"),
        identity_kinds(b"<p\xe9></p>\n")
    );
    assert_eq!(
        identity_kinds(b"<p\xe9><?pi y?></p>\n"),
        identity_kinds(b"<p\xe9></p>\n")
    );
    assert_eq!(
        identity_kinds(b"<p\xe9><q>y</q></p>\n"),
        vec![NodeKind::Element; 4],
        "html, body, p, q — no text"
    );
    // The IS_CHAR-REJECTED value takes the SAME road (probe1 x-name-surrogate /
    // x-name-fffe: the judge prints `E[html]|E[body]|E[p]|` on both).
    let sur = identity_kinds(b"<p\xed\xa0\x80>x</p>\n");
    assert_eq!(sur, vec![NodeKind::Element; 3]);
    assert_eq!(identity_kinds(b"<p\xef\xbf\xbe>x</p>\n"), sur);

    // A REFERENCE is NOT guarded (:4287-4305) — probe4 t-ref-after:
    // `<p\xe9>&amp;x</p>` → `T[&amp;]`, the '&' still lands and the 'x' does not.
    let doc = html_parse_bytes(b"<p\xe9>&amp;x</p>\n", Some("UTF-8"), HintRoad::Stdin)
        .expect("the identity road decodes");
    fn find(doc: &Document, node: NodeId, name: &str) -> Option<NodeId> {
        if doc.get(node).name == name {
            return Some(node);
        }
        doc.children(node).iter().find_map(|&c| find(doc, c, name))
    }
    let p = find(&doc, doc.root(), "p").expect("the p element");
    assert_eq!(
        doc.children(p)
            .iter()
            .map(|&c| doc.get(c).kind)
            .collect::<Vec<_>>(),
        vec![NodeKind::Text],
        "htmlParseReference's characters is unguarded"
    );

    // CONTROLS — SAME before and after, so the change is a strict refinement:
    // a bad byte in TEXT is decoded by `htmlCurrentChar`, whose
    // encoding_error arm (:537-571) does NOT touch disableSAX, and the byte
    // after a CLOSED tag never reaches a tag-road `NEXT`.
    assert!(identity_kinds(b"<p>x</p><q>y</q>\n").contains(&NodeKind::Text));
    assert!(identity_kinds(b"<p>\xe9x</p>\n").contains(&NodeKind::Text));
    assert!(identity_kinds(b"<p>x</p>\xe9y\n").contains(&NodeKind::Text));
    // A VALID utf-8 sequence inside the tag is not a bad byte at all.
    assert!(identity_kinds(b"<p\xc3\xa9>x</p>\n").contains(&NodeKind::Text));
}

#[test]
fn driver_script_close_tag_rules() {
    // s7.html: an element inside the script is SWALLOWED as raw text.
    let ctx = parse("<script><p>x</p></script>\n");
    assert_eq!(
        dump_tree(&ctx),
        "<html><head><script>CD[<p>x]</script>T[\n]</head></html>"
    );
    // s2.html / s14.html: `</` followed by a NON-letter does not end the run.
    let ctx = parse("<script>a</ b>c</script>\n");
    assert_eq!(
        dump_tree(&ctx),
        "<html><head><script>CD[a</ b>c]</script>T[\n]</head></html>"
    );
    let ctx = parse("<script>a</1>b</script>\n");
    assert_eq!(
        dump_tree(&ctx),
        "<html><head><script>CD[a</1>b]</script>T[\n]</head></html>"
    );
    // s10.html: the script stays inside its parent element.
    let ctx = parse("<p>a<script>x</script>b</p>\n");
    assert_eq!(
        dump_tree(&ctx),
        "<html><body><p>T[a]<script>CD[x]</script>T[b]</p>T[\n]</body></html>"
    );
}

#[test]
fn driver_script_unclosed() {
    // s3.html `<script>x` (EOF) and s11.html `<script>a</script` (the end
    // tag runs out of input): the script still closes at the end.
    let ctx = parse("<script>x");
    assert_eq!(
        dump_tree(&ctx),
        "<html><head><script>CD[x]</script></head></html>"
    );
    let ctx = parse("<script>a</script");
    assert_eq!(
        dump_tree(&ctx),
        "<html><head><script>CD[a]</script></head></html>"
    );
}

#[test]
fn driver_script_recovery_breaks_only_on_a_matching_close_tag() {
    // ctxt->recovery (HTML_PARSE_RECOVER, :3113-3131) — xsltproc never sets
    // it, so the branch is dead in practice; the bit is set here to cover it.
    // RECOVERY: `</div>` does not match the element name → the error is
    // recorded, `</div>` is copied as text, and the run ends at `</script>`.
    let mut ctx = HtmlCtx::with_input("<script>a</div>b</script>");
    ctx.options = HTML_PARSE_RECOVER;
    ctx.parse_document();
    assert!(ctx.fatal);
    assert_eq!(
        dump_tree(&ctx),
        "<html><head><script>CD[a</div>b]</script></head></html>"
    );
    // NO recovery: `</div>` ends the run at once (its NXT(2) is a letter),
    // the stray end tag pops nothing, and the second run coalesces into the
    // first — the s13.html shape.
    let ctx = parse("<script>a</div>b</script>");
    assert_eq!(
        dump_tree(&ctx),
        "<html><head><script>CD[ab]</script></head></html>"
    );
    // The match is CASE-INSENSITIVE (xmlStrncasecmp): `</SCRIPT>` ends the
    // run under recovery, and htmlParseHTMLName lowercases it on the way out.
    let mut ctx = HtmlCtx::with_input("<script>a</SCRIPT>b");
    ctx.options = HTML_PARSE_RECOVER;
    ctx.parse_document();
    // "b" then implies body > p: head is a NO_CONTENT element, so
    // auto_close(p) closes it and check_implied adds body under html.
    assert_eq!(
        dump_tree(&ctx),
        "<html><head><script>CD[a]</script></head><body><p>T[b]</p></body></html>"
    );
}

// ---- The mid-stream bad pair, HTML road -------------------

/// The MID-STREAM bad pair (HIGH + non-low): the C returns -2 KEEPING the converted prefix
/// (encoding.c:551-555) and the next grow fails → `xmlHaltParser`. The parse runs on the prefix
/// truncated at the grow-schedule halt, KEEPS the text runs completed before the halt and DROPS the
/// run in progress at it. The `xx` run is terminated by the `&amp;` entity (flushed → kept) and `&`
/// itself is emitted; the `yy`+A's run is open at the halt → dropped. Judge: `T[xx&amp;]` (body
/// offset 546).
#[test]
fn midstream_bad_pair_keeps_completed_text_and_elements() {
    // The shape must sit BEYOND the EMPTY limit (body offset
    // > 500) so the truncated-prefix road still runs — the old 43-char shape
    // is EMPTY on the judge (probe sA: b''), and
    // `midstream_bad_pair_empty_regime_sniff_road` covers the empty regime.
    // 230 A's + the `xx&amp;yy` run → M_len 273 → body offset 546; the halt
    // lands at c = 273-249 = 24, the first A, so `xx&amp;` is completed.
    let mut bytes = b"\xFF\xFE".to_vec();
    bytes.extend(u16(
        &format!(
            "<html><body><p>xx&amp;yy{}</p></body></html>\n",
            "A".repeat(230)
        ),
        true,
    ));
    bytes.extend_from_slice(&[0x00, 0xD8, 0x41, 0x00]); // HIGH then 'A'
    assert_eq!(
        dump_bytes(&bytes),
        "<html><body><p>T[xx&]</p></body></html>"
    );
}

/// The C's `if (ctxt->instate == XML_PARSER_EOF) return;` (HTMLparser.c:3158) — the midstream halt
/// sets instate == EOF, so a script/style run still OPEN at the halt is DROPPED, while a run the
/// loop CLOSED before the halt is kept (:3161, disableSAX still 0). Probed —
/// `scr-open-*`/`style-open-*` (the judge keeps `E[script]` with NO text child) vs `scr-closed-*`
/// (T[...] kept).
#[test]
fn running_out_drops_an_open_script_run_and_keeps_a_closed_one() {
    // OPEN at the halt: the pending content is dropped.
    let mut ctx = HtmlCtx::with_short_input("<html><body><script>abc", 23);
    ctx.parse_document();
    assert_eq!(
        dump_tree(&ctx),
        "<html><body><script></script></body></html>"
    );

    // CLOSED before the halt: the content survives.
    let mut ctx2 = HtmlCtx::with_short_input("<html><body><script>abc</script>", 32);
    ctx2.parse_document();
    assert_eq!(
        dump_tree(&ctx2),
        "<html><body><script>CD[abc]</script></body></html>"
    );

    // Without the flag the same open run is kept (true EOF, instate != EOF).
    let mut ctx3 = HtmlCtx::with_input("<html><body><script>abc");
    ctx3.parse_document();
    assert_eq!(
        dump_tree(&ctx3),
        "<html><body><script>CD[abc]</script></body></html>"
    );
}

/// The C's NXT(1)/NXT(2) read RAW bytes past the
/// midstream truncation (the char buffer holds B bytes, the halt is at
/// c = B-249), so a `</` + LETTER straddling the halt still BREAKS the
/// script loop and its content is KEPT (probe502 `scr-straddle-*`: `<` at
/// c-1 with `/s` past the cut → the judge keeps T[A]). The slack carries
/// those bytes; without it the truncated text cannot see them and the open
/// run is dropped.
#[test]
fn script_close_straddling_the_halt_uses_the_slack_lookahead() {
    // `<script>A` truncated with `<` the last byte, slack `/s...`: the C
    // breaks at `<` → the content "A" is kept.
    let mut ctx = HtmlCtx::with_short_input("<html><body><script>A</script", 22);
    ctx.parse_document();
    assert_eq!(
        dump_tree(&ctx),
        "<html><body><script>CD[A]</script></body></html>"
    );

    // The same bytes WITHOUT the slack: the break cannot see `/s` → the `<`
    // is copied and the open run is dropped (no text child).
    let mut ctx2 = HtmlCtx::with_short_input("<html><body><script>A<", 22);
    ctx2.parse_document();
    assert_eq!(
        dump_tree(&ctx2),
        "<html><body><script></script></body></html>"
    );

    // A `/` the slack does NOT complete with a letter: no break — the `<`
    // is copied and the open run dropped (the C's NXT(2) reads the same
    // non-letter byte).
    let mut ctx3 = HtmlCtx::with_short_input("<html><body><script>A< 1", 22);
    ctx3.parse_document();
    assert_eq!(
        dump_tree(&ctx3),
        "<html><body><script></script></body></html>"
    );
}

/// The ATTRIBUTE road KEEPS the bytes. `htmlParseHTMLAttribute` re-encodes U+DC00
/// (HTMLparser.c:2832-2857) and the `c < 0x10000` arm writes the very same invalid UTF-8, so the
/// C's tree holds raw `ED B0 80` and the serializer writes it verbatim (probed:
/// `A[x\xed\xb0\x80y]`, rc 0). Ours holds the KEEP markers instead and every save path puts the
/// byte back.
#[test]
fn lone_low_surrogate_attribute_keeps_its_bytes() {
    // a01: UTF-16LE, quoted value.
    let mut le = b"\xFF\xFE".to_vec();
    le.extend(u16("<html><body><p a=\"x", true));
    le.extend_from_slice(&[0x00, 0xDC]);
    le.extend(u16("y\">z</p></body></html>\n", true));
    let doc = html_parse_bytes(&le, None, HintRoad::File).expect("the bytes decode");
    assert_eq!(
        attr_values(&doc),
        vec![format!("x{}{}{}y", keep(0xED), keep(0xB0), keep(0x80))]
    );
    // The TEXT node beside it is untouched — only the attribute keeps them.
    assert_eq!(dump_doc(&doc), "<html><body><p>T[z]</p></body></html>");

    // a02: the same resource in UTF-16BE.
    let mut be = b"\xFE\xFF".to_vec();
    be.extend(u16("<html><body><p a=\"x", false));
    be.extend_from_slice(&[0xDC, 0x00]);
    be.extend(u16("y\">z</p></body></html>\n", false));
    let doc = html_parse_bytes(&be, None, HintRoad::File).expect("the bytes decode");
    assert_eq!(
        attr_values(&doc),
        vec![format!("x{}{}{}y", keep(0xED), keep(0xB0), keep(0x80))]
    );

    // a03: the value IS the surrogate alone.
    let mut only = b"\xFF\xFE".to_vec();
    only.extend(u16("<html><body><p a=\"", true));
    only.extend_from_slice(&[0x00, 0xDC]);
    only.extend(u16("\">z</p></body></html>\n", true));
    let doc = html_parse_bytes(&only, None, HintRoad::File).expect("the bytes decode");
    assert_eq!(
        attr_values(&doc),
        vec![format!("{}{}{}", keep(0xED), keep(0xB0), keep(0x80))]
    );

    // a05: an UNQUOTED value keeps them too.
    let mut bare = b"\xFF\xFE".to_vec();
    bare.extend(u16("<html><body><p a=x", true));
    bare.extend_from_slice(&[0x00, 0xDC]);
    bare.extend(u16("y>z</p></body></html>\n", true));
    let doc = html_parse_bytes(&bare, None, HintRoad::File).expect("the bytes decode");
    assert_eq!(
        attr_values(&doc),
        vec![format!("x{}{}{}y", keep(0xED), keep(0xB0), keep(0x80))]
    );
}

/// A `<meta>` with nothing to switch on records nothing: htmlParseStartTag
/// only calls htmlCheckMeta when `nbatts != 0` (:4120), and every arm of the
/// walk (:3922-3928) needs a non-NULL value.
#[test]
fn meta_event_needs_an_attribute_with_a_value() {
    // No attributes at all.
    assert_eq!(parse("<meta>").meta_event, None);
    // A valueless `charset`: `value == NULL`, every arm is skipped.
    assert_eq!(parse("<meta charset>").meta_event, None);
    // http-equiv that is not Content-Type, and no charset attribute.
    assert_eq!(
        parse("<meta http-equiv=\"generator\" content=\"x\">").meta_event,
        None
    );
    // Content-Type, but no `charset=` inside the content.
    assert_eq!(
        parse("<meta http-equiv=\"Content-Type\" content=\"text/html\">").meta_event,
        None
    );
}

/// probe a01/a13/b16 — a plain `id` attribute registers on ANY element.
#[test]
fn html_id_plain_id_registers_on_any_element() {
    assert_eq!(
        id_table("<div id=\"foo\">x</div>"),
        vec![("foo".to_string(), "div".to_string())]
    );
    assert_eq!(
        id_table("<div id=\"foo\"><p id=\"bar\">y</p></div>"),
        vec![
            ("bar".to_string(), "p".to_string()),
            ("foo".to_string(), "div".to_string())
        ]
    );
    // b08: the VALUE is case-sensitive.
    assert_eq!(
        id_table("<div id=\"FOO\">x</div>"),
        vec![("FOO".to_string(), "div".to_string())]
    );
}

/// a20/b11/b15/b17 — the bare names only, and a DISCARDED tag never gets
/// there: its attributes are never attached at all.
#[test]
fn html_id_needs_the_bare_attribute_name() {
    // a20: HTML never namespace-splits, so `x:id` is not `xml:id` or `id`.
    assert!(id_table("<div xmlns:x=\"u\" x:id=\"foo\">z</div>").is_empty());
    // b11: the ELEMENT's name is irrelevant, a prefixed one included.
    assert_eq!(
        id_table("<x:a id=\"foo\">z</x:a>"),
        vec![("foo".to_string(), "x:a".to_string())]
    );
    // b15: the implied head registers too.
    assert_eq!(
        id_table("<head id=\"foo\">x</head>"),
        vec![("foo".to_string(), "head".to_string())]
    );
    // b17: the misplaced <html> is DISCARDED (probe: the tree keeps one
    // html), so its id attribute is never attached nor registered.
    assert!(id_table("<div><html id=\"foo\">x</html></div>").is_empty());
}

#[test]
fn html_implied_skeleton_stamps_where_its_own_name_ends() {
    // htmlCheckImplied fires startElement right after the element NAME
    // (HTMLparser.c:1648-1650/1688-1690, called from :4004 — before the
    // attribute loop), while the tag's own element is stamped from
    // htmlParseStartTag's callback (:4130) on the `>`. Probe p14: the judge
    // answers html=1, body=1, div=2, class=2, t=2.
    let doc = html_parse("<div\nclass=\"a\">t</div>\n");
    assert_eq!(
        line_dump(&doc),
        "R=0E[html]=1E[body]=1E[div]=2T[t]=2A[class]=2T[\n]=3"
    );
}

/// In a document with a DOCTYPE, an element behind the closed root becomes its sibling.
#[test]
fn an_element_after_the_end_is_a_sibling_of_the_root() {
    let dump = |doctype: &str| {
        let doc = html_parse(&format!(
            "{doctype}<html><body><p>a</p></body></html><p>b</p>"
        ));
        let root = doc.root();
        doc.children(root)
            .iter()
            .filter(|&&n| doc.get(n).kind == crate::tree::NodeKind::Element)
            .count()
    };
    assert_eq!([dump(""), dump("<!DOCTYPE html>")], [1, 2]);
}
