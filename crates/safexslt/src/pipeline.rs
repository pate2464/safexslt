//! From files to output: parse, compile, run and serialize, the way xsltproc does it.
//!
//! 1. The stylesheet is parsed with [`XSLT_PARSE_OPTIONS`] and compiled by [`Stylesheet::compile`]. A
//!    malformed top-level element fails there.
//! 2. The input is parsed with the same options.
//! 3. [`crate::runtime::apply_stylesheet`] evaluates the `--param` and `--stringparam` values, then the
//!    stylesheet's own globals (transform.c:6019-6026), and returns the result tree.
//! 4. The output method (transform.c:5911-5983, xsltutils.c:1573-1656) picks the XML, HTML or text
//!    serializer. `doctype-public` and `doctype-system` become a DOCTYPE in front of the first child
//!    (transform.c:6137-6160).

use crate::compile::{OutputSettings, Stylesheet, TopLevelKind, is_blank};
use crate::parse::parser::SecurityPrefs;
use crate::parse::{ParseOptions, XSLT_PARSE_OPTIONS, parse_at};
use crate::runtime;
use crate::serialize::{
    HostDocument, HtmlDoctype, HtmlSaveOptions, SaveOptions, html_set_meta_encoding,
    serialize_document, serialize_html, serialize_text, transcode_output,
};
use crate::tree::{Document, NodeId, NodeKind};
use crate::xinclude::Scope;
use crate::{Error, Limits, Param};

/// What a finished run leaves on its output target.
///
/// xsltproc hands the result to `xsltSaveResultToFilename` (xsltproc.c:455-457
/// → transform.c:6344), which returns 0 BEFORE `xmlOutputBufferCreateFilename`
/// when the result document has NO children (xsltutils.c:1746-1749) — so a
/// stylesheet that matches nothing leaves NO output file behind. Every other
/// successful shape opens the target even when its bytes are empty (a refused
/// methodURI, xsltutils.c:1578-1584 — whose -1 `xsltSaveResultToFilename`
/// DISCARDS at :1765 — or method="text" over a tree with no text nodes). The
/// distinction is invisible on STDOUT (zero bytes either way) and the harness
/// cannot pass `-o`, so it is pinned by unit tests and CLI probes only.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedOutput {
    /// The serialized bytes — exactly what the C writes once the buffer is open.
    pub bytes: Vec<u8>,
    /// Whether libxslt OPENS the output target at all: `false` means the C
    /// returned before `xmlOutputBufferCreateFilename`, so no file is created.
    pub opens_target: bool,
}

/// What the `--debug` dump road answers instead of
/// [`SavedOutput`]: the RESULT document itself plus the few head facts
/// libxslt fills into it at transform time that our [`Document`] does not
/// carry — exactly what [`crate::debugdump::DumpHead`] takes.
///
/// `xmlDebugDumpDocument(stdout, res)` (xsltproc.c:411-413) REPLACES the
/// serialize, so the dump road never runs the save-time mutations (the meta
/// charset, [`html_set_meta_encoding`]) and never takes the childless
/// early-return.
#[derive(Debug, Clone)]
pub struct DebugResult {
    /// The result document the dump walks.
    pub doc: Document,
    /// `res->type == XML_HTML_DOCUMENT_NODE` — the explicit `method="html"`
    /// ([`DebugResult::html`] head `HTML DOCUMENT`) or the implicit retype
    /// (transform.c:6118). The implicit retype KEEPS the version `xmlNewDoc`
    /// set (the doc was created as XML first).
    pub html: bool,
    /// `res->version` — `xmlNewDoc(style->version)` for every road EXCEPT the
    /// explicit html (htmlNewDoc leaves it NULL → no `version=` line). Our
    /// [`Stylesheet::version`] already carries the "1.0" default.
    pub version: Option<String>,
    /// `res->encoding` — set only when `xsl:output/@encoding` is given
    /// (transform.c:5997-5998, chain-read).
    pub encoding: Option<String>,
    /// The DTD child the result document carries (htmlNewDoc's intSubset, the
    /// implicit retype's `xmlCreateIntSubset`, or the xml doctype attach
    /// transform.c:6137-6160). `None` = no DTD node → no `DTD(...)` line.
    pub dtd: Option<DebugDtd>,
}

/// A result document's DTD child: `DTD(<name>)` + optional `, PUBLIC <public>`
/// + `, SYSTEM <system>` (the dump prints the ids RAW).
#[derive(Debug, Clone)]
pub struct DebugDtd {
    /// `dtd->name` — "html" for an html doc (htmlNewDoc's intSubset), the
    /// root's name for the implicit retype, the root's QUALIFIED name for the
    /// xml doctype attach (transform.c:6089-6094 — [`doctype_name`]).
    pub name: String,
    /// `dtd->ExternalID` (None = the dump prints no PUBLIC part).
    pub public: Option<String>,
    /// `dtd->SystemID` (None = the dump prints no SYSTEM part).
    pub system: Option<String>,
}

/// Run the pipeline: parse both documents, compile the stylesheet, run the
/// transform engine, serialize the result tree. Runs with libxslt's own
/// recursion caps ([`Limits::default`]).
pub fn run(
    stylesheet: &[u8],
    base_uri_stylesheet: &str,
    input: &[u8],
    base_uri_input: &str,
    params: &[Param],
) -> Result<Vec<u8>, Error> {
    run_with_limits(
        stylesheet,
        base_uri_stylesheet,
        input,
        base_uri_input,
        params,
        Limits::default(),
        None,
    )
    .map(|saved| saved.bytes)
}

/// [`run`] with the caller's recursion caps (xsltproc's `--maxdepth`
/// / `--maxvars` replace the `xsltMaxDepth` / `xsltMaxVars` globals; see
/// [`crate::runtime::Limits`]) and with xsltproc's `-o` path, which becomes
/// `ctxt->outputFile` (transform.c:5890-5893) and the
/// base a document element's relative @href resolves against.
///
/// The result also carries the C's OPEN decision
/// ([`SavedOutput`]) — the CLI cannot tell "the result is empty" from "the save
/// wrote nothing but the file was created", and only the first leaves no file.
///
/// This is [`prepare`] + [`run_prepared`] in one call — the shape of
/// a SINGLE-input run. The CLI uses the two halves separately so the stylesheet
/// is compiled ONCE for every input.
pub fn run_with_limits(
    stylesheet: &[u8],
    base_uri_stylesheet: &str,
    input: &[u8],
    base_uri_input: &str,
    params: &[Param],
    limits: Limits,
    output_uri: Option<&str>,
) -> Result<SavedOutput, Error> {
    let style = prepare(stylesheet, base_uri_stylesheet, XSLT_PARSE_OPTIONS)?;
    run_prepared(&style, input, base_uri_input, params, limits, output_uri)
}

/// The STYLESHEET half of the pipeline, run ONCE per process.
///
/// xsltproc parses and compiles the stylesheet BEFORE its input loop
/// (xsltproc.c:818 `xmlReadFile`, :837-861 `xsltParseStylesheetDoc` + the
/// `cur->errors` check, then :870-884 `for (i < argc; i++)`). Two shapes need
/// that order:
/// * `xsltproc style.xsl` with NO input — the loop is EMPTY, so the run exits 0
///   with NO output, and a stylesheet that does not compile still exits 5
///   (:850-861) instead of being silently skipped;
/// * N inputs — the stylesheet is compiled once, not N times. A future
///   compiler that prints a warning of its own must not print it N times.
///
/// Every document is parsed with XSLT_PARSE_OPTIONS (xslt.h:54)
/// and a well-formedness error rejects the run. The two sites carry their OWN
/// variant so sxsltproc prints xsltproc's diagnostic and the right exit code:
/// [`Error::StylesheetParse`] → `cannot parse %s` + 4 (xsltproc.c:837-840),
/// [`Error::Stylesheet`] → libxslt's own text + 5 (:850-861). The input's
/// parse site is in [`run_prepared`] (`unable to parse %s` + 6, :874-878).
///
/// `opts` is the set xsltproc's `options` global holds at :818 — the
/// C's `--novalid` / `--nodtdattr` REPLACE it (:759-762), so the stylesheet's
/// own DOCTYPE is parsed under whatever the command line chose. The library
/// entry points ([`crate::prepare_stylesheet`]) keep libxslt's default set,
/// which is what `xsltNewTransformContext` installs anyway (transform.c:688).
pub fn prepare(
    stylesheet: &[u8],
    base_uri_stylesheet: &str,
    opts: ParseOptions,
) -> Result<Stylesheet, Error> {
    let style_doc = parse_stylesheet_doc(stylesheet, base_uri_stylesheet, opts)?;
    compile_stylesheet(style_doc, base_uri_stylesheet)
}

/// Parse the stylesheet document with xsltproc's own options — the shared first
/// half of [`prepare`] and [`prepare_front`] (xsltproc.c:818 `xmlReadFile`, then
/// :837-840 `cannot parse %s` + 4 when it fails).
fn parse_stylesheet_doc(
    stylesheet: &[u8],
    base_uri: &str,
    opts: ParseOptions,
) -> Result<Document, Error> {
    match parse_at(stylesheet, Some(base_uri), opts) {
        Ok(doc) => Ok(doc),
        // libxml2's `parser error :` block belongs to the PARSE, so it is printed HERE (the
        // precedent: the rows land while the load runs), and xsltproc.c:837-840's `cannot parse
        // %s` + 4 follows. PROBED B1-B12. The propagated text keeps the parser's own code, so nothing
        // downstream that matched on it changes.
        Err(Error::XmlBlock(code, block)) => {
            report(&block);
            Err(Error::StylesheetParse(code))
        }
        Err(e) => Err(Error::StylesheetParse(e.to_string())),
    }
}

