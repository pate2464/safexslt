//! What a run writes to the error stream, word for word as the real xsltproc.
//!
//! `messages.txt` holds the cases: a stylesheet, its input and other files, and what xsltproc (libxslt 1.1.45 with
//! libxml2 2.11.9) wrote for them. A case without `stdout` is one that fails.

use crate::api::Compiler;
use std::collections::BTreeMap;
use std::path::Path;

const CASES: &str = include_str!("messages.txt");

/// The parts of one case by name.
fn parts(case: &str) -> BTreeMap<&str, String> {
    let mut parts = BTreeMap::new();
    let mut current = "";
    for line in case.split_inclusive('\n') {
        match line.strip_prefix("--- ") {
            Some(name) => {
                current = name.trim_end();
                parts.insert(current, String::new());
            }
            None => parts.entry(current).or_default().push_str(line),
        }
    }
    parts
}

/// The result, if there is one, and the messages with file names as seen from `dir`.
fn run(dir: &Path) -> (Option<String>, String) {
    let base = format!("{}/", dir.to_string_lossy().replace('\\', "/"));
    let seen = |text: &str| text.replace(&base, "").trim_end().to_string();
    let style = match Compiler::new().compile_file(format!("{base}style.xsl")) {
        Ok(style) => style,
        Err(failure) => return (None, seen(failure.messages())),
    };
    let with_warnings = |messages: &str| seen(&format!("{}{messages}", style.warnings()));
    match style.run().transform_file(format!("{base}input.xml")) {
        Ok(output) => (
            Some(seen(&String::from_utf8_lossy(output.bytes()))),
            with_warnings(output.messages()),
        ),
        Err(failure) => (None, with_warnings(failure.messages())),
    }
}

#[test]
fn messages_are_those_of_xsltproc() {
    let root = std::env::temp_dir().join(format!("safexslt-messages-{}", std::process::id()));
    let mut different = Vec::new();
    for case in CASES.split("=== ").skip(1) {
        let (name, rest) = case.split_once('\n').unwrap();
        let mut files = parts(rest);
        let messages = files.remove("stderr").unwrap();
        // The program's own last line isn't the library's.
        let own = ["no result for ", "unable to parse ", "cannot parse "];
        let messages: String = messages
            .split_inclusive('\n')
            .filter(|line| !own.iter().any(|start| line.starts_with(start)))
            .collect();
        let result = files.remove("stdout");
        let dir = root.join(name);
        for (file, text) in &files {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let wanted = (
            result.map(|text| text.trim_end().to_string()),
            messages.trim_end().to_string(),
        );
        let got = run(&dir);
        if got != wanted {
            different.push(format!("{name}\nwanted {wanted:#?}\ngot {got:#?}"));
        }
    }
    std::fs::remove_dir_all(&root).unwrap();
    assert!(different.is_empty(), "{}", different.join("\n\n"));
}

/// The bytes that a line of `bytes.txt` stands for.
fn unescaped(text: &str) -> Vec<u8> {
    let mut parts = text.split("\\x");
    let mut bytes = parts.next().unwrap().as_bytes().to_vec();
    for part in parts {
        bytes.push(u8::from_str_radix(&part[..2], 16).unwrap());
        bytes.extend(&part.as_bytes()[2..]);
    }
    bytes
}

/// `bytes.txt` holds documents whose bytes aren't UTF-8 or whose characters XML forbids, each with
/// what xsltproc wrote to the error stream.
#[test]
fn messages_about_wrong_characters_are_those_of_xsltproc() {
    let dir = std::env::temp_dir().join(format!("safexslt-bytes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let style =
        r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform"/>"#;
    std::fs::write(dir.join("style.xsl"), style).unwrap();
    let mut different = Vec::new();
    for case in include_str!("bytes.txt").split("=== ").skip(1) {
        let (document, wanted) = case.split_once('\n').unwrap();
        std::fs::write(dir.join("input.xml"), unescaped(document)).unwrap();
        let got = run(&dir).1.replace("input.xml", "in.xml");
        if got != wanted.trim_end() {
            different.push(format!("{document}\nwanted\n{wanted}\ngot\n{got}"));
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(different.is_empty(), "{}", different.join("\n\n"));
}
