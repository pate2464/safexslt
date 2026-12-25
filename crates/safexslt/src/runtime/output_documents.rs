//! `xsl:document`, `exsl:document` and the other elements that write a file of their own (transform.c, `xsltDocumentElem`).

use super::*;
use crate::serialize::HtmlDoctype;

/// The `style->method` a document element's @method resolves to
/// (`xsltGetQNameURI`, xsltutils.c:837-893 +
/// transform.c:3547-3564).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum DocElemMethod {
    /// The C's NULL — an absent value, or a PREFIXED one whose prefix is NOT
    /// bound (transform.c:3550-3552). Serializes as XML and lets the html
    /// auto-detection fire (:3762-3766).
    Null,
    Xml,
    Html,
    Text,
    /// A PREFIXED value whose prefix IS bound: the local part becomes `style->method` and
    /// `style->methodURI` the namespace, and the save refuses a methodURI (xsltutils.c:1578-1584
    /// "unknown output method") — but `xsltSaveResultToFilename` DISCARDS that `-1` (:1766) after
    /// `xmlOutputBufferCreateFilename` already created the file, so the run SUCCEEDS with an EMPTY
    /// file (probed round 2). `xml` records `ctxt->type` for the content run (:3684-3739), which
    /// the C still derives from the local part. `html` records whether the local part is "html" —
    /// :3686 compares the LOCAL part only, so the result document is built by
    /// `htmlNewDoc`/`htmlNewDocNoDtD` exactly like the unprefixed method and can carry a DTD child
    /// (probed: `p:html` + doctype-system + empty content → a 0-byte file; `p:text` +
    /// doctype-system → none).
    Refused {
        xml: bool,
        html: bool,
    },
    /// The "xhtml" local part of a BOUND prefix (`p:xhtml`, `xml:xhtml`). transform.c:3702-3710
    /// LOGS "unsupported method xhtml" and does NOT `goto error`: `ctxt->type = XSLT_OUTPUT_HTML`
    /// and `htmlNewDocNoDtD(doctypeSystem, doctypePublic)`, so the content runs and the save takes
    /// the XHTML arm (xsltutils.c:1607-1615 — `htmlDocContentDumpOutput`, format 1 ALWAYS, with NO
    /// `indent == -1 → 1` normalisation like :1602-1603). The methodURI refusal (:1578-1584)
    /// EXEMPTS `method == "xhtml"`, so the file IS written. The run still fails, at
    /// transform.c:6173 — probed: `p:xhtml` over `<p>x</p>` → rc 1 and `<p>x</p>\n`; the same
    /// content with doctype-system → rc 1 and `<!DOCTYPE html SYSTEM "s.dtd">\n<p>x</p>\n`; empty
    /// content → rc 1 and NO file; empty content with doctype-system → rc 1 and a 0-byte file;
    /// version="5" → NO doctype (:3706 never calls `xsltGetHTMLIDs`).
    Xhtml,
    /// The LOCAL part of a BOUND prefix that is neither xml/html/text/xhtml
    /// (`p:bar`). transform.c:3722-3726 LOGS "unsupported
    /// method (%s)" and `goto error` (:3850-3863, a plain return), so the
    /// element writes NOTHING (no content run at :3745, no save) and the WALK
    /// GOES ON: probe14 B1/B2/F1 show the judge answering rc 9 with the LATER
    /// element's file on disk. The state was raised OK→ERROR by the log
    /// (xsltutils.c:770-772), so transform.c:6173 still fails the run at the end.
    Unsupported,
}

