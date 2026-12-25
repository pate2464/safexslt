//! Well-formedness parser.
//!
//! A recursive-descent parser that reproduces libxml2's `parser.c` well-formedness
//! behaviour for the documents `xsltproc` parses (XSLT_PARSE_OPTIONS =
//! NOENT|DTDLOAD|DTDATTR|NOCDATA). Ground truth, all in
//! `third_party/libxml2/parser.c` unless noted:
//!
//! * [`parse`] decodes the bytes (via [`super::decode`]) then runs the document
//!   grammar: `XMLDecl? Misc* DOCTYPE? Misc* element Misc*` with an EOF check
//!   (`xmlParseDocument`, parser.c:10418).
//! * Fatal errors (`xmlFatalErr` → `wellFormed = 0` → the document is rejected)
//!   become `Err`. ERROR-level messages (`xmlNsErr` :693→:704 and
//!   `xmlErrMsgStr` :668→:677) are TOLERATED in every context:
//!   libxml2 logs them to stderr but continues parsing, and the oracle accepts
//!   those documents. FATAL errors and the undeclared-entity rule still reject.
//!   Warnings (`xmlWarningMsg` / `xmlNsWarn`) are ignored in every context.
//! * Namespaces follow the SAX2 tree builder (SAX2.c:2146): a prefix bound to a
//!   declaration stores the **local** name; an **undefined** prefix stores the
//!   full qualified name with no binding; the predefined `xml` prefix binds to the
//!   hidden namespace node (`Document::xml_namespace`).
//! * NOENT: predefined entities and character references expand inline into
//!   text; a reference to a *declared* general entity splices the entity's
//!   replacement text into the input as a content fragment (see
//!   [`Parser::expand_content_entity`]); an UNDECLARED one is FATAL only under
//!   standalone="yes" or when the document has neither an external subset nor
//!   a completed PE reference — otherwise it is tolerated and contributes
//!   nothing. NOCDATA: CDATA sections become merged
//!   text nodes.
//! * The DTD internal subset is fully parsed: ELEMENT/ATTLIST/
//!   ENTITY/NOTATION declarations, conditional-section and PEReference rules and
//!   libxml2's own well-formedness errors; the declarations are recorded in
//!   [`crate::parse::dtd::Dtd`]. Comments and PIs inside the subset go to the DTD
//!   node in libxml2 (SAX2.c:895 `xmlSAX2AppendChild`, inSubset==1), so they are
//!   parsed but dropped from the document tree.
//!
//! * ATTLIST defaults are inserted at start-tag time (DTDATTR):
//!   namespace defaults become real declarations, plain ones are appended after
//!   the explicit attributes (parser.c:9057/9206); a non-CDATA declared type
//!   space-normalizes the attribute value while it is read (parser.c:4065).
//!
//! Line numbers here mean libxml2 2.16 (`third_party/libxml2`) where nothing else is said, but the
//! behaviour is that of 2.11.9: where the two differ, 2.11.9 wins, for example in how IDs inside
//! expanded entities are registered.

mod chars;
mod content;
mod cut;
mod doctype;
mod elements;
mod entities;
mod entry;
mod errors;
mod huge;
mod open;
mod pieces;

mod replacement;
mod security;
mod uri;

pub(crate) use chars::*;
pub use entry::*;
pub use open::*;
pub use security::*;
pub(crate) use uri::*;

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::Error;
use crate::parse::decode;
use crate::parse::dtd::{self, AttlistDecl, AttrDecl, AttrDefault, AttrType, Dtd, EntityDecl};
use crate::parse::subset::{Content, Declaration, Occurs, Particle, ParticleKind, Prolog};
use crate::tree::Document;
use replacement::{Binding, Context, EntityNodes, Waiting};

/// The reserved namespace URI of the `xml` prefix (parser.c `str_xml_ns`).
const XML_NS_URI: &str = "http://www.w3.org/XML/1998/namespace";
/// The reserved namespace URI of the `xmlns` prefix (parser.c:8917).
const XMLNS_NS_URI: &str = "http://www.w3.org/2000/xmlns/";
/// `XML_MAX_HUGE_LENGTH` (parserInternals.h:48) — the text cap under
/// XML_PARSE_HUGE (`xsltproc --huge`), which replaces [`crate::parse::TEXT_MAX`].
const HUGE_TEXT_MAX: usize = 1_000_000_000;
/// Maximum element nesting depth (parser.c:9737, `maxDepth` without HUGE). XML_PARSE_HUGE removes
/// the cap altogether — 2.11.9 pushes the node with `if ((nodeNr > 256) && (options &
/// XML_PARSE_HUGE) == 0)` (parser-2.11.9.c:1778-1779, and the same test at :9998): 300 nested
/// elements parse under `--huge`.
const MAX_DEPTH: usize = 256;

fn xml(msg: &str) -> Error {
    Error::Xml(msg.to_string())
}

