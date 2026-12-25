//! Tests: input whose text runs out half way.

use super::*;
use crate::runtime::{BareLine, install_bare_sink};
use std::sync::{Arc, Mutex};

/// `{A*20}` stands for 20 times `A`, `\x0a` for a line end.
fn expanded(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(['{', '\\']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if let Some(hex) = rest.strip_prefix("\\x") {
            out.push(char::from(u8::from_str_radix(&hex[..2], 16).unwrap()));
            rest = &hex[2..];
            continue;
        }
        let mut chars = rest[1..].chars();
        let (repeated, star) = (chars.next(), chars.next());
        match (repeated, star, chars.as_str().split_once('}')) {
            (Some(char), Some('*'), Some((count, behind))) => {
                out.extend(std::iter::repeat_n(char, count.parse().unwrap()));
                rest = behind;
            }
            _ => {
                out.push_str(&rest[..1]);
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// The bytes of a case, with something behind the text that can't be converted, and the encoding option.
fn input(road: &str, text: &str) -> (Vec<u8>, Option<&'static str>) {
    let (mark, le, hint): (&[u8], _, _) = match road {
        "raw" => return (text.chars().map(|c| c as u8).collect(), None),
        "ascii" => return ([text.as_bytes(), b"\xe9TAIL"].concat(), Some("ascii")),
        "be" => (b"\xfe\xff", false, None),
        "le" => (b"\xff\xfe", true, None),
        _ => (b"", true, Some("UTF-16LE")),
    };
    let pair: &[u8] = if le {
        b"\x00\xd8A\x00"
    } else {
        b"\xd8\x00\x00A"
    };
    ([mark, &u16(text, le), pair].concat(), hint)
}

/// The document as the stylesheet writes it that the cases were recorded with.
fn tree(doc: &Document, node: NodeId, out: &mut String) {
    let n = doc.get(node);
    let value = n.value.as_deref().unwrap_or("");
    match n.kind {
        NodeKind::Text => out.push_str(&format!("T[{value}]")),
        NodeKind::Comment => out.push_str(&format!("C[{value}]")),
        NodeKind::Pi => out.push_str(&format!("P[{}={value}]", n.name)),
        NodeKind::Element => {
            out.push_str(&format!("<{}", n.name));
            for &a in doc.attributes(node) {
                let a = doc.get(a);
                let value = a.value.as_deref().unwrap_or("");
                out.push_str(&format!(" {}=\"{value}\"", a.name));
            }
            out.push('>');
            doc.children(node).iter().for_each(|&c| tree(doc, c, out));
            out.push_str(&format!("</{}>", n.name));
        }
        _ => doc.children(node).iter().for_each(|&c| tree(doc, c, out)),
    }
}

/// The document of an input and the messages about it.
fn parsed(bytes: &[u8], hint: Option<&str>) -> (String, String) {
    let text = Arc::new(Mutex::new(String::new()));
    let kept = text.clone();
    let before = install_bare_sink(Some(Arc::new(move |line: BareLine| {
        if let BareLine::Parser(e) = line {
            let place = e.file.as_ref().map(|file| format!("{file}:{}: ", e.line));
            let place = place.unwrap_or_default();
            let rows = e.context.join("\n");
            // The program ends a message that has no line end itself.
            let end = if rows.is_empty() && e.message.ends_with('\n') {
                ""
            } else {
                "\n"
            };
            let text = format!("{place}{} : {}{rows}{end}", e.head, e.message);
            kept.lock().unwrap().push_str(&text);
        }
    })));
    let doc = html_parse_reporting(bytes, hint, HintRoad::File, Some("i.html"), false);
    install_bare_sink(before);
    let mut dump = String::new();
    match doc {
        Ok(doc) => tree(&doc, doc.root(), &mut dump),
        Err(_) => dump.push_str("refused"),
    }
    (dump, std::mem::take(&mut *text.lock().unwrap()))
}

/// `cutoffs.txt` holds texts that end in something that can't be converted, each with the document and
/// the messages of the real xsltproc.
fn check(group: &str) {
    let (mut count, mut wrong) = (0, String::new());
    for case in include_str!("cutoffs.txt").split("=== ").skip(1) {
        let (head, wanted) = case.split_once('\n').unwrap();
        let Some(head) = head
            .strip_prefix(group)
            .and_then(|rest| rest.strip_prefix(' '))
        else {
            continue;
        };
        count += 1;
        let (road, text) = head.split_once(' ').unwrap();
        let (dump, messages) = wanted.split_once("\n--- \n").unwrap();
        let wanted = (expanded(dump), expanded(messages));
        let (bytes, hint) = input(road, &expanded(text));
        let got = parsed(&bytes, hint);
        if got != wanted {
            wrong.push_str(&format!("{head}\nwanted {wanted:#?}\ngot {got:#?}\n"));
        }
    }
    assert!(count > 0);
    assert!(wrong.is_empty(), "{wrong}");
}

macro_rules! groups {
    ($($test:ident $group:literal)*) => {
        $(#[test]
        fn $test() {
            check($group);
        })*
    };
}

groups! {
    cut_in_references "references"
    cut_behind_control_characters "control"
    cut_in_long_scripts "scripts"
    cut_in_long_text "window"
    cut_at_a_start_tag "tags"
    cut_in_quoted_values "quotes"
    cut_in_utf16 "grow"
    cut_in_tag_names "names"
    cut_in_wide_characters "wide"
    cut_near_the_start "empty"
    cut_anywhere_in_elements "elements"
    cut_anywhere_in_attributes "attributes"
    cut_anywhere_in_entities "entities"
    cut_anywhere_in_comments "comments"
    cut_anywhere_in_raw_text "raw-text"
    cut_anywhere_in_a_doctype "doctype"
    cut_behind_a_meta "meta"
}

#[test]
fn the_character_at_the_limit_belongs_to_a_name() {
    let mut ctx = HtmlCtx::with_short_input("abcdef>", 3);
    assert_eq!(ctx.scan_html_name().as_deref(), Some("abcd"));
    assert!(ctx.halted && ctx.ran_out());
    assert!(!ctx.look());
}

#[test]
fn a_text_that_is_long_enough_reads_as_ever() {
    let mut ctx = HtmlCtx::with_input("abc &lt; &#65; 'v' x");
    assert_eq!(ctx.scan_name().as_deref(), Some("abc"));
    ctx.next();
    assert_eq!(ctx.scan_entity_ref(), (Some("lt".to_owned()), Some(60)));
    ctx.pos += 1;
    assert_eq!(ctx.scan_char_ref(), 65);
    ctx.pos += 1;
    assert_eq!(ctx.scan_att_value(None).as_deref(), Some("v"));
    assert!(ctx.look() && !ctx.ran_out());
}

/// The length of the text, and the messages of the parse.
fn read_huge(html: &str) -> (usize, Vec<String>) {
    let mut ctx = HtmlCtx::with_input(html);
    ctx.parse_document();
    let messages = ctx.errors.iter().map(|error| error.message.clone());
    (
        ctx.doc.string_value(ctx.doc.root()).len(),
        messages.collect(),
    )
}

#[test]
fn a_document_ends_where_the_buffer_is_too_full() {
    let long = "x".repeat(10_000_000);
    // Whether the text before the cursor can be dropped depends on where the pieces of the file end.
    let (len, messages) = read_huge(&format!("<p>{long}</p><div>T</div>"));
    assert_eq!(
        (len, messages.join("")),
        (9_999_000, "Huge input lookup".into())
    );
    let (len, messages) = read_huge(&format!("{}<p>{long}</p><i>T</i>", "<p>y".repeat(150)));
    assert_eq!((len, messages.join("")), (10_000_151, String::new()));
    let (len, messages) = read_huge(&format!("<p><!--{long}--></p><div>T</div>"));
    assert_eq!((len, messages.join("")), (0, "Huge input lookup".into()));
}
