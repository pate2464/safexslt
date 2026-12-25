//! The rarer charsets of the ISO-2022 family that libxml2 leaves to the iconv of the system (encoding.c:1776-1810):
//! escape sequences in the text say which character set the next bytes belong to. Which set is chosen when there is a
//! choice was found by letting the real xsltproc write mixed text. The real program on Windows knows none of them.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::parse::decode::{Encoding, push_charref};
use crate::parse::{charset, jis_tables, multi, wide};

const ESC: u8 = 0x1B;
const SHIFT_OUT: u8 = 0x0E;
const SHIFT_IN: u8 = 0x0F;

/// Which member of the family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Korean,
    Chinese,
    ChineseExtended,
    Japanese2,
    Japanese3,
}

/// A character set that an escape sequence can name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Set {
    Ascii,
    /// ASCII with a yen sign and an overline.
    Roman,
    Katakana,
    Jis0208,
    Jis0212,
    /// The two planes of JIS X 0213, and the first one with the characters of 2004.
    Jis0213,
    Jis0213Two,
    Jis0213New,
    Gb2312,
    IsoIr165,
    Ksc5601,
    /// A plane of CNS 11643, 1 to 7.
    Cns(u8),
    Latin1,
    Greek,
}

/// How a set is reached once it has been named.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Road {
    /// Its bytes stand as they are.
    Plain,
    /// Between [`SHIFT_OUT`] and [`SHIFT_IN`].
    Shift,
    /// `ESC N` before each character.
    Single2,
    /// `ESC O` before each character.
    Single3,
}

/// The sets of a charset, with what follows ESC to name each of them. In the order in which a set is looked for.
type Sets = &'static [(Set, &'static [u8], Road)];

const JAPANESE2: Sets = &[
    (Set::Ascii, b"(B", Road::Plain),
    (Set::Roman, b"(J", Road::Plain),
    (Set::Jis0208, b"$B", Road::Plain),
    (Set::Jis0212, b"$(D", Road::Plain),
    (Set::Latin1, b".A", Road::Single2),
    (Set::Greek, b".F", Road::Single2),
    (Set::Gb2312, b"$A", Road::Plain),
    (Set::Ksc5601, b"$(C", Road::Plain),
    (Set::Katakana, b"(I", Road::Plain),
    (Set::Jis0208, b"$@", Road::Plain),
];
const JAPANESE3: Sets = &[
    (Set::Ascii, b"(B", Road::Plain),
    (Set::Roman, b"(J", Road::Plain),
    (Set::Jis0208, b"$B", Road::Plain),
    (Set::Jis0213, b"$(O", Road::Plain),
    (Set::Jis0213New, b"$(Q", Road::Plain),
    (Set::Jis0213Two, b"$(P", Road::Plain),
    (Set::Katakana, b"(I", Road::Plain),
    (Set::Jis0208, b"$@", Road::Plain),
];
const KOREAN: Sets = &[(Set::Ksc5601, b"$)C", Road::Shift)];
const CHINESE: Sets = &[
    (Set::Gb2312, b"$)A", Road::Shift),
    (Set::Cns(1), b"$)G", Road::Shift),
    (Set::Cns(2), b"$*H", Road::Single2),
];
const CHINESE_EXTENDED: Sets = &[
    (Set::Gb2312, b"$)A", Road::Shift),
    (Set::Cns(2), b"$*H", Road::Single2),
    (Set::IsoIr165, b"$)E", Road::Shift),
    (Set::Cns(1), b"$)G", Road::Shift),
    (Set::Cns(3), b"$+I", Road::Single3),
    (Set::Cns(4), b"$+J", Road::Single3),
    (Set::Cns(5), b"$+K", Road::Single3),
    (Set::Cns(6), b"$+L", Road::Single3),
    (Set::Cns(7), b"$+M", Road::Single3),
];

impl Kind {
    fn sets(self) -> Sets {
        match self {
            Kind::Korean => KOREAN,
            Kind::Chinese => CHINESE,
            Kind::ChineseExtended => CHINESE_EXTENDED,
            Kind::Japanese2 => JAPANESE2,
            Kind::Japanese3 => JAPANESE3,
        }
    }

