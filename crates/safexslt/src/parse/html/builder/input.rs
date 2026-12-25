//! Entry points and encodings: from bytes to the text the parser reads, including an encoding named inside the document (HTMLparser.c, encoding.c).

use super::*;

/// The HTML reader's entry point over ALREADY DECODED text — the whole
/// `htmlParseDocument` run. [`html_parse_bytes`] is the entry for bytes: it finds the encoding
/// first.
///
/// No HTML parse error ever rejects the document (htmlDoRead :6945 discards
/// htmlParseDocument's return — probed), so the result is the tree, not a
/// `Result`.
pub fn html_parse(input: &str) -> Document {
    html_parse_text(input).doc
}

pub(super) fn html_parse_text(input: &str) -> HtmlCtx {
    let mut ctx = HtmlCtx::with_input(input);
    ctx.parse_document();
    ctx
}

/// The HTML reader's BYTE-level entry: what `htmlReadFile` /
/// `htmlReadFd` hand to `htmlParseDocument` — sniff the resource's encoding
/// (HTMLparser.c:4970-4984), decode it, then run the tree builder.
///
/// `Err` only for an encoding libxml2 cannot convert (the UCS-4 and EBCDIC
/// shapes — probed rc 6, `unable to parse`, no output) or for a UTF-16 stream
/// that stops mid surrogate pair. A UTF-8 stream that is NOT valid UTF-8 is
/// never an error here: [`crate::parse::decode::decode_utf8_lenient`] turns each
/// bad byte into its own code point, which is what the parser does.
///
/// `hint` is xsltproc's `--encoding` argument (xsltproc.c:611-613) and `road`
/// says which reader the C used (xsltproc.c:328-330): the FILE road
/// (htmlReadFile) routes it through [`html_parse_hinted`], the STDIN road
/// (htmlReadFd) through [`html_parse_stdin`] — they resolve the SAME argument
/// through two DIFFERENT tables. `None` is the sniff
/// road ([`html_parse_auto`]) on either.
///
/// THE MID-PARSE SWITCH is the second half of the SNIFF road:
/// the C does not decode the resource up front, it reads it byte by byte and
/// re-decodes the REST whenever a `<meta charset>` or `htmlCurrentChar`'s flow
/// conversion names another encoding. A whole-resource decode cannot express
/// that, so the switch is applied AFTER the first parse: the parse records the
/// trigger ([`HtmlCtx::meta_event`] / [`flow_trigger`]), this function decodes
/// the tail from it with the new regime and parses the rebuilt text again.
///
/// AT MOST ONE switch is ever observable: `htmlCurrentChar`'s raw branch runs at
/// most once (it leaves `ctxt->charset = UTF8` behind, :459), and
/// `htmlCheckEncodingDirect` returns for good once `input->encoding` is set
/// (:3801) — which a flow conversion always arranges, either by storing the
/// guess (:446-448) or by installing ISO-8859-1's encoder (:443-445), and an
/// installed encoder freezes the regime (parserInternals.c:1213-1229).
pub fn html_parse_bytes(
    bytes: &[u8],
    hint: Option<&str>,
    road: HintRoad,
) -> Result<Document, Error> {
    parse_bytes(bytes, hint, road).map(|ctx| ctx.doc)
}

/// [`html_parse_bytes`] for an input called `file`: it prints what is wrong with the document. `huge` is
/// XML_PARSE_HUGE.
pub(crate) fn html_parse_reporting(
    bytes: &[u8],
    hint: Option<&str>,
    road: HintRoad,
    file: Option<&str>,
    huge: bool,
) -> Result<Document, Error> {
    let ctx = match with_huge(huge, || parse_bytes(bytes, hint, road)) {
        Ok(ctx) => ctx,
        Err(error) => {
            broken::about_refusal(bytes, hint, road).report_errors(file);
            return Err(error);
        }
    };
    ctx.report_errors(file);
    Ok(ctx.doc)
}

fn parse_bytes(bytes: &[u8], hint: Option<&str>, road: HintRoad) -> Result<HtmlCtx, Error> {
    if let Some(ctx) = broken::read(bytes, hint, road) {
        // An input that ended before the document was there is none.
        let refused = || Error::Xml(MIDSTREAM_ENC_SWITCH_ERR.to_owned());
        return ctx.started.then_some(ctx).ok_or_else(refused);
    }
    match (hint, road) {
        (None, _) => html_parse_auto(bytes),
        (Some(name), HintRoad::File) => html_parse_hinted(bytes, name),
        (Some(name), HintRoad::Stdin) => html_parse_stdin(bytes, name),
    }
}

/// Which libxml2 entry point read the resource — xsltproc.c:328-330's
/// `xsltReadFile` picks `htmlReadFile` for a file name and `htmlReadFd` for the
/// exact token `-`. The two resolve the `--encoding` hint through
/// DIFFERENT tables, so the road has to travel with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HintRoad {
    /// `htmlReadFile` → `htmlCreateFileParserCtxt` → `htmlCheckEncoding`
    /// ([`super::encoding::resolve_file_hint`]).
    File,
    /// `htmlReadFd` → `htmlDoRead` → `xmlFindCharEncodingHandler`
    /// ([`super::encoding::resolve_stdin_hint`]).
    Stdin,
}

/// Parse a decoded input as if no `<meta>` could change its encoding.
fn html_parse_decoded(
    body: &[u8],
    regime: Regime,
    decoded: &Body,
    marked: bool,
    flow_at: Option<usize>,
) -> HtmlCtx {
    let mut ctx = HtmlCtx::with_input(&decoded.text);
    ctx.source.marked = marked;
    if let Some((text, at)) = decoded.latin1_at {
        ctx.expect_not_utf8(text, body[at..].to_vec());
    }
    ctx.source.flow_at = flow_at;
    if regime == Regime::Raw {
        ctx.source.latin1_until = usize::MAX;
    }
    ctx.parse_document();
    if regime == Regime::Raw {
        let converted = flow_trigger(&ctx);
        ctx.keep_bytes(body, true, converted);
    }
    ctx
}