/// Compile a parsed stylesheet document — the shared second half (xslt.c:6746
/// `xsltParseStylesheetDoc` + the CLI's `cur->errors` check, xsltproc.c:850-861).
fn compile_stylesheet(doc: Document, base_uri: &str) -> Result<Stylesheet, Error> {
    // The NON-embedded road prints what the C wrote during its own
    // compile — `xsltproc broken.xsl in.xml` answers `compilation error: file
    // … line 6 element bogus` + `xsltParseStylesheetTop: unknown bogus element`
    // BEFORE xsltproc.c:852's `compilation error : failed to load …` line.
    // The compiler front-end. The file path is the stylesheet
    // document's URL — the base `xsl:import` hrefs resolve against
    // (xmlNodeGetBase, imports.c:135).
    let (compiled, lines) = compile_with_report(doc, Some(base_uri));
    report(&lines);
    let style = compiled?;
    // Reject top-level elements the engine does not process yet
    // (the CLI exits 6 — an error, never wrong output).
    check_supported(&style)?;
    Ok(style)
}

/// Compile `doc` and hand back BOTH the result and the libxslt
/// diagnostics the compile recorded, so the caller decides where they land
/// ([`compile_stylesheet`] and [`compile_referenced`]). Split out of both so a
/// unit test can read the lines without capturing the process's stderr.
///
/// The lines are handed back on the SUCCESS road too: libxslt writes every
/// diagnostic AS IT HAPPENS (xsltutils.c:761-785), not when the load ends, so a
/// WARNING arm must print even when the stylesheet loads. Examples are the two `xsl:version`
/// warnings (xslt.c:6136-6152).
fn compile_with_report(
    doc: Document,
    name: Option<&str>,
) -> (Result<Stylesheet, Error>, Vec<String>) {
    let mut diags = Vec::new();
    // The CLI/library run never stores a host loader — the file road answers.
    let compiled = Stylesheet::compile_at_with_diags(doc, name, &mut diags, None, None);
    // An empty text is a rejection whose reason was already printed.
    let compiled = compiled.map_err(|e| match e {
        Error::Stylesheet(_) if crate::compile::unreported_rejection(&diags, &e).is_none() => {
            Error::Stylesheet(String::new())
        }
        e => e,
    });
    (compiled, crate::compile::compile_diag_lines(&diags))
}

/// The EMBEDDED (`<?xml-stylesheet?>`) stylesheet, xsltproc.c:842-848.
///
/// Between the parse and the compile the C calls `xsltLoadStylesheetPI(style)`
/// (xslt.c:6925-7061): when the stylesheet document carries a
/// `<?xml-stylesheet type="text/xsl" href="...">` processing instruction in its
/// PROLOG it loads the REFERENCED document as the stylesheet, and xsltproc then
/// runs `xsltProcess(style, cur, argv[i])` — the PI-bearing document is the
/// INPUT, the href is the STYLESHEET — and `goto done`, so the input loop never
/// runs and every later positional is ignored.
pub enum FrontStylesheet {
    /// No usable `<?xml-stylesheet?>` PI: the document IS the stylesheet
    /// (xsltproc.c:850 `xsltParseStylesheetDoc`).
    Plain(Stylesheet),
    /// The document carries the PI and its href loaded: the referenced document
    /// is the stylesheet, and the PI document itself is the input to transform.
    Embedded(EmbeddedStylesheet),
}

/// What [`FrontStylesheet::Embedded`] carries: the compiled stylesheet plus the
/// URI it was loaded from — `xsltParseStylesheetFile(URL)` parses it with that
/// string as its document URL (xslt.c:6794), so its own `xsl:import`s and
/// `xml:base`s resolve against it.
#[derive(Debug)]
pub struct EmbeddedStylesheet {
    pub style: Stylesheet,
    /// The resolved href (`xmlBuildURI(href, doc->URL)`, xslt.c:7037-7039).
    pub uri: String,
}

/// [`prepare_front`]'s stylesheet-only sibling: parse the document, then compile
/// IT (no PI scan). The library entry point keeps libxslt's own split — the PI
/// handling lives in xsltproc.c, not in the library, so `xsltApplyStylesheet`
/// over a PI-bearing document compiles that document.
pub fn prepare_front(
    stylesheet: &[u8],
    base_uri: &str,
    opts: ParseOptions,
) -> Result<FrontStylesheet, Error> {
    prepare_front_xi(stylesheet, base_uri, opts, false)
}

/// [`prepare_front`] with xsltproc's `--xincludestyle`
/// (xsltproc.c:821-834): the STYLESHEET document goes through
/// `xmlXIncludeProcessFlags(style, XSLT_PARSE_OPTIONS)` between the read (:818)
/// and `xsltLoadStylesheetPI`, and the C IGNORES its return value — a stylesheet
/// whose include fails keeps its `<xi:include>` element and is compiled as it
/// is, so the run then succeeds or fails on its own. The set is the FIXED one,
/// never the CLI's `options`.
pub fn prepare_front_xi(
    stylesheet: &[u8],
    base_uri: &str,
    opts: ParseOptions,
    xincludestyle: bool,
) -> Result<FrontStylesheet, Error> {
    let doc = parse_stylesheet_doc(stylesheet, base_uri, opts);
    crate::timing::stylesheet_read();
    let mut doc = doc?;
    if xincludestyle {
        // The C discards the answer (:826) — an error here does NOT stop the run.
        let _ = crate::timing::xinclude(|| crate::xinclude::process(&mut doc));
    }
    if let Some((pi, href)) = find_stylesheet_pi(&doc) {
        if let Some((style, uri)) = load_embedded_stylesheet(&doc, &href, pi) {
            return Ok(FrontStylesheet::Embedded(EmbeddedStylesheet { style, uri }));
        }
        // Every failure here returns NULL in the C (xslt.c:6963 / :7046-7052), so
        // xsltproc.c:850 falls THROUGH and compiles the PI-bearing document
        // itself — the shape a user sees today, unchanged.
    }
    Ok(FrontStylesheet::Plain(compile_stylesheet(doc, base_uri)?))
}

/// xsltLoadStylesheetPI's scan (xslt.c:6939-6948): walk the PROLOG — `doc->children`
/// up to the FIRST element node — and take the first `xml-stylesheet` PI whose
/// content yields an href. A PI that yields none (no content, no `type`, a type
/// that is not an XSLT one) does NOT stop the walk: the C only `break`s on a
/// non-NULL href, so a later good PI still wins. The target name comparison is
/// case-SENSITIVE (`xmlStrEqual`), unlike the `type` value (`xmlStrcasecmp`).
///
/// The NODE comes back with the href: every failure arm below
/// reports through `xsltTransformError(NULL, NULL, child, …)`, and `child` IS
/// this PI, so the context line needs its `doc->URL` and `xmlGetLineNo`
/// (xsltutils.c:691-698).
fn find_stylesheet_pi(doc: &Document) -> Option<(NodeId, String)> {
    for &child in doc.children(doc.root()) {
        let node = doc.get(child);
        if node.kind == NodeKind::Element {
            return None;
        }
        if node.kind == NodeKind::Pi && node.name == "xml-stylesheet" {
            if let Some(href) = parse_stylesheet_pi(node.value.as_deref()?) {
                return Some((child, href));
            }
        }
    }
    None
}

/// xsltParseStylesheetPI (xslt.c:6834-6908) — the PI content's tokenizer.
///
/// It reads `type=` and `href=` pseudo-attributes out of the PI data, in ANY
/// order and with either quote character, and returns the href only when a
/// `type` named an XSLT media type:
/// * `text/xml`, `text/xsl` and `application/xslt+xml`, matched
///   CASE-INSENSITIVELY (`xmlStrcasecmp`, :6871-6873);
/// * any OTHER type value `break`s out of the whole scan (:6875), so an href
///   parsed before it is DISCARDED and the PI is ignored —
///   `href="a.xsl" type="text/html"` yields nothing;
/// * no `type` at all leaves `isXml` false and the href is freed (:6901-6905) —
///   a bare `<?xml-stylesheet href="a.xsl"?>` is NOT a stylesheet reference;
/// * the first `href` wins (:6888) and a malformed pair (`type` without `=`, an
///   unquoted value, an unterminated quote) just `continue`s the scan.
pub fn parse_stylesheet_pi(value: &str) -> Option<String> {
    const XSLT_TYPES: [&str; 3] = ["text/xml", "text/xsl", "application/xslt+xml"];
    let bytes = value.as_bytes();
    let len = bytes.len();
    let mut cur = 0usize;
    let mut href: Option<String> = None;
    let mut is_xml = false;
    // CUR != 0 — the NUL terminator; `cur < len` is the same test.
    while cur < len {
        skip_blanks(bytes, &mut cur);
        if cur >= len {
            break;
        }
        if bytes[cur..].starts_with(b"type") {
            cur += 4;
            skip_blanks(bytes, &mut cur);
            if cur >= len || bytes[cur] != b'=' {
                continue;
            }
            cur += 1;
            let Some(quote) = quoted(bytes, &mut cur) else {
                continue;
            };
            let Some(raw) = take_quoted(bytes, &mut cur, quote) else {
                continue;
            };
            cur += 1;
            if XSLT_TYPES.iter().any(|t| raw.eq_ignore_ascii_case(t)) {
                is_xml = true;
            } else {
                // :6874-6876 — xmlFree(val); break; the whole scan stops.
                break;
            }
        } else if bytes[cur..].starts_with(b"href") {
            cur += 4;
            skip_blanks(bytes, &mut cur);
            if cur >= len || bytes[cur] != b'=' {
                continue;
            }
            cur += 1;
            let Some(quote) = quoted(bytes, &mut cur) else {
                continue;
            };
            let Some(raw) = take_quoted(bytes, &mut cur, quote) else {
                continue;
            };
            cur += 1;
            if href.is_none() {
                href = Some(raw);
            }
        } else {
            // :6893-6895 — any other token is skipped up to the next blank.
            while cur < len && !is_blank_byte(bytes[cur]) {
                cur += 1;
            }
        }
    }
    if !is_xml {
        return None;
    }
    href
}

