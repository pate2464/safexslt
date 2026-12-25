//! The HTML parser: from text to a tree. This file has the parser
//! context, the stack mechanics every tag handler drives, and the start tag
//! (`htmlParseStartTag`) with its attribute list.
//!
//! Ground truth: libxml2 2.11.9 `HTMLparser.c` + `SAX2.c` (the oracle's
//! libxml2). The HTML parser context IS an `xmlParserCtxt` (HTMLparser.h:27
//! typedef), and the tree is built by the generic SAX2 handlers
//! (`xmlSAX2InitHtmlDefaultSAXHandler`, SAX2.c:2963) — so this module ports
//! the TREE SIDE of `xmlSAX2StartElement`/`xmlSAX2EndElement` (SAX2.c:1602 /
//! :1819) plus the name-stack machinery (`htmlnamePush`/`htmlnamePop`,
//! HTMLparser.c:155/187) and the `htmlAutoClose` family (:1463-1590) +
//! `htmlCheckImplied` (:1638).
//!
//! ERROR MODEL: NO HTML parse error ever rejects the document — `htmlDoRead` (:6945) DISCARDS
//! `htmlParseDocument`'s return and hands back `ctxt->myDoc`. `fatal` below mirrors
//! `!ctxt->wellFormed` as a RECORDED fact only; it never turns into an `Err`. `instate ==
//! XML_PARSER_EOF` (`halted`) comes from two places: `nodePush`'s depth check (parser.c:1778,
//! `xmlParserMaxDepth` = 256), and the content loop's copy of a name when no element is open, which
//! counts as a lack of memory (HTMLparser.c:4830). The errors are printed after the parse
//! (`errors.rs`).
//!
//! Names and nodes are TWO parallel stacks in the C (`nameTab`/`nodeTab`)
//! that every call site pushes and pops together, so one pair of stacks is
//! kept here; the only divergence the C can produce (a halted `nodePush`
//! leaving the name pushed but the node refused) is preserved by `tree_start`
//! returning `None` WITHOUT touching `names`.
//!
//! The context also holds the input and the position in it (the C's `ctxt->input`). The submodules
//! hold the rest of the parser: [`tags`] the start and end tags, [`content`] text, references,
//! scripts, comments and the DOCTYPE, [`input`] the entry points and encodings, [`windows`] how far
//! the C reads ahead.
//!
//! GROUND TRUTH: `third_party/release-src/libxml2-2.11.9/` — the oracle's
//! libxml2. `third_party/libxml2/` is 2.16 and DIFFERS (its htmlParseEndTag
//! skips attributes and has HTML5 branches; 2.11.9's does neither).

mod broken;
mod content;
mod input;
mod looks;
mod tags;

pub use input::*;

use std::borrow::Cow;

use crate::Error;
use crate::parse::decode::{self, Encoding};
use crate::parse::parser::{is_byte_char, is_char, is_pubid_char};
use crate::serialize::{html_is_boolean_attr, html_tag_known};
use crate::tree::{Document, NodeId, NodeKind};

use super::encoding::{self, Regime, Switch};
use super::errors::{HtmlError, code};
use super::{
    HUGE, Source, end_priority, entity_value, html_tag_is_empty, is_auto_close, is_blank_ch,
    max_length, no_char_at, no_char_length, parse_att_value, parse_char_ref, parse_entity_ref,
    parse_html_name, parse_html_name_non_invasive, parse_name_at, skip_blanks, tables, with_huge,
};

/// IS_ASCII_LETTER (chvalid.h) — `a`..`z`, `A`..`Z`; nothing else.
fn is_ascii_letter(c: u8) -> bool {
    c.is_ascii_alphabetic()
}

/// `XML_MAX_TEXT_LENGTH`, for the tests.
#[cfg(test)]
const TEXT_MAX: usize = crate::parse::TEXT_MAX;

/// `HTML_PARSE_NOIMPLIED` (HTMLparser.h:200) — xsltproc's option bits never
/// set it (XSLT_PARSE_OPTIONS hits no html option bit), but the guard is
/// ported for faithfulness.
const HTML_PARSE_NOIMPLIED: u32 = 1 << 13;

/// `HTML_PARSE_NODEFDTD` (HTMLparser.h:194) — skip the default "html" 4.0
/// Transitional internal subset htmlParseDocument builds at the END
/// (:5055-5062). xsltproc's option bits never set it.
const HTML_PARSE_NODEFDTD: u32 = 1 << 2;