    fn is_japanese(self) -> bool {
        matches!(self, Kind::Japanese2 | Kind::Japanese3)
    }

    /// The name to show in messages.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Kind::Korean => "ISO-2022-KR",
            Kind::Chinese => "ISO-2022-CN",
            Kind::ChineseExtended => "ISO-2022-CN-EXT",
            Kind::Japanese2 => "ISO-2022-JP-2",
            Kind::Japanese3 => "ISO-2022-JP-3",
        }
    }
}

/// The encoding with this name, in any case.
pub(crate) fn by_name(name: &str) -> Option<Encoding> {
    let kind = match name.to_ascii_lowercase().as_str() {
        "iso-2022-kr" | "iso2022kr" | "csiso2022kr" => Kind::Korean,
        "iso-2022-cn" | "iso2022cn" | "csiso2022cn" => Kind::Chinese,
        "iso-2022-cn-ext" | "iso2022cnext" => Kind::ChineseExtended,
        "iso-2022-jp-2" | "iso2022jp2" | "csiso2022jp2" => Kind::Japanese2,
        "iso-2022-jp-3" => Kind::Japanese3,
        _ => return None,
    };
    Some(Encoding::Escaped(kind))
}

/// The character of a code, whose bytes are between 0x21 and 0x7E for the sets with two of them.
fn read(set: Set, code: &[u8]) -> Option<char> {
    let whole = |high: u32| code.iter().fold(0, |n, b| n << 8 | u32::from(*b)) | high;
    let pair = code.last().map(|last| (code[0] | 0x80, last | 0x80));
    match set {
        Set::Ascii => Some(code[0].into()),
        Set::Roman => char::from_u32(jis_tables::x0201_decode(code[0])?),
        Set::Katakana => (0x21..0x60)
            .contains(&code[0])
            .then(|| char::from_u32(0xFF40 + u32::from(code[0])))?,
        Set::Jis0208 => pair.and_then(|(a, b)| char::from_u32(jis_tables::x0208_decode(a, b)?)),
        Set::Jis0212 => pair.and_then(|(a, b)| char::from_u32(jis_tables::x0212_decode(a, b)?)),
        Set::Jis0213 | Set::Jis0213New => multi::char_of("euc-jisx0213", whole(0x8080)),
        Set::Jis0213Two => multi::char_of("euc-jisx0213", whole(0x8F_8080)),
        Set::Gb2312 => wide::char_of("gb2312", whole(0x8080) as u16),
        Set::Ksc5601 => wide::char_of("euc-kr", whole(0x8080) as u16),
        Set::IsoIr165 => multi::char_of("iso-ir-165", whole(0)),
        Set::Cns(1) => multi::char_of("euc-tw", whole(0x8080)),
        Set::Cns(plane) => {
            let plane = u32::from(plane) << 16;
            multi::char_of("euc-tw", whole(0x8EA0_8080 | plane))
        }
        Set::Latin1 => Some(char::from(code[0] | 0x80)),
        Set::Greek => greek(code[0] | 0x80),
    }
}

fn greek(byte: u8) -> Option<char> {
    if byte < 0xA0 {
        return Some(byte.into());
    }
    let high = charset::high("iso-8859-7")?;
    char::from_u32(high[usize::from(byte - 0x80)].into()).filter(|c| *c != '\0')
}

