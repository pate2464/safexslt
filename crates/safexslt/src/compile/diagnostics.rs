//! What is reported while a stylesheet is compiled: one entry per message, in the order libxslt prints them.

use super::*;

/// `xsltPrintErrorContext` (xsltutils.c:666-728) — the context line every
/// `xsltTransformError` prints BEFORE the message it was handed (:780), with
/// libxslt's `type` word in place of the format string's first `%s`. The arms
/// are the C's own tests (:715-727) in order: `file != NULL` first, then
/// `line != 0`, then `name != NULL`. An EMPTY URL is not NULL, so it still
/// prints (with its doubled space); `0` is our tree's "no line" (tree.rs:117-128).
///
/// `type` is `"error"` with neither a context nor a style (xsltutils.c:672-677),
/// `"runtime error"` with one (:702-703) and `"compilation error"` with a style
/// (:704-712 — `XSLT_REFACTORED` is NOT defined here, so a warning never reads
/// `"compilation warning"`).
pub fn error_context_line(kind: &str, file: Option<&str>, line: u32, name: &str) -> String {
    let named = !name.is_empty();
    match (file, line, named) {
        (Some(f), l, true) if l != 0 => format!("{kind}: file {f} line {l} element {name}"),
        (Some(f), _, true) => format!("{kind}: file {f} element {name}"),
        (Some(f), l, false) if l != 0 => format!("{kind}: file {f} line {l}"),
        (Some(f), _, false) => format!("{kind}: file {f}"),
        (None, _, true) => format!("{kind}: element {name}"),
        (None, _, false) => kind.to_string(),
    }
}

/// One libxslt COMPILE-TIME diagnostic: the pair
/// `xsltTransformError` (xsltutils.c:761-785) writes for every arm that bumps
/// `style->errors`, i.e. `xsltPrintErrorContext`'s context line (:780) and then
/// the message (:782).
///
/// libxslt emits them DURING the parse and CONTINUES after each one, so a
/// stylesheet can carry several, in document order. Only the
/// [`xsltParseStylesheetTop`] arms (xslt.c:6116-6259) are recorded so far —
/// Because those are the ones that decide the load's fate on their
/// own; the deeper compile diagnostics belong to the message plumbing.
/// Which libxslt counter a [`CompileDiag`] arm increments.
///
/// libxslt counts two things on `style` during a parse: `style->warnings` (the
/// arm prints and the walk CONTINUES) and `style->errors` (a nonzero count
/// DETACHES the doc and fails the load, xslt.c:6715-6723). A [`CompileDiag`]
/// records what an arm PRINTS; `severity` records which counter it increments,
/// so the capi parse (stylesheet.rs) can fill `style->warnings` faithfully.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagSeverity {
    /// `style->warnings++` — the arm prints and the load SUCCEEDS (xslt.c:6139,
    /// :6147, :1247, :1433, :1449, :1553, :1699, :4959, preproc.c:1933).
    Warning,
    /// NOT a `warnings++` arm: either a `style->errors++` arm (the load fails,
    /// so it never reaches an Ok compile) or an arm that increments NO counter
    /// (a bare `xsltGenericError` line — e.g. attributes.c:380-386's attribute-set
    /// `name is missing`). On the Ok road `errors` is 0 regardless, so the
    /// warnings count reads ONLY `Warning`.
    Error,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompileDiag {
    /// `xsltPrintErrorContext`'s `file` — `node->doc->URL` (:695-696), `None`
    /// when the document carries no URL.
    pub file: Option<String>,
    /// `xmlGetLineNo(node)` (:694); `0` means the node carries no line.
    pub line: u32,
    /// `node->name` (:697-698). libxml2 names a text node `"text"`; our tree
    /// leaves it empty (tree.rs:68), so the arms that pass a text node supply it.
    pub name: String,
    /// `false` for the arms that write the message ALONE with no context line: the one top-level
    /// arm that goes through `xsltGenericError` DIRECTLY (xslt.c:6192-6194 ), and libxml2's OWN
    /// XPath-engine block (`XPath error : ...`, a bare `xmlGenericError` printed in front of the
    /// pair).
    pub context: bool,
    /// The message, WITHOUT the trailing newline the C's format string carries
    /// (the callers print it with `eprintln!`, which supplies that newline).
    /// Embedded newlines from the formatted argument are kept verbatim.
    pub message: String,
    /// The node's POSITION in the C's walk ([`node_path`]).
    /// libxslt writes each line AS IT HAPPENS in ONE walk
    /// (xslt.c:6116-6259: the version warning, then the import loop whose nested
    /// lines land at each import's position, then the second loop in document
    /// order), while ours appends per PASS — every `categorize_top_level` line
    /// first, then the imports'/includes' nested lines, then the late passes'
    /// lines. A stylesheet mixing a bad `xsl:key` with a misplaced text node
    /// therefore printed them in the wrong order. The tag lets
    /// [`compile_diag_lines`] emit in the C's order instead: an empty path sorts
    /// FIRST (a nodeless line — libxml2's `XPath error : …` block, which the C
    /// prints in front of the pair), and a nested document's lines carry the
    /// LOADING element's path prefixed ([`stamp_nested`]), so an include's lines
    /// land at the include's own position.
    pub path: Vec<u32>,
    /// Which libxslt counter this arm increments; the capi parse
    /// counts `Warning` arms into `style->warnings` (stylesheet.rs).
    pub severity: DiagSeverity,
    /// True when this arm's libxslt counter increment landed on an
    /// IMPORTED stylesheet (the document behind an `xsl:import` href), NOT the
    /// stylesheet being parsed. libxslt gives each imported document its OWN style
    /// with its own `warnings`/`errors` (imports.c:171 → `xsltParseStylesheetImportedDoc`
    /// builds a fresh style, xslt.c:772 zeroes `warnings`), so the principal's
    /// `style->warnings` must NOT count these lines. The capi parse filters on it
    /// (stylesheet.rs). `false` everywhere else: a principal's own lines and its
    /// `xsl:include` lines (an include parses INTO the principal, imports.c:265, so
    /// its warnings DO count) are all principal-scoped.
    pub imported: bool,
}