/// `HTML_PARSE_RECOVER` (HTMLparser.h:193) → `ctxt->recovery`
/// (htmlCtxtUseOptions :6881-6885); it only steers htmlParseScript's close-tag
/// rule (:3113-3131). xsltproc's bits never set it, so the branch is dead for
/// us — ported for faithfulness and covered by a unit test that sets the bit.
const HTML_PARSE_RECOVER: u32 = 1 << 0;

/// The default internal subset htmlParseDocument creates when the document
/// carries no DOCTYPE (:5058-5061): name "html", the 4.0 Transitional public
/// id and the LOOSE system id. Nothing in xsltproc's output reads it — the
/// input document's `intSubset` is never serialized — but [`HtmlCtx::int_subset`]
/// records it so the field is not left half-built.
const DEFAULT_PUBLIC_ID: &str = "-//W3C//DTD HTML 4.0 Transitional//EN";
const DEFAULT_SYSTEM_ID: &str = "http://www.w3.org/TR/REC-html40/loose.dtd";

/// `xmlParserMaxDepth` (parser.c:149) — `nodePush` (parser.c:1778) refuses
/// the push when the open-element count is ABOVE it: 257 elements stay open,
/// the 258th halts the parser.
const PARSER_MAX_DEPTH: usize = 256;

/// `HTML_PARSER_BIG_BUFFER_SIZE` (HTMLparser.c:39) — the character-data buffer cap: a text run is
/// handed to the tree every 1000 BYTES. The split IS observable, because `areBlanks` is re-decided
/// per chunk and its answer depends on the char just past the buffer: probed (`<html>` + 999
/// blanks + `<p>x</p>`) keeps the blanks under `html`, while `big1000.html` (1001) flushes a chunk whose
/// CUR is a blank, so htmlCheckParagraph fires and a `p` appears (probed).
const BIG_BUFFER_SIZE: usize = 1000;

/// A parsed DOCTYPE declaration — the three identifiers `htmlParseDocTypeDecl`
/// hands to `xmlSAX2InternalSubset` (HTMLparser.c:3725).
///
/// None of them is observable in xsltproc's output: the input document's `intSubset` is never
/// serialized (libxslt builds a FRESH result tree, whose `intSubset` is NULL) and nothing else in
/// libxslt reads it (probed: identity `--html` → the output starts at `<html>`, no `<!DOCTYPE
/// ...>`). It is kept because htmlParseDocument (:5055-5062) asks whether one exists before
/// creating the default "html" 4.0 Transitional subset, and because a DOCTYPE's real effect is
/// where it leaves the CURSOR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocType {
    /// `htmlParseName`'s result — CASE-SENSITIVE and `None` when the name is missing or runs to the
    /// end of the input.
    pub name: Option<String>,
    /// The PubidLiteral of a `PUBLIC` external ID (`None` for `SYSTEM` or none).
    pub public_id: Option<String>,
    /// The SystemLiteral (`None` when absent, unquoted, or holding an invalid
    /// char — `htmlParseSystemLiteral` returns NULL then, not a partial value).
    pub system_id: Option<String>,
}

/// IS_CHAR_CH for a single byte (:3001) — `xmlIsChar_ch` (chvalid.h:108): tab,
/// LF, CR and anything >= 0x20, so EVERY byte of a multi-byte UTF-8 char passes.
fn is_char_byte(c: u8) -> bool {
    is_byte_char(char::from(c))
}

/// IS_PUBIDCHAR_CH for a single byte (:3055) — `xmlIsPubidChar_tab` (chvalid.c:27-56, 84 entries,
/// decoded by our probes): LF, CR, space and ` !#$%'()*+,-./0-9:;=?@A-Z_a-z`. NO tab, and nothing
/// at or above 0x80, so a multi-byte char inside a PubidLiteral fails byte by byte.
fn is_pubid_byte(c: u8) -> bool {
    is_pubid_char(char::from(c))
}