/// The codes of the characters in a set with two bytes, and in the small ones that aren't Unicode's order.
fn write(set: Set, c: char) -> Option<Vec<u8>> {
    let two = |code: u32| Some(vec![(code >> 8) as u8 & 0x7F, code as u8 & 0x7F]);
    match set {
        Set::Ascii => c.is_ascii().then(|| vec![c as u8]),
        Set::Roman => match c {
            '\u{a5}' => Some(vec![b'\\']),
            '\u{203e}' => Some(vec![b'~']),
            '\\' | '~' => None,
            _ => c.is_ascii_graphic().then(|| vec![c as u8]),
        },
        Set::Katakana => ('\u{ff61}'..='\u{ff9f}')
            .contains(&c)
            .then(|| vec![(u32::from(c) - 0xFF40) as u8]),
        Set::Latin1 => ('\u{80}'..='\u{ff}')
            .contains(&c)
            .then(|| vec![c as u8 & 0x7F]),
        Set::Jis0213 | Set::Jis0213New | Set::Jis0213Two => {
            let code = multi::code_of("euc-jisx0213", c).filter(|code| *code > 0xFF)?;
            let second = code > 0xFFFF;
            // Half width katakana have codes there too.
            let kana = code >> 8 == 0x8E;
            // These came with the edition of 2004.
            let new = NEW_IN_2004.contains(&c) && set == Set::Jis0213;
            (second == (set == Set::Jis0213Two) && !kana && !new)
                .then(|| two(code))
                .flatten()
        }
        Set::Gb2312 => two(wide::code_of("gb2312", c)?.into()),
        Set::Ksc5601 => {
            let code = wide::code_of("euc-kr", c).filter(|code| *code > 0xFF)?;
            // EUC-KR has a second won sign.
            two(code.into()).filter(|code| read(set, code) == Some(c))
        }
        Set::IsoIr165 => two(multi::code_of("iso-ir-165", c).filter(|code| *code > 0xFF)?),
        Set::Cns(plane) => {
            let code = multi::code_of("euc-tw", c).filter(|code| *code > 0xFF)?;
            let found = if code > 0xFFFF { code >> 16 & 0x0F } else { 1 };
            // The planes after the seventh have no escape sequence.
            (found == plane.into() && code >> 20 & 0xF != 0xB)
                .then(|| two(code))
                .flatten()
        }
        Set::Jis0208 | Set::Jis0212 | Set::Greek => {
            static MADE: OnceLock<HashMap<(Set, char), Vec<u8>>> = OnceLock::new();
            MADE.get_or_init(turned_around).get(&(set, c)).cloned()
        }
    }
}

/// Characters that JIS X 0213 only has since its edition of 2004.
const NEW_IN_2004: [char; 10] = [
    '\u{4ff1}',
    '\u{525d}',
    '\u{541e}',
    '\u{5653}',
    '\u{59f8}',
    '\u{5c5b}',
    '\u{5e77}',
    '\u{7626}',
    '\u{7e6b}',
    '\u{20b9f}',
];

/// The sets that only have a table for reading.
fn turned_around() -> HashMap<(Set, char), Vec<u8>> {
    let mut codes = HashMap::new();
    for a in 0x21..0x7F {
        for b in 0x21..0x7F {
            for set in [Set::Jis0208, Set::Jis0212] {
                if let Some(c) = read(set, &[a, b]) {
                    codes.insert((set, c), vec![a, b]);
                }
            }
        }
    }
    for byte in 0x20..0x80 {
        if let Some(c) = read(Set::Greek, &[byte]) {
            codes.insert((Set::Greek, c), vec![byte]);
        }
    }
    codes
}

/// What the last escape sequences and shifts said.
#[derive(Clone, Copy)]
struct State {
    plain: Set,
    shift: Option<Set>,
    single2: Option<Set>,
    single3: Option<Set>,
    /// Where the last character came from, for the charsets with shifts.
    last: Road,
}

impl State {
    fn new() -> Self {
        State {
            plain: Set::Ascii,
            shift: None,
            single2: None,
            single3: None,
            last: Road::Plain,
        }
    }

    fn name(&mut self, set: Set, road: Road) {
        match road {
            Road::Plain => self.plain = set,
            Road::Shift => self.shift = Some(set),
            Road::Single2 => self.single2 = Some(set),
            Road::Single3 => self.single3 = Some(set),
        }
    }

    fn at(&self, road: Road) -> Option<Set> {
        match road {
            Road::Plain => Some(self.plain),
            Road::Shift => self.shift,
            Road::Single2 => self.single2,
            Road::Single3 => self.single3,
        }
    }
}

