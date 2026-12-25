//! A memory-safe XSLT 1.0 and EXSLT processor whose output aims to be identical to libxslt's.
//!
//! Compile a stylesheet once with [`Compiler`], then run the [`Xslt`] it answers on as many inputs as you like, from as
//! many threads as you like:
//!
//! ```
//! use safexslt::Compiler;
//!
//! let style = Compiler::new().compile(
//!     br#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
//!           <xsl:output method="text"/>
//!           <xsl:param name="greeting"/>
//!           <xsl:template match="/"><xsl:value-of select="concat($greeting, ', ', name)"/></xsl:template>
//!         </xsl:stylesheet>"#,
//! )?;
//! let output = style.run().string_param("greeting", "Hello").transform(b"<name>World</name>")?;
//! assert_eq!(output.bytes(), b"Hello, World");
//! # Ok::<(), safexslt::Failure>(())
//! ```
//!
//! # What a stylesheet may touch
//! A stylesheet and its input can name other files: `xsl:import`, `document()`, a DTD, an external entity. They are read
//! from disk unless [`Compiler::loader`] says otherwise, so give a loader when you don't trust the stylesheet or the
//! input. Nothing is ever fetched from the network. Extra result documents (`exsl:document` and its relatives) are refused
//! unless [`Run::documents`] allows them.
//!
//! # Stability
//! The items on this page are the API. The crate's other public modules and functions belong to the engine: they are
//! public for the `sxsltproc` tool and for the C library, are not shown here and can change in every release.

// `expect` stays possible: its text says why the value is always there.
#![cfg_attr(not(test), deny(clippy::unwrap_used))]

use crate::parse::parser::SecurityPrefs;
use std::fmt;

mod api;
#[doc(hidden)]
pub mod attrvt;
#[doc(hidden)]
pub mod collate;
#[doc(hidden)]
pub mod compile;
#[doc(hidden)]
pub mod crypto;
#[doc(hidden)]
pub mod debugdump;
#[doc(hidden)]
pub mod exslt_date;
#[doc(hidden)]
pub mod extensions;
#[doc(hidden)]
pub mod ioerr;
#[doc(hidden)]
pub mod load_trace;
mod local_time;
#[doc(hidden)]
pub mod locks;
#[doc(hidden)]
pub mod lookup;
#[doc(hidden)]
pub mod matcher;
#[doc(hidden)]
pub mod mirror;
#[doc(hidden)]
pub mod nonet;
#[doc(hidden)]
pub mod numbers;
#[doc(hidden)]
pub mod parse;
#[doc(hidden)]
pub mod pattern;
#[doc(hidden)]
pub mod pipeline;
#[doc(hidden)]
pub mod profile;
#[doc(hidden)]
pub mod rng;
#[doc(hidden)]
pub mod runtime;
#[doc(hidden)]
pub mod serialize;
mod stack;
mod stderr;
#[doc(hidden)]
pub mod streampat;
#[doc(hidden)]
pub mod templates;
#[doc(hidden)]
pub mod timing;
#[doc(hidden)]
pub mod tree;
#[doc(hidden)]
pub mod verbose;
#[doc(hidden)]
pub mod work;
#[doc(hidden)]
pub mod xinclude;
#[doc(hidden)]
pub mod xpointer;

pub use api::{Compiler, Document, Documents, Failure, FailureKind, Output, Run, Xslt};
pub use safexslt_xpath::mode::{Mode, fixed as is_fixed};

#[doc(hidden)]
/// The recursion caps a transform runs with: `xsltMaxDepth` /
/// `xsltMaxVars`, defined in [`runtime`] next to the defaults they come from.
pub use runtime::Limits;

#[doc(hidden)]
/// One XPath value — the shape [`runtime::TransformContext::
/// global_snapshot`] answers, so the capi's global side table can KEEP it
/// across the boundary (the [`Param`] shape below, one level up).
pub use safexslt_xpath::value::Value;

#[doc(hidden)]
/// The evaluation context a registered function sees — the XPath context node,
/// the XSLT context node, the proximity position and the context size. The
/// host-function hook ([`runtime::HostFnHook`]) names it in its signature, so
/// the capi can write its closure.
pub use safexslt_xpath::eval::FnState;

#[doc(hidden)]
/// The engine's evaluation error code — what [`runtime::HostFnHook`] answers on
/// its error side, and nothing else.
pub use safexslt_xpath::eval::EvalError;
/// The position of a context that has none, and the test of a number against a position.
pub use safexslt_xpath::eval::{NO_POSITION, is_position};

#[doc(hidden)]
/// A finished run's bytes PLUS whether libxslt opens the
/// output target at all — a childless result leaves NO file behind
/// (xsltutils.c:1746-1749). Defined in [`pipeline`] next to the code that
/// decides it.
pub use pipeline::SavedOutput;

#[doc(hidden)]
/// What [`prepare_stylesheet_front`] decided about the document xsltproc
/// was handed as the stylesheet — the EMBEDDED (`<?xml-stylesheet?>`) shape or the
/// plain one. Defined in [`pipeline`] next to the scan that decides it.
pub use pipeline::{EmbeddedStylesheet, FrontStylesheet};

#[doc(hidden)]
/// A stylesheet parameter as given on the xsltproc command line or by a
/// host through the C API.
///
/// BOTH CLI forms reach libxslt as a name plus an XPath EXPRESSION:
/// xsltproc.c:684-712 quotes a `--stringparam` value before putting it in the
/// params array (`"value"`, or `'value'` when the value itself contains a `"`),
/// so by the time it is here the two are indistinguishable — exactly like
/// libxslt's own `const char **params` (transform.c:6019-6021). The quoting is
/// the CLI's job; [`crate::runtime`] evaluates [`Self::value`] when
/// [`Self::eval`] is `true`.
#[derive(Debug, Clone)]
pub struct Param {
    /// The parameter name, still in QName form (`p:name` or `{uri}name`) —
    /// [`crate::runtime`] splits it (variables.c:1493-1522).
    pub name: String,
    /// The value: an XPath expression, or a LITERAL string when [`Self::eval`]
    /// is `false`.
    pub value: String,
    /// `true` evaluates [`Self::value`] as XPath (variables.c:1559-1617,
    /// `xsltEvalOneUserParam`); `false` stores it UNCHANGED as a string
    /// (variables.c:1648-1650, `xsltQuoteOneUserParam`'s `eval = 0`). Both CLI
    /// forms and `xsltApplyStylesheet`'s params array are the XPath road; only
    /// the C API's quoting helpers take the literal one.
    pub eval: bool,
    /// What an earlier call of a C host already did with it.
    pub before: Before,
}

#[doc(hidden)]
/// What happened to a [`Param`] before the run: a C host can give parameters one by one, and libxslt
/// reports their mistakes and computes them at that call.
#[derive(Debug, Clone, Default)]
pub enum Before {
    /// Nothing.
    #[default]
    Nothing,
    /// It was reported on, but its value has nodes and is computed again, without messages.
    Checked,
    /// It has this value.
    Known(Value),
}

impl Param {
    /// The XPath road (variables.c:1749-1755) — what the CLI and
    /// `xsltApplyStylesheet`'s params array carry.
    pub fn xpath(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            eval: true,
            before: Before::Nothing,
        }
    }

    /// The LITERAL road (variables.c:1770-1776) — `xsltQuoteOneUserParam`.
    pub fn literal(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            eval: false,
            before: Before::Nothing,
        }
    }
}