/// The HTML parse context (libxml2's `htmlParserCtxt` = `xmlParserCtxt`).
///
/// Field correspondence: `names` = `nameTab`, `nodes` = `nodeTab` (parallel,
/// `cur()` = `ctxt->node`), `html` = `ctxt->html` (1 initially — :5175/:6930 —
/// 3 once "head" is pushed, 10 once "body"; htmlCheckImplied reads it as
/// "head/body already seen"), `depth` = `ctxt->depth` (the misplaced-tag
/// counter htmlParseStartTag/EndTag share), `fatal` = `!wellFormed`
/// (recorded, never rejecting), `halted` = `instate == XML_PARSER_EOF &&
/// disableSAX` (the nodePush depth halt), `options` = the html parse options
/// (xsltproc's bits).
#[derive(Debug)]
pub struct HtmlCtx {
    /// The tree being built (root = the document node).
    pub doc: Document,
    /// `nameTab` — the open element names, lowercased by the tag scanners.
    pub names: Vec<String>,
    /// `nodeTab` — the open element nodes, parallel to `names`.
    pub nodes: Vec<NodeId>,
    /// `ctxt->html`: 1 → 3 (head seen) → 10 (body seen).
    pub html: usize,
    /// `ctxt->depth`: bumped by htmlParseStartTag for a DISCARDED misplaced
    /// html/head/body tag; htmlParseEndTag decrements it instead of popping.
    pub depth: usize,
    /// `!ctxt->wellFormed` — recorded; htmlDoRead discards the parse result,
    /// so it never rejects the document (probed).
    pub fatal: bool,
    /// The errors themselves, in the order they were found.
    pub errors: Vec<HtmlError>,
    /// How the text came from the bytes.
    pub source: Source,
    /// The parser halted (nodePush depth limit): instate=EOF, disableSAX=1.
    pub halted: bool,
    /// `ctxt->disableSAX` set WITHOUT a halt: `xmlNextChar`'s INVALID_CHAR arm — `__xmlErrEncoding`
    /// (parserInternals.c:132-152) for a byte that is not proper UTF-8, `xmlErrEncodingInt`
    /// (:188-206) for a value IS_CHAR rejects — raises XML_ERR_FATAL and, with `recovery == 0`
    /// ([`HtmlCtx::recovery`], always false for xsltproc), sets `disableSAX = 1` while leaving
    /// `instate` ALONE. The parse therefore CONTINUES: every callback guarded by
    /// `!ctxt->disableSAX` goes silent — char data (:3212/:3241), comments (:3566), PIs
    /// (:3373/:3438), the script/style run still open at the end (:3161) and the content loop's
    /// stray `<` (:4891) — while `startElement` (:4128), `endElement` (:4241) and
    /// `htmlParseReference`'s `characters` (:4287-4305) are NOT guarded and still fire. Probed:
    /// `<p\xe9>x</p><q>y</q>` → the judge keeps `E[html]|E[body]|E[p]|E[q]` with NO text node at
    /// all.
    pub disable_sax: bool,
    /// Where the text runs out: the first look for more text at this place or behind it ends the
    /// parse, because the rest of the input could not be converted.
    pub runs_out: Option<usize>,
    /// Where the buffer of libxml2 starts, in a document that can get too long for it.
    pub window: Option<usize>,
    /// The whole text, while [`Self::input`] ends where the text ran out.
    pub whole: Option<String>,
    /// Whether the document was there before the parse ended (`startDocument`).
    pub started: bool,
    /// The html parse options (htmlCtxtUseOptions).
    pub options: u32,
    /// `ctxt->keepBlanks` — htmlCtxtUseOptions (:6874-6880) sets 1 unless
    /// XML_PARSE_NOBLANKS is passed; xsltproc's bits never include it, so this
    /// is always true for us. It only steers `are_blanks`'s branch (a blank run
    /// goes to `characters` either way — `xmlSAX2IgnorableWhitespace`,
    /// SAX2.c:2685, is a NO-OP).
    pub keep_blanks: bool,
    /// The decoded input text (`ctxt->input->base`..`end`) — the tag/attribute
    /// scanners read it through [`Self::cur_byte`] / [`Self::nxt`].
    pub input: String,
    /// The cursor: the byte offset into [`Self::input`]
    /// (`CUR_PTR - ctxt->input->base`). Every scanner advances it.
    pub pos: usize,
    /// `ctxt->myDoc->intSubset` — set by the FIRST DOCTYPE only (see
    /// [`HtmlCtx::sax_internal_subset`]). htmlParseDocument (:5055-5062) reads
    /// it to decide whether to create the default "html" subset; nothing in
    /// xsltproc's output does.
    pub int_subset: Option<DocType>,
    /// The FIRST `<meta>` tag whose attribute walk names an encoding — `(pos, name)`, `pos` being
    /// the cursor when
    /// `htmlCheckMeta` runs, i.e. the `>` that ends the tag. The C records
    /// nothing here: `htmlCheckEncodingDirect` switches the DECODING of the
    /// resource from `pos` on, which only [`html_parse_bytes`] can express.
    /// `None` after the first one, because that call sets `input->encoding`
    /// and every LATER charset name is then a no-op (:3801).
    pub meta_event: Option<(usize, String)>,
    /// The spans the parse walked with the raw `CUR` macro, `(start, end)` in [`Self::input`]
    /// offsets: DOCTYPE declarations and what is skipped in a bogus tag or comment. A non-ASCII
    /// byte inside one NEVER reaches `htmlCurrentChar`, so it cannot start the flow conversion.
    pub raw_ranges: Vec<(usize, usize)>,
    /// Where an encoding switch cut a start tag's `>` —
    /// only [`html_parse_bytes`]'s RE-PARSE ever sets it. The C runs
    /// `htmlCheckMeta` from htmlParseStartTag (:4121) with the cursor ON the
    /// `>`, and the re-decode (:3851-3866) starts AT that byte: a 2-byte target
    /// pairs the `>` with the byte after it, so the tag NEVER closes. The
    /// attribute loop must therefore stop here (the C stopped because it saw
    /// `>`), and htmlParseElementInternal's closing check then runs against
    /// whatever the re-decode produced at this offset — usually not `>`, so
    /// the GT_REQUIRED road pops the tag (the element stays in the tree).
    /// Probes c08/c09/e10/a18: `E[html]|E[head]|E[meta]|E[body]|E[p]|T[...]`.
    pub tag_cut: Option<usize>,
    /// libxml2's `ctxt->input->line`, the 1-based line the cursor
    /// is on. `htmlCtxtUseOptions` sets `linenumbers = 1` (HTMLparser.c:6907)
    /// and `htmlNewInputStream` starts the counter at 1 (:2354), so this is
    /// maintained with the SAME ANCHOR pair `parse::parser` uses: [`Self::line_base`]
    /// is the line at [`Self::line_anchor`] (a `pos`), and the newlines between
    /// the two are counted lazily and exactly once by [`Self::line`].
    ///
    /// WHY counting every LF is exact here (unlike the XML reader's internal
    /// entity frames): the HTML parser advances the cursor through only THREE
    /// primitives, and ALL of them bump the line on a LF —
    /// * `NEXTL(l)` (:314-319) — the tag/attribute/comment/PI/char-data/script
    ///   scans;
    /// * `NEXT` = `xmlNextChar` (parserInternals.c:553-556) — the bogus-comment
    ///   scan (:2547), the bogus tag/attribute dumps (:3990/:4110), the end tag's
    ///   skip-to-`>` (:4187), the DOCTYPE's bogus content (:3715), the System/
    ///   Pubid literals (:3006/:3061) and every single-character skip;
    /// * `htmlSkipBlankChars` (:589).
    ///
    /// The only primitive that does NOT count is `SKIP(n)` (:287), and every one
    /// of its 13 call sites skips a fixed ASCII delimiter (`<!--`, `-->`, `<?`,
    /// `?>`, `</`, `<!DOCTYPE`, `SYSTEM`, `PUBLIC`) — never a newline. So no LF
    /// is ever passed uncounted and the naive count over [`Self::input`] is the
    /// C's own counter (probed: `target/probe-m34c2ay` p1-p13).
    line_anchor: usize,
    line_base: u32,
}

