//! The order of letters for `xsl:sort` with `lang`.
//!
//! libxslt asks the system: it looks for an installed locale (`xsltNewLocale`, xsltlocale.c:112)
//! and compares the keys that `LCMapStringW` or `strxfrm_l` make from the texts (:392). We can't
//! ask, so the order of letters comes from the Unicode data of `icu_collator`, which gives the same
//! one for all languages we compared. Symbols are different: Windows has an order of its own for
//! them ([`windows`]), and glibc looks at them only when all letters are the same.
//! A language that isn't installed changes nothing: the texts are compared byte by byte.

mod windows;

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use icu_collator::options::{AlternateHandling, CollatorOptions, MaxVariable, Strength};
use icu_collator::preferences::CollationCaseFirst;
use icu_collator::{CollatorBorrowed, CollatorPreferences};
use icu_locale_core::Locale;
use icu_normalizer::properties::{CanonicalDecompositionBorrowed, Decomposed};

use crate::locks::LockAnyway;

/// Which of `a` and `A` comes first, from the `case-order` attribute of `xsl:sort`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaseOrder {
    /// `upper-first`
    UpperFirst,
    /// `lower-first`
    LowerFirst,
}

impl CaseOrder {
    /// The order that an attribute value names.
    pub fn by_name(name: &str) -> Option<Self> {
        match name {
            "upper-first" => Some(Self::UpperFirst),
            "lower-first" => Some(Self::LowerFirst),
            _ => None,
        }
    }
}

/// How a system treats spaces, punctuation and other symbols.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum System {
    /// They come before the digits in an order of their own; hyphens and apostrophes count last.
    Windows,
    /// They count last.
    Glibc,
    /// Their order is the one of Unicode.
    Other,
}

const HERE: System = if cfg!(windows) {
    System::Windows
} else if cfg!(all(target_os = "linux", target_env = "gnu")) {
    System::Glibc
} else {
    System::Other
};

/// The order of letters in one language.
pub struct Collation {
    letters: CollatorBorrowed<'static>,
    system: System,
    /// The language, in small letters.
    language: String,
    /// Whether the last different accent decides, as in French on Windows.
    last_accent: bool,
}

impl Collation {
    /// The order for the `lang` attribute `tag`, or `None` if the system doesn't know the language.
    pub fn for_language(tag: &str) -> Option<Self> {
        let name = match HERE {
            System::Windows => windows_locale(tag)?,
            System::Glibc => posix_locale(tag, &is_installed)?,
            // The strxfrm of musl copies its argument.
            System::Other if cfg!(target_env = "musl") => return None,
            // macOS and the BSD systems keep a folder for each locale.
            System::Other => posix_locale(tag, &|name| {
                std::path::Path::new(&format!("/usr/share/locale/{name}.UTF-8")).exists()
            })?,
        };
        Some(Self::new(&name, None, HERE))
    }

    /// The order for `tag`, whether the system knows it or not, with `case_order`.
    pub fn with_case_order(tag: Option<&str>, case_order: CaseOrder) -> Self {
        Self::new(tag.unwrap_or(""), Some(case_order), HERE)
    }

    fn new(name: &str, case_order: Option<CaseOrder>, system: System) -> Self {
        let language = name.split('-').next().unwrap_or_default();
        // The Unicode data looks for the last different accent in Canada only.
        let last_accent = system == System::Windows && language == "fr";
        // Windows sorts these languages like others.
        let like = match language {
            "fr" => "fr-CA",
            "sr" => "hr",
            "kl" => "da",
            "fo" => "en",
            _ => name,
        };
        let locale: Locale = if system == System::Windows {
            like
        } else {
            name
        }
        .parse()
        .unwrap_or(Locale::UNKNOWN);
        let mut preferences = CollatorPreferences::from(&locale);
        preferences.case_first = match case_order {
            Some(CaseOrder::UpperFirst) => Some(CollationCaseFirst::Upper),
            Some(CaseOrder::LowerFirst) => Some(CollationCaseFirst::Lower),
            // Danish starts with the big letters by default, but not on Windows.
            None if system == System::Windows => Some(CollationCaseFirst::False),
            None => None,
        };
        let mut options = CollatorOptions::default();
        options.strength = Some(Strength::Tertiary);
        options.alternate_handling = Some(AlternateHandling::NonIgnorable);
        if system == System::Glibc {
            options.alternate_handling = Some(AlternateHandling::Shifted);
            options.max_variable = Some(MaxVariable::Symbol);
        }
        let letters = CollatorBorrowed::try_new(preferences, options)
            .expect("the data of all languages is compiled in");
        Self {
            letters,
            system,
            language: language.to_string(),
            last_accent,
        }
    }