#[doc(hidden)]
/// xsltproc.c:686-705 — turn a `--stringparam` VALUE into the XPath string
/// literal xsltproc puts in the params array: `"value"`, or `'value'` when the
/// value itself contains a `"`. XPath 1.0 has no escape inside a string
/// literal, so a value holding BOTH quote characters cannot be quoted —
/// xsltproc prints `stringparam contains both quote and double-quotes !` and
/// exits 8 (:692-697), which is what [`None`] means.
///
/// NOTE the oracle's divergence: the difftest oracle hands a string parameter over through
/// libxslt's LITERAL route (`xsltQuoteOneUserParam`, `eval = 0`) instead of quoting it, so the
/// oracle accepts a value holding BOTH quote characters where xsltproc exits 8. xsltproc is the
/// target here, not the oracle's wrapper.
pub fn quote_stringparam(value: &str) -> Option<String> {
    if value.contains('"') && value.contains('\'') {
        return None;
    }
    if value.contains('"') {
        Some(format!("'{value}'"))
    } else {
        Some(format!("\"{value}\""))
    }
}

#[doc(hidden)]
/// The `--maxdepth` / `--maxvars` value rule, xsltproc.c:723-726 and
/// :732-735: the value is parsed with `sscanf("%d")` — skip leading
/// whitespace, an optional sign, then as many digits as there are — and
/// xsltproc replaces the default ONLY when a number was parsed AND the value
/// is positive (`sscanf(...) == 1` and `value > 0`). `None` means "the
/// default stands" (no digits, or a non-positive value).
///
/// The C `int` is 32-bit; glibc and MSVC clamp an overflowing `%d` to
/// `INT_MAX` / `INT_MIN` and still return 1, so a huge value clamps rather
/// than failing (a negative overflow is moot — it is not positive either way).
pub fn parse_pos_int(value: &str) -> Option<usize> {
    let trimmed = value.trim_start();
    let (negative, rest) = match trimmed.as_bytes().first() {
        Some(b'-') => (true, &trimmed[1..]),
        Some(b'+') => (false, &trimmed[1..]),
        _ => (false, trimmed),
    };
    // sscanf consumes digits until the first non-digit — trailing garbage is
    // fine ("5x" parses as 5); a sign with no digit after it is not a number.
    let digits = &rest[..rest
        .bytes()
        .position(|b| !b.is_ascii_digit())
        .unwrap_or(rest.len())];
    if digits.is_empty() {
        return None; // sscanf returned 0 (or EOF): no number at all.
    }
    let magnitude: i64 = digits.parse().unwrap_or(i64::MAX);
    let magnitude = magnitude.min(i32::MAX as i64); // the C `int` clamp.
    let signed = if negative { -magnitude } else { magnitude };
    if signed <= 0 {
        return None; // xsltproc.c:724/733 — only a POSITIVE value applies.
    }
    Some(signed as usize)
}

#[doc(hidden)]
/// xsltproc's `-o` argument → the string libxslt keeps as `ctxt->outputFile`. xsltproc.c:570-579
/// canonicalises the argument with
/// `xmlCanonicPath` on **Windows/Cygwin builds only**
/// (`#if defined(_WIN32) || defined(__CYGWIN__)`); every other build uses the
/// argument verbatim (`xmlStrdup`). The canonicalised string is the base a
/// document element's relative `@href` resolves against (transform.c:3468) and
/// the name handed to `xsltSaveResultToFilename`, so on Windows a
/// `C:\out.xml` becomes the one-slash `file:/C:/out.xml` and a relative href
/// lands BESIDE it instead of in the cwd.
pub fn canonic_output(arg: &str) -> String {
    if cfg!(windows) {
        parse::parser::canonic_path(arg)
    } else {
        arg.to_string()
    }
}

#[doc(hidden)]
/// The filesystem path libxml2 OPENS for `filename` — the CLI's `-o` road.
///
/// `xsltSaveResultToFilename` reaches `xmlFileOpenW` (xmlIO.c:884-922), so the name is translated by
/// [`crate::parse::parser::output_uri_to_path`], like that of a document element's file:
///
/// * `file:///o.txt` names `o.txt` in the CURRENT DIRECTORY on Windows, not
///   `/o.txt` — the drive root, which cannot be written. The oracle writes
///   `o.txt` and answers rc 0; we answered rc 11 + two `Permission denied`.
/// * there is NO `file:/` arm, so xsltproc.c:575's canonicalised `C:\out.xml`
///   (`file:/C:/out.xml`) reaches `_wfopen` VERBATIM and FAILS on both sides.
/// * the `%XX` decoding is GONE here: it already happened one level up, in
///   `output_candidates` below, so `FILE:///my%20dir/o.xml` (a scheme that is
///   not exactly `file`, hence never unescaped) keeps its literal `%20`.
pub fn open_path(filename: &str) -> String {
    parse::parser::output_uri_to_path(filename)
}

#[doc(hidden)]
/// The NAMES the output open tries, in order, for `filename`.
///
/// `__xmlOutputBufferCreateFilename` (2.11.9 xmlIO.c:2638-2690) parses the name
/// and, when the parse succeeds and the scheme is NULL or exactly `file`,
/// URI-unescapes it and opens THAT first; the RAW name is only the fallback
/// (:2696-2727, "If this failed try with a non-escaped URI this may be a strange
/// filename"). [`crate::parse::parser::output_unescaped_name`] is that
/// predicate, and it answers `None` for a name that does not parse as a URI
/// reference or carries a scheme other than `file` — then this list holds the
/// raw name ALONE.
///
/// The two entries can be the SAME string (a name carrying no escape), and the C
/// really does open it twice, so nothing is deduplicated here. A document
/// element's `@href` reaches the same rule through [`crate::runtime`]'s
/// `write_output_file`; the CLI's `-o` road reaches it through `file_target`.
pub fn output_candidates(filename: &str) -> Vec<String> {
    let mut names = Vec::with_capacity(2);
    if let Some(unescaped) = crate::parse::parser::output_unescaped_name(filename) {
        names.push(unescaped);
    }
    names.push(filename.to_string());
    names
}

#[doc(hidden)]
/// Whether the output open BREAKS at an HTTP candidate, so the
/// run fails at the PUT and NO file is ever written.
///
/// `__xmlOutputBufferCreateFilename` walks its candidates IN ORDER and, for each one, the output
/// callbacks in REVERSE (:2675-2690). Only TWO are registered (:2263-2268): `xmlFileMatch` at index
/// 0 and `xmlIOHTTPMatch` at index 1, so the reverse walk asks HTTP FIRST — and `xmlFileMatch`
/// (:785-788) answers 1 for EVERY name, the file handler being the fallback that is never reached
/// once HTTP took the name. `xmlIOHTTPOpenW` (:1788-1836) "opens" a MEMORY buffer that ALWAYS
/// succeeds, so `context != NULL` and the loop BREAKS: the candidate after it is never tried. For
/// `-o "%68ttp%3A%2F%2Fx"` that is the RAW name (probed: rc 11, NO file).
///
/// The test runs on the candidate NAME, never on the filesystem path it translates to:
/// `file:/http://x` decodes to `http://x`, yet its name is not http-matched, so BOTH of its
/// candidates reach `xmlFileOpenW` and each answers an `I/O error` line (probed: rc 11 + TWO
/// lines).
///
/// `any` names the same candidate the C breaks at: unescaping cannot change a
/// LITERAL byte, so a RAW name whose first seven bytes are `http://` unescapes to
/// a name with the same seven bytes — the unescaped candidate is tried FIRST and
/// matches too.
pub fn output_stops_at_http(filename: &str) -> bool {
    output_candidates(filename)
        .iter()
        .any(|candidate| crate::ioerr::is_http_output_name(candidate))
}