/// IS_BLANK (xslt.c:6818-6820) — space, tab, CR and LF, on BYTES: the C walks
/// the PI's NUL-terminated byte string, so a multi-byte character never matches.
fn is_blank_byte(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

/// `SKIP_BLANKS` (:6816-6817).
fn skip_blanks(bytes: &[u8], cur: &mut usize) {
    while *cur < bytes.len() && is_blank_byte(bytes[*cur]) {
        *cur += 1;
    }
}

/// The opening quote of a value: `'` or `"` (:6863-6866 / :6883-6886), else the
/// pair is malformed and the scan `continue`s. `None` also covers a value that
/// ends the data (CUR == 0). The C's `tmp = CUR; NEXT;` leaves `cur` AFTER the
/// quote, so [`take_quoted`] starts at the first character of the value.
fn quoted(bytes: &[u8], cur: &mut usize) -> Option<u8> {
    if *cur >= bytes.len() {
        return None;
    }
    let quote = bytes[*cur];
    if quote != b'\'' && quote != b'"' {
        return None;
    }
    *cur += 1;
    Some(quote)
}

/// The value between the quotes, advancing `cur` to the CLOSING quote (:6867-6870).
/// `None` when the data ends before it — `if (CUR != tmp) continue;`.
fn take_quoted(bytes: &[u8], cur: &mut usize, quote: u8) -> Option<String> {
    let start = *cur;
    while *cur < bytes.len() && bytes[*cur] != quote {
        *cur += 1;
    }
    if *cur >= bytes.len() {
        return None;
    }
    // The C copies the bytes (`xmlStrndup`); a PI is XML character data, so the
    // value is always valid UTF-8 here.
    Some(String::from_utf8_lossy(&bytes[start..*cur]).into_owned())
}

/// The href half of xsltLoadStylesheetPI (xslt.c:6953-7061) — `None` means the C
/// returned NULL and xsltproc.c:850 compiles the PI-bearing document instead.
///
/// * an href that is not a valid URI reference is an error and returns NULL
///   (:6958-6964);
/// * a FRAGMENT-ONLY href (`#id`) takes the ID branch (:6965-7034): the named
///   subtree is copied into a fake document and compiled there
///   ([`load_embedded_stylesheet_from_id`]). Falling through is what
///   the C does whenever the id is MISSING (:6979-6981). A leading `#` is the
///   fragment-only test: a URI reference whose first character is `#` has an empty
///   relative-part, so xmlParseURI leaves scheme/opaque/authority/server/user/
///   path/query all NULL with only the fragment set (:6965-6968) — exactly the C's
///   condition;
/// * otherwise the href is resolved against `xmlNodeGetBase(doc, (xmlNodePtr)doc)`
///   — the DOCUMENT node, so its own URL and never an `xml:base` (:7036-7038) —
///   and the result is parsed and compiled as a whole stylesheet
///   (`xsltParseStylesheetFile`, :7040). Every failure of that chain returns NULL.
///
/// A referenced stylesheet that LOADS but does not COMPILE is part of
/// that chain's NULLs, NOT a half-compiled style the C runs. xsltproc.c:842-848
/// (the embedded branch) indeed has no `cur->errors` check, unlike :850-861, but
/// the check is UNREACHABLE there: `xsltParseStylesheetFile` (:6801-6805) returns
/// NULL whenever `xsltParseStylesheetDoc` does, and that returns NULL whenever
/// `xsltParseStylesheetUser` reports an error (:6576-6579), which it does for
/// EVERY `style->errors != 0` (:6715-6723). So a broken referenced stylesheet
/// yields NULL here and xsltproc.c:850 compiles the PI-bearing document — the
/// fall-through below. Only libxslt's WARNINGS (a missing `xsl:version`, a
/// non-1.0/1.1 version relaxing an unknown top level, xslt.c:6136-6152 /
/// :6243-6249) leave `errors` at 0, and those stylesheets DO load and run.
fn load_embedded_stylesheet(
    doc: &Document,
    href: &str,
    pi: NodeId,
) -> Option<(Stylesheet, String)> {
    if !crate::parse::parser::uri_reference_is_valid(href) {
        // xslt.c:6958-6961 — `xmlParseURI` answered NULL, so the C raises
        // `xml-stylesheet : href %s is not valid` through the PI node and returns
        // NULL.
        report(&href_not_valid_lines(doc, pi, href));
        return None;
    }
    if let Some(fragment) = href.strip_prefix('#') {
        // xslt.c:6965-7034 — the ID branch. The `#` is the fragment
        // separator xmlParseURI strips (:6975-6978 tests `fragment[0] == '#'`
        // only for the raw parser, which this is not), so the ID is everything
        // after the `#`.
        return load_embedded_stylesheet_from_id(doc, fragment, pi);
    }
    let base = doc.node_base(doc.root());
    let uri = crate::parse::parser::build_uri(href, base.as_deref())?;
    // The loader may have opened the resource under a `--path`
    // candidate; that name is the document's URL (SAX2.c:1007-1009), so the
    // embedded style compiles against it. Without `--path` the two are equal.
    // The road's id is NULL (documents.c:102 hands
    // `xmlLoadExternalEntity(URI, NULL, pctxt)`).
    let Some(crate::parse::parser::Opened { name, bytes, .. }) =
        crate::parse::parser::open_resource(Some(&uri), None, false)
    else {
        // xslt.c:6793-6799 — the loader answered NULL (`xmlLoadExternalEntity`
        // could not open `URI`, documents.c:102-107), so the C raises
        // `xsltParseStylesheetFile : cannot parse %s`.
        //
        // The loader's OWN rows land FIRST (see [`embedded_href_load_failure_lines`]): this load
        // went through the process-wide `xsltprocExternalEntityLoader` (xsltproc.c:127-198), which
        // prints `failed to load external entity "<uri>"` — plus the libxml2 HTTP row in front of
        // it — through the context's warning handler WHILE the load runs. PROBED E-noload-doc /
        // E-noload-style / E-http / E-ftp / E-http-nonet: the judge writes the rows BEFORE the
        // `error` + `cannot parse` pair.
        report(&embedded_href_load_failure_lines(&uri));
        return None;
    };
    let child = match parse_at(&bytes, Some(&name), XSLT_PARSE_OPTIONS) {
        Ok(c) => c,
        // The input loaded but did not PARSE — the same NULL road, so the same
        // line. libxml2's OWN `parser error :` block lands FIRST (its
        // handler runs while the load parses), then the `error` +
        // `xsltParseStylesheetFile : cannot parse %s` pair. A site that is not
        // ported yet carries plain `Error::Xml` and prints no block.
        Err(Error::XmlBlock(_code, block)) => {
            report(&block);
            report(&cannot_parse_lines(&uri));
            return None;
        }
        Err(_) => {
            report(&cannot_parse_lines(&uri));
            return None;
        }
    };
    let style = compile_referenced(child, Some(&name))?;
    // Our own top-level gate (the C has no equivalent — it compiles whatever the
    // referenced document holds); an unsupported top level is an error either way.
    check_supported(&style).ok()?;
    Some((style, uri))
}

/// Compile a stylesheet the `<?xml-stylesheet?>` PI referenced, and
/// print the libxslt diagnostics the C wrote DURING that load. Every arm that
/// records a diagnostic also fails the load today, so the lines only ever appear
/// on the road that returns `None` and falls through to xsltproc.c:850 — exactly
/// where the C writes them. The deeper compile diagnostics (the template-level
/// ones, "and friends") are reported elsewhere.
fn compile_referenced(doc: Document, name: Option<&str>) -> Option<Stylesheet> {
    // The SAME helper the non-embedded road uses, so both roads print
    // the diagnostics wherever they were recorded (empty on a clean load, so no
    // byte changes today — see [`compile_with_report`]).
    let (compiled, lines) = compile_with_report(doc, name);
    report(&lines);
    compiled.ok()
}

/// xslt.c:6969-7034 — the FRAGMENT-ONLY href branch of xsltLoadStylesheetPI. The
/// fragment names an ID declared in the document's DTD (or an `xml:id`); the C
/// takes `xmlGetID(doc, fragment)` (:6975-6978), copies the ID-carrying subtree
/// into a `fake` document that shares the dictionary (:6997-7011, our
/// [`Document::deep_copy_into`]), sets the fake URL to `xmlNodeGetBase(doc,
/// subtree->parent)` (:7013), adds the namespaces in scope of the embedded
/// stylesheet to the new root (:7024-7028) and compiles THAT (:7030). A MISSING
/// id returns NULL (:6979-6981) — the fall-through [`prepare_front`] already has,
/// so `None` here IS the C's NULL.
fn load_embedded_stylesheet_from_id(
    doc: &Document,
    fragment: &str,
    pi: NodeId,
) -> Option<(Stylesheet, String)> {
    // xmlGetID returns the ATTRIBUTE carrying the ID; the C copies its PARENT
    // element (:6996 `subtree = ID->parent`). An unregistered (or empty) fragment
    // is NULL here — the C's `ID == NULL` branch.
    let Some(attr) = doc.get_id(fragment) else {
        // xslt.c:6979-6981 — `xml-stylesheet : no ID %s found`, with
        // `URI->fragment`: the id WITHOUT its `#` (xmlParse3986Fragment is handed
        // the string after the separator, uri.c:861-864 + :265-287), so an EMPTY
        // fragment (`href="#"`) answers `no ID  found` — two spaces.
        report(&no_id_lines(doc, pi, fragment));
        return None;
    };
    let subtree = doc.parent(attr)?;
    let mut fake = Document::new();
    let newtree = doc.deep_copy_into(subtree, &mut fake);
    // fake->URL = xmlNodeGetBase(doc, subtree->parent) (:7013) — the base at the
    // ID element's PARENT, so the stylesheet's own xsl:imports / xml:base resolve
    // against the PI document's location.
    let base = doc.parent(subtree).and_then(|p| doc.node_base(p));
    fake.url = base.clone();
    // xslt.c:7024-7028 — the namespaces in scope of the embedded stylesheet ride
    // onto the new root.
    add_scoped_namespaces(doc, subtree, newtree, &mut fake);
    // xslt.c:7030 compiles the fake document through the same
    // `xsltParseStylesheetDoc`, so its diagnostics land the same way.
    let style = compile_referenced(fake, base.as_deref())?;
    check_supported(&style).ok()?;
    Some((style, base.unwrap_or_default()))
}

/// Print one stderr line per element of `lines`. libxslt raises every
/// one of these through `xsltGenericError` (xsltutils.c:775-782), which writes to
/// stderr in the ORDER the calls happen, so the pair is printed as a unit here.
///
/// `pub(crate)`: the two parse roads that did not wire
/// ([`crate::runtime`]`::TransformContext::load_document` and
/// [`crate::xinclude`]`::Ctxt::parse_resource`) print libxml2's `parser error :`
/// block through this SAME sink, so a block can never drift from the other rows.
pub(crate) fn report(lines: &[String]) {
    for line in lines {
        crate::stderr::line(format_args!("{line}"));
    }
}

/// The pair the TOP-LEVEL method arms raise through
/// `xsltTransformError(ctxt, NULL, (xmlNodePtr) doc, …)`
/// (transform.c:5953-5956 "unsupported method xhtml, using html" and
/// :5979-5982 "unsupported method (%s)"). `xsltTransformError` prints
/// `xsltPrintErrorContext` FIRST (:780) and the message second (:782). The node
/// is the INPUT DOCUMENT, so (:688-692) `file = doc->URL` with NO line and NO
/// name — the `file != NULL` arm (:722-723) — and `type` is `"runtime error"`
/// because a transformation context IS present (:702-703). probe15 M1: the
/// judge answers `runtime error: file <url>` + `xsltApplyStylesheetInternal:
/// unsupported method (bogus)`.
fn method_pair(doc: &Document, msg: &str) -> Vec<String> {
    vec![
        crate::error_context_line("runtime error", doc.url.as_deref(), 0, None),
        msg.to_string(),
    ]
}

/// `xsltPrintErrorContext(NULL, NULL, node)` (xsltutils.c:666-728) — the context
/// line `xsltTransformError` prints BEFORE the message it was handed
/// (xsltutils.c:780). With no transformation context and no stylesheet the `type`
/// stays `"error"` (:677-711), and the PI node supplies file = `node->doc->URL`,
/// line = `xmlGetLineNo(node)` and name = `"xml-stylesheet"` (:688-698), so the
/// first arm fires (:715-717). The weaker arms (:719-727) are what the C answers
/// when the document carries no URL or the node carries no line — `0` is our
/// tree's "no line" for a node the PARSER did not build (tree.rs:118-128).
fn error_context_line(doc_url: Option<&str>, line: u32, name: &str) -> String {
    // `file != NULL` and `name != NULL` are the C's tests (:715-727) — an EMPTY
    // URL is not NULL, so it still prints (with its doubled space). The arms
    // live in `compile::error_context_line` so the compile-time
    // diagnostics share the one implementation; this arm's `type` is `"error"`.
    crate::compile::error_context_line("error", doc_url, line, name)
}

/// The PI's own context line — `child` is the `xml-stylesheet` PI (xslt.c:6960,
/// :6980 both pass it as the node).
fn pi_context_line(doc: &Document, pi: NodeId) -> String {
    let node = doc.get(pi);
    error_context_line(doc.url.as_deref(), node.line, &node.name)
}

/// xslt.c:6958-6961 — the href is not a valid URI reference.
fn href_not_valid_lines(doc: &Document, pi: NodeId, href: &str) -> Vec<String> {
    vec![
        pi_context_line(doc, pi),
        format!("xml-stylesheet : href {href} is not valid"),
    ]
}

/// xslt.c:6979-6981 — the fragment-only href names an id the document does not
/// carry. `fragment` is `URI->fragment`, i.e. WITHOUT the `#`.
fn no_id_lines(doc: &Document, pi: NodeId, fragment: &str) -> Vec<String> {
    vec![
        pi_context_line(doc, pi),
        format!("xml-stylesheet : no ID {fragment} found"),
    ]
}

/// xslt.c:6793-6799 — the referenced stylesheet could not be read or parsed. Here `node`, `ctxt`
/// and `style` are ALL NULL, so `xsltPrintErrorContext` reaches its LAST arm (:726-727) and answers
/// the bare type word `error` — a line of its own before the message.
fn cannot_parse_lines(url: &str) -> Vec<String> {
    vec![
        "error".to_string(),
        format!("xsltParseStylesheetFile : cannot parse {url}"),
    ]
}

/// The FULL stderr block of a failed embedded-PI href load, in the
/// order the C writes it: the loader's rows FIRST, then the `error` +
/// `xsltParseStylesheetFile : cannot parse %s` pair (xslt.c:6793-6799,
/// [`cannot_parse_lines`]).
///
/// The rows are [`crate::runtime::load_failure_lines_no_nonet`]: the load went through the
/// process-wide `xsltprocExternalEntityLoader` (xsltproc.c:127-198), which prints `failed to load
/// external entity "<uri>"` through the context's warning handler WHILE the load runs, and the
/// libxml2 HTTP row (`error : …`) in front of it for an `http://` URI. The road hands the loader
/// `XSLT_PARSE_OPTIONS` (xslt.c:6794 → documents.c:449), which carries NO NONET bit, so the rows
/// never consult `crate::nonet` — under `--nonet` an `http://` href keeps the PLAIN http row
/// (probed E-http-nonet). PROBED E-noload-doc / E-http / E-ftp: the judge writes the rows BEFORE
/// the pair.
fn embedded_href_load_failure_lines(uri: &str) -> Vec<String> {
    let mut lines = crate::runtime::load_failure_lines_no_nonet(uri);
    lines.extend(cannot_parse_lines(uri));
    lines
}

/// xslt.c:7024-7028 — add the namespaces in scope of the embedded stylesheet to
/// the new root. The C walks the ancestors (`subtree = subtree->parent` up to the
/// document node) and `xmlNewNs`s each in-scope declaration onto `newtree`; here
/// we walk the same ancestors and add each declaration the copy does not already
/// have in scope, so a prefix bound deeper in the subtree is not re-declared.
fn add_scoped_namespaces(doc: &Document, subtree: NodeId, newtree: NodeId, fake: &mut Document) {
    let mut cur = doc.parent(subtree);
    while let Some(c) = cur {
        if c == doc.root() {
            break;
        }
        for &ns in doc.namespace_declarations(c) {
            let prefix = doc.get(ns).name.clone();
            if fake.namespace_decl(newtree, &prefix).is_some() {
                continue;
            }
            let href = doc.get(ns).value.clone();
            fake.declare_namespace(newtree, &prefix, href.as_deref());
        }
        cur = doc.parent(c);
    }
}

/// The INPUT-and-output half of the pipeline, over a stylesheet [`prepare`]
/// already compiled. Everything from the input's parse on is
/// unchanged; `style` is the same value every input of one run transforms with.
pub fn run_prepared(
    style: &Stylesheet,
    input: &[u8],
    base_uri_input: &str,
    params: &[Param],
    limits: Limits,
    output_uri: Option<&str>,
) -> Result<SavedOutput, Error> {
    run_prepared_encoded(
        style,
        input,
        base_uri_input,
        params,
        limits,
        output_uri,
        None,
        XSLT_PARSE_OPTIONS,
        Scope::default(),
        // The library road keeps the memset security block: every
        // callback NULL, so every write is allowed and every missing directory
        // is created (transform.c:697 `xsltGetDefaultSecurityPrefs()`).
        &SecurityPrefs::default(),
    )
}

/// [`run_prepared`] with xsltproc's `--encoding` hint (xsltproc.c:611-613,
/// :328-330: `xmlReadFd`/`xmlReadFile` get `encoding` instead of NULL). The hint
/// reaches ONLY the input document — the stylesheet (:818) and every external
/// resource keep the sniff-and-declaration path.
///
/// `opts` is the same `options` global xsltproc.c:328-330 hands to `xmlReadFile`/`xmlReadFd` for
/// every INPUT, i.e. the set `--novalid` / `--nodtdattr` selected at :759-762. The input's OWN
/// DOCTYPE is therefore parsed under the command line's choice (an ATTLIST default disappears under
/// either flag ).
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_prepared_encoded(
    style: &Stylesheet,
    input: &[u8],
    base_uri_input: &str,
    params: &[Param],
    limits: Limits,
    output_uri: Option<&str>,
    encoding: Option<&str>,
    opts: ParseOptions,
    xinclude: Scope,
    sec: &SecurityPrefs,
) -> Result<SavedOutput, Error> {
    let doc = parse_input(input, base_uri_input, opts, encoding)?;
    run_prepared_doc(style, doc, params, limits, output_uri, opts, xinclude, sec)
}

/// The INPUT-parse half of [`run_prepared_encoded`], extracted so the `--debug`
/// dump road ([`run_prepared_encoded_debug`]) shares it.
///
/// libxml2's `parser error :` block belongs to the PARSE, so it is printed HERE (its handler runs
/// while `xmlReadFile` runs) and xsltproc.c:874-878's `unable to parse %s` + 6 follows. PROBED C1.
fn parse_input(
    input: &[u8],
    base_uri_input: &str,
    opts: ParseOptions,
    encoding: Option<&str>,
) -> Result<Document, Error> {
    match crate::parse::parser::parse_at_encoded(input, Some(base_uri_input), opts, encoding) {
        Ok(d) => Ok(d),
        Err(Error::XmlBlock(code, block)) => {
            report(&block);
            Err(Error::InputParse(code))
        }
        Err(e) => Err(Error::InputParse(e.to_string())),
    }
}

/// The `--html` variant of [`run_prepared`]: the INPUT bytes go
/// through the HTML reader instead of the XML reader. xsltproc.c:314-334's
/// `xsltReadFile` picks `htmlReadFile`/`htmlReadFd` when `html` is set (the
/// STYLESHEET stays XML at :818), and a NULL answer there is the loop's
/// `unable to parse %s` + errorno 6 (:874-878) — so the reader's only failure
/// (an encoding libxml2 cannot convert, [`run_prepared_html`]) is wrapped as
/// [`Error::InputParse`], which the CLI reports exactly that way. An HTML
/// parse error NEVER rejects: htmlDoRead (:6945) discards htmlParseDocument's
/// return and hands back `ctxt->myDoc`.
///
/// `encoding` is xsltproc's `--encoding` argument and `road` says
/// which reader the C used (xsltproc.c:328-330): htmlReadFile resolves it
/// through htmlCheckEncoding, htmlReadFd through
/// xmlFindCharEncodingHandler. `None` is the sniff road either way.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_prepared_html(
    style: &Stylesheet,
    input: &[u8],
    params: &[Param],
    limits: Limits,
    output_uri: Option<&str>,
    encoding: Option<&str>,
    road: crate::parse::html::builder::HintRoad,
    file: Option<&str>,
    opts: ParseOptions,
    xinclude: Scope,
    sec: &SecurityPrefs,
) -> Result<SavedOutput, Error> {
    let doc =
        crate::parse::html::builder::html_parse_reporting(input, encoding, road, file, opts.huge)
            .map_err(|e| Error::InputParse(e.to_string()))?;
    // The HTML reader ignores the option bits (its DOCTYPE is skipped
    // as bogus, HTMLparser.c:3563-3571, and its default SAX handler has no
    // externalSubset/attributeDecl, SAX2.c:2803/2811), but the C installs the
    // context options REGARDLESS of the reader (xsltproc.c:379/:448), so the
    // set still governs the `document()` loads made during the run.
    //
    // The HTML road carries `xinclude` too: xsltProcess (:337) runs
    // `xmlXIncludeProcessFlags` on whatever `xsltReadFile` produced. An HTML
    // tree never carries one (its elements have no `ns` binding, so
    // `xmlXIncludeTestNode` answers 0 at xinclude-2.11.9.c:2172), which is
    // exactly what our tree does with an unprefixed element.
    run_prepared_doc(style, doc, params, limits, output_uri, opts, xinclude, sec)
}