/// The SNIFF road (no `--encoding`): the regime comes from the document-start sniff
/// ([`sniff_html`]) and a mid-parse switch re-decodes the tail (entry docs above).
pub(super) fn html_parse_auto(bytes: &[u8]) -> Result<HtmlCtx, Error> {
    let (regime, skip) = sniff_html(bytes)?;
    let body = &bytes[skip..];
    let marked = skip > 0 && bytes.starts_with(b"\xef\xbb\xbf");
    let decoded = decode_body(body, regime)?;
    let mut ctx = html_parse_decoded(body, regime, &decoded, marked, None);
    let trigger = match first_trigger(&ctx, regime) {
        None => return Ok(ctx),
        Some(trigger) => trigger,
    };
    // The trigger offset lives in the DECODED string, but the tail is decoded from the BODY (and
    // [`encoding::resolve_flow`]'s guess scan starts at the trigger byte in the BODY too —
    // htmlFindEncoding scans from `input->cur`) — and the two coordinates diverge once a multi-byte
    // character precedes the trigger (probe f09: the DOCTYPE's latin-1 \xc3\xa9 is TWO characters
    // in the tree's text, each TWO bytes in UTF-8, so the meta's '>' sits at decoded byte 41 but
    // body byte 39). Map the cut back to the body: in the Raw regime the decode is byte-per-char
    // (latin-1), so the body offset IS the character offset of the decoded text — that covers BOTH
    // trigger kinds: a FLOW trigger is the first non-ASCII character OUTSIDE a DOCTYPE, but its
    // prefix may still carry a DOCTYPE's multi-byte character (probes g01/g03/g04/g09/g10, our
    // probes — the raw offset used as the body offset dropped the trigger char's own byte). Utf8Raw
    // passes valid UTF-8 through 1:1, so there both coordinates coincide.
    let from = match regime {
        Regime::Raw => char_count_before(&ctx.input, trigger.byte),
        _ => bytes_before(&ctx.input, trigger.byte),
    };
    let raw_tail = &body[from.min(body.len())..];
    let too_late = meta_frozen(&decoded, &trigger);
    if too_late && safexslt_xpath::mode::fixed() {
        // The rest has been read as UTF-8, whatever the name.
        return Ok(ctx);
    }
    let frozen = regime.encoder_installed() || too_late;
    // Whether a `<meta>` behind a flow conversion is still looked at.
    let mut open = false;
    let (switch, complaint) = match &trigger.kind {
        TriggerKind::Meta(name) => (
            encoding::resolve_meta(name, frozen),
            encoding::meta_complaint(name, frozen),
        ),
        TriggerKind::Flow => {
            let flow = encoding::resolve_flow(raw_tail);
            open = flow.input_encoding.is_none();
            (flow.switch, flow.complaint)
        }
    };
    let complaint = complaint.map(|(code, message)| HtmlError::new(code, trigger.byte, message));
    let utf8_tail = matches!(switch, Switch::Utf8Raw);
    let mut broken = None;
    let stopped = matches!(switch, Switch::Stop);
    let (cut, tail) = match switch {
        Switch::NoChange => {
            match &trigger.kind {
                TriggerKind::Meta(name) if frozen => ctx.meta_too_late(trigger.byte, name),
                _ => {
                    if let Some(error) = complaint {
                        ctx.insert_error(error);
                    }
                }
            }
            return Ok(ctx);
        }
        // `xmlStopParser` (parserInternals.c:1160-1170) or a failed conversion
        // → `xmlHaltParser` (:1281-1290): the parse ENDS at the trigger and the
        // tree keeps what was built (probes e06/e07/e09/e13 → the dump stops at
        // `E[meta]`). A `<meta>` switch is recorded BEFORE its `>` is consumed,
        // so that `>` belongs to the tree; a flow trigger's own byte does not.
        // `cut` is a TEXT offset — [`prefix_of`] slices the decoded string, so
        // it needs no body mapping and stays regime-independent.
        Switch::Stop => {
            let at = trigger.byte + usize::from(matches!(trigger.kind, TriggerKind::Meta(_)));
            (at, String::new())
        }
        other => {
            if let Switch::Encoded(enc) = other {
                broken = broken::convert(enc, raw_tail).map(|broken| (enc, broken));
            }
            let tail = match &broken {
                Some((_, broken)) => broken.text(),
                None => decode_tail(raw_tail, &other),
            };
            (trigger.byte, tail)
        }
    };
    let before = prefix_of(&ctx.input, cut);
    // The C's `>` ended the attribute loop BEFORE the re-decode (:4043 vs
    // :4121); a multi-byte target pairs that `>` away, so the re-parse must
    // stop the scan where the `>` was and let htmlParseElementInternal's
    // closing check run against the re-decoded text — the GT_REQUIRED road. A 1-byte target decodes
    // the `>` back to `>` and the check closes the tag either way, so the
    // directive is set for every re-decoded META trigger, not just the
    // multi-byte ones.
    let tag_cut = match trigger.kind {
        TriggerKind::Meta(_) => Some(before.len()),
        TriggerKind::Flow => None,
    };
    let earlier = std::mem::take(&mut ctx.errors);
    let source = std::mem::take(&mut ctx.source);
    let whole = std::mem::take(&mut ctx.input);
    let mut ctx = HtmlCtx::with_input(&format!("{before}{tail}"));
    ctx.runs_out = (broken.as_ref()).map(|(_, broken)| before.len() + broken.runs_out());
    ctx.source.marked = marked;
    if regime == Regime::Raw {
        ctx.source.latin1_until = cut;
    }
    if utf8_tail {
        if let Some((text, at)) = utf8_body(raw_tail).latin1_at {
            ctx.expect_not_utf8(cut + text, raw_tail[at..].to_vec());
        }
    } else if matches!(trigger.kind, TriggerKind::Flow) {
        ctx.source.flow_at = Some(cut);
    }
    ctx.tag_cut = tag_cut;
    ctx.parse_document();
    if stopped {
        ctx.stopped_by_switch(earlier, whole, source, &trigger, raw_tail);
        return Ok(ctx);
    }
    if let Some((enc, broken)) = broken {
        let place = broken::Place {
            enc,
            file: bytes,
            from: skip + from,
            base: cut,
            by: match tag_cut {
                Some(_) => broken::By::Meta,
                None => broken::By::Bytes,
            },
        };
        ctx.add_conversion(&broken, &place);
        ctx.keep_bytes(body, regime == Regime::Raw, Some(cut));
        return Ok(ctx);
    }
    if tag_cut.is_some() {
        // The rest of this tag was read from the converted text.
        let here = ctx.errors.iter_mut().filter(|error| error.pos == cut);
        here.for_each(|error| error.behind = Some(0));
    }
    if let Some(error) = complaint {
        ctx.insert_error(error);
        if tag_cut.is_some() {
            let last = ctx.errors.partition_point(|error| error.pos <= cut);
            let first = ctx.errors.partition_point(|error| error.pos < cut);
            ctx.errors[first..last].rotate_right(1);
        }
    }
    if utf8_tail {
        return Ok(ctx);
    }
    ctx.keep_bytes(body, regime == Regime::Raw, Some(cut));
    if let Some((at, name)) = ctx.meta_event.clone().filter(|(at, _)| open && *at > cut) {
        ctx.meta_too_late(at, &name);
    }
    Ok(ctx)
}