impl<'a> TransformContext<'a> {
    /// The @method arm of `xsltDocumentElem`
    /// (transform.c:3536-3564) with `xsltGetQNameURI` (xsltutils.c:837-893).
    /// The value is split at its FIRST ':' and the prefix is looked up in the
    /// stylesheet tree, so the C's `style->method` / `style->methodURI` are:
    /// * no ':' → the value itself, when it is xml/html/text; anything else is
    ///   "invalid value for method" (:3556-3561) — a WARNING, so `on_log` records
    ///   the pair and `style->method` stays NULL (:3544) → XML (control flow ported);
    /// * a leading ':' or an EMPTY value → `xsltGetQNameURI` returns without
    ///   touching `*name` (:846-859), so the value stands and lands in the same
    ///   invalid-value arm (":xml", "xml:" and "" all log the same way);
    /// * "xml:…" → the XML namespace is assumed WITHOUT a lookup (:871-879) and
    ///   the local part stands, so a methodURI is set anyway;
    /// * any other prefix → `xmlSearchNs`: an UNBOUND one NULLs the value
    ///   (:884-891) and the inert `style->errors++` leaves `style->method` NULL
    ///   → XML and SUCCESS; a BOUND one keeps the local part AND sets the
    ///   methodURI, which the save refuses — EXCEPT the local part "xhtml",
    ///   which the save's check (:1578-1584) exempts.
    ///
    /// NOTHING here raises. `on_log` writes the pair of the arm that fires AT THE @method READ
    /// (:3556-3561, "invalid value for method"); the dispatch's own two pairs (:3702-3710
    /// "unsupported method xhtml", :3722-3726 "unsupported method (%s)") go into `dispatch`
    /// instead, because the dispatch runs LATER — after every other attribute read (probe14 J1 pins
    /// that order). The `goto error` arm's element writes NO file, but the log only flips the state
    /// and the WALK goes ON, so a later `<xt:document>` still writes its file (probe14 B1/B2/F1).
    /// An UNPREFIXED "xhtml" never reaches :3702 at all: :3556-3561 refuses it (it is not
    /// xml/html/text), `style->method` stays NULL and the element serializes as XML (probed:
    /// `method="xhtml"` + `<p>x</p>` → `<?xml version="1.0"?>\n<p>x</p>\n`, rc 1).
    pub(super) fn resolve_doc_elem_method(
        &self,
        inst: NodeId,
        raw: &str,
        on_log: &dyn Fn(&str),
        dispatch: &mut Option<String>,
    ) -> DocElemMethod {
        // An EMPTY value returns early with `*name` untouched (:846-847) and a
        // leading ':' too (:858-859); neither is xml/html/text, so both take the
        // invalid-value arm — which only WARNs and keeps going.
        if raw.is_empty() || raw.starts_with(':') {
            on_log(&format!("invalid value for method: {raw}"));
            return DocElemMethod::Null;
        }
        let (prefix, local) = match raw.split_once(':') {
            Some(pair) => pair,
            // An unprefixed value: `style->method` is the value itself and the
            // methodURI stays NULL, so the save serializes what it knows.
            None => {
                return match raw {
                    "xml" => DocElemMethod::Xml,
                    "html" => DocElemMethod::Html,
                    "text" => DocElemMethod::Text,
                    other => {
                        on_log(&format!("invalid value for method: {other}"));
                        DocElemMethod::Null
                    }
                };
            }
        };
        if prefix == "xml" {
            // :874-876 — "xml:" with nothing after it returns NULL and leaves
            // the value standing, so the invalid-value arm takes it.
            if local.is_empty() {
                on_log(&format!("invalid value for method: {raw}"));
                return DocElemMethod::Null;
            }
            return bound_local(local, dispatch);
        }
        if !self.ns_prefix_bound(inst, prefix) {
            // The prefix is not bound → `*name = NULL` (:888) → transform.c:3550 bumps the inert
            // `style->errors++` and method stays NULL → XML. `xsltGetQNameURI` (:884-888) writes
            // the BARE generic-error line FIRST (transform.c:3549), and `style->errors++`
            // (:3550-3551) has NO message of its own, rc 0 with that one line on stderr.
            bare_generic_line(&unbound_prefix_line(raw, prefix, QNameSite::Plain));
            return DocElemMethod::Null;
        }
        // A BOUND prefix: the local part becomes `style->method` and the
        // methodURI the namespace.
        bound_local(local, dispatch)
    }