/// Convert `bytes` to UTF-8. The number is where the first bytes without a character stand, if there are any; the
/// text ends before them. A character that is cut off at the end is left out.
pub(crate) fn decode(kind: Kind, bytes: &[u8]) -> (Vec<u8>, Option<usize>) {
    let mut out = String::with_capacity(bytes.len());
    let mut state = State::new();
    match kind {
        Kind::Korean => state.shift = Some(Set::Ksc5601),
        Kind::Chinese => state.shift = Some(Set::Gb2312),
        _ => {}
    }
    if !kind.is_japanese() {
        state.single2 = Some(Set::Cns(2));
    }
    // The original only looks at the named set when it meets the shift, although it writes a new name after it.
    let mut inside = None;
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        let rest = &bytes[i..];
        if byte == ESC {
            let named = kind
                .sets()
                .iter()
                .find(|(_, name, _)| rest[1..].starts_with(name));
            if let Some(&(set, name, road)) = named {
                state.name(set, road);
                i += 1 + name.len();
                continue;
            }
            let single = match rest.get(1) {
                Some(b'N') if kind != Kind::Korean => Some(state.single2),
                Some(b'O') if kind == Kind::ChineseExtended => Some(state.single3),
                _ => None,
            };
            if let Some(single) = single.filter(|_| kind != Kind::Japanese3) {
                let len = if kind.is_japanese() { 1 } else { 2 };
                let Some(code) = rest.get(2..2 + len) else {
                    break;
                };
                let right = kind.is_japanese() || code.iter().all(|b| (0x21..0x7F).contains(b));
                match single.filter(|_| right).and_then(|set| read(set, code)) {
                    Some(c) => out.push(c),
                    None => return (out.into_bytes(), Some(i)),
                }
                i += 2 + len;
                continue;
            }
        }
        if !kind.is_japanese() && matches!(byte, SHIFT_OUT | SHIFT_IN) {
            (state.last, inside) = if byte == SHIFT_OUT {
                (Road::Shift, state.shift)
            } else {
                (Road::Plain, None)
            };
            i += 1;
            continue;
        }
        let set = match state.last {
            Road::Shift => inside,
            _ => Some(state.plain),
        };
        // Blanks and control characters stand for themselves, but not after a shift.
        let itself = (byte < 0x21 || byte == 0x7F) && state.last == Road::Plain;
        let (set, len) = match set {
            _ if itself => (Set::Ascii, 1),
            Some(set @ (Set::Ascii | Set::Roman | Set::Katakana)) => (set, 1),
            Some(set) => (set, 2),
            None => return (out.into_bytes(), Some(i)),
        };
        let Some(code) = rest.get(..len) else {
            break;
        };
        let right = itself || code.iter().all(|b| (0x21..0x7F).contains(b));
        if let Some(c) = read(set, code).filter(|_| right) {
            out.push(c);
        } else if let Some(two) = pair_with(set, code).filter(|_| right) {
            out.push_str(two);
        } else {
            return (out.into_bytes(), Some(i));
        }
        i += len;
    }
    (out.into_bytes(), None)
}

/// The two characters of JIS X 0213 with this one code.
fn pair_with(set: Set, code: &[u8]) -> Option<&'static str> {
    if !matches!(set, Set::Jis0213 | Set::Jis0213New) {
        return None;
    }
    let code = u32::from(code[0]) << 8 | u32::from(code[1]) | 0x8080;
    let pairs = multi::pairs("euc-jisx0213");
    Some(pairs.iter().find(|pair| pair.1 == code)?.0)
}

/// Writes characters one after the other.
struct Writer {
    kind: Kind,
    state: State,
    /// A character that may have one code with the next one.
    waiting: Option<char>,
    out: Vec<u8>,
}

impl Writer {
    fn escape(&mut self, name: &[u8]) {
        self.out.push(ESC);
        self.out.extend(name);
    }

    /// Append a character. `false` when the charset lacks it.
    fn push(&mut self, c: char) -> bool {
        if self.kind == Kind::Japanese3 {
            let pairs = multi::pairs("euc-jisx0213");
            if let Some(first) = self.waiting.take() {
                if let Some((_, code)) = pairs.iter().find(|p| p.0.chars().eq([first, c])) {
                    let code = [(code >> 8) as u8 & 0x7F, *code as u8 & 0x7F];
                    if !matches!(self.state.plain, Set::Jis0213 | Set::Jis0213New) {
                        self.escape(b"$(O");
                        self.state.plain = Set::Jis0213;
                    }
                    self.out.extend(code);
                    return true;
                }
                self.write(first);
            }
            if pairs.iter().any(|(two, _)| two.starts_with(c)) {
                self.waiting = Some(c);
                return true;
            }
        }
        self.write(c)
    }