/// libxml2's `parser error :` block for the failure that stopped
/// the parse. [`Parser::fail`] records one at a site whose TEXT is ported; a
/// failure with no diag prints no block.
#[derive(Clone)]
pub(crate) struct ParseDiag {
    /// The parser's internal code — exactly what [`Error::Xml`] carries, so the
    /// existing assertions and the propagation stay byte-identical.
    pub code: &'static str,
    /// libxml2's OWN message text, verbatim (error.c's table / the `xmlFatalErrMsg`
    /// format string). Our codes are NOT this text.
    pub msg: String,
    /// The char offset `input->cur` was at when the C raised — the window and the
    /// caret are computed from it ([`crate::runtime::parser_error_rows`]).
    pub pos: usize,
    /// Where line and column are taken from: [`ParseDiag::pos`], but for a text that libxml2
    /// had already read further than its cursor says.
    pub at: usize,
    /// libxml2's `xmlFatalErr(ctxt, code, info)` road (the `"%s: %s\n"` pair,
    /// parser-2.11.9.c:452-456) leaves a BLANK row between the message and the source line; the
    /// `xmlFatalErrMsg*` roads do not. Probed (A7, W8) and `probe3`'s DTD pair: `internal error:
    /// xmlParseStartTag: problem parsing attributes` and `internal error: xmlParseInternalSubset:
    /// ...` both answer FOUR rows.
    pub blank_after_msg: bool,
    /// error.c:322-330's DOMAIN word: `parser` for a FATAL site,
    /// `namespace` for [`Parser::record_ns`]'s `xmlNsErr` road.
    pub head: Cow<'static, str>,
    /// FALSE for the `xmlNsErr` road. libxml2's `xmlNsErr` (parser-2.11.9.c:693-708) clears
    /// `ctxt->nsWellFormed` and NOT `ctxt->wellFormed`, so `xmlParseDocument` answers 0 and the
    /// document is still well-formed: probed N1/N2/N4 answer rc 0 with REAL output.
    /// [`Parser::parse_document`] therefore turns only a FATAL diag into the failure, while
    /// [`Parser::diag_error`] still RENDERS every one of them, in the order they were raised.
    pub fatal: bool,
    /// The names in the message, for a program that reads the error's fields.
    pub names: [Option<String>; 3],
    /// The line number in the message.
    pub number: usize,
    /// Where it happened, for an error in the DTD: its text is gone when the messages of the
    /// document are printed.
    pub place: Option<Box<DiagPlace>>,
}

/// The place of an error as libxml2 shows it.
#[derive(Debug, Clone)]
pub(crate) struct DiagPlace {
    pub file: Option<String>,
    pub line: usize,
    pub column: usize,
    /// The source line and the row with the caret, and behind them the same of the parameter
    /// entity the parser was in.
    pub context: Vec<String>,
}

/// The result of parsing one start tag: whether it self-closes and whether it
/// reached its `>` / `/>`. The tag's attributes and namespace declarations
/// live in the [`Parser`] scratch lists ([`Parser::tag_atts`] /
/// [`Parser::tag_ns_defs`]), NOT here — a fresh `Vec` per tag grows through
/// Vec doubling on its first push, and the scratch buffers are reused instead.
///
/// `closed` is FALSE when libxml2's attribute loop broke on a
/// failed attribute (parser.c:9302-9306) and the tag therefore never reached
/// its `>` / `/>`: [`Parser::parse_element`] then owns the `Couldn't find end of
/// Start Tag` site (parser.c:10087-10090).
struct TagInfo {
    self_closing: bool,
    closed: bool,
    /// Where the attributes ended, which is what the messages about them show.
    end: usize,
}

// ---------------------------------------------------------------------------
// The parser
// ---------------------------------------------------------------------------

/// One active parameter-entity splice. libxml2 pushes the PE content as a new
/// input on its input stack (`xmlCtxtPushInput`, parser.c:7690-7696); we splice
/// it into `input` and track the region with a frame. Pushing a PE nested inside
/// an enclosing frame's content extends that frame's end by the spliced length
/// (ends decrease toward the top).
struct PeFrame {
    /// Tells this input from the others; see [`Parser::input_id`].
    id: usize,
    /// Exclusive end position of the spliced content in `input`.
    end: usize,
    /// The spliced content alone, for the messages about a place in it.
    text: Arc<[char]>,
    /// The entity being expanded — the XML_ENT_EXPANDING loop guard
    /// (parser.c:7685-7688, set on push, cleared on pop, parser.c:2390).
    name: String,
    /// URI of the file whose content was spliced: entity declarations inside
    /// it resolve their system ids against it (SAX2.c:565-599 picks the
    /// innermost input that has a filename; internal-PE inputs have none, so
    /// an internal PE splice carries the URI of the file it was referenced
    /// from). None when that file had no base URI.
    uri: Option<String>,
    /// True when the content came from an external parameter entity —
    /// PARSER_EXTERNAL (parser.h:54-57): conditional sections are allowed
    /// there and in the external subset, but not in internal-PE-spliced text.
    external: bool,
    /// The spliced content's length in characters — the `sizeentities` fold
    /// amount when an EXTERNAL frame is popped at its EOF (parser.c:2184
    /// folds the input's consumed offset, which at exhaustion is the file's
    /// size).
    raw_len: usize,
}