#[doc(hidden)]
/// Whether libxml2 writes the output to STDOUT instead of to a file. `xmlOutputDefaultOpen`
/// (xmlIO.c:1271-1272) is the
/// ONLY open that special-cases a name: `if (!strcmp(filename, "-"))
/// fd = dup(STDOUT_FILENO);` — so `xsltproc -o -` prints the result and
/// creates NO file. The comparison runs on the string libxslt was handed (the
/// canonicalised `-o` argument), BEFORE `xmlConvertUriToPath`, so `-o file:-`
/// stays an ordinary — and broken — filename.
///
/// The string compared is the one `xmlOutputBufferCreateFilename` (xmlIO.c:1655-1667) built — a
/// name carrying NO scheme is URI-unescaped FIRST, so a document element's `href="%2D"` reaches the
/// strcmp as "-" and prints to stdout too (probed: `%2D` → stdout, `file:%2D` → an ordinary file).
/// A scheme-bearing name is never unescaped, and no scheme-bearing name can unescape to a bare "-"
/// (that would need the three bytes `%2D`), so testing the unescaped form covers both arms without
/// a scheme test of its own.
pub fn is_stdout_output(filename: &str) -> bool {
    if filename == "-" {
        return true;
    }
    parse::parser::uri_unescape(filename) == "-"
}

#[doc(hidden)]
/// Create every directory missing along an output name ([`parse::parser::create_write_dirs`]).
/// libxslt runs `xsltCheckWrite` BEFORE it opens an output file, so `xsltproc -o sub/dir/out.xml`
/// and an `xsl:document href="sub/dir/o.xml"` both leave the folders behind: the folders appear
/// even when NOTHING is written — a childless result, or `append="yes"` over an empty tree.
///
/// `false` means a `mkdir` FAILED, which the two callers treat differently (see
/// [`parse::parser::create_write_dirs`]).
pub fn create_write_dirs(filename: &str) -> bool {
    parse::parser::create_write_dirs(filename)
}

#[doc(hidden)]
#[derive(Debug)]
pub enum Error {
    Xml(String),
    /// A document that is NOT well-formed AND for which libxml2
    /// printed its `parser error :` block. `0` is EXACTLY the code [`Error::Xml`]
    /// would carry (the parser's own diagnostic — the CLI never prints it), and
    /// `1` is the block's ROWS: `{uri}:{line}: parser error : <msg>`, the source
    /// line and the caret ([`crate::runtime::parser_error_rows`]).
    ///
    /// The block belongs to the PARSE, so it is printed AT THE PARSE SITE
    /// (the precedent) — BEFORE the CLI's own
    /// `cannot parse %s` / `unable to parse %s` pair, which is what
    /// xsltproc.c:837-840 / :874-878 write after `xmlReadFile` answered NULL.
    /// A failure whose site is not ported yet carries plain [`Error::Xml`] and
    /// prints no block.
    XmlBlock(String, Vec<String>),
    Stylesheet(String),
    Runtime(String),
    /// The STYLESHEET document failed to parse — xsltproc prints
    /// `cannot parse %s` and exits 4 (xsltproc.c:837-840; `xmlReadFile` returned
    /// NULL for the same reason). sxsltproc prints the diagnostic itself, so the
    /// text carries NO category prefix.
    StylesheetParse(String),
    /// The INPUT document failed to parse — xsltproc prints
    /// `unable to parse %s` and exits 6 (xsltproc.c:874-878).
    InputParse(String),
    /// The transform ended with `XSLT_STATE_STOPPED` — the result
    /// is nulled (transform.c:6173) and xsltproc exits 10 (xsltproc.c:393-394)
    /// after `no result for %s` (:403-405). The text is what libxslt's error
    /// handler printed for the stop (xsltutils.c:522 / xsltTransformError) —
    /// VERBATIM, trailing newline included where the C format string has one;
    /// an EMPTY text means nothing was printed (an empty terminating message,
    /// templates.c:223-224 → xsltutils.c:519 skipped).
    Stopped(String),
    /// A HIGH surrogate followed by a NON-low unit MID-STREAM — the C
    /// conversion returns -2 KEEPING the converted prefix (encoding.c:551-555).
    /// The payload is that prefix's UTF-8 bytes plus the bad pair's BYTE offset
    /// within the decoded input slice (the HTML road needs it to
    /// place the chunk-accurate halt — the EMPTY regime iff the offset is early).
    /// The XML road rejects the document exactly like the plain [`Error::Xml`]
    /// this variant replaced (rc 6, wrapped into [`Error::InputParse`] /
    /// [`Error::StylesheetParse`] at the parse sites); the HTML road INTERCEPTS it
    /// ([`crate::parse::html::builder`]).
    Utf16MidStreamBadPair(Vec<u8>, usize),
    /// XInclude processing FAILED on the document —
    /// `xmlXIncludeProcessFlags` answered -1 (xinclude-2.11.9.c:2380-2395, any
    /// `nbErrors > 0`), so xsltproc.c:355-358 sets `errorno = 6` and RETURNS:
    /// the input is skipped and nothing is written for it.
    ///
    /// The full stderr row — libxml2's
    /// `<doc->URL>:<line>: element include: XInclude error : ` prefix INCLUDED —
    /// is printed at RECORD time inside [`crate::xinclude`] (the handler runs at
    /// `xmlXIncludeErr`, xinclude-2.11.9.c:1166), and the CLI's arm is SILENT:
    /// xsltproc.c:355-358 prints nothing at the end of a failed pass. The text
    /// here is the bare message, kept for the propagation and the unit tests.
    XInclude(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // The block is NOT part of the message — it is printed
            // at the parse site, so Display keeps [`Error::Xml`]'s wording.
            Error::Xml(m) => write!(f, "XML error: {m}"),
            Error::XmlBlock(m, _) => write!(f, "XML error: {m}"),
            Error::Stylesheet(m) => write!(f, "stylesheet error: {m}"),
            Error::Runtime(m) => write!(f, "runtime error: {m}"),
            // The CLI prints these texts the way libxslt's handler would,
            // so they display verbatim — no category prefix.
            Error::StylesheetParse(m) => write!(f, "{m}"),
            Error::InputParse(m) => write!(f, "{m}"),
            Error::Stopped(m) => write!(f, "{m}"),
            Error::XInclude(m) => write!(f, "{m}"),
            // The wording the plain `Error::Xml` carried before the
            // variant existed — the wrapped text stays byte-identical.
            Error::Utf16MidStreamBadPair(_, _) => {
                write!(f, "XML error: invalid UTF-16 surrogate pair")
            }
        }
    }
}

impl std::error::Error for Error {}

impl Error {
    /// The message text WITHOUT the CLI category prefix
    /// [`fmt::Display`] adds — what libxslt's error handler printed (the default
    /// `xsltGenericError` → stderr, xsltutils.c). sxsltproc prints this on failure
    /// so its stderr matches xsltproc's, not our own labels; xsltproc never
    /// prints "runtime error: ..." or "stylesheet error: ...".
    pub fn verbatim(&self) -> &str {
        match self {
            Error::Xml(m)
            | Error::XmlBlock(m, _)
            | Error::Stylesheet(m)
            | Error::Runtime(m)
            | Error::StylesheetParse(m)
            | Error::InputParse(m)
            | Error::Stopped(m)
            | Error::XInclude(m) => m,
            // The text the plain `Error::Xml` carried before.
            Error::Utf16MidStreamBadPair(_, _) => "invalid UTF-16 surrogate pair",
        }
    }
}