    /// `xsltDocumentElem` (transform.c:3366-3863): `saxon:output`, `xalan:write`, `xt:document`, `exsl:document` and
    /// `xsl:document`. The content becomes a document of its own, which goes to a file.
    ///
    /// Most errors only put the run into the error state. The stylesheet goes on, so that later elements still write
    /// their files, and the run fails at its end (transform.c:6171-6175).
    pub(super) fn document_elem(&self, context_node: NodeId, inst: NodeId) -> Result<(), Error> {
        let doc = &self.style.doc;
        let element = doc.get(inst);
        let url = self.document_url(context_node, inst, &element.name)?;
        let place = crate::error_context_line(
            "runtime error",
            doc.url.as_deref(),
            element.line,
            Some(&element.name),
        );
        let log = |message: &str| {
            let mut failures = self.doc_failures.borrow_mut();
            failures.note_logged_pair(message, Some(place.clone()));
        };
        let Some(url) = url else {
            log("xsltDocumentElem: href/URI-Reference not found");
            return Ok(());
        };
        let base = self.output_file.borrow().clone();
        let Some(filename) = compute_filename_with_base(&url, base.as_deref()) else {
            log(&format!(
                "xsltDocumentElem: URL computation failed for {url}"
            ));
            return Ok(());
        };
        if !self.may_write_document(&filename, &place) {
            return Ok(());
        }
        let Some(format) = self.document_format(inst, &log)? else {
            return Ok(());
        };
        let (id, outcome) = self.document_content(context_node, inst, &filename, &format);
        let (bytes, has_children) = {
            let mut fragments = self.fragments.borrow_mut();
            let result = &mut fragments[(id - 1) as usize];
            let has_children = !result.children(result.root()).is_empty();
            (format.serialize(result, has_children), has_children)
        };
        self.reclaim_fragment(id);
        let refused = matches!(format.method, DocElemMethod::Refused { .. });
        if refused && has_children {
            bare_generic_line("xsltSaveResultTo : unknown output method");
        }
        // An empty result makes no file (xsltutils.c:1748), but opening one to append to it does (transform.c:3829).
        if format.append || has_children || format.has_dtd_child() {
            // The file is there by the time the conversion fails.
            let text = bytes.as_deref().unwrap_or_default();
            self.write_output_file(&filename, text, format.append, &place);
            if bytes.is_none() {
                log(&format!("xsltDocumentElem: unable to save to {filename}"));
            }
        }
        // What the content wrote before it failed is saved all the same: transform.c:3745 ignores the failure.
        outcome
    }

    /// The name of the file as the element gives it (transform.c:3394-3457). A name without braces is known when the
    /// stylesheet is compiled; `xalan:write` has none of those (preproc.c:577-590).
    fn document_url(
        &self,
        context_node: NodeId,
        inst: NodeId,
        element: &str,
    ) -> Result<Option<String>, Error> {
        use crate::extensions::{XSLT_SAXON_NAMESPACE, XSLT_XALAN_NAMESPACE};
        let (fixed, namespace, names): (_, _, &[&str]) = match element {
            "output" => (Some("file"), Some(XSLT_SAXON_NAMESPACE), &["file", "href"]),
            "write" => (None, Some(XSLT_XALAN_NAMESPACE), &["file", "href"]),
            "document" => (Some("href"), None, &["href"]),
            _ => return Ok(None),
        };
        if let Some(name) = fixed.and_then(|name| static_filename(&self.style.doc, inst, name)) {
            return Ok(Some(name));
        }
        // The value of @select is an expression whose value is the name (transform.c:3419-3438).
        if element == "write"
            && let Some(select) = self.eval_attr_template(inst, "select", namespace)?
            && let Some(url) = self.eval_select_url(context_node, &select)?
        {
            return Ok(Some(url));
        }
        for name in names {
            let url = self.eval_attr_template(inst, name, namespace)?;
            if url.is_some() {
                return Ok(url);
            }
        }
        Ok(None)
    }