impl CompileDiag {
    /// The stderr lines this diagnostic writes, in order: the context line (when
    /// [`Self::context`]) and then the message.
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.context {
            out.push(error_context_line(
                "compilation error",
                self.file.as_deref(),
                self.line,
                &self.name,
            ));
        }
        out.push(self.message.clone());
        out
    }
}

/// The text of a rejection that no diagnostic has reported yet, `None` when there is none.
///
/// libxslt prints each error once, where it happens, and then only counts them. Most of
/// our arms record the line and return the same text as the rejection.
pub fn unreported_rejection<'a>(diags: &[CompileDiag], error: &'a Error) -> Option<&'a str> {
    let text = error.verbatim();
    let known = text.is_empty() || diags.iter().any(|d| d.message == text);
    (!known).then_some(text)
}

/// Flatten a list of diagnostics into the stderr lines they
/// write, ordered by [`CompileDiag::path`] (the C's walk position). The sort is
/// STABLE, so lines that share a position keep the order they were recorded in —
/// which is the order the C wrote them (one arm, several lines, e.g. a
/// `xsl:variable`'s block + pair + children pairs). An EMPTY path (a nodeless
/// line) sorts first, which is where libxml2's bare `XPath error : …` block
/// belongs: `xmlXPathCompile` prints it BEFORE libxslt's pair.
pub fn compile_diag_lines(diags: &[CompileDiag]) -> Vec<String> {
    let mut ordered: Vec<&CompileDiag> = diags.iter().collect();
    ordered.sort_by(|a, b| a.path.cmp(&b.path));
    ordered.iter().flat_map(|d| d.lines()).collect()
}

/// [`CompileDiag::path`] for `node`: the index of its top-level element among the children of the stylesheet element,
/// then, below that element, the number of the node. The parser numbers the nodes in document order, and unlike an
/// index the number stays the same when the children of an `xsl:text` take its place. The stylesheet element itself has
/// an empty path.
pub(super) fn node_path(doc: &Document, node: NodeId) -> Vec<u32> {
    let mut line = vec![node];
    while let Some(parent) = doc.parent(line[line.len() - 1]) {
        line.push(parent);
    }
    // The last two are the stylesheet element and the document.
    let Some(top) = line.len().checked_sub(3) else {
        return Vec::new();
    };
    let siblings = doc.children(line[top + 1]).iter();
    let index = siblings.take_while(|&&child| child != line[top]).count() as u32;
    match top {
        0 => vec![index],
        _ => vec![index, node.node],
    }
}

