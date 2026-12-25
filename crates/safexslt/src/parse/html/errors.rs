//! What libxml2 reports about HTML that is not well-formed. No such mistake stops the reader, so
//! these are messages only.

use super::builder::HtmlCtx;
use super::encoding::meta_complaint;
use super::{no_char, no_char_at, no_char_bytes, no_char_length};
use crate::runtime::{BareLine, BareSink, ParserError, current_bare_sink, parser_warning_context};

/// libxml2 reports this many errors of one document (error.c:21).
pub(super) const MAX_REPORTS: usize = 100;

/// libxml2's numbers of the errors (`xmlParserErrors`, xmlerror.h).
pub(super) mod code {
    pub const INTERNAL_ERROR: i32 = 1;
    pub const NO_MEMORY: i32 = 2;
    pub const DOCUMENT_EMPTY: i32 = 4;
    pub const INVALID_HEX_CHARREF: i32 = 6;
    pub const INVALID_DEC_CHARREF: i32 = 7;
    pub const INVALID_CHARREF: i32 = 8;
    pub const INVALID_CHAR: i32 = 9;
    pub const ENTITYREF_SEMICOL_MISSING: i32 = 23;
    pub const UNSUPPORTED_ENCODING: i32 = 32;
    pub const ATTRIBUTE_NOT_FINISHED: i32 = 40;
    pub const ATTRIBUTE_WITHOUT_VALUE: i32 = 41;
    pub const ATTRIBUTE_REDEFINED: i32 = 42;
    pub const LITERAL_NOT_STARTED: i32 = 43;
    pub const LITERAL_NOT_FINISHED: i32 = 44;
    pub const COMMENT_NOT_FINISHED: i32 = 45;
    pub const PI_NOT_STARTED: i32 = 46;
    pub const PI_NOT_FINISHED: i32 = 47;
    pub const DOCTYPE_NOT_FINISHED: i32 = 61;
    pub const SPACE_REQUIRED: i32 = 65;
    pub const NAME_REQUIRED: i32 = 68;
    pub const URI_REQUIRED: i32 = 70;
    pub const PUBID_REQUIRED: i32 = 71;
    pub const GT_REQUIRED: i32 = 73;
    pub const LTSLASH_REQUIRED: i32 = 74;
    pub const TAG_NAME_MISMATCH: i32 = 76;
    pub const INVALID_ENCODING: i32 = 81;
    pub const COMMENT_ABRUPTLY_ENDED: i32 = 112;
    pub const ID_REDEFINED: i32 = 513;
    pub const ENCODER: i32 = 1544;
    pub const CONVERSION_FAILED: i32 = 6003;
    pub const XMLID_VALUE: i32 = 539;
    pub const STRUCTURE_ERROR: i32 = 800;
    pub const UNKNOWN_TAG: i32 = 801;
    pub const INCORRECTLY_OPENED_COMMENT: i32 = 802;
}

/// One error, before its line is looked up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HtmlError {
    /// libxml2's number.
    pub code: i32,
    /// Where the cursor was, as an offset in the decoded text.
    pub pos: usize,
    /// The message without its line end.
    pub message: String,
    /// The names in it.
    pub names: [Option<String>; 2],
    /// The number in it.
    pub number: u32,
    /// Which part of libxml2 reports it.
    pub origin: Origin,
    /// Set when the encoding had changed at `pos` already: how many bytes of the character there
    /// had been read.
    pub behind: Option<usize>,
}

/// The part of libxml2 that reports an error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// The HTML parser.
    Html,
    /// The parser that HTML and XML have in common.
    Common,
    /// The checks of ids, about an element or not.
    Validity(Option<String>),
    /// The conversion of the input, which knows no place.
    Converter,
    /// The reading of the input, which doesn't either.
    Reader,
}