/// The FILE road's `--encoding` hint: resolve the hint name, decode the
/// WHOLE resource in one pass under the resolved shape, and parse ONCE.
///
/// The hint LOCKS every mid-parse switch (`input->encoding` is set before the
/// resolution, HTMLparser.c:3810-3812), so there is nothing to re-decode: a `<meta>`
/// switch is a no-op and `htmlCurrentChar`'s flow conversion is forced to a NULL
/// guess — ISO-8859-1 for the rest, which is what [`Regime::Raw`] already decodes.
/// One parse is therefore exact and the trigger machinery is not needed.
pub(super) fn html_parse_hinted(bytes: &[u8], name: &str) -> Result<HtmlCtx, Error> {
    let hint = encoding::resolve_file_hint(name);
    let charset_utf8 = matches!(hint, encoding::FileHint::CharsetUtf8);
    match hint {
        // xmlStopParser: __xmlErrEncoding sets disableSAX (parserInternals.c:
        // 144-148), startDocument never fires, myDoc stays NULL → "unable to
        // parse" + 6 (probe5/8). htmlCheckEncoding runs at CONTEXT creation, so
        // this shape fails whatever the resource holds, `b""` included (probe5).
        encoding::FileHint::Stop => Err(Error::Xml(format!("unsupported encoding: {name}"))),
        // The Inputless HTML handler fails INSIDE the parse, at the first grow —
        // so an EMPTY resource never reaches it (probe4/probe5 "empty": rc 0).
        encoding::FileHint::Broken => stop_or_empty(bytes, name),
        // A real encoder over the WHOLE resource: the buffer was empty at switch time,
        // so no BOM is skipped there. A utf-16 hint's leading FF FE / FE FF becomes
        // U+FEFF, which the sniff on the DECODED buffer then strips (probe C).
        encoding::FileHint::Encoded(enc) => {
            let text = to_string(decode::decode(enc, bytes)?);
            Ok(html_parse_text(&strip_leading_feff(text, enc)))
        }
        // No encoder installed — but the sniff STILL runs on the RAW bytes (the hint
        // sets input->encoding, never ctxt->encoding, so the :4971 guard passes), and
        // the regime is locked. charset = UTF8 (the NONE/UTF8 / wrong-encoding-meta
        // shapes) maps nothing-detected to Utf8Raw; an unknown name keeps the default
        // (Raw). probe5/8/9/11.
        encoding::FileHint::CharsetUtf8 | encoding::FileHint::NoSwitch => {
            let (regime, skip) = sniff_html(bytes)?;
            let regime = if charset_utf8 && regime == Regime::Raw {
                Regime::Utf8Raw
            } else {
                regime
            };
            let decoded = decode_body(&bytes[skip..], regime)?;
            // The hint road has no trigger machinery (`input->encoding` is already set).
            let marked = skip > 0 && bytes.starts_with(b"\xef\xbb\xbf");
            let body = &bytes[skip..];
            let mut ctx = html_parse_decoded(body, regime, &decoded, marked, None);
            let flow = flow_trigger(&ctx).filter(|_| regime == Regime::Raw);
            if flow.is_some() {
                // A name that is read there comes out differently.
                ctx = html_parse_decoded(body, regime, &decoded, marked, flow);
            }
            ctx.complain_about_option(name);
            Ok(ctx)
        }
    }
}

impl HtmlCtx {
    /// What libxml2 says about the name in the option, before it reads anything.
    pub(super) fn complain_about_option(&mut self, name: &str) {
        if let Some((code, message)) = encoding::meta_complaint(name, false) {
            self.insert_error(HtmlError::new(code, 0, message));
            let last = self.errors.iter().take_while(|error| error.pos == 0);
            let last = last.count();
            self.errors[..last].rotate_right(1);
            self.source.early = true;
        }
    }
}

