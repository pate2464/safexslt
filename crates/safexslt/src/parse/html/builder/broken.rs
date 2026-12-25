//! What libxml2 says when the conversion of an HTML input fails half way (see [`crate::parse::conversion`]).

use super::super::errors::{MAX_REPORTS, Origin, Source};
use super::*;
use crate::parse::conversion::{self, CHUNK, READ};
pub(super) use crate::parse::conversion::{Broken, convert};

impl Broken {
    /// The text without its byte order mark.
    pub(super) fn text(&self) -> String {
        to_string(self.converted[self.mark()..].to_vec())
    }

    /// Where in that text there is too little left of it.
    pub(super) fn runs_out(&self) -> usize {
        let bytes = &self.converted[self.mark()..];
        let at = conversion::runs_out(bytes);
        to_string(bytes[..at].to_vec()).len()
    }

    fn mark(&self) -> usize {
        if self.converted.starts_with(b"\xef\xbb\xbf") {
            3
        } else {
            0
        }
    }
}

/// What makes libxml2 convert an input.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum By {
    /// The `--encoding` option.
    Option,
    /// The first bytes, or a character that is no ASCII.
    Bytes,
    Meta,
}

/// Where a conversion took place.
pub(super) struct Place<'a> {
    pub(super) enc: Encoding,
    /// All bytes of the input.
    pub(super) file: &'a [u8],
    /// The first byte that was converted.
    pub(super) from: usize,
    /// The place of its text in the text of the document.
    pub(super) base: usize,
    /// What asked for it.
    pub(super) by: By,
}

/// The encoding that all of the input is converted from, and where it starts.
fn whole_encoding(bytes: &[u8], hint: Option<&str>, road: HintRoad) -> Option<(Encoding, usize)> {
    match (hint, road) {
        (Some(name), HintRoad::File) => match encoding::resolve_file_hint(name) {
            encoding::FileHint::Encoded(enc) => return Some((enc, 0)),
            encoding::FileHint::CharsetUtf8 | encoding::FileHint::NoSwitch => {}
            _ => return None,
        },
        (Some(name), HintRoad::Stdin) => match encoding::resolve_stdin_hint(name) {
            encoding::StdinHint::Encoded(enc) => return Some((enc, 0)),
            encoding::StdinHint::Ignored => {}
            _ => return None,
        },
        (None, _) => {}
    }
    match sniff_html(bytes) {
        Ok((Regime::Encoded(enc), skip)) => Some((enc, skip)),
        _ => None,
    }
}

/// Read an input whose conversion fails half way. `None` when it doesn't.
pub(super) fn read(bytes: &[u8], hint: Option<&str>, road: HintRoad) -> Option<HtmlCtx> {
    let (enc, from) = whole_encoding(bytes, hint, road)?;
    let broken = convert(enc, &bytes[from..])?;
    let mut ctx = HtmlCtx::with_short_input(&broken.text(), broken.runs_out());
    ctx.source.marked = broken.mark() > 0;
    if !broken.converted.is_empty() {
        ctx.parse_document();
    }
    let named = match (hint, road) {
        (Some(name), HintRoad::File) => {
            matches!(
                encoding::resolve_file_hint(name),
                encoding::FileHint::Encoded(_)
            )
        }
        (Some(name), HintRoad::Stdin) => {
            matches!(
                encoding::resolve_stdin_hint(name),
                encoding::StdinHint::Encoded(_)
            )
        }
        (None, _) => false,
    };
    let place = Place {
        enc,
        file: bytes,
        from,
        base: 0,
        by: if named { By::Option } else { By::Bytes },
    };
    ctx.add_conversion(&broken, &place);
    if let (Some(name), HintRoad::File, false) = (hint, road, named) {
        ctx.complain_about_option(name);
    }
    Some(ctx)
}

/// The messages about an input that gives no document at all.
pub(super) fn about_refusal(bytes: &[u8], hint: Option<&str>, road: HintRoad) -> HtmlCtx {
    let ctx = html_parse_text("");
    let unsupported = match (hint, road) {
        (Some(name), HintRoad::File) => {
            matches!(encoding::resolve_file_hint(name), encoding::FileHint::Stop)
                .then(|| encoding::unsupported(name))
                .flatten()
        }
        _ => None,
    };
    let inputless = match (hint, road) {
        (Some(name), HintRoad::File) => {
            matches!(
                encoding::resolve_file_hint(name),
                encoding::FileHint::Broken
            )
        }
        (Some(name), HintRoad::Stdin) => matches!(
            encoding::resolve_stdin_hint(name),
            encoding::StdinHint::Broken
        ),
        (None, _) => false,
    };
    match unsupported {
        Some(error) => {
            let mut ctx = ctx;
            ctx.errors = vec![error];
            ctx
        }
        None if inputless => {
            let mut ctx = ctx;
            ctx.errors = vec![failure(bytes)];
            ctx.errors.extend(ending(0));
            ctx
        }
        None => read(bytes, hint, road).unwrap_or(ctx),
    }
}