    /// A text whose bytes have the order that `text` has in this language.
    ///
    /// It holds the bytes of a key as characters below U+0100, and no U+0000.
    pub fn sort_key(&self, text: &str) -> String {
        match self.system {
            System::Windows => self.windows_key(text),
            System::Glibc => {
                let mut key = self.letters_key(text);
                key.push('\u{1}');
                // In the last level a symbol comes before any letter in the same place, and the
                // soft hyphen before the other symbols.
                let nothing = self.letters_key("");
                key.extend(text.chars().map(|ch| match ch {
                    '\u{AD}' => '\u{2}',
                    _ if ch.is_alphanumeric() => char::MAX,
                    _ if self.letters_key(ch.encode_utf8(&mut [0; 4])) == nothing => ch,
                    _ => char::MAX,
                }));
                key
            }
            System::Other => self.letters_key(text),
        }
    }

    fn letters_key(&self, text: &str) -> String {
        let mut key = Vec::new();
        // With `last_accent`, icu_collator 2.1 panics at a text without any letter, so every text
        // gets the same one in front.
        let front = if self.last_accent { "a" } else { "" };
        let Ok(()) = self
            .letters
            .write_sort_key_to(&format!("{front}{text}"), &mut key);
        key.into_iter().map(char::from).collect()
    }

    fn windows_key(&self, text: &str) -> String {
        let table = symbol_table();
        let mut letters = String::with_capacity(text.len());
        let mut variants = String::new();
        let mut late = String::new();
        let mut last = '\0';
        for (place, ch) in text.chars().enumerate() {
            match table.get(&ch) {
                Some(Symbol::Ignored) => continue,
                Some(&Symbol::Late(rank)) => {
                    // The text whose first late character stands further behind comes first.
                    let place = 0xFFFF - (place as u32).min(0x1FFF);
                    late.extend([char::from_u32(place).unwrap_or(char::MAX), rank]);
                    letters.push(APART);
                }
                Some(&Symbol::Early {
                    first,
                    second,
                    variant,
                }) => {
                    letters.extend([first, second]);
                    variants.push(variant);
                }
                // Behind everything that starts with a zero in its place.
                Some(&Symbol::Fraction(rank)) => letters.extend(['0', '\u{FFFF}', rank]),
                None => {
                    // `cH` is no Czech `ch`, and `aå` no Danish `aa` with a ring.
                    let apart = NO_LETTER_PAIRS.contains(&self.language.as_str())
                        || last.is_lowercase() && ch.is_uppercase()
                        || last == 'a' && ch == 'å';
                    if apart {
                        letters.push(APART);
                    } else if self.is_letter_pair(last, ch) {
                        // The pair comes behind all other words with its first letter.
                        letters.push('\u{FFFF}');
                    }
                    self.windows_letter(ch, &mut letters, &mut variants);
                }
            }
            last = ch;
        }
        let mut key = self.letters_key(&letters);
        for level in [variants, late] {
            key.push('\u{1}');
            key.push_str(&level);
        }
        key
    }

    /// Add a letter to `letters`, as other letters where the Unicode data has another order.
    fn windows_letter(&self, ch: char, letters: &mut String, variants: &mut String) {
        let language = self.language.as_str();
        match ch {
            // The dotless letter is an accented one.
            'i' if language == "tr" => letters.push('ı'),
            'ı' if language == "tr" => letters.push_str("ı\u{301}"),
            'İ' if language == "tr" => letters.push_str("I\u{302}"),
            // All four are the same letter.
            'I' if language == "az" => letters.push('İ'),
            'ı' if language == "az" => letters.push_str("i\u{34F}\u{332}"),
            'İ' if language == "az" => letters.push_str("İ\u{34F}\u{306}"),
            // A letter behind `v` in Azerbaijani, a `v` with something like an accent in Estonian.
            'w' if language == "az" => letters.push_str("v\u{FFFF}\u{FFFF}"),
            'W' if language == "az" => letters.push_str("V\u{FFFF}\u{FFFF}"),
            'w' if language == "et" => letters.push_str("v\u{304}"),
            'W' if language == "et" => letters.push_str("V\u{304}"),
            'œ' => letters.push_str("oe"),
            'Œ' => letters.push_str("OE"),
            'ß' => letters.push_str("ss"),
            'ẞ' => letters.push_str("SS"),
            'æ' if !NORTHERN.contains(&language) => letters.push_str("ae"),
            'Æ' if !NORTHERN.contains(&language) => letters.push_str("AE"),
            'ς' => {
                letters.push('σ');
                variants.push('\u{2}');
            }
            // Katakana come before hiragana, but only if everything else is the same.
            'ァ'..='ヶ' => {
                letters.push(ch);
                variants.push('\u{2}');
            }
            'ぁ'..='ゖ' => {
                letters.push(char::from_u32(ch as u32 + 0x60).unwrap_or(ch));
                variants.push('\u{3}');
            }
            'ı' => letters.extend(['i', APART, '\u{332}']),
            // Behind the double acute, if it is an `o`.
            'ø' | 'Ø' if !NORTHERN.contains(&language) => {
                let base = if ch == 'ø' { 'o' } else { 'O' };
                letters.extend([base, APART, '\u{304}', '\u{301}']);
            }
            // Icelandic has it as a letter of its own.
            'þ' if !NORTHERN.contains(&language) => letters.push_str("t\u{FFFF}"),
            'Þ' if !NORTHERN.contains(&language) => letters.push_str("T\u{FFFF}"),
            _ if ch.is_ascii() => letters.push(ch),
            _ => self.accented_letter(ch, letters),
        }
    }