impl HtmlCtx {
    /// A fresh context: empty document, empty stacks, `html = 1`
    /// (htmlInitParserCtxt :5175 / htmlDoRead :6930), no errors, no input.
    pub fn new() -> Self {
        let mut doc = Document::new();
        doc.is_html = true;
        HtmlCtx {
            doc,
            names: Vec::new(),
            nodes: Vec::new(),
            html: 1,
            depth: 0,
            fatal: false,
            errors: Vec::new(),
            source: Source::default(),
            halted: false,
            disable_sax: false,
            runs_out: None,
            window: None,
            whole: None,
            started: false,
            options: 0,
            keep_blanks: true,
            input: String::new(),
            pos: 0,
            int_subset: None,
            meta_event: None,
            raw_ranges: Vec::new(),
            tag_cut: None,
            line_anchor: 0,
            line_base: 1,
        }
    }

    /// A context already holding the decoded text to parse (the `html_parse` sets it after the
    /// encoding sniffing).
    pub fn with_input(input: &str) -> Self {
        let mut ctx = Self::new();
        ctx.input = input.to_string();
        ctx
    }

    /// `CUR` — the byte at the cursor; `None` at the end of the input (the C
    /// reads the buffer's NUL terminator there, so it compares equal to 0).
    pub fn cur_byte(&self) -> Option<u8> {
        self.input.as_bytes().get(self.pos).copied()
    }