    /// Ask the security preferences about a file, which also makes its missing directories, even when no file follows
    /// (transform.c:3487-3501). A refusal is reported, a directory that cannot be made is not.
    fn may_write_document(&self, filename: &str, place: &str) -> bool {
        use crate::parse::parser::{SecSlot, check_write_ctx_asked};
        // The preferences of a host program replace ours.
        let ask = match &self.sec_hook {
            Some(hook) => SecAsk::Host(hook),
            None => SecAsk::Engine(&self.sec),
        };
        if ask.run(SecSlot::AnyBlock, "").is_none() {
            return true;
        }
        let answer = check_write_ctx_asked(ask, filename, Some(place));
        if answer == 0 {
            let mut failures = self.doc_failures.borrow_mut();
            failures.note_write_denied(filename, Some(place.to_owned()));
        }
        answer > 0
    }

    /// Read the attributes that say how to write the file (transform.c:3509-3727, 3814-3824), in the order in which
    /// libxslt reads them and reports what is wrong with them. The stylesheet's `xsl:output` has no say here.
    /// None for a method that libxslt doesn't know: the element then does nothing.
    fn document_format(
        &self,
        inst: NodeId,
        log: &dyn Fn(&str),
    ) -> Result<Option<DocumentFormat>, Error> {
        let read = |name| self.eval_attr_template(inst, name, None);
        let yes_or_no = |name| {
            Ok::<_, Error>(match read(name)?.as_deref() {
                None => None,
                Some("yes") => Some(true),
                Some("no") => Some(false),
                Some(other) => {
                    log(&format!("invalid value for {name}: {other}"));
                    None
                }
            })
        };
        let mut save = SaveOptions::default();
        let version = read("version")?;
        if let Some(version) = &version {
            save.version = version.clone();
        }
        save.encoding = read("encoding")?;
        // What is wrong with the method itself is reported after the other attributes.
        let mut late = None;
        let method = match read("method")? {
            Some(raw) => self.resolve_doc_elem_method(inst, &raw, log, &mut late),
            None => DocElemMethod::Null,
        };
        save.standalone = yes_or_no("standalone")?;
        // Without the attribute the lines end as with "yes", but nothing is indented (xsltutils.c:1709-1717).
        let indent = yes_or_no("indent")?;
        save.indent_format = indent == Some(true);
        save.emit_newlines = indent != Some(false);
        save.omit_xml_declaration = yes_or_no("omit-xml-declaration")? == Some(true);
        save.doctype_system = read("doctype-system")?;
        save.doctype_public = read("doctype-public")?;
        // libxslt puts these names where nothing reads them (transform.c:3660-3676). Only the messages are left.
        if let Some(names) = read("cdata-section-elements")? {
            for line in cdata_unbound_lines(&names, |prefix| self.ns_prefix_bound(inst, prefix)) {
                bare_generic_line(&line);
            }
        }
        if let Some(message) = late {
            log(&message);
        }
        if method == DocElemMethod::Unsupported {
            return Ok(None);
        }
        // Any other value of @append brings the declaration back, whatever omit-xml-declaration says.
        let append = read("append")?.map(|value| value == "true" || value == "yes");
        if let Some(append) = append {
            save.omit_xml_declaration = append;
        }
        Ok(Some(DocumentFormat {
            method,
            version,
            save,
            append: append == Some(true),
        }))
    }