/// A diagnostic for a top-level element that libxslt reports after it compiled what is in the element.
pub(crate) fn after_content(mut diag: CompileDiag) -> CompileDiag {
    diag.path.push(u32::MAX);
    diag
}

/// A diagnostic without a context line.
pub(crate) fn bare_diag(message: String, path: Vec<u32>) -> CompileDiag {
    CompileDiag {
        file: None,
        line: 0,
        name: String::new(),
        context: false,
        message,
        path,
        severity: DiagSeverity::Error,
        imported: false,
    }
}

/// Stamp a nested load's lines with the LOADING element's path.
///
/// `xsltParseStylesheetImport` / `xsltParseStylesheetInclude` parse the child
/// COMPLETELY at the element's position (xslt.c:6165 / 6220), so the child's own
/// lines belong BETWEEN the parent's lines at that position and the next one.
/// The child recorded them with paths relative to ITS OWN root, so `prefix` goes
/// in front: an include at the parent's index `i` whose child has a bad
/// `xsl:key` at the child's index `j` lands at `[i, j]`, ahead of every parent
/// element after `i` and behind every parent element before it. `before` is the
/// sink's length when the load started.
pub(super) fn stamp_nested(diags: &mut [CompileDiag], before: usize, prefix: &[u32]) {
    for d in diags.iter_mut().skip(before) {
        let mut p = prefix.to_vec();
        p.extend(d.path.iter().copied());
        d.path = p;
    }
}

/// A [`CompileDiag`] that writes ONE bare line, with NO context
/// line: libxslt's `xsltGenericError(xsltGenericErrorContext, …)` (the default
/// handler, xsltutils.c:120-140) rather than `xsltTransformError`. The POSITION
/// is still the node's walk position ([`node_path`]) — the C writes the line AS
/// IT HAPPENS during the top-level walk, so a stylesheet with a bad `xsl:key`
/// followed by a bad `xsl:output` prints them in DOCUMENT order, not grouped.
/// An EMPTY path would sort this line FIRST (the nodeless convention), which is
/// wrong here; [`CompileDiag::lines`] skips the context line on `context: false`
/// and emits only the message.
pub(crate) fn diag_line_at(doc: &Document, node: NodeId, message: String) -> CompileDiag {
    diag_line_at_sev(doc, node, message, DiagSeverity::Error)
}

/// [`diag_line_at`] with an explicit severity: the bare
/// `xsltGenericError` line of an arm that increments `style->warnings`
/// (xslt.c:1442 — decimal-format's unbound `@name` prefix). Same position
/// rules; the capi parse counts `Warning` into `style->warnings`
/// (stylesheet.rs), so this is what makes the decimal-format arm COUNT.
pub(crate) fn diag_line_at_sev(
    doc: &Document,
    node: NodeId,
    message: String,
    severity: DiagSeverity,
) -> CompileDiag {
    let n = doc.get(node);
    CompileDiag {
        file: doc.url.clone(),
        line: n.line,
        name: n.name.clone(),
        context: false,
        message,
        path: node_path(doc, node),
        severity,
        imported: false,
    }
}

/// Which libxslt function resolves a caller's QName, and so which
/// of its two unbound-prefix lines a failed lookup writes.
///
/// * [`QNameSite::Plain`] — `xsltGetQNameURI` (xsltutils.c:837). It takes NO stylesheet, so its arm
///   (:884-888) is ALWAYS the bare `xsltGenericError`: `%s:%s : no namespace bound to prefix %s` —
///   the WHOLE value, the LOCAL part after the colon, then the PREFIX again (probed: `zz:k : no
///   namespace bound to prefix zz`, and NOTHING else).
/// * [`QNameSite::Dictionary`] — `xsltGetQNameURI2` (xsltutils.c:911), the five
///   `xsltGetQNameProperty` sites (preproc.c:1258, reached from
///   `xsl:with-param`/`xsl:call-template`/`xsl:apply-templates @mode`/ `xsl:variable`/`xsl:param`'s
///   `@name`). With a style present (:953-958) it takes the `xsltTransformError` arm: the context
///   line plus `No namespace bound to prefix '%s'.` — capital N, trailing period, and only the
///   PREFIX.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QNameSite {
    Plain,
    Dictionary,
}