/// The STDIN road's `--encoding` hint: `htmlReadFd` → `htmlDoRead`
/// resolves the name through `xmlFindCharEncodingHandler` ALONE
/// (HTMLparser.c:6930-6943), so the shapes differ from the FILE road's
/// (see [`super::encoding::StdinHint`] for the C and the probes).
///
/// Like the FILE road the buffer is EMPTY at switch time (the fd is read
/// lazily), so `xmlSwitchInputEncoding` installs the handler WITHOUT re-decoding
/// or skipping a BOM (parserInternals.c:1234 `xmlBufIsEmpty`) — and the
/// document-start sniff still runs on the DECODED buffer, which is where a
/// utf-16 hint's leading U+FEFF gets stripped ([`strip_leading_feff`]).
pub(super) fn html_parse_stdin(bytes: &[u8], name: &str) -> Result<HtmlCtx, Error> {
    match encoding::resolve_stdin_hint(name) {
        // `if (hdlr != NULL)` fails: nothing is installed AND `input->encoding`
        // stays NULL, so the mid-parse switch machinery is untouched — this road
        // is EXACTLY the no-hint sniff road (probe1 C-*/G-*, probe2 f-*).
        encoding::StdinHint::Ignored => html_parse_auto(bytes),
        // The Inputless HTML handler: the first read fails → xmlHaltParser before
        // startDocument → myDoc NULL → "unable to parse" + 6 (probe1 E-html),
        // unless the resource is EMPTY (see [`stop_or_empty`]).
        encoding::StdinHint::Broken => stop_or_empty(bytes, name),
        // A real encoder over the WHOLE resource, no BOM skipped at switch time.
        encoding::StdinHint::Encoded(enc) => {
            let text = to_string(decode::decode(enc, bytes)?);
            Ok(html_parse_text(&strip_leading_feff(text, enc)))
        }
        // UTF8ToUTF8 is a NO-OP COPY (encoding.c:358-384), so the bytes reach the
        // parser untouched and `htmlCurrentChar`'s encoding_error arm returns the
        // RAW byte once an encoder IS installed (HTMLparser.c:567-571, `*len = 1`
        // — ONE byte per bad sequence): a text node holding a byte that is not
        // valid UTF-8, serialized as it is (probe1 D-utf8-identity → `T[\xe9]`,
        // probe3 i-identity-feff → `T[\xfe\xff]`). The tree stores `String`, so
        // the bad bytes ride as wtf-8 markers and every save path collapses them
        // back ([`identity_text`]).
        encoding::StdinHint::Identity => Ok(html_parse_text(&identity_text(bytes))),
    }
}

/// The Inputless `HTML` handler's failure road, shared by both hint roads.
///
/// `xmlCharEncInput` returns 0 while the raw buffer is EMPTY (`toconv == 0`,
/// encoding.c:2160-2161), so `xmlEncInputChunk`'s `handler->input == NULL` arm
/// (encoding.c:2062-2064, ret -2) is never reached and nothing halts: an EMPTY
/// resource parses as an empty document and the run exits 0 with no output
/// (probe4/probe5 "empty" — the judge, on BOTH roads). The first byte at all is
/// converted at the first grow → -2 → `xmlHaltParser` → `myDoc` NULL → rc 6
/// (probe4 "blank"/"one"/"short"; a blank-only resource counts, since the raw
/// buffer holds it).
pub(super) fn stop_or_empty(bytes: &[u8], name: &str) -> Result<HtmlCtx, Error> {
    if bytes.is_empty() {
        Ok(html_parse_text(""))
    } else {
        Err(Error::Xml(format!("unsupported encoding: {name}")))
    }
}

/// The identity road's byte-preserving text.
///
/// `UTF8ToUTF8` copies every byte through, so `htmlParseDocument` runs over the
/// resource's RAW bytes and `htmlCurrentChar` hands the offending byte back
/// verbatim when its UTF-8 check fails (HTMLparser.c:462-571: EVERY failure takes
/// the `encoding_error` arm, `*len = 1`, `return *cur`). A Rust `String` cannot
/// hold those bytes, so each one rides as its **wtf-8 marker** — the private-use
/// code point `U+DC00 + byte` ([`crate::serialize::raw_marker`]) — and every save
/// path collapses the markers back to the single raw byte. A resource that IS
/// valid UTF-8 comes out character-for-character unchanged, so it takes exactly
/// the road it took before.
///
/// The document-start sniff still runs on the RAW bytes (HTMLparser.c:4971 guards
/// `ctxt->encoding`, the CONTEXT field, which a hint road never sets): a leading
/// `EF BB BF` with at least FOUR bytes left is skipped — `xmlDetectCharEncoding`
/// only runs with four (:4969) and `xmlSwitchEncoding` then walks `cur` past the
/// BOM (parserInternals.c:1096-1108, the errata branch; the UTF-8 detection is
/// the only shape that skips one). A `FE FF` / `FF FE` prefix is NOT skipped:
/// the sniff detects UTF-16 and `xmlSwitchInputEncoding` returns EARLY because an
/// encoder is ALREADY installed (parserInternals.c:1213-1219), so nothing down
/// the pipe is re-converted and those bytes stay TEXT (probe3 i-identity-feff /
/// i-identity-fffe: `T[\xfe\xff]`).
pub(super) fn identity_text(bytes: &[u8]) -> String {
    let body: &[u8] = if bytes.len() >= 4 && bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        &bytes[3..]
    } else {
        bytes
    };
    let mut out = String::with_capacity(body.len());
    let mut i = 0;
    while i < body.len() {
        match identity_char(body, i) {
            IdentityChar::Char(c, len) => {
                out.push(c);
                i += len;
            }
            // encoding_error: one RAW byte as a marker. An encoder IS installed
            // here, so the arm's ISO-8859-1 switch (:565-567) does not run.
            IdentityChar::Raw => {
                out.push_str(&crate::serialize::raw_marker(body[i]));
                i += 1;
            }
            // The C decoded a value IS_CHAR REJECTS but STILL consumed it (:519-523). The char-data
            // / comment / PI / script gates do NOT copy it, so the bytes ride as KEEP markers
            // ([`crate::serialize::raw_marker_keep`]) and [`drop_keep`] removes them at those four
            // buffers — while an attribute value keeps them, because `htmlParseHTMLAttribute`
            // re-encodes the code point into the very same bytes (:2842-2859). Probed: 30 shapes,
            // 19 DIFF before, 0 after.
            IdentityChar::Rejected(len) => {
                let end = (i + len).min(body.len());
                for &b in &body[i..end] {
                    out.push_str(&crate::serialize::raw_marker_keep(b));
                }
                i = end;
            }
        }
    }
    out
}