    fn write(&mut self, c: char) -> bool {
        if c.is_ascii() && !self.kind.is_japanese() {
            if self.state.last != Road::Plain {
                self.out.push(SHIFT_IN);
            }
            self.out.push(c as u8);
            self.state.last = Road::Plain;
            if c == '\n' && self.kind != Kind::Korean {
                self.state = State::new();
            }
            return true;
        }
        let Some((set, name, road, code)) = self.find(c) else {
            return false;
        };
        let named = self.state.at(road) == Some(set);
        if !named {
            self.escape(name);
            self.state.name(set, road);
        }
        // The original forgets that a single character ends by itself: it writes the next one without another ESC, and
        // no shift before a set that needs one.
        let from = self.state.last;
        let same = from == road && named;
        match road {
            Road::Single2 if !same || self.kind.is_japanese() => self.out.extend([ESC, b'N']),
            Road::Single3 if !same => self.out.extend([ESC, b'O']),
            Road::Shift if from == Road::Plain => self.out.push(SHIFT_OUT),
            _ => {}
        }
        if !self.kind.is_japanese() {
            self.state.last = road;
        }
        self.out.extend(code);
        if c == '\n' && self.kind.is_japanese() {
            self.state = State::new();
        }
        true
    }

    /// The set for a character: one that is in use if it has the character, or else the first one.
    fn find(&self, c: char) -> Option<(Set, &'static [u8], Road, Vec<u8>)> {
        let sets = self.kind.sets().iter();
        let ways = sets.filter_map(|&(set, name, road)| Some((set, name, road, write(set, c)?)));
        let ways: Vec<_> = ways.collect();
        let used = |road: Road| {
            let named = self.state.at(road);
            ways.iter()
                .find(|way| way.2 == road && named == Some(way.0))
        };
        let of = |set: Set| ways.iter().find(|way| way.0 == set);
        // Being in use doesn't count for the sets of single characters.
        let mut found =
            used(self.state.last).filter(|way| matches!(way.2, Road::Plain | Road::Shift));
        if self.kind.is_japanese() {
            found = found.or_else(|| used(Road::Single2));
        } else if match self.state.shift {
            Some(Set::Cns(_)) => true,
            Some(Set::IsoIr165) => of(Set::IsoIr165).is_some(),
            _ => false,
        } {
            // After a set other than GB 2312, the Taiwanese ones come before it.
            found = found
                .or_else(|| of(Set::Cns(1)))
                .or_else(|| of(Set::Cns(2)));
        }
        found.or(ways.first()).cloned()
    }
}