#[doc(hidden)]
/// libxslt's `xsltPrintErrorContext` (xsltutils.c:666-728): the
/// context line the error handler prints BEFORE a transform error's message
/// (`xsltTransformError` calls it at :780, before `error(errctx, "%s", str)`).
///
/// `kind` is the message type — `"runtime error"` whenever a transform context is
/// present (:702-703), `"compilation error"`/`"compilation warning"` otherwise.
/// `file`, `line` and `name` come from the current instruction node (:687-699):
/// `node->doc->URL`, `xmlGetLineNo(node)` and `node->name`. The branch selection
/// (:715-727) prints whichever of the three are available, in this order:
/// file+line+name, file+name, file+line, file, name, or the bare `kind`. A line of
/// `0` (an entity-spliced node, or no node) counts as "not available".
pub fn error_context_line(kind: &str, file: Option<&str>, line: u32, name: Option<&str>) -> String {
    match (file, line, name) {
        (Some(f), l, Some(n)) if l != 0 => format!("{kind}: file {f} line {l} element {n}"),
        (Some(f), _, Some(n)) => format!("{kind}: file {f} element {n}"),
        (Some(f), l, None) if l != 0 => format!("{kind}: file {f} line {l}"),
        (Some(f), _, None) => format!("{kind}: file {f}"),
        (None, _, Some(n)) => format!("{kind}: element {n}"),
        (None, _, None) => kind.to_string(),
    }
}

#[doc(hidden)]
/// Transform `input` with `stylesheet` and return the serialized result bytes,
/// exactly as `xsltproc` would write them.
///
/// `base_uri_*` are the file paths used to resolve `document()`, `xsl:import`
/// and `xsl:include`. Currently only the canonical identity transform runs
/// ([`pipeline`]); every other stylesheet returns an error.
pub fn transform(
    stylesheet: &[u8],
    base_uri_stylesheet: &str,
    input: &[u8],
    base_uri_input: &str,
    params: &[Param],
) -> Result<Vec<u8>, Error> {
    transform_with_limits(
        stylesheet,
        base_uri_stylesheet,
        input,
        base_uri_input,
        params,
        Limits::default(),
    )
}

#[doc(hidden)]
/// [`transform`] with the caller's recursion caps (sxsltproc's
/// `--maxdepth` / `--maxvars`; libxslt's `xsltNewTransformContext` copies the
/// globals onto every context, transform.c:609/625).
pub fn transform_with_limits(
    stylesheet: &[u8],
    base_uri_stylesheet: &str,
    input: &[u8],
    base_uri_input: &str,
    params: &[Param],
    limits: Limits,
) -> Result<Vec<u8>, Error> {
    transform_with_output(
        stylesheet,
        base_uri_stylesheet,
        input,
        base_uri_input,
        params,
        limits,
        None,
    )
    .map(|saved| saved.bytes)
}

#[doc(hidden)]
/// [`transform_with_limits`] with xsltproc's `-o` path.
/// xsltproc canonicalises it before handing it to libxslt (xsltproc.c:575
/// `xmlCanonicPath`) and libxslt stores it as `ctxt->outputFile`
/// (transform.c:5890-5893), the base a document element's relative @href
/// resolves against (transform.c:3468). `None` = no `-o`, i.e. a NULL base.
///
/// The result is a [`SavedOutput`] — the CLI needs to
/// know whether libxslt OPENS the target, because a childless result makes
/// `xsltSaveResultToFilename` return before `xmlOutputBufferCreateFilename`
/// (xsltutils.c:1746-1749) and leaves NO file behind.
pub fn transform_with_output(
    stylesheet: &[u8],
    base_uri_stylesheet: &str,
    input: &[u8],
    base_uri_input: &str,
    params: &[Param],
    limits: Limits,
    output_uri: Option<&str>,
) -> Result<SavedOutput, Error> {
    run_on_deep_stack(move || {
        pipeline::run_with_limits(
            stylesheet,
            base_uri_stylesheet,
            input,
            base_uri_input,
            params,
            limits,
            output_uri,
        )
    })
}

#[doc(hidden)]
/// The STYLESHEET half of [`transform_with_output`] on its own —
/// parse + compile + the top-level check, and nothing else. xsltproc runs
/// exactly this before its input loop (xsltproc.c:818-861, then :870-884), so
/// sxsltproc compiles the stylesheet ONCE per run and hands the same value to
/// every input: `xsltproc style.xsl` with NO input still reports a stylesheet
/// that does not compile (exit 5, :850-861) and exits 0 with NO output when it
/// does (:870's loop has nothing to iterate).
///
/// It runs on [`TRANSFORM_STACK`] like every other entry point, and the compiled
/// stylesheet crosses back to the calling thread, so everything inside it must be
/// `Send` + `Sync` ; that is why a pattern's namespace scope is an `Arc`.
/// `a_compiled_stylesheet_is_send_and_sync` (pipeline.rs tests) pins it: a future
/// `Rc` inside a compiled stylesheet fails the build, not the CLI.
pub fn prepare_stylesheet(
    stylesheet: &[u8],
    base_uri_stylesheet: &str,
) -> Result<compile::Stylesheet, Error> {
    run_on_deep_stack(move || {
        pipeline::prepare(
            stylesheet,
            base_uri_stylesheet,
            crate::parse::XSLT_PARSE_OPTIONS,
        )
    })
}

#[doc(hidden)]
/// [`prepare_stylesheet`] PLUS the EMBEDDED (`<?xml-stylesheet?>`)
/// stylesheet — xsltproc.c:842-848's `xsltLoadStylesheetPI(style)` between the
/// parse (:818) and the compile (:850).
///
/// When the document xsltproc was handed as the STYLESHEET carries a
/// `<?xml-stylesheet type="text/xsl" href="...">` PI in its prolog, the C loads
/// the REFERENCED document as the stylesheet and then runs
/// `xsltProcess(style, cur, argv[i])`: the PI-bearing document is the INPUT and
/// the href is the STYLESHEET, and `goto done` means the input loop NEVER runs.
/// [`FrontStylesheet::Embedded`] tells the CLI exactly that; [`FrontStylesheet::
/// Plain`] is today's shape (no PI, or a PI whose href did not load).
///
/// The difference from [`prepare_stylesheet`] is the PI scan ONLY: libxslt puts
/// it in xsltproc.c, not in the library, so `transform()` over a PI-bearing
/// document still compiles that document itself.
///
/// `opts` is xsltproc's `options` global (xsltproc.c:84, replaced by
/// `--novalid` / `--nodtdattr` at :759-762) — the set :818 hands to
/// `xmlReadFile`. The EMBEDDED href document does NOT take it: libxslt loads
/// that one with the FIXED [`crate::parse::XSLT_PARSE_OPTIONS`] (documents.c:449,
/// xslt.c:6794), exactly like `xsl:import` (imports.c:163).
///
/// `xincludestyle` is xsltproc's `--xincludestyle` (xsltproc.c:664-670)
/// — the STYLESHEET document itself goes through
/// `xmlXIncludeProcessFlags(style, XSLT_PARSE_OPTIONS)` between the read (:818)
/// and `xsltLoadStylesheetPI` (:821-834), whose return value the C ignores.
pub fn prepare_stylesheet_front(
    stylesheet: &[u8],
    base_uri_stylesheet: &str,
    opts: crate::parse::ParseOptions,
    xincludestyle: bool,
) -> Result<pipeline::FrontStylesheet, Error> {
    run_on_deep_stack(move || {
        pipeline::prepare_front_xi(stylesheet, base_uri_stylesheet, opts, xincludestyle)
    })
}

#[doc(hidden)]
/// The zero-input half of xsltproc's front-end. xsltproc.c
/// compiles the stylesheet ONCE (:818-861 `xsltParseStylesheetDoc`) and guards the
/// input loop with `cur->errors == 0` (:870) — so a stylesheet whose ONLY failure
/// is caught while the stylesheet is PARSED exits 5 even with NO input positional.
/// libxslt's parse-time number-compile is exactly what our engine-start walk is, so
/// this runs [`crate::runtime::validate_engine`] over the compiled style and lets
/// the CLI report the load diagnostics; see that function for the probe.
pub fn validate_engine(style: &compile::Stylesheet) -> Result<(), Error> {
    run_on_deep_stack(move || crate::runtime::validate_engine(style))
}