/// How the text of an [`HtmlCtx`] came from the bytes of the input. libxml2 converts the bytes
/// while it reads and shows them in its messages as they were at that moment.
#[derive(Debug, Clone, Default)]
pub struct Source {
    /// Where bytes and text start to differ, and the bytes from there on.
    raw: Option<(usize, Vec<u8>)>,
    /// Where the bytes were converted. With `None` the ones in `raw` never were.
    converted: Option<usize>,
    /// Where libxml2 dropped the text it had read from its buffer. Errors behind such a place
    /// don't show it any more.
    pub(super) dropped: Vec<usize>,
    /// Whether the input started with the byte order mark of UTF-8, which stays in the buffer.
    pub(super) marked: bool,
    /// Whether the first error was found before anything was read.
    pub(super) early: bool,
    /// Up to here every character of the text stands for one byte.
    pub(super) latin1_until: usize,
    /// The first bytes that are no UTF-8, until they are read. From there on the text is Latin-1.
    pub(super) not_utf8: Option<(usize, Vec<u8>)>,
    /// The character here is read again from its second byte: a name that started with it was none.
    pub(super) half: Option<usize>,
    /// Where reading a character converts the rest of the input.
    pub(super) flow_at: Option<usize>,
    /// The same for the next character that is not ASCII, wherever it is: the common parser has
    /// stepped over a wrong byte and says that the encoding is not known (parserInternals.c:643).
    pub(super) flow_open: bool,
    /// The common parser has stepped over a marked byte, after which it takes every byte for a
    /// character until the HTML parser reads one that is not ASCII.
    pub(super) unchecked: bool,
}

impl Source {
    /// What the scanners of names and attribute values have to know.
    pub(super) fn turns(&self) -> Turns {
        Turns {
            flow: self.flow_at,
            not_utf8: self.not_utf8.as_ref().map(|(at, _)| *at),
        }
    }
}

/// Places where reading a character changes the encoding.
#[derive(Debug, Clone, Copy, Default)]
pub struct Turns {
    /// The first byte over 0x7F of an input without a known encoding.
    pub flow: Option<usize>,
    /// The first bytes that are no UTF-8 in an input that should be UTF-8.
    pub not_utf8: Option<usize>,
}

/// What the scanner of a name did at the first bytes that are no UTF-8.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turned {
    /// It didn't get there.
    No,
    /// It read them, and then the character they became.
    Whole,
    /// It read them and the first byte of what they became, and stopped in front of the second.
    Half,
}

impl Turned {
    /// The complaints about it, for [`HtmlCtx::record_scan`].
    pub(super) fn errors(self, turns: Turns) -> Vec<HtmlError> {
        let at = turns.not_utf8.unwrap_or(0);
        match self {
            Turned::No => Vec::new(),
            Turned::Whole => vec![HtmlError::turned(at, false)],
            Turned::Half => [false, true, true]
                .map(|half| HtmlError::turned(at, half))
                .to_vec(),
        }
    }
}

/// The code of an error that [`HtmlCtx::record_scan`] fills in: the bytes at its place are no UTF-8.
const TURNED: i32 = -1;

/// The same for a byte that is no UTF-8 although a converter gave it ([`crate::serialize::raw_marker`]).
const MARKED: i32 = -2;

/// The complaints about such bytes for a scanner that read the characters of `s` from `pos` to `end`, and
/// the one at `end`.
pub(super) fn marked(s: &str, pos: usize, end: usize) -> Vec<HtmlError> {
    let read = s
        .get(pos..)
        .unwrap_or_default()
        .char_indices()
        .map(|(at, c)| (pos + at, c));
    let read = read.take_while(|(at, _)| *at <= end);
    let marks = read.filter(|(_, c)| *c == crate::serialize::MARKER_PREFIX);
    let mut errors: Vec<_> = marks
        .map(|(at, _)| HtmlError::new(MARKED, at, ""))
        .collect();
    // The character behind the name may be none that XML knows.
    let last = s
        .get(end..)
        .unwrap_or_default()
        .chars()
        .next()
        .map_or(0, u32::from);
    let wrong = no_char_at(s, end).or((last > 0x7F && !super::is_char(last)).then_some(last));
    if let Some(char) = wrong {
        let message = format!("Char 0x{char:X} out of allowed range");
        let mut error = HtmlError::new(code::INVALID_CHAR, end, message);
        error.number = char;
        errors.push(error);
    }
    errors
}