/// [`run_prepared_encoded`] for the `--debug` dump road: the
/// INPUT goes through the same parse and the same [`run_front`], but the SAVE
/// half is replaced by the head facts [`DebugResult`] carries — xsltproc.c:411-413
/// runs `xmlDebugDumpDocument(stdout, res)` INSTEAD of `xsltSaveResultToFile`,
/// so no serialization, no meta-charset mutation and no childless
/// early-return happen on this road.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_prepared_encoded_debug(
    style: &Stylesheet,
    input: &[u8],
    base_uri_input: &str,
    params: &[Param],
    limits: Limits,
    output_uri: Option<&str>,
    encoding: Option<&str>,
    opts: ParseOptions,
    xinclude: Scope,
    sec: &SecurityPrefs,
) -> Result<DebugResult, Error> {
    let doc = parse_input(input, base_uri_input, opts, encoding)?;
    run_debug_doc(style, doc, params, limits, output_uri, opts, xinclude, sec)
}

/// [`run_prepared_html`] for the `--debug` dump road: the same
/// split as [`run_prepared_encoded_debug`] on the HTML reader.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_prepared_html_debug(
    style: &Stylesheet,
    input: &[u8],
    params: &[Param],
    limits: Limits,
    output_uri: Option<&str>,
    encoding: Option<&str>,
    road: crate::parse::html::builder::HintRoad,
    file: Option<&str>,
    opts: ParseOptions,
    xinclude: Scope,
    sec: &SecurityPrefs,
) -> Result<DebugResult, Error> {
    let doc =
        crate::parse::html::builder::html_parse_reporting(input, encoding, road, file, opts.huge)?;
    run_debug_doc(style, doc, params, limits, output_uri, opts, xinclude, sec)
}