    /// `CUR == 0` — the end of the resource. The C reads the buffer's NUL
    /// TERMINATOR there, so a literal NUL byte in the input is INDISTINGUISHABLE
    /// from it and every `CUR == 0` test fires at it too: the parse STOPS. It
    /// also keeps htmlParseContentInternal from spinning — its last branch
    /// (htmlParseCharData) breaks on a NUL without advancing, so without this
    /// the loop would re-enter that branch forever.
    fn at_end(&self) -> bool {
        matches!(self.cur_byte(), None | Some(0))
    }

    /// `NXT(n)` — the byte n positions ahead of the cursor (`None` past the
    /// end; the C reads the NUL terminator there).
    pub fn nxt(&self, n: usize) -> Option<u8> {
        self.input
            .as_bytes()
            .get(self.pos.saturating_add(n))
            .copied()
    }

    /// `SKIP_BLANKS` (htmlSkipBlankChars, HTMLparser.c:584).
    pub fn skip_blanks(&mut self) {
        let start = self.pos;
        self.pos = skip_blanks(&self.input, start);
        if self.pos > start && self.at_end() {
            self.look();
        }
    }

    /// libxml2's `ctxt->input->line`: the 1-based line [`Self::pos`]
    /// is on. Counting runs from [`Self::line_anchor`] to `pos`, and the anchor
    /// then moves to `pos`, so every character is scanned at most once over a
    /// whole parse. The C bumps the counter PER CHARACTER (`NEXTL` :314,
    /// `xmlNextChar` parserInternals.c:553, `htmlSkipBlankChars` :589) — this is
    /// the same answer computed lazily (see the [`Self::line_anchor`] field note
    /// for why no LF is ever skipped uncounted).
    fn line(&mut self) -> u32 {
        if self.pos < self.line_anchor {
            self.line_anchor = self.pos;
        }
        self.line_base += self.count_lf(self.line_anchor..self.pos);
        self.line_anchor = self.pos;
        self.line_base
    }

    /// How many LFs sit in `range` (the lazy line count's unit).
    /// A `\r` NEVER counts: the C compares the byte against `'\n'` only, so a
    /// CRLF file advances by one line per pair (the same rule as in the XML reader).
    fn count_lf(&self, range: std::ops::Range<usize>) -> u32 {
        let lf = self.input.as_bytes()[range]
            .iter()
            .filter(|&&c| c == b'\n')
            .count();
        u32::try_from(lf).unwrap_or(u32::MAX)
    }

    /// Stamp a node the builder just created with the current line
    /// (SAX2.c:1666-1672 element, :1924-1934 text, :2720-2727 PI, :2780-2787
    /// comment — every one reads `ctxt->input->line` at the moment the node
    /// lands in its parent). The caller must have consumed the whole construct
    /// already, which is what makes an element's line the line its start tag
    /// ENDS on and a comment's the line its `-->` ends on (probed
    /// `target/probe-m34c2ay` p2/p3).
    fn stamp(&mut self, node: NodeId) {
        let line = self.line();
        self.doc.get_mut(node).line = line;
    }

    /// `ctxt->name` — the top of the name stack (NULL when empty).
    pub fn name(&self) -> Option<&str> {
        self.names.last().map(String::as_str)
    }

    /// `ctxt->node` — the top of the node stack (NULL when empty).
    pub fn cur(&self) -> Option<NodeId> {
        self.nodes.last().copied()
    }

    /// `htmlnamePush` (HTMLparser.c:155) — the `html` counter updates FIRST
    /// (head → 3, body → 10, each only when currently below), then the name
    /// is pushed. The C's grow/realloc and return index are unobservable.
    pub fn name_push(&mut self, name: &str) {
        if self.html < 3 && name == "head" {
            self.html = 3;
        }
        if self.html < 10 && name == "body" {
            self.html = 10;
        }
        self.names.push(name.to_string());
    }

    /// `htmlnamePop` (:187) — pop the name stack; `None` when already empty.
    pub fn name_pop(&mut self) -> Option<String> {
        self.names.pop()
    }

    // ---- The driver ----------------------------------------