    /// Add `ch` to `letters`, with its accent in the order of Windows if it has a single one and
    /// the language doesn't count it as a letter of its own.
    fn accented_letter(&self, ch: char, letters: &mut String) {
        const DECOMPOSITION: CanonicalDecompositionBorrowed<'static> =
            CanonicalDecompositionBorrowed::new();
        let accented = match DECOMPOSITION.decompose(ch) {
            Decomposed::Expansion(base, accent) if base.is_ascii() => ACCENTS
                .iter()
                .find(|(known, _)| *known == accent)
                .map(|&(_, instead)| (base, instead)),
            _ => None,
        };
        if let Some((base, instead)) = accented {
            let primary = |ch: char| {
                let key = self.letters_key(ch.encode_utf8(&mut [0; 4]));
                key.split('\u{1}').next().map(str::to_string)
            };
            if primary(base) == primary(ch) {
                letters.extend([base, APART, instead]);
                return;
            }
        }
        letters.push(ch);
    }

    fn is_letter_pair(&self, first: char, second: char) -> bool {
        let pair = [first.to_ascii_lowercase(), second.to_ascii_lowercase()];
        LETTER_PAIRS
            .iter()
            .filter(|(language, _)| *language == self.language)
            .any(|(_, pairs)| pairs.split(' ').any(|known| known.chars().eq(pair)))
    }
}

/// Ignored by Unicode, but no two characters around it count as one letter.
const APART: char = '\u{34F}';

/// The accents in the order of Windows, each with the one that has its place in the Unicode data.
const ACCENTS: [(char, char); 13] = [
    ('\u{301}', '\u{301}'), // acute
    ('\u{300}', '\u{300}'), // grave
    ('\u{307}', '\u{306}'), // dot above
    ('\u{302}', '\u{302}'), // circumflex
    ('\u{308}', '\u{30C}'), // diaeresis
    ('\u{30C}', '\u{30A}'), // caron
    ('\u{306}', '\u{308}'), // breve
    ('\u{304}', '\u{30B}'), // macron
    ('\u{303}', '\u{303}'), // tilde
    ('\u{30A}', '\u{307}'), // ring
    ('\u{328}', '\u{327}'), // ogonek
    ('\u{327}', '\u{328}'), // cedilla
    ('\u{30B}', '\u{304}'), // double acute
];

/// The pairs of letters that count as one, behind the first of them, where the Unicode data
/// doesn't know it or puts the pair elsewhere.
const LETTER_PAIRS: [(&str, &str); 4] = [
    ("vi", "ch gi kh ng nh ph qu th tr"),
    ("mi", "ng wh"),
    ("ug", "ch gh nh sh"),
    ("arn", "ch ll ng tr"),
];

/// The languages that have such pairs in the Unicode data only.
const NO_LETTER_PAIRS: [&str; 7] = ["dsb", "fil", "ha", "ig", "om", "uz", "yo"];

/// The languages that have `æ` as a letter of their own.
const NORTHERN: [&str; 8] = ["da", "nb", "nn", "is", "kl", "se", "sma", "smj"];

/// What a symbol does on Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Symbol {
    /// It counts like a letter: like these two characters, whose order Unicode knows, and like
    /// another `variant` of the same symbol only if everything else is the same.
    Early {
        first: char,
        second: char,
        variant: char,
    },
    /// It counts last, with this rank.
    Late(char),
    /// It is a number between 0 and 1, with this rank.
    Fraction(char),
    /// It never counts.
    Ignored,
}