#[doc(hidden)]
/// [`transform_with_output`] over a stylesheet [`prepare_stylesheet`] already
/// compiled: the INPUT-and-output half, run once per input. The
/// borrow crosses into the worker thread, so [`compile::Stylesheet`] must also
/// be `Sync` — it is, being plain data.
/// `encoding` is xsltproc's `--encoding` hint: `None` is the C's NULL
/// (xsltproc.c:818 reads the stylesheet with no hint, and an input's is the
/// `encoding` global set at :611-613). It only changes how the INPUT bytes are
/// decoded — see [`crate::parse::parser::parse_at_encoded`].
///
/// `opts` is the SAME `options` global, which :328-330 hands to `xmlReadFile`/`xmlReadFd` for every
/// INPUT — so the input's own DOCTYPE is parsed under the command line's choice (`--novalid` /
/// `--nodtdattr` drop the ATTLIST defaults). The HTML road ([`transform_prepared_html`]) takes the
/// same set for the context: the HTML parser never reads an ATTLIST (its DOCTYPE is skipped as
/// bogus, HTMLparser.c:3563-3571) and its default SAX handler has no externalSubset (SAX2.c:2803),
/// but xsltproc.c:379/:448 install the options on the context whatever the reader was.
///
/// `xinclude` is xsltproc's `--xinclude` — [`crate::xinclude::process`]
/// runs on the parsed input between the read and the transform
/// (xsltproc.c:342-361), with the FIXED [`crate::parse::XSLT_PARSE_OPTIONS`].
#[allow(clippy::too_many_arguments)]
/// `sec` is the security block xsltproc.c:550-551 installs
/// application-wide (its slots filled at :629-646 by `--nowrite` / `--nomkdir` /
/// `--writesubtree`). `xsltNewTransformContext` copies it onto every context
/// (transform.c:697) and `xsltDocumentElem` checks each output name against it
/// (transform.c:3488-3499) BEFORE the file is written.
pub fn transform_prepared(
    style: &compile::Stylesheet,
    input: &[u8],
    base_uri_input: &str,
    params: &[Param],
    limits: Limits,
    output_uri: Option<&str>,
    encoding: Option<&str>,
    opts: crate::parse::ParseOptions,
    xinclude: xinclude::Scope,
    sec: &SecurityPrefs,
) -> Result<SavedOutput, Error> {
    run_on_deep_stack(move || {
        pipeline::run_prepared_encoded(
            style,
            input,
            base_uri_input,
            params,
            limits,
            output_uri,
            encoding,
            opts,
            xinclude,
            sec,
        )
    })
}

#[doc(hidden)]
/// [`transform_prepared`] for an input the HTML reader parsed:
/// xsltproc's `--html` routes EVERY input positional through
/// `htmlReadFile`/`htmlReadFd` (xsltproc.c:314-334) while the stylesheet stays
/// XML (:818). There is no base URI to carry — libxml2 records the file name on
/// the parser's INPUT stream (htmlCtxtReadFile :7169), never on the document,
/// and an HTML document's base comes from a `<base href>` element instead
/// (tree.c:5425-5445). The only `Err` is an encoding libxml2 cannot convert
/// (UCS-4, EBCDIC — probed rc 6, `unable to parse`, no output); an HTML parse
/// error is printed with the name `file` and the tree is handed back anyway.
///
/// `encoding` is xsltproc's `--encoding` argument and `road` is
/// the reader the C used for it (xsltproc.c:328-330: htmlReadFile for a file
/// name, htmlReadFd for `-`). See [`crate::parse::html::builder::html_parse_bytes`].
/// `opts` is the SAME `options` global as [`transform_prepared`]'s:
/// xsltproc.c:379/:448 install it on the transform context through
/// `xsltSetCtxtParseOptions` regardless of which reader produced the input, so
/// it governs the `document()` loads made DURING the run. The HTML reader itself
/// ignores those bits (its DOCTYPE is skipped as bogus, HTMLparser.c:3563-3571).
#[allow(clippy::too_many_arguments)]
pub fn transform_prepared_html(
    style: &compile::Stylesheet,
    input: &[u8],
    params: &[Param],
    limits: Limits,
    output_uri: Option<&str>,
    encoding: Option<&str>,
    road: crate::parse::html::builder::HintRoad,
    file: Option<&str>,
    opts: crate::parse::ParseOptions,
    xinclude: xinclude::Scope,
    sec: &SecurityPrefs,
) -> Result<SavedOutput, Error> {
    run_on_deep_stack(move || {
        pipeline::run_prepared_html(
            style, input, params, limits, output_uri, encoding, road, file, opts, xinclude, sec,
        )
    })
}

#[doc(hidden)]
/// [`transform_prepared`] for xsltproc's `--debug` (the C's
/// `debug` counter, xsltproc.c:562-563): `xsltProcess` runs
/// `xmlDebugDumpDocument(stdout, res)` INSTEAD of the save
/// (xsltproc.c:407-437 — the dump REPLACES both `xsltSaveResultToFile` and the
/// `cur->methodURI` refusal, which sit in the non-debug `else`), so this road
/// answers the RESULT document plus its head facts ([`pipeline::DebugResult`])
/// instead of [`SavedOutput`]. Every other parameter means exactly what it does
/// in [`transform_prepared`]; the CLI only takes this road when the result goes
/// to stdout without `--noout` (`output == NULL && !noout`, xsltproc.c:403-410).
#[allow(clippy::too_many_arguments)]
pub fn transform_prepared_debug(
    style: &compile::Stylesheet,
    input: &[u8],
    base_uri_input: &str,
    params: &[Param],
    limits: Limits,
    output_uri: Option<&str>,
    encoding: Option<&str>,
    opts: crate::parse::ParseOptions,
    xinclude: xinclude::Scope,
    sec: &SecurityPrefs,
) -> Result<pipeline::DebugResult, Error> {
    run_on_deep_stack(move || {
        pipeline::run_prepared_encoded_debug(
            style,
            input,
            base_uri_input,
            params,
            limits,
            output_uri,
            encoding,
            opts,
            xinclude,
            sec,
        )
    })
}

#[doc(hidden)]
/// [`transform_prepared_html`] for the `--debug` road: the same
/// split on the HTML reader (`--html` routes every INPUT through
/// htmlReadFile/htmlReadFd, xsltproc.c:314-334, while the STYLESHEET stays XML).
#[allow(clippy::too_many_arguments)]
pub fn transform_prepared_html_debug(
    style: &compile::Stylesheet,
    input: &[u8],
    params: &[Param],
    limits: Limits,
    output_uri: Option<&str>,
    encoding: Option<&str>,
    road: crate::parse::html::builder::HintRoad,
    file: Option<&str>,
    opts: crate::parse::ParseOptions,
    xinclude: xinclude::Scope,
    sec: &SecurityPrefs,
) -> Result<pipeline::DebugResult, Error> {
    run_on_deep_stack(move || {
        pipeline::run_prepared_html_debug(
            style, input, params, limits, output_uri, encoding, road, file, opts, xinclude, sec,
        )
    })
}