    /// `htmlParseDocument` (2.11.9 HTMLparser.c:4952) — a whole document, over
    /// text that is ALREADY DECODED (see [`html_parse`]).
    ///
    /// The C order: SKIP_BLANKS, the DOCUMENT_EMPTY check, the two "comments
    /// and PIs before any content" loops with the DOCTYPE between them, the
    /// content loop, `htmlAutoCloseOnEnd` at the end of the input, and finally
    /// the default internal subset (:5055-5062).
    ///
    /// NOT here: the BOM sniffing (:4970-4983, `xmlDetectCharEncoding` →
    /// `xmlSwitchEncoding`) — that belongs to the byte-level entry,
    /// `sax->startDocument` / `sax->endDocument` are dropped:
    /// `ctxt->version` is NULL for HTML (htmlInitParserCtxt :5126), so
    /// xmlSAX2StartDocument writes nothing to the tree, and endDocument has no
    /// tree side at all.
    pub fn parse_document(&mut self) {
        self.open_window();
        self.skip_blanks();
        if self.at_end() {
            // XML_ERR_DOCUMENT_EMPTY "Document is empty" — RECORDED only: htmlDoRead (:6945)
            // discards the return and hands back the tree, which is empty (probed: rc 0, no output
            // at all).
            self.error(code::DOCUMENT_EMPTY, "Document is empty");
        }
        self.started = !self.disable_sax;
        self.parse_leading_marks();
        if self.at_doctype() {
            self.parse_doc_type_decl();
        }
        self.skip_blanks();
        self.parse_leading_marks();
        self.parse_content_internal();
        if self.at_end() {
            // CUR == 0 — htmlAutoCloseOnEnd (:5035). The content loop's own
            // "fifth case" already closed everything on the way out, so this
            // is idempotent; it is kept because the C calls it unconditionally
            // here (a HALTED parse can leave elements open — :5035 runs anyway).
            self.auto_close_on_end();
        }
        if self.options & HTML_PARSE_NODEFDTD == 0 && self.int_subset.is_none() {
            self.int_subset = Some(DocType {
                name: Some("html".to_string()),
                public_id: Some(DEFAULT_PUBLIC_ID.to_string()),
                system_id: Some(DEFAULT_SYSTEM_ID.to_string()),
            });
        }
        if let Some(whole) = self.whole.take() {
            self.input = whole;
        }
    }

    /// The "Parse possible comments and PIs before any content" loop of
    /// htmlParseDocument — the C writes it TWICE (:5005-5013 before the
    /// DOCTYPE, :5029-5036 after it), same code, so one helper.
    ///
    /// Both handlers carry their own guard, so calling them both every
    /// iteration is safe: whichever shape the condition matched consumes at
    /// least two bytes (`<!--` → SKIP(4), `<?` → SKIP(2)), so the loop always
    /// makes progress and can never spin.
    fn parse_leading_marks(&mut self) {
        while self.at_comment_or_pi() {
            self.parse_comment();
            self.parse_pi();
            self.skip_blanks();
        }
    }

    /// The loop's condition (:5005-5008 / :5029-5032): `<!--` or `<?` at the cursor. Probed → the
    /// comment, the PI, then the DOCTYPE (no node) and the content; `g6.html` → the PI first.
    fn at_comment_or_pi(&self) -> bool {
        if self.cur_byte() != Some(b'<') {
            return false;
        }
        match self.nxt(1) {
            Some(b'!') => self.nxt(2) == Some(b'-') && self.nxt(3) == Some(b'-'),
            Some(b'?') => true,
            _ => false,
        }
    }

