//! `xsl:output` (xslt.c, `xsltParseStylesheetOutput`).

use super::*;

/// The body of `xsltParseStylesheetOutput` (xslt.c:1212-1396) minus
/// the `@version` read (already [`stylesheet_version`]). Walks the top-level
/// `xsl:output` elements in document order. Compile errors (`style->errors++`)
/// are FATAL — xsltParseStylesheetUser (xslt.c:6715) returns -1 on any error.
/// Probe-confirmed: invalid standalone/indent/omit values are fatal (D/F/H),
/// an unresolvable method prefix is fatal (M), element or non-blank-text
/// children of `xsl:output` are fatal (N/O) while blank text and comments are
/// fine after preprocessing (n/o).
///
/// Every `xsltTransformError` arm below RECORDS its libxslt pair in `diags` and the walk CONTINUES
/// after each one — `style->errors` is only READ at the END of `xsltParseStylesheetProcess`
/// (xslt.c:6715), so a stylesheet with several bad arms prints ALL pairs (p2: standalone+indent in
/// ONE element and a bad omit in the NEXT; p12: warning + error + cdata + content in ONE element;
/// p13/p14: the walk also continues past an unresolvable method prefix and past a content error).
/// The FIRST `Error` is kept and returned at the END, like the template-registration loop; our
/// `Error` texts are a known difference where they are not the C's.
pub(super) fn parse_output_settings(
    doc: &Document,
    top_level: &[(TopLevelKind, NodeId)],
    diags: &mut Vec<CompileDiag>,
) -> Result<OutputSettings, Error> {
    let mut out = OutputSettings::default();
    let mut first_err: Option<Error> = None;
    for &(k, n) in top_level {
        if k != TopLevelKind::Output {
            continue;
        }
        // xslt.c:1205-1210: version — plain, last wins, NULL when never
        // present (the declaration default "1.0" lives on Stylesheet::version;
        // the html doctype path reads the RAW value).
        if let Some(v) = plain_attr(doc, n, "version") {
            out.version = Some(v.to_string());
        }
        // xslt.c:1212: encoding — plain, last wins.
        if let Some(v) = plain_attr(doc, n, "encoding") {
            out.encoding = Some(v.to_string());
        }
        // xslt.c:1222-1254: the PRESENCE of @method resets method and
        // methodURI first, then resolves the value (probe p: a bogus method
        // followed by a valid one — the valid one wins; probe L: p:html →
        // (html, urn:p)).
        if let Some(value) = plain_attr(doc, n, "method") {
            out.method = None;
            out.method_uri = None;
            match resolve_method(doc, n, value, diags) {
                Ok((method, uri)) => {
                    out.method = method;
                    out.method_uri = uri;
                }
                // The UNRESOLVABLE-prefix arm (:1243-1244) is a bare
                // `errors++` with NO message — the line a user sees comes
                // from xsltGetQNameURI's xsltGenericError (xsltutils.c:886-
                // 888, probed p11: `z:xml : no namespace bound to prefix z`,
                // no context line), which this code now RECORDS inside
                // `resolve_method`. The walk CONTINUES (p13: the standalone pair
                // still prints behind it).
                Err(e) => {
                    if first_err.is_none() {
                        first_err = Some(e);
                    }
                }
            }
        }
        // xslt.c:1256-1268: doctype-system / doctype-public — plain, last wins.
        if let Some(v) = plain_attr(doc, n, "doctype-system") {
            out.doctype_system = Some(v.to_string());
        }
        if let Some(v) = plain_attr(doc, n, "doctype-public") {
            out.doctype_public = Some(v.to_string());
        }
        // xslt.c:1270-1311: standalone / indent / omit-xml-declaration — only
        // "yes"/"no"; anything else is errors++ (FATAL; probes D/F/H).
        // Each arm RECORDS its pair (:1277/:1291/:1305 — the
        // message IS our wording, probed p2: `invalid value for standalone:
        // maybe`) and CONTINUES: two bad values in ONE element print TWO
        // pairs, and a bad value in a LATER element prints its pair too (p2's
        // second xsl:output, line 4).
        if let Some(v) = plain_attr(doc, n, "standalone") {
            match yes_no("standalone", v) {
                Ok(b) => out.standalone = Some(b),
                Err(m) => {
                    diags.push(diag_at(doc, n, m.clone()));
                    if first_err.is_none() {
                        first_err = Some(Error::Stylesheet(m));
                    }
                }
            }
        }
        if let Some(v) = plain_attr(doc, n, "indent") {
            match yes_no("indent", v) {
                Ok(b) => out.indent = Some(b),
                Err(m) => {
                    diags.push(diag_at(doc, n, m.clone()));
                    if first_err.is_none() {
                        first_err = Some(Error::Stylesheet(m));
                    }
                }
            }
        }
        if let Some(v) = plain_attr(doc, n, "omit-xml-declaration") {
            match yes_no("omit-xml-declaration", v) {
                Ok(b) => out.omit_xml_declaration = Some(b),
                Err(m) => {
                    diags.push(diag_at(doc, n, m.clone()));
                    if first_err.is_none() {
                        first_err = Some(Error::Stylesheet(m));
                    }
                }
            }
        }
        // xslt.c:1313-1386: cdata-section-elements — accumulates across
        // elements, first-wins on the exact (name, URI) pair.
        if let Some(v) = plain_attr(doc, n, "cdata-section-elements") {
            // xslt.c:1313-1317: the attribute's PRESENCE
            // creates the hash even when the value is empty (the token loop
            // then keys nothing).
            out.cdata_present = true;
            if let Err(e) = parse_cdata_section(doc, n, v, &mut out.cdata_section, diags) {
                if first_err.is_none() {
                    first_err = Some(e);
                }
            }
        }
        // xslt.c:1388-1393: media-type — plain, last wins.
        if let Some(v) = plain_attr(doc, n, "media-type") {
            out.media_type = Some(v.to_string());
        }
        // xslt.c:1394-1396: after preprocessing removed comments/PIs and blank
        // text, ANY remaining child (element or non-blank text) is fatal
        // (xsltParseContentError, xslt.c:119 — errors++). The
        // CHILD carries the pair (probed p9/p10: `element foo` / `element
        // text`), and the walk CONTINUES with the next element (p14).
        if let Some(child) = doc.children(n).first() {
            diags.push(content_error_diag(doc, *child));
            if first_err.is_none() {
                first_err = Some(content_error(doc, *child));
            }
        }
    }
    match first_err {
        Some(e) => Err(e),
        None => Ok(out),
    }
}