#[doc(hidden)]
/// The stack the transform runs on. libxslt stops a runaway
/// `xsl:apply-templates` at `xsltMaxDepth` = 3000 nested calls
/// (transform.c:72), and the engine's own recursion budget is sized for that
/// limit — but a Rust frame per level costs far more than libxslt's C frame,
/// so on the default 2 MiB thread stack the 3000th level OVERFLOWS (a
/// `STATUS_STACK_OVERFLOW` abort) instead of reaching the depth check at
/// transform.c:2360. Every transform therefore runs on a thread with this much
/// stack. Measured on this engine (debug build, the worst case): 3000 levels
/// overflow at 16 MiB and complete at 32 MiB, i.e. ~5-10 KiB per level; a
/// release build is far smaller. 64 MiB leaves the headroom for the XPath
/// evaluator (its own limit is 1000/5000 nested frames,
/// safexslt-xpath eval.rs:530-534), the serializer and nested `document()`
/// loads, and it is the same reservation the xpath crate already uses for its
/// recursion-limit tests (eval.rs:3554, parser.rs:1375).
///
/// Public: the C ABI spawns its OWN worker (it also dispatches host callbacks
/// from the caller's thread — see `safexslt-capi`'s pump), so it sizes the
/// thread with this constant too.
pub const TRANSFORM_STACK: usize = 64 * 1024 * 1024;

#[doc(hidden)]
/// The process-wide settings a run's worker thread must inherit.
///
/// They are thread-locals the CLI installs on the CALLING thread (xsltproc.c's
/// `--path`, `srand`, `--nonet`, `-v`, `--load-trace`, `--profile`), and the
/// engine's loads and template counters fire on the worker — so the worker
/// needs the values the caller had. Captured HERE (the caller's thread) and
/// installed by [`install_run_globals`] on whichever thread runs the transform.
#[derive(Debug, Clone)]
pub struct RunGlobals {
    paths: Vec<String>,
    rng: crate::rng::Rng,
    nonet: bool,
    verbose: bool,
    load_trace: bool,
    profile: bool,
    mode: Mode,
}

#[doc(hidden)]
/// Capture the process-wide globals on the CALLING thread, for a run that is
/// about to move to another thread. Read the thread-locals HERE — the worker
/// starts with empty ones.
pub fn capture_run_globals() -> RunGlobals {
    RunGlobals {
        paths: crate::parse::search::search_paths(),
        rng: crate::rng::capture(),
        nonet: crate::nonet::nonet(),
        verbose: crate::verbose::verbose(),
        load_trace: crate::load_trace::load_trace(),
        profile: crate::profile::profile(),
        mode: Mode::current(),
    }
}

#[doc(hidden)]
/// Install the captured globals AND the stack-usage anchor on the CURRENT
/// thread: [`crate::stack::install_anchor`] takes its top frame here, so the
/// guard measures this thread's run from the installation point down.
pub fn install_run_globals(globals: &RunGlobals) {
    crate::stack::install_anchor();
    crate::parse::search::set_search_paths(globals.paths.clone());
    crate::rng::install(globals.rng);
    crate::nonet::set_nonet(globals.nonet);
    crate::verbose::set_verbose(globals.verbose);
    crate::parse::parser::note_not_opened("", ""); // nothing yet
    crate::load_trace::set_load_trace(globals.load_trace);
    crate::profile::set_profile(globals.profile);
    globals.mode.stay();
}

#[doc(hidden)]
/// The most stack that this thread's run used, as far as its recursion sites know.
pub fn deepest_stack() -> usize {
    crate::stack::deepest()
}

thread_local! {
    /// Whether this is the thread of [`on_one_deep_stack`], and no run is using its stack.
    static FREE_DEEP_STACK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[doc(hidden)]
/// Run a whole program on one thread with a large stack: the engine's runs in it take that stack, one after the other,
/// and don't start threads of their own. A start costs as much as a small transformation.
pub fn on_one_deep_stack<T: Send>(program: impl FnOnce() -> T + Send) -> T {
    use crate::locks::LockAnyway;
    let work = std::sync::Mutex::new(Some(program));
    let take = || work.lock_anyway().take().expect("nobody took it yet");
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().stack_size(TRANSFORM_STACK);
        let started = thread.spawn_scoped(scope, || {
            FREE_DEEP_STACK.set(true);
            take()()
        });
        match started {
            Ok(thread) => thread
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
            Err(_) => take()(),
        }
    })
}