/// The three outcomes [`identity_char`] can produce.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum IdentityChar {
    /// A code point the tree holds, consuming `len` bytes.
    Char(char, usize),
    /// `encoding_error` (HTMLparser.c:537-571): `*len = 1`, `return *cur` — ONE
    /// RAW byte, which a `String` cannot hold, so it rides as a
    /// [`crate::serialize::raw_marker`] pair.
    Raw,
    /// The C decoded a value IS_CHAR REJECTS — a surrogate (U+D800..U+DFFF),
    /// 0xFFFE / 0xFFFF, or anything above U+10FFFF (chvalid.h:117-121). It raises
    /// INVALID_CHAR but STILL returns `val` with its length (HTMLparser.c:519-523),
    /// and IS_CHAR is false, so the four text gates do NOT copy it (:3199-3204
    /// text, :3536-3541 comment, :3407-3413 PI, :3135-3140 script) while
    /// `NEXTL(l)` still consumes the whole sequence: `len` bytes vanish.
    Rejected(usize),
}

/// One character of the identity road's decode — `htmlCurrentChar`'s UTF-8 branch
/// (HTMLparser.c:462-535) ported literally, [`IdentityChar::Raw`] standing for its
/// `encoding_error` arm and [`IdentityChar::Rejected`] for the values its
/// `IS_CHAR` gate rejects.
///
/// The C's checks line up with Rust's `str::from_utf8` on every shape that matters
/// (the continuation bits, the `val < 0x80` / `< 0x800` / `< 0x10000` floors, the
/// `0xF8` lead). `Raw` therefore means "the C took `encoding_error`" — a stray
/// continuation byte, a truncated sequence, an over-long or over-short value.
///
/// `Rejected` is the OTHER failure the C reports (:519-523): the sequence IS
/// well-formed UTF-8, but the value it decodes to is not IS_CHAR — a surrogate,
/// 0xFFFE / 0xFFFF, or anything above U+10FFFF. The C raises INVALID_CHAR and
/// STILL returns `val` with its length, so the caller's gate decides: the four
/// text buffers drop it, an attribute value re-encodes it into the same bytes.
/// Reporting the value (not just `Option<(char, usize)>`) is what lets the caller
/// tell the two apart.
pub(super) fn identity_char(bytes: &[u8], i: usize) -> IdentityChar {
    let c = bytes[i];
    let avail = bytes.len() - i;
    if c < 0x80 {
        return IdentityChar::Char(c as char, 1);
    }
    if c & 0x40 == 0 {
        return IdentityChar::Raw; // 0x80..0xBF — a stray continuation byte
    }
    if avail < 2 || bytes[i + 1] & 0xC0 != 0x80 {
        return IdentityChar::Raw;
    }
    if c & 0xE0 == 0xE0 {
        if avail < 3 || bytes[i + 2] & 0xC0 != 0x80 {
            return IdentityChar::Raw;
        }
        if c & 0xF0 == 0xF0 {
            if c & 0xF8 != 0xF0 || avail < 4 || bytes[i + 3] & 0xC0 != 0x80 {
                return IdentityChar::Raw;
            }
            let val = ((c & 0x07) as u32) << 18
                | ((bytes[i + 1] & 0x3F) as u32) << 12
                | ((bytes[i + 2] & 0x3F) as u32) << 6
                | (bytes[i + 3] & 0x3F) as u32;
            return if val < 0x10000 {
                IdentityChar::Raw // over-short 4-byte sequence
            } else {
                char_of(val, 4)
            };
        }
        let val = ((c & 0x0F) as u32) << 12
            | ((bytes[i + 1] & 0x3F) as u32) << 6
            | (bytes[i + 2] & 0x3F) as u32;
        if val < 0x800 {
            return IdentityChar::Raw; // over-long 3-byte sequence
        }
        return char_of(val, 3);
    }
    let val = ((c & 0x1F) as u32) << 6 | (bytes[i + 1] & 0x3F) as u32;
    if val < 0x80 {
        return IdentityChar::Raw; // over-long 2-byte sequence (a 0xC0/0xC1 lead)
    }
    char_of(val, 2)
}

/// A decoded value becomes a `char` of `len` bytes, or
/// [`IdentityChar::Rejected`] when IS_CHAR does not accept it — the surrogate
/// range, 0xFFFE / 0xFFFF and everything above U+10FFFF all fail
/// [`is_char`] (chvalid.h:117-121), and `char::from_u32` fails for the first two
/// and the last class on its own.
pub(super) fn char_of(val: u32, len: usize) -> IdentityChar {
    match char::from_u32(val) {
        Some(c) if is_char(val) => IdentityChar::Char(c, len),
        _ => IdentityChar::Rejected(len),
    }
}

/// The utf16 HINT decodes the WHOLE resource (no BOM skipped at switch time — the
/// buffer was empty), so a leading FF FE / FE FF becomes a leading U+FEFF in the
/// text. The document-start sniff then still runs — on the DECODED buffer — sees the
/// UTF-8 BOM and strips it (xmlSwitchEncoding(UTF8)'s BOM skip,
/// parserInternals.c:1096-1113). Probed: C (utf16le hint + FF FE → clean café).
pub(super) fn strip_leading_feff(text: String, enc: Encoding) -> String {
    if matches!(enc, Encoding::Utf16Le | Encoding::Utf16Be) && text.starts_with('\u{FEFF}') {
        text['\u{FEFF}'.len_utf8()..].to_string()
    } else {
        text
    }
}

/// What the earliest encoding switch is caused by.
#[derive(Debug, PartialEq)]
pub(super) enum TriggerKind {
    /// A `<meta>` tag whose attribute walk named an encoding
    /// ([`HtmlCtx::meta_event`]) — the payload is the name itself.
    Meta(String),
    /// The first non-ASCII character `htmlCurrentChar` reads while the regime
    /// is [`Regime::Raw`] (HTMLparser.c:418-462).
    Flow,
}

