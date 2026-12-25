//! A document whose rest can't be converted. libxml2 finds that out when a step looks for more text (`GROW`, `NEXT`
//! and `CUR_CHAR` in parser.c): fewer than 250 bytes are left and the next conversion gives nothing. Then the parse is over.

use super::*;
use crate::parse::conversion::{self, READ, convert};
use crate::parse::decode::{Encoding, InputHandler};

/// Where the text of a document runs out, and why.
pub(super) struct Cut {
    /// The first character with too little text behind it.
    at: usize,
    /// The bytes that can't be converted, as the message shows them.
    bytes: String,
    /// Where the parser stood when a conversion found them that still gave some text, if there was one.
    found: Option<usize>,
    /// It has been reported, and nothing is reported any more.
    over: bool,
    /// The parser goes on without any text.
    gone: bool,
}

/// The encoding that `bytes` are converted from, and where they start.
fn encoding_of(bytes: &[u8], hint: Option<&str>) -> Option<(Encoding, usize)> {
    match hint {
        Some(name) => match decode::input_handler(name) {
            Some(InputHandler::Encode(enc)) => Some((enc, 0)),
            Some(InputHandler::Broken) => None,
            None => match decode::input_handler(&scan_declared_encoding(bytes)?)? {
                InputHandler::Encode(enc) => Some((enc, 0)),
                InputHandler::Broken => None,
            },
        },
        None => match decode::detect(bytes).ok()? {
            Some((enc, skip)) if enc != Encoding::Utf8 => Some((enc, skip)),
            _ => {
                let declared = scan_declared_encoding(bytes);
                decode::resolve_encoding(bytes, declared.as_deref()).ok()
            }
        },
    }
}

/// The text of a document before the first bytes that can't be converted.
pub(super) fn text_before(bytes: &[u8], hint: Option<&str>) -> Option<(String, Cut)> {
    let (enc, from) = encoding_of(bytes, hint)?;
    let raw = &bytes[from..];
    let (converted, bad) = match convert(enc, raw) {
        Some(broken) => (broken.converted, broken.at),
        None => {
            // The declaration takes over from the option behind the first piece of the file.
            hint?;
            let head = decode::decode(enc, raw.get(..READ)?).ok()?;
            let name = scan_declared_encoding(&head)?;
            let Some(InputHandler::Encode(enc)) = decode::input_handler(&name) else {
                return None;
            };
            let broken = convert(enc, &raw[READ..])?;
            ([head, broken.converted].concat(), READ + broken.at)
        }
    };
    if converted.is_empty() {
        return None;
    }
    let text = String::from_utf8(converted).ok()?;
    let at = text[..conversion::runs_out(text.as_bytes())]
        .chars()
        .count();
    let bad = from + bad;
    // All that was read before went well, up to where the piece with the wrong byte was asked for.
    let piece = bad / READ * READ;
    let earlier = bytes.get(from..piece).filter(|earlier| !earlier.is_empty());
    let earlier = earlier.and_then(|raw| match convert(enc, raw) {
        Some(broken) => Some(broken.converted),
        None => decode::decode(enc, raw).ok(),
    });
    let earlier = earlier.unwrap_or_default();
    let found = String::from_utf8_lossy(&earlier[..conversion::runs_out(&earlier)])
        .chars()
        .count();
    let cut = Cut {
        at,
        bytes: conversion::shown_bytes(&bytes[bad..]),
        found: (bad % READ != 0).then_some(found),
        over: false,
        gone: false,
    };
    Some((text, cut))
}

impl Parser {
    /// Look whether there is enough text left (`GROW`). The parse ends here when there isn't.
    pub(super) fn look(&mut self) -> Result<(), Error> {
        self.look_from(self.pos)
    }

    /// Look at every character from `from` on, which the parser reads up to the cursor.
    pub(super) fn look_from(&mut self, from: usize) -> Result<(), Error> {
        let Some(at) = self.cut_at() else {
            return Ok(());
        };
        if self.pos < at {
            return Ok(());
        }
        self.pos = self.pos.min(from.max(at));
        self.run_out();
        Err(xml("INTERNAL_ERROR"))
    }

    /// Look at every character from `from` on that the parser has read.
    pub(super) fn look_past(&mut self, from: usize) -> Result<(), Error> {
        if self.cut_at().is_some_and(|at| at < self.pos) {
            return self.look_from(from);
        }
        Ok(())
    }

    /// Parse a name like `xmlParseName`, which looks for more text first.
    pub(super) fn parse_name_looking(&mut self) -> Result<Option<String>, Error> {
        self.look()?;
        let start = self.pos;
        let name = self.parse_name();
        let name = self.short_name(name, "Name")?;
        self.look_along_name(start)?;
        Ok(name)
    }