/// Which caller reached [`Parser::expand_entity_into`] with a tolerated
/// (undeclared) general-entity reference — only the START-TAG-attribute caller
/// raises a node. libxml2 2.11.9 parser.c:7605 gates the `sax->reference`
/// call on `inSubset == 0`, and xmlSAX2Reference (SAX2.c:2499-2521) does
/// `xmlAddChild(ctxt->node, ref)`: while a child element's attributes parse,
/// `ctxt->node` is the PARENT (the child node does not exist yet), so a
/// NON-ROOT attribute ref lands as a stray node in the parent BEFORE the
/// element; for the ROOT element `ctxt->node` is NULL and
/// NO node is added (probed rootattr.xml). The DTD att-value caller runs
/// with `inSubset != 0` (parser.c:7605 gates the call out — no node), and
/// nested references inside a declared entity's replacement text go through
/// xmlParseStringEntityRef (parser.c:7791-7803), which never raises
/// `sax->reference` (probed p4-nested-in-entity: no node).
#[derive(Clone, Copy, PartialEq, Eq)]
enum AttrRefCtx {
    /// Top-level reference in a start-tag attribute value
    /// (xmlParseAttValueComplex → xmlParseEntityRef, inSubset == 0).
    StartTag,
    /// Top-level reference in a DTD att-value — an ATTLIST default
    /// (xmlParseDefaultDecl → xmlParseAttValue, inSubset != 0): no node.
    Dtd,
    /// Nested reference inside a declared entity's replacement text
    /// (xmlStringDecodeEntitiesInt → xmlParseStringEntityRef): no node.
    Nested,
}