/// The yes/no attributes (xslt.c:1270-1311): only "yes"/"no" are valid —
/// anything else is `style->errors++` (FATAL; probes D/F/H). The arm RECORDS its pair through this
/// SAME wording — the C's message IS
/// the string we already raised (probed p2: `invalid value for standalone:
/// maybe`), so the message is returned as a String and the caller builds both
/// the [`CompileDiag`] and the `Error::Stylesheet` from it (the z3b-1 lesson:
/// structural, not a coincidence).
pub(super) fn yes_no(attr: &str, value: &str) -> Result<bool, String> {
    match value {
        "yes" => Ok(true),
        "no" => Ok(false),
        _ => Err(format!("invalid value for {attr}: {value}")),
    }
}

/// The method WARNING arm (xslt.c:1244-1249): the pair through the OUTPUT element and
/// `style->warnings++` — the load SUCCEEDS and `style->method` stays NULL. The message carries the
/// RAW attribute value: all four paths that reach it return from `xsltGetQNameURI` BEFORE the name
/// is cut (xsltutils.c:846 empty, :858 leading ':', :866 unprefixed, :874-876 "xml:" with nothing
/// after it) : `xhtml`, `` (an EMPTY value prints the message with its trailing space), `:x`,
/// `xml:`.
pub(super) fn method_warning(
    doc: &Document,
    node: NodeId,
    value: &str,
    diags: &mut Vec<CompileDiag>,
) {
    diags.push(diag_warning_at(
        doc,
        node,
        format!("invalid value for method: {value}"),
    ));
}