impl HtmlError {
    /// The place where the bytes are no UTF-8, read for the first time or from the second byte on.
    pub(super) fn turned(pos: usize, half: bool) -> HtmlError {
        let mut error = HtmlError::new(TURNED, pos, "");
        error.behind = half.then_some(1);
        error
    }

    /// An error whose message has nothing filled in.
    pub(super) fn new(code: i32, pos: usize, message: impl Into<String>) -> HtmlError {
        HtmlError {
            code,
            pos,
            message: message.into(),
            names: [None, None],
            number: 0,
            origin: Origin::Html,
            behind: None,
        }
    }

    /// Report an error that has no place.
    fn report_bare(&self, head: &str, level: i32, sink: Option<&BareSink>) {
        let Some(sink) = sink else {
            crate::stderr::line(format_args!("{head} : {}", self.message));
            return;
        };
        let end = if level == 3 { "\n" } else { "" };
        sink(BareLine::Parser(&ParserError {
            head: head.to_owned(),
            level,
            code: self.code,
            file: None,
            line: 0,
            column: 0,
            message: format!("{}{end}", self.message),
            names: [self.names[0].clone(), None, None],
            number: 0,
            context: Vec::new(),
        }));
    }
}

impl HtmlCtx {
    /// Record an error at the cursor (`htmlParseErr`, HTMLparser.c:97).
    pub(super) fn error(&mut self, code: i32, message: impl Into<String>) {
        self.record(HtmlError::new(code, self.pos, message));
    }

    /// The same for a message that shows a name.
    pub(super) fn error_named(&mut self, code: i32, message: String, name: &str) {
        let mut error = HtmlError::new(code, self.pos, message);
        error.names[0] = Some(name.to_owned());
        self.record(error);
    }

    /// The same for a message that ends in the number of a character (`htmlParseErrInt`, :124).
    pub(super) fn error_char(&mut self, message: &str, char: u32) {
        let message = format!("{message} 0x{char:X}");
        let mut error = HtmlError::new(code::INVALID_CHAR, self.pos, message);
        error.number = char;
        self.record(error);
    }

    /// The same for an id that is wrong.
    pub(super) fn error_id(&mut self, code: i32, message: String, id: &str, element: Option<&str>) {
        let mut error = HtmlError::new(code, self.pos, message);
        error.names[0] = Some(id.to_owned());
        error.origin = Origin::Validity(element.map(str::to_owned));
        self.record(error);
    }

    /// Report an error after which nothing more is read or said.
    pub(super) fn stop(&mut self, code: i32, message: &str) {
        let mut error = HtmlError::new(code, self.pos, message);
        error.origin = Origin::Common;
        self.record(error);
        self.halted = true;
    }

    /// Keep one error.
    pub(super) fn record(&mut self, error: HtmlError) {
        if self.halted {
            return;
        }
        self.fatal = true;
        if self.errors.len() < MAX_REPORTS {
            let mut error = error;
            if self.source.half == Some(error.pos) {
                error.behind = Some(1);
            }
            self.errors.push(error);
        }
    }

    /// Put an error that was noticed after the parse in its place.
    pub(super) fn insert_error(&mut self, error: HtmlError) {
        self.fatal = true;
        let at = self.errors.partition_point(|e| e.pos <= error.pos);
        self.errors.insert(at, error);
        self.errors.truncate(MAX_REPORTS);
    }

    /// Keep the bytes of the input for the messages. `latin1` says that the text before the place
    /// where it was `converted` is Latin-1.
    pub(super) fn keep_bytes(&mut self, body: &[u8], latin1: bool, converted: Option<usize>) {
        let end = converted.unwrap_or(self.input.len()).min(self.input.len());
        let mut first = end;
        let mut byte = end;
        if latin1 {
            first = self.input[..end].find(|c| c > '\x7f').unwrap_or(end);
            byte = first;
        }
        self.source.raw = Some((first, body.get(byte..).unwrap_or(&[]).to_vec()));
        self.source.converted = converted;
        self.source.dropped.extend(converted);
    }