/// The dump road's tail of [`run_front`]: the head facts
/// [`DebugResult`] carries, computed from the result tree exactly where libxslt
/// computes them in the post-processing (transform.c:6086-6160) and the
/// result-document construction (:5911-5998).
#[allow(clippy::too_many_arguments)]
fn run_debug_doc(
    style: &Stylesheet,
    doc: Document,
    params: &[Param],
    limits: Limits,
    output_uri: Option<&str>,
    opts: ParseOptions,
    xinclude: Scope,
    sec: &SecurityPrefs,
) -> Result<DebugResult, Error> {
    let (result, output) = run_front(style, doc, params, limits, output_uri, opts, xinclude, sec)?;
    // The implicit detection reads the result tree (transform.c:6099-6112); the
    // dump road evaluates it here because the save road's equivalent
    // (`html_root_detected`) runs at the same point in our architecture.
    let implicit_html = output.method.is_none() && html_root_detected(&result);
    // `res->type == XML_HTML_DOCUMENT_NODE`: the explicit html method (built by
    // htmlNewDoc, :5914-5946) or the retype (:6118). "xhtml" also lands here,
    // but its transform always fails (:5953-5958 → res NULL → no dump), so the
    // arm is unreachable on this road — it is written for the record.
    let html = matches!(output.method.as_deref(), Some("html") | Some("xhtml")) || implicit_html;
    // `res->version`: xmlNewDoc(style->version) on every road EXCEPT the
    // explicit html/html-newdoc roads (htmlNewDoc leaves it NULL, :5917/:5959 —
    // no `version=` line); the implicit retype KEEPS the version xmlNewDoc set
    // (the doc was created as XML first, :5986).
    let version = if matches!(output.method.as_deref(), Some("html") | Some("xhtml")) {
        None
    } else {
        Some(style.version.clone())
    };
    // `res->encoding` (:5996-5998) — chain-read, set only when given.
    let encoding = output.encoding.clone();
    let dtd = debug_dtd(&result, &output, implicit_html);
    Ok(DebugResult {
        doc: result,
        html,
        version,
        encoding,
        dtd,
    })
}

/// The DTD child the result document carries — the dump's `DTD(...)` line.
/// One arm per construction site in libxslt:
///
/// * explicit `method="html"`: htmlNewDoc's intSubset (transform.c:5914-5946) —
///   [`html_doctype_ids`], name always "html" (HTMLparser.c:2264).
/// * `method="text"`: `ctxt->type = XSLT_OUTPUT_TEXT`, so NEITHER the xml
///   doctype attach (:6137, gated on type == XML) nor the implicit detection
///   (:6099, gated on method == NULL) can fire — and the serializer never sees
///   a DOCTYPE either.
/// * the implicit retype (method NULL, `<html>` root detected):
///   `xmlCreateIntSubset(res, doctype, ...)` with the ids
///   [`implicit_html_doctype_ids`] and the ROOT'S OWN NAME (:6119-6132 —
///   `root->ns == NULL`, so no QName).
/// * method NULL (no retype) or "xml": the xml doctype attach (:6137-6160) —
///   the SAME ids and name the serializer's DOCTYPE line uses, so
///   [`doctype_name`] answers it (ids set + element root gates included).
fn debug_dtd(result: &Document, output: &OutputSettings, implicit_html: bool) -> Option<DebugDtd> {
    match output.method.as_deref() {
        Some("html") => html_doctype_ids(output).map(|ids| DebugDtd {
            name: String::from("html"),
            public: ids.public,
            system: ids.system,
        }),
        Some("text") => None,
        _ if implicit_html => {
            let root = first_element(result)?;
            let ids = implicit_html_doctype_ids(output)?;
            Some(DebugDtd {
                name: result.get(root).name.clone(),
                public: ids.public,
                system: ids.system,
            })
        }
        _ => {
            let name = crate::serialize::doctype_name(
                result,
                output.doctype_public.as_deref(),
                output.doctype_system.as_deref(),
            )?;
            Some(DebugDtd {
                name,
                public: output.doctype_public.clone(),
                system: output.doctype_system.clone(),
            })
        }
    }
}

/// The first ELEMENT child — libxslt's `xmlDocGetRootElement` (tree.c:2280),
/// which every post-processing site guards on (transform.c:6087).
fn first_element(doc: &Document) -> Option<NodeId> {
    doc.children(doc.root())
        .iter()
        .copied()
        .find(|&c| doc.get(c).kind == NodeKind::Element)
}

