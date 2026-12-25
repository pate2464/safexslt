//! Unit tests of `numbers.rs`.

mod properties;

use super::*;
use crate::parse::parse;
use crate::tree::NodeKind;

/// Parse a source document.
fn doc_of(xml: &str) -> Document {
    parse(xml.as_bytes()).unwrap()
}

/// The first element with local name `name`, in document order.
fn find_el(doc: &Document, name: &str) -> NodeId {
    find_els(doc, name)
        .into_iter()
        .next()
        .expect("element present")
}

/// All elements with local name `name`, in document order.
fn find_els(doc: &Document, name: &str) -> Vec<NodeId> {
    doc.document_order()
        .iter()
        .copied()
        .filter(|&n| doc.get(n).kind == NodeKind::Element && doc.get(n).name == name)
        .collect()
}

/// Compile a single pattern (novar = false — variables ALLOWED in
/// count/from patterns, numbers.c:850).
fn pat(doc: &Document, p: &str) -> Vec<CompiledPattern> {
    compile_pattern(p, doc, doc.root(), false, None)
        .unwrap()
        .expect("compiled")
}

/// A [`CompiledNumber`] for the formatting tests — the fields that do not
/// matter here carry the compile-time defaults.
fn num_data(grouping_char: u32, digits_per_group: i32) -> CompiledNumber {
    CompiledNumber {
        value: None,
        has_format: false,
        format: Some(String::new()),
        count_pat: None,
        from_pat: None,
        level: Some("single".to_string()),
        grouping_char,
        digits_per_group,
    }
}

/// Format `numbers` with `fmt` and the given grouping params.
fn format_with(fmt: &str, grouping_char: u32, digits_per_group: i32, numbers: &[f64]) -> String {
    let comp = num_data(grouping_char, digits_per_group);
    let tokens = tokenize_format(fmt);
    let mut out = String::new();
    insert_numbers(&comp, numbers, &tokens, &mut out);
    out
}

#[test]
fn char_predicates() {
    // The 14 digit-zero codepoints (numbers.c:146-164).
    assert!(is_digit_zero(0x0030));
    assert!(is_digit_zero(0x0660)); // Arabic-Indic
    assert!(is_digit_zero(0x0966)); // Devanagari
    assert!(!is_digit_zero(0x0031)); // '1' is not a zero
    assert!(!is_digit_zero(0x0000));
    // IS_DIGIT_ONE(x) = IS_DIGIT_ZERO(x - 1); x = 0 wraps → no match.
    assert!(is_digit_one(0x0031));
    assert!(is_digit_one(0x0661));
    assert!(!is_digit_one(0x0000));
    assert!(!is_digit_one(0x002F)); // '/'
    // is_letter_digit: letter OR digit (xmlIsBaseCharQ || xmlIsIdeographicQ
    // || xmlIsDigitQ) — the Arabic-Indic '١' (U+0661) is a digit.
    assert!(is_letter_digit('a'));
    assert!(is_letter_digit('1'));
    assert!(is_letter_digit('١'));
    assert!(!is_letter_digit('-'));
    assert!(!is_letter_digit(' '));
    // default_token (numbers.c:63-67): separator ".", token '0', width 1.
    let t = default_token();
    assert_eq!(t.separator.as_deref(), Some("."));
    assert_eq!(t.token, '0' as u32);
    assert_eq!(t.width, 1);
}

#[test]
fn tokenize_format_quirks() {
    let tok = |token: u32, width: usize| FormatToken {
        separator: None,
        token,
        width,
    };
    let tok_sep = |sep: &str, token: u32, width: usize| FormatToken {
        separator: Some(sep.to_string()),
        token,
        width,
    };
    // "" → nothing at all.
    assert_eq!(
        tokenize_format(""),
        Format {
            start: None,
            tokens: vec![],
            end: None
        }
    );
    // " " → a leading run only, no tokens.
    assert_eq!(
        tokenize_format(" "),
        Format {
            start: Some(" ".to_string()),
            tokens: vec![],
            end: None
        }
    );
    // "1. " → one token ('1' is a digit-one → token '0' width 1), end ". ".
    assert_eq!(
        tokenize_format("1. "),
        Format {
            start: None,
            tokens: vec![tok(0x30, 1)],
            end: Some(". ".to_string())
        }
    );
    // " 1" → the leading run " " then one token.
    assert_eq!(
        tokenize_format(" 1"),
        Format {
            start: Some(" ".to_string()),
            tokens: vec![tok(0x30, 1)],
            end: None
        }
    );
    // "2" → the "any other format token" arm: token '0' width 1, and ix is
    // NOT advanced — the alnum skip below consumes the char (numbers.c:426).
    assert_eq!(
        tokenize_format("2"),
        Format {
            start: None,
            tokens: vec![tok(0x30, 1)],
            end: None
        }
    );
    // "11" → ONE token width 1 (the second '1' is skipped as trailing alnum).
    assert_eq!(
        tokenize_format("11"),
        Format {
            start: None,
            tokens: vec![tok(0x30, 1)],
            end: None
        }
    );
    // "01" → width 2 (the zero run then the digit-one).
    assert_eq!(
        tokenize_format("01"),
        Format {
            start: None,
            tokens: vec![tok(0x30, 2)],
            end: None
        }
    );
    // "00" → ALL-zero → the width RESET to 1 (numbers.c:416-417).
    assert_eq!(
        tokenize_format("00"),
        Format {
            start: None,
            tokens: vec![tok(0x30, 1)],
            end: None
        }
    );
    // "1,2 " → two tokens; token 1's separator is iteration 0's end run.
    assert_eq!(
        tokenize_format("1,2 "),
        Format {
            start: None,
            tokens: vec![tok(0x30, 1), tok_sep(",", 0x30, 1)],
            end: Some(" ".to_string())
        }
    );
    // "a-b" → an alpha token, then a decimal token with separator "-".
    assert_eq!(
        tokenize_format("a-b"),
        Format {
            start: None,
            tokens: vec![tok(0x61, 1), tok_sep("-", 0x30, 1)],
            end: None
        }
    );
    // 'A'/'I'/'i' → their own tokens.
    assert_eq!(tokenize_format("A").tokens, vec![tok(0x41, 1)]);
    assert_eq!(tokenize_format("I").tokens, vec![tok(0x49, 1)]);
    assert_eq!(tokenize_format("i").tokens, vec![tok(0x69, 1)]);
    // "٠١" (Arabic-Indic zero+one) → token 0x0660 width 2 (bug-219 scripts).
    assert_eq!(tokenize_format("٠١").tokens, vec![tok(0x0660, 2)]);
}