/// `xsltGetQNameURI` (xsltutils.c:836-896) + the method dispatch of
/// xslt.c:1236-1253, returning (`style->method`, `style->methodURI`).
///
/// * An UNRESOLVABLE prefix is FATAL — `xmlSearchNs` fails → `*name = NULL` →
///   prop == NULL → errors++ (probe M: z:xml). The arm records
///   NOTHING — its line is xsltGetQNameURI's xsltGenericError
///   (xsltutils.c:886-888).
/// * The empty value, a leading ':', "xml:" with nothing after it, and any
///   unknown UNPREFIXED name leave the URI NULL → the C checks the value
///   against xml/html/text and WARNINGS otherwise (method stays None):
///   probe a (plain xhtml → None), V ("" → None), W ("xml:" → None).
///   Each warning path RECORDS its pair ([`method_warning`]).
/// * "xml:" is magical → the XML namespace with the rest as the local name
///   (probe e: xml:foo → (foo, XML_NS) → transform-time "unsupported method").
/// * Any other resolvable prefix → (local, href) — probe f: "p:" → ("",
///   urn:p) because the local part may be empty once the prefix resolves.
pub(super) fn resolve_method(
    doc: &Document,
    node: NodeId,
    value: &str,
    diags: &mut Vec<CompileDiag>,
) -> Result<(Option<String>, Option<String>), Error> {
    // xsltutils.c:846: an empty value → NULL URI, name unchanged — the
    // warning arm prints the EMPTY value (:1245-1246).
    if value.is_empty() {
        method_warning(doc, node, value, diags);
        return Ok((None, None));
    }
    // xsltutils.c:858: a leading ':' → NULL URI, name unchanged ("nasty but
    // valid") — the warning path, NOT fatal (probed p4: `:x`).
    if value.starts_with(':') {
        method_warning(doc, node, value, diags);
        return Ok((None, None));
    }
    let idx = match value.find(':') {
        None => {
            // Unprefixed: only xml/html/text are accepted (xslt.c:1240-1242);
            // anything else warns (method stays None, probed p1: `xhtml`).
            return Ok(match value {
                "xml" | "html" | "text" => (Some(value.to_string()), None),
                _ => {
                    method_warning(doc, node, value, diags);
                    (None, None)
                }
            });
        }
        Some(i) => i,
    };
    let prefix = &value[..idx];
    let local = &value[idx + 1..];
    // xsltutils.c:874-881: "xml:" is magical → XML_XML_NAMESPACE. A "xml:"
    // with an empty local returns NULL URI → the warning path.
    if prefix == "xml" {
        if local.is_empty() {
            method_warning(doc, node, value, diags);
            return Ok((None, None));
        }
        return Ok((Some(local.to_string()), Some(XML_NS.to_string())));
    }
    // xsltutils.c:884-895: xmlSearchNs in scope at the xsl:output element.
    match doc.resolve_namespace(node, prefix) {
        Some(href) => Ok((Some(local.to_string()), Some(href.to_string()))),
        // xslt.c:1236 resolves `@method` through `xsltGetQNameURI`, whose arm is the BARE
        // `xsltGenericError` line (xsltutils.c:886-888 : `z:xml : no namespace bound to prefix z`,
        // and NOTHING else). The rejection text is the SAME string, so the CLI's trailing line
        // cannot drift from the recorded one.
        None => {
            let line = unbound_prefix_line(value, prefix, QNameSite::Plain);
            diags.push(diag_line_at(doc, node, line.clone()));
            Err(Error::Stylesheet(line))
        }
    }
}