/// libxslt's unbound-prefix line for `qname`'s unbound `prefix`,
/// in the shape [`QNameSite`] dictates. `qname` is the WHOLE attribute value.
pub(crate) fn unbound_prefix_line(qname: &str, prefix: &str, site: QNameSite) -> String {
    match site {
        QNameSite::Plain => format!("{qname} : no namespace bound to prefix {prefix}"),
        QNameSite::Dictionary => format!("No namespace bound to prefix '{prefix}'."),
    }
}

/// A [`CompileDiag`] raised AT a node with its context line:
/// `file` = `doc->URL`, `line` = `xmlGetLineNo(node)`, `name` = `node->name`
/// (libxml2 names a text node `"text"`; our tree leaves it empty — tree.rs:68),
/// `context` = true (every arm that goes through `xsltTransformError` prints the
/// context line in front of the message, xsltutils.c:780).
pub(crate) fn diag_at(doc: &Document, node: NodeId, message: String) -> CompileDiag {
    diag_at_url(doc, doc.url.as_deref(), node, message, DiagSeverity::Error)
}

/// [`diag_at`] for an arm that increments `style->warnings`: the
/// arm prints and the load CONTINUES. The capi parse counts these into
/// `style->warnings` (stylesheet.rs).
pub(crate) fn diag_warning_at(doc: &Document, node: NodeId, message: String) -> CompileDiag {
    diag_at_url(
        doc,
        doc.url.as_deref(),
        node,
        message,
        DiagSeverity::Warning,
    )
}

/// A recorder for the `style->warnings++` arms that live in a
/// compile function which does NOT own the diags plumbing itself.
///
/// The engine-start walk's `PendingDiags` implements it: one NON-fatal line,
/// printed to stderr in the order it was recorded (the C writes each arm AS IT
/// HAPPENS).
pub trait DiagSink {
    /// Record one non-fatal (`style->warnings++`) line, as it happens.
    fn record_warning(&mut self, diag: CompileDiag);

    /// Record what makes the stylesheet unusable, and go on. Other kinds of errors come back.
    fn record_error(&mut self, error: Error) -> Result<(), Error>;
}

/// [`diag_at`] with an explicit FILE.
///
/// `xsltPrintErrorContext` prints `node->doc->URL` (xsltutils.c:695-696) — the node's OWN document,
/// which for a node of an `xsl:include`d file is THAT file. The merged arena gives every node the
/// principal's document, so the engine-start walk supplies the artifact's `owner_url` instead:
/// probed, where the judge answers `file …r28inc.xsl line 3 element key` for the included root's
/// `xsl:key`. `None` = the document carries no URL (the C's `file = NULL` arms).
pub(crate) fn diag_at_url(
    doc: &Document,
    url: Option<&str>,
    node: NodeId,
    message: String,
    severity: DiagSeverity,
) -> CompileDiag {
    let n = doc.get(node);
    CompileDiag {
        file: url.map(str::to_string),
        line: n.line,
        name: if n.kind == NodeKind::Text {
            "text".to_string()
        } else {
            n.name.clone()
        },
        context: true,
        message,
        // The C writes the pair AT the node's position in its
        // walk, so the tag is the node's own path.
        path: node_path(doc, node),
        severity,
        imported: false,
    }
}

/// Record the arm's pair at the element's position AND hand back
/// the rejection, from ONE string.
///
/// `xsltTransformError(NULL, style, cur, …)` prints `xsltPrintErrorContext`'s
/// line through `cur` (xsltutils.c:780) and then the message (:782), so the sink
/// entry is [`diag_at`]'s — file = the node's OWN document URL, line/name from
/// the element. Passing the message BY VALUE into both keeps the recorded line
/// and the thrown `Error::Stylesheet` textually IDENTICAL: the CLI prints the Err on top of the
/// recorded pair, so the
/// extra line is a duplicate rather than a divergent wording.
pub(super) fn reject_at(
    doc: &Document,
    node: NodeId,
    diags: &mut Vec<CompileDiag>,
    message: String,
) -> Error {
    diags.push(diag_at(doc, node, message.clone()));
    Error::Stylesheet(message)
}