#[test]
fn insert_numbers_vectors() {
    // Grouping: BOTH params needed; separator "." size 3 → "1.234".
    assert_eq!(format_with("1", 0x2E, 3, &[1234.0]), "1.234");
    assert_eq!(format_with("1", 0x2E, 0, &[1234.0]), "1234");
    assert_eq!(format_with("1", 0, 3, &[1234.0]), "1234");
    // Width padding: "001" → width 3 → "005"; zero → "0".
    assert_eq!(format_with("001", 0, 0, &[5.0]), "005");
    assert_eq!(format_with("1", 0, 0, &[0.0]), "0");
    // No tokens → default_token (separator "."): [3,2,1] → "1.2.3".
    assert_eq!(format_with("", 0, 0, &[3.0, 2.0, 1.0]), "1.2.3");
    // The separator comes from the PREVIOUS iteration's end run.
    assert_eq!(format_with("1,2 ", 0, 0, &[3.0, 2.0, 1.0]), "1,2,3 ");
    // Token overflow → the LAST token (numbers.c:494-496).
    assert_eq!(format_with("1", 0, 0, &[10.0, 11.0]), "11.10");
    // Rounding floor(n + 0.5) (numbers.c:486).
    assert_eq!(format_with("1", 0, 0, &[2.5]), "3");
    assert_eq!(format_with("1", 0, 0, &[2.4]), "2");
    // Negative → 0; -Inf → 0 (the clamp fires BEFORE the Inf switch);
    // Inf → "Infinity"; NaN survives (floor(NaN) = NaN).
    assert_eq!(format_with("1", 0, 0, &[-3.0]), "0");
    assert_eq!(format_with("1", 0, 0, &[f64::NEG_INFINITY]), "0");
    assert_eq!(format_with("1", 0, 0, &[f64::INFINITY]), "Infinity");
    assert_eq!(format_with("1", 0, 0, &[f64::NAN]), "NaN");
    // Alpha and roman through their tokens.
    assert_eq!(format_with("a", 0, 0, &[27.0]), "aa");
    assert_eq!(format_with("A", 0, 0, &[1.0]), "A");
    assert_eq!(format_with("i", 0, 0, &[4.0]), "iv");
    assert_eq!(format_with("I", 0, 0, &[1990.0]), "MCMXC");
    // Roman > 5000 → the decimal fallback WITH the grouping params.
    assert_eq!(format_with("i", 0x2E, 3, &[5001.0]), "5.001");
    // A non-Latin digit-zero: "٠١" with 12 → "١٢" (bug-219 scripts).
    assert_eq!(format_with("٠١", 0, 0, &[12.0]), "١٢");
}

#[test]
fn alpha_and_roman_vectors() {
    let comp = num_data(0, 0);
    let alpha = |n: f64, upper: bool| {
        let mut out = String::new();
        format_alpha(&comp, &mut out, n, upper);
        out
    };
    let roman = |n: f64, upper: bool| {
        let mut out = String::new();
        format_roman(&comp, &mut out, n, upper);
        out
    };
    // Alpha: below 1 → the decimal fallback; bijective base-26 in f64.
    assert_eq!(alpha(0.5, false), "0");
    assert_eq!(alpha(0.0, false), "0");
    assert_eq!(alpha(1.0, false), "a");
    assert_eq!(alpha(26.0, false), "z");
    assert_eq!(alpha(27.0, false), "aa");
    assert_eq!(alpha(52.0, false), "az");
    assert_eq!(alpha(53.0, false), "ba");
    // The huge-value f64 path — the oracle's bug-187 expectation.
    assert_eq!(alpha(9007199254740992.0, false), "bktxhsoghkkf");
    assert_eq!(alpha(1.0, true), "A");
    assert_eq!(alpha(27.0, true), "AA");
    // Roman: below 1 or above 5000 → the decimal fallback; 5000 itself
    // passes the `> 5000.0` guard → five M's.
    assert_eq!(roman(0.5, true), "0");
    assert_eq!(roman(0.0, true), "0");
    assert_eq!(roman(5001.0, true), "5001");
    assert_eq!(roman(5000.0, true), "MMMMM");
    assert_eq!(roman(500.0, false), "d");
    assert_eq!(roman(4.0, true), "IV");
    assert_eq!(roman(14.0, true), "XIV");
    assert_eq!(roman(40.0, true), "XL");
    assert_eq!(roman(90.0, true), "XC");
    assert_eq!(roman(400.0, true), "CD");
    assert_eq!(roman(900.0, true), "CM");
    assert_eq!(roman(1990.0, true), "MCMXC");
    assert_eq!(roman(3888.0, true), "MMMDCCCLXXXVIII");
    assert_eq!(roman(4.0, false), "iv");
}

