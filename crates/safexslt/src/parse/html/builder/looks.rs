//! A text that breaks off, because the rest of the input can't be converted. libxml2 finds that out while it reads: most
//! steps look whether 250 bytes of text are left and ask for more (`GROW`, `NEXT` and `CUR_CHAR` in HTMLparser.c), and
//! when that fails there is nothing left at all (`xmlHaltParser`). What has been read up to that step stays.

use super::*;
use crate::parse::TEXT_MAX;
use crate::parse::conversion::{CHUNK, READ};
use crate::parse::html::errors::{Turned, marked};

/// What stays in the buffer in front of the cursor (`LINE_LEN`, parserInternals.c).
const KEPT: usize = 80;

impl HtmlCtx {
    /// A context for a `text` whose rest is missing: the first look at `runs_out` or behind it ends the
    /// parse.
    pub(super) fn with_short_input(text: &str, runs_out: usize) -> Self {
        let mut ctx = Self::with_input(text);
        ctx.runs_out = Some(runs_out);
        ctx
    }

    fn limit(&self) -> usize {
        self.runs_out.unwrap_or(usize::MAX)
    }

    /// Look whether there is enough text left (`GROW`). `false` when the text has run out.
    pub(in crate::parse::html) fn look(&mut self) -> bool {
        if self.whole.is_none() && self.pos >= self.limit() {
            self.run_out();
        }
        self.whole.is_none()
    }

    /// Watch how much text the buffer holds, in a document that may hold too much without `--huge`.
    pub(super) fn open_window(&mut self) {
        if self.input.len() > TEXT_MAX && max_length() == TEXT_MAX && self.runs_out.is_none() {
            self.window = Some(0);
            self.fill_window();
        }
    }

    /// Drop the text before the cursor from the buffer (`SHRINK`), if there is much of it and little behind.
    pub(super) fn shrink(&mut self) {
        let Some(start) = self.window else {
            return;
        };
        let read = (self.pos + CHUNK).div_ceil(READ) * READ;
        let behind = read.min(self.input.len()).saturating_sub(self.pos);
        if self.pos - start > 2 * CHUNK && behind < 2 * CHUNK {
            self.window = Some(self.pos - KEPT);
            self.fill_window();
        }
    }

    /// Find the place where the buffer is too full when more text is asked for (`xmlParserGrow`,
    /// parserInternals.c:331-337). That happens after each piece that was read, and at every one of the last characters.
    fn fill_window(&mut self) {
        let full = self.window.unwrap_or(0) + TEXT_MAX + 1;
        let next = (full + CHUNK - 1).div_ceil(READ) * READ + 1 - CHUNK;
        let last = self.input.len().saturating_sub(CHUNK - 1);
        let mut at = next.min(last.max(full));
        while !self.input.is_char_boundary(at.min(self.input.len())) {
            at += 1;
        }
        self.runs_out = Some(at).filter(|at| *at < self.input.len());
    }

    /// `xmlHaltParser` for want of text: from now on the cursor stands at the end of the input.
    fn run_out(&mut self) {
        if self.window.is_some() {
            self.stop(code::INTERNAL_ERROR, "Huge input lookup");
        }
        let rest = self.input[..self.pos].to_owned();
        self.whole = Some(std::mem::replace(&mut self.input, rest));
        self.halted = true;
        self.disable_sax = true;
    }

    /// Whether the parse ended because the text ran out.
    pub(super) fn ran_out(&self) -> bool {
        self.halted && self.pos >= self.limit()
    }

    /// Step over one ASCII character (`NEXT`).
    pub(super) fn next(&mut self) {
        if self.look() {
            self.pos += 1;
        }
    }

    /// Stop at `stop` when a scan came further than that. Every step of these scans looks first, but the
    /// character it stands on counts already.
    fn stopped_at(&mut self, stop: usize, end: usize) -> bool {
        if end <= stop {
            return false;
        }
        self.pos = stop;
        self.run_out();
        true
    }

    /// Read the name of a tag or an attribute.
    pub(super) fn scan_html_name(&mut self) -> Option<String> {
        let (name, end) = parse_html_name(&self.input, self.pos)?;
        let start = self.pos;
        let stop = self.limit().max(start);
        if self.stopped_at(stop, end) {
            return Some(name[..=stop - start].to_owned());
        }
        self.pos = end;
        Some(name)
    }