    /// `htmlParseContentInternal` (2.11.9 HTMLparser.c:4741) — the content
    /// loop, the only place the whole document is walked.
    ///
    /// `currentNode` / `depth` are the C's bookkeeping for "has this node been
    /// popped out during parsing of the next element": `currentNode` is the top
    /// name AS OF THE LAST REFRESH and `depth` the name count then. They are
    /// NOT kept in sync with the stacks — the auto-close branch `continue`s
    /// without refreshing, and the check below is what re-syncs them. Keeping
    /// them separate is observable: the script/style branch (:4838) tests
    /// `currentNode`, not `ctxt->name`.
    ///
    /// Branch order, exactly as in the C:
    /// 1. `</` → htmlParseEndTag, refresh on a pop;
    /// 2. `<` + letter/`_`/`:` → the LOOK-AHEAD name, then htmlAutoClose;
    /// 3. the "popped out" check → finish_element_parsing + refresh;
    /// 4. `currentNode` is script/style → htmlParseScript (raw text);
    /// 5. `<!` → misplaced DOCTYPE / comment / bogus comment;
    /// 6. `<?` → htmlParsePI;
    /// 7. `<` + letter → htmlParseElementInternal + refresh;
    /// 8. any other `<` → characters("<") (NO htmlCheckParagraph) + NEXT;
    /// 9. `&` → htmlParseReference;
    /// 10. end of the input → htmlAutoCloseOnEnd + break;
    /// 11. else → htmlParseCharData.
    pub fn parse_content_internal(&mut self) {
        let mut depth = self.names.len();
        let mut current = self.name().map(str::to_string);

        loop {
            if !self.look() || self.halted {
                // instate == XML_PARSER_EOF (no more text, or the nodePush depth halt).
                break;
            }
            if self.cur_byte() == Some(b'<') && self.nxt(1) == Some(b'/') {
                if self.parse_end_tag() && (current.is_some() || self.names.is_empty()) {
                    depth = self.names.len();
                    current = self.name().map(str::to_string);
                }
                continue;
            }
            if self.cur_byte() == Some(b'<')
                && matches!(self.nxt(1), Some(c) if is_ascii_letter(c) || c == b'_' || c == b':')
            {
                // htmlParseHTMLName_nonInvasive. Its NULL arm (:4779-4795) is
                // UNREACHABLE: the guard above requires exactly the first chars
                // it accepts (:2603-2604), so the C's "dump the bogus tag" loop
                // never runs from here either.
                if let Some(name) = parse_html_name_non_invasive(&self.input, self.pos) {
                    if let Some(top) = self.name() {
                        if is_auto_close(&name, top) {
                            self.auto_close(Some(&name));
                            continue;
                        }
                    }
                }
            }
            if !self.names.is_empty()
                && depth >= self.names.len()
                && current.as_deref() != self.name()
            {
                self.finish_element_parsing();
                depth = self.names.len();
                current = self.name().map(str::to_string);
                if current.is_none() {
                    self.out_of_memory();
                }
                continue;
            }
            if !self.at_end() && matches!(current.as_deref(), Some("script") | Some("style")) {
                self.parse_script();
            } else if self.cur_byte() == Some(b'<') && self.nxt(1) == Some(b'!') {
                if self.at_doctype() {
                    // "Misplaced DOCTYPE declaration" (:4847-4854) — RECORDED,
                    // then parsed anyway (probe g9.html: no node, the cursor
                    // still passes `<!DOCTYPE html>`).
                    let msg = "Misplaced DOCTYPE declaration".to_string();
                    self.error_named(code::STRUCTURE_ERROR, msg, "DOCTYPE");
                    self.parse_doc_type_decl();
                } else if self.nxt(2) == Some(b'-') && self.nxt(3) == Some(b'-') {
                    self.parse_comment();
                } else {
                    self.skip_bogus_comment();
                }
            } else if self.cur_byte() == Some(b'<') && self.nxt(1) == Some(b'?') {
                self.parse_pi();
            } else if self.cur_byte() == Some(b'<') && self.nxt(1).is_some_and(is_ascii_letter) {
                self.parse_element_internal();
                depth = self.names.len();
                current = self.name().map(str::to_string);
                if current.is_none() {
                    self.out_of_memory();
                }
            } else if self.cur_byte() == Some(b'<') {
                // characters("<", 1) — straight to xmlSAX2Text, so NO
                // htmlCheckParagraph and NO entity handling; with no open
                // element it is DROPPED (probe c4.html: `<:foo>` → the text is
                // ":foo>" under an implied p, and no "<" node anywhere).
                //
                // The C's guard on this one (:4889-4893) is `!ctxt->disableSAX`
                // too.
                if !self.disable_sax {
                    self.sax_characters("<");
                }
                self.next();
            } else if self.cur_byte() == Some(b'&') {
                self.parse_reference();
            } else if self.at_end() {
                // CUR == 0 (:4908). A literal NUL byte reads as the terminator
                // here, so the parse STOPS at it and everything after is dropped
                // (see [`Self::at_end`]).
                self.auto_close_on_end();
                break;
            } else {
                self.parse_char_data();
            }
            self.shrink();
        }
    }

    /// HTMLparser.c:4830 and :4882 copy the name of the open element. When none is open there is
    /// nothing to copy, and that is taken for a lack of memory: the reader stops.
    fn out_of_memory(&mut self) {
        if !self.halted {
            self.stop(code::NO_MEMORY, "Memory allocation failed");
        }
    }

    /// `ctxt->recovery` — htmlCtxtUseOptions (:6881-6885) sets it from
    /// HTML_PARSE_RECOVER. xsltproc's option bits never do, so this is always
    /// false in practice.
    fn recovery(&self) -> bool {
        self.options & HTML_PARSE_RECOVER != 0
    }

