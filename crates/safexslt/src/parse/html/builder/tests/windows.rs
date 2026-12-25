//! Tests: windows.

use super::*;

#[test]
fn the_flush_block_counts_copied_bytes_not_marker_pairs() {
    // `htmlParseCharDataInternal` flushes at `nbchar >= HTML_PARSER_BIG_BUFFER_SIZE` (2.11.9
    // HTMLparser.c:3206) and `nbchar` counts the COPIED bytes only — the IS_CHAR-rejected value
    // takes the ERROR branch (:3199-3204) and is NOT copied. A KEEP-marker pair stands for exactly
    // such a byte, so counting its halves would (a) shift the block boundary and (b) SPLIT a pair
    // across two flushes, leaving a stray prefix the serializer collapses against whatever follows
    // it. Probed (16 shapes, 0 DIFF) and probe3.
    fn text_of(doc: &Document, name: &str) -> String {
        fn find(doc: &Document, node: NodeId, name: &str) -> Option<NodeId> {
            if doc.get(node).name == name {
                return Some(node);
            }
            doc.children(node).iter().find_map(|&c| find(doc, c, name))
        }
        let at = find(doc, doc.root(), name).expect("the element");
        doc.children(at)
            .iter()
            .filter(|&&c| doc.get(c).kind == crate::tree::NodeKind::Text)
            .map(|&c| doc.get(c).value.clone().unwrap_or_default())
            .collect()
    }
    let run = |head: usize, tail: usize| {
        let mut bytes = b"<p>".to_vec();
        bytes.extend(std::iter::repeat_n(b'a', head));
        bytes.extend_from_slice(b"\xED\xA0\x80");
        bytes.extend(std::iter::repeat_n(b'a', tail));
        bytes.extend_from_slice(b"</p>\n");
        html_parse_bytes(&bytes, Some("UTF-8"), HintRoad::Stdin).expect("the road decodes")
    };
    // The value sits 999 copied bytes in: the C's block fills at the 1000th
    // COPIED byte, which is the LAST 'a' — one flush, one node of 1002 a's.
    assert_eq!(text_of(&run(999, 3), "p"), "a".repeat(1002));
    // Exactly at the boundary: the C flushes 1000 a's first, then the 3.
    assert_eq!(text_of(&run(1000, 3), "p"), "a".repeat(1003));
    // Before the boundary, and two values straddling it.
    assert_eq!(text_of(&run(10, 3), "p"), "a".repeat(13));
    let mut bytes = b"<p>".to_vec();
    bytes.extend(std::iter::repeat_n(b'a', 998));
    bytes.extend_from_slice(b"\xED\xA0\x80\xED\xA0\x80");
    bytes.extend_from_slice(b"aaa</p>\n");
    let doc = html_parse_bytes(&bytes, Some("UTF-8"), HintRoad::Stdin).expect("the road decodes");
    assert_eq!(text_of(&doc, "p"), "a".repeat(1001));
    // A script/style run counts the same way (:3135-3142).
    let mut bytes = b"<p><script>".to_vec();
    bytes.extend(std::iter::repeat_n(b'a', 999));
    bytes.extend_from_slice(b"\xED\xA0\x80");
    bytes.extend_from_slice(b"aaa</script></p>\n");
    let doc = html_parse_bytes(&bytes, Some("UTF-8"), HintRoad::Stdin).expect("the road decodes");
    assert_eq!(text_of(&doc, "script"), "a".repeat(1002));
}

/// The halt BEYOND the window, end to end, on markup where
/// the truncation is OBSERVABLE — a tag cut in half leaves no element. The two
/// matching difftest cases are `tests/cases/html-utf16le-midstream-bad-pair-
/// halt-span` (body_off 538) and `...-halt-tokens` (body_off 720).
#[test]
fn midstream_bad_pair_halts_past_the_window() {
    let bad = [0x00, 0xD8, 0x41, 0x00];
    // body_off 538 → c_out3 20 → H 21 → "<html><body><p><div": `<span>` cut.
    let mut bytes = b"\xFF\xFE".to_vec();
    bytes.extend(u16(
        &format!("<html><body><p><div><span>{}", "A".repeat(269 - 26)),
        true,
    ));
    bytes.extend_from_slice(&bad);
    assert_eq!(
        dump_bytes(&bytes),
        "<html><body><p></p><div></div></body></html>"
    );
    // body_off 720 → c_out3 111 → H 112: 18 whole tokens then `<t01`.
    let tokens: String = (0..60u32).map(|i| format!("<t{:03}>", i)).collect();
    let mut bytes2 = b"\xFF\xFE".to_vec();
    bytes2.extend(u16(&tokens, true));
    bytes2.extend_from_slice(&bad);
    let dump = dump_bytes(&bytes2);
    // H = 112 cuts inside token 18 (`<t018>` starts at char 108), so token 17
    // is the last whole one and nothing from 18 on exists.
    assert!(dump.contains("t017"), "{dump}");
    assert!(!dump.contains("t018"), "{dump}");
    assert!(!dump.contains("t059"), "{dump}");
}