    /// The bytes at `pos` of the text are no UTF-8: `rest` is the input from there.
    pub(super) fn expect_not_utf8(&mut self, pos: usize, rest: Vec<u8>) {
        if safexslt_xpath::mode::fixed() {
            // The text has a replacement there already, so nothing changes when it is read.
            let mut error = not_utf8(pos, &rest, true);
            error.code = code::INVALID_ENCODING;
            self.record(error);
        } else {
            self.source.not_utf8 = Some((pos, rest));
        }
    }

    /// Report the bytes that are no UTF-8 when a character is read there (HTMLparser.c:535-571).
    /// The rest becomes Latin-1, but libxml2 goes on with the first of the two bytes that the
    /// character has now, so it finds the second one wrong as well.
    pub(super) fn read_not_utf8(&mut self) {
        if let Some(pos) = self.turn_to_latin1() {
            self.complain_about_half(pos);
        }
    }

    /// The first part of [`Self::read_not_utf8`]. Answers where it was.
    fn turn_to_latin1(&mut self) -> Option<usize> {
        let (pos, rest) = self.source.not_utf8.take()?;
        let mut error = not_utf8(pos, &rest, true);
        error.code = code::INVALID_ENCODING;
        self.source.raw = Some((pos, rest));
        self.source.converted = Some(pos);
        self.source.dropped.push(pos);
        self.record(error);
        Some(pos)
    }

    /// The byte marked at `pos` is no UTF-8.
    pub(super) fn complain_about_mark(&mut self, pos: usize, origin: Origin) {
        // Four bytes are shown, each of them marked perhaps.
        let shown: String = self.input[pos..].chars().take(8).collect();
        let mut rest = shown.into_bytes();
        crate::serialize::collapse_raw_markers(&mut rest);
        let common = origin == Origin::Common;
        let mut error = not_utf8(pos, &rest, !common || rest.len() >= 4);
        if !common {
            error.code = code::INVALID_ENCODING;
        }
        error.origin = origin;
        self.source.unchecked = common;
        self.record(error);
    }

    /// The second byte of the character at `pos` is no start of one.
    pub(super) fn complain_about_half(&mut self, pos: usize) {
        let rest = self.input.as_bytes().get(pos + 1..).unwrap_or_default();
        let mut error = not_utf8(pos, rest, true);
        error.code = code::INVALID_ENCODING;
        error.behind = Some(1);
        self.record(error);
    }

    /// Step over one byte that is only skipped (`xmlNextChar`, parserInternals.c:523). Bytes that
    /// are no UTF-8 are an error of the common parser there, after which no text is kept.
    pub(super) fn skip_byte(&mut self) {
        if !self.look() {
            return;
        }
        let here = self.pos;
        if self.source.half == Some(here) {
            let rest = &self.input.as_bytes()[here + 1..];
            let mut error = not_utf8(here, rest, rest.len() >= 4);
            error.origin = Origin::Common;
            self.record(error);
            self.disable_sax = true;
            self.source.half = None;
            self.pos += 2;
            return;
        }
        if let Some((_, rest)) = self.source.not_utf8.take_if(|(at, _)| *at == here) {
            let mut error = not_utf8(here, &rest, rest.len() >= 4);
            error.origin = Origin::Common;
            self.record(error);
            self.disable_sax = true;
            self.source.raw = Some((here, rest));
            self.source.converted = None;
            self.source.flow_at = None;
            self.source.flow_open = true;
            self.source.latin1_until = usize::MAX;
        }
        if self.cursor_is_marker_prefix() {
            if let Some(char) = no_char_at(&self.input, here) {
                let message = format!("Char 0x{char:X} out of allowed range");
                let mut error =
                    HtmlError::new(code::INVALID_CHAR, here + no_char_length(char), message);
                error.number = char;
                error.origin = Origin::Common;
                self.record(error);
            } else if self.input[here..].starts_with(crate::serialize::MARKER_PREFIX)
                && !std::mem::replace(&mut self.source.unchecked, true)
            {
                self.complain_about_mark(here, Origin::Common);
            }
            self.disable_sax = true;
        }
        self.pos += 1;
    }

    /// Where the encoding changes, for a scanner that starts at the cursor.
    pub(super) fn turns(&mut self) -> Turns {
        if self.source.flow_open {
            let rest = &self.input[self.pos..];
            let next = rest.find(|c| c > '\x7f');
            self.source.flow_at = next.map(|at| self.pos + at);
        }
        self.source.turns()
    }