/// The earliest switch, with its offset in the DECODED string — the prefix cut
/// ([`prefix_of`]) and the tag directive ([`HtmlCtx::tag_cut`]) slice that text,
/// while the tail re-decode maps it back to a BODY offset (see [`html_parse_bytes`]).
#[derive(Debug, PartialEq)]
pub(super) struct Trigger {
    /// Where the new regime starts decoding, as a BYTE offset into the decoded text.
    pub(super) byte: usize,
    /// What asked for it.
    pub(super) kind: TriggerKind,
}

/// The earlier of the two triggers, or `None` when neither fires.
///
/// The C computes the switch point as `input->cur - input->base` — raw BUFFER
/// offsets. Both triggers report BYTE offsets into the DECODED string, and
/// [`html_parse_bytes`] maps each to the body with [`char_count_before`] in
/// the Raw regime (latin-1 decodes byte-per-char, so the body offset IS the
/// character count): a multi-byte character ahead of the trigger inflates it.
/// * **Meta** — [`HtmlCtx::meta_event`] records the cursor when htmlCheckMeta
///   runs (probe f09: the DOCTYPE's latin-1 é pushes the `>`'s offset past the
///   body offset).
/// * **Flow** — [`flow_trigger`] reports the first non-ASCII character OUTSIDE a DOCTYPE — but a
///   DOCTYPE's own multi-byte character still inflates the offset.
///
/// Utf8Raw passes valid UTF-8 through 1:1, so there the two coordinates
/// coincide whatever the prefix holds.
///
/// The earliest-first comparison below reads two offsets in the SAME
/// coordinate (decoded-text bytes); the inflation grows with position, so
/// `meta.byte <= at` holds exactly when the C's raw-buffer ordering does —
/// whichever trigger sits earlier in the stream wins.
pub(super) fn first_trigger(ctx: &HtmlCtx, regime: Regime) -> Option<Trigger> {
    let mut best = ctx.meta_event.as_ref().map(|(pos, name)| Trigger {
        byte: *pos,
        kind: TriggerKind::Meta(name.clone()),
    });
    // The flow branch only runs while `charset != UTF8` (:418), so it exists
    // in the Raw regime alone.
    if regime == Regime::Raw {
        if let Some(at) = flow_trigger(ctx) {
            let meta_first = match &best {
                Some(trigger) => trigger.byte <= at,
                None => false,
            };
            if !meta_first {
                best = Some(Trigger {
                    byte: at,
                    kind: TriggerKind::Flow,
                });
            }
        }
    }
    best
}

/// In [`Regime::Utf8Raw`] an INVALID UTF-8 sequence ahead
/// of the `<meta>` ALREADY installed an encoder, so the meta cannot switch.
///
/// Utf8Raw reads the raw bytes as UTF-8 with NO encoder; the first invalid
/// sequence raises `encoding_error` (HTMLparser.c:533-563), whose tail (:567-570)
/// calls `xmlSwitchEncoding(8859_1)` — the static ISO-8859-1 handler IS found
/// (encoding.c:1649-1652), so `xmlSwitchInputEncoding` INSTALLS it and re-decodes
/// the rest (parserInternals.c:1166, :1230-1308). From then on every switch hits
/// its EARLY return (:1212-1228 — the handler is swapped WITHOUT re-decoding) and
/// `htmlCheckEncodingDirect`'s own conversion block (:3851-3866) finds the raw
/// buffer exhausted: `xmlCharEncInput` returns 0 at `toconv == 0`
/// (encoding.c:2159-2161). So a `<meta>` BEHIND the bad byte changes nothing.
///
/// The two coordinates coincide here: the fallback offset is a BODY offset, the trigger's is a
/// decoded-text offset, and Utf8Raw passes valid UTF-8 through 1:1, so every offset up to the
/// fallback is the same in both. A `<meta>` ahead of it still switches; one
/// behind it does not (a01/a02/ a04/a13, b03/b04/b06/b07/b10/b11 — and `probe3.py` holds the rule
/// at every size from 184 to 8084 bytes, so the read schedule is not a factor). The table-road Stop
/// shapes are the exception and keep halting (`xmlSwitchEncoding`'s `xmlStopParser` runs before any
/// encoder test, parserInternals.c:1153-1163).
pub(super) fn meta_frozen(decoded: &Body, trigger: &Trigger) -> bool {
    decoded.latin1_at.is_some_and(|(at, _)| trigger.byte > at)
}

/// `htmlCurrentChar`'s first non-ASCII character — the byte that makes the reader leave
/// [`Regime::Raw`] — as a BYTE offset into [`HtmlCtx::input`]. That is NOT the body offset once a
/// DOCTYPE ahead of it carries a multi-byte character (the DOCTYPE's latin-1 é is one body byte but
/// two text bytes): [`html_parse_bytes`] maps it back with [`char_count_before`] (probes
/// g01/g03/g04/g09/g10).
///
/// Every CUR_CHAR site reaches it: character data, comments, PIs, script/style
/// content, element and attribute names and attribute values (probes f08 for a
/// comment, d14 for a script, e14/e15 for an attribute value). A DOCTYPE is the
/// exception — htmlParseDocTypeDecl scans with the raw `CUR` macro, so its
/// bytes are consumed without ever asking.
pub(super) fn flow_trigger(ctx: &HtmlCtx) -> Option<usize> {
    for (at, c) in ctx.input.char_indices() {
        if c < '\u{80}' {
            continue;
        }
        if ctx
            .raw_ranges
            .iter()
            .any(|&(start, end)| at >= start && at < end)
        {
            continue;
        }
        return Some(at);
    }
    None
}