    /// Run the element's content into a new document (transform.c:3728-3745) and answer its number. The caller gives
    /// the document back with `reclaim_fragment`.
    fn document_content(
        &self,
        context_node: NodeId,
        inst: NodeId,
        filename: &str,
        format: &DocumentFormat,
    ) -> (DocId, Result<(), Error>) {
        let id = self.acquire_fragment_doc();
        let swap = |finish: bool| {
            let mut fragments = self.fragments.borrow_mut();
            let mut output = self.output.borrow_mut();
            if finish {
                output.finish_mirror();
            }
            std::mem::swap(&mut *output, &mut fragments[(id - 1) as usize]);
        };
        swap(false);
        let insert = self.insert.replace(NodeRef::new(id, 0));
        // Names inside are relative to this file (transform.c:3503-3507).
        let output_file = self.output_file.replace(Some(filename.to_owned()));
        let output_xml = self.output_xml.replace(format.method.is_xml());
        let children = self.style.doc.children(inst).to_vec();
        let outcome = self.apply_sequence_constructor(context_node, &children, None);
        self.output_xml.set(output_xml);
        self.output_file.replace(output_file);
        self.insert.set(insert);
        swap(true);
        (id, outcome)
    }
}

/// How an element that writes a file wants it written.
struct DocumentFormat {
    method: DocElemMethod,
    /// The version as it was given: only a given one selects an HTML doctype.
    version: Option<String>,
    save: SaveOptions,
    append: bool,
}

impl DocumentFormat {
    /// The bytes of the file (`xsltSaveResultTo`, xsltutils.c:1573-1723).
    /// `None` when they can't be written in the encoding.
    fn serialize(&self, result: &mut Document, has_children: bool) -> Option<Vec<u8>> {
        let xhtml = self.method == DocElemMethod::Xhtml;
        let encoding = self.save.encoding.as_deref();
        let bytes = match self.method {
            // Saving fails for a method with a namespace, but the file is there by then (xsltutils.c:1578-1584).
            DocElemMethod::Refused { .. } => return Some(Vec::new()),
            DocElemMethod::Text => serialize_text(result),
            DocElemMethod::Null if !html_root_detected(result) => {
                serialize_document(result, &self.save)
            }
            DocElemMethod::Xml => serialize_document(result, &self.save),
            // A doctype alone is not written (xsltutils.c:1573-1576).
            _ if !has_children => Vec::new(),
            _ => {
                html_set_meta_encoding(result, encoding.unwrap_or("UTF-8"));
                let mut doctype = self.html_doctype();
                if self.method == DocElemMethod::Null {
                    doctype = doctype.map(|dtd| crate::pipeline::named_after_root(dtd, result));
                }
                let options = HtmlSaveOptions {
                    doctype,
                    // XHTML is always indented (HTMLtree.c:1175-1178).
                    format: self.save.emit_newlines || xhtml,
                };
                serialize_html(result, &options)
            }
        };
        transcode_file(&bytes, encoding)
    }

    /// The doctype of an HTML file. For XHTML libxslt doesn't look at the version (transform.c:3706).
    fn html_doctype(&self) -> Option<HtmlDoctype> {
        let version = self.version.as_deref();
        doc_elem_html_doctype(
            version.filter(|_| self.method != DocElemMethod::Xhtml),
            self.save.doctype_public.as_deref(),
            self.save.doctype_system.as_deref(),
        )
    }

    /// Does the result document start with a DTD node? Then it has a child, and an empty file is made even when there
    /// is no content (transform.c:3686-3710, xsltutils.c:1748).
    fn has_dtd_child(&self) -> bool {
        let html = matches!(
            self.method,
            DocElemMethod::Html | DocElemMethod::Xhtml | DocElemMethod::Refused { html: true, .. }
        );
        html && self.html_doctype().is_some()
    }
}

impl DocElemMethod {
    /// Is the content built as XML, where CDATA sections stay (transform.c:3684-3739)?
    fn is_xml(self) -> bool {
        match self {
            DocElemMethod::Null | DocElemMethod::Xml => true,
            DocElemMethod::Refused { xml, .. } => xml,
            _ => false,
        }
    }
}