/// Box-drawing characters, which Unicode orders by their numbers and before the digits.
fn stand_in(number: usize) -> char {
    char::from_u32(0x2500 + number as u32).unwrap_or(char::MAX)
}

/// How many stand-ins there are for one place.
const STAND_INS: usize = 0x40;

fn symbol_table() -> &'static HashMap<char, Symbol> {
    static TABLE: OnceLock<HashMap<char, Symbol>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = HashMap::new();
        for (late, ch) in (2..).zip(windows::LATE.chars()) {
            table.insert(ch, Symbol::Late(char::from(late)));
        }
        table.extend(windows::IGNORED.chars().map(|ch| (ch, Symbol::Ignored)));
        for (number, ch) in windows::FRACTIONS.chars().enumerate() {
            table.insert(ch, Symbol::Fraction(stand_in(number)));
        }
        for (number, class) in windows::SYMBOLS.split('\u{1}').enumerate() {
            let (first, second) = (stand_in(number / STAND_INS), stand_in(number % STAND_INS));
            let mut variant = 2_u8;
            let mut tied = true;
            for ch in class.chars() {
                if ch == '\u{2}' {
                    tied = true;
                    continue;
                }
                variant += u8::from(!tied);
                tied = false;
                let variant = char::from(variant);
                table.insert(
                    ch,
                    Symbol::Early {
                        first,
                        second,
                        variant,
                    },
                );
            }
        }
        table
    })
}

/// The Windows locale that `xsltNewLocale` finds for `tag` (xsltlocale.c:190-216).
fn windows_locale(tag: &str) -> Option<String> {
    let (language, country) = scan_tag(tag)?;
    let known = |list: &str, name: &str| list.split(' ').any(|entry| entry == name);
    let with_country = format!("{language}-{}", country.as_deref().unwrap_or_default());
    if known(windows::WITH_COUNTRY, &with_country) {
        Some(with_country)
    } else if !known(windows::LANGUAGES, &language) {
        None
    } else if country.is_some() {
        Some(with_country)
    } else {
        Some(language)
    }
}

/// The POSIX locale that `xsltNewLocale` finds for `tag` (xsltlocale.c:122-184), as a language tag.
/// `installed` says whether a locale such as `de_DE` exists for UTF-8.
fn posix_locale(tag: &str, installed: &dyn Fn(&str) -> bool) -> Option<String> {
    let (language, country) = scan_tag(tag)?;
    let countries = [country.as_deref(), Some(""), default_region(&language)];
    countries.into_iter().flatten().find_map(|country| {
        let separator = if country.is_empty() { "" } else { "_" };
        let name = format!("{language}{separator}{country}");
        installed(&name).then(|| name.replace('_', "-"))
    })
}

/// Whether glibc has the locale `name` for UTF-8.
fn is_installed(name: &str) -> bool {
    static KNOWN: OnceLock<std::sync::Mutex<HashMap<String, bool>>> = OnceLock::new();
    let mut known = KNOWN.get_or_init(Default::default).lock_anyway();
    if let Some(&answer) = known.get(name) {
        return answer;
    }
    let answer = look_for_locale(name);
    known.insert(name.to_string(), answer);
    answer
}

/// Look for a locale in the folders of glibc and in the file that holds many of them.
fn look_for_locale(name: &str) -> bool {
    const FOLDER: &str = "/usr/lib/locale";
    let of_user = std::env::var("LOCPATH")
        .ok()
        .filter(|path| !path.is_empty());
    let mut folders = of_user.as_deref().unwrap_or(FOLDER).split(':');
    if folders.any(|folder| {
        ["utf8", "UTF-8"].iter().any(|encoding| {
            std::path::Path::new(&format!("{folder}/{name}.{encoding}/LC_COLLATE")).exists()
        })
    }) {
        return true;
    }
    static ARCHIVE: OnceLock<HashSet<Vec<u8>>> = OnceLock::new();
    let archive = || locales_in_archive(&format!("{FOLDER}/locale-archive"));
    of_user.is_none() && ARCHIVE.get_or_init(archive).contains(name.as_bytes())
}

/// The names of the locales for UTF-8 in the file of many locales. Each stands between two zero bytes, in front of the
/// data. All are taken in one go, because the file has megabytes and a document can ask for many languages.
fn locales_in_archive(path: &str) -> HashSet<Vec<u8>> {
    use std::io::Read;
    /// Far behind the names, also when all locales are installed.
    const NAMES_END: u64 = 4 << 20;
    let mut start = Vec::new();
    let read =
        std::fs::File::open(path).and_then(|file| file.take(NAMES_END).read_to_end(&mut start));
    if read.is_err() {
        return HashSet::new();
    }
    start
        .split(|&byte| byte == 0)
        .filter_map(|name| name.strip_suffix(b".utf8"))
        .map(<[u8]>::to_vec)
        .collect()
}