    /// Record the errors of a scanner that read up to `end`.
    pub(super) fn record_scan(&mut self, errors: Vec<HtmlError>, end: usize) {
        for error in errors {
            self.passed(error.pos);
            match error.behind {
                _ if error.code == MARKED => self.complain_about_mark(error.pos, Origin::Html),
                _ if error.code != TURNED => self.record(error),
                None => _ = self.turn_to_latin1(),
                Some(_) => self.complain_about_half(error.pos),
            }
        }
        self.passed(end);
    }

    /// The character at `pos` has been read, which converts the rest if that was still to happen.
    pub(super) fn close_flow(&mut self, pos: usize) {
        if std::mem::take(&mut self.source.flow_open) {
            self.source.converted = Some(pos);
            self.source.dropped.push(pos);
            self.source.latin1_until = pos;
        }
    }

    fn passed(&mut self, pos: usize) {
        if let Some(at) = self.source.flow_at.filter(|at| *at < pos) {
            self.close_flow(at);
        }
        if self
            .source
            .not_utf8
            .as_ref()
            .is_some_and(|(at, _)| *at < pos)
        {
            self.read_not_utf8();
        }
    }

    /// A `<meta>` at `pos` names another encoding while there is one already: libxml2 changes
    /// nothing, but complains about an unknown name and drops what it has read.
    pub(super) fn meta_too_late(&mut self, pos: usize, name: &str) {
        if let Some((code, message)) = meta_complaint(name, true) {
            self.insert_error(HtmlError::new(code, pos, message));
        }
        self.source.dropped.push(pos);
    }

    /// Print the errors, or give them to this thread's sink. `file` is the name of the input.
    pub(super) fn report_errors(&self, file: Option<&str>) {
        let (mut line, mut counted) = (1, 0);
        let sink = current_bare_sink();
        for error in &self.errors {
            if let Some((head, level)) = match error.origin {
                Origin::Converter => Some(("encoding error", 3)),
                Origin::Reader => Some(("I/O error", 2)),
                _ => None,
            } {
                error.report_bare(head, level, sink.as_ref());
                continue;
            }
            // The places never go back.
            let mut pos = error.pos.clamp(counted, self.input.len());
            while !self.input.is_char_boundary(pos) {
                pos -= 1;
            }
            line += self.input[counted..pos].matches('\n').count();
            counted = pos;
            let line = i32::try_from(line).unwrap_or(i32::MAX);
            let mut message = error.message.clone();
            if let (Origin::Common, Some(bytes)) = (&error.origin, &error.names[0]) {
                message = format!("{message}\n{}", bytes.trim_end());
            }
            let (source, caret) = match self.source.early && std::ptr::eq(error, &self.errors[0]) {
                true => (String::new(), "^".to_owned()),
                false => self.source_line(pos, error.behind),
            };
            let (head, level) = match &error.origin {
                Origin::Common | Origin::Converter | Origin::Reader => {
                    ("parser error".to_owned(), 3)
                }
                Origin::Html => ("HTML parser error".to_owned(), 2),
                Origin::Validity(None) => ("validity error".to_owned(), 2),
                Origin::Validity(Some(name)) => (format!("element {name}: validity error"), 2),
            };
            let Some(sink) = &sink else {
                // error.c:276-285: only the common parser says that the text has no name.
                let place = match file {
                    Some(file) => format!("{file}:{line}: "),
                    None if error.origin == Origin::Common => format!("Entity: line {line}: "),
                    None => String::new(),
                };
                crate::stderr::line(format_args!("{place}{head} : {message}"));
                crate::stderr::line(format_args!("{source}"));
                crate::stderr::line(format_args!("{caret}"));
                continue;
            };
            let line_start = self.input[..pos].rfind('\n').map_or(0, |at| at + 1);
            let column = 1 + self.input[line_start..pos].chars().count();
            let [name, other] = error.names.clone();
            sink(BareLine::Parser(&ParserError {
                head,
                level,
                code: error.code,
                file: file.map(str::to_owned),
                line,
                column: i32::try_from(column).unwrap_or(i32::MAX),
                message: format!("{message}\n"),
                names: [name, other, None],
                number: i32::try_from(error.number).unwrap_or(i32::MAX),
                context: vec![source, caret],
            }));
        }
    }