struct Parser {
    doc: Document,
    input: Vec<char>,
    pos: usize,
    /// Where the current input ends: the text of the innermost parameter entity, or all there is.
    /// libxml2 reads nothing there until it goes back to the input with the reference.
    limit: usize,
    /// The number of the last parameter entity put in, which tells one from another.
    last_input: usize,
    /// Stack of currently open elements (root first). `open.len()` is the depth.
    open: Vec<crate::tree::NodeId>,
    /// libxml2's `ctxt->nsTab` in-scope declaration stack (parser.c:1593
    /// `nsPush` / :1643 `nsPop` / :8751 `xmlGetNamespace`): `(prefix,
    /// declaration node)` pairs, innermost last. A start tag pushes its
    /// declarations when they land in the tree (the explicit ones at the
    /// drain, the DTD defaults in `apply_dtd_defaults`) and truncates back to
    /// its mark when the element closes — the end tag (parser.c:9730) or a
    /// self-closing `/>` (parser.c:10068-10069). Prefix resolution scans it
    /// top-down instead of walking the arena's parent chain: the innermost
    /// declaration wins (rebinding), the answer `xmlGetNamespace` gives.
    ns_stack: Vec<(String, crate::tree::NodeId)>,
    /// Declarations gathered from the DTD internal AND external subsets.
    dtd: Dtd,
    /// `standalone="yes"` from the XML declaration (ctxt->standalone).
    standalone: bool,
    /// The XML declaration and the DTD in document order, for hosts.
    prolog: Prolog,
    /// Parser options: `dtdload` gates the external-subset load,
    /// `dtdattr` gates plain-default insertion. `noent`/`nocdata` are always
    /// effectively on (tree-model limitation — see [`ParseOptions`]).
    opts: ParseOptions,
    /// The document's declared XML version (ctxt->version, parser.c:10592).
    /// Defaults to "1.0": libxml2 sets that default when the document has NO
    /// XML declaration (xmlParseDocument, 2.11.9 parser.c:10758 — probed: a
    /// declaration-less document still raises VERSION_MISMATCH against an
    /// entity TextDecl "1.1"). parse_xml_decl overwrites it with the parsed
    /// version ("1.1" stays "1.1" — a warning, not a fatal). Used only by the
    /// VERSION_MISMATCH check (parser.c:12727-12731).
    doc_version: String,
    /// URI of the file currently being parsed — the base for resolving
    /// external subset and entity ids (this code passes the file path/URL): the
    /// document's base URI for the main pass, the resolved external-subset URI
    /// during that pass (xmlSAX2ExternalSubset parses the subset on a fresh
    /// input with filename = the subset URI, SAX2.c:324-336). None when
    /// parsing from memory with no base; ids then resolve to themselves
    /// (uri.c:1986-1992: a NULL base leaves the reference as-is).
    file_uri: Option<String>,
    /// DOCTYPE external identifier awaiting load — `ctxt->extSubSystem` /
    /// `extSubURI` (parser.c:8006-8007). The external-subset loader gates on
    /// the system id (SAX2.c:277): a PUBLIC-only DOCTYPE is never loaded.
    ext_id: Option<(Option<String>, String)>,
    /// libxml2's `ctxt->external` (parser.c:7033: xmlParseExternalSubset sets
    /// it on the fresh input before parsing the subset body, SAX2.c parses the
    /// subset with `external = 1`). It drives `expandPE` in xmlSkipBlankChars
    /// (parser.c:2152), which makes every SKIP_BLANKS expand parameter
    /// references — so [`Parser::skip_blanks_pe`] takes the slow path while we
    /// are inside the external subset proper.
    in_ext_subset: bool,
    /// Stack of active parameter-entity splices (innermost last).
    pe_stack: Vec<PeFrame>,
    /// Names of EXTERNAL parameter entities whose EOF fold into
    /// [`Context::external_size`] has happened — libxml2's XML_ENT_PARSED gate
    /// (parser.c:2181-2184): the fold runs only on the FIRST exhaustion of an
    /// external PE's input, so a re-reference does not fold twice.
    pe_folded: HashSet<String>,
    /// The state of the parser context that reads the current text, a document or an entity.
    context: Context,
    /// The texts with the references to the entities being read, innermost last.
    waiting: Vec<Waiting>,
    /// The entities that were read, by name.
    entity_nodes: HashMap<String, EntityNodes>,
    /// The attributes of the copy that an entity has of its nodes, while `id()` finds ids there.
    entity_ids: HashMap<String, Vec<crate::tree::NodeId>>,
    /// Where the parser is in the file, unless the file was converted.
    file_place: Option<pieces::FilePlace>,
    /// A text node, and how much of it doesn't count for the limit of its length.
    uncounted: Option<(crate::tree::NodeId, usize)>,
    /// libxml2's `ctxt->input->line`, the 1-based line the parser is
    /// on (parser.c:2295/:2327/:2362 bump it on every LF). Maintained with an
    /// ANCHOR instead of per-character bumps: [`Parser::line_base`] is the line
    /// at [`Parser::line_anchor`] (a `pos`), so the newlines between the two are
    /// counted lazily and exactly once (see [`Parser::line`]). This is what
    /// stamps [`crate::tree::Node::line`] — nothing else in the processor reads
    /// a line number.
    line_anchor: usize,
    line_base: u32,
    /// The parameter entities being read, innermost last: where the text of each ends, and the
    /// line to go on with there. An entity is an input of its own, with lines from 1.
    line_outer: Vec<(usize, u32)>,
    /// libxml2's `parser error :` block for the failure that stopped
    /// the parse, recorded by [`Parser::fail`] at a ported site.
    ///
    /// A LIST, not one slot. libxml2's `xmlFatalErrMsg` only sets `wellFormed = 0` (error.c); the
    /// parser keeps going, so ONE document records SEVERAL blocks in the order they were raised.
    /// Probed R1 (`<r><a></b></c></r>` answers THREE) and R2.
    diag: Vec<ParseDiag>,
    /// How far into [`Parser::diag`] the NON-FATAL rows have already reached the sink.
    /// [`Parser::flush_ns_rows`] runs twice on a successful parse (once before road G's DTD
    /// warning, once at the end), and the C writes each row where it raised it — so the second
    /// flush must not repeat the first. Probed U1.
    ns_flushed: usize,
    /// Whether the last record was kept; past the limit they are only counted as errors.
    diag_kept: bool,
    /// Inside the internal or external subset, where errors still end the parse at once.
    in_dtd: bool,
    /// Where replacement texts of entities stand in [`Parser::input`].
    expanded_text: Vec<std::ops::Range<usize>>,
    /// Where the document stops being UTF-8.
    wrong_bytes: Option<entry::WrongBytes>,
    /// Behind the name in the declaration of an entity, where libxml2 skips blanks without a look
    /// for more text (parser.c:2128 and :5425).
    in_entity_decl: bool,
    /// The declaration chooses the encoding: nothing else said what the document is in.
    declaration_decides: bool,
    /// The first character that an error can show. libxml2 converts the text behind the name of the
    /// encoding and drops what stands before (parserInternals.c:1262).
    shown_from: usize,
    /// Set when the rest of the document can't be converted.
    runs_out: Option<cut::Cut>,
    /// The document starts with the byte order mark of UTF-8.
    marked: bool,
    /// The document ends within a character, which starts with this byte.
    cut: Option<u8>,
    /// Nothing but the document itself says what its encoding is, and its bytes are read as UTF-8.
    unconverted: bool,
    /// One start tag's collected attribute list, a namespace-declaration
    /// list and its seen-prefix list — REUSED across every start tag instead
    /// of a fresh `Vec` per tag. A tag-local list grows through Vec doubling
    /// on its first push (~16.6k of them per DocBook closure), and each tag's lists are fully drained
    /// before its content parses — a child start tag never sees its parent's
    /// leftovers — so one set of buffers serves the whole parse and keeps its
    /// capacity between tags. [`Parser::parse_attributes`] clears them at the
    /// top; a tag that abandons its list early (GT_REQUIRED) leaves it stale,
    /// and the next tag's clear is what makes that safe.
    tag_atts: Vec<(String, Option<String>, String)>,
    tag_ns_defs: Vec<(String, String)>,
    tag_ns_seen: Vec<String>,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.peek_at(0)
    }

    fn peek_at(&self, n: usize) -> Option<char> {
        let at = self.pos + n;
        if at >= self.limit {
            return None;
        }
        self.input.get(at).copied()
    }

    fn bump(&mut self) {
        self.pos += 1;
    }

    /// libxml2's `ctxt->input->line`: the 1-based line `self.pos` is
    /// on. Counting runs from [`Parser::line_anchor`] to `self.pos`, and the
    /// anchor then moves to `pos`, so every character is scanned at most once
    /// over a whole parse (the anchor never moves backwards except after an
    /// entity splice rewinds it, which the guard below absorbs).
    fn line(&mut self) -> u32 {
        while let Some(&(end, line)) = self.line_outer.last() {
            if end > self.pos {
                break;
            }
            self.line_outer.pop();
            self.line_base = line;
            // One that ends with a reference to another ends before it.
            self.line_anchor = end.max(self.line_anchor.min(self.pos));
        }
        if self.pos < self.line_anchor {
            self.line_anchor = self.pos;
        }
        self.line_base += self.count_lf(self.line_anchor..self.pos);
        self.line_anchor = self.pos;
        self.line_base
    }

    /// How many LFs sit in `range` (the lazy line count's unit).
    fn count_lf(&self, range: std::ops::Range<usize>) -> u32 {
        let lf = self.input[range].iter().filter(|&&c| c == '\n').count();
        u32::try_from(lf).unwrap_or(u32::MAX)
    }

    /// The line the parser was on at `pos` — computed LAZILY, for the start
    /// tag's error messages only. Same value [`Parser::line`] answers at that offset: 1 plus the
    /// LFs from the start of the input. The text of a parameter entity doesn't count.
    fn line_at(&self, pos: usize) -> u32 {
        let mut ranges: Vec<(usize, usize)> = self
            .expanded_text
            .iter()
            .filter(|r| r.end <= self.pos)
            .map(|r| (r.start, r.end.min(pos)))
            .filter(|&(s, e)| s < e)
            .collect();
        ranges.sort_unstable();
        let mut lf = 0u32;
        let mut counted_to = 0usize;
        for (s, e) in ranges {
            if e <= counted_to {
                continue; // nested inside an already-skipped range
            }
            if s > counted_to {
                lf += self.count_lf(counted_to..s);
            }
            counted_to = e;
        }
        lf += self.count_lf(counted_to..pos);
        1 + lf
    }

    /// Raise `code` (our internal diagnostic, what [`Error::Xml`]
    /// carries) and RECORD libxml2's own `msg` at the current offset, so the
    /// caller can render the `parser error :` block.
    ///
    /// `self.pos` IS `input->cur` at the raise: a parse error propagates straight
    /// out through `?`, so nothing advances `pos` between the raise and the top
    /// of [`parse_with_dtd_at`]. Both C sites agree — `xmlParserCheckEOF` raises
    /// with `in->cur` wherever the parser stopped (parserInternals.c:672-675),
    /// and the `RAW != '<'` check raises just past the prolog Misc (parser.c:10502).
    fn fail(&mut self, code: &'static str, msg: String) -> Error {
        self.record(code, msg, false);
        xml(code)
    }

    /// RECORD libxml2's block at the current offset WITHOUT
    /// returning an error: a site whose C counterpart fatals and then KEEPS
    /// PARSING (`xmlFatalErrMsg` only clears `wellFormed`) must not unwind our
    /// recursion. [`Parser::parse_document`] turns the FIRST recorded diag into
    /// the failure once the walk finishes.
    fn record(&mut self, code: &'static str, msg: String, blank_after_msg: bool) {
        self.push_diag(ParseDiag {
            code,
            msg,
            pos: self.pos,
            at: self.pos,
            blank_after_msg,
            head: "parser error".into(),
            fatal: true,
            names: [None, None, None],
            number: 0,
            place: None,
        });
    }

    /// libxml2's `namespace error :` block, RECORDED but NOT fatal. `xmlNsErr`
    /// (parser-2.11.9.c:693-708) raises at `XML_ERR_ERROR` level and clears `ctxt->nsWellFormed`,
    /// NOT `ctxt->wellFormed`, so the parse goes on and the document is still well-formed: probed
    /// N1/N2/N4 answer rc 0 with REAL output.
    ///
    /// It joins the SAME [`Parser::diag`] list as [`Parser::record`], so the
    /// order libxml2 wrote is the order the list holds — a namespace block raised
    /// before a FATAL one renders BEFORE it (probe N3: the undefined-prefix block,
    /// then the mismatch block) and one raised after renders after.
    ///
    /// THREE rows, no blank row: `xmlNsErr`'s message strings already end in
    /// `\n`, so error.c:398-404 prints them as-is and then
    /// `xmlParserPrintFileContextInternal` adds the window and the caret.
    ///
    /// `pos` is passed in, not read off `self`: the start tag's two check loops
    /// run at the offset the ATTRIBUTE LOOP stopped, which is
    /// not `self.pos` at the moment [`Parser::record_ns`] is called.
    fn record_ns(
        &mut self,
        pos: usize,
        code: &'static str,
        msg: String,
        names: [Option<String>; 3],
    ) {
        self.push_diag(ParseDiag {
            code,
            msg,
            pos,
            at: pos,
            blank_after_msg: false,
            head: "namespace error".into(),
            fatal: false,
            names,
            number: 0,
            place: None,
        });
    }

    /// Add the names and the line number that the message of the last record shows.
    fn name_last(&mut self, names: [Option<String>; 3], number: usize) {
        if let Some(diag) = self.diag.last_mut().filter(|_| self.diag_kept) {
            diag.names = names;
            diag.number = number;
        }
    }

    /// The rows a document that is only NAMESPACE-bad leaves. Its
    /// parse SUCCEEDS (rc 0 with real output), so [`Parser::diag_error`] never
    /// runs and the rows have to reach the sink from here. Same rendering as
    /// every other block, so the two roads cannot drift.
    ///
    /// IDEMPOTENT past [`Parser::ns_flushed`]: road G's `failed to load external entity` warning
    /// prints DURING [`Parser::load_external_subset`], and the C writes each row where it raised
    /// it, so a colon PI inside the internal subset must land BEFORE that warning (probed: without
    /// the flush here the two rows swap).
    fn flush_ns_rows(&mut self) {
        self.find_wrong_bytes(self.pos);
        let mut rows = Vec::new();
        for d in self.diag.iter().skip(self.ns_flushed) {
            rows.extend(self.deliver(d));
        }
        self.ns_flushed = self.diag.len();
        crate::pipeline::report(&rows);
    }

    /// Turn a parse failure into [`Error::XmlBlock`] when
    /// [`Parser::fail`] recorded a diag; anything else (a non-`Xml` error, or a
    /// site that is not ported yet) passes through UNCHANGED.
    ///
    /// EVERY recorded diag renders, in the order they were raised:
    /// libxml2 prints one `parser error :` block per `xmlFatalErrMsg` and keeps
    /// going (probe R1 answers THREE). The CODE stays the FIRST one, as with a single error.
    fn diag_error(&self, e: Error) -> Error {
        // The CODE is the first FATAL diag: a non-fatal
        // `namespace error` raised earlier must not become the reported code
        // (probe N3 answers rc 6 with the mismatch, never a namespace failure).
        let Some(first) = self.diag.iter().find(|d| d.fatal) else {
            return e;
        };
        match e {
            Error::Xml(_) => {
                let mut rows = Vec::new();
                // The others went out with a warning before this error.
                for d in self.diag.iter().skip(self.ns_flushed) {
                    rows.extend(self.deliver(d));
                }
                Error::XmlBlock(first.code.to_string(), rows)
            }
            other => other,
        }
    }

    /// The accumulation cap every bounded road shares: libxml2's `XML_MAX_TEXT_LENGTH`
    /// ([`crate::parse::TEXT_MAX`]), or `XML_MAX_HUGE_LENGTH` (1e9) under `--huge` (XML_PARSE_HUGE,
    /// `xsltproc --huge`, xsltproc.c:736-738). Probed: the judge answers rc 0 at exactly the cap
    /// and rc 6 one byte past it on the text, comment, attribute and PI roads alike, and `--huge`
    /// lifts every one of them to 1e9.
    pub(super) fn accum_limit(&self) -> usize {
        if self.opts.huge {
            HUGE_TEXT_MAX
        } else {
            crate::parse::TEXT_MAX
        }
    }

    /// The parser's text road: [`Document::push_text_owned`] behind the
    /// `XML_MAX_TEXT_LENGTH` gate ([`Parser::text_over_cap`]) and the stamp rule
    /// — `xmlSAX2Text` stamps ONLY when it CREATES the node
    /// (xmlSAX2TextNode, SAX2.c:1924-1934); the append and coalesce paths
    /// (:2582-2658) never re-stamp, so a run merged into an existing text node
    /// keeps the stamp of the run that created it.
    pub(super) fn push_parsed_text(
        &mut self,
        parent: crate::tree::NodeId,
        text: String,
    ) -> Result<crate::tree::NodeId, Error> {
        if self.text_over_cap(parent, text.len()) {
            return Err(self.huge_text());
        }
        let last = self.doc.children(parent).last().copied();
        let t = self.doc.push_text_owned(parent, text);
        if last != Some(t) {
            self.stamp(t);
        }
        Ok(t)
    }

    /// [`Parser::push_parsed_text`] for the characters from `start` to here.
    fn push_text_from(
        &mut self,
        parent: crate::tree::NodeId,
        text: String,
        start: usize,
    ) -> Result<(), Error> {
        let end = self.pos;
        if self.text_over_cap(parent, text.len()) {
            return Err(self.huge_run(parent, start));
        }
        // One without a line end needs no closer look.
        if self.context.has_lines && text.contains('\n') && !safexslt_xpath::mode::fixed() {
            self.pos = self.first_piece(start, end);
        }
        let pushed = self.push_parsed_text(parent, text);
        self.pos = end;
        self.uncounted = self.uncounted.filter(|_| self.in_entity_content());
        pushed.map(|_| ())
    }

    /// Stamp a node the parser just created with the current line
    /// (SAX2.c:918-926: `node->line = ctxt->input->line` when the node lands in
    /// its parent, for every type but text; :2583-2590 does the same for a text
    /// node's LAST append). The caller must have consumed the whole construct
    /// already, which is what makes an element's line the line its start tag
    /// ENDS on and a comment's the line its `-->` ends on (oracle-probed:
    /// `target/probe-m34c2/p2` — `<doc ...>` over lines 5-7 answers 7, a
    /// comment over lines 8-9 answers 9).
    ///
    /// The nodes in the text of an internal entity have no line, because only the options of a
    /// document make libxml2 keep them (`ctxt->linenumbers`). In an external entity they count
    /// from the start of its file.
    fn stamp(&mut self, node: crate::tree::NodeId) {
        if !self.context.has_lines {
            return;
        }
        let line = self.line();
        self.doc.get_mut(node).line = line;
    }

    fn skip_blanks(&mut self) -> usize {
        let start = self.pos;
        while self.peek().is_some_and(is_blank) {
            self.pos += 1;
        }
        self.pos - start
    }

    /// libxml2's xmlSkipBlankChars (parser.c:2121-2206) at a DTD declaration
    /// boundary. On the document's own input (internal subset, DOCTYPE prolog)
    /// expandPE is 0 (parser.c:2152): the C may run the slow loop there
    /// (instate == XML_PARSER_DTD fails the fast-path condition), but with
    /// expandPE = 0 its '%' branch breaks immediately and CUR == 0 breaks too
    /// (inputNr <= 1) — behaviourally a pure blank skip, which is what we do:
    /// a '%' is NOT expanded, which is why the internal subset rejects
    /// `<!ELEMENT %nm;>`. Inside the external subset (`ctxt->external`,
    /// parser.c:7033) or inside a PE splice (`inputNr != 1`) expandPE is 1:
    /// blanks are skipped counting each one as a char (a PE expansion counts
    /// as ONE skipped blank for the SPACE_REQUIRED checks, :2201), `%name;`
    /// references are expanded in place by [`Parser::parse_peref`], and an
    /// exhausted top frame pops before the next character is read — libxml2
    /// sees CUR == 0 at the end of a PE's input and pops it (:2164-2189),
    /// which is also what lets a re-reference pass the membership loop guard
    /// in parse_peref (entities.rs).
    fn skip_blanks_pe(&mut self) -> Result<usize, Error> {
        if !(self.in_ext_subset || !self.pe_stack.is_empty()) {
            let start = self.pos;
            let skipped = self.skip_blanks();
            if self.in_dtd && !self.in_entity_decl && skipped > 0 {
                self.look_past(start)?;
            }
            return Ok(skipped);
        }
        let mut res = 0usize;
        loop {
            if self.pe_stack.last().is_some_and(|f| f.end <= self.pos) {
                // libxml2's CUR == 0 branch (parser.c:2164-2189): an EXTERNAL
                // parameter entity's input folds its consumed bytes into
                // `sizeentities` on its FIRST exhaustion only (the
                // XML_ENT_PARSED gate, :2181-2184) — that fold inflates every
                // later amplification check's denominator, which is why the
                // judge accepts a big external PE followed by a big expansion.
                let f = self.pe_stack.pop().expect("checked above");
                self.limit = self.pe_stack.last().map_or(self.input.len(), |f| f.end);
                if f.external && !self.pe_folded.contains(&f.name) {
                    self.pe_folded.insert(f.name.clone());
                    self.context.external_size += f.raw_len as u64;
                }
                res += 1;
                continue;
            }
            match self.peek() {
                None => break,
                Some(c) if is_blank(c) => {
                    if self.pe_stack.is_empty() {
                        self.look()?;
                    }
                    self.pos += 1;
                    res += 1;
                }
                Some('%') => {
                    // '%' at end of input, or '%' followed by a blank: not a
                    // reference (parser.c:2174-2179) — leave it for the caller.
                    if self.peek_at(1).is_none_or(is_blank) {
                        break;
                    }
                    self.parse_peref()?;
                    res += 1;
                }
                _ => break,
            }
        }
        Ok(res)
    }

    /// True if the next `s` bytes (chars) match, consuming them on success
    /// (libxml2's CMP + SKIP pair).
    fn match_literal(&mut self, s: &str) -> bool {
        let n = s.chars().count();
        if self.pos + n > self.limit {
            return false;
        }
        for (k, c) in s.chars().enumerate() {
            if self.input[self.pos + k] != c {
                return false;
            }
        }
        self.pos += n;
        true
    }

    /// True if the input at `pos` starts with `s`, without consuming (CMP).
    fn peek_is(&self, s: &str) -> bool {
        let n = s.chars().count();
        if self.pos + n > self.limit {
            return false;
        }
        self.input[self.pos..self.pos + n]
            .iter()
            .zip(s.chars())
            .all(|(a, b)| a == &b)
    }

    fn current_parent(&self) -> crate::tree::NodeId {
        match self.open.last() {
            Some(&id) => id,
            None => self.doc.root(),
        }
    }

    fn slice(&self, start: usize) -> String {
        string_of(&self.input[start..self.pos])
    }

    // -- names --------------------------------------------------------------

    fn parse_name(&mut self) -> Option<String> {
        let start = self.pos;
        let c = self.peek()?;
        if !is_name_start(c) {
            self.report_char(c);
            return None;
        }
        self.bump();
        while self.peek().is_some_and(is_name_char) {
            self.bump();
        }
        self.report_stop();
        Some(self.slice(start))
    }

    fn parse_ncname(&mut self) -> Option<String> {
        let start = self.pos;
        let c = self.peek()?;
        if !is_ncname_start(c) {
            self.report_char(c);
            return None;
        }
        self.bump();
        while self.peek().is_some_and(is_ncname_char) {
            self.bump();
        }
        self.report_stop();
        Some(self.slice(start))
    }

    fn parse_nmtoken(&mut self) -> Option<String> {
        let start = self.pos;
        while self.peek().is_some_and(is_name_char) {
            self.bump();
        }
        if self.pos > start {
            Some(self.slice(start))
        } else {
            None
        }
    }

    /// QName = NCName | NCName ':' NCName (xmlParseQName, parser.c:8779). A name that is not a
    /// well-formed QName (`a:b:c`, `:foo`, `a:`) raises `xmlNsErr(XML_NS_ERR_QNAME)`
    /// (:8791/:8808/:8827, ERROR level) which is TOLERATED: libxml2 logs to stderr but continues
    /// parsing. libxml2 keeps a fallback name in that case; for `a:b:c` it is ("a", "b:c") and for
    /// `:foo` / `a:` it is (NULL, whole name) — the serialization is identical to our (NULL, whole
    /// name) representation because an undefined prefix keeps the full qualified name either way.
    /// Returns `(prefix, local)`, or Ok(None) when no NCName could start and no ':' follows (the
    /// caller reports NAME_REQUIRED — a FATAL, :9281). The THREE malformed-QName texts, each raised
    /// at the offset the C's `cur` was at (:8791 / :8808 / :8827). Probed N4/N5/N6: `:a` blames
    /// column 6 (just past the whole name, because `xmlParseName` consumed it), `a:` blames column
    /// 6 (the NCName consumed NOTHING, so `cur` sits on the `>`), and `a:b:` blames column 7 — the
    /// SECOND colon, because :8827 raises BEFORE its NEXT.
    fn parse_qname(&mut self) -> Result<Option<(Option<String>, String)>, Error> {
        self.parse_qname_road(true)
    }

    /// `raise` is FALSE on the END-TAG road taken when the START tag had NO prefix:
    /// `xmlParseQNameAndCompare` (parser.c:8866-8872) delegates to `xmlParseNameAndCompare` there
    /// and NEVER calls `xmlParseQName`, so no `Failed to parse QName` block is raised. Probed E3
    /// (`<r><a></a:b:c></r>` answers ONE block, the mismatch) against E6 (`<r><p:a></p:b:c></r>`,
    /// whose start tag IS prefixed, which answers the QName block in front of it).
    fn parse_qname_road(&mut self, raise: bool) -> Result<Option<(Option<String>, String)>, Error> {
        let start = self.pos;
        self.look()?;
        let first = self.parse_ncname();
        let first = self.short_name(first, if raise { "NCName" } else { "Name" })?;
        if raise {
            self.look_along_name(start)?;
        }
        let Some(first) = first else {
            // A name that was too long has been read already.
            let start = self.pos;
            // No leading NCName: only a fallback if a ':' follows. xmlParseName
            // accepts ':' as a first character (parser.c:3365-3367), so the
            // fallback name is the whole Nmtoken (":foo" → ":foo").
            if self.peek() != Some(':') {
                return Ok(None);
            }
            self.parse_nmtoken();
            // parser.c:8789-8795 — `xmlParseName` returned, THEN the error.
            if raise {
                self.record_ns(
                    self.pos,
                    "NS_ERR_QNAME",
                    format!("Failed to parse QName '{}'", self.slice(start)),
                    [Some(self.slice(start).to_string()), None, None],
                );
            }
            return Ok(Some((None, self.slice(start))));
        };
        if self.peek() == Some(':') {
            self.look()?;
            self.bump();
            let from = self.pos;
            let second = self.parse_ncname();
            let second = self.short_name(second, "NCName")?;
            self.look_along_name(from)?;
            let Some(second) = second else {
                // `a:` — parser.c:8804-8810. `cur` is where the second NCName
                // stopped, i.e. nothing was consumed.
                if raise {
                    self.record_ns(
                        self.pos,
                        "NS_ERR_QNAME",
                        format!("Failed to parse QName '{}:'", first),
                        [Some(first.to_string()), None, None],
                    );
                }
                self.parse_nmtoken();
                return Ok(Some((None, self.slice(start))));
            };
            if self.peek() == Some(':') {
                // `a:b:c` / `a:b:` — parser.c:8822-8827 raises BEFORE the NEXT,
                // so `cur` is still on the second colon.
                if raise {
                    self.record_ns(
                        self.pos,
                        "NS_ERR_QNAME",
                        format!("Failed to parse QName '{}:{}:'", first, second),
                        [Some(first.to_string()), Some(second.to_string()), None],
                    );
                }
                // parser.c:8829-8844: NEXT eats the second
                // colon, `xmlParseName` parses the rest (NULL when it cannot
                // START a Name, e.g. a digit — then the rest is NOT consumed),
                // and `xmlBuildQName(rest, second)` re-joins it under the SECOND
                // segment while `*prefix = p` keeps the FIRST segment as the
                // prefix. The re-joined name serializes identically (an
                // undefined prefix re-joins, parse_element:2562-2568), so this
                // feeds the mismatch/namespace MESSAGE args, not the tree.
                self.bump();
                let local = match self.parse_name() {
                    Some(rest) => format!("{second}:{rest}"),
                    None => format!("{second}:"),
                };
                return Ok(Some((Some(first), local)));
            }
            return Ok(Some((Some(first), second)));
        }
        Ok(Some((None, first)))
    }
}

/// The characters as a string. Nearly all runs are ASCII, which is copied without a look at the
/// length of each character.
fn string_of(run: &[char]) -> String {
    if run.iter().all(char::is_ascii) {
        let bytes = run.iter().map(|&c| c as u8).collect();
        if let Ok(text) = String::from_utf8(bytes) {
            return text;
        }
    }
    let mut text = String::with_capacity(run.iter().map(|c| c.len_utf8()).sum());
    text.extend(run);
    text
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests;
