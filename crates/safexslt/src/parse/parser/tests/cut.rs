//! Tests: text that can't be converted from some place on.

use super::*;

/// A document in `road` whose text ends 249 bytes behind the character `at` of `text`.
fn document(road: &str, text: &str, at: usize) -> Vec<u8> {
    let start = text
        .char_indices()
        .nth(at)
        .map_or(text.len(), |(byte, _)| byte);
    let mut end = start + 249;
    while !text.is_char_boundary(end) {
        end += 1;
    }
    let text = &text[..end];
    if road == "ascii" {
        let declaration = "<?xml version=\"1.0\" encoding=\"ASCII\"?>\n";
        return [declaration.as_bytes(), text.as_bytes(), b"\xe9TAIL"].concat();
    }
    let text = format!("\u{feff}<?xml version=\"1.0\"?>\n{text}");
    let mut bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    bytes.extend(b"\x00\xd8A\x00B\x00C\x00");
    bytes
}

/// The messages about `bytes`.
fn rows(bytes: &[u8], hint: Option<&str>) -> Vec<String> {
    match parse_at_encoded(bytes, Some("x.xml"), XSLT_PARSE_OPTIONS, hint) {
        Err(Error::XmlBlock(_, rows)) => rows,
        other => panic!("expected messages, got {:?}", other.err()),
    }
}

/// `rows` in the short form of `cut.txt`.
fn short(rows: &[String]) -> String {
    let mut out: Vec<String> = Vec::new();
    for row in rows.iter().flat_map(|row| row.split('\n')) {
        if row.starts_with("encoding error") {
            out.push("E".to_owned());
        } else if row == "I/O error : encoder error" {
            out.push("I".to_owned());
        } else if let Some(rest) = row.strip_prefix("x.xml:") {
            let (line, message) = rest.split_once(": ").unwrap();
            let message = message.replace("parser error : ", "");
            out.push(match message.replace(" error : ", " ").as_str() {
                "Growing input buffer" => format!("G{line}:~"),
                message => format!("{line}:~:{message}"),
            });
        } else if row.trim_start_matches([' ', '\t']) == "^" {
            let last = out.last_mut().unwrap();
            *last = last.replacen('~', &(row.len() - 1).to_string(), 1);
        }
    }
    out.join("|")
}

#[test]
fn text_runs_out_at_every_place_like_in_the_real_program() {
    let (mut road, mut text, mut answer) = ("", String::new(), "");
    let mut wrong = Vec::new();
    let mut count = 0;
    let recorded = include_str!("cut.txt").lines();
    for line in recorded.filter(|line| !line.starts_with('#')) {
        if let Some(shape) = line.strip_prefix("= ") {
            let mut parts = shape.splitn(3, ' ').skip(1);
            road = parts.next().unwrap();
            let shape = parts.next().unwrap().replace('~', "");
            text = shape.replace("\\n", "\n").replace("\\t", "\t") + &"B".repeat(300);
            continue;
        }
        let (at, recorded) = line.split_once('\t').unwrap();
        if recorded != "\"" {
            answer = recorded;
        }
        let ours = short(&rows(&document(road, &text, at.parse().unwrap()), None));
        if ours != answer {
            wrong.push(format!("{at} in {text:.60}: {ours} instead of {answer}"));
        }
        count += 1;
    }
    assert_eq!((wrong, count), (Vec::new(), 800));
}

#[test]
fn an_error_is_shown_without_the_declaration_that_changed_the_encoding() {
    let shown = |encoding: &str, hint| {
        let text = format!("<?xml version=\"1.0\" encoding=\"{encoding}\"?><r><b x=1/></r>");
        rows(text.as_bytes(), hint)[1].clone()
    };
    assert_eq!(shown("ISO-8859-1", None), "?><r><b x=1/></r>");
    let whole = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><r><b x=1/></r>";
    assert_eq!(shown("UTF-8", None), whole);
    let whole = "<?xml version=\"1.0\" encoding=\"ASCII\"?><r><b x=1/></r>";
    assert_eq!(shown("ASCII", Some("UTF-8")), whole);
}

#[test]
fn the_piece_with_the_wrong_byte_is_converted_before_the_errors_in_it() {
    let head = "<?xml version=\"1.0\" encoding=\"ASCII\"?>\n<r><p a=b/>";
    let text = head.to_owned() + &"<a>text</a>\n".repeat(340);
    let answer = |len: usize| {
        short(&rows(
            &[&text.as_bytes()[..len], b"\xe9zz</r>"].concat(),
            None,
        ))
    };
    // In the first piece of 4000 bytes, in the second one, and right at its start.
    assert!(answer(3900).starts_with("E|2:"), "{}", answer(3900));
    assert!(answer(4050).starts_with("2:"), "{}", answer(4050));
    assert_eq!(answer(4050).matches('E').count(), 2, "{}", answer(4050));
    assert_eq!(answer(4000).matches('E').count(), 1, "{}", answer(4000));
}