    /// A look at every character of the name that started at `start`, unless it is an ASCII name, which
    /// libxml2 reads in one go.
    pub(super) fn look_along_name(&mut self, start: usize) -> Result<(), Error> {
        let plain = |c: &char| c.is_ascii();
        if !self.is_cut()
            || self.input[start..]
                .iter()
                .take(self.pos + 1 - start)
                .all(plain)
        {
            return Ok(());
        }
        self.look_from(start)
    }

    /// Skip a character (`NEXT`).
    pub(super) fn next(&mut self) -> Result<(), Error> {
        self.look()?;
        self.bump();
        Ok(())
    }

    /// Go on with `nothing` if the text ran out while `read` was read. In some places libxml2 sets the
    /// state of the parser without a look whether it was stopped, and complains about the empty text then.
    pub(super) fn go_on<T>(&mut self, read: Result<T, Error>, nothing: T) -> Result<T, Error> {
        let Some(cut) = self.runs_out.as_mut().filter(|cut| cut.over && !cut.gone) else {
            return read;
        };
        cut.gone = true;
        self.drop_the_rest();
        Ok(nothing)
    }

    fn drop_the_rest(&mut self) {
        self.input.truncate(self.pos);
        self.pe_stack.clear();
        self.limit = self.pos;
    }

    /// Go on without any text after an error that stopped the parser (`xmlHaltParser`), where libxml2 doesn't
    /// look at the state: behind the default value of an attribute in the DTD.
    pub(super) fn go_on_without_text(&mut self) {
        self.runs_out = Some(Cut {
            at: 0,
            bytes: String::new(),
            found: None,
            over: true,
            gone: true,
        });
        self.drop_the_rest();
    }

    /// The place of an error behind the end that [`Parser::go_on`] ignored. No text is left there.
    pub(super) fn place_behind_the_cut(&self, diag: &ParseDiag) -> Option<Box<DiagPlace>> {
        self.runs_out.as_ref().filter(|cut| cut.gone)?;
        let mut place = self.place_in_document(diag);
        place.context = vec![String::new(), "^".to_owned()];
        Some(Box::new(place))
    }

    /// Whether the text of the document has an end where it shouldn't.
    pub(super) fn is_cut(&self) -> bool {
        self.cut_at().is_some()
    }

    fn cut_at(&self) -> Option<usize> {
        let cut = self.runs_out.as_ref().filter(|cut| !cut.gone)?;
        self.place_in_input(cut.at)
    }

    /// Whether an error at the cursor is about the missing text. Then that is what gets reported.
    pub(super) fn is_about_the_cut(&mut self) -> bool {
        match &self.runs_out {
            Some(cut) if cut.over => !cut.gone,
            Some(_) if self.is_cut() && self.pos >= self.input.len() => {
                self.run_out();
                true
            }
            _ => false,
        }
    }

    /// Report the conversion that found the wrong bytes, if the parser had asked for it at `pos`.
    pub(super) fn find_wrong_bytes(&mut self, pos: usize) {
        let found = self.runs_out.as_ref().and_then(|cut| cut.found);
        if found
            .and_then(|at| self.place_in_input(at))
            .is_none_or(|at| pos < at)
        {
            return;
        }
        if let Some(cut) = &mut self.runs_out {
            cut.found = None;
            let bytes = cut.bytes.clone();
            self.report_conversion(&bytes);
        }
    }

    fn report_conversion(&mut self, bytes: &str) {
        let msg = format!("input conversion failed due to input error, bytes {bytes}");
        self.report_input(
            "encoding error",
            "CONVERSION_FAILED",
            msg,
            Some(bytes.to_owned()),
        );
    }

    /// An error of the input, which has no place in the document.
    fn report_input(&mut self, head: &str, code: &'static str, msg: String, name: Option<String>) {
        let nowhere = DiagPlace {
            file: None,
            line: 0,
            column: 0,
            context: Vec::new(),
        };
        self.diag.push(ParseDiag {
            code,
            msg,
            pos: self.pos,
            at: self.pos,
            blank_after_msg: false,
            head: head.to_owned().into(),
            fatal: false,
            names: [name, None, None],
            number: 0,
            place: Some(Box::new(nowhere)),
        });
    }

    /// The messages of the conversion that failed.
    fn run_out(&mut self) {
        self.find_wrong_bytes(self.pos);
        let Some(cut) = self.runs_out.as_ref().filter(|cut| !cut.over) else {
            return;
        };
        let bytes = cut.bytes.clone();
        self.report_conversion(&bytes);
        self.report_input("I/O error", "ENCODER", "encoder error".to_owned(), None);
        let mut diag = ParseDiag {
            code: "INTERNAL_ERROR",
            msg: "Growing input buffer".to_owned(),
            pos: self.pos,
            at: self.pos,
            blank_after_msg: false,
            head: "parser error".into(),
            fatal: true,
            names: [None, None, None],
            number: 0,
            place: None,
        };
        // The text may be taken away later.
        diag.place = Some(Box::new(self.place_in_document(&diag)));
        self.diag.push(diag);
        self.context.broken = true;
        if let Some(cut) = &mut self.runs_out {
            cut.over = true;
        }
    }
}