#[doc(hidden)]
/// Run `f` on a [`TRANSFORM_STACK`]-sized thread.
///
/// Two degradations are deliberate, so that a machine that cannot give us the
/// reservation still produces today's behaviour instead of a new failure:
/// * if the thread cannot be spawned, `f` runs on the CALLING thread;
/// * if `f` panics, the panic message has already been printed by the hook in
///   the worker thread, and we re-panic here so the process still aborts with
///   the same exit code as before (a panic must not turn into a silent error).
///
/// A Rust frame per recursion level costs far more than libxslt's C frame, so a
/// runaway recursion — bug-201, a `func:function` whose param `select` calls
/// itself — OVERFLOWED the host's thread stack before the depth guard at 3000
/// could fire; every entry point therefore rides the worker so the guard is
/// reached on the 64 MiB stack it is sized for and the run errors cleanly.
///
/// The C ABI does NOT use this entry: it rides
/// [`crate::runtime::apply_stylesheet_with_opts`] directly (it needs the
/// context's parse options / xinclude / security block, which the pipeline
/// entry points do not take) and has its OWN workers with
/// [`TRANSFORM_STACK`], because host callbacks must run on the CALLER's thread
/// (libxslt calls them from the thread that entered the transform) — the
/// worker only carries the engine walk. It captures the globals with
/// [`capture_run_globals`] and installs them with [`install_run_globals`].
pub fn run_on_deep_stack<F, T>(f: F) -> T
where
    F: FnOnce() -> T + Send,
    T: Send,
{
    if FREE_DEEP_STACK.replace(false) {
        // The same start as on a thread of its own.
        install_run_globals(&capture_run_globals());
        let value = f();
        FREE_DEEP_STACK.set(true);
        return value;
    }
    // The slot lives in THIS frame (not inside the scope) so the worker closure
    // can borrow it for the scope's lifetime, and so a FAILED spawn still
    // leaves the work reachable for the fallback below.
    let work = std::sync::Mutex::new(Some(f));
    // The process-wide settings (xsltproc.c's --path, srand, --nonet, -v,
    // --load-trace, --profile) are thread-locals the worker starts empty, and
    // the engine's loads and counters fire on the worker — capture them HERE
    // (the caller's thread) and install them on whichever thread runs `f`.
    let globals = capture_run_globals();
    // The generator comes back with the result: the C's sequence goes on in the next
    // document (xsltproc.c:538 seeds once for all of them).
    let run = |slot: &std::sync::Mutex<Option<F>>| -> (T, crate::rng::Rng) {
        install_run_globals(&globals);
        let f = slot
            .lock()
            .expect("transform work slot")
            .take()
            .expect("transform work not taken yet");
        (f(), crate::rng::capture())
    };
    let (value, rng) = std::thread::scope(|s| {
        let spawned = std::thread::Builder::new()
            .stack_size(TRANSFORM_STACK)
            .spawn_scoped(s, || run(&work));
        match spawned {
            Ok(handle) => match handle.join() {
                Ok(value) => value,
                Err(_) => panic!("transform thread panicked"),
            },
            // The reservation failed (a machine that cannot give us 64 MiB):
            // run on the calling thread rather than inventing a new failure out
            // of a stack-size problem.
            Err(_) => run(&work),
        }
    });
    crate::rng::install(rng);
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_on_one_stack_starts_no_other_threads() {
        let here = || std::thread::current().id();
        let caller = here();
        on_one_deep_stack(|| {
            let program = here();
            assert_ne!(program, caller);
            for _ in 0..2 {
                let (run, inner) = run_on_deep_stack(|| (here(), run_on_deep_stack(here)));
                assert_eq!(run, program);
                // The stack is in use then.
                assert_ne!(inner, program);
            }
        });
        assert_ne!(run_on_deep_stack(here), caller);
    }

    #[test]
    fn stopped_and_parse_errors_display_and_read_verbatim() {
        // The CLI prints these texts the way libxslt's handler
        // would — no category prefix (xsltproc never prints "runtime error: ...").
        let e = Error::Stopped("xsltApplySequenceConstructor: stop\n".into());
        assert_eq!(e.to_string(), "xsltApplySequenceConstructor: stop\n");
        assert_eq!(e.verbatim(), "xsltApplySequenceConstructor: stop\n");
        // An empty Stopped text means libxslt printed NOTHING (an empty
        // terminating message) — the CLI must not invent a line for it.
        assert_eq!(Error::Stopped(String::new()).verbatim(), "");
        assert_eq!(Error::StylesheetParse("bad".into()).verbatim(), "bad");
        assert_eq!(Error::InputParse("bad".into()).verbatim(), "bad");
    }

    #[test]
    fn error_context_line_reproduces_xslt_print_error_context() {
        // xsltutils.c:715-727 branch selection, in order.
        // All three present → the full line the judge prints for a refused write.
        assert_eq!(
            error_context_line("runtime error", Some("style.xsl"), 5, Some("document")),
            "runtime error: file style.xsl line 5 element document"
        );
        // file + name, line == 0 (an entity-spliced node) → "file … element …".
        assert_eq!(
            error_context_line("runtime error", Some("style.xsl"), 0, Some("document")),
            "runtime error: file style.xsl element document"
        );
        // file + line, no name → "file … line …".
        assert_eq!(
            error_context_line("runtime error", Some("style.xsl"), 5, None),
            "runtime error: file style.xsl line 5"
        );
        // file only → "file …".
        assert_eq!(
            error_context_line("runtime error", Some("style.xsl"), 0, None),
            "runtime error: file style.xsl"
        );
        // name only (no file) → "element …" (the file branches all need file).
        assert_eq!(
            error_context_line("runtime error", None, 5, Some("document")),
            "runtime error: element document"
        );
        // neither → the bare kind: the `-o` road, where ctxt->inst is NULL.
        assert_eq!(
            error_context_line("runtime error", None, 0, None),
            "runtime error"
        );
    }

    #[test]
    fn stringparam_values_are_quoted_like_xsltproc() {
        // xsltproc.c:698-705 — double quotes around a value with no `"`, single
        // quotes around one that has a `"` (XPath 1.0 has no escape inside a
        // literal, so the other character is the only safe delimiter).
        assert_eq!(quote_stringparam("hello"), Some("\"hello\"".to_string()));
        assert_eq!(quote_stringparam("a b"), Some("\"a b\"".to_string()));
        assert_eq!(quote_stringparam(""), Some("\"\"".to_string()));
        assert_eq!(
            quote_stringparam("say \"hi\""),
            Some("'say \"hi\"'".to_string())
        );
        assert_eq!(quote_stringparam("it's"), Some("\"it's\"".to_string()));
        // :692-697 — BOTH quote characters cannot be escaped: xsltproc exits 8.
        assert_eq!(quote_stringparam("it's \"x\""), None);
        assert_eq!(quote_stringparam("'\""), None);
    }

    #[test]
    fn parse_pos_int_follows_xsltprocs_sscanf_rule() {
        // xsltproc.c:723-726/732-735 — sscanf("%d") then `value > 0`, or the
        // default stands. Leading whitespace and a sign are consumed; digits
        // stop at the first non-digit ("5x" is 5).
        assert_eq!(parse_pos_int("5"), Some(5));
        assert_eq!(parse_pos_int("  42"), Some(42)); // %d skips whitespace
        assert_eq!(parse_pos_int("+7"), Some(7));
        assert_eq!(parse_pos_int("5x"), Some(5)); // trailing garbage: sscanf stops
        assert_eq!(parse_pos_int("007"), Some(7));
        // No number at all → the default stands (sscanf returned 0/EOF).
        assert_eq!(parse_pos_int("abc"), None);
        assert_eq!(parse_pos_int(""), None);
        assert_eq!(parse_pos_int("+"), None); // sign with no digit
        assert_eq!(parse_pos_int("  +  3"), None); // whitespace after the sign
        // Parsed but NOT positive → the default stands (:724/733).
        assert_eq!(parse_pos_int("0"), None);
        assert_eq!(parse_pos_int("-5"), None);
        assert_eq!(parse_pos_int("-0"), None);
        // The C `int` is 32-bit; glibc/MSVC clamp an overflowing %d to INT_MAX
        // and still return 1 — so a huge value clamps, it does not fail.
        assert_eq!(
            parse_pos_int("99999999999999999999"),
            Some(i32::MAX as usize)
        );
        assert_eq!(parse_pos_int("2147483648"), Some(i32::MAX as usize));
        assert_eq!(parse_pos_int("2147483647"), Some(i32::MAX as usize));
    }

    #[test]
    fn transform_with_limits_passes_the_caps_through() {
        // The caps reach the engine through transform_with_limits →
        // pipeline::run_with_limits → apply_stylesheet_with_limits; the guard
        // text names the cap, so "(currently set to 4)" proves the wiring.
        let xsl = r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:template match="/"><xsl:apply-templates select="."/></xsl:template>
</xsl:stylesheet>
"#;
        match transform_with_limits(
            xsl.as_bytes(),
            "s.xsl",
            b"<doc/>",
            "i.xml",
            &[],
            Limits {
                max_depth: 4,
                max_vars: 15000,
            },
        ) {
            Err(Error::Stopped(text)) => {
                // The log entry carries the context line first.
                assert!(
                    text.starts_with("runtime error: file s.xsl line 3 element apply-templates\n"),
                    "{text}"
                );
                assert!(text.ends_with("(currently set to 4)."), "{text}")
            }
            Err(other) => panic!("expected a stopped run, got {other:?}"),
            Ok(out) => panic!(
                "expected the depth guard to stop the run, got {} bytes",
                out.len()
            ),
        }
    }

    #[test]
    fn canonic_output_canonicalises_only_on_windows() {
        // xsltproc.c:570-579 — the `xmlCanonicPath` call sits inside
        // `#if defined(_WIN32) || defined(__CYGWIN__)`; other builds strdup the
        // argument.
        if cfg!(windows) {
            assert_eq!(canonic_output("C:\\a\\b.xml"), "file:/C:/a/b.xml");
            assert_eq!(canonic_output("sub\\out.xml"), "sub/out.xml");
            // uri-2.11.9.c:2420-2422 keeps a `\\?\` long-path name
            // VERBATIM — its backslashes are NOT turned into slashes, so the walk
            // mkdirs the prefixed directory (parser.rs's
            // `a_long_path_name_is_scanned_and_created_verbatim`).
            assert_eq!(canonic_output("\\\\?\\C:\\a\\b.xml"), "\\\\?\\C:\\a\\b.xml");
        } else {
            assert_eq!(canonic_output("C:\\a\\b.xml"), "C:\\a\\b.xml");
        }
        // A name that already parses as a URI is untouched everywhere.
        assert_eq!(canonic_output("out.xml"), "out.xml");
        assert_eq!(
            canonic_output("file:///C:/x/out.xml"),
            "file:///C:/x/out.xml"
        );
    }

    #[test]
    fn open_path_translates_a_file_uri() {
        // xmlFileOpenW (2.11.9 xmlIO.c:884-922), NOT
        // 2.16.0's xmlConvertUriToPath. A name without the two prefixes is the
        // name itself, and the drive-slash rule is gone.
        assert_eq!(open_path("out.xml"), "out.xml");
        assert_eq!(open_path("sub/out.xml"), "sub/out.xml");
        assert_eq!(open_path("C:/x/o.xml"), "C:/x/o.xml");
        // NO `file:/` arm (:906-907): xsltproc.c:575's canonicalised `C:\out.xml`
        // reaches _wfopen VERBATIM and fails (probed: the judge answers rc 11).
        assert_eq!(open_path("file:/C:/x/o.xml"), "file:/C:/x/o.xml");
        assert_eq!(open_path("file:/o.txt"), "file:/o.txt");
        // The remainder starts AFTER the whole prefix on _WIN32 (:896/:902), so
        // `file:///o.txt` names o.txt in the cwd — probed: the judge writes it.
        if cfg!(windows) {
            assert_eq!(open_path("file:///x/out.xml"), "x/out.xml");
            assert_eq!(open_path("file:///o.txt"), "o.txt");
            assert_eq!(open_path("file://localhost/o.txt"), "o.txt");
            assert_eq!(open_path("FILE:///O.TXT"), "O.TXT");
            assert_eq!(open_path("File://LocalHost/o.txt"), "o.txt");
            // NO %XX decoding here — `output_candidates` already unescaped.
            assert_eq!(open_path("FILE:///my%20dir/o.xml"), "my%20dir/o.xml");
            assert_eq!(open_path("file:///"), "");
        } else {
            assert_eq!(open_path("file:///x/out.xml"), "/x/out.xml");
            assert_eq!(open_path("file:///o.txt"), "/o.txt");
            assert_eq!(open_path("file://localhost/o.txt"), "/o.txt");
            assert_eq!(open_path("FILE:///O.TXT"), "/O.TXT");
            assert_eq!(open_path("file:///"), "/");
        }
    }

    #[test]
    fn output_candidates_unescape_first_then_the_raw_name() {
        // `__xmlOutputBufferCreateFilename` (2.11.9 xmlIO.c:2638-2690 + :2696-2727). Probed: `-o
        // "a%20b.xml"` writes "a b.xml" and `-o "a%2520b.xml"` writes "a%20b.xml" (ONE unescape, rc
        // 0 both).
        assert_eq!(
            output_candidates("a%20b.xml"),
            ["a b.xml".to_string(), "a%20b.xml".to_string()]
        );
        assert_eq!(
            output_candidates("a%2520b.xml"),
            ["a%20b.xml".to_string(), "a%2520b.xml".to_string()]
        );
        // A name carrying no escape is its own first candidate — the C opens the
        // same string twice, so the list keeps both entries.
        assert_eq!(output_candidates("out.xml"), ["out.xml", "out.xml"]);
    }

    #[test]
    fn output_candidates_answers_one_name_when_no_unescape_runs() {
        // :2648-2650 skips the unescape when `xmlParseURI` fails or the scheme is
        // neither NULL nor `file` (case-sensitive) — then only the raw name runs.
        assert_eq!(
            output_candidates("C:/nodir9/out.xml"),
            ["C:/nodir9/out.xml"]
        );
        assert_eq!(output_candidates("FILE:o%20x.xml"), ["FILE:o%20x.xml"]);
        // A name that does not parse as a URI reference (`|`, a space) never
        // parses, so it is never unescaped either.
        assert_eq!(output_candidates("nodir|p9.xml"), ["nodir|p9.xml"]);
        assert_eq!(output_candidates("a b.xml"), ["a b.xml"]);
        // `file:` DOES unescape, and the raw form stays as the fallback.
        assert_eq!(
            output_candidates("file:/a%20b.xml"),
            ["file:/a b.xml".to_string(), "file:/a%20b.xml".to_string()]
        );
    }

    #[test]
    fn an_escaped_http_name_keeps_the_http_candidate_first() {
        // Probed: the judge answers `-o "%68ttp%3A%2F%2Fx"` with rc 11, NO file and ONE `error :
        // Invalid argument`. The parse succeeds with scheme NULL (the colons are `%3A`, so no
        // literal `:` is ever seen), so the unescape runs and `http://x` is the FIRST candidate —
        // `xmlIOHTTPMatch` takes it, its memory buffer always opens and the loop BREAKS
        // (:2675-2690), so the raw name is never reached and no file is written.
        assert_eq!(
            output_candidates("%68ttp%3A%2F%2Fx"),
            ["http://x".to_string(), "%68ttp%3A%2F%2Fx".to_string()]
        );
        // A PLAIN `http://` name carries a scheme, so :2648-2650 skips the
        // unescape and the raw name alone runs — and it is http-matched too.
        assert_eq!(output_candidates("http://x"), ["http://x"]);
        // The escaped name is NOT http-matched as a whole, which is why the z2-x
        // BASE rule does not silence its lines: only its first CANDIDATE is.
        assert!(!crate::ioerr::is_http_output_name("%68ttp%3A%2F%2Fx"));
        assert!(crate::ioerr::is_http_output_name("http://x"));
    }

    #[test]
    fn only_an_http_matched_candidate_breaks_the_candidate_loop() {
        // xmlIO-2.11.9.c:2675-2690 breaks at the first
        // candidate a handler matches AND opens, and xmlIOHTTPOpenW (:1788-1836)
        // opens a memory buffer that always succeeds, so an http-matched CANDIDATE
        // ends the walk and the candidate after it is never tried.
        assert!(output_stops_at_http("%68ttp%3A%2F%2Fx")); // its unescaped form
        assert!(output_stops_at_http("http://x")); // a plain name: ONE candidate
        assert!(output_stops_at_http("HTTP://example.com/x")); // case-insensitive
        // NO candidate is http-matched — both reach xmlFileOpenW and answer a line.
        assert!(!output_stops_at_http("file:/http://x")); // the decoded PATH is http
        assert!(!output_stops_at_http("ftp://h/o.xml")); // another scheme
        assert!(!output_stops_at_http("a%20b.xml"));
        assert!(!output_stops_at_http("nodir|p9.xml")); // does not parse
        assert!(!output_stops_at_http(""));
    }

    #[test]
    fn only_a_bare_dash_is_stdout() {
        // xmlIO.c:1271 — `strcmp(filename, "-")`, nothing else.
        assert!(is_stdout_output("-"));
        for name in ["", "--", "-x", "x-", " -", "- ", "-\n", ".", "out.xml"] {
            assert!(!is_stdout_output(name), "{name:?}");
        }
        // The check runs BEFORE xmlConvertUriToPath, so a `file:` form that
        // happens to end in a dash is an ordinary filename.
        assert!(!is_stdout_output("file:-"));
        assert!(!is_stdout_output("file:/-"));
    }

    #[test]
    fn an_escaped_dash_is_stdout_too() {
        // xmlOutputBufferCreateFilename (xmlIO.c:1655-1667)
        // unescapes a scheme-less name before the open, so `%2D` arrives at
        // xmlOutputDefaultOpen's strcmp as "-`. Probed: `href="%2D"` prints to
        // stdout on BOTH sides, `href="file:%2D"` writes an ordinary file.
        assert!(is_stdout_output("%2D"));
        assert!(is_stdout_output("%2d"));
        // A scheme is never unescaped, and none of these unescapes to a bare "-".
        for name in ["file:%2D", "a%2Db", "%252D", "-.txt", "%20-"] {
            assert!(!is_stdout_output(name), "{name:?}");
        }
    }

    #[test]
    fn legacy_variants_keep_their_prefixed_display() {
        // The category prefix stays for the tests that lock it; `verbatim()` is
        // the CLI's window into the raw text.
        let e = Error::Runtime("boom".into());
        assert_eq!(e.to_string(), "runtime error: boom");
        assert_eq!(e.verbatim(), "boom");
        let s = Error::Stylesheet("bad".into());
        assert_eq!(s.to_string(), "stylesheet error: bad");
        assert_eq!(s.verbatim(), "bad");
    }
}