/// The FRONT half of the pipeline, shared by the serialize road
/// ([`run_prepared_doc`]) and the `--debug` dump road
/// ([`run_debug_doc`]): the XInclude pass, the method dispatch
/// and the transform — everything up to the RESULT document and the
/// chain-merged output settings. Both roads differ only AFTER this point.
///
/// `opts` is libxslt's `ctxt->parserOptions` (xsltproc.c:379/:448),
/// which ONLY [`runtime::apply_stylesheet_with_opts`]'s context reads: every
/// `document()` load during the run parses under it (documents.c:372).
#[allow(clippy::too_many_arguments)]
fn run_front(
    style: &Stylesheet,
    mut doc: Document,
    params: &[Param],
    limits: Limits,
    output_uri: Option<&str>,
    opts: ParseOptions,
    xinclude: Scope,
    sec: &SecurityPrefs,
) -> Result<(Document, OutputSettings), Error> {
    // xsltproc.c:342-361: `xsltProcess` runs
    // `xmlXIncludeProcessFlags(doc, XSLT_PARSE_OPTIONS)` on the input BETWEEN
    // the read and the transform. The set is the FIXED one, not `opts` —
    // `--novalid` never reaches an included document's DTD. A negative answer
    // sets errorno 6 and RETURNS before the transform: the input is skipped and
    // nothing is written for it, which [`Error::XInclude`] carries to the CLI.
    crate::timing::input_read();
    if xinclude.input {
        crate::timing::xinclude(|| crate::xinclude::process(&mut doc))?;
    }
    crate::timing::transformation_begins();
    // The XSLT_GET_IMPORT chain merge (imports.h:27/40) — every
    // transform/save-time read of an output setting walks the import chain and
    // takes the FIRST style whose field is set (transform.c:5905-5909,
    // xsltutils.c:1588-1590/1660-1661/1751-1889). The declaration version is
    // the exception: `xmlNewDoc(style->version)` (transform.c:5986) reads the
    // principal's own field, so `style.version` stays principal-only below.
    let output = style.effective_output();
    // transform.c:5911-5983: the method dispatch runs BEFORE the transform, so a method outside
    // xml/html/text/xhtml never reaches a single instruction. M1/M4/M5/M6 measured the judge
    // answering **rc 9/11 with NO file at all** while our old post-transform `Err` still ran every
    // `<xt:document>` — the wrong-output class. "xhtml" (:5953-5956) is the ONE arm of the four
    // that LOGS and CARRIES ON: the transform still runs (probe15 M2 — the judge writes `out.xml`)
    // and the run fails at the END, because the pair only flips `ctxt->state` OK→ERROR
    // (xsltutils.c:770-772) and :6171-6175 nulls the result on a state != OK. A plain "xhtml" never
    // reaches here: the compile-time parse warns and leaves method None (probe a) → the XML branch.
    // The method is the CHAIN-read one (transform.c:5905).
    let mut deferred: Option<String> = None;
    match output.method.as_deref() {
        None | Some("xml") | Some("html") | Some("text") => {}
        Some("xhtml") => {
            // sxsltproc's two transform arms print NO text (the engine
            // owns the stderr bytes: libxslt's handler runs at once,
            // xsltutils.c:780-781), so this site writes its own pair.
            let text = "xsltApplyStylesheetInternal: unsupported method xhtml, using html";
            report(&method_pair(&doc, text));
            deferred = Some(text.to_string());
        }
        Some(other) => {
            // As above (:5979-5982), and `goto error` (:6207-6215)
            // returns NULL before the transform, so NOTHING else is logged.
            let text = format!("xsltApplyStylesheetInternal: unsupported method ({other})");
            report(&method_pair(&doc, &text));
            return Err(Error::Runtime(text));
        }
    }
    // The real engine replaces the identity clone. apply_stylesheet strips the input's ignorable
    // whitespace (strip-space /
    // preserve-space) at transform start before running any template.
    // The command-line parameters ride into the transform — libxslt
    // evaluates them at transform.c:6019-6021, BEFORE the stylesheet's own
    // globals (:6026), so a same-key declaration never runs.
    // The SAME `xinclude` flag reaches `ctxt->xinclude`
    // (xsltproc.c:381-382/:450-451), so every `document()` load made DURING the
    // run goes through `xmlXIncludeProcessFlags(doc, ctxt->parserOptions)`.
    let result = runtime::apply_stylesheet_with_opts(
        style,
        &mut doc,
        params,
        limits,
        output_uri,
        opts,
        xinclude.loaded,
        sec,
        // The CLI never carries a result mirror (the seam pays one
        // Option branch per mutation and fires nothing).
        None,
        // Nor a live-context channel — the CLI has no host C
        // callback that could call `xsltApplyOneTemplate` mid-run.
        None,
        // Nor a host-extension hook — the CLI registers no extension
        // module (only a host program via xslt.dll does).
        None,
        // Nor a host-extension lookup hook — `element-available()`
        // answers off the native EXSLT registry alone on the CLI road.
        None,
        // Nor a host-security hook — the CLI's own block (filled from
        // --nowrite/--nomkdir/--writesubtree) answers the two check sites alone.
        None,
        // Nor the host-function hooks — the CLI registers no host
        // XPath function (only a host program via xslt.dll does).
        None,
        None,
        // Nor a host document loader — the CLI's `document()` road
        // loads from files through the engine itself.
        None,
        // Nor an EXSLT registration hook — the CLI answers every EXSLT module:
        // the real xsltproc registers them all via `exsltRegisterAll`, ours links
        // no exslt.dll, so the engine's own tables answer, everything on.
        None,
    )?;
    // :5953's arm only raised the STATE, so the walk finished and the run fails
    // HERE — after everything the walk logged, exactly like :6171-6175.
    if let Some(text) = deferred {
        return Err(Error::Runtime(text));
    }
    Ok((result, output))
}

/// Everything from the transform on: the two input readers differ ONLY in how
/// they produce `doc`. The FRONT half is [`run_front`]; this is the
/// SAVE half the `--debug` road skips entirely.
#[allow(clippy::too_many_arguments)]
fn run_prepared_doc(
    style: &Stylesheet,
    doc: Document,
    params: &[Param],
    limits: Limits,
    output_uri: Option<&str>,
    opts: ParseOptions,
    xinclude: Scope,
    sec: &SecurityPrefs,
) -> Result<SavedOutput, Error> {
    let (mut result, output) =
        run_front(style, doc, params, limits, output_uri, opts, xinclude, sec)?;
    // xsltSaveResultTo (xsltutils.c:1573): an EMPTY result writes ZERO bytes —
    // no declaration, before any method handling (probes l/Y/P). The
    // methodURI check (:1578) comes after it: a prefixed method (method set
    // WITH a URI — method can no longer be "xhtml" here, the transform-time
    // arm above failed that) errors "unknown output method" and writes
    // NOTHING; the oracle reports that -1 as an empty success (probes c/d/L).
    //
    // The SAME childless tree also makes
    // `xsltSaveResultToFilename` return BEFORE opening the buffer
    // (xsltutils.c:1748-1749), so the CLI's `-o` file is never created. The one
    // exception is the html branch's result document, which carries a DTD child
    // even when the transform produced nothing ([`html_dtd_child`]).
    if result.children(result.root()).is_empty() {
        // Then the buffer has started its encoder, which writes a byte order mark (xmlIO.c:2390).
        let opens_target = html_dtd_child(&output);
        let encoding = output.encoding.as_deref().filter(|_| opens_target);
        return Ok(SavedOutput {
            bytes: transcode_output(b"", encoding),
            opens_target,
        });
    }
    // The methodURI check reads the PRINCIPAL's own field directly
    // (xsltutils.c:1578 — NOT a chain read), so an import-only prefixed method
    // does not trip it; the chain method (above) decides the branch.
    if style.output.method_uri.is_some() {
        // The buffer is ALREADY open at this point (xsltutils.c:1759/1761) and
        // the save's -1 is DISCARDED at :1765 — the file exists, EMPTY (probe `extfile-empty`).
        // Only the childless shape above closes it.
        return Ok(SavedOutput {
            bytes: Vec::new(),
            opens_target: true,
        });
    }
    // The save-time method arms (xsltutils.c:1595/1607/1616) live in
    // [`save_result`] — ONE dispatch shared with the C ABI's save road
    // (crates/safexslt-capi/src/save.rs), so the CLI and the DLL
    // can never drift apart. The two gates above stay HERE: they answer
    // differently per caller (the CLI tracks `opens_target`, the C ABI tracks
    // the out-string / the FILE), so only the dispatch is shared.
    let bytes = save_result(&mut result, &output, &style.version, None);
    Ok(SavedOutput {
        bytes,
        opens_target: true,
    })
}

/// The SAVE-time method dispatch (xsltutils.c:1592-1724) and serialization of an
/// arena result — ONE road shared by the CLI ([`run_prepared_doc`]) and the C
/// ABI's save (crates/safexslt-capi/src/save.rs), so the two can
/// never drift apart.
///
/// `version` is the declaration version — the PRINCIPAL's own field
/// (transform.c:5986 `xmlNewDoc(style->version)`, NOT a chain read; probe H9:
/// an imported version="1.1" still prints "1.0"). The method/encoding/indent/
/// standalone/omit/doctype ids in `output` are the CHAIN-read values the caller
/// already merged.
///
/// The caller handles the two gates that precede the dispatch: an EMPTY result
/// writes zero bytes (xsltutils.c:1573-1576), and a prefixed method (`methodURI`
/// set while the method is not "xhtml") errors "unknown output method" and
/// writes NOTHING (xsltutils.c:1578-1584 — the oracle reports that -1 as an
/// empty success, probes c/d/L).
pub fn save_result(
    result: &mut Document,
    output: &OutputSettings,
    version: &str,
    host: Option<HostDocument>,
) -> Vec<u8> {
    // Every save entry point that writes through an ENCODER-backed buffer
    // (xsltSaveResultToFile/ToFilename/ToFd/ToString — xsltutils.c:1782-1801 and
    // :1878-1889 — and the CLI) converts the serializer's UTF-8 with
    // `transcode_output` (verified == libxml2's encoder behaviour). The
    // buffer form `xsltSaveResultTo` hands the serializer's bytes to the CALLER's
    // own buffer UNTRANSCODED — libxslt's `xmlNodeDumpOutput` writes the tree's
    // UTF-8 and `xmlOutputBufferWrite` transcodes only when the buffer carries an
    // encoder — so it calls [`save_result_serialized`] instead.
    let bytes = save_result_serialized(result, output, version, host);
    transcode_output(&bytes, output.encoding.as_deref())
}