/// `text[..len]`, cut back to a character boundary (the C's split is a byte
/// count, and a truncated multi-byte character is not something we can build).
pub(super) fn prefix_of(text: &str, len: usize) -> String {
    let mut at = len.min(text.len());
    while at > 0 && !text.is_char_boundary(at) {
        at -= 1;
    }
    text[..at].to_string()
}

/// The number of CHARACTERS of `text` before byte offset `at` (floored to a character boundary).
/// This is the Raw regime's BODY offset: latin-1 decodes byte-per-char, so the first N characters
/// of the decoded text ARE the first N body bytes. A trigger's recorded offset is a byte count into
/// the UTF-8 tree text, and a DOCTYPE's latin-1 é pushes it past the body offset — for BOTH trigger
/// kinds: the `<meta>` road and the FLOW road, whose trigger is the first non-ASCII
/// character OUTSIDE the DOCTYPE but whose prefix may still carry one.
pub(super) fn char_count_before(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while at > 0 && !text.is_char_boundary(at) {
        at -= 1;
    }
    text[..at].chars().count()
}

/// The REST of the resource decoded with the regime a switch installed.
/// The caller has looked for bytes that can't be converted; what is left of such a tail is dropped here.
pub(super) fn decode_tail(bytes: &[u8], switch: &Switch) -> String {
    match switch {
        // `xmlSwitchEncoding(UTF8)` installs NO handler — the reader keeps
        // reading raw bytes, now as UTF-8 (:1136-1139).
        Switch::Utf8Raw | Switch::Encoded(Encoding::Utf8) => utf8_body(bytes).text,
        Switch::NoChange | Switch::Stop => String::new(),
        // An undefined byte ENDS the decode. The WINDOWS judge has no iconv, so its STATIC ISO8859x
        // handler's -1 maps to -3 to 0 and the grow never goes negative: NO halt, the converted
        // prefix is parsed (what probes i03/i04/i10 and c03 pin). An unusable charset number
        // (there is no ISO-8859-12) drops the tail, as every other decode failure does.
        Switch::Encoded(Encoding::Iso8859x(n)) => decode::decode_iso8859x_partial(*n, bytes)
            .map_or_else(|_| String::new(), |(decoded, _)| to_string(decoded)),
        Switch::Encoded(enc) => {
            decode::decode(*enc, bytes).map_or_else(|_| String::new(), to_string)
        }
    }
}

/// The reader's byte → text step.
///
/// A byte sequence the tree cannot hold rides on as one [`raw_marker_keep`] pair per byte: the C's
/// `htmlCurrentChar` raises INVALID_CHAR for U+DC00..U+DFFF but STILL returns the value with its
/// length (HTMLparser.c:519-521), so what each road does with it differs — the
/// text/comment/PI/script gate does NOT copy it (:3199-3204 / :3538-3541, and
/// [`crate::serialize::strip_keep_markers`] drops the pairs at those four buffers), while
/// `htmlParseHTMLAttribute` RE-ENCODES the code point and writes the very same bytes (:2832-2857),
/// so an attribute value keeps them raw (probed: `A[x\xed\xb0\x80y]`, rc 0). Its only producer
/// today is [`crate::parse::decode::decode`]'s lone-low-surrogate arm, whose INVALID UTF-8 `ED B0
/// 80` .. `ED BF BF` goes exactly that way (probed t01/t03/t05/t13/t15: `T[ab]` / `C[ab]`) — the
/// XML road keeps rejecting the document, because it runs `String::from_utf8` itself.
pub(super) fn to_string(utf8: Vec<u8>) -> String {
    match String::from_utf8(utf8) {
        Ok(text) => text,
        Err(err) => keep_unrepresentable(err.as_bytes()),
    }
}

/// [`to_string`]'s slow road: keep every well-formed run, and ride each byte the
/// run cannot hold as a keep marker. `valid_up_to` is always a character
/// boundary, and `.max(1)` keeps the walk moving when the very first byte is
/// already bad.
pub(super) fn keep_unrepresentable(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match std::str::from_utf8(&bytes[i..]) {
            Ok(rest) => {
                out.push_str(rest);
                break;
            }
            Err(err) => {
                let valid = err.valid_up_to();
                // A `valid_up_to` run is well-formed by definition.
                out.push_str(std::str::from_utf8(&bytes[i..i + valid]).unwrap_or_default());
                // The first byte the run cannot hold rides as its own marker and
                // is skipped ONE byte at a time (the walk always moves).
                let bad = i + valid;
                i = (bad + 1).min(bytes.len());
                if bad < bytes.len() {
                    out.push_str(&crate::serialize::raw_marker_keep(bytes[bad]));
                }
            }
        }
    }
    out
}

/// The text roads' drop of the keep markers.
///
/// [`to_string`] rides every byte the tree cannot hold as a
/// [`raw_marker_keep`](crate::serialize::raw_marker_keep) pair so the ATTRIBUTE
/// road can put the bytes back; the four buffers that are NOT an attribute drop
/// them here, which is the C's IS_CHAR gate (HTMLparser.c:3199-3204 text,
/// :3538-3541 comment, the PI and script gates the same). A buffer with no
/// marker is borrowed, so the common road allocates nothing.
pub(super) fn drop_keep(buf: &str) -> Cow<'_, str> {
    match crate::serialize::strip_keep_markers(buf) {
        Some(clean) => Cow::Owned(clean),
        None => Cow::Borrowed(buf),
    }
}