/// The language and the country of a tag (xsltlocale.c:122-150, :194-210): 1 to 8 letters each,
/// with a hyphen between them and nothing behind.
fn scan_tag(tag: &str) -> Option<(String, Option<String>)> {
    let (language, country) = match tag.split_once('-') {
        Some((language, country)) => (language, Some(country)),
        None => (tag, None),
    };
    let fits = |part: &str| {
        (1..=8).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_alphabetic())
    };
    (fits(language) && country.is_none_or(fits)).then(|| {
        (
            language.to_ascii_lowercase(),
            country.map(str::to_ascii_uppercase),
        )
    })
}

/// Port of `xsltDefaultRegion` (xsltlocale.c:227-363) — libxslt's own
/// language → country table ("based on the locales from glibc 2.3.3"). The C
/// reads `localeName[0]`/`localeName[1]`, i.e. the first two language letters;
/// at this point `localeName` is `<lang>-` or `<lang>-CC`, so the country never
/// participates.
fn default_region(lang: &str) -> Option<&'static str> {
    if lang.len() != 2 {
        return None;
    }
    let b = lang.as_bytes();
    Some(match (b[0], b[1]) {
        (b'a', b'a') | (b'a', b'm') => "ET",
        (b'a', b'f') => "ZA",
        (b'a', b'n') => "ES",
        (b'a', b'r') => "AE",
        (b'a', b'z') => "AZ",
        (b'b', b'e') => "BY",
        (b'b', b'g') => "BG",
        (b'b', b'n') => "BD",
        (b'b', b'r') => "FR",
        (b'b', b's') => "BA",
        (b'c', b'a') => "ES",
        (b'c', b's') => "CZ",
        (b'c', b'y') => "GB",
        (b'd', b'a') => "DK",
        (b'd', b'e') => "DE",
        (b'e', b'l') => "GR",
        (b'e', b'n') | (b'e', b'o') => "US",
        (b'e', b's') | (b'e', b'u') => "ES",
        (b'e', b't') => "EE",
        (b'f', b'a') => "IR",
        (b'f', b'i') => "FI",
        (b'f', b'o') => "FO",
        (b'f', b'r') => "FR",
        (b'g', b'a') => "IE",
        (b'g', b'l') => "ES",
        (b'g', b'v') => "GB",
        (b'h', b'e') => "IL",
        (b'h', b'i') => "IN",
        (b'h', b'r') => "HT",
        (b'h', b'u') => "HU",
        (b'i', b'd') => "ID",
        (b'i', b's') => "IS",
        (b'i', b't') => "IT",
        (b'i', b'w') => "IL",
        (b'j', b'a') => "JP",
        (b'k', b'l') => "GL",
        (b'k', b'o') => "KR",
        (b'k', b'w') => "GB",
        (b'l', b't') => "LT",
        (b'l', b'v') => "LV",
        (b'm', b'k') => "MK",
        (b'm', b'l') | (b'm', b'r') => "IN",
        (b'm', b'n') => "MN",
        (b'm', b's') => "MY",
        (b'm', b't') => "MT",
        (b'n', b'b') | (b'n', b'n') | (b'n', b'o') => "NO",
        (b'n', b'e') => "NP",
        (b'n', b'l') => "NL",
        (b'o', b'm') => "ET",
        (b'p', b'a') => "IN",
        (b'p', b'l') => "PL",
        (b'p', b't') => "PT",
        (b'r', b'o') => "RO",
        (b'r', b'u') => "RU",
        (b's', b'e') => "NO",
        (b's', b'h') => "YU",
        (b's', b'k') => "SK",
        (b's', b'l') => "SI",
        (b's', b'o') => "ET",
        (b's', b'q') => "AL",
        (b's', b't') => "ZA",
        (b's', b'v') => "SE",
        (b't', b'a') | (b't', b'e') => "IN",
        (b't', b'h') => "TH",
        (b't', b'i') => "ER",
        (b't', b'r') => "TR",
        (b't', b't') => "RU",
        (b'u', b'k') => "UA",
        (b'u', b'r') => "PK",
        (b'v', b'i') => "VN",
        (b'w', b'a') => "BE",
        (b'x', b'h') => "ZA",
        (b'z', b'h') => "CN",
        (b'z', b'u') => "ZA",
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
