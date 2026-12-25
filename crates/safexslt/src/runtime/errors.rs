//! Failures of a run: what is printed, when the run stops and what it returns, in libxslt's order (xsltutils.c, `xsltTransformError`).

use super::*;

/// [`PatternErrorSink`] for the transform: a registered function
/// raising `xsltTransformError(tctxt, NULL, NULL, …)` DURING a match pattern.
///
/// [`TransformContext::fn_error`] is the SAME pair for an instruction site; the only difference is
/// the context line's node. xsltPrintErrorContext falls back to `ctxt->inst` when `node` is NULL
/// (xsltutils.c:700-701), and `xsltTestCompMatch` pinned `inst` to `comp->node` around the whole
/// match (pattern.c:977-979, restored at :1101) — so the line names the element the PATTERN was
/// compiled from, reached through [`TransformContext::node_error_context`] exactly like
/// templates.c:812-822's `attr->parent` site. Probed `d-base` / `d-swap`: the judge answers
/// `runtime error: … line 3 element template` and moving the template to line 4 moves the line to 4
/// — the WALK's `xsl:apply-templates` (line 4 in `d-base`) is never named.
impl<'a> PatternErrorSink for TransformContext<'a> {
    fn log_pattern_error(&self, text: &str, owner: NodeRef) -> EvalError {
        let prefix = self.node_error_context(owner);
        self.doc_failures
            .borrow_mut()
            .note_logged_pair(text, Some(prefix));
        EvalError::TransformError(text.to_string())
    }
}

impl PatternNodes for TransformContext<'_> {
    fn kept(&self, pattern: usize, doc: DocId) -> Option<SelectedNodes> {
        let kept = self.pattern_nodes.borrow();
        let (of, nodes) = kept.get(&pattern)?;
        (*of == doc).then(|| Rc::clone(nodes))
    }

    fn keep(&self, pattern: usize, doc: DocId, nodes: &SelectedNodes) {
        if doc == PRIMARY_DOC || self.is_loaded_document(doc) {
            let mut kept = self.pattern_nodes.borrow_mut();
            kept.insert(pattern, (doc, Rc::clone(nodes)));
        }
    }
}

impl TransformContext<'_> {
    /// Drop the nodes kept for `pattern`.
    pub(super) fn forget(&self, pattern: usize) {
        self.pattern_nodes.borrow_mut().remove(&pattern);
    }
}

/// A match PREDICATE's failed evaluation reports through this. libxslt's `xsltEvalXPathPredicate`
/// (templates.c:93-100) sets `ctxt->state = XSLT_STATE_STOPPED` when `xmlXPathCompiledEval` returns
/// NULL and RETURNS 0 — it raises NO `xsltTransformError` pair. The engine lines are libxml2's OWN
/// (written at the raise, once per candidate), so the sink records them through
/// [`TransformContext::note_bare_line`] and raises the FINAL state to STOPPED with
/// [`DocFailures::note_stop_after_error`] — the same shape a failing global leaves
/// (variables.c:1166-1173). The WALK goes on: the caller (`test_predicate_match_keys`) turns the
/// failure into a NON-match and the per-candidate loop continues, so the pair lands once per
/// candidate.
impl<'a> PatternStopSink for TransformContext<'a> {
    fn note_pattern_stop(&self, err: &EvalError) {
        self.note_pattern_error(err);
        self.note_silent_stop();
    }

    fn note_pattern_error(&self, err: &EvalError) {
        match err.unwrap_stack_left() {
            // Elsewhere the namespaces of the expression report these two, but those of a
            // pattern don't know the transform.
            EvalError::UndefinedPrefix(_) => self.note_unbound_node_test(),
            EvalError::UndefinedRefPrefix(reference) => {
                let (kind, name, prefix) = &**reference;
                self.note_unbound_reference(kind, name, prefix);
            }
            _ => {
                for line in engine_error_lines(err) {
                    self.note_bare_line(&line);
                }
            }
        }
    }
}

/// libxslt's `ctxt->state` (xsltInternals.h:1673-1677).
///
/// The three values are NOT interchangeable, and the difference is observable in
/// the CLI:
/// * [`XsltState::Ok`] — the result is written, exit 0.
/// * [`XsltState::Error`] — raised by every logged `xsltTransformError`
///   (xsltutils.c:770-772) and by NOTHING else. It skips no body: `CHECK_STOPPED`
///   only tests STOPPED. xsltproc exits 9 (xsltproc.c:391-392).
/// * [`XsltState::Stopped`] — the run HALTS: `CHECK_STOPPED` (xsltInternals.h:1811)
///   makes every later sequence constructor return without running, and
///   `xsltApplyStylesheetInternal` nulls the result at the END
///   (transform.c:6173). xsltproc exits 10 (:393-394).
///
/// Both non-OK states null the result, so a difftest case cannot tell them apart
/// (both sides fail); the difference is the exit code and which bodies still run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum XsltState {
    #[default]
    Ok,
    Error,
    Stopped,
}

/// The events of a transform whose text the oracle's error log could report. Every field is
/// LAST-WINS, which is what `_error_log.last_error` is — the LAST entry the handler wrote (probed:
/// two parse failures → the oracle names the SECOND). The second kind of entry is `xsl:message`
/// content, written through the SAME handler (xsltutils.c:501-504).
///
/// A failed `document()` LOAD is not recorded: libxslt logs
/// nothing there (functions.c:140-144 `goto out_fragment`), see [`FailedDocSlot`].
#[derive(Default)]
pub(super) struct DocFailures {
    /// The raw uri `xmlParseURI` most recently rejected.
    pub(super) parse: Option<String>,
    /// The `runtime error:` context line (`xsltPrintErrorContext`)
    /// that precedes the rejected-uri message. functions.c:296-299 raises the
    /// rejection with `xsltTransformError(tctxt, NULL, NULL, …)`: `node` is NULL,
    /// so the handler falls back to `ctxt->inst` (xsltutils.c:700-701) and prints
    /// `runtime error: file <inst->doc->URL> line <n> element <name>` BEFORE the
    /// message (xsltutils.c:780 → xsltPrintErrorContext). [`Self::parse_error`]
    /// carries it so sxsltproc prints the pair the judge answers (probe5
    /// `reject-alone`: `… line 3 element variable` + `document() : failed to
    /// parse URI '…'`). `None` (the library tests, which note a rejection without
    /// an instruction) prints the message alone, as before.
    pub(super) parse_prefix: Option<String>,
    /// A monotonic counter — every recorded event takes the next number, so two events can be
    /// compared by ORDER. libxslt LOGS every transform error and the oracle reports the LAST
    /// (`_error_log.last_error`), while our engine stops at the FIRST `Err`; a rejection recorded
    /// AFTER that error is therefore the later message.
    pub(super) seq: u64,
    /// The `seq` of the most recent transform error the engine saw. Noted
    /// for EVERY failing global, not just the first — the walk continues,
    /// so a rejection in a LATER global is still the last message.
    pub(super) err_seq: u64,
    /// The `seq` of the most recent rejected uri.
    pub(super) parse_seq: u64,
    /// The content of the most recent `xsl:message`. `xsltMessage` writes the content through
    /// `ctxt->error` — THE SAME handler `xsltTransformError` uses (xsltutils.c:501-504, 522) — so
    /// the content is an entry in the oracle's error log too and competes by ORDER (a rejection
    /// then `MSGTEXT` → the oracle reports `MSGTEXT`).
    pub(super) msg: Option<String>,
    /// The `seq` of the most recent message.
    pub(super) msg_seq: u64,
    /// `xsl:message @terminate="yes"` set `ctxt->state = XSLT_STATE_STOPPED` (xsltutils.c:527-528)
    /// and logged NO transform error, so the synthetic stop our engine returns is NOT an error-log
    /// entry and must not take a `seq`. Probed S1 (terminate alone → the oracle reports the message
    /// content, log `[0] FATAL`) and S6 (the same shape inside a GLOBAL → `GMSG`); we reported
    /// `xsl:message : terminate` for both.
    ///
    /// The flag is CONSUMED by the next [`Self::note_transform_error`]: that note
    /// IS the stop's own error, because the engine stops at the first `Err` and the
    /// stop is what produced it. A LATER, genuine error is still logged —
    /// `xsltTransformError` never checks the state, it only avoids OVERWRITING a
    /// non-OK one (xsltutils.c:770-777) — so consuming (not clearing forever) is
    /// what keeps a real error after a stop competing by order.
    pub(super) stopped: bool,
    /// The name of the most recent write the security block REFUSED,
    /// logged by [`Self::note_write_denied`]. `xsltDocumentElem` calls
    /// `xsltCheckWrite` on every `xsl:document` / extension output name
    /// (transform.c:3488-3499); a `0` answer is a `xsltTransformError` entry
    /// ("xsltDocumentElem: write rights for %s denied") that sets
    /// `ctxt->state = XSLT_STATE_ERROR` and RETURNS from the element — the walk
    /// goes on, and transform.c:6171-6174 nulls the result at the END.
    ///
    /// Like [`Self::parse`] it is an event the ORACLE names by ORDER, so it
    /// carries its own `seq` and competes with the other recorded entries in
    /// [`Self::recorded_error`]. Unlike a rejected uri it never reaches
    /// [`Self::note_transform_error`] (the engine does NOT stop at it), so
    /// [`Self::forces_failure`] lists it explicitly.
    pub(super) write: Option<String>,
    /// The `seq` of the most recent refused write.
    pub(super) write_seq: u64,
    /// The `runtime error:` context line (`xsltPrintErrorContext`)
    /// that precedes the denied-write message. The C logs the denial through
    /// `xsltTransformError`, whose handler prints the context line from the
    /// CURRENT instruction (`ctxt->inst`) BEFORE the message; [`Self::write_error`]
    /// carries it so sxsltproc prints `runtime error: file … line … element …`
    /// then `xsltDocumentElem: write rights for … denied`, matching the judge.
    /// `None` (the library tests, which note a denial without an instruction)
    /// prints the message alone, as before.
    pub(super) write_prefix: Option<String>,
    /// The text of the most recent AVT site that failed with a
    /// ZERO-SEGMENT template (`foo="{}"`, attrvt.c:236-241, or a stray `}`,
    /// :321-325): the shape where NO expression ran, so the state was still OK
    /// when templates.c:812-822 logged and `xsltTransformError` raised it to
    /// XSLT_STATE_ERROR (xsltutils.c:770-772) → rc 9.
    ///
    /// Like [`Self::write`] the site does NOT abort the walk: `goto error` (templates.c:826) only
    /// RETURNS NULL and BOTH callers ignore it (transform.c:2576 / :2975 — no `goto error`, no
    /// `style->errors++`), and `CHECK_STOPPED` fires only for STOPPED (xsltInternals.h:1811), so a
    /// LATER instruction still runs under this ERROR state. Probed `zero-seg-then-doc`: the judge
    /// writes `o1.xml` and exits 9. The run therefore finishes
    /// `Ok` under a non-OK state, which is why the entry is listed in [`Self::forces_failure`]
    /// beside `write` instead of riding an `Err`.
    pub(super) avt: Option<String>,
    /// The `seq` of the most recent zero-segment AVT failure, so
    /// it competes with the other recorded entries in [`Self::recorded_error`].
    pub(super) avt_seq: u64,
    /// The `runtime error:` context line (`xsltPrintErrorContext`) that precedes the zero-segment
    /// AVT message. templates.c:812-822 raises the site through `xsltTransformError(ctxt, NULL,
    /// attr->parent, …)` — the node is the element OWNING the attribute, NOT `ctxt->inst` — so the
    /// handler prints `runtime error: file <attr->parent->doc->URL> line <n> element <name>` BEFORE
    /// the message (xsltutils.c:697/715-727/780). [`Self::avt_error`] carries it so sxsltproc
    /// prints the pair the judge answers (probed: `… line 3 element out` + `Internal error: Failed
    /// to evaluate the AVT of attribute 'foo'.`). `None` (the library tests, which note the site
    /// without an element) prints the message alone, as before.
    pub(super) avt_prefix: Option<String>,
    /// The text of the most recent "Unexpected XSLT element" site
    /// (transform.c:2798-2801): a `xsl:param` that is not LEADING (the
    /// leading-param loop transform.c:3160-3218 consumed only the front run)
    /// reaches the sequence constructor with `psvi != NULL, func == NULL`
    /// (preproc.c:355-358) and is neither "variable" nor "message" →
    /// `xsltTransformError` logs the `runtime error:` context line +
    /// `Unexpected XSLT element 'param'.` (xsltutils.c:780) and raises the
    /// state from OK (xsltutils.c:770-772).
    ///
    /// Like [`Self::write`] / [`Self::avt`] the site does NOT abort the walk: `goto skip_children`
    /// (:2802) continues the loop and CHECK_STOPPED tests STOPPED only (:3001), so a LATER
    /// instruction still runs : the judge writes an `exsl:document` that FOLLOWS the param and
    /// exits 9 — and transform.c:6173-6176 nulls the result at the END, so the run fails there and
    /// nowhere else (rc 9, xsltproc.c:391-392).
    pub(super) unexpected: Option<String>,
    /// The `seq` of the most recent "Unexpected XSLT element" entry,
    /// so it competes with the other recorded entries in
    /// [`Self::recorded_error`].
    pub(super) unexpected_seq: u64,
    /// EVERY logged transform message, in the order it was logged.
    ///
    /// xsltproc prints EVERY message the handler receives; it does not pick one (the task's
    /// headline: "xsltproc prints EVERY logged message in order, it does not pick one"). The
    /// per-kind fields above are LAST-WINS because the old model reported `_error_log.last_error`;
    /// the LOG is what the C actually writes to stderr. A sheet with TWO misplaced params gets TWO
    /// `runtime error: … element param` + `Unexpected XSLT element 'param'.` pairs.
    ///
    /// [`Self::log_text`] hands the joined text to [`crate::apply_stylesheet`],
    /// which replaces the reported error's text with it — so the CLI's single
    /// `eprintln!` prints the whole log. A sheet with ONE entry is unchanged
    /// (the joined text EQUALS that entry), which is why no earlier probe moves.
    pub(super) log: Vec<String>,
    /// The run's FINAL [`XsltState`], libxslt's `ctxt->state`.
    /// A state is never overwritten by a milder one (xsltutils.c:770-772).
    ///
    /// It is NEVER consumed (the consume rule on [`Self::stopped`] above is about
    /// the error LOG's ordering), and [`crate::apply_stylesheet`] reads it to wrap
    /// the reported error as `Error::Stopped` when it is STOPPED — xsltproc exits
    /// 10 (xsltproc.c:393-394) instead of 9 for ERROR (:391-392).
    pub(super) state: XsltState,
}