    /// Read a name at the cursor (`htmlParseName`). An ASCII name is read in one go, any other one
    /// character by character.
    pub(super) fn scan_name(&mut self) -> Option<String> {
        if !self.look() {
            return None;
        }
        let turns = self.turns();
        let (name, end, turned) = parse_name_at(&self.input, self.pos, turns);
        if end >= self.limit() {
            let behind = self.input.as_bytes().get(end).copied().unwrap_or(0);
            let in_one_go = self.input[self.pos..end].is_ascii() && matches!(behind, 1..=0x7F);
            if name.is_some() && !in_one_go {
                let mut stop = self.limit();
                while !self.input.is_char_boundary(stop) {
                    stop += 1;
                }
                self.pos = stop;
                self.run_out();
                return None;
            }
        }
        let mut errors = turned.errors(turns);
        errors.extend(marked(&self.input, self.pos, end));
        self.record_scan(errors, end);
        self.source.half = (turned == Turned::Half).then_some(end);
        self.pos = end;
        name
    }

    /// Read a character reference. 0 stands for one that is wrong.
    pub(super) fn scan_char_ref(&mut self) -> u32 {
        let start = self.pos;
        let scan = parse_char_ref(&self.input, start);
        let hex = matches!(self.nxt(2), Some(b'x' | b'X'));
        let stop = self.limit().max(start + 2 + usize::from(hex));
        if scan.end > stop {
            let value = parse_char_ref(&self.input[..=stop], start).value;
            self.stopped_at(stop, scan.end);
            return value;
        }
        self.pos = scan.end;
        scan.errors.into_iter().for_each(|error| self.record(error));
        scan.value
    }

    /// Read an entity reference: its name, and its value when it is known.
    pub(super) fn scan_entity_ref(&mut self) -> (Option<String>, Option<u32>) {
        let turns = self.turns();
        let scan = parse_entity_ref(&self.input, self.pos, turns);
        if scan.end < self.limit() {
            self.record_scan(scan.errors, scan.end);
            self.source.half = (scan.turned == Turned::Half).then_some(scan.end);
            self.pos = scan.end;
            return (scan.name, scan.value);
        }
        self.next();
        let Some(name) = self.scan_name() else {
            self.error(code::NAME_REQUIRED, "htmlParseEntityRef: no name");
            return (None, None);
        };
        self.look();
        if self.cur_byte() != Some(b';') {
            let msg = "htmlParseEntityRef: expecting ';'";
            self.error(code::ENTITYREF_SEMICOL_MISSING, msg);
            return (Some(name), None);
        }
        let value = entity_value(&name);
        if value.is_some() {
            self.next();
        }
        (Some(name), value)
    }

    /// Read the value of an attribute, which ends at `cut` when it isn't quoted.
    pub(super) fn scan_att_value(&mut self, cut: Option<usize>) -> Option<String> {
        let quote = self.cur_byte().filter(|c| matches!(c, b'"' | b'\''));
        let end = cut.filter(|_| quote.is_none()).unwrap_or(self.input.len());
        let turns = self.turns();
        let scan = parse_att_value(&self.input[..end], self.pos, turns);
        if scan.end < self.limit() {
            self.record_scan(scan.errors, scan.end);
            self.pos = scan.end;
            return scan.value;
        }
        if quote.is_some() {
            self.next();
        }
        let mut value = String::new();
        // A wrong character reference is a NUL, which ends the string.
        let mut ended = false;
        while !self.at_end() && self.cur_byte() != quote && self.pos < end {
            if quote.is_none() && self.cur_byte().is_some_and(|c| c == b'>' || is_blank_ch(c)) {
                break;
            }
            let mut piece = String::new();
            if self.cur_byte() != Some(b'&') {
                // Without a character there is no value either (HTMLparser.c:2842-2845).
                let c = self.cur_char()?;
                self.pos += c.len_utf8();
                piece.push(c);
            } else if self.nxt(1) == Some(b'#') {
                match char::from_u32(self.scan_char_ref()) {
                    Some(c) if c != '\0' => piece.push(c),
                    _ => ended = true,
                }
            } else {
                match self.scan_entity_ref() {
                    (_, Some(known)) => piece.extend(char::from_u32(known)),
                    (name, None) => {
                        piece.push('&');
                        piece.push_str(&name.unwrap_or_default());
                    }
                }
            }
            if !ended {
                value.push_str(&piece);
            }
        }
        if let Some(quote) = quote {
            if self.cur_byte() == Some(quote) {
                self.next();
            } else {
                let msg = format!("AttValue: {} expected", char::from(quote));
                self.error(code::ATTRIBUTE_NOT_FINISHED, msg);
            }
        }
        Some(value)
    }
}