    /// The source line around `pos` and the row with the caret.
    fn source_line(&self, pos: usize, behind: Option<usize>) -> (String, String) {
        let source = &self.source;
        let passed = |at: &&usize| **at < pos || (behind.is_some() && **at == pos);
        let from = source.dropped.iter().filter(passed).max();
        let from = from.copied().unwrap_or(0);
        // Bytes that are no text yet, and how many of them are in front of the cursor.
        let raw = source.raw.as_ref().filter(|_| {
            behind.is_none() && source.converted.is_none_or(|converted| pos <= converted)
        });
        let raw = raw.map(|(first, bytes)| {
            let read = self.input.get(*first..pos).unwrap_or("").chars().count();
            (*first, bytes.split_at(read.min(bytes.len())))
        });
        let (mut head, mut tail) = (self.input[from..pos].to_owned(), String::new());
        match raw {
            Some((first, (read, rest))) => {
                if first < pos {
                    head = self.input[from.min(first)..first].to_owned();
                    head.push_str(&shown(read));
                } else {
                    tail.extend(self.input[pos..first].chars().take(SHOWN));
                }
                tail.push_str(&shown(&rest[..rest.len().min(400)]));
            }
            None => tail.extend(self.input[pos..].chars().take(SHOWN)),
        }
        let stand_ins = StandIns::for_text(&[&head, &tail]);
        let (head, tail) = (stand_ins.put_in(&head), stand_ins.put_in(&tail));
        // Line ends in front of the cursor are skipped, however many there are.
        let ends = head.len() - head.trim_end_matches(['\n', '\r']).len();
        let mut before: Vec<char> = head.chars().rev().take(ends + SHOWN).collect();
        if from == 0 && source.marked {
            before.push('\u{feff}');
        }
        before.reverse();
        let at = before.len();
        before.extend(tail.chars());
        let before_marks = before[..at]
            .iter()
            .filter(|c| **c == crate::serialize::MARKER_PREFIX);
        let at = at - before_marks.count();
        let mut chars = before.into_iter();
        let mut before = Vec::with_capacity(chars.len());
        while let Some(c) = chars.next() {
            if c == crate::serialize::MARKER_PREFIX {
                chars.next();
                before.push('\0');
            } else {
                before.push(c);
            }
        }
        let (line, mut caret) = parser_warning_context(&before, at);
        caret.insert_str(0, &" ".repeat(behind.unwrap_or(0)));
        (stand_ins.take_out(&line), caret)
    }
}

/// Characters that stand for numbers that are none while a row is measured: the marks a `String` has for their
/// bytes are longer than the bytes.
struct StandIns {
    /// The characters for three and for four bytes from which on none is in the text.
    free: [u32; 2],
    /// The numbers in the text. Each has the character with its index.
    numbers: Vec<u32>,
}

impl StandIns {
    fn for_text(texts: &[&str]) -> Self {
        let mut numbers = Vec::new();
        for text in texts {
            let marks = text.match_indices(crate::serialize::KEEP_PREFIX);
            numbers.extend(marks.filter_map(|(at, _)| no_char_at(text, at)));
        }
        numbers.sort_unstable();
        numbers.dedup();
        let count = u32::try_from(numbers.len()).unwrap_or(0).max(1);
        let is_free = |first: &u32| {
            let taken = |c| (*first..first + count).contains(&u32::from(c));
            !texts.iter().any(|text| text.contains(taken))
        };
        let step = count as usize;
        let three = (0x1000..0xD000 - count).step_by(step).find(is_free);
        let four = (0x1_0000..0x10_0000).step_by(step).find(is_free);
        StandIns {
            free: [three.unwrap_or(0x1000), four.unwrap_or(0x1_0000)],
            numbers,
        }
    }