/// Record the loader's failed-load rows for an `xsl:import` /
/// `xsl:include` href, AT the element's position and BEFORE the arm's own pair.
///
/// The C's loader ([`xsltprocExternalEntityLoader`], xsltproc.c:127-198) prints them through the
/// context's `warning` handler WHILE the load runs, so they land at the element's position in front
/// of the `xsl:import : unable to load` pair (probed roads C and D: the judge writes the rows
/// FIRST, then the pair ONCE). Recording them in the sink with the element's own path keeps them
/// adjacent to the pair under [`compile_diag_lines`]' stable sort — recorded first, so they print
/// first.
///
/// The roads hand the loader `XSLT_PARSE_OPTIONS` (documents.c:400), which carries
/// NO NONET bit, so the rows come from [`load_failure_lines_no_nonet`] and do NOT
/// consult [`crate::nonet`] (under `--nonet` these roads keep
/// the PLAIN http row, probed `C-import-nonet` / `D-include-nonet`).
/// Record libxml2's `parser error :` rows for a resource that WAS
/// read but did not PARSE, at the element's position and BEFORE the arm's own
/// `unable to load` pair.
///
/// The block belongs to the LOAD: libxml2's generic-error handler runs while
/// `xmlLoadExternalEntity` parses — the same "the handler runs at once" rule as
/// [`record_loader_lines`] — so the rows land in front of the pair. A failure whose site is not
/// ported yet carries plain [`Error::Xml`] and records NOTHING.
pub(super) fn record_parse_block(
    doc: &Document,
    node: NodeId,
    diags: &mut Vec<CompileDiag>,
    e: &Error,
) {
    let Error::XmlBlock(_, block) = e else {
        return;
    };
    let path = node_path(doc, node);
    for line in block {
        diags.push(CompileDiag {
            // `context: false` — the rows carry their OWN `{uri}:{line}: ` prefix,
            // so the element's file/line/name are never read.
            file: doc.url.clone(),
            line: doc.get(node).line,
            name: doc.get(node).name.clone(),
            context: false,
            message: line.clone(),
            path: path.clone(),
            severity: DiagSeverity::Error,
            imported: false,
        });
    }
}

pub(super) fn record_loader_lines(
    doc: &Document,
    node: NodeId,
    diags: &mut Vec<CompileDiag>,
    uri: &str,
) {
    record_lines(
        doc,
        node,
        diags,
        crate::runtime::load_failure_lines_no_nonet(uri),
    );
}

/// Record the lines of a first try to load `uri` that failed, when the file was then found
/// through `--path`.
pub(super) fn record_first_try(
    doc: &Document,
    node: NodeId,
    diags: &mut Vec<CompileDiag>,
    uri: &str,
) {
    let mut lines = crate::runtime::load_failure_lines_no_nonet(uri);
    lines.pop();
    record_lines(doc, node, diags, lines);
}

fn record_lines(doc: &Document, node: NodeId, diags: &mut Vec<CompileDiag>, lines: Vec<String>) {
    let path = node_path(doc, node);
    for line in lines {
        diags.push(CompileDiag {
            // `context: false` — the rows carry NO context line of their own, so
            // file/line/name are never read; the element's own values are filled
            // in only to satisfy the struct.
            file: doc.url.clone(),
            line: doc.get(node).line,
            name: doc.get(node).name.clone(),
            context: false,
            message: line,
            path: path.clone(),
            severity: DiagSeverity::Error,
            imported: false,
        });
    }
}

