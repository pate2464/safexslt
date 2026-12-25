use super::*;

fn sorted(collation: &Collation, words: &str) -> String {
    let mut words: Vec<&str> = words.split('|').collect();
    words.sort_by_cached_key(|word| collation.sort_key(word));
    words.join("|")
}

fn on(system: System, name: &str, words: &str) -> String {
    sorted(&Collation::new(name, None, system), words)
}

#[test]
fn case_order_of_all_scripts() {
    let words = "b|A|a|B|\u{416}|\u{436}|\u{430}|Ab|ab";
    let with = |order| sorted(&Collation::with_case_order(None, order), words);
    assert_eq!(
        with(CaseOrder::UpperFirst),
        "A|a|Ab|ab|B|b|\u{430}|\u{416}|\u{436}"
    );
    assert_eq!(
        with(CaseOrder::LowerFirst),
        "a|A|ab|Ab|b|B|\u{430}|\u{436}|\u{416}"
    );
}

#[test]
fn case_order_names() {
    assert_eq!(
        CaseOrder::by_name("upper-first"),
        Some(CaseOrder::UpperFirst)
    );
    assert_eq!(
        CaseOrder::by_name("lower-first"),
        Some(CaseOrder::LowerFirst)
    );
    assert_eq!(CaseOrder::by_name("Upper-First"), None);
}

#[test]
fn letters_of_a_language() {
    for system in [System::Windows, System::Glibc, System::Other] {
        assert_eq!(
            on(system, "de", "Zoo|Äpfel|Bär|Apfel"),
            "Apfel|Äpfel|Bär|Zoo"
        );
        assert_eq!(on(system, "sv", "ö|ä|z|å|a"), "a|z|å|ä|ö");
        assert_eq!(on(system, "cs", "d|ch|h|c|i"), "c|d|h|ch|i");
        assert_eq!(on(system, "", "b|B|a|A"), "a|A|b|B");
    }
}

#[test]
fn symbols_on_windows() {
    assert_eq!(
        on(System::Windows, "en", "a'b|a-b|a+b|a b|a_b|ab|a0b|aab"),
        "a b|a_b|a+b|a0b|aab|ab|a'b|a-b"
    );
    // A hyphen further behind comes first, and a character without any weight changes nothing.
    assert_eq!(on(System::Windows, "en", "-ab|ab-|a-b"), "ab-|a-b|-ab");
    let english = Collation::new("en", None, System::Windows);
    assert_eq!(english.sort_key("a\u{AD}b"), english.sort_key("ab"));
}

#[test]
fn symbols_on_linux() {
    assert_eq!(
        on(
            System::Glibc,
            "en",
            "ab|a_b|a b|a'b|abc|a-b|a\u{AD}b|a$b|aab"
        ),
        "a$b|aab|a\u{AD}b|a b|a'b|a-b|a_b|ab|abc"
    );
}

#[test]
fn accents_on_windows() {
    // French looks at the last accent first.
    assert_eq!(
        on(System::Windows, "fr", "côté|coté|côte|cote"),
        "cote|côte|coté|côté"
    );
    assert_eq!(
        on(System::Windows, "en", "côté|coté|côte|cote"),
        "cote|coté|côte|côté"
    );
    // No letter at all, for which the library has no answer in French.
    assert_eq!(on(System::Windows, "fr", "a|...|"), "|...|a");
    assert_eq!(on(System::Windows, "vi", "cz|ch|d|c"), "c|cz|ch|d");
    assert_eq!(on(System::Windows, "tr", "i|ı|I|İ|h"), "h|i|I|ı|İ");
}

#[test]
fn keys_have_no_zero() {
    for system in [System::Windows, System::Glibc, System::Other] {
        let collation = Collation::new("de", None, system);
        for text in ["", "a", "Straße 5", "\u{FFFF}", "漢字", "½", "a\n\tb"] {
            assert!(
                !collation.sort_key(text).contains('\0'),
                "{system:?} {text}"
            );
        }
    }
}

#[test]
fn tags_of_windows() {
    let locale = |tag: &str| windows_locale(tag);
    assert_eq!(locale("de").as_deref(), Some("de"));
    assert_eq!(locale("DE-at").as_deref(), Some("de-AT"));
    assert_eq!(locale("hr-HR").as_deref(), Some("hr-HR"));
    // Known with their countries only, or not at all.
    for tag in [
        "hr", "hr-US", "no", "eo", "", "x", "de-", "-de", "de_DE", "en-US-x", "de-1",
    ] {
        assert_eq!(locale(tag), None, "{tag}");
    }
}

#[test]
fn tags_of_linux() {
    let with = |tag: &str, all: &[&str]| posix_locale(tag, &|name| all.contains(&name));
    assert_eq!(with("de-at", &["de_AT", "de"]).as_deref(), Some("de-AT"));
    assert_eq!(with("de-AT", &["de", "de_DE"]).as_deref(), Some("de"));
    assert_eq!(with("de-AT", &["de_DE"]).as_deref(), Some("de-DE"));
    assert_eq!(with("de", &["de_AT"]), None);
    assert_eq!(with("not-a-tag", &["not"]), None);
}

#[test]
fn locales_in_an_archive() {
    let file = std::env::temp_dir().join(format!("safexslt-locales-{}", std::process::id()));
    std::fs::write(&file, b"head\0de_DE.utf8\0de_AT\0fr_FR.iso88591\0data").unwrap();
    let path = file.to_str().unwrap();
    let names = locales_in_archive(path);
    assert_eq!(names.into_iter().collect::<Vec<_>>(), [b"de_DE".to_vec()]);
    std::fs::remove_file(&file).unwrap();
    assert!(locales_in_archive(path).is_empty());
}