impl<'a> TransformContext<'a> {
    /// The file write (transform.c:3826-3848, xsltutils.c:1739-1768). NON-append:
    /// an EMPTY result writes NOTHING — xsltSaveResultToFilename returns 0
    /// before fopen when `result->children == NULL` (:1748-1749; probe 22 round
    /// 1). APPEND: fopen "ab" CREATES the file even for empty content
    /// (:3829-3835; probes 20 round 1, 3 round 3 — we keep that). An open/write
    /// failure → ret -1 → "unable to save to %s" (:3839-3842):
    /// a LOGGED entry the element RETURNs from, so the walk CONTINUES (probe5
    /// shape g: a later element still writes its file) and the run fails at the
    /// END under the ERROR state the log raised (transform.c:6171-6175, rc 9; a
    /// prior STOPPED keeps rc 10). No road in here unwinds.
    /// Write the serialized result to `filename`. The CALLER decides whether a
    /// file is created at all: xsltSaveResultToFilename (xsltutils.c:1748-1749)
    /// returns BEFORE opening the buffer when the result has NO children, so a
    /// non-append save with an empty result tree writes nothing; an append save
    /// opens "ab" (which CREATES the file) regardless. Here the file is created
    /// and `bytes` written verbatim — even an EMPTY `bytes` produces an empty
    /// file (method="text" over a non-empty tree with no text nodes).
    ///
    /// The NON-append open translates a `file:`-scheme
    /// name back to a path first (`xsltSaveResultToFilename` →
    /// `xmlOutputBufferCreateFilename` → `xmlFdOpen` → `xmlConvertUriToPath`,
    /// xmlIO.c:681-716). The APPEND branch does NOT: transform.c:3826-3830 calls
    /// `fopen(filename, "ab")` on the raw string, so a URI is opened as the
    /// literal name there. The error text keeps the UNTRANSLATED name (:3841).
    ///
    /// The NON-append open prints to STDOUT when the name
    /// is libxml2's dash (`xmlFileOpenW`'s `strcmp`, xmlIO-2.11.9.c:889-892) and
    /// creates NO file; the APPEND branch keeps the raw `fopen` and does create
    /// one named "-". The CALLER's childless gate (xsltutils.c:1748-1749) runs
    /// first, so an empty result prints nothing either way.
    ///
    /// The NON-append open is a TWO-CANDIDATE loop — the
    /// URI-unescaped name first, the raw name only as a fallback
    /// (xmlIO-2.11.9.c:2638-2650 + :2696-2727). The dash is tested on whichever
    /// candidate is opened, so `href="%2D"` still prints (2b-8) and `href="%252D"`
    /// writes a file named "%2D".
    ///
    /// The FAILURE road's message carries libxml2's own I/O error
    /// lines FIRST — each failed open attempt answers `I/O error : <text>`
    /// through libxml2's global handler (`xmlFileOpenW` → `xmlIOErr(0, path)`,
    /// 2.11.9 xmlIO.c:920) at the moment of the attempt, BEFORE
    /// `xsltTransformError` prints the `runtime error:` context line and its own
    /// text (transform.c:3839-3842 + xsltutils.c:780). One line per FAILED
    /// attempt — a candidate that opens needs none — and `errctx` (the caller's
    /// context line for the CURRENT instruction) sits between them and the
    /// message. The APPEND branch's `fopen` (:3828) is the CRT's, NOT libxml2's:
    /// no I/O line there, but the prefix still rides.
    ///
    /// The line is raised AT THE ATTEMPT, not carried down to the final error — libxml2's handler
    /// prints it the moment `xmlFileOpenW` fails, so a run that RECOVERS on the raw name still
    /// answers the failed attempt's line (probed: `href="a%3Cb.xml"` → rc 0, the file `a%3Cb.xml`
    /// written, and ONE `I/O error : Invalid argument` on stderr). The stderr BYTES of the failure
    /// road are the same either way (the lines precede the prefix + message), so only the recovery
    /// shape changes.
    ///
    /// An http-matched candidate answers NO line — the HTTP
    /// handler takes its name and the memory buffer always opens, so the open
    /// never fails and raises nothing; the failure is the PUT at buffer CLOSE,
    /// silent at errno 0 (z2-x's rule, applied here per candidate NAME).
    pub(super) fn write_output_file(
        &self,
        filename: &str,
        bytes: &[u8],
        append: bool,
        errctx: &str,
    ) {
        use std::io::Write;
        // transform.c:3839-3842: a failed save is a LOGGED entry (xsltTransformError prints the
        // context line first, xsltutils.c:780) and then falls to the `error:` label (:3850-3863) —
        // the element RETURNS and the walk CONTINUES (probed shape g: a later <xt:document href>
        // still writes its file). The state flips OK→ERROR (xsltutils.c:770-772), so
        // transform.c:6171-6175 nulls the result at the END and the run fails THERE (rc 9); a prior
        // STOPPED keeps rc 10. The pair rides the log, so it prints at record time beside every
        // earlier entry.
        let fail = || {
            self.doc_failures.borrow_mut().note_logged_pair(
                &format!("xsltDocumentElem: unable to save to {filename}"),
                Some(errctx.to_string()),
            );
        };
        if crate::api::collect_document(filename, bytes, append) {
            return;
        }
        if append {
            // transform.c:3826-3835 — `fopen(filename, "ab")` on the RAW name:
            // `xmlOutputDefaultOpen` is NEVER reached, so this branch has NO dash rule. Probed:
            // `href="-" append="yes"` leaves a file named "-" holding the bytes on BOTH sides. The
            // CRT's `fopen` never reaches libxml2's handler, so this branch has NO I/O error line;
            // the prefix still rides. A failed open is `ret = -1` (:3830-3831) and a failed write
            // is xsltSaveResultToFile's < 0 (:3833): both answer :3839-3842 — log the pair, then
            // RETURN (the walk continues).
            let opened = std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(filename);
            let mut f = match opened {
                Ok(f) => f,
                Err(_) => {
                    fail();
                    return;
                }
            };
            if f.write_all(bytes).is_err() {
                fail();
            }
            return;
        }
        if let Some(writer) = crate::parse::parser::result_writer() {
            if !writer(filename, bytes) {
                fail();
            }
            return;
        }
        // The NON-append save goes through
        // `xsltSaveResultToFilename` → `xmlOutputBufferCreateFilename`
        // (xsltutils.c:1759/1761), and `xmlOutputDefaultOpen` (xmlIO.c:1264-1272)
        // `dup`s STDOUT_FILENO for exactly "-": the extra result is PRINTED and
        // NO file is created. Probed: `href="-"` + `<p>x</p>` → stdout
        // `<?xml version="1.0"?>\n<p>x</p>\n` FOLLOWED BY the main result, and
        // `href="%2D"` behaves the same (the unescape at xmlIO.c:1657-1666).
        // The same open serves the CLI's `-o`.
        //
        // The write FLUSHES: `xmlOutputBufferClose` (xsltutils.c:1766) flushes before it closes the
        // descriptor, and the descriptor is a `dup` of stdout, so every byte leaves the process —
        // Rust's stdout is a LINE writer, so a result with no trailing newline would otherwise stay
        // buffered. A failing write is `ret < 0` at transform.c: 3839 → "unable to save to %s", the
        // same error as a failed open. The open tries the UNESCAPED name FIRST and falls back to
        // the raw one. `__xmlOutputBufferCreateFilename` (2.11.9 xmlIO.c:2638-2650, `xmlIO.c`)
        // parses the name and URI-unescapes it when the scheme is NULL or exactly "file"
        // ([`output_unescaped_name`]), opens THAT, and only when that open FAILS retries the raw
        // URI (:2696-2727, "If this failed try with a non-escaped URI this may be a strange
        // filename"). So `href="a b"` — which reaches xmlBuildURI as the escaped "a%20b" — lands on
        // disk as "a b" (probed), while `href="a%3Cb"` cannot open "a<b" on Windows and keeps the
        // escaped "a%3Cb".
        let unescaped = crate::parse::parser::output_unescaped_name(filename);
        let candidates: [Option<&str>; 2] = [unescaped.as_deref(), Some(filename)];
        // One line per FAILED attempt, each its OWN errno,
        // raised at the attempt's moment: the unescaped and the raw name can fail
        // differently (an escape that changes the path), so the line belongs to
        // the attempt that failed — not derived from one final error the way the
        // `-o` road's [`crate::ioerr::save_failure_lines`] does. A candidate that
        // OPENS raises none, and a run that recovers on the raw name still prints
        // the failed attempt's line.
        for candidate in candidates.into_iter().flatten() {
            // `xmlFileOpenW`'s `strcmp(filename, "-")` — 2b-8's dash rule, tested
            // on the CANDIDATE: the unescape already happened above, so
            // `href="%2D"` arrives here as "-" and prints to stdout.
            if candidate == "-" {
                // The dup'd descriptor's flush failure is the
                // buffer CLOSE's < 0 (xsltutils.c:1766) → :3839-3842: log, return.
                let mut out = std::io::stdout();
                let failed = out.write_all(bytes).and_then(|_| out.flush()).is_err();
                if failed {
                    fail();
                }
                return;
            }
            // An http name is taken by the HTTP output, which opens a buffer and only fails when
            // it sends that off. Without a host in the name it says so (nanohttp.c:1444-1452).
            if crate::ioerr::is_http_output_name(candidate) {
                let row = super::document_function::http_io_error(candidate);
                if let Some(row @ "Unknown IO error") = row {
                    crate::stderr::line(format_args!("error : {row}"));
                }
                return fail();
            }
            // The path `xmlFileOpenW` computes, NOT `uri_to_path`: 2.11.9 has no
            // `xmlConvertUriToPath`, and its two prefixes keep NO leading slash on Windows, so
            // `href="file:///o.txt"` writes "o.txt".
            let path = crate::parse::parser::output_uri_to_path(candidate);
            match std::fs::File::create(&path) {
                // A failed WRITE is the buffer CLOSE's < 0 →
                // :3839-3842: log the pair, then return (the walk continues).
                Ok(mut f) => {
                    if f.write_all(bytes).is_err() {
                        fail();
                    }
                    return;
                }
                // A failed OPEN is not fatal yet — :2696 retries the raw name. libxml2's handler
                // raises the line HERE, at the attempt (probed: the recovery shape answers rc 0 and
                // still prints the failed attempt's line). The failure road's stderr is unchanged:
                // the line lands before the prefix + message either way (probed: two lines, then
                // the prefix, then the message, rc 9). An http-matched candidate answers NO line:
                // its open never reaches xmlFileOpenW (the HTTP handler's memory buffer always
                // succeeds), and the PUT at buffer CLOSE is silent at errno 0 (probed:
                // own/ioerr-doc-http under `--messages`).
                Err(e) => {
                    if let Some(line) = crate::ioerr::open_failure_line(candidate, &e) {
                        crate::stderr::line(format_args!("{line}"));
                    }
                }
            }
        }
        // Every candidate failed to open: xsltSaveResultToFilename
        // answers -1 (xsltutils.c:1763-1764) → :3839-3842 logs ONCE, then the
        // element returns and the walk continues.
        fail();
    }
}

/// The compile-time STATIC filename (`comp->filename`, preproc.c:574/647 +
/// transform.c:3394): the name-only read of @file (output) / @href (document)
/// — [`name_only_attr`], xmlGetProp semantics (first match, bindings ignored;
/// probes 5/7 round 1). A value containing '{' is an AVT: the C NULLs the
/// static filename and re-reads the attribute dynamically (templates.c:459);
/// the dynamic re-read returns the literal value, so the
/// '{' check keeps the two-path structure faithful and is observationally
/// identical today. `write` never has a static filename (preproc.c:577-590).
pub(super) fn static_filename(doc: &Document, inst: NodeId, attr: &str) -> Option<String> {
    let v = name_only_attr(doc, inst, attr)?;
    if crate::attrvt::is_template(v) {
        None
    } else {
        Some(v.to_string())
    }
}