/// `cdata-section-elements` (xslt.c:1313-1386): split on blanks (IS_BLANK =
/// space/tab/LF/CR), each token must be a valid QName (`xmlValidateQName` —
/// probe Q: "bogus::x" is fatal) and resolve (`xsltGetQNameURI` — probe Q2:
/// an unresolvable prefix is fatal); unprefixed tokens fall back to the
/// default namespace in scope at the element (xslt.c:1372-1376, bug 339570).
/// Entries are added FIRST-WINS on the exact (name, URI) pair — the same name
/// under a different URI is a separate entry (`xmlHashAddEntry2` →
/// `xmlHashUpdateInternal` with update=0, hash.c:415: an existing key is
/// returned unchanged). A leading ':' token is unreachable: `xmlValidateQName`
/// rejects an empty prefix first.
///
/// The two error arms RECORD their pairs and the token loop CONTINUES — :1340-1344 "Attribute
/// 'cdata-section-elements': The value '%s' is not a valid QName." and :1357-1359 "Attribute
/// 'cdata-section-elements': Not a valid QName." for a token whose prefix is UNBOUND
/// (xsltGetQNameURI nulls it). Probed p6 ("a::b c::d" prints BOTH pairs), p7/p8 ("a::b zz:q good":
/// the invalid pair, then the generic unbound-prefix line, then the "Not a valid QName." pair — the
/// valid "good" still lands). The unbound-prefix arm's generic line (xsltutils.c:886-888) records
/// NOTHING here — the caller does that. The FIRST `Error` is returned at the END; its text IS the
/// C's message (structural, the z3b-1 lesson).
pub(super) fn parse_cdata_section(
    doc: &Document,
    node: NodeId,
    value: &str,
    entries: &mut Vec<(String, Option<String>)>,
    diags: &mut Vec<CompileDiag>,
) -> Result<(), Error> {
    let mut first_err: Option<Error> = None;
    for token in value.split([' ', '\t', '\n', '\r']) {
        if token.is_empty() {
            continue;
        }
        if !validate_qname(token) {
            // xslt.c:1338-1345 — the pair AND errors++; the loop CONTINUES.
            let m = format!(
                "Attribute 'cdata-section-elements': The value '{token}' is not a valid QName."
            );
            diags.push(diag_at(doc, node, m.clone()));
            if first_err.is_none() {
                first_err = Some(Error::Stylesheet(m));
            }
            continue;
        }
        let resolved: Option<(String, Option<String>)> = match token.find(':') {
            None => {
                // Unprefixed: the default-namespace fallback (xslt.c:1372-
                // 1376 — xmlSearchNs with NULL); None when no default ns is
                // in scope, which hashes the (name, NULL) pair.
                Some((
                    token.to_string(),
                    doc.resolve_namespace(node, "").map(str::to_string),
                ))
            }
            Some(idx) => {
                let prefix = &token[..idx];
                let local = &token[idx + 1..];
                if prefix == "xml" {
                    // The magical prefix (xsltutils.c:874-881); an empty
                    // local is unreachable ("xml:" fails xmlValidateQName).
                    Some((local.to_string(), Some(XML_NS.to_string())))
                } else {
                    doc.resolve_namespace(node, prefix)
                        .map(|href| (local.to_string(), Some(href.to_string())))
                }
            }
        };
        match resolved {
            Some((local, uri)) => {
                if !entries.contains(&(local.clone(), uri.clone())) {
                    entries.push((local, uri));
                }
            }
            // xslt.c:1352-1360 — xsltGetQNameURI nulled the token (an UNBOUND
            // prefix): the pair AND errors++; the loop CONTINUES (p8).
            None => {
                // xslt.c:1351 goes through `xsltGetQNameURI`, so its BARE line lands in the sink
                // FIRST (xsltutils.c:886-888 : `zz:q : no namespace bound to prefix zz` ahead of
                // the pair). Same path as the pair behind it, so the stable sort keeps the C's
                // order.
                if let Some(idx) = token.find(':') {
                    diags.push(diag_line_at(
                        doc,
                        node,
                        unbound_prefix_line(token, &token[..idx], QNameSite::Plain),
                    ));
                }
                let m = "Attribute 'cdata-section-elements': Not a valid QName.".to_string();
                diags.push(diag_at(doc, node, m.clone()));
                if first_err.is_none() {
                    first_err = Some(Error::Stylesheet(m));
                }
            }
        }
    }
    match first_err {
        Some(e) => Err(e),
        None => Ok(()),
    }
}