/// The method dispatch and serialization WITHOUT the buffer-level transcoding — [`save_result`]'s
/// body minus the final `transcode_output`, returning
/// the serializer's UTF-8 bytes. The C ABI's buffer form (`xsltSaveResultTo`,
/// crates/safexslt-capi/src/save.rs) writes these into the caller's buffer, which
/// transcodes when it carries an encoder (so pre-transcoding here would double it).
pub fn save_result_serialized(
    result: &mut Document,
    output: &OutputSettings,
    version: &str,
    host: Option<HostDocument>,
) -> Vec<u8> {
    // The save-time method arms (xsltutils.c:1595/1607/1616). The method/encoding are the
    // chain-read values
    // (xsltutils.c:1588-1589).
    if output.method.as_deref() == Some("text") {
        let bytes = serialize_text(result);
        return bytes;
    }
    // xsltutils.c:1607-1615 — the "xhtml" arm: the meta charset,
    // then the HTML dump with `htmlDocContentDumpOutput` (HTMLtree.c:1174-1178 —
    // `htmlNodeDumpInternal(..., 1)`, so format is ALWAYS 1 here, indent be
    // damned; the doc comment even calls that "typically undesired"). The CLI
    // never reaches this arm — run_front defers "xhtml" to an error before the
    // transform (:1097-1101) — but a host calling the C ABI's save directly can,
    // and the arm is a faithful port for it. The doctype ids are the explicit-html
    // approximation (transform.c:5956 builds htmlNewDoc from the same two ids).
    if output.method.as_deref() == Some("xhtml") {
        html_set_meta_encoding(result, output.encoding.as_deref().unwrap_or("UTF-8"));
        let bytes = serialize_html(
            result,
            &HtmlSaveOptions {
                doctype: match host {
                    Some(host) => host.subset,
                    None => html_doctype_ids(output),
                },
                format: true,
            },
        );
        return bytes;
    }
    // Implicit output-method detection (transform.c:6096-6134). With NO
    // `xsl:output/@method`, a no-namespace `<html>`/`<HTML>` root that is the
    // first SIGNIFICANT child of the result makes the save path run the HTML
    // serializer (xsltutils.c:1592-1593: method NULL + an HTML document node →
    // "html"). libxslt runs the detection at transform time (post-processing),
    // but it only reads the result tree, so evaluating it here is equivalent —
    // and it must run BEFORE html_set_meta_encoding mutates the tree.
    // For a host the type of its document decides, and it names the method then.
    let implicit_html = output.method.is_none() && host.is_none() && html_root_detected(result);
    if output.method.as_deref() == Some("html") || implicit_html {
        // (xsltutils.c:1595-1606): the meta charset is set on the
        // RESULT tree first (the encoding, or "UTF-8" when absent; "html" is
        // refused inside htmlSetMetaEncoding), then the html dump runs with
        // format = (indent == -1 ? 1 : indent) — the html branch indents by
        // DEFAULT, unlike the XML branch (probe C1: indent="no" is flat, the
        // default and "yes" both format). The DOCTYPE ids come from the
        // transform-time htmlNewDoc computation (transform.c:5914-5946) for the
        // explicit method, or the implicit xmlCreateIntSubset computation
        // (transform.c:6119-6133) — they differ only when the version is not
        // in xsltHTMLVersions (see [`implicit_html_doctype_ids`]).
        // The meta charset, the doctype ids and the format all read
        // the CHAIN-merged settings (xsltutils.c:1589/1590 + transform.c:
        // 5906-5908 for the ids).
        html_set_meta_encoding(result, output.encoding.as_deref().unwrap_or("UTF-8"));
        let bytes = serialize_html(
            result,
            &HtmlSaveOptions {
                doctype: match host {
                    Some(host) => host.subset,
                    None if implicit_html => {
                        implicit_html_doctype_ids(output).map(|dtd| named_after_root(dtd, result))
                    }
                    None => html_doctype_ids(output),
                },
                format: output.indent != Some(false),
            },
        );
        return bytes;
    }
    serialize_document(
        result,
        &SaveOptions {
            // The declaration version is the PRINCIPAL's own field
            // (transform.c:5986 `xmlNewDoc(style->version)` — NOT a chain read;
            // probe H9: an imported version="1.1" still prints "1.0").
            version: version.to_string(),
            // Everything else is chain-read: encoding
            // (xsltutils.c:1589/1671-1673), standalone (:1661), omit (:1660),
            // indent (:1590 → :1711/1717/1709), the doctype ids (transform.c:
            // 6138-6139).
            encoding: match &host {
                // xsltutils.c:1671-1677: looked up for the declaration only.
                Some(host) if output.omit_xml_declaration != Some(true) => {
                    output.encoding.clone().or_else(|| host.encoding.clone())
                }
                _ => output.encoding.clone(),
            },
            standalone: output.standalone,
            omit_xml_declaration: output.omit_xml_declaration.unwrap_or(false),
            // xsltutils.c:1711/1717: the trailing and comment-sibling newlines
            // are gated on `indent` — the default -1 and "yes" are truthy,
            // "no" is not.
            emit_newlines: output.indent.unwrap_or(true),
            // xsltutils.c:1709: the dump format is `(indent == 1)` — ONLY an
            // explicit indent="yes" indents; the default -1 stays
            // flat.
            indent_format: output.indent == Some(true),
            // transform.c:6137-6160 attaches the DTD node to the result
            // document when the output type is XML and either id is set; the
            // serializer dumps it between the declaration and the first child.
            doctype_public: output.doctype_public.clone(),
            doctype_system: output.doctype_system.clone(),
            host,
        },
    )
}

/// Whether the html branch's result document carries a
/// DTD child even when the transform produced NOTHING.
///
/// transform.c:5914-5946 builds the result with `htmlNewDoc`, and
/// `htmlNewDocNoDtD` links an intSubset DTD node into `doc->children` whenever
/// either id is non-NULL (HTMLparser.c:2256-2265) — so `result->children != NULL`
/// and `xsltSaveResultToFilename` OPENS the file (xsltutils.c:1748). The C then
/// writes NOTHING into it: `xsltSaveResultTo`'s DTD-only arm (:1573-1576) returns
/// 0 before the dump. Only `version == NULL` WITH no doctype id unlinks the DTD
/// (transform.c:5919-5934 — `xmlUnlinkNode` + `xmlFreeDtd`), which is the one
/// html shape that leaves no file behind.
///
/// A version that is NOT in [`HTML_VERSIONS`] still counts: `xsltGetHTMLIDs`
/// leaves the ids NULL and `htmlNewDoc(NULL, NULL)` answers with the DEFAULT
/// HTML 4.0 Transitional DTD (HTMLparser.c:2279-2286) — the opposite of
/// [`doc_elem_html_doctype`], which uses `htmlNewDocNoDtD`.
fn html_dtd_child(output: &OutputSettings) -> bool {
    // The transform-time dispatch (:5911-5946) tests the LOCAL part with
    // `xmlStrEqual`, so a bound prefix ("p:html", "xml:html") lands in the html
    // branch too — its methodURI refusal comes later, at save time (:1578).
    if output.method.as_deref() != Some("html") {
        return false;
    }
    output.doctype_public.is_some() || output.doctype_system.is_some() || output.version.is_some()
}

/// The name in the doctype of a document that `htmlNewDoc` made (HTMLparser.c:2260).
const HTML_DTD_NAME: &str = "html";

/// xsltHTMLVersions (transform.c:5593-5612), looked up case-insensitively
/// (xmlStrcasecmp, :5631). Shared by the explicit (`html_doctype_ids`) and the
/// implicit (`implicit_html_doctype_ids`) html doctype computations.
const HTML_VERSIONS: &[(&str, Option<&str>, Option<&str>)] = &[
    ("5", None, Some("about:legacy-compat")),
    (
        "4.01frame",
        Some("-//W3C//DTD HTML 4.01 Frameset//EN"),
        Some("http://www.w3.org/TR/1999/REC-html401-19991224/frameset.dtd"),
    ),
    (
        "4.01strict",
        Some("-//W3C//DTD HTML 4.01//EN"),
        Some("http://www.w3.org/TR/1999/REC-html401-19991224/strict.dtd"),
    ),
    (
        "4.01trans",
        Some("-//W3C//DTD HTML 4.01 Transitional//EN"),
        Some("http://www.w3.org/TR/1999/REC-html401-19991224/loose.dtd"),
    ),
    (
        "4.01",
        Some("-//W3C//DTD HTML 4.01 Transitional//EN"),
        Some("http://www.w3.org/TR/1999/REC-html401-19991224/loose.dtd"),
    ),
    (
        "4.0strict",
        Some("-//W3C//DTD HTML 4.01//EN"),
        Some("http://www.w3.org/TR/html4/strict.dtd"),
    ),
    (
        "4.0trans",
        Some("-//W3C//DTD HTML 4.01 Transitional//EN"),
        Some("http://www.w3.org/TR/html4/loose.dtd"),
    ),
    (
        "4.0frame",
        Some("-//W3C//DTD HTML 4.01 Frameset//EN"),
        Some("http://www.w3.org/TR/html4/frameset.dtd"),
    ),
    (
        "4.0",
        Some("-//W3C//DTD HTML 4.01 Transitional//EN"),
        Some("http://www.w3.org/TR/html4/loose.dtd"),
    ),
    ("3.2", Some("-//W3C//DTD HTML 3.2//EN"), None),
];

/// The DOCTYPE ids for the html save path — the transform-time `htmlNewDoc` computation
/// (transform.c:5914-5946):
/// - a doctype attribute (either id SET — an empty string counts) wins:
///   `htmlNewDoc(doctypeSystem, doctypePublic)`.
/// - otherwise `version == NULL` → `htmlNewDoc(NULL, NULL)` and then the DTD
///   is UNLINKED (:5919-5934) → NO doctype (probe A1: no `xsl:output/@version`
///   at all).
/// - otherwise `xsltGetHTMLIDs(version)` (:5593-5641, case-insensitive
///   table) → those ids.
/// - not found → the pointers stay NULL → `htmlNewDoc(NULL, NULL)` → the
///   default HTML 4.0 Transitional doctype (HTMLparser.c:2511-2515; probe
///   A6/A7/A16).
///
/// The `version` here is the RAW `xsl:output/@version` ([`OutputSettings::
/// version`]), NOT the declaration version that defaults to "1.0" — an
/// imported `xsl:output` would feed this through the import chain.
pub fn html_doctype_ids(settings: &OutputSettings) -> Option<HtmlDoctype> {
    html_doctype_inner(settings, true)
}