/// The FULL stderr text libxslt's handler writes for ONE failed
/// engine-start XPath compile, carried as a SINGLE `Error::Stylesheet` payload:
///
/// 1. libxml2's OWN `XPath error : <message>` block — a bare `xmlGenericError`
///    with NO context line, raised INSIDE
///    `xmlXPathCompile` before libxslt says anything;
/// 2. the `xsltTransformError` pair — [`diag_at`]'s context line, then the
///    message (xsltutils.c:780).
///
/// WHY ONE STRING AND NOT A SINK. The engine-start sites (`compile_instructions`
/// → `walk_body` → the `compile_*` functions) have NO diagnostic sink threaded:
/// the compile-phase sink lives in `compile_inner`, and reaching these sites
/// would thread one down ~20 signatures plus the six `run*` /
/// `apply_stylesheet*` layers above `TransformContext::build`. The CLI prints an
/// `Error::Stylesheet` with a single `eprintln!("{}", e.verbatim())`
/// (sxsltproc main.rs), so a payload that ALREADY carries the lines lands them in
/// the right place and the right order with no plumbing at all. Precedent:
/// `Error::Stopped` carries verbatim printed text (lib.rs).
///
/// `expr` is the RAW attribute text: the block anchors its caret line in it, and
/// `crate::streampat::compile_located` returns the `LocatedError` for the
/// ORIGINAL text, so the two agree.
/// `owner_url` overrides the FILE half of the pair: the node
/// the C names lives in the INCLUDED document, and `xsltPrintErrorContext`
/// reads `node->doc->URL` (xsltutils.c:695-696), which the merged arena
/// no longer distinguishes. `None` = the declaring style's own document. The
/// libxml2 block keeps no context line at all, so it is unaffected.
pub(crate) fn engine_xpath_error(
    doc: &Document,
    owner_url: Option<&str>,
    inst: NodeId,
    expr: &str,
    le: &parser::LocatedError,
    message: &str,
) -> String {
    let file = match owner_url {
        Some(u) => Some(u.to_string()),
        None => doc.url.clone(),
    };
    let diags = vec![
        xpath_block_diag(expr, le),
        diag_at_url(
            doc,
            file.as_deref(),
            inst,
            message.to_string(),
            DiagSeverity::Error,
        ),
    ];
    compile_diag_lines(&diags).join("\n")
}

/// libxml2's OWN `XPath error : …` block as a [`CompileDiag`] on
/// its own, for a site that RECORDS into a sink instead of carrying one joined
/// payload (the shape: a bare `xmlGenericError`, so `context: false`
/// and no node position — the C's handler prints no context line for it).
///
/// [`engine_xpath_error`] folds it with the pair; the local
/// `xsl:variable`/`xsl:param` sites need the two as SEPARATE entries, because a
/// warning recorded after the pair must still land behind it.
pub(crate) fn xpath_block_diag(expr: &str, le: &parser::LocatedError) -> CompileDiag {
    CompileDiag {
        file: None,
        line: 0,
        name: String::new(),
        context: false,
        message: parser::libxml_error_block(expr, le).join("\n"),
        // NODELESS — the C's handler prints no context line for
        // it, and an empty path sorts FIRST, which is where libxml2's block
        // belongs (in front of the pair it precedes).
        path: Vec::new(),
        severity: DiagSeverity::Error,
        imported: false,
    }
}

/// `xsltParseContentError` (xslt.c:120-135) — the message for a child a
/// top-level declaration must not have; `style->errors++` makes it FATAL
/// (xslt.c:6715). `IS_XSLT_ELEM` picks the wording (:126-133), and libxml2
/// names a text node "text" (probes E4/B7d: "The element 'text' is not allowed
/// at this position.") while our tree leaves the name empty (:57).
pub(super) fn content_error(doc: &Document, child: NodeId) -> Error {
    Error::Stylesheet(content_error_diag(doc, child).message)
}

/// The SAME wording as a [`CompileDiag`], so a caller can record
/// the diagnostic and still reject with our own `Error` (the two texts are
/// identical here: libxslt's message IS the string we already raised).
pub(super) fn content_error_diag(doc: &Document, child: NodeId) -> CompileDiag {
    let node = doc.get(child);
    let label = if is_xslt_elem(doc, child) {
        "The XSLT-element"
    } else {
        "The element"
    };
    let name: &str = if node.kind == NodeKind::Text {
        "text"
    } else {
        node.name.as_str()
    };
    diag_at(
        doc,
        child,
        format!("{label} '{name}' is not allowed at this position."),
    )
}