/// The document-start encoding decision: the regime the reader starts in and
/// how many bytes its BOM skip consumes.
///
/// [`crate::parse::decode::detect_char_encoding`] is libxml2's
/// `xmlDetectCharEncoding`, called only when no `--encoding` was given and at
/// least four bytes are left. Three outcomes:
///
/// * **A shape with no handler** (UCS-4, EBCDIC) — `xmlSwitchEncoding` reports
///   `encoding not supported: %s` and `xmlStopParser`s BEFORE `startDocument`,
///   so `ctxt->myDoc` is still NULL and `htmlDoRead` returns NULL (:6945):
///   xsltproc prints `unable to parse` and exits 6.
/// * **UTF-8** — the switch installs NO handler (parserInternals.c:1136-1139),
///   so the regime is [`Regime::Utf8Raw`]: the raw bytes are read as UTF-8, and
///   the first INVALID sequence raises `encoding_error`, which installs
///   ISO-8859-1 for the REST (probed a14/e01/e02 — [`decode::decode_utf8_lenient`]
///   models both halves).
/// * **UTF-16** — a real encoder is installed, so the regime is
///   [`Regime::Encoded`] and FROZEN: no later `<meta>` can change it.
/// * **Nothing detected** — [`Regime::Raw`]: every byte is one character until
///   the first non-ASCII one, at which point [`flow_trigger`] fires and
///   `htmlFindEncoding` decides (probed a11/d20: a plain UTF-8 file with a `é`
///   comes out as `Ã©`).
pub(super) fn sniff_html(bytes: &[u8]) -> Result<(Regime, usize), Error> {
    // The C only sniffs when at least four bytes are left (:4969), so a 3-byte
    // `EF BB BF` file is NEVER detected — its BOM is text (probe a10.html:
    // `T[ï»¿]`, not an empty document).
    let hit = if bytes.len() >= 4 {
        decode::detect_char_encoding(bytes)
    } else {
        None
    };
    let hit = match hit {
        None => return Ok((Regime::Raw, 0)),
        Some(hit) => hit,
    };
    let enc = match hit.decode_with(bytes) {
        Some(enc) => enc,
        None => {
            return Err(Error::Xml(format!("unsupported encoding: {}", hit.label())));
        }
    };
    let body = strip_bom(bytes, enc);
    let regime = match enc {
        Encoding::Utf8 => Regime::Utf8Raw,
        other => Regime::Encoded(other),
    };
    Ok((regime, bytes.len() - body.len()))
}

/// What [`decode_body`] produced for the whole resource.
#[derive(Debug)]
pub(super) struct Body {
    /// The decoded text the tree builder parses.
    pub(super) text: String,
    /// [`Regime::Utf8Raw`]: the BODY offset of the first INVALID UTF-8 sequence,
    /// where `htmlCurrentChar`'s `encoding_error` road (HTMLparser.c:533-570)
    /// installed the ISO-8859-1 ENCODER for the rest. `None` when the body is
    /// valid UTF-8, or when the regime is not Utf8Raw ([`meta_frozen`]). In front of it stands the
    /// same place in the text.
    pub(super) latin1_at: Option<(usize, usize)>,
}

/// An input that is read as UTF-8 until bytes come that are none.
pub(super) fn utf8_body(body: &[u8]) -> Body {
    if safexslt_xpath::mode::fixed() {
        // Only the wrong bytes are lost.
        let wrong = std::str::from_utf8(body).err().map(|e| e.valid_up_to());
        return Body {
            text: String::from_utf8_lossy(body).into_owned(),
            latin1_at: wrong.map(|at| (at, at)),
        };
    }
    let (mut out, at) = decode::decode_utf8_lenient_at(body);
    // Up to there the bytes are the same.
    let rest = out.split_off(at.unwrap_or(out.len()));
    let mut text = to_string(out);
    let latin1_at = at.map(|at| (text.len(), at));
    text.push_str(&to_string(rest));
    Body { text, latin1_at }
}

/// The number of input bytes in front of `at` in a text that was UTF-8. They are the same, except for
/// surrogates: each of their bytes is marked in the text.
pub(super) fn bytes_before(text: &str, at: usize) -> usize {
    let marks = text[..at].matches(crate::serialize::KEEP_PREFIX).count();
    at - marks * (crate::serialize::raw_marker_keep(0xED).len() - 1)
}

/// The whole resource decoded with the regime in force at the document start.
pub(super) fn decode_body(body: &[u8], regime: Regime) -> Result<Body, Error> {
    match regime {
        Regime::Raw => Ok(Body {
            text: decode_iso_latin_1(body)?,
            latin1_at: None,
        }),
        Regime::Utf8Raw => Ok(utf8_body(body)),
        Regime::Encoded(enc) => match decode::decode(enc, body) {
            Ok(utf8) => Ok(Body {
                text: to_string(utf8),
                latin1_at: None,
            }),
            Err(e) => Err(e),
        },
    }
}

/// What a switch says that can't convert the first character.
pub(super) const MIDSTREAM_ENC_SWITCH_ERR: &str = "switching encoding: encoder error";

/// The "nothing detected" branch as its own function: ISO-8859-1 over the whole
/// resource (see [`sniff_html`]'s last outcome).
pub(super) fn decode_iso_latin_1(bytes: &[u8]) -> Result<String, Error> {
    let utf8 = decode::decode(Encoding::Iso88591, bytes)?;
    Ok(to_string(utf8))
}

/// The two byte-order-mark skips a switch performs, in the C's order:
/// `xmlSwitchEncoding` (parserInternals.c:1096-1113) drops a leading UTF-8 BOM
/// when the parser is still at the very start and the target is UTF-8, UTF-16LE
/// or UTF-16BE; `xmlSwitchInputEncoding` (:1240-1268) then drops a UTF-16 BOM
/// matching the handler's endianness. The second can never see the same bytes as
/// the first (a UTF-8 BOM sniffs as UTF-8), so both are kept for faithfulness.
pub(super) fn strip_bom(bytes: &[u8], enc: Encoding) -> &[u8] {
    let mut body = bytes;
    if matches!(enc, Encoding::Utf8 | Encoding::Utf16Le | Encoding::Utf16Be)
        && body.starts_with(&[0xEF, 0xBB, 0xBF])
    {
        body = &body[3..];
    }
    let unit_bom: &[u8] = match enc {
        Encoding::Utf16Le => &[0xFF, 0xFE],
        Encoding::Utf16Be => &[0xFE, 0xFF],
        _ => return body,
    };
    if body.starts_with(unit_bom) {
        &body[2..]
    } else {
        body
    }
}