/// The IMPLICIT path's doctype (transform.c:6119-6133) — the same rule as [`html_doctype_ids`]
/// EXCEPT the not-found case: `xsltGetHTMLIDs` leaves the ids NULL → `xmlCreateIntSubset` is never
/// called → NO doctype (probes D2/D3: version="bogus"/"" emit none — unlike the
/// explicit path's default). The DTD name is the name of the root element, which the caller
/// fills in.
pub fn implicit_html_doctype_ids(settings: &OutputSettings) -> Option<HtmlDoctype> {
    html_doctype_inner(settings, false)
}

fn html_doctype_inner(
    settings: &OutputSettings,
    default_on_not_found: bool,
) -> Option<HtmlDoctype> {
    if settings.doctype_public.is_some() || settings.doctype_system.is_some() {
        return Some(HtmlDoctype {
            name: String::from(HTML_DTD_NAME),
            public: settings.doctype_public.clone(),
            system: settings.doctype_system.clone(),
        });
    }
    let version = settings.version.as_deref()?;
    for &(v, public, system) in HTML_VERSIONS {
        if v.eq_ignore_ascii_case(version) {
            return Some(HtmlDoctype {
                name: String::from(HTML_DTD_NAME),
                public: public.map(String::from),
                system: system.map(String::from),
            });
        }
    }
    if default_on_not_found {
        // Not found → htmlNewDoc(NULL, NULL) → the default.
        Some(HtmlDoctype {
            name: String::from(HTML_DTD_NAME),
            public: Some("-//W3C//DTD HTML 4.0 Transitional//EN".to_string()),
            system: Some("http://www.w3.org/TR/REC-html40/loose.dtd".to_string()),
        })
    } else {
        // transform.c:6124-6131: the ids stay NULL → no intSubset → no doctype.
        None
    }
}

/// The DOCTYPE ids for a `xsl:document` html output.
/// The explicit-method path (transform.c:3686-3697) and the implicit
/// auto-detection path (:3778-3792) compute the SAME ids, so one helper serves
/// both. `version` is the RAW `@version` of the document element (NULL when
/// absent — NOT the "1.0" declaration default of [`SaveOptions::version`]).
/// Unlike the main pipeline's [`html_doctype_ids`], a version that is NOT in
/// [`HTML_VERSIONS`] yields NO doctype: the C calls `htmlNewDocNoDtD`, which
/// never creates a default DTD (HTMLparser.c:2256-2265 — the intSubset exists
/// only when an id is non-NULL), and an absent version also yields none.
pub(crate) fn doc_elem_html_doctype(
    version: Option<&str>,
    public: Option<&str>,
    system: Option<&str>,
) -> Option<HtmlDoctype> {
    // transform.c:3688/3778 — a doctype attribute (either id SET, an empty
    // string counts) wins and is written verbatim.
    if public.is_some() || system.is_some() {
        return Some(HtmlDoctype {
            name: String::from(HTML_DTD_NAME),
            public: public.map(String::from),
            system: system.map(String::from),
        });
    }
    // transform.c:3691/3783 — else only a NON-NULL version is looked up.
    let version = version?;
    for &(v, public_id, system_id) in HTML_VERSIONS {
        if v.eq_ignore_ascii_case(version) {
            return Some(HtmlDoctype {
                name: String::from(HTML_DTD_NAME),
                public: public_id.map(String::from),
                system: system_id.map(String::from),
            });
        }
    }
    // Not found → xsltGetHTMLIDs leaves the ids NULL → htmlNewDocNoDtD(NULL,
    // NULL) → no intSubset → no doctype (the main pipeline's default differs —
    // see [`html_doctype_inner`]).
    None
}

/// The doctype of a result that is HTML because of its root element (transform.c:6119-6133): it has the name of that
/// element, which can be `HTML`.
pub(crate) fn named_after_root(dtd: HtmlDoctype, result: &Document) -> HtmlDoctype {
    match first_element(result) {
        Some(root) => HtmlDoctype {
            name: result.get(root).name.clone(),
            ..dtd
        },
        None => dtd,
    }
}

/// The implicit output-method detection (transform.c:6099-6112) — the root of the result must be
/// `<html>`/`<HTML>` (case-insensitive) with NO namespace binding, and be the first SIGNIFICANT
/// child of the result document. The walk skips comments, PIs and BLANK text; any element or
/// non-blank text before the root keeps the XML branch. A CDATA node is neither XML_TEXT_NODE nor
/// XML_ELEMENT_NODE, so it is skipped like a comment (:6106-6109). Probes G1-G16 + P1-P6:
/// - `<html>`/`<HTML>` → html (G1/G2); a default-ns declaration binds and keeps
///   the XML branch (G3); a prefixed-only declaration does NOT bind (G4); an
///   EMPTY default ns (xmlns="") does not bind either (G5/C4).
/// - a non-blank text node or another element before the root → XML branch
///   (P2/P3); blank text, comments and PIs → still html (G10-G12/P6).
///
/// `pub` (was `pub(crate)`) for the capi's apply road — this code runs the SAME
/// detection over the arena result the DLL copy-OUTs, so the CLI and the host
/// cannot drift (like [`crate::tree::Document::dtd_attr_default`]).
pub fn html_root_detected(doc: &Document) -> bool {
    let root = doc
        .children(doc.root())
        .iter()
        .copied()
        .find(|&c| doc.get(c).kind == NodeKind::Element);
    let Some(root) = root else {
        return false;
    };
    let n = doc.get(root);
    // root->ns == NULL: no namespace binding. A default-ns declaration — even
    // an EMPTY one (xmlns="") — binds the element and keeps the XML branch
    // (G3/G5); an undefined prefix stores the full QName, so the name check
    // below rejects it too.
    if n.ns.is_some() || !n.name.eq_ignore_ascii_case("html") {
        return false;
    }
    for &child in doc.children(doc.root()) {
        if child == root {
            return true;
        }
        let c = doc.get(child);
        if c.kind == NodeKind::Element {
            return false;
        }
        if c.kind == NodeKind::Text && !c.cdata && !is_blank(c.value.as_deref().unwrap_or("")) {
            return false;
        }
    }
    false
}

/// Reject every top-level element the engine does not process yet. libxslt
/// would PROCESS these (import/include load another stylesheet, key registers
/// a key table, strip-space/preserve-space strip whitespace, …); the engine
/// has not reached them, so silently
/// ignoring one would produce WRONG output. Erroring (exit 6) is the faithful
/// fallback: the run fails, exactly as an unimplemented instruction does.
///
/// The kinds that PASS are the ones the engine fully handles: `Template`
/// (registration + matching), `Output` (this code reads every compile-time
/// attribute — method dispatch and the declaration settings are wired),
/// `Variable`/`Param` (global evaluation), `AttributeSet` (compiled
/// and resolved at engine start; a bad name rejects the run there),
/// `StripSpace`/`PreserveSpace` (compiled into `space_rules` and applied
/// to the input tree at transform start), `Key` (compiled into
/// `style.keys` and the tables built on the first `key()` access),
/// `DecimalFormat` (compiled into `style.decimal_formats`; only
/// `format-number()` reads the table), and `Foreign` (libxslt ignores
/// an unclaimed foreign top-level element, xslt.c:6199-6213 — no extension
/// module is registered, so ignoring it is faithful).
fn check_supported(style: &Stylesheet) -> Result<(), Error> {
    for &(kind, _) in &style.top_level {
        match kind {
            TopLevelKind::Template
            // The spine entry an INCLUDED literal-result root
            // contributes (its implicit `match="/"` template, registered at the
            // include's position) — the engine matches and runs it
            // like any other template, so it is fully handled.
            | TopLevelKind::LiteralResultTemplate
            | TopLevelKind::Output
            | TopLevelKind::Variable
            | TopLevelKind::Param
            | TopLevelKind::AttributeSet
            | TopLevelKind::StripSpace
            | TopLevelKind::PreserveSpace
            | TopLevelKind::Key
            // `xsl:decimal-format` is compiled into `style.decimal_formats`
            // at compile time; the element itself is inert (only `format-number()`
            // reads the table).
            | TopLevelKind::DecimalFormat
            // Imports are LOADED and COMPILED at compile time (their own errors already failed the
            // run).
            | TopLevelKind::Import
            // Includes are loaded and their templates/variables/keys
            // folded INTO the principal at compile time (merge_includes_into_principal);
            // the element itself is inert once folded.
            | TopLevelKind::Include
            // `xsl:namespace-alias` is compiled into `style.ns_aliases`
            // / `style.default_alias` and the literal-result rebinding; the
            // element itself is inert once the aliases are registered.
            | TopLevelKind::NamespaceAlias
            // Every TopLevelKind variant is handled now, so the match is
            // exhaustive — a NEW kind is a compile error here, not a silent
            // "not implemented" at run time.
            | TopLevelKind::Foreign
            // An unknown `xsl:` element that SURVIVED compile is one
            // libxslt relaxed with a warning (a non-1.0/1.1 `forwards_compatible`
            // version, xslt.c:6246) — the fatal ones were already rejected in
            // `compile_inner`. Inert here, like `Foreign`.
            | TopLevelKind::Unknown => {}
        }
    }
    // An imported stylesheet is compiled by its own front-end run, but
    // a top-level element the engine does not process inside an imported module
    // must still ERROR rather than be silently ignored (wrong output) — the
    // check recurses into the chain (document order; the precedence order is
    // irrelevant here, every module is checked).
    for imp in &style.imports {
        check_supported(imp)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