    fn put_in(&self, text: &str) -> String {
        if self.numbers.is_empty() {
            return text.to_owned();
        }
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        while let Some(c) = text[at..].chars().next() {
            let number = no_char_at(text, at);
            let index = number.and_then(|number| self.numbers.binary_search(&number).ok());
            match number.zip(index) {
                Some((number, index)) => {
                    let first = self.free[no_char_bytes(number) - 3];
                    let stand_in = u32::try_from(index).ok().map(|index| first + index);
                    out.push(stand_in.and_then(char::from_u32).unwrap_or('?'));
                    at += no_char_length(number);
                }
                None => {
                    out.push(c);
                    at += c.len_utf8();
                }
            }
        }
        out
    }

    fn take_out(&self, row: &str) -> String {
        if self.numbers.is_empty() {
            return row.to_owned();
        }
        let mut out = String::with_capacity(row.len());
        for c in row.chars() {
            let length = c.len_utf8();
            let first = self.free.get(length.wrapping_sub(3));
            let index = first.and_then(|first| u32::from(c).checked_sub(*first));
            let number = index.and_then(|index| self.numbers.get(index as usize));
            let Some(number) = number.filter(|number| no_char_bytes(**number) == length) else {
                out.push(c);
                continue;
            };
            let lead = if length == 4 { 0xF0 } else { 0xE0 };
            for at in 0..length {
                let bits = number >> (6 * (length - 1 - at));
                let byte = if at == 0 {
                    lead | bits
                } else {
                    0x80 | bits & 0x3F
                };
                let byte = u8::try_from(byte).unwrap_or(b'?');
                out.push_str(&crate::serialize::raw_marker_keep(byte));
            }
        }
        out
    }
}

/// More characters than a row of 80 bytes can have, on each side of the cursor: a marked byte has two.
const SHOWN: usize = 200;

/// Bytes as a message shows them: the first one that is no UTF-8 ends the row (error.c:236-242),
/// which a NUL does too.
fn shown(bytes: &[u8]) -> String {
    let mut text = String::new();
    // A number that is no character is written as it is, its bytes are invalid chunks one by one.
    let mut end = 0;
    let mut at = 0;
    for chunk in bytes.utf8_chunks() {
        text.push_str(chunk.valid());
        at += chunk.valid().len();
        if let Some(number) = no_char(&bytes[at..]) {
            end = at + no_char_bytes(number);
        }
        for &byte in chunk.invalid() {
            if at < end {
                text.push_str(&crate::serialize::raw_marker_keep(byte));
            } else {
                text.push('\0');
            }
            at += 1;
        }
    }
    text
}