/// Every diagnostic `xsltParseStylesheetAttributeSet`
/// (attributes.c:368-543) writes for ONE declaration, in the C's order, and the
/// C's own control flow: the name arm RETURNS (:385/:394/:407 — so a bad name
/// means the children are never walked, probed `b5.xsl`), the three CHILD arms
/// carry NO `errors++` and the loop CONTINUES (:446/:450/:453 — probed `a7`/`a8`/
/// `a10`/`a11`/`b10`: rc 0, and `b8.xsl` prints one pair per offending element),
/// and the two `use-attribute-sets` arms RETURN (:513/:526 — probed `b11.xsl`:
/// a good token before a bad one still prints only the bad one).
///
/// Recorded HERE — in the CATEGORIZE walk, at the element's own position and with
/// the document's OWN URL — for the reason: the runtime's
/// `compile_attribute_set` runs at ENGINE START over the MERGED top level, where
/// an include's nodes have lost their URL. An included document's declaration
/// records once from its own `compile_inner`, so its line carries the INCLUDE's
/// URL and lands at the include's position (probed `a18.xsl`: the include's pair
/// FIRST, then the principal's).
///
/// Answers whether the stylesheet may still load.
pub(super) fn attribute_set_diagnostics(
    doc: &Document,
    node: NodeId,
    diags: &mut Vec<CompileDiag>,
) -> bool {
    // :379-386 — `@name` read BINDING-LESS (`xmlGetNsProp(..., NULL)`).
    let value = match plain_attr(doc, node, "name") {
        Some(v) if !v.is_empty() => v.to_string(),
        _ => {
            diags.push(CompileDiag {
                file: doc.url.clone(),
                line: doc.get(node).line,
                name: doc.get(node).name.clone(),
                context: false,
                message: ATTRSET_NAME_MISSING.to_string(),
                path: node_path(doc, node),
                severity: DiagSeverity::Error,
                imported: false,
            });
            return true;
        }
    };
    // :388-395 — the name must be a valid QName. The message carries the RAW
    // value (`a b`, `:x`).
    if !validate_qname(&value) {
        diags.push(diag_at(doc, node, attrset_bad_name(&value)));
        return false;
    }
    let (ncname, prefix) = crate::tree::split_qname2(&value);
    // :400-410 — a prefix must resolve in the stylesheet scope
    // (`xmlSearchNs(style->doc, cur, prefix)`, attributes.c:401).
    if let Some(p) = prefix {
        if alias_search_ns(doc, node, &p).is_none() {
            diags.push(diag_at(doc, node, attrset_unbound_prefix(&p, &ncname)));
            return false;
        }
    }
    // :436-481 — the children. Comments/PIs and blank text are already unlinked
    // by preprocessing (probed a9.xsl: the whitespace around a valid
    // `xsl:attribute` prints NOTHING), so every remaining non-element child is a
    // real node.
    for &child in doc.children(node) {
        if doc.get(child).kind != NodeKind::Element {
            // :450-451 — a text node reads `text` in the context line (a8).
            diags.push(diag_at(
                doc,
                child,
                "xsl:attribute-set : child of unexpected type".into(),
            ));
            continue;
        }
        let name = doc.get(child).name.clone();
        if !is_xslt_elem(doc, child) {
            // :445-448 — the CHILD's own name (a foreign `o:attribute` prints
            // its LOCAL part), and an unbound prefix keeps ns NULL.
            diags.push(diag_at(
                doc,
                child,
                format!("xsl:attribute-set : unexpected child {name}"),
            ));
        } else if name != "attribute" {
            // :452-455 — an XSLT element that is not `xsl:attribute` keeps the
            // prefix in the message (probed b10: `unexpected child xsl:text`).
            diags.push(diag_at(
                doc,
                child,
                format!("xsl:attribute-set : unexpected child xsl:{name}"),
            ));
        }
        // :461-477 — a valid `xsl:attribute` is precomputed and its content
        // walked; the diagnostics INSIDE it are the instruction-level ones, and :471 `internal
        // error, attribute %s not compiled`
        // needs `child->psvi == NULL`, which no reachable path leaves.
    }
    // :486-537 — the set's own `@use-attribute-sets` (binding-less), tokenised
    // on ASCII blanks (:491-496 — probed b4/b9: `a b c` and `"  "` are SILENT).
    if let Some(v) = plain_attr(doc, node, "use-attribute-sets") {
        for token in crate::runtime::split_qnames(v) {
            if !validate_qname(token) {
                diags.push(diag_at(doc, node, attrset_use_bad_name(token)));
                return false;
            }
            let (ncname2, prefix2) = crate::tree::split_qname2(token);
            if let Some(p) = prefix2 {
                if alias_search_ns(doc, node, &p).is_none() {
                    diags.push(diag_at(doc, node, attrset_use_unbound_prefix(&p, &ncname2)));
                    return false;
                }
            }
        }
    }
    true
}