#[test]
fn default_count_rules() {
    let doc = doc_of("<r>one<!--c-->two</r>");
    let r = find_el(&doc, "r");
    // The same element matches itself.
    assert!(default_count_matches(&doc, r, r));
    // Different kinds → false (numbers.c:599: node->type != cur->type).
    let text = doc
        .document_order()
        .iter()
        .copied()
        .find(|&n| doc.get(n).kind == NodeKind::Text)
        .expect("text node");
    assert!(!default_count_matches(&doc, r, text));
    // Text vs text → TRUE: the C compares name NULL == NULL (xmlStrEqual)
    // and ns NULL == NULL — both are "no expanded name".
    let texts: Vec<NodeId> = doc
        .document_order()
        .iter()
        .copied()
        .filter(|&n| doc.get(n).kind == NodeKind::Text)
        .collect();
    assert_eq!(texts.len(), 2);
    assert!(default_count_matches(&doc, texts[0], texts[1]));
    // Text vs comment → false (different kinds).
    let comment = doc
        .document_order()
        .iter()
        .copied()
        .find(|&n| doc.get(n).kind == NodeKind::Comment)
        .expect("comment node");
    assert!(!default_count_matches(&doc, texts[0], comment));
    // Attribute vs the same attribute → true; attribute vs element → false.
    let doc2 = doc_of(r#"<r x="1"/>"#);
    let r2 = find_el(&doc2, "r");
    let attr = doc2.attributes(r2)[0];
    assert!(default_count_matches(&doc2, attr, attr));
    assert!(!default_count_matches(&doc2, attr, r2));
    // Same namespace binding → true; different hrefs → false.
    let doc3 = doc_of(r#"<r><a xmlns="urn:1"/><p xmlns="urn:2"><a/></p></r>"#);
    let els = find_els(&doc3, "a");
    assert!(default_count_matches(&doc3, els[0], els[0]));
    assert!(!default_count_matches(&doc3, els[0], els[1]));
}

#[test]
fn any_level_walks() {
    let doc = doc_of("<r><a>1</a><b>2</b><a>3</a></r>");
    let els = find_els(&doc, "a");
    // Default count: walking back from a3 — a3, b (no), a1 → 2.
    assert_eq!(
        get_any_level(&doc, els[1], None, None, None, 1, 1).unwrap(),
        vec![2.0]
    );
    // from="a": breaks AFTER counting a3 itself → 1.
    let p = pat(&doc, "a");
    assert_eq!(
        get_any_level(&doc, els[1], None, Some(&p), None, 1, 1).unwrap(),
        vec![1.0]
    );
    // count="zzz": nothing matches — GetAnyLevel ALWAYS returns one amount,
    // 0 here (numbers.c:667: array[amount++] = cnt, unconditionally).
    let pz = pat(&doc, "zzz");
    assert_eq!(
        get_any_level(&doc, els[1], Some(&pz), None, None, 1, 1).unwrap(),
        vec![0.0]
    );
    // An attribute context node: counts itself, moves to the parent.
    let doc2 = doc_of(r#"<r x="1"/>"#);
    let r2 = find_el(&doc2, "r");
    let attr = doc2.attributes(r2)[0];
    assert_eq!(
        get_any_level(&doc2, attr, None, None, None, 1, 1).unwrap(),
        vec![1.0]
    );
    // The root context node: the default count matches the root against
    // itself (name NULL == NULL), then the DOCUMENT_NODE break fires.
    assert_eq!(
        get_any_level(&doc, doc.root(), None, None, None, 1, 1).unwrap(),
        vec![1.0]
    );
    // A namespace context node (bug-199): counts itself, then ns → parent.
    let doc3 = doc_of(r#"<r xmlns="urn:x"><a/></r>"#);
    let r3 = find_el(&doc3, "r");
    let ns = doc3.get(r3).ns_defs[0];
    assert_eq!(doc3.get(ns).kind, NodeKind::Namespace);
    assert_eq!(
        get_any_level(&doc3, ns, None, None, None, 1, 1).unwrap(),
        vec![1.0]
    );
}

#[test]
fn multiple_level_walks() {
    // FLAT siblings: the walk is ancestor-or-self only (numbers.c:685-688),
    // each matching ancestor contributes 1 + its preceding matches.
    let doc = doc_of("<r><a>1</a><a>2</a><a>3</a></r>");
    let els = find_els(&doc, "a");
    let p = pat(&doc, "a");
    assert_eq!(
        get_multiple_level(&doc, els[0], Some(&p), None, None, 1, 1, 1024).unwrap(),
        vec![1.0]
    );
    // a2: itself matches, and the preceding a1 matches → cnt 2 → [2].
    assert_eq!(
        get_multiple_level(&doc, els[1], Some(&p), None, None, 1, 1, 1024).unwrap(),
        vec![2.0]
    );
    assert_eq!(
        get_multiple_level(&doc, els[2], Some(&p), None, None, 1, 1, 1024).unwrap(),
        vec![3.0]
    );
    // max=1 (level single): stops after the first push → [3].
    assert_eq!(
        get_multiple_level(&doc, els[2], Some(&p), None, None, 1, 1, 1).unwrap(),
        vec![3.0]
    );
    // Default count (no pattern): a1 matches a2's orig too → [2].
    assert_eq!(
        get_multiple_level(&doc, els[1], None, None, None, 1, 1, 1024).unwrap(),
        vec![2.0]
    );
    // NESTED: one entry per matching ANCESTOR (innermost first).
    let doc2 = doc_of("<r><a><a><a>1</a></a></a></r>");
    let els2 = find_els(&doc2, "a"); // [outer, middle, inner]
    let p2 = pat(&doc2, "a");
    // The middle a: itself + the outer a → [1, 1].
    assert_eq!(
        get_multiple_level(&doc2, els2[1], Some(&p2), None, None, 1, 1, 1024).unwrap(),
        vec![1.0, 1.0]
    );
    // count="a|r": r matches too → the innermost a walks a3, a2, a1, r →
    // four entries.
    let p_r = pat(&doc2, "a|r");
    assert_eq!(
        get_multiple_level(&doc2, els2[2], Some(&p_r), None, None, 1, 1, 1024).unwrap(),
        vec![1.0, 1.0, 1.0, 1.0]
    );
    // from="r": the walk stops AT r BEFORE counting it → three entries.
    let pr = pat(&doc2, "r");
    assert_eq!(
        get_multiple_level(&doc2, els2[2], Some(&p_r), Some(&pr), None, 1, 1, 1024).unwrap(),
        vec![1.0, 1.0, 1.0]
    );
}

/// A document with `body` inside a stylesheet-shaped root (the `xsl`
/// prefix bound), returning the `number` elements in document order.
fn nums(body: &str) -> (Document, Vec<NodeId>) {
    let doc = doc_of(&format!(
        r#"<s xmlns:xsl="http://www.w3.org/1999/XSL/Transform">{body}</s>"#
    ));
    let els = find_els(&doc, "number");
    assert!(!els.is_empty(), "no xsl:number found");
    (doc, els)
}

#[test]
fn compile_number_defaults() {
    let (doc, els) = nums("<xsl:number/>");
    let c = compile_number(&doc, None, els[0], None).unwrap();
    assert!(c.value.is_none());
    assert!(!c.has_format);
    assert_eq!(c.format, Some(String::new()));
    assert_eq!(c.level, Some("single".to_string()));
    assert!(c.count_pat.is_none());
    assert!(c.from_pat.is_none());
    assert_eq!(c.grouping_char, 0);
    assert_eq!(c.digits_per_group, 0);
}

#[test]
fn compile_number_format_variants() {
    let (doc, els) = nums(concat!(
        "<xsl:number format=\"1. \"/>",
        "<xsl:number format=\"{$f}\"/>",
        "<xsl:number format=\"{concat('1')}\"/>",
        "<xsl:number/>",
    ));
    // Static: present without '{'.
    let c0 = compile_number(&doc, None, els[0], None).unwrap();
    assert!(c0.has_format);
    assert_eq!(c0.format, Some("1. ".to_string()));
    // Dynamic: present WITH '{' → the static value is None.
    let c1 = compile_number(&doc, None, els[1], None).unwrap();
    assert!(c1.has_format);
    assert!(c1.format.is_none());
    let c2 = compile_number(&doc, None, els[2], None).unwrap();
    assert!(c2.has_format);
    assert!(c2.format.is_none());
    // Absent → has_format = false, format = "" (the C's xmlDictLookup).
    let c3 = compile_number(&doc, None, els[3], None).unwrap();
    assert!(!c3.has_format);
    assert_eq!(c3.format, Some(String::new()));
}

#[test]
fn compile_number_grouping() {
    // Separator ONLY → grouping_char reset to 0 (the quirk: grouping needs
    // BOTH attributes — preproc.c:1494-1496).
    let (doc, els) = nums("<xsl:number grouping-separator=\".\"/>");
    let c = compile_number(&doc, None, els[0], None).unwrap();
    assert_eq!(c.grouping_char, 0);
    assert_eq!(c.digits_per_group, 0);
    // Both present → 0x2E / 3.
    let (doc, els) = nums("<xsl:number grouping-separator=\".\" grouping-size=\"3\"/>");
    let c = compile_number(&doc, None, els[0], None).unwrap();
    assert_eq!(c.grouping_char, 0x2E);
    assert_eq!(c.digits_per_group, 3);
    // An empty separator → 0 even with a size.
    let (doc, els) = nums("<xsl:number grouping-separator=\"\" grouping-size=\"3\"/>");
    let c = compile_number(&doc, None, els[0], None).unwrap();
    assert_eq!(c.grouping_char, 0);
    assert_eq!(c.digits_per_group, 3);
    // The FIRST codepoint of a multi-char separator.
    let (doc, els) = nums("<xsl:number grouping-separator=\"ab\" grouping-size=\"2\"/>");
    let c = compile_number(&doc, None, els[0], None).unwrap();
    assert_eq!(c.grouping_char, 0x61); // 'a'
    // U+2019 (a non-ASCII separator).
    let (doc, els) = nums("<xsl:number grouping-separator=\"\u{2019}\" grouping-size=\"3\"/>");
    let c = compile_number(&doc, None, els[0], None).unwrap();
    assert_eq!(c.grouping_char, 0x2019);
}

#[test]
fn compile_number_levels() {
    let (doc, els) = nums(concat!(
        "<xsl:number level=\"multiple\"/>",
        "<xsl:number level=\"any\"/>",
        "<xsl:number level=\"bogus\"/>",
        "<xsl:number level=\"bogus\" value=\"7\"/>",
    ));
    assert_eq!(
        compile_number(&doc, None, els[0], None).unwrap().level,
        Some("multiple".to_string())
    );
    assert_eq!(
        compile_number(&doc, None, els[1], None).unwrap().level,
        Some("any".to_string())
    );
    // An invalid level → warning-only; with no @value the compile-time
    // default sets "single" (preproc.c:1500-1505).
    assert_eq!(
        compile_number(&doc, None, els[2], None).unwrap().level,
        Some("single".to_string())
    );
    // Invalid + value present → the level stays None (the value drives it).
    let c = compile_number(&doc, None, els[3], None).unwrap();
    assert!(c.level.is_none());
    assert_eq!(c.value, Some("7".to_string()));
}

/// xsltNumberComp's `style->warnings++` arms RECORD through the sink (preproc.c:1451 level, :1467
/// alphabetic, :1472 traditional, :1477 invalid letter-value) and leave the RESULT unchanged: an
/// invalid `@level` still defaults to "single" with no `@value`, and `@letter-value` is never
/// stored. Probed (exit 0, `<n1></n1>` … `<n6></n6>`).
#[test]
fn level_and_letter_value_arms_record_warnings() {
    /// A sink that keeps the recorded lines.
    struct Collect(Vec<CompileDiag>);
    impl DiagSink for Collect {
        fn record_warning(&mut self, d: CompileDiag) {
            self.0.push(d);
        }

        fn record_error(&mut self, error: Error) -> Result<(), Error> {
            Err(error)
        }
    }
    // Compile one `xsl:number` through a sink: (messages, severities, level).
    let probe = |body: &str| {
        let (doc, els) = nums(body);
        let mut sink = Collect(Vec::new());
        let c = compile_number(&doc, None, els[0], Some(&mut sink)).unwrap();
        (
            sink.0
                .iter()
                .map(|d| d.message.clone())
                .collect::<Vec<String>>(),
            sink.0.iter().all(|d| d.severity == DiagSeverity::Warning),
            c.level,
        )
    };
    // An invalid @level: ONE warning, and the compile-time default still
    // sets "single" (no @value).
    let (msgs, all_warn, level) = probe(r#"<xsl:number level="bogus"/>"#);
    assert_eq!(
        msgs,
        vec!["xsl:number : invalid value bogus for level".to_string()]
    );
    assert!(all_warn);
    assert_eq!(level, Some("single".to_string()));
    // The three valid values warn NOTHING.
    for ok in ["single", "multiple", "any"] {
        let (msgs, _, level) = probe(&format!(r#"<xsl:number level="{ok}"/>"#));
        assert!(msgs.is_empty(), "level={ok} must not warn");
        assert_eq!(level, Some(ok.to_string()));
    }
    // @lang: a message that is not counted as a warning.
    let (msgs, all_warn, _) = probe(r#"<xsl:number lang="en"/>"#);
    assert_eq!(msgs, ["xsl:number : lang attribute not implemented"]);
    assert!(!all_warn);
    // @letter-value: a runtime NO-OP, but the C warns on EVERY value.
    assert_eq!(
        probe(r#"<xsl:number letter-value="alphabetic"/>"#).0,
        vec!["xsl:number : letter-value 'alphabetic' not implemented".to_string()]
    );
    assert_eq!(
        probe(r#"<xsl:number letter-value="traditional"/>"#).0,
        vec!["xsl:number : letter-value 'traditional' not implemented".to_string()]
    );
    assert_eq!(
        probe(r#"<xsl:number letter-value="zz"/>"#).0,
        vec!["xsl:number : invalid value zz for letter-value".to_string()]
    );
    // The C's READ ORDER: level (:1443) BEFORE letter-value (:1463).
    assert_eq!(
        probe(r#"<xsl:number level="bogus" letter-value="zz"/>"#).0,
        vec![
            "xsl:number : invalid value bogus for level".to_string(),
            "xsl:number : invalid value zz for letter-value".to_string(),
        ]
    );
    // An ABSENT @letter-value warns nothing, and the compile-phase road
    // (NO sink) leaves the result untouched.
    assert!(probe("<xsl:number/>").0.is_empty());
    let (doc, els) = nums(r#"<xsl:number level="bogus"/>"#);
    assert!(compile_number(&doc, None, els[0], None).is_ok());
}

#[test]
fn compile_number_patterns() {
    // count="" → a wholly empty pattern → the load FAILS (pattern.c:1971;
    // probe empty-count).
    let (doc, els) = nums("<xsl:number count=\"\"/>");
    assert!(matches!(
        compile_number(&doc, None, els[0], None),
        Err(Error::Stylesheet(_))
    ));
    // count="||" → an empty alternative → None (the default count), no error.
    let (doc, els) = nums("<xsl:number count=\"||\"/>");
    assert!(
        compile_number(&doc, None, els[0], None)
            .unwrap()
            .count_pat
            .is_none()
    );
    // count="a|b" → two alternatives.
    let (doc, els) = nums("<xsl:number count=\"a|b\"/>");
    let c = compile_number(&doc, None, els[0], None).unwrap();
    assert_eq!(c.count_pat.as_ref().map(Vec::len), Some(2));
    // from="r" → compiled.
    let (doc, els) = nums("<xsl:number from=\"r\"/>");
    assert!(
        compile_number(&doc, None, els[0], None)
            .unwrap()
            .from_pat
            .is_some()
    );
}

#[test]
fn compile_number_owner_url_names_the_included_file() {
    // `xsltPrintErrorContext` reads `node->doc->URL` (xsltutils.c:695-696), so an INCLUDED body's
    // `@count` names the INCLUDED file; the merged arena cannot tell, so the walker hands the owner
    // over (runtime.rs `walk_body`). Probed: the judge answers `file …/inc2.xsl`, we answered the
    // principal's.
    let (doc, els) = nums("<xsl:number count=\"a[\"/>");
    match compile_number(&doc, Some("inc.xsl"), els[0], None) {
        Err(Error::Stylesheet(payload)) => {
            assert!(
                payload.contains("compilation error: file inc.xsl "),
                "got {payload:?}"
            );
        }
        other => panic!("expected an Err::Stylesheet, got {other:?}"),
    }
    // The same for `@from` (preproc.c:1434-1440 compiles it the same way).
    let (doc, els) = nums("<xsl:number from=\"a[\"/>");
    match compile_number(&doc, Some("inc.xsl"), els[0], None) {
        Err(Error::Stylesheet(payload)) => {
            assert!(
                payload.contains("compilation error: file inc.xsl "),
                "got {payload:?}"
            );
        }
        other => panic!("expected an Err::Stylesheet, got {other:?}"),
    }
}

#[test]
fn compile_number_grouping_size_parsing() {
    // sscanf "%d" semantics via @grouping-size (preproc.c:1489).
    let (doc, els) = nums(concat!(
        "<xsl:number grouping-size=\" 3\"/>",
        "<xsl:number grouping-size=\"+2\"/>",
        "<xsl:number grouping-size=\"4x\"/>",
        "<xsl:number grouping-size=\"abc\"/>",
        "<xsl:number grouping-size=\"\"/>",
        "<xsl:number grouping-size=\"-5\"/>",
        "<xsl:number grouping-size=\"  -12ab\"/>",
        "<xsl:number grouping-size=\"99999999999999\"/>",
    ));
    let expect = [3, 2, 4, 0, 0, -5, -12, i32::MAX];
    for (i, &e) in expect.iter().enumerate() {
        assert_eq!(
            compile_number(&doc, None, els[i], None)
                .unwrap()
                .digits_per_group,
            e
        );
    }
}

#[test]
fn sscanf_int_values() {
    assert_eq!(sscanf_int("12"), 12);
    assert_eq!(sscanf_int(" 3"), 3);
    assert_eq!(sscanf_int("+2"), 2);
    assert_eq!(sscanf_int("4x"), 4);
    assert_eq!(sscanf_int("abc"), 0);
    assert_eq!(sscanf_int(""), 0);
    assert_eq!(sscanf_int("-5"), -5);
    assert_eq!(sscanf_int("  -12ab"), -12);
    assert_eq!(sscanf_int("\t\n\r7"), 7);
    assert_eq!(sscanf_int("99999999999999"), i32::MAX);
    assert_eq!(sscanf_int("-99999999999999"), i32::MIN);
    assert_eq!(sscanf_int("--5"), 0);
}

// ---- format-number() (numbers.c:889-1412) --------------------
// Every expectation below is an oracle probe result.

/// A [`DecimalFormat`] with one field overridden.
fn dfmt_with(set: fn(&mut DecimalFormat)) -> DecimalFormat {
    let mut d = DecimalFormat::default();
    set(&mut d);
    d
}

#[test]
fn utf8_char_helpers() {
    // utf8_char_size = xmlUTF8Strsize(utf, 1)
    assert_eq!(utf8_char_size(b"", 0), 0);
    assert_eq!(utf8_char_size(b"abc", 0), 1);
    assert_eq!(utf8_char_size("é".as_bytes(), 0), 2);
    assert_eq!(utf8_char_size("、".as_bytes(), 0), 3);
    assert_eq!(utf8_char_size("😀".as_bytes(), 0), 4);
    assert_eq!(byte_at(b"ab", 7), 0);
    // char_eq = xsltUTF8Charcmp(...) == 0 — a prefix comparison over the
    // first char's bytes, so a multi-char field matches on its first char.
    assert!(char_eq(b"ab", 0, "a"));
    assert!(char_eq(b"ab", 0, "abc"));
    assert!(char_eq("、x".as_bytes(), 0, "、"));
    assert!(!char_eq(b"x", 0, "、"));
    assert!(!char_eq(b"", 0, "a")); // len < 1 → the C returns -1
    // str_n_cmp: the loop exits on the NEEDLE's NUL, so a shorter needle
    // still matches a longer haystack; a differing byte never does.
    assert!(str_n_cmp(b"abc", 0, b"ab", 0, 3));
    assert!(!str_n_cmp(b",##", 0, b",,", 0, 2));
    assert!(!str_n_cmp(b"x##", 0, b",,", 0, 2));
    assert!(str_n_cmp(b"", 0, b"", 0, 1));
    // utf8_char_loc / utf8_pos count CHARACTERS, not bytes.
    assert_eq!(utf8_char_loc(b"a;b", ";"), Some(1));
    assert_eq!(utf8_char_loc("a、b".as_bytes(), ";"), None);
    assert_eq!(utf8_char_loc("‰、;b".as_bytes(), ";"), Some(2));
    assert_eq!(utf8_char_loc(b"ab", ""), Some(0)); // an empty needle matches at 0
    assert_eq!(utf8_pos(b"a;b", 1), Some(1));
    assert_eq!(utf8_pos("a、b".as_bytes(), 1), Some(1)); // the 3-byte char
    assert_eq!(utf8_pos("a、b".as_bytes(), 2), Some(4));
    assert_eq!(utf8_pos(b"ab", 2), Some(2)); // the end of the string
    assert_eq!(utf8_pos(b"ab", 3), None); // past the NUL → NULL
    // get_utf8_char = xsltGetUTF8Char
    assert_eq!(get_utf8_char(b"a"), Some((0x61, 1)));
    assert_eq!(get_utf8_char("é".as_bytes()), Some((0xE9, 2)));
    assert_eq!(get_utf8_char("、".as_bytes()), Some((0x3001, 3)));
    assert_eq!(get_utf8_char(b""), None);
    // copy_char_multibyte = xsltCopyCharMultiByte
    let mut v = Vec::new();
    assert_eq!(copy_char_multibyte(&mut v, 0x3001), 3);
    assert_eq!(v, "、".as_bytes());
    v.clear();
    assert_eq!(copy_char_multibyte(&mut v, 0x78), 1); // ASCII → one byte
    assert_eq!(v, vec![0x78]);
    v.clear();
    // The zeroDigit[0] quirk: '٠'[0] = 0xD9, + digit → a 2-byte UTF-8 char.
    assert_eq!(copy_char_multibyte(&mut v, 218), 2);
    assert_eq!(v, vec![0xC3, 0x9A]);
    v.clear();
    assert_eq!(copy_char_multibyte(&mut v, -1), 0);
    assert!(v.is_empty());
    assert_eq!(first_char_bytes("--"), b"-");
    assert_eq!(first_char_bytes(""), b"");
}

#[test]
fn format_number_basic_shapes() {
    let d = DecimalFormat::default();
    // A1/A3/A5-A7/A13: grouping, zero padding, hash-only.
    assert_eq!(format_number_conversion(&d, "#,##0.##", 1234.5), "1,234.5");
    assert_eq!(format_number_conversion(&d, "###.##", 1234.5), "1234.5");
    assert_eq!(format_number_conversion(&d, "#,##0", 1234.5), "1,235");
    assert_eq!(format_number_conversion(&d, "#", 0.5), "1");
    // A2: the rounding happens BEFORE the integer part (1234.5 → 1235).
    assert_eq!(format_number_conversion(&d, "0000", 1234.5), "1235");
    // A8/A11/A12: the java '.#' peculiarity (frac_digits 0 → 1).
    assert_eq!(format_number_conversion(&d, ".#", 0.5), ".5");
    assert_eq!(format_number_conversion(&d, ".##", 0.5), ".5");
    // A9/A10/T3: fixed and minimal fractions.
    assert_eq!(format_number_conversion(&d, "0.00", 12.345), "12.35");
    assert_eq!(format_number_conversion(&d, "0.#", 12.345), "12.3");
    assert_eq!(
        format_number_conversion(&d, "0.##########", 1.0 / 3.0),
        "0.3333333333"
    );
    // A20-A23: an empty format, and literal chars around the number.
    assert_eq!(format_number_conversion(&d, "", 5.0), "5");
    assert_eq!(format_number_conversion(&d, "0x", 5.0), "5x");
    assert_eq!(format_number_conversion(&d, "x0", 5.0), "x5");
    assert_eq!(format_number_conversion(&d, "0;;0", 5.0), "5");
    // C1/C5/T5-T10.
    assert_eq!(format_number_conversion(&d, "0.#", 0.0), "0");
    assert_eq!(
        format_number_conversion(&d, "#,##0", 1234567890.0),
        "1,234,567,890"
    );
    assert_eq!(format_number_conversion(&d, "0", 0.0), "0");
    assert_eq!(format_number_conversion(&d, "0", 0.25), "0");
    assert_eq!(format_number_conversion(&d, "000", 0.25), "000");
    assert_eq!(format_number_conversion(&d, "0", 12345.678), "12346");
    assert_eq!(
        format_number_conversion(&d, "#", 1e20),
        "100000000000000000000"
    );
}

#[test]
fn format_number_rounding() {
    let d = DecimalFormat::default();
    // T1/T2: half rounds away from zero (the +0.5 before the fmod).
    assert_eq!(format_number_conversion(&d, "0", 2.5), "3");
    assert_eq!(format_number_conversion(&d, "0", -2.5), "-3");
    // C3/C4.
    assert_eq!(format_number_conversion(&d, "0.0", 0.55), "0.6");
    assert_eq!(format_number_conversion(&d, "0.0", 0.44), "0.4");
    // C10: a too-small value still prints the full width.
    assert_eq!(format_number_conversion(&d, "0.00", 0.0001), "0.00");
    // C2: -0.4 → the default sign, then fabs.
    assert_eq!(format_number_conversion(&d, "0", -0.4), "-0");
    // T6: -0.0 is NOT < 0 → no sign.
    assert_eq!(format_number_conversion(&d, "0", -0.0), "0");
}

#[test]
fn format_number_nan_and_infinity() {
    let d = DecimalFormat::default();
    // C6/C7/C8/C9 — the NaN check precedes the format parse.
    assert_eq!(format_number_conversion(&d, "0", f64::NAN), "NaN");
    assert_eq!(format_number_conversion(&d, "0", f64::INFINITY), "Infinity");
    assert_eq!(
        format_number_conversion(&d, "0", f64::NEG_INFINITY),
        "-Infinity"
    );
    assert_eq!(format_number_conversion(&d, "%", f64::INFINITY), "Infinity");
    // R7/R8 — an EMPTY field yields the empty string (xmlStrdup("")).
    let empty_inf = dfmt_with(|f| f.infinity.clear());
    assert_eq!(format_number_conversion(&empty_inf, "0", f64::INFINITY), "");
    let empty_nan = dfmt_with(|f| f.no_number.clear());
    assert_eq!(format_number_conversion(&empty_nan, "0", f64::NAN), "");
}

#[test]
fn format_number_percent_and_permille() {
    let d = DecimalFormat::default();
    // B1/B3: a percent in the PREFIX is counted and multiplied.
    assert_eq!(format_number_conversion(&d, "%", 0.5), "%50");
    assert_eq!(format_number_conversion(&d, "%#", 0.5), "%50");
    // B2: a TRAILING percent is the delayed multiplier → the suffix.
    assert_eq!(format_number_conversion(&d, "#%", 0.5), "50%");
    // B6/B7: permille (U+2030).
    assert_eq!(
        format_number_conversion(&d, "0\u{2030}", 0.5),
        "500\u{2030}"
    );
    assert_eq!(
        format_number_conversion(&d, "\u{2030}0", 0.5),
        "\u{2030}500"
    );
    // B5.
    assert_eq!(format_number_conversion(&d, "0.0%", 0.125), "12.5%");
    // B4/B8/B12: two multipliers → the error fallback ("#.####").
    assert_eq!(format_number_conversion(&d, "%%", 0.5), "0.5");
    assert_eq!(format_number_conversion(&d, "0%‰", 0.5), "0.5");
    assert_eq!(format_number_conversion(&d, "0‰‰", 0.5), "0.5");
    // R2/R3/R4: the percent/per-mille symbols come from the format.
    let p = dfmt_with(|f| f.percent = "P".to_string());
    assert_eq!(format_number_conversion(&p, "0P", 0.5), "50P");
    let m = dfmt_with(|f| f.permille = "M".to_string());
    assert_eq!(format_number_conversion(&m, "0M", 0.5), "500M");
    let both = dfmt_with(|f| {
        f.percent = "P".to_string();
        f.permille = "P".to_string();
    });
    assert_eq!(format_number_conversion(&both, "0P", 0.5), "50P");
}

#[test]
fn format_number_negative_patterns() {
    let d = DecimalFormat::default();
    // A4: no -ve pattern → the default minus sign.
    assert_eq!(format_number_conversion(&d, "#.##", -1234.5), "-1234.5");
    // A5/S3/S10: the -ve pattern is IDENTICAL → discarded, no sign.
    assert_eq!(format_number_conversion(&d, "#.##;#.##", -1234.5), "1234.5");
    assert_eq!(
        format_number_conversion(&d, "#,##0;#,##0", -1234.5),
        "1,235"
    );
    // A6: a -ve prefix that differs → used verbatim.
    assert_eq!(
        format_number_conversion(&d, "#.##;-#.##", -1234.5),
        "-1234.5"
    );
    // S1/S2/S5: a literal -ve prefix.
    assert_eq!(
        format_number_conversion(&d, "#.##;(#.##)", -1234.5),
        "(1234.5)"
    );
    assert_eq!(
        format_number_conversion(&d, "#.##;CR#.##", -1234.5),
        "CR1234.5"
    );
    assert_eq!(format_number_conversion(&d, "#.##;x", -1234.5), "x1234.5");
    // S4: an EMPTY -ve pattern → identical lengths → discarded (no sign).
    assert_eq!(format_number_conversion(&d, "#.##;", -1234.5), "1234.5");
    // S6: ";0" — the -ve part's digits are NOT parsed, so the +ve shape
    // (no integer digits) rounds 1234.5 → 1235.
    assert_eq!(format_number_conversion(&d, ";0", -1234.5), "1235");
    // S7: different digit COUNTS but identical prefixes/suffixes → the
    // -ve part is still discarded.
    assert_eq!(format_number_conversion(&d, "0.0;0.00", -1234.5), "1234.5");
    // B9: the -ve percent matches the +ve one → discarded → "50%".
    assert_eq!(format_number_conversion(&d, "0%;0%", -0.5), "50%");
    // B11: the -ve prefix "%0" differs → "%50.0".
    assert_eq!(format_number_conversion(&d, "0.0%;%0.0", -0.5), "%50.0");
    // S8: the -ve permille is a delayed multiplier → the suffix.
    assert_eq!(
        format_number_conversion(&d, "0;0\u{2030}", -0.5),
        "500\u{2030}"
    );
    // B10/S9: a second multiplier in the -ve pattern → the error fallback.
    assert_eq!(format_number_conversion(&d, "0%;-%0%", -0.5), "-0.5");
    assert_eq!(format_number_conversion(&d, "0%;0%%", -0.5), "-0.5");
}

#[test]
fn format_number_quotes() {
    let d = DecimalFormat::default();
    // Q1/Q2: a quoted char is counted but the quote itself is skipped.
    assert_eq!(format_number_conversion(&d, "'#'0", 5.0), "#05");
    assert_eq!(format_number_conversion(&d, "'a'0", 5.0), "a05");
    // Q3: two quoted chars in the suffix.
    assert_eq!(format_number_conversion(&d, "0'a'b", 5.0), "5ab");
    // Q4/Q5: a quote at the very end → the error fallback.
    assert_eq!(format_number_conversion(&d, "0'", 5.0), "5.0");
    assert_eq!(format_number_conversion(&d, "'", 5.0), "5.0");
    // Q9: the quote makes the percent LITERAL (no multiplier).
    assert_eq!(format_number_conversion(&d, "'%'0", 0.5), "%01");
    // Q8: the -ve prefix "-#" vs the +ve "" → used verbatim.
    assert_eq!(format_number_conversion(&d, "0;-#", -5.0), "-5");
}

#[test]
fn format_number_error_fallback() {
    let d = DecimalFormat::default();
    // A14/A15: '0#0' — a digit after a zeroDigit is an error; the fallback
    // is "#.####" (integer_digits 1, frac_digits 1, frac_hash 4).
    assert_eq!(format_number_conversion(&d, "0#0", 5.0), "5.0");
    assert_eq!(format_number_conversion(&d, "0#0", -5.0), "-5.0");
    // Q4/Q5 (quotes) and B4/B8/B12 (double multipliers) land here too.
    assert_eq!(format_number_conversion(&d, "0'", 5.0), "5.0");
}

#[test]
fn format_number_decimal_format_fields() {
    // D1/R5: decimal-separator.
    let ds = dfmt_with(|f| {
        f.decimal_point = "*".to_string();
        f.grouping = ".".to_string();
    });
    assert_eq!(format_number_conversion(&ds, "0.000", 1234.5), "1.235");
    let comma = dfmt_with(|f| f.decimal_point = ",".to_string());
    assert_eq!(format_number_conversion(&comma, "0.00", 1234.5), "1234,5");
    // D4/R6: minus-sign — only its FIRST char is added.
    let at = dfmt_with(|f| f.minus_sign = "@".to_string());
    assert_eq!(format_number_conversion(&at, "0", -12.0), "@12");
    let dash = dfmt_with(|f| f.minus_sign = "--".to_string());
    assert_eq!(format_number_conversion(&dash, "0", -5.0), "-5");
    // D5: infinity.
    let inf = dfmt_with(|f| f.infinity = "inf".to_string());
    assert_eq!(format_number_conversion(&inf, "0", f64::INFINITY), "inf");
    // R1: NaN.
    let nan = dfmt_with(|f| f.no_number = "nan".to_string());
    assert_eq!(format_number_conversion(&nan, "0", f64::NAN), "nan");
    // Digit — '#' replaced by 'X'.
    let x = dfmt_with(|f| f.digit = "X".to_string());
    assert_eq!(format_number_conversion(&x, "X,XXX0.XX", 1234.5), "1234.5");
}

#[test]
fn format_number_zero_digit_byte_quirk() {
    // D3: zeroDigit[0] is a BYTE — 'x' + digit → U+007A/U+0079.
    let x = dfmt_with(|f| f.zero_digit = "x".to_string());
    assert_eq!(format_number_conversion(&x, "000", 12.0), "000yz");
    // A multi-byte zeroDigit — 0xD9 + digit, encoded as UTF-8.
    let ar = dfmt_with(|f| f.zero_digit = "\u{660}".to_string());
    assert_eq!(format_number_conversion(&ar, "00", 12.0), "00\u{da}\u{db}");
    // R9: an EMPTY zeroDigit → digit_zero is the NUL (0).
    let none = dfmt_with(|f| f.zero_digit.clear());
    assert_eq!(
        format_number_conversion(&none, "000", 12.0),
        "000\u{1}\u{2}"
    );
    // A multi-char zeroDigit still matches on its first char.
    let dbl = dfmt_with(|f| f.zero_digit = "00".to_string());
    assert_eq!(format_number_conversion(&dbl, "000", 1234.0), "1234");
}

#[test]
fn format_number_grouping() {
    let d = DecimalFormat::default();
    // An EMPTY grouping → no grouping char in the format at all, so
    // the ',' ends the integer part and the suffix check fails → fallback.
    let none = dfmt_with(|f| f.grouping.clear());
    assert_eq!(format_number_conversion(&none, "#,##0", 1234.5), "1234.5");
    // A multi-byte grouping — the format's ',' does not match it.
    let wide = dfmt_with(|f| f.grouping = "、".to_string());
    assert_eq!(
        format_number_conversion(&wide, "#,##0", 1234567.0),
        "1234567.0"
    );
    // R10: a 2-char grouping — xmlStrncmp compares BOTH chars, so the
    // format's single ',' does not match → the fraction loop eats it.
    let two = dfmt_with(|f| f.grouping = ",,".to_string());
    assert_eq!(format_number_conversion(&two, "#,###0", 1234.0), "1234.0");
    // Q7: the default grouping with a 3-digit group.
    assert_eq!(format_number_conversion(&d, "0,000", 1234.0), "1,234");
}

#[test]
fn format_number_negative_prefix() {
    let d = DecimalFormat::default();
    // N1/N8/N14: the default minus sign goes BEFORE the +ve prefix.
    assert_eq!(format_number_conversion(&d, "x0", -5.0), "-x5");
    assert_eq!(format_number_conversion(&d, "xy0", -5.0), "-xy5");
    assert_eq!(format_number_conversion(&d, "CR0", -5.0), "-CR5");
    // N2: a prefix that is itself "-" doubles up.
    assert_eq!(format_number_conversion(&d, "-0", -5.0), "--5");
    // N3: a percent in the prefix is a multiplier AND literal text.
    assert_eq!(format_number_conversion(&d, "%-0", -0.5), "-%-50");
    // N4/N5: '%' then a digit/hash → the multiplier applies, no sign text.
    assert_eq!(format_number_conversion(&d, "%0", -0.5), "-%50");
    assert_eq!(format_number_conversion(&d, "%#", -0.5), "-%50");
    // N7: a letter in the suffix is still prefixed by the minus sign.
    assert_eq!(format_number_conversion(&d, "0x", -5.0), "-5x");
    // N11: a quoted prefix char counts toward the length.
    assert_eq!(format_number_conversion(&d, "'x'0", -5.0), "-x05");
    // N12: a multi-byte prefix.
    assert_eq!(
        format_number_conversion(&d, "\u{20ac}0", -5.0),
        "-\u{20ac}5"
    );
    // N10: an explicit -ve pattern supplies its own "-" → default_sign is
    // NOT set, so the minus appears only once.
    assert_eq!(format_number_conversion(&d, "%0;-0", -0.5), "-50");
    // G3: the -ve pattern's own prefix, with a delayed multiplier.
    assert_eq!(format_number_conversion(&d, "0;%-0", -0.5), "%-50");
    // N13: -0.0 is NOT < 0 → no sign at all.
    assert_eq!(format_number_conversion(&d, "x0", -0.0), "x0");
}

#[test]
fn corrected_large_numbers_have_the_digits_that_are_known() {
    let _mode = safexslt_xpath::mode::Mode::Fixed.enter();
    let format = |number, pattern: &str| {
        format_number_conversion(&DecimalFormat::default(), pattern, number)
    };
    assert_eq!(
        format(1.234_567_890_123_456_7e19, "0"),
        "12345678901234567000"
    );
    assert_eq!(
        format(1e24, "#,##0.0"),
        "1,000,000,000,000,000,000,000,000.0"
    );
    assert_eq!(
        format(4_503_599_627_370_497.0, "0.00"),
        "4503599627370497.00"
    );
    assert_eq!(format(1_234_567.891, "#,##0.00"), "1,234,567.89");
    assert_eq!(format(7.0, "000"), "007");
    assert_eq!(format(0.0, "#.#"), "0");
    assert_eq!(digits_from_the_end(120.0), [0, 2, 1]);
}

#[test]
fn quoted_patterns() {
    assert_eq!(quote_each_character("0'a'"), "0'a");
    assert_eq!(quote_each_character("''"), "''");
    assert_eq!(quote_each_character("0'x"), "0'x");
    let format = |pattern: &str, number| {
        crate::stderr::capture(|| {
            format_number_conversion(&DecimalFormat::default(), pattern, number)
        })
        .0
    };
    assert_eq!(format("0'x'", 5.0), "5.0");
    assert_eq!(format("'a;b'0;'c'0", -5.0), "b05c0");
    let _mode = safexslt_xpath::mode::Mode::Fixed.enter();
    for (pattern, number, text) in [
        ("0'x'", 5.0, "5x"),
        ("0'%'", 0.5, "1%"),
        ("'a;b'0;'c'0", -5.0, "c5"),
        ("'a;b'0", -5.0, "-a;b5"),
        ("'a'0;'b'0", -5.0, "b5"),
        ("0;0", -5.0, "5"),
        ("0;(0)", -5.0, "(5)"),
        ("0'a'#", 5.0, "5.0"),
    ] {
        assert_eq!(format(pattern, number), text, "{pattern}");
    }
}

#[test]
fn corrected_digits_of_other_scripts() {
    let arabic = DecimalFormat {
        zero_digit: "\u{660}".to_string(),
        ..DecimalFormat::default()
    };
    assert_eq!(format_number_conversion(&arabic, "\u{660}", 7.0), "\u{e0}");
    let _mode = safexslt_xpath::mode::Mode::Fixed.enter();
    assert_eq!(format_number_conversion(&arabic, "\u{660}", 7.0), "\u{667}");
}

#[test]
fn attributes_are_counted_like_children() {
    let doc = doc_of("<r><a/><b x='1' y='2' z='3'/></r>");
    let b = find_el(&doc, "b");
    let z = doc.attributes(b)[2];
    let count = |p: &str| {
        let pats = pat(&doc, p);
        get_multiple_level(&doc, z, Some(&pats), None, None, 1, 1, 1024).unwrap()
    };
    assert_eq!(count("@*|*"), [3.0, 2.0, 1.0]);
    assert_eq!(count("@x|@z"), [2.0]);
}