/// The error about bytes that are no UTF-8. The common parser shows them in its message.
fn not_utf8(pos: usize, rest: &[u8], named: bool) -> HtmlError {
    let shown = &rest[..if rest.len() >= 4 {
        4
    } else {
        rest.len().min(1)
    }];
    let bytes: Vec<String> = shown.iter().map(|b| format!("0x{b:02X}")).collect();
    let msg = "Input is not proper UTF-8, indicate encoding !";
    let mut error = HtmlError::new(code::INVALID_CHAR, pos, msg);
    error.names[0] = named.then(|| format!("Bytes: {}\n", bytes.join(" ")));
    error
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::html::builder::{HintRoad, html_parse_reporting};
    use crate::runtime::install_bare_sink;
    use std::sync::{Arc, Mutex};

    /// The text of the messages about `input` as the command line prints them.
    fn messages(input: &[u8], encoding: Option<&str>, file: Option<&str>) -> String {
        let text = Arc::new(Mutex::new(String::new()));
        let kept = text.clone();
        let before = install_bare_sink(Some(Arc::new(move |line: BareLine| {
            if let BareLine::Parser(e) = line {
                let place = e.file.as_ref().map(|file| format!("{file}:{}: ", e.line));
                let place = place.unwrap_or_default();
                let rows = e.context.join("\n");
                let text = format!("{place}{} : {}{rows}\n", e.head, e.message);
                kept.lock().unwrap().push_str(&text);
            }
        })));
        let parsed = html_parse_reporting(input, encoding, HintRoad::File, file, false);
        install_bare_sink(before);
        assert!(parsed.is_ok());
        std::mem::take(&mut *text.lock().unwrap())
    }

    fn unescape(text: &str) -> Vec<u8> {
        let mut parts = text.split("\\x");
        let mut bytes = parts.next().unwrap().as_bytes().to_vec();
        for part in parts {
            bytes.push(u8::from_str_radix(&part[..2], 16).unwrap());
            bytes.extend_from_slice(&part.as_bytes()[2..]);
        }
        bytes
    }

    #[test]
    fn messages_are_those_of_xsltproc() {
        // Each case is an encoding (`-` for none) and an input, then what the real xsltproc wrote.
        let mut wrong = String::new();
        for case in include_str!("messages.txt").split("=== ").skip(1) {
            let (head, want) = case.split_once('\n').unwrap();
            let (encoding, input) = head.split_once(' ').unwrap();
            let encoding = Some(encoding).filter(|name| *name != "-");
            let got = messages(&unescape(input), encoding, Some("i.html"));
            if got != want {
                wrong.push_str(&format!("{head}\nwant:\n{want}got:\n{got}\n"));
            }
        }
        assert!(wrong.is_empty(), "{wrong}");
    }

    #[test]
    fn numbers_that_are_no_characters_count_their_bytes() {
        let marked = |bytes: &[u8]| -> String {
            bytes
                .iter()
                .copied()
                .map(crate::serialize::raw_marker_keep)
                .collect()
        };
        let wide = marked(b"\xF4\x90\x80\x80");
        let half = marked(b"\xED\xB0\x80");
        assert_eq!(no_char_at(&wide, 0), Some(0x11_0000));
        assert_eq!(no_char_at(&half, 0), Some(0xDC00));
        assert_eq!(no_char_at(&marked(b"\xF4\x8F\xBF\xBF"), 0), None);
        let text = format!("a{wide}\u{1000}\u{10000}{half}b");
        let stand_ins = StandIns::for_text(&[&text]);
        let row = stand_ins.put_in(&text);
        assert_eq!(row.len(), 1 + 4 + 3 + 4 + 3 + 1);
        assert_eq!(stand_ins.take_out(&row), text);
    }

    #[test]
    fn no_file_name_no_place() {
        let got = messages(b"<nav>", None, None);
        assert_eq!(got, "HTML parser error : Tag nav invalid\n<nav>\n    ^\n");
    }

    #[test]
    fn a_hundred_errors_at_most() {
        let got = messages("<nav/>".repeat(150).as_bytes(), None, None);
        assert_eq!(got.matches("Tag nav invalid").count(), 100);
    }

    /// Half of a surrogate pair is no character, but its three bytes come through.
    #[test]
    fn a_lone_surrogate_is_reported_where_it_stands() {
        let said = |text: &str| {
            let units = text.encode_utf16().map(|unit| match unit {
                0x5F => 0xDC00,
                unit => unit,
            });
            let bytes: Vec<u8> = units.flat_map(u16::to_le_bytes).collect();
            let got = messages(&[b"\xff\xfe", &bytes[..]].concat(), None, None);
            let lines: Vec<&str> = got.lines().collect();
            let rows = lines.chunks(3).map(|rows| {
                let what = rows[0]
                    .trim_start_matches("HTML parser error : ")
                    .to_owned();
                (what, rows[2].len())
            });
            rows.collect::<Vec<_>>()
        };
        let row = |what: &str, caret| (what.to_owned(), caret);
        let char = "Char 0xDC00 out of allowed range";
        let text = [row(char, 5), row("Invalid char in CDATA 0xDC00", 5)];
        assert_eq!(said("<p>a_b</p>"), text);
        assert_eq!(said("<p a='x_y'>z</p>"), [row(char, 8)]);
        let comment = [row(char, 6), row("Invalid char in comment 0xDC00", 11)];
        assert_eq!(said("<!--a_b--><p>x</p>"), comment);
        let what = "Invalid char in processing instruction 0xDC00";
        assert_eq!(said("<p><?q a_b?></p>"), [row(char, 9), row(what, 9)]);
    }

    #[test]
    fn bytes_that_are_no_utf8_end_the_row() {
        assert_eq!(shown(b"a\xe9b"), "a\0b");
        assert_eq!(shown("a\u{e9}b".as_bytes()), "a\u{e9}b");
    }
}