/// The text of the functions.c:299 rejection, in ONE place so the
/// log entry and [`DocFailures::parse_error`] can never drift apart.
///
/// The C's handler prints the `runtime error:` context line BEFORE the
/// message (xsltutils.c:780 → xsltPrintErrorContext, built from `ctxt->inst`
/// because functions.c:299 passes `NULL` for `inst`), so the two travel together
/// as ONE logged entry; `None` (the library tests, which note a rejection without
/// an instruction) prints the message alone.
pub(super) fn render_parse(uri: &str, prefix: Option<&str>) -> String {
    match prefix {
        Some(p) => format!("{p}\ndocument() : failed to parse URI '{uri}'"),
        None => format!("document() : failed to parse URI '{uri}'"),
    }
}

/// The text of the transform.c:3492-3494 write denial. The C's handler prints the `runtime error:`
/// context line BEFORE the message
/// (xsltutils.c:780 → xsltPrintErrorContext), so the two travel together as ONE
/// logged entry; `None` (the library tests, which note a denial without an
/// instruction) prints the message alone.
pub(super) fn render_write(filename: &str, prefix: Option<&str>) -> String {
    match prefix {
        Some(p) => format!("{p}\nxsltDocumentElem: write rights for {filename} denied"),
        None => format!("xsltDocumentElem: write rights for {filename} denied"),
    }
}

/// The text of the templates.c:812-822 AVT failure.
///
/// The C raises it through `xsltTransformError(ctxt, NULL, attr->parent, …)`, so
/// `xsltPrintErrorContext` prints the `runtime error:` context line of the element
/// OWNING the attribute BEFORE the message (xsltutils.c:697/715-727/780). The two
/// travel together as ONE logged entry; `None` (the library tests, which note the
/// site without an element) prints the message alone.
///
/// BOTH NULL shapes of `xsltEvalAVT` come from this ONE call
/// site (templates.c:809-830), so the ZERO-SEGMENT road (a [`DocFailures`] entry,
/// rc 9) and the STOPPED road (an `Err`, rc 10) share this builder and can never
/// drift apart.
pub(super) fn render_avt(text: &str, prefix: Option<&str>) -> String {
    render_entry(text, prefix)
}

/// The ONE builder of a logged entry whose text is preceded by the
/// `runtime error:` context line, so the log entry and the [`Error`] a site
/// returns can never drift. Every `xsltTransformError` arm
/// prints the context line FIRST (xsltutils.c:780 → xsltPrintErrorContext) and
/// the message SECOND (:781), and `None` (the library tests, which note a site
/// without an instruction) prints the message alone.
pub(super) fn render_entry(text: &str, prefix: Option<&str>) -> String {
    match prefix {
        Some(p) => format!("{p}\n{text}"),
        None => text.to_string(),
    }
}

/// The C format strings' TRAILING `\n` stripped. Every site below
/// builds its text from a libxslt format string that ends in `\n`
/// (transform.c:4903-4908 / :4916-4918 / :5476-5483, variables.c:924-929), and
/// [`Error::Stopped`] / [`Error::Runtime`] texts carry NO trailing newline — the
/// CLI adds one only when the text is not already newline-terminated. So
/// the log entry and the returned error are built from the SAME stripped text.
pub(super) fn strip_eol(text: &str) -> &str {
    text.strip_suffix('\n').unwrap_or(text)
}

/// variables.c:44 — `xsltComputingGlobalVarMarker`. variables.c:1073 REPLACES `elem->name` with it
/// before the select is evaluated, and :1169 reads it back on the FAILURE path — `elem->name` is
/// restored only at `error:` (:1250), AFTER the message. So the text the judge prints is
/// `Evaluating global variable  var/param being computed failed` — TWO spaces, the format string's
/// own space plus the marker's LEADING one.
pub(super) const COMPUTING_GLOBAL_VAR_MARKER: &str = " var/param being computed";

/// The failing-global message, exactly as variables.c:1166-1172 formats it.
pub(super) fn global_failure_text() -> String {
    format!("Evaluating global variable {COMPUTING_GLOBAL_VAR_MARKER} failed")
}

// ---------------------------------------------------------------------------------
// The WALK-TIME print: every logged entry goes to stderr AT RECORD TIME.
// ---------------------------------------------------------------------------------

/// The bytes of ONE logged entry: libxslt's newline rule
/// (xsltutils.c:523-524 for a message, and every `xsltTransformError` format
/// string ends in `\n`, xsltutils.c:781). An entry built by [`render_entry`] and
/// friends never ends in `\n` ([`strip_eol`]), so it gains one; a terminating
/// `xsl:message` whose content already ends in `\n` gains nothing.
pub(super) fn log_entry_bytes(text: &str) -> String {
    if text.ends_with('\n') {
        text.to_string()
    } else {
        format!("{text}\n")
    }
}

/// Write ONE logged entry to stderr AT RECORD TIME.
///
/// libxslt's handler runs AT ONCE: `xsltTransformError` prints the `runtime error:` context line
/// and then the message (xsltutils.c:780-781 → `error(errctx, "%s", str)`), and `xsltMessage` does
/// the same for its content (xsltutils.c:522-524). Called from every [`DocFailures::note_*`] push,
/// so the entry reaches stderr in the SAME order the C's handler saw it — which is what fixes the
/// message / rejection interleave (the judge answers the rejection then `MSG1`, we answered `MSG1`
/// then the rejection because a message prints at record time while the log printed at the END).
/// xsltproc's CLI adds NOTHING at the end of a failed pass — only the tail (`no result for %s`,
/// xsltproc.c:403-405) — so sxsltproc's two transform arms go silent (the XInclude row and the
/// loader rows are the same precedent).
///
/// The entries without an XSLT context of their own leave here, so in the C library they
/// go to the channel C uses for them ([`BareLine`]).
pub(crate) fn emit_log_entry(text: &str) {
    let Some(sink) = current_bare_sink() else {
        crate::stderr::text(format_args!("{}", log_entry_bytes(text)));
        return;
    };
    if let Some(message) = text.strip_prefix("XPath error : ") {
        sink(BareLine::XPath {
            message,
            source: None,
        });
    } else if text.starts_with("xmlXPathCompOpEval: ") {
        sink(BareLine::Libxml2(&log_entry_bytes(text)));
    } else {
        sink(BareLine::Libxslt(&log_entry_bytes(text)));
    }
}