fn failure(rest: &[u8]) -> HtmlError {
    let bytes = conversion::shown_bytes(rest);
    let message = format!("input conversion failed due to input error, bytes {bytes}");
    let mut error = HtmlError::new(code::CONVERSION_FAILED, 0, message);
    error.names[0] = Some(bytes);
    error.origin = Origin::Converter;
    error
}

fn switch_failure(at: usize) -> HtmlError {
    let message = "switching encoding: encoder error";
    let mut error = HtmlError::new(code::INTERNAL_ERROR, at, message);
    error.origin = Origin::Common;
    error.behind = Some(0);
    error
}

/// The last two messages of a conversion that gave nothing.
fn ending(at: usize) -> [HtmlError; 2] {
    let mut io = HtmlError::new(code::ENCODER, at, "encoder error");
    io.origin = Origin::Reader;
    let mut last = HtmlError::new(code::INTERNAL_ERROR, at, "Growing input buffer");
    last.origin = Origin::Common;
    [io, last]
}

impl HtmlCtx {
    /// Set the messages of a parse that ended because libxml2 can't convert from the encoding that
    /// `trigger` asks for. `earlier` are the ones of the whole parse, with their `text` and its `source`.
    pub(super) fn stopped_by_switch(
        &mut self,
        earlier: Vec<HtmlError>,
        text: String,
        source: Source,
        trigger: &Trigger,
        rest: &[u8],
    ) {
        let at = trigger.byte;
        self.errors = earlier;
        self.errors.retain(|error| error.pos < at);
        self.source = source;
        let unsupported = match &trigger.kind {
            TriggerKind::Meta(name) => encoding::unsupported(name),
            TriggerKind::Flow => None,
        };
        match unsupported {
            Some(mut error) => {
                error.pos = at;
                self.input = text;
                self.errors.push(error);
            }
            None => {
                self.input.truncate(at);
                self.source.dropped.push(at);
                self.errors.extend([failure(rest), switch_failure(at)]);
            }
        }
    }

    /// Add the messages about the conversion to the ones of the text that it gave.
    pub(super) fn add_conversion(&mut self, broken: &Broken, place: &Place<'_>) {
        let (length, base) = (broken.converted.len(), place.base);
        let bad = place.from + broken.at;
        let failed = failure(&place.file[bad..]);
        self.fatal = true;
        if length == 0 && place.by != By::Option {
            // The switch to the encoding fails already.
            self.errors.extend([failed, switch_failure(base)]);
            return;
        }
        if place.by == By::Meta {
            for error in self.errors.iter_mut().filter(|error| error.pos == base) {
                error.behind = Some(0);
            }
        }
        // What has been read when the conversion starts.
        let there = (place.from + CHUNK).div_ceil(READ) * READ;
        let mut first = Vec::new();
        let mut seen = base;
        if bad < there {
            if length > 0 {
                first.push(failed.clone());
                if place.by == By::Meta {
                    // HTMLparser.c:3851-3866 converts once more.
                    let message = "htmlCheckEncoding: encoder error";
                    let mut error = HtmlError::new(code::INVALID_ENCODING, base, message);
                    error.behind = Some(0);
                    first.extend([failed.clone(), error]);
                }
            }
        } else if bad % READ != 0 {
            let before = &place.file[place.from..bad / READ * READ];
            let read = match convert(place.enc, before) {
                Some(broken) => broken.runs_out(),
                None => {
                    let converted = decode::decode(place.enc, before).unwrap_or_default();
                    let at = before.len();
                    Broken { converted, at }.runs_out()
                }
            };
            seen = base + read;
            if self.pos >= seen {
                first.push(failed.clone());
            }
        }
        let at = self.errors.partition_point(|error| error.pos < seen);
        self.errors.splice(at..at, first);
        if !self.ran_out() && length > 0 {
            return;
        }
        let halt = self.pos;
        let [io, mut last] = ending(halt);
        if place.by == By::Meta && halt == base {
            last.behind = Some(0);
        }
        self.errors.extend([failed, io]);
        // libxml2 counts the errors of a document, but not those that have no place.
        let placed =
            |error: &&HtmlError| !matches!(error.origin, Origin::Converter | Origin::Reader);
        if self.errors.iter().filter(placed).count() < MAX_REPORTS {
            self.errors.push(last);
        }
    }
}