/// The CHAOS window end to end on the SNIFF road — the
/// judge's trees (probe7) are E[ht]/E[htm]/E[bo]/E[bod] for body offsets
/// 502/504/514/516: the parse ran on M[0..H), H = c_out3+1.
#[test]
fn midstream_bad_pair_chaos_window_sniff_road() {
    let bad = [0x00, 0xD8, 0x41, 0x00]; // HIGH then 'A'
    let text = |n: usize| format!("<html><body><p>{}</p></body></html>\n", "A".repeat(n));
    // N=217 → body offset 502 → H=3 → "<ht".
    let mut bytes = b"\xFF\xFE".to_vec();
    bytes.extend(u16(&text(217), true));
    bytes.extend_from_slice(&bad);
    assert_eq!(dump_bytes(&bytes), "<html><body><ht></ht></body></html>");
    // N=218 → offset 504 → H=4 → "<htm".
    let mut bytes2 = b"\xFF\xFE".to_vec();
    bytes2.extend(u16(&text(218), true));
    bytes2.extend_from_slice(&bad);
    assert_eq!(dump_bytes(&bytes2), "<html><body><htm></htm></body></html>");
    // N=223 → offset 514 → H=9 → "<html><bo".
    let mut bytes3 = b"\xFF\xFE".to_vec();
    bytes3.extend(u16(&text(223), true));
    bytes3.extend_from_slice(&bad);
    assert_eq!(dump_bytes(&bytes3), "<html><body><bo></bo></body></html>");
    // N=224 → offset 516 → H=10 → "<html><bod".
    let mut bytes4 = b"\xFF\xFE".to_vec();
    bytes4.extend(u16(&text(224), true));
    bytes4.extend_from_slice(&bad);
    assert_eq!(dump_bytes(&bytes4), "<html><body><bod></bod></body></html>");
}

/// The CHAOS window on the HINT roads — the same trees as
/// the sniff road once the BOM is discounted (probe9: no-BOM b=502/504/
/// 514/516, with-BOM b=504/506/516/518).
#[test]
fn midstream_bad_pair_chaos_window_hint_road() {
    let bad = [0x00, 0xD8, 0x41, 0x00];
    let text = |n: usize| format!("<html><body><p>{}</p></body></html>\n", "A".repeat(n));
    // No BOM, N=217 → resource offset 502 → H=3 → "<ht".
    let mut bytes = u16(&text(217), true);
    bytes.extend_from_slice(&bad);
    assert_eq!(
        dump_hint(&bytes, "UTF-16LE"),
        "<html><body><ht></ht></body></html>"
    );
    // No BOM, N=223 → offset 514 → H=9 → "<html><bo".
    let mut bytes2 = u16(&text(223), true);
    bytes2.extend_from_slice(&bad);
    assert_eq!(
        dump_hint(&bytes2, "UTF-16LE"),
        "<html><body><bo></bo></body></html>"
    );
    // With BOM, N=217 → resource offset 504, body offset 502 → H=3.
    let mut bytes3 = b"\xFF\xFE".to_vec();
    bytes3.extend(u16(&text(217), true));
    bytes3.extend_from_slice(&bad);
    assert_eq!(
        dump_hint(&bytes3, "UTF-16LE"),
        "<html><body><ht></ht></body></html>"
    );
    // The STDIN road shares the logic.
    assert_eq!(
        dump_stdin(&bytes, "UTF-16LE"),
        "<html><body><ht></ht></body></html>"
    );
}