/// A message that carries no context line, by the C library that writes it.
pub enum BareLine<'a> {
    /// libxml2's `xmlXPathErr`: an entry of its message table, and for an expression that
    /// does not compile the expression with the offset of the error.
    XPath {
        message: &'a str,
        source: Option<(&'a str, usize)>,
    },
    /// An error of libxml2's XML parser in a file that is being loaded.
    Parser(&'a ParserError),
    /// A call of libxml2's `xmlGenericError`.
    Libxml2(&'a str),
    /// A call of `xsltGenericError`, which never asks the transform context's handler.
    Libxslt(&'a str),
}

/// What libxml2 keeps about one error of its XML parser (`xmlError`, xmlerror.h).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParserError {
    /// The words before the message: the element it is about, the domain and the level, as in
    /// `element a: validity error`.
    pub head: String,
    /// libxml2's `xmlErrorLevel`: 1 a warning, 2 an error, 3 a fatal one.
    pub level: i32,
    /// libxml2's `xmlParserErrors` number.
    pub code: i32,
    /// The file being parsed, when it has a name.
    pub file: Option<String>,
    pub line: i32,
    /// The column of the next character, counted from 1.
    pub column: i32,
    /// The text with the line ends libxml2 gives it.
    pub message: String,
    /// The names inside the message (`str1` to `str3`).
    pub names: [Option<String>; 3],
    /// The line number inside the message (`int1`).
    pub number: i32,
    /// The source line around the error and the row with the caret. Inside a parameter entity the
    /// same of the entity's text follow.
    pub context: Vec<String>,
}

/// Takes the lines without a context in place of stderr.
pub type BareSink = Arc<dyn Fn(BareLine<'_>) + Send + Sync>;

thread_local! {
    /// The C library's sink; the CLI has none and prints.
    static BARE_SINK: RefCell<Option<BareSink>> = const { RefCell::new(None) };
}

/// Install (or clear, with `None`) this thread's sink for lines without a context; returns
/// the one before.
pub fn install_bare_sink(sink: Option<BareSink>) -> Option<BareSink> {
    BARE_SINK.with(|slot| slot.replace(sink))
}

pub(crate) fn current_bare_sink() -> Option<BareSink> {
    BARE_SINK.with(|slot| slot.borrow().clone())
}

/// An XPath error of an expression's text, with the dump of the expression.
pub(crate) fn emit_xpath_block(expr: &str, pos: usize, message: &str) {
    match current_bare_sink() {
        Some(sink) => sink(BareLine::XPath {
            message,
            source: Some((expr, pos)),
        }),
        None => {
            for line in parser::error_block(expr, pos, message) {
                crate::stderr::line(format_args!("{line}"));
            }
        }
    }
}

// ---------------------------------------------------------------------------------
// The HOST handler sink: where a message goes when a C library host installed one.
// ---------------------------------------------------------------------------------

/// One call of libxslt's error handler. The kinds differ in the format string C passes,
/// which a host can see: a Python host takes the file, the line and the element out of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogCall<'a> {
    /// The line that says where it happened (`xsltPrintErrorContext`), without its line end.
    Place(&'a str),
    /// A finished text, the argument of a `"%s"`.
    Text(&'a str),
    /// The line end after a message that has none (xsltutils.c:523).
    LineEnd,
}

/// Makes the handler calls of the C library: it picks the handler per call (the context's
/// own when it has one, else the generic one).
pub type ErrorSink = Arc<dyn Fn(LogCall<'_>) + Send + Sync>;

thread_local! {
    /// The sink of the thread the engine runs on. `None` (the CLI, the library
    /// tests, a capi host that installed no handler) keeps the stderr shape:
    /// one `eprint!` per entry, byte-identical to what it was before the sink.
    static LOG_SINK: RefCell<Option<ErrorSink>> = const { RefCell::new(None) };
}

/// Install (or clear, with `None`) the thread's handler sink. The capi installs
/// one on the deep-stack worker before every run; the CLI never does, so its
/// bytes are unchanged. Answers the one before.
pub fn install_log_sink(sink: Option<ErrorSink>) -> Option<ErrorSink> {
    LOG_SINK.with(|slot| slot.replace(sink))
}

fn current_sink() -> Option<ErrorSink> {
    LOG_SINK.with(|slot| slot.borrow().clone())
}

/// `xsltTransformError`'s handler calls (xsltutils.c:780-782): the context line
/// FIRST, then the message — TWO calls, each ending in the C format string's own
/// `\n` (the text is stored stripped). Without a sink the entry prints as ONE
/// `eprint!` of both, byte-identical to [`emit_log_entry`] of the rendered entry.
///
/// Public because the security refusals (parse::parser::security's
/// `xsltCheckWrite`/`xsltCheckWritePath` lines) ride it too: in C they go
/// through `xsltTransformError` (security.c:302-303, :321-323, :396-397), so a
/// host handler must receive them — a bare stderr write would lose them under a
/// host that replaced the generic handler (PHP does).
pub fn emit_transform_error(prefix: Option<&str>, text: &str) {
    match current_sink() {
        Some(sink) => {
            if let Some(p) = prefix {
                sink(LogCall::Place(p));
            }
            sink(LogCall::Text(&log_entry_bytes(text)));
        }
        None => {
            let entry = render_entry(text, prefix);
            crate::stderr::text(format_args!("{}", log_entry_bytes(&entry)));
        }
    }
}

/// `xsltMessage`'s handler calls (xsltutils.c:519-525): the content as-is, then
/// `"\n"` as its OWN call when the content is non-empty and does not already end
/// with one. An empty message prints nothing.
pub(super) fn emit_message(content: &str) {
    match current_sink() {
        Some(sink) => {
            sink(LogCall::Text(content));
            if !content.is_empty() && !content.ends_with('\n') {
                sink(LogCall::LineEnd);
            }
        }
        None if content.is_empty() => {}
        None => crate::stderr::text(format_args!("{}", log_entry_bytes(content))),
    }
}

impl DocFailures {
    /// Record a rejected uri together with its position in the log.
    ///
    /// `prefix` is the `runtime error:` context line the C's handler
    /// prints BEFORE the message (functions.c:299 → xsltTransformError with a NULL
    /// `inst`, so xsltPrintErrorContext falls back to `ctxt->inst`,
    /// xsltutils.c:700-701/780). The two travel together as ONE logged entry, so
    /// the log and [`Self::parse_error`] carry it identically.
    pub(super) fn note_parse(&mut self, uri: &str, prefix: Option<String>) {
        self.seq += 1;
        self.parse_seq = self.seq;
        self.parse = Some(uri.to_string());
        self.parse_prefix = prefix.clone();
        // The log entry is the SAME string [`Self::parse_error`]
        // builds, so a single-entry sheet prints exactly what it printed before.
        // And it goes to stderr HERE, at record time (functions.c:299
        // raises it through `xsltTransformError`, whose handler runs at once).
        let entry = render_parse(uri, prefix.as_deref());
        // TWO handler calls when a sink is installed (the C's context line, then
        // the message); ONE eprint of both without — same bytes either way.
        emit_transform_error(
            prefix.as_deref(),
            &format!("document() : failed to parse URI '{uri}'"),
        );
        self.log.push(entry);
        // functions.c:299 raises the rejection through
        // `xsltTransformError`, which sets `ctxt->state = XSLT_STATE_ERROR`
        // (xsltutils.c:770-772) — the same rule as [`Self::note_transform_error`]:
        // only from OK. [`Self::forces_failure`] already reports the failure; this
        // keeps the STATE itself honest so a later STOPPED site still wins.
        if self.state == XsltState::Ok {
            self.state = XsltState::Error;
        }
    }

    /// Note that the engine saw a transform error. libxslt logs every one and the
    /// oracle names the last, so EVERY error must be noted — a rejection recorded
    /// after the second one still wins.
    ///
    /// EXCEPT the synthetic `xsl:message @terminate="yes"` stop,
    /// which libxslt never logs (xsltutils.c:527-528 sets the state and returns
    /// without calling `xsltTransformError`). [`Self::note_stopped`] raises the
    /// flag and the note here consumes it, so the stop takes no `seq` and the
    /// message logged just before it stays the LAST entry.
    pub(super) fn note_transform_error(&mut self) {
        if self.stopped {
            self.stopped = false;
            return;
        }
        self.seq += 1;
        self.err_seq = self.seq;
        // xsltutils.c:770-772: `if (ctxt->state ==
        // XSLT_STATE_OK) ctxt->state = XSLT_STATE_ERROR;`. The handler NEVER
        // checks the state to decide whether to LOG (it always prints), it only
        // refuses to OVERWRITE a non-OK one — so an error logged after a STOPPED
        // site leaves the state STOPPED, which is what decides the exit code.
        if self.state == XsltState::Ok {
            self.state = XsltState::Error;
        }
    }

    /// Record that `xsl:message @terminate="yes"` stopped the run.
    /// It is a STATE, not a log entry: `xsltMessage` writes the content and then
    /// only sets `ctxt->state` (xsltutils.c:519-528). The sequence constructor
    /// breaks at its next instruction boundary (transform.c:2994-3002, "If
    /// xslt:message was just processed, we might have hit a terminate='yes'"),
    /// which is exactly what returning `Err` from [`TransformContext::message`]
    /// does — probe S2/S3 log nothing after the stop.
    pub(super) fn note_stopped(&mut self) {
        self.stopped = true;
        // The FINAL state outlives the run — `stopped` above is
        // consumed by the next note (log ordering), this one is not (exit code).
        self.state = XsltState::Stopped;
    }

    /// Raise the FINAL state to STOPPED at a site that has
    /// ALREADY logged its own transform error, e.g. a FAILING global
    /// (variables.c:1166-1173: `xsltTransformError(... "Evaluating global
    /// variable %s failed\n")` THEN `ctxt->state = XSLT_STATE_STOPPED`).
    ///
    /// Unlike [`Self::note_stopped`] this does NOT touch the log-ordering
    /// `stopped` flag: the global's error IS a real log entry and must take its
    /// `seq` (the caller notes it first), whereas the terminating message is
    /// never logged (xsltutils.c:527-528 returns without calling
    /// `xsltTransformError`).
    pub(super) fn note_stop_after_error(&mut self) {
        self.state = XsltState::Stopped;
    }

    /// Record the content of an `xsl:message` with its position in the log. `xsltMessage` writes it
    /// through `ctxt->error`, the handler `xsltSetTransformErrorFunc` installed
    /// (xsltutils.c:501-504, 522), so the content is an error-log entry like any other. An EMPTY
    /// content is not recorded: libxslt logs `""` (templates.c:223-224 returns NULL only when there
    /// are NO children), and the oracle's `error.message` truthiness test (xslt.pxi:594) then falls
    /// through to the bare `Error applying stylesheet`, which we cannot produce — so an empty
    /// message may not win. `printed` says whether [`Self::message`] already wrote the content to
    /// stderr AT RECORD TIME (a non-terminating message does, :10730-10738). A message that was
    /// printed is NOT a log entry — adding it would print it twice (probed `attr-msg-then-bad`
    /// answered `MSG` twice). A TERMINATING message is the opposite: `message()` skips the
    /// walk-time print (:10752-10756) and defers the content to the CLI, so it IS an entry and must
    /// be logged in order beside everything before it.
    pub(super) fn note_message(&mut self, content: &str, printed: bool) {
        self.seq += 1;
        self.msg_seq = self.seq;
        self.msg = Some(content.to_string());
        if !printed {
            // The terminating message's content reaches the handler HERE
            // (xsltutils.c:522-524 prints it through the same handler), not at
            // the end of the run: [`emit_message`] carries libxslt's call shape
            // (the content, then `"\n"` as its own call), so a content that
            // already ends in `\n` gains no second call.
            emit_message(content);
            self.log.push(content.to_string());
        }
    }

    /// Record a write the security block refused (transform.c:3489-3497).
    ///
    /// The C's `ret == 0` arm calls `xsltTransformError` — a LOGGED entry that raises `ctxt->state`
    /// to ERROR from OK (xsltutils.c:770-772) — and then RETURNS from the element. The transform
    /// therefore CONTINUES (probed: a second `xsl:document` under a matching `--writesubtree` still
    /// writes its file) and the run only fails at the END, where transform.c:6171-6174 nulls the
    /// result.
    ///
    /// It does NOT consume [`Self::stopped`]: that flag marks the synthetic
    /// `xsl:message @terminate="yes"` stop, which libxslt never logs
    /// (xsltutils.c:527-528). This denial IS logged, so it takes its `seq` like
    /// [`Self::note_parse`] does — and a genuine error AFTER it still competes.
    pub(super) fn note_write_denied(&mut self, filename: &str, prefix: Option<String>) {
        self.seq += 1;
        self.write_seq = self.seq;
        self.write = Some(filename.to_string());
        self.write_prefix = prefix.clone();
        // Same string [`Self::write_error`] builds (context line
        // included: the two travel together as ONE logged entry). Printed HERE, at record time
        // (transform.c:3492-3494).
        let entry = render_write(filename, prefix.as_deref());
        emit_transform_error(
            prefix.as_deref(),
            &format!("xsltDocumentElem: write rights for {filename} denied"),
        );
        self.log.push(entry);
        if self.state == XsltState::Ok {
            self.state = XsltState::Error;
        }
    }

    /// Record a ZERO-SEGMENT AVT site's OWN libxslt text WITHOUT
    /// aborting the walk (templates.c:809-830).
    ///
    /// The C's `goto error` (:826) only returns NULL, and both callers ignore it
    /// (transform.c:2576 / :2975), so the transform goes ON. `xsltTransformError`
    /// raised `ctxt->state` from OK to ERROR here (xsltutils.c:770-772) — the
    /// state was still OK because NO expression ran — and transform.c:6171-6174
    /// nulls the result at the END, so the run fails THERE and nowhere else. That
    /// is exactly the [`Self::note_write_denied`] shape, so the entry takes a
    /// `seq` like a logged message and [`Self::forces_failure`] lists it.
    ///
    /// `prefix` is the `runtime error:` context line the C's handler
    /// prints BEFORE the message. templates.c:812-822 passes `attr->parent` (the
    /// element OWNING the attribute) as the node, so xsltPrintErrorContext names
    /// THAT element, not `ctxt->inst` (xsltutils.c:697/715-727/780). The two travel
    /// together as ONE logged entry, so the log and [`Self::avt_error`] carry it
    /// identically.
    pub(super) fn note_avt_error(&mut self, text: &str, prefix: Option<String>) {
        self.seq += 1;
        self.avt_seq = self.seq;
        self.avt = Some(text.to_string());
        self.avt_prefix = prefix.clone();
        // Same string [`Self::avt_error`] builds (context line included).
        // Printed HERE, at record time (templates.c:812-822).
        let entry = render_avt(text, prefix.as_deref());
        emit_transform_error(prefix.as_deref(), text);
        self.log.push(entry);
        if self.state == XsltState::Ok {
            self.state = XsltState::Error;
        }
    }

    /// Record a "Unexpected XSLT element" site's OWN libxslt text
    /// (transform.c:2798-2801) WITHOUT aborting the walk — the `runtime error:`
    /// context line arrives as `prefix` (the C's `xsltPrintErrorContext` half,
    /// xsltutils.c:780) and the message as `text`.
    ///
    /// The C logs through `xsltTransformError`, which raises `ctxt->state` from
    /// OK to ERROR (xsltutils.c:770-772) and then `goto skip_children` (:2802)
    /// CONTINUES the loop — CHECK_STOPPED tests STOPPED only (:3001) — so a
    /// later instruction still runs and transform.c:6173-6176 nulls the result
    /// at the END. That is exactly the [`Self::note_write_denied`] /
    /// [`Self::note_avt_error`] shape: the entry takes a `seq` like a logged
    /// message and [`Self::forces_failure`] lists it. The text carries the C
    /// format string's trailing `\n` STRIPPED (the CLI prints a `Runtime` with
    /// `eprintln!`).
    pub(super) fn note_unexpected(&mut self, prefix: Option<String>, text: &str) {
        self.seq += 1;
        self.unexpected_seq = self.seq;
        // The judge prints ONE
        // pair PER hit, so EVERY hit must reach the log, not only the last.
        // And EVERY hit prints at its own record time (transform.c:2798). The
        // context line and the message travel as ONE logged entry (the field and
        // the log keep the joined form; the handler sink gets the C's TWO calls).
        let entry = render_entry(text, prefix.as_deref());
        self.unexpected = Some(entry.clone());
        emit_transform_error(prefix.as_deref(), text);
        self.log.push(entry);
        if self.state == XsltState::Ok {
            self.state = XsltState::Error;
        }
    }

    /// Record an entry the C's handler logs through
    /// `xsltTransformError` WITHOUT a site of its own to hang a [`Self`] field on:
    /// the variable-lookup hook's pair (variables.c:2349-2358) and the FAILING
    /// GLOBAL's site pair (variables.c:1166-1172).
    ///
    /// Both take a `seq` like every other logged entry (the log's order is what
    /// xsltproc prints), and both raise the STATE from OK the way
    /// xsltutils.c:770-772 says — the handler NEVER checks the state to decide
    /// whether to LOG, it only refuses to OVERWRITE a non-OK one. Neither has a
    /// last-wins field: [`Self::recorded_error`] only ever answers an entry that
    /// DOES have one, so the CLI prints these through [`Self::log_text`].
    pub(super) fn note_logged_pair(&mut self, text: &str, prefix: Option<String>) {
        self.seq += 1;
        // The log entry is the SAME string the site builds (
        // single-builder rule), so a sheet with ONE entry prints exactly one line.
        // Printed HERE, at record time: the hook's pair (variables.c:2349)
        // and the failing global's pair (variables.c:1166) are raised by
        // `xsltTransformError`, whose handler runs at once — the context line
        // and the message as the C's TWO calls when a sink is installed.
        let entry = render_entry(text, prefix.as_deref());
        emit_transform_error(prefix.as_deref(), text);
        self.log.push(entry);
        if self.state == XsltState::Ok {
            self.state = XsltState::Error;
        }
    }

    /// Record a line libxml2's OWN XPath engine writes — NOT an
    /// `xsltTransformError`.
    ///
    /// Both callers go out through libxml2's generic error channel and never
    /// touch `ctxt->state`, so the exit code stays whatever the XSLT sites
    /// decided: `XPath error : …` comes from xpath.c:705 `xmlXPathErr` →
    /// error.c:413 `xmlFormatError` (`<domain> error : <message>`), and
    /// `xmlXPathCompOpEval: …` is a bare `xmlGenericError` at the op
    /// (xpath.c:13119-13123 / :13172-13176, libxml2 2.11.9). It takes a `seq`
    /// so the log keeps ONE monotonic counter (every recorded event takes the
    /// next number) and nothing else.
    pub(super) fn note_engine_line(&mut self, text: &str) {
        self.seq += 1;
        // Printed HERE, at record time: libxml2's handler writes the
        // line through its own channel at once (error.c:413 / xmlGenericError),
        // beside the hook's pair.
        emit_log_entry(text);
        self.log.push(text.to_string());
    }

    /// Every logged message, joined the way the C writes them (one
    /// `error(errctx, "%s", str)` call per entry, each ending in its own
    /// newline). `None` when nothing was logged, so the caller keeps whatever
    /// error it already had.
    pub(super) fn log_text(&self) -> Option<String> {
        if self.log.is_empty() {
            None
        } else {
            Some(self.log.join("\n"))
        }
    }

    /// Whether a RECORDED event alone makes the transform fail, i.e. whether the
    /// oracle raises at all. A rejected uri set `ctxt->state = XSLT_STATE_ERROR`
    /// (xsltutils.c:770-772) so the result is nulled at the END. An `xsl:message`
    /// does neither, and neither does a failed `document()` LOAD
    /// (no `xsltTransformError` on that path, functions.c:140-144).
    ///
    /// A `@terminate="yes"` stop DOES null the result, but it is not
    /// listed here — [`Self::note_stopped`] is only ever raised by
    /// [`TransformContext::message`] immediately before returning `Err`, so the run
    /// it stops is always `is_err()` and `failed` is already true.
    pub(super) fn forces_failure(&self) -> bool {
        // A refused write raised `ctxt->state` too
        // (transform.c:3492-3494 → xsltutils.c:770-772), so the result is nulled
        // at transform.c:6171-6174 exactly like a rejected uri.
        //
        // The ZERO-SEGMENT AVT site raised it the same way
        // (templates.c:812-827 → xsltutils.c:770-772), and the run finishes `Ok`
        // because the walk goes ON past it.
        //
        // The "Unexpected XSLT element" site (transform.c:2798-2801)
        // raised it the same way, and the walk goes ON past it too.
        self.parse.is_some()
            || self.write.is_some()
            || self.avt.is_some()
            || self.unexpected.is_some()
    }

    /// 14r-2 — which RECORDED event the oracle would name. `None` means
    /// nothing recorded wins, so the caller reports the run's own error (or
    /// succeeds).
    ///
    /// The LAST logged event wins, including the message content. `failed` says whether the
    /// transform is failing anyway:
    /// `xsltMessage` writes the content WITHOUT touching `ctxt->state`
    /// (xsltutils.c:519-526), so a message ALONE leaves the result non-NULL and the
    /// oracle raises nothing — probe A12 is rc=0 on both sides. A rejection, in
    /// contrast, sets `state = XSLT_STATE_ERROR` (xsltutils.c:770-772) and so does
    /// force the failure.
    pub(super) fn recorded_error(&self, failed: bool) -> Option<Error> {
        if !failed {
            return None;
        }
        // `write_seq` joins the comparison; it is 0 until a denial is
        // recorded, so the two added tests change nothing for the older events.
        // `avt_seq` joins EVERY comparison below: the AVT site now
        // keeps walking, so a zero-segment failure recorded EARLIER than a message
        // or a rejection must lose to it.
        // `unexpected_seq` joins EVERY comparison as well: the
        // "Unexpected XSLT element" site keeps walking too, so an entry recorded
        // EARLIER than it must lose (ties are impossible — each note takes the
        // NEXT `seq`).
        if self.msg.is_some()
            && self.msg_seq > self.err_seq
            && self.msg_seq > self.parse_seq
            && self.msg_seq > self.write_seq
            && self.msg_seq > self.avt_seq
            && self.msg_seq > self.unexpected_seq
        {
            return self.message_error();
        }
        if self.parse.is_some()
            && self.parse_seq > self.err_seq
            && self.parse_seq > self.write_seq
            && self.parse_seq > self.avt_seq
            && self.parse_seq > self.unexpected_seq
        {
            return self.parse_error();
        }
        // The guard keeps a denial recorded BEFORE the run's own error from
        // winning: that error is noted through `note_transform_error` (a later
        // `seq`) and the C's log names the LAST entry.
        if self.write.is_some()
            && self.write_seq > self.err_seq
            && self.write_seq > self.avt_seq
            && self.write_seq > self.unexpected_seq
        {
            return self.write_error();
        }
        // The ZERO-SEGMENT AVT entry is checked LAST, so the arms
        // above only reach it when their own `seq` is later.
        if self.avt.is_some()
            && self.avt_seq > self.err_seq
            && self.avt_seq > self.parse_seq
            && self.avt_seq > self.write_seq
            && self.avt_seq > self.msg_seq
            && self.avt_seq > self.unexpected_seq
        {
            return self.avt_error();
        }
        // The "Unexpected XSLT element" entry is checked LAST: the
        // arms above only reach it when their own `seq` is later.
        if self.unexpected.is_some()
            && self.unexpected_seq > self.err_seq
            && self.unexpected_seq > self.parse_seq
            && self.unexpected_seq > self.write_seq
            && self.unexpected_seq > self.avt_seq
            && self.unexpected_seq > self.msg_seq
        {
            return self.unexpected_error();
        }
        None
    }

    /// The message for a rejected uri. NOT a resolver exception: libxslt
    /// only LOGS it (`xsltTransformError`), so it competes with every other
    /// transform message the way `_error_log.last_error` does — LAST wins.
    /// makes that comparison explicit: [`Self::recorded_error`] weighs the
    /// rejection's position against the transform's own error, so a rejection that
    /// came FIRST loses (probe2 H2/H3/H4) and one that came LAST wins.
    pub(super) fn parse_error(&self) -> Option<Error> {
        let uri = self.parse.as_ref()?;
        // The `runtime error:` context line rides in front (the same
        // string [`Self::note_parse`] logged), so the CLI's single print matches
        // the judge's pair.
        Some(Error::Runtime(render_parse(
            uri,
            self.parse_prefix.as_deref(),
        )))
    }

    /// The transform.c:3492-3494 entry for a write the security block refused:
    /// `xsltTransformError(ctxt, NULL, inst, "xsltDocumentElem: write rights for %s denied\n",
    /// filename)`. The filename is the COMPUTED one (the same string the C hands to
    /// `xsltCheckWrite`), so sxsltproc prints it and exits 9 (xsltproc.c:391-392).
    pub(super) fn write_error(&self) -> Option<Error> {
        let filename = self.write.as_ref()?;
        Some(Error::Runtime(render_write(
            filename,
            self.write_prefix.as_deref(),
        )))
    }

    /// The templates.c:812-827 entry for a ZERO-SEGMENT AVT. The text is libxslt's OWN, already
    /// without the C format string's trailing `\n` (the caller strips it: [`Error::Runtime`] is
    /// printed with `eprintln!`), so sxsltproc answers rc 9 (xsltproc.c:391-392).
    ///
    /// The `runtime error:` context line rides in front (the same
    /// string [`Self::note_avt_error`] logged), so the CLI's single print matches
    /// the judge's pair.
    pub(super) fn avt_error(&self) -> Option<Error> {
        let text = self.avt.as_ref()?;
        Some(Error::Runtime(render_avt(text, self.avt_prefix.as_deref())))
    }

    /// The transform.c:2798-2801 entry for a non-leading `xsl:param`: the `runtime error:` context
    /// line + `Unexpected XSLT element 'param'.`, already joined by the caller (the two travel
    /// together as ONE logged entry, xsltutils.c:780) and without the C format string's trailing
    /// `\n`. sxsltproc prints it and exits 9 (xsltproc.c:391-392).
    pub(super) fn unexpected_error(&self) -> Option<Error> {
        let text = self.unexpected.as_ref()?;
        Some(Error::Runtime(text.clone()))
    }

    /// The message for an `xsl:message` that was logged LAST. The text is the content as
    /// `xsltMessage` handed to the handler — `error(errctx, "%s", message)` (xsltutils.c:522) —
    /// with NO trailing newline: the separate `error(errctx, "\n")` call (:524) is a format string
    /// starting with `\n`, which the oracle's receiver drops (`xmlerror.pxi:711`, `msg[0] in
    /// b'\n\0'`), and `c_error.line` stays 0, so xslt.pxi:594-598 adds no `, line N` suffix. Probed
    /// A4 reports exactly `MSGTEXT`.
    pub(super) fn message_error(&self) -> Option<Error> {
        let text = self.msg.as_ref()?;
        Some(Error::Runtime(text.clone()))
    }
}

/// libxml2's OWN `XPath error :` block at an EVAL-time
/// compile site, printed DIRECTLY to stderr (precedent: [`io_warning`]).
///
/// WHY DIRECT AND NOT A PAYLOAD. The `Error::Stylesheet` payload trick
/// (compile.rs:187 `engine_xpath_error`) needs a RAISED error to carry the
/// lines; most of these sites SWALLOW the failure and the transform CONTINUES
/// (`dyn:map`, the `number({…})` amount, the XPointer body, `func:result`'s
/// `@select`), so there is no error to carry them in. The block is a bare
/// `xmlGenericError` with NO context line: only the
/// expression text and the raise offset feed it, so these sites need no
/// `Document`/`NodeId` — [`parser::libxml_error_block`] already ports it. The sites pass
/// [`crate::streampat::compile_located`] (or
/// [`parser::parse_located`]) so the offset survives. The print loop is
/// the [`io_warning`] shape; the probe rows it writes are locked on the PURE
/// pipeline in the `eval_time_blocks_*` tests.
pub(super) fn emit_eval_xpath_error(text: &str, le: &parser::LocatedError) {
    emit_xpath_block(text, le.pos, parser::error_text(le));
}

// An arm that calls `xsltTransformError` without setting `ctxt->error` or STOPPED must log and carry
// on, never raise: raising unwinds the walk, and a later `<xt:document>` would not write its file.
// Such arms go through [`DocumentFn::note_logged_pair`], which turns the state from OK to ERROR
// (xsltutils.c:770-772) and prints at once.

/// Write what `xsltDebug` lists. A program's handler gets it in the C's small pieces.
pub(super) fn emit_debug_dump(dump: &str) {
    match current_bare_sink() {
        Some(sink) => debug_dump_pieces(dump, &mut |piece| sink(BareLine::Libxslt(piece))),
        None => crate::stderr::text(format_args!("{dump}")),
    }
}

/// The calls extra.c:59-107 makes for this listing, one per number, name and line end.
pub(super) fn debug_dump_pieces(dump: &str, piece: &mut dyn FnMut(&str)) {
    for line in dump.split_inclusive('\n') {
        let whole = !line.ends_with(" \n");
        if whole {
            piece(line);
            continue;
        }
        let mut rest = &line[..line.len() - 1];
        // "#0 name t name / " or "var v ".
        while let Some(at) = rest.find(" name ") {
            piece(&rest[..=at]);
            rest = &rest[at + 1..];
        }
        for kind in ["param ", "var "] {
            if rest.len() > kind.len() && rest.starts_with(kind) {
                piece(kind);
                rest = &rest[kind.len()..];
            }
        }
        piece(rest);
        piece("\n");
    }
}

/// Write ONE BARE libxslt generic-error line to stderr.
///
/// The default handler `xsltGenericErrorDefaultFunc` (xsltutils.c:575-583) is a plain `vfprintf` on
/// `xsltGenericErrorContext`, so the line carries NO context line and no prefix of any kind
/// (probed: the whole stderr of a run is `zz:xml : no namespace bound to prefix zz`).
///
/// DIRECT, not a sink: The reach problem (no diagnostic list down
/// the transform) and the reason (a line may be written AFTER the
/// pair a payload carries). Precedent: [`io_warning`] and the libxml2
/// `XPath error :` block — both bare generic lines written where they happen.
pub(crate) fn bare_generic_line(msg: &str) {
    emit_log_entry(msg);
}

/// `xsltTransformError(NULL, NULL, NULL, msg)`: libxslt knows neither a stylesheet nor an
/// instruction here, so the context line is a lone "error" (xsltutils.c:640-660, :702).
pub(crate) fn report_without_context(msg: &str) {
    emit_log_entry("error");
    emit_log_entry(msg);
}

/// The BARE unbound-prefix lines a `cdata-section-elements`
/// value writes, ONE PER TOKEN, in the value's order.
///
/// transform.c:3649-3673 splits the evaluated attribute on `xmlIsBlank_ch` (0x20, 0x09-0x0A, 0x0D —
/// chvalid.h:90) and runs EVERY non-empty token through `xsltGetQNameURI(inst, &element)` (:3664),
/// so a bad token does NOT stop the walk: probed, where `good␣␣␣:a xml:a zz:
/// zz:aa:bb<TAB>uu:c<NL>␣␣vv:d` answers FOUR lines. Three shapes print NOTHING because they return
/// before the lookup — an unprefixed token (:868-869), a leading ':' (:857-859, "nasty but valid")
/// and the magical `xml:` prefix (:871-879, a bare "xml:" included). `bound` answers whether a
/// prefix is in scope at the instruction, exactly like the `@method` site.
///
/// The tokens' HASH entries are inert here — they land in the FRESH style's
/// `stripSpaces`, which `xsltDocumentElem` never installs (transform.c has no
/// `ctxt->style =`), so the lines are the only observable (see the caller).
pub(super) fn cdata_unbound_lines(elements: &str, bound: impl Fn(&str) -> bool) -> Vec<String> {
    let mut lines = Vec::new();
    for token in elements.split([' ', '\t', '\n', '\r']) {
        // An EMPTY token is skipped by the C's blank loop; a LEADING ':' is
        // "nasty but valid" (:857-859) — NULL with NO lookup and NO line.
        if token.is_empty() || token.starts_with(':') {
            continue;
        }
        let Some(idx) = token.find(':') else {
            // No ':' at all (:868-869): the token IS the name, no prefix.
            continue;
        };
        let prefix = &token[..idx];
        // :871-879 — the magical `xml:` prefix needs no declaration.
        if prefix == "xml" || bound(prefix) {
            continue;
        }
        lines.push(unbound_prefix_line(token, prefix, QNameSite::Plain));
    }
    lines
}

/// The stderr lines libxml2's XPath engine writes for an error of
/// its OWN codes, in the order it writes them.
///
/// Ground truth (libxml2 2.11.9, the version the judge runs). BOTH codes below
/// are raised by the FUNC op ITSELF, so neither depends on WHO the callee was:
///
/// * [`EvalError::UnknownFunction`] — xpath.c:13181-13186 prints the bare `xmlGenericError` line
///   `"xmlXPathCompOpEval: function %s not found\n"` FIRST and only then raises
///   `XPATH_UNKNOWN_FUNC_ERROR` through `XP_ERROR0`, so the message table (:604-633, index 9) adds
///   `XPath error : Unregistered function`. Probed `vo-unreg` / `pred-unreg` / `avt-unreg` and our
///   probes `unregistered` / `unregistered-tmpl`.
/// * [`EvalError::StackError`] — the FUNC op's own check (:13197-13199, `ctxt->error ==
///   XPATH_EXPRESSION_OK && ctxt->valueNr != frame + 1`), index 23 (`Stack usage error`). Probed
///   `vo-test0` / `vo-test2` / `fe-test0` / `if-test0` / `avt-test0` / `copyof-test0` — libxslt's
///   OWN `test()` module at the wrong arity, the shape this code was filed for.
///
/// * [`EvalError::EngineInvalidArity`] and [`EvalError::EngineInvalidType`], the same two codes
///   raised by LIBXML2'S OWN engine. The table line belongs to whichever side raised through
///   `xmlXPathErr`, and every raise the xpath crate makes is libxml2's own code (`CHECK_ARITY` /
///   `CHECK_TYPE` / `CHECK_TYPE0`), so both variants map. Measured `core-arity` / `core-type` /
///   `rtf-axis` and `probe2.py` `vo-arity` / `vo-arity0` / `vo-type` / `num-arity` / `num-type`,
///   `probe1.py` `invalid-arity` / `invalid-type`.
///
/// WHAT IS *NOT* HERE, and why:
///
/// * [`EvalError::InvalidArity`] and [`EvalError::InvalidType`] — the plain twins — LOOK
///   unambiguous and are NOT. The table line belongs to whichever side raised through libxml2's
///   `xmlXPathErr`, and libxslt's and libexslt's own functions set `ctxt->error` DIRECTLY — which
///   prints NOTHING and also disarms the FUNC op's stack check (:13197 tests `error == OK`).
///   Measured (9 shapes): PRINTS NOTHING — `unparsed-entity-uri()` (functions.c:582), `current()`
///   (:213), `generate-id()` (:727) and `dyn:evaluate()` (libexslt/dynamic.c:57); PRINTS —
///   `format-number`'s default arm (functions.c:680, a real `xmlXPathErr`) and libexslt's
///   `xmlXPathSetArityError` (`exsl-nodeset-arity`, libexslt/common.c:20), which are marked with
///   the Engine twins.
/// * [`EvalError::UndefinedPrefix`], [`EvalError::UndefinedVariable`] and
///   [`EvalError::UndefinedRefPrefix`] are reported by their OWN hooks
///   ([`TransformContext::note_unbound_node_test`], [`TransformContext::note_undeclared_variable`],
///   [`TransformContext::note_unbound_reference`]), which fire at the raise site. Reporting them
///   here too would print them TWICE.
/// * [`EvalError::TransformError`] and [`EvalError::ExprError`] are libxslt's
///   own pair, logged by [`TransformContext::fn_error`] /
///   [`TransformContext::note_undeclared_variable`]; libxml2's dispatcher only
///   sees the marker and reports it through the SITE, not here.
/// * [`EvalError::RecursionLimit`], index 26 (`Recursion limit exceeded`). The check is
///   `xmlXPathCompOpEval`'s OWN (2.11.9 :12944-12949) and raises through `XP_ERROR0` →
///   `xmlXPathErr`, so the line IS written. The shape that filed it as unmeasured nested `concat(`
///   PARENS, and the compiler charges 10 levels per `'('` (:9092-9098), so that shape dies at
///   COMPILE time; a left-deep `+` chain has no compile-time depth and is entered one level per
///   link, so 1000 terms trip it at rc 10. Measured (ten sites, 999 answers / 1000 fails) and
///   `probe3.py` (the sort road prints it once PER NODE).
/// * [`EvalError::Unsupported`] and [`EvalError::StackLeft`]'s two
///   `xmlXPtrEval` TAIL lines are XPointer-only (`crate::xpointer::eval_raise`
///   answers them); the TAIL lines are not part of this channel.
pub(super) fn engine_error_lines(err: &EvalError) -> Vec<String> {
    match err.unwrap_stack_left() {
        EvalError::UnknownFunction(name) => vec![
            format!("xmlXPathCompOpEval: function {name} not found"),
            "XPath error : Unregistered function".to_string(),
        ],
        EvalError::StackError => vec!["XPath error : Stack usage error".to_string()],
        EvalError::EngineInvalidArity => {
            vec!["XPath error : Invalid number of arguments".to_string()]
        }
        EvalError::EngineInvalidType => vec!["XPath error : Invalid type".to_string()],
        EvalError::RecursionLimit => vec!["XPath error : Recursion limit exceeded".to_string()],
        EvalError::NoContextSize => vec!["XPath error : Invalid context size".to_string()],
        EvalError::NoContextPosition => {
            vec!["XPath error : Invalid context position".to_string()]
        }
        _ => Vec::new(),
    }
}

impl<'a> EngineLog for TransformContext<'a> {
    /// Every line goes through [`TransformContext::note_bare_line`]: a BARE stderr line at record
    /// time that raises NO state, so the exit code stays whatever the XSLT site the expression
    /// belongs to decided (the line lands beside a run that still answers rc 10 with an empty
    /// result).
    fn engine_error(&self, err: &EvalError) {
        for line in engine_error_lines(err) {
            self.note_bare_line(&line);
        }
    }
}

impl<'a> TransformContext<'a> {
    /// Raise the STOPPED state where libxslt sets it
    /// SILENTLY (templates.c:166: a failing runtime-AVT expression, no message,
    /// no log entry). TWO flags, like every other STOPPED site: the Cell is what
    /// CHECK_STOPPED reads at each `apply_sequence_constructor` entry
    /// (transform.c:2354), so later bodies — including `document_elem`'s content
    /// run (transform.c:3745), whose EMPTY result writes no file (non-append) or
    /// an empty file (append) — are skipped exactly like libxslt's;
    /// `note_stop_after_error` raises the FINAL state for the exit code without
    /// taking a log place and WITHOUT the stopped-flag, so a later transform
    /// error keeps its own seq.
    pub(super) fn note_silent_stop(&self) {
        self.stopped.set(true);
        self.doc_failures.borrow_mut().note_stop_after_error();
    }

    /// The HOST-EXTENSION stop: a host callback reached through
    /// [`HostExtHook`] wrote `ctxt->state = XSLT_STATE_STOPPED` ITSELF
    /// — the C's callback returns `void` (transform.c:2905, the dispatch only
    /// restores `ctxt->insert`), so the state assignment is the ONLY signal — and
    /// the dispatch then falls into the `skip_children:` state test
    /// (transform.c:2993-3002) without unwinding anything. TWO raises, mirroring
    /// the C:
    ///
    /// - the Cell: the walk's own stop tests end the sequence constructor here
    ///   exactly like libxslt's `skip_children:` test; WITHOUT it the walk goes
    ///   ON past the callback (a later template body still runs).
    /// - the FINAL slot state via `DocFailures::note_stopped`: the run's own
    ///   `Err` is NOT raised (the C unwinds nothing), so the final report's
    ///   `if stopped { return Err(Error::Stopped(..)) }` arm is what nulls the
    ///   result — rc 10 + empty stdout, the same as a host writing the state on
    ///   the C library. The state is OVERWRITTEN unconditionally, like the C's
    ///   plain assignment: a host that stops after an ERROR site also answers
    ///   STOPPED (exit 10), not the earlier error.
    pub fn note_host_stopped(&self) {
        self.stopped.set(true);
        self.doc_failures.borrow_mut().note_stopped();
    }
}

impl<'a> TransformContext<'a> {
    /// Raise a libxslt STOPPED site: record the run's FINAL
    /// state as [`XsltState::Stopped`] and return libxslt's OWN error text.
    ///
    /// Every site below calls `xsltTransformError` FIRST and only THEN sets
    /// `ctxt->state = XSLT_STATE_STOPPED` (e.g. transform.c:4916-4918), so the
    /// message IS a real log entry and must take its `seq` — [`apply_stylesheet`]
    /// notes it through [`DocFailures::note_transform_error`] once the run
    /// returns `Err`. That is why this uses `note_stop_after_error` (no second log
    /// place) rather than [`DocFailures::note_stopped`], which exists for the
    /// `xsl:message @terminate` stop libxslt NEVER logs (xsltutils.c:527-528).
    ///
    /// The state is what decides the exit code: STOPPED → xsltproc exits 10
    /// (xsltproc.c:393-394), ERROR → 9 (:391-392), and transform.c:6173 nulls the
    /// result for either. The text rides in `Error::Stopped` so
    /// [`report_under_state`] prints it verbatim.
    ///
    /// This site IS a log entry. Every caller passes a libxslt
    /// format string that reaches the handler through `xsltTransformError`, so
    /// xsltproc prints it as ONE of the run's entries; the entry is pushed here
    /// ( [`DocFailures::note_logged_pair`]) and the returned text is the SAME
    /// string [`render_entry`] builds. The
    /// state keeps its own note: the log pair raises OK → ERROR and
    /// [`DocFailures::note_stop_after_error`] then settles STOPPED, which is what
    /// decides the exit code.
    ///
    /// `prefix` is the `runtime error:` context line built from the node the C
    /// hands `xsltTransformError` — `ctxt->inst` for most sites (the sequence
    /// constructor pins it at transform.c:2761), `attr->parent` for the AVT road
    /// (templates.c:812-822) and the `xsl:sort` element for the sort cap
    /// (transform.c:5054-5060 passes `cur`). `None` prints the message alone.
    pub(super) fn stop_site(&self, text: &str, prefix: Option<String>) -> Error {
        let msg = strip_eol(text);
        self.doc_failures
            .borrow_mut()
            .note_logged_pair(msg, prefix.clone());
        self.doc_failures.borrow_mut().note_stop_after_error();
        Error::Stopped(render_entry(msg, prefix.as_deref()))
    }

    /// A STOPPED site that libxslt logs NOTHING for — the XSLT_FAST_IF `res == -1`
    /// arms of `xsltIf` (transform.c:5342-5345) and `xsltChoose` (:5211-5214):
    /// `ctxt->state = XSLT_STATE_STOPPED; goto error;` with no `xsltTransformError`
    /// (both `error:` labels just `return`).
    ///
    /// Unlike [`Self::stop_site`] — a site that logged its OWN transform error first,
    /// so the state rides `note_stop_after_error` WITHOUT a second log place — this
    /// takes the NO-LOG-PLACE note `DocFailures::note_stopped`'s `stopped` flag, so
    /// the run error `apply_stylesheet` notes afterwards (`note_transform_error`) is
    /// CONSUMED and takes no log place either. That matches libxslt: the only logged
    /// events are whatever happened BEFORE this site, and this site logs none.
    ///
    /// The text is EMPTY: libxslt printed nothing here, so an empty `Error::Stopped`
    /// makes the CLI print no message at all — only `no result for <input>`, rc 10
    /// (xsltproc.c:393-394, :403-405; main.rs's empty-text rule).
    pub(super) fn stop_silent(&self) -> Error {
        self.doc_failures.borrow_mut().note_stopped();
        Error::Stopped(String::new())
    }

    /// A STOPPED site that logs NOTHING itself but whose evaluation failure was
    /// ALREADY logged by whoever raised it — `document() : invalid number of args`
    /// (functions.c:209-212) or libxml2's own XPath error, which libxslt does NOT
    /// redirect into the transform log (it installs no `errorFunc`). transform.c:4503-4506
    /// (`xsltCopyOf`'s `res == NULL`) is exactly this shape: the C sets the state and
    /// says nothing, so the run's error must keep its log place — a rejection logged
    /// BEFORE it loses, and one AFTER it would win.
    ///
    /// The error is returned UNCHANGED: [`crate::apply_stylesheet`] reads the FINAL state and wraps
    /// the winner as `Error::Stopped`, which is what makes sxsltproc exit 10 (xsltproc.c:393-394).
    /// Do NOT use [`Self::stop_silent`] here — its no-log-place note would consume the run error
    /// and let an earlier rejection win, which the oracle probes show is wrong.
    pub(super) fn stop_keep(&self, e: Error) -> Error {
        self.doc_failures.borrow_mut().note_stop_after_error();
        e
    }
}

impl<'a> TransformContext<'a> {
    /// templates.c:812-827 (`xsltAttrListTemplateProcess`) — the text of the
    /// AVT-failure message, in libxslt's TWO forms: `{href}name` when the
    /// attribute carries a namespace binding (`attr->ns != NULL`), plain `name`
    /// otherwise. The trailing `\n` is in the C format string.
    pub(super) fn avt_failure_text(&self, attr: &Node) -> String {
        match &attr.ns {
            Some(ns) => {
                let href = self.style.doc.get(*ns).value.clone().unwrap_or_default();
                format!(
                    "Internal error: Failed to evaluate the AVT of attribute '{{{href}}}{name}'.\n",
                    href = href,
                    name = attr.name
                )
            }
            None => format!(
                "Internal error: Failed to evaluate the AVT of attribute '{name}'.\n",
                name = attr.name
            ),
        }
    }
}

impl<'a> TransformContext<'a> {
    /// The base URI a ONE-argument `document()` resolves against —
    /// functions.c:326-333:
    ///
    /// * an instruction is being evaluated → `xmlNodeGetBase(tctxt->inst->doc,
    ///   tctxt->inst)`, i.e. the `xml:base` chain of the STYLESHEET node whose
    ///   expression runs;
    /// * otherwise → `xmlNodeGetBase(tctxt->style->doc, (xmlNodePtr)
    ///   tctxt->style->doc)`, which for a document node is just `doc->URL`
    ///   (tree.c:5013-5017 — the walk stops at the DOCUMENT node).
    ///
    /// The C passes `tctxt->inst->doc`, the document the instruction LIVES in — an imported
    /// stylesheet's own doc, whose URL is the import's href. [`Self::inst_owner`] names that
    /// document, so an instruction from an import falls back to the IMPORT's URL (probed: the
    /// oracle loads `sub/data.xml`, not `data.xml`). The `xml:base` walk itself is unaffected:
    /// every chain style's doc is a clone of the merged arena, so the ancestor chain and its
    /// `xml:base` attributes are the same nodes — only the `url` differs. The `None` arm stays the
    /// PRINCIPAL's doc: functions.c:329-333 falls back to `tctxt->style->doc`, which libxslt pins
    /// to the principal.
    ///
    /// [`DeclOwner::Url`] is an `xsl:include`d file. Its nodes are in the merged arena too, so the
    /// walk is the principal's — only the final `doc->URL` combination becomes the INCLUDED file's
    /// URL (the oracle loads `sub/data.xml`, we loaded `data.xml`). The `runtime error:` context
    /// line (xsltutils.c:666-728) for the CURRENT instruction (`ctxt->inst`), the way
    /// functions.c:296-299's rejection road reaches it: it passes `NULL` for `inst`, so
    /// xsltPrintErrorContext falls back to `ctxt->inst` (xsltutils.c:700-701) and prints `runtime
    /// error: file <inst->doc->URL> line <n> element <name>` (:715-727). The bare type word when no
    /// instruction is being evaluated.
    pub(super) fn inst_error_context(&self) -> Option<String> {
        Some(match self.inst.get() {
            Some(inst) => self.node_error_context(inst),
            None => "runtime error".to_string(),
        })
    }

    /// [`Self::inst_error_context`] for an ARBITRARY node. Most
    /// sites reach the context line through `ctxt->inst`, but templates.c:812-822
    /// passes `attr->parent` — the element OWNING the attribute — so
    /// xsltPrintErrorContext names THAT element (xsltutils.c:700-701 only falls
    /// back to `ctxt->inst` when `node` is NULL). The file is still the node's
    /// OWNING document's URL (`node->doc->URL`, :697), which [`Self::inst_doc_url`]
    /// resolves through [`Self::inst_owner`] — pinned to the declaring template's
    /// owner for the whole sequence constructor.
    pub(super) fn node_error_context(&self, node: NodeId) -> String {
        let n = self.style.doc.get(node);
        crate::error_context_line(
            "runtime error",
            self.inst_doc_url().as_deref(),
            n.line,
            Some(context_node_name(n)),
        )
    }

    /// [`Self::node_error_context`] for a node of the INPUT tree.
    ///
    /// xsltPrintErrorContext reads `node->doc->URL` (xsltutils.c:695-698), so the `file` of the
    /// context line is the URL of the document the node LIVES in. The DEFAULT-WALK guard
    /// (transform.c:1997-2008) passes `cur`, an INPUT node, and the judge answers the INPUT file
    /// there (`runtime error: file file:/…/deep.xml line 2 element n4`).
    ///
    /// A fragment node (exsl:node-set) lives in its OWN [`Document`], so its
    /// id is not an index into the input's node table — it falls back to the
    /// stylesheet context line instead of panicking.
    pub(super) fn input_error_context(&self, node: NodeId) -> String {
        if node.doc != PRIMARY_DOC || node.node as usize >= self.input.nodes.len() {
            return self.node_error_context(node);
        }
        let n = self.input.get(node);
        crate::error_context_line(
            "runtime error",
            self.input.url.as_deref(),
            n.line,
            Some(context_node_name(n)),
        )
    }

    /// Log the variable-lookup hook's TWO lines on a miss.
    ///
    /// libxslt registers `xsltXPathVariableLookup` on the XPath context
    /// (variables.h:32), and on a miss it raises
    /// `xsltTransformError(tctxt, NULL, tctxt->inst, "Variable '%s' has not been
    /// declared.\n", name)` (variables.c:2349-2358) — `inst` is NULL, so
    /// xsltPrintErrorContext falls back to `ctxt->inst` (xsltutils.c:700-701) and
    /// prints the `runtime error:` context line of the CURRENT instruction
    /// BEFORE the message (:780-781). libxml2 then raises its own
    /// `XPath error : Undefined variable` (2.11.9 xpath.c:13112 `XP_ERROR0` →
    /// :705 `xmlXPathErr` → :610's table entry).
    ///
    /// The hook fires on EVERY road, not only a global's select: the judge prints the pair plus the
    /// XPath line for an AVT, a `value-of`, an `xsl:if` test, a `for-each`/`apply-templates` select
    /// alike, so the entry belongs at the HOOK.
    pub(super) fn note_undeclared_variable(&self, text: &str) {
        let prefix = self.inst_error_context();
        let mut d = self.doc_failures.borrow_mut();
        d.note_logged_pair(text, prefix);
        d.note_engine_line("XPath error : Undefined variable");
    }

    /// Build the [`EvalError`] for a REGISTERED FUNCTION's own
    /// arity / type line, logging it on the way.
    ///
    /// Every XSLT-layer function raises those through `xsltTransformError(tctxt, NULL, NULL, …)`
    /// (functions.c:210/217/226/278/ 375/388/730/746/850/856/945/952/1011/1018/1062) — `node` is
    /// NULL, so xsltPrintErrorContext falls back to `ctxt->inst` (xsltutils.c:700-701) and prints
    /// `runtime error: file … line … element …` BEFORE the message (:780-781), raising the state
    /// from OK (:770-772). The pair therefore travels as ONE logged entry through
    /// [`DocFailures::note_logged_pair`], exactly like [`Self::note_undeclared_variable`]'s half —
    /// and it is printed at RECORD TIME, so it lands BEFORE whatever the XSLT site logs next
    /// (probed: the judge answers `document() : invalid number of args 0` then `XPath evaluation
    /// returned no result.`, both under `… element value-of`).
    ///
    /// Unlike the variable hook there is NO libxml2 line beside it: the function
    /// raised the error itself, libxml2's dispatcher only sees the marker
    /// (`XPATH_INVALID_ARITY` / `XPATH_INVALID_TYPE`), which it reports through
    /// the SITE, not here.
    ///
    /// WHY THE SITE AND NOT THE EVALUATOR'S DISPATCH: a hook at `safexslt-xpath`'s single
    /// `func.call` site would ALSO fire for `FuncCallFn` / `CryptoRc4Fn`, whose `TransformError`
    /// sites mostly do NOT log (libexslt functions.c:412-419 / :444 / :474-480 ). Worse, turning
    /// that tail call into a match costs a stack frame on EVERY registered-function evaluation, and
    /// `dyn_map_recursion_answers_an_empty_node_set` runs the recursion budget right at the 2 MiB
    /// test-thread limit — the hook overflows it (measured: the test passes with the dispatch left
    /// as a tail call). Logging inside each function's own `call` keeps the evaluator's frame count
    /// untouched.
    pub(super) fn fn_error(&self, text: &str) -> EvalError {
        let prefix = self.inst_error_context();
        self.doc_failures
            .borrow_mut()
            .note_logged_pair(text, prefix);
        EvalError::TransformError(text.to_string())
    }

    /// A REGISTERED FUNCTION's pair that does NOT fail the
    /// EVALUATION: libxslt's LOG-ONLY arms, the twin of [`Self::fn_error`].
    ///
    /// [`Self::fn_error`] ports the arms that set `ctxt->error` ON TOP of the log
    /// (functions.c:213/219/227/279/377/390/852/858/947/954/1013/1019/1064):
    /// libxml2's dispatcher sees the marker, `xmlXPathCompiledEval` answers NULL
    /// and the site fails. SIX arms log through `xsltTransformError` and then CARRY
    /// ON with NO marker — the evaluation SUCCEEDS and the function returns its
    /// normal value:
    ///
    /// * functions.c:870-873 / :975-978 / :1029-1033 / :460-466 — "…: prefix %s
    ///   is not bound": `nsURI`/`keyURI` stays NULL, so system-property answers
    ///   "", element-available false (`xsltExtElementLookup` returns NULL on a
    ///   NULL URI, extensions.c:1710-1711), function-available falls back to the
    ///   NULL-namespace lookup (xpath.c:3767-3781) and `key()` looks its name up
    ///   with a NULL namespace, exactly like an unprefixed name.
    /// * functions.c:650-657 — "format-number : No namespace found for QName":
    ///   `ncname` is NULL, the lookup is SKIPPED and `formatValues` stays
    ///   `sheet->decimalFormat` (:641), so the value IS pushed.
    /// * functions.c:296-301 — "document() : failed to parse URI": an EMPTY node-set is pushed
    ///   (already ported by [`DocumentFn`], probed 5-8 BYTE-MATCH).
    ///
    /// The pair still raises the STATE from OK (xsltutils.c:770-772), so the run fails at the END —
    /// but `CHECK_STOPPED` tests STOPPED only (xsltInternals.h:1811), so under ERROR the WALK
    /// CONTINUES: a later `<xt:document>` still writes its file while an `Err` unwind writes
    /// NOTHING (probed: the judge answers `files=['out.xml']`, rc 9 and empty stdout on BOTH
    /// sides). That is WRONG OUTPUT, not a different exit code, so these arms must log and return,
    /// never raise.
    pub(super) fn note_fn_log(&self, text: &str) {
        let prefix = self.inst_error_context();
        self.doc_failures
            .borrow_mut()
            .note_logged_pair(text, prefix);
    }

    /// A REGISTERED FUNCTION's pair that ALSO sets STOPPED, while the
    /// EVALUATION STILL SUCCEEDS.
    ///
    /// libexslt's crypto key-length arms (crypto.c:620-626 encrypt, :716-722 decrypt) are the only
    /// registered-function sites that do all three at once: they log through
    /// `xsltTransformError(tctxt, NULL, tctxt->inst, …)` — so the context line names `ctxt->inst`,
    /// exactly [`Self::note_fn_log`] — then set `tctxt->state = XSLT_STATE_STOPPED` (:623 / :719),
    /// and push the EMPTY STRING (:624 / :720, `xmlXPathReturnEmptyString`). The XPath evaluation
    /// therefore returns a VALUE, not NULL, so the XSLT site logs NOTHING beside it: answers the
    /// pair, then `no result for <input>` and rc 10, with NO "XPath evaluation returned no result."
    /// line, which raising [`EvalError::TransformError`] would add.
    ///
    /// Both STOPPED flags go up, like [`Self::note_silent_stop`]: the Cell is what
    /// CHECK_STOPPED reads at each [`Self::apply_sequence_constructor`] entry, so
    /// a LATER instruction is skipped exactly as libxslt's is, and
    /// [`DocFailures::note_stop_after_error`] raises the FINAL state for the exit
    /// code. It takes NO `stopped` flag: the pair IS a real log entry and keeps
    /// its own `seq`, so a later transform error still competes by order.
    pub(super) fn note_fn_stop(&self, text: &str) {
        self.note_fn_log(text);
        self.stopped.set(true);
        self.doc_failures.borrow_mut().note_stop_after_error();
    }

    /// [`Self::note_fn_log`] for an instruction that is NOT `ctxt->inst`.
    ///
    /// `xsltApplyAttributeSet`'s two arms pass their `inst` ARGUMENT, and on the literal-result
    /// road (templates.c:682/689) that is the `xsl:use-attribute-sets` ATTRIBUTE node, not the
    /// element being copied. `xsltPrintErrorContext` names `node->name` (xsltutils.c:697-698), so
    /// the judge answers `… line 2 element use-attribute-sets` there while `ctxt->inst` would name
    /// the element. On the `xsl:element`/`xsl:copy` roads `inst == ctxt->inst`, so the two helpers
    /// agree and this is safe for every caller.
    pub(super) fn note_fn_log_at(&self, node: NodeId, text: &str) {
        let prefix = self.node_error_context(node);
        self.doc_failures
            .borrow_mut()
            .note_logged_pair(text, Some(prefix));
    }

    /// libxml2's UNBOUND-REFERENCE line: a `$q:nope` / `exsl:count()`
    /// whose prefix is not declared.
    ///
    /// xpath.c:13119-13123 (`XPATH_OP_VARIABLE`, libxml2 2.11.9) writes
    /// `"xmlXPathCompOpEval: variable %s bound to undefined prefix %s\n"` with
    /// `xmlGenericError` DIRECTLY and only sets `ctxt->error =
    /// XPATH_UNDEF_PREFIX_ERROR`; :13172-13176 is the FUNCTION op's twin. So
    /// there is NO `XPath error :` block (the error never reaches `xmlXPathErr`),
    /// NO `runtime error:` context line and NO state change — the XSLT site the
    /// expression belongs to decides the exit code, exactly as
    /// [`DocFailures::note_engine_line`] says.
    ///
    /// The text is the SAME string [`crate::xpointer`]'s `eval_raise` builds for
    /// [`EvalError::UndefinedRefPrefix`], so the two roads cannot drift.
    pub(super) fn note_unbound_reference(&self, kind: &str, name: &str, prefix: &str) {
        let text = format!("xmlXPathCompOpEval: {kind} {name} bound to undefined prefix {prefix}");
        self.doc_failures.borrow_mut().note_engine_line(&text);
    }

    /// libxml2's NAME-TEST road's `XPath error :` line: a prefixed
    /// NODE TEST (`q:a`) whose prefix is not declared.
    ///
    /// xpath.c:12010-12015 (`xmlXPathNodeCollectAndTest`) resolves the name-test prefix through
    /// `xmlXPathNsLookup`; an unbound one goes through `XP_ERROR0 (XPATH_UNDEF_PREFIX_ERROR)` ->
    /// :705 `xmlXPathErr` -> the message table (:624 `"Undefined namespace prefix\n"` — NO prefix
    /// name), so libxml2 prints `XPath error : Undefined namespace prefix` through its OWN channel
    /// and sets `ctxt->error`. It is a BARE engine line like [`Self::note_unbound_reference`]: NO
    /// `runtime error:` context line and NO state change — the exit code stays whatever the XSLT
    /// site the expression belongs to decided (the judge answers the line, then the for-each's
    /// `runtime error:` pair, rc 10).
    ///
    /// The text is FIXED (the message table carries no prefix), so this is the
    /// one string every name-test road prints. It is reached at most once per
    /// evaluation (the evaluator unwinds at the first `Err`, mirroring
    /// `xmlXPathErr`'s first-error-only rule) and once PER node on the `xsl:sort`
    /// key loop (xsltutils.c:1075-1139), matching the C.
    pub(super) fn note_unbound_node_test(&self) {
        self.doc_failures
            .borrow_mut()
            .note_engine_line("XPath error : Undefined namespace prefix");
    }

    /// A BARE stderr line: it takes its place in the run's log at
    /// record time and raises NO state.
    ///
    /// Two channels reach it and the log cannot tell them apart, because both
    /// write through libxml2's generic-error context:
    ///
    /// * libxslt's OWN `xsltGenericError` (xsltutils.c:575-583 — the default
    ///   handler is a plain `vfprintf` on `xsltGenericErrorContext`, so the line
    ///   carries NO `runtime error:` context line and NEVER touches
    ///   `ctxt->state`). Two registered-function sites use it:
    ///   `unparsed-entity-uri()`'s arity (libxslt functions.c:579-584) and
    ///   libexslt's "cannot write to result tree while executing a function"
    ///   (libexslt functions.c:474-480).
    /// * libxml2's XPath engine (`xmlXPathErr` → error.c:413's
    ///   `<domain> error : <message>`), here the `XPATH_STACK_ERROR` the FUNC op
    ///   raises when a function RETURNS WITHOUT PUSHING a value (2.11.9
    ///   xpath.c:13197-13199, `ctxt->valueNr != frame + 1`).
    ///
    /// Unlike [`Self::fn_error`] neither line is an `xsltTransformError` pair, so
    /// there is NO `inst_error_context()` prefix and the exit code stays whatever
    /// the XSLT site the expression belongs to decided. The GENERAL per-code text
    /// of an `EvalError` is reported elsewhere; this is only the two sites above.
    pub(super) fn note_bare_line(&self, text: &str) {
        self.doc_failures.borrow_mut().note_engine_line(text);
    }

    /// The URL of the document the CURRENT instruction lives in — xsltPrintErrorContext
    /// reads `node->doc->URL` (xsltutils.c:697). [`DeclOwner::Chain`] → that chain
    /// style's doc URL; [`DeclOwner::Url`] → the INCLUDED file's URL.
    pub(super) fn inst_doc_url(&self) -> Option<String> {
        match &self.owner_of_inst() {
            // The chain style's OWN URL rides `doc_url` — the shared merged
            // arena's `doc.url` is the principal's.
            DeclOwner::Chain(pos) => self
                .chain
                .get(*pos)
                .copied()
                .unwrap_or(self.style)
                .doc_url
                .clone(),
            // Error path — the copy is rare, so it may allocate.
            DeclOwner::Url(u) => Some(u.to_string()),
        }
    }
}

/// Report `e` under the run's FINAL state. A STOPPED state
/// makes sxsltproc exit 10 (xsltproc.c:393-394) instead of 9 for ERROR
/// (:391-392), so the winning text rides in `Error::Stopped`; every other state
/// keeps the error's own variant. The text is taken VERBATIM: libxslt's handler
/// prints raw text and never our category prefix.
/// Replace a recorded winner's text with the WHOLE log ([`DocFailures::log_text`]).
///
/// xsltproc prints EVERY message the handler receives, in order; the old model
/// reported only the LAST one (`_error_log.last_error`). A sheet with a SINGLE
/// entry is unchanged — the joined text EQUALS that entry — so no earlier probe
/// moves. Any other [`Error`] variant keeps its own text (`recorded_error` only
/// ever answers [`Error::Runtime`], so this is a guard, not a branch).
///
/// `Error::Stopped` joins `Error::Runtime`: the run arm now hands
/// the log to a STOPPED error too, so the winning text must be able to ride in
/// that variant. [`report_under_state`] settles the exit code afterwards
/// (STOPPED → 10, anything else → 9, xsltproc.c:391-394).
pub(super) fn with_logged_text(e: Error, log: Option<String>) -> Error {
    match log {
        Some(text) => match e {
            Error::Runtime(_) => Error::Runtime(text),
            Error::Stopped(_) => Error::Stopped(text),
            other => other,
        },
        None => e,
    }
}

pub(super) fn report_under_state(e: Error, stopped: bool) -> Error {
    if stopped {
        Error::Stopped(e.verbatim().to_string())
    } else {
        e
    }
}

/// The ONE place a transform's reported error is settled: the exit
/// code's state AND the stderr bytes.
///
/// libxslt's handler prints EVERY logged message AT RECORD TIME (xsltutils.c:780-
/// 781 `error(errctx, "%s", str)`), and the engine does the same now —
/// [`emit_log_entry`] from every [`DocFailures::note_*`] push. xsltproc.c:391-405
/// therefore adds NOTHING but the tail, so sxsltproc's two transform arms print
/// no text either (the XInclude row and the loader rows are the precedent).
///
/// `logged` FALSE means that the text is still to be printed: a
/// site libxslt raises WITHOUT logging through this log (the three
/// `Maximum template depth` texts, transform.c:2362-2369 / :2001-2008 /
/// :3115-3121 — the debt). Its text is printed HERE instead, under the
/// SAME rule the arm applied, so neither the bytes nor their place in the stream
/// move: `Runtime` always gains a newline (the CLI's `eprintln!`), `Stopped` gains
/// one only when the text is non-empty and not already newline-terminated
/// (xsltutils.c:520-524).
pub(super) fn final_report(e: Error, logged: bool, stopped: bool) -> Error {
    let out = report_under_state(e, stopped);
    if !logged {
        if let Some(text) = unlogged_stderr(&out) {
            crate::stderr::text(format_args!("{text}"));
        }
    }
    out
}

/// The bytes a transform failure puts on stderr when NOTHING was
/// logged: the pure seam [`final_report`] prints (the pattern — the row is
/// built in one place so a test can pin it without capturing the stream).
///
/// The two rules are the CLI's own, kept byte for byte: a `Runtime` text ALWAYS
/// gains a newline (sxsltproc's `eprintln!` — an EMPTY text therefore printed a
/// bare line, and still does), while a `Stopped` text gains one only when it is
/// non-empty and not already newline-terminated (xsltutils.c:520-524). Every other
/// variant keeps its own arm (`Stylesheet` prints when non-empty, `XInclude` is
/// silent), so `None` means "the CLI owns it, not this transform".
pub(super) fn unlogged_stderr(e: &Error) -> Option<String> {
    match e {
        Error::Runtime(t) => Some(format!("{t}\n")),
        Error::Stopped(t) if !t.is_empty() => Some(log_entry_bytes(t)),
        _ => None,
    }
}

// The three depth/vars guards below each carry libxslt's EXACT
// error text. They are LOG SITES, not text the CLI owns — all three are
// `xsltTransformError(ctxt, NULL, node, …)` followed by
// `ctxt->state = XSLT_STATE_STOPPED` (transform.c:2359-2367, :1998-2006,
// :3114-3122), so the handler prints the `runtime error:` context line of `node`
// FIRST (xsltutils.c:780) and the message SECOND (:781), and the site then takes
// [`Self::stop_site`]: the entry goes into the run's log, in order, and the exit
// code stays 10 (xsltproc.c:393-394). The trailing \n is part of the C format
// string; [`strip_eol`] removes it from both the log entry and the returned Error.

/// transform.c:2360-2371 — the SEQUENCE-CONSTRUCTOR guard (`xsl:apply-templates`
/// recursion), reached from every template body.
pub(super) fn seq_depth_text(max: usize) -> String {
    format!(
        "xsltApplySequenceConstructor: A potential infinite template recursion was detected.\n\
         You can adjust xsltMaxDepth (--maxdepth) in order to raise the maximum number of nested \
         template calls and variables/params (currently set to {max}).\n"
    )
}

/// transform.c:1999-2008 — the DEFAULT-WALK guard (`xsltDefaultProcessOneNode`):
/// the same limit, a different text, raised while processing the input tree.
pub(super) fn default_walk_depth_text(max: usize) -> String {
    format!(
        "xsltDefaultProcessOneNode: Maximum template depth exceeded.\n\
         You can adjust xsltMaxDepth (--maxdepth) in order to raise the maximum number of nested \
         template calls and variables/params (currently set to {max}).\n"
    )
}

/// transform.c:3113-3123 — the VARS guard (`xsltApplyXSLTTemplate`), raised when
/// the local variable stack hits `maxTemplateVars` (`xsltMaxVars`).
pub(super) fn vars_depth_text(max: usize) -> String {
    format!(
        "xsltApplyXSLTTemplate: A potential infinite template recursion was detected.\n\
         You can adjust maxTemplateVars (--maxvars) in order to raise the maximum number of \
         variables/params (currently set to {max}).\n"
    )
}