    /// The char at the cursor — the C's `CUR_CHAR` = `htmlCurrentChar`
    /// (2.11.9 HTMLparser.c:401); `None` at the real end of the input, where the
    /// C reads the buffer's NUL terminator and its loops treat that as `cur == 0`.
    ///
    /// A NUL byte BEFORE the end is NOT the end (:429-434): the C records XML_ERR_INVALID_CHAR
    /// "Char 0x0 out of allowed range" and returns **' '**, so the NUL is consumed as a SPACE by
    /// every CUR_CHAR loop (char data, script, comment, PI). Probed (`<p>a\0b</p>`) → the text node
    /// is `a b` (0x61 0x20 0x62, verified in `out_nul.txt`), and n2/n4/n5/n8 agree. The RAW `CUR`
    /// tests are the other half of the rule and stay on [`Self::cur_byte`]: at the top of the
    /// content loop a NUL byte reads as 0 and ENDS the parse (probe n7 `<p>\0</p>` → no text node
    /// at all). Is the char AT the cursor one of a [`raw_marker_keep`] pair's byte halves
    /// (U+0080..U+00FF)?
    ///
    /// [`crate::serialize::strip_keep_markers`] recognises a pair by exactly this test. The two
    /// 1000-byte flush loops use it to keep a pair out of `nbchar` — the C never copies the
    /// IS_CHAR-rejected byte — and, by pushing both halves inside one block, to keep a pair from
    /// being SPLIT across two flushes: a split leaves a stray prefix in the tree, which the
    /// serializer then collapses against whatever follows it.
    fn pair_byte_at_cursor(&self) -> bool {
        self.input
            .get(self.pos..)
            .and_then(|rest| rest.chars().next())
            .is_some_and(|n| (0x80..=0xFF).contains(&(n as u32)))
    }

    /// Is the char AT the cursor one of the two marker prefixes? The C's `NEXT`
    /// is `xmlNextChar`, and landing on a byte the reader could not decode raises
    /// INVALID_CHAR → **`disableSAX = 1`** without a halt.
    pub(super) fn cursor_is_marker_prefix(&self) -> bool {
        self.input
            .get(self.pos..)
            .and_then(|rest| rest.chars().next())
            .is_some_and(crate::serialize::is_marker_prefix)
    }

    fn cur_char(&mut self) -> Option<char> {
        if !self.look() {
            return None;
        }
        if self.source.half == Some(self.pos) {
            self.complain_about_half(self.pos);
            return self
                .input
                .as_bytes()
                .get(self.pos + 1)
                .copied()
                .map(char::from);
        }
        let c = self.input.get(self.pos..)?.chars().next()?;
        if c > '\x7f' {
            self.close_flow(self.pos);
            self.source.unchecked = false;
        }
        if c == crate::serialize::MARKER_PREFIX {
            self.complain_about_mark(self.pos, super::errors::Origin::Html);
        }
        if c > '\x7f' && self.source.turns().not_utf8 == Some(self.pos) {
            self.read_not_utf8();
        }
        if c == '\0' {
            self.char_out_of_range(0);
            return Some(' ');
        }
        if c > '\x7f' && !is_char(c as u32) {
            self.char_out_of_range(c as u32);
        }
        if let Some(char) = self.no_char_here(c) {
            self.char_out_of_range(char);
        }
        Some(c)
    }

    /// The number that is no character and starts with the character `c` at the cursor.
    fn no_char_here(&self, c: char) -> Option<u32> {
        if c != crate::serialize::KEEP_PREFIX {
            return None;
        }
        no_char_at(&self.input, self.pos)
    }

    /// What `htmlCurrentChar` says about a character that XML forbids (HTMLparser.c:431, :520).
    fn char_out_of_range(&mut self, char: u32) {
        let message = format!("Char 0x{char:X} out of allowed range");
        let mut error = HtmlError::new(code::INVALID_CHAR, self.pos, message);
        error.number = char;
        self.record(error);
    }
}

/// One parsed attribute — `htmlParseAttribute`'s returned name and its
/// `*value`. `None` value = the tag had no `=` (htmlParseAttribute leaves
/// `*value = NULL`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attribute {
    /// The name, lowercased by [`parse_html_name`].
    pub name: String,
    /// The scanned value (entities already expanded), or `None` without an
    /// `=`.
    pub value: Option<String>,
}

/// [`HtmlCtx::parse_start_tag`]'s return — the C's `discardtag`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartTag {
    /// -1: nothing was parsed — the cursor was not on `<`, or the element name
    /// was invalid (the bogus tag was dumped up to the `>`).
    Error,
    /// 0: the name was pushed and the element opened with its attributes.
    Opened,
    /// 1: a misplaced html/head/body tag — discarded. The name stack and the
    /// tree are UNTOUCHED, but auto-close, the implied skeleton, the `depth`
    /// bump and the attribute scan all still happened.
    Discarded,
}

impl Default for HtmlCtx {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