/// Convert finished output; a character that the charset lacks becomes a reference. The original never asks its iconv to
/// finish: a last character that waits for the next one is lost, and so is the last escape sequence.
pub(crate) fn transcode(kind: Kind, text: &str) -> Vec<u8> {
    // The name of the set comes with the first character.
    if text.is_empty() {
        return Vec::new();
    }
    let mut writer = Writer {
        kind,
        state: State::new(),
        waiting: None,
        out: Vec::new(),
    };
    if kind == Kind::Korean {
        writer.escape(b"$)C");
        writer.state.shift = Some(Set::Ksc5601);
    }
    for c in text.chars() {
        if !writer.push(c) {
            let mut reference = Vec::new();
            push_charref(&mut reference, c.into());
            for byte in reference {
                writer.push(byte.into());
            }
        }
    }
    writer.out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(kind: Kind, bytes: &[u8]) -> (String, Option<usize>) {
        let (text, end) = decode(kind, bytes);
        (String::from_utf8(text).unwrap(), end)
    }

    #[test]
    fn names() {
        assert_eq!(
            by_name("ISO-2022-KR"),
            Some(Encoding::Escaped(Kind::Korean))
        );
        assert_eq!(
            by_name("iso2022cnext"),
            Some(Encoding::Escaped(Kind::ChineseExtended))
        );
        assert_eq!(by_name("iso-2022-jp-1"), None);
    }

    #[test]
    fn korean_starts_with_the_name_of_its_set() {
        assert_eq!(
            transcode(Kind::Korean, "a\u{ac00}b"),
            b"\x1b$)Ca\x0e0!\x0fb"
        );
        // EUC-KR writes this one like the full width sign.
        assert_eq!(transcode(Kind::Korean, "\u{20a9}"), b"\x1b$)C&#8361;");
        assert_eq!(
            text(Kind::Korean, b"\x0e0!\x0fx"),
            ("\u{ac00}x".into(), None)
        );
        // Not even a line break may stand between the shifts.
        assert_eq!(
            text(Kind::Korean, b"\x0e0!\n!"),
            ("\u{ac00}".into(), Some(3))
        );
    }

    #[test]
    fn chinese_names_its_sets_in_each_line() {
        let line = b"\x1b$)A\x0e0!\x0f\n";
        assert_eq!(
            transcode(Kind::Chinese, "\u{554a}\n\u{554a}\n"),
            [&line[..], line].concat()
        );
        // A single character counts as a shift, and the next one of its set follows without ESC.
        assert_eq!(
            transcode(Kind::Chinese, "\u{4e42}\u{4e42}\u{554a}x"),
            b"\x1b$*H\x1bN!!!!\x1b$)A0!\x0fx"
        );
    }

    #[test]
    fn after_a_taiwanese_set_the_taiwanese_ones_come_first() {
        // The second character is in both sets.
        assert_eq!(transcode(Kind::Chinese, "\u{4e00}"), b"\x1b$)A\x0eR;");
        assert_eq!(
            transcode(Kind::Chinese, "\u{58f9}\u{9019}\u{4e00}"),
            b"\x1b$)A\x0eR<\x1b$)G]UD!"
        );
    }

    #[test]
    fn a_new_name_counts_after_the_next_shift() {
        let bytes = b"\x1b$)A\x0e0!\x1b$)GD!\x0eD!\x0f";
        assert_eq!(
            text(Kind::Chinese, bytes),
            ("\u{554a}\u{6479}\u{4e00}".into(), None)
        );
        // Only the longer form has no set at the start.
        assert_eq!(text(Kind::Chinese, b"\x0e0!"), ("\u{554a}".into(), None));
        assert_eq!(
            text(Kind::ChineseExtended, b"\x0e0!"),
            (String::new(), Some(1))
        );
        assert_eq!(
            text(Kind::ChineseExtended, b"\x1b$+I\x1bO0!"),
            ("\u{54f0}".into(), None)
        );
    }

    #[test]
    fn japanese_with_the_sets_of_its_neighbours() {
        assert_eq!(
            transcode(Kind::Japanese2, "\u{4e9c}\u{ad}\u{ac00}a"),
            b"\x1b$B0!\x1b.A\x1bN-\x1b$(C0!\x1b(Ba"
        );
        assert_eq!(
            text(Kind::Japanese2, b"\x1b.F\x1bNa\x1b$A0!\x1b(Bx"),
            ("\u{3b1}\u{554a}x".into(), None)
        );
        assert_eq!(text(Kind::Japanese2, b"\x1bNi"), (String::new(), Some(0)));
    }

    #[test]
    fn japanese_with_jis_x_0213() {
        assert_eq!(
            transcode(Kind::Japanese3, "\u{304b}\u{309a}\n"),
            b"\x1b$(O$w\x1b(B\n"
        );
        assert_eq!(
            transcode(Kind::Japanese3, "\u{4ff1}\u{20089}\n"),
            b"\x1b$(Q.!\x1b$(P!!\x1b(B\n"
        );
        assert_eq!(
            text(Kind::Japanese3, b"\x1b$(O$w\x1b(I1\x1b(B"),
            ("\u{304b}\u{309a}\u{ff71}".into(), None)
        );
    }
}
