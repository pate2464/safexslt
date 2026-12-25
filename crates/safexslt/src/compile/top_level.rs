//! Top-level elements: global variables, keys and decimal formats (xslt.c, `xsltParseStylesheetTop`).

use super::*;
use safexslt_xpath::eval::compiled_op_depth;

/// `xsltParseStylesheetTop` (xslt.c:6116): categorise the root's element
/// children. Preprocessing has already removed comments/PIs and blank
/// text, so they are invisible here; blank text is skipped anyway
/// (`IS_BLANK_NODE`, xslt.c:6178). Error rules reproduced: a non-blank text
/// node is a "misplaced text node" (xslt.c:6182), an element with no namespace
/// binding is rejected (xslt.c:6191), and an `xsl:import` after a non-import is
/// "misplaced" (xslt.c:6215). An unknown `xsl:` element is RECORDED as
/// [`TopLevelKind::Unknown`], NOT rejected here: whether it is fatal depends on
/// `forwards_compatible` AT ITS POSITION (xslt.c:6246), and an included root's
/// non-1.0/1.1 version sets the parent's flag when the include is parsed
/// (xslt.c:6146/6522) — so the decision is made by the position-aware deferred
/// check in [`Stylesheet::compile_inner`] once the includes are loaded.
///
/// Every one of those three rules raises a libxslt diagnostic
/// (`style->errors++` → the load fails) AND the C's loop KEEPS GOING
/// (xslt.c:6188/6196/6218 — `cur = cur->next; continue`), so this records one
/// [`CompileDiag`] per offending child and fails at the END of the walk rather
/// than at the first one. The `Err` itself is unchanged: the load still fails.
/// The top-level categorize walk (xslt.c:6156-6254). It hands back the
/// classified children AND — the rejection its `style->errors++`
/// arms earned, WITHOUT stopping the caller: the C's walk continues to the end
/// and `xsltParseStylesheetUser` (xslt.c:6715-6723) reads `style->errors` only
/// once, so every later pass still runs and still records its own lines.
pub(super) fn categorize_top_level(
    doc: &Document,
    root: NodeId,
    diags: &mut Vec<CompileDiag>,
) -> (Vec<(TopLevelKind, NodeId)>, Option<Error>) {
    let mut out = Vec::new();
    // libxslt processes `xsl:import` in a first loop that stops at the first
    // non-import; a later import is misplaced.
    let mut seen_non_import = false;
    // xslt.c:6187/6195/6218 — `style->errors++` on every one of the three rules.
    let mut fatal = false;
    for &c in doc.children(root) {
        match doc.get(c).kind {
            NodeKind::Text => {
                if !is_blank(doc.get(c).value.as_deref().unwrap_or("")) {
                    // xslt.c:6182-6189 — `misplaced text node: '%s'` with the node's RAW content
                    // (probed: the newlines and indentation around the text are part of it).
                    // libxml2 names a text node "text"; our tree leaves the name empty
                    // (tree.rs:68).
                    diags.push(diag_at(
                        doc,
                        c,
                        format!(
                            "misplaced text node: '{}'",
                            doc.get(c).value.as_deref().unwrap_or("")
                        ),
                    ));
                    fatal = true;
                    // The first loop (xslt.c:6156-6170) stops at the first NON-import, and a text
                    // node is one — so a later import is misplaced (probed with the null-namespace
                    // arm below: the judge answers BOTH lines).
                    seen_non_import = true;
                }
                // blank text: skipped (IS_BLANK_NODE)
            }
            // Comments and PIs are removed by preprocessing — invisible here.
            NodeKind::Comment | NodeKind::Pi => {}
            NodeKind::Element => {
                if doc.get(c).ns.is_none() {
                    // xslt.c:6191-6197 — `Found a top-level element %s with null namespace URI`.
                    // This is the ONE arm that does NOT go through `xsltTransformError`: it calls
                    // `xsltGenericError` directly (:6192), so `context` is false and NO context
                    // line is printed in front of it.
                    diags.push(CompileDiag {
                        file: doc.url.clone(),
                        line: doc.get(c).line,
                        name: doc.get(c).name.clone(),
                        context: false,
                        message: format!(
                            "Found a top-level element {} with null namespace URI",
                            doc.get(c).name
                        ),
                        path: node_path(doc, c),
                        severity: DiagSeverity::Error,
                        imported: false,
                    });
                    fatal = true;
                    // `IS_XSLT_ELEM` is false for it, so the FIRST loop breaks
                    // here (xslt.c:6164-6168) and a later import is misplaced.
                    seen_non_import = true;
                    // The C continues without processing the element (:6196).
                    continue;
                }
                if !is_xslt_elem(doc, c) {
                    // Foreign element: breaks the import run, then is ignored
                    // (no extension top-level module claims it).
                    seen_non_import = true;
                    out.push((TopLevelKind::Foreign, c));
                    continue;
                }
                let name = doc.get(c).name.as_str();
                match TopLevelKind::from_xslt_name(name) {
                    Some(TopLevelKind::Import) => {
                        if seen_non_import {
                            // xslt.c:6215-6218 — the import is ignored, so it is
                            // NOT pushed onto the top level.
                            diags.push(diag_at(
                                doc,
                                c,
                                "xsltParseStylesheetTop: ignoring misplaced import element"
                                    .to_string(),
                            ));
                            fatal = true;
                        } else {
                            out.push((TopLevelKind::Import, c));
                        }
                    }
                    Some(k) => {
                        seen_non_import = true;
                        if k == TopLevelKind::NamespaceAlias {
                            // xslt.c:6243-6244 → xsltNamespaceAlias: the group's warnings print at
                            // the element's position DURING the top-level walk and NEVER fail the
                            // load (no `style->errors++`). Recorded HERE — every document's
                            // categorize walk covers its OWN aliases exactly once, with its OWN
                            // URL: an included document's line carries the include's URL (probed:
                            // `file p6-inc.xsl line 3`), an imported one the import's (p7.xsl).
                            // `run_alias_pass` parses the aliases later but never records, so
                            // nothing prints twice.
                            if let Some(w) = namespace_alias_warning(doc, c) {
                                diags.push(diag_at(doc, c, w));
                            }
                        }
                        if k == TopLevelKind::AttributeSet {
                            // xslt.c:6233 → xsltParseStylesheetAttributeSet
                            // (attributes.c:368-543). Recorded HERE at the
                            // element's position for the reason:
                            // the runtime's compile runs at ENGINE START over
                            // the merged top level, where an include's URL is
                            // gone. Only the missing name never fails the load.
                            fatal |= !attribute_set_diagnostics(doc, c, diags);
                        }
                        out.push((k, c));
                    }
                    None => {
                        // xslt.c:6246: an unknown `xsl:` element is fatal unless
                        // `forwards_compatible`. The flag is POSITION-
                        // dependent (an included root's version sets it when the
                        // include is parsed), so record the element and let the
                        // deferred check in `compile_inner` decide. It still ends
                        // the import run (it is not an import, xslt.c:6164-6168).
                        seen_non_import = true;
                        out.push((TopLevelKind::Unknown, c));
                    }
                }
            }
            _ => {}
        }
    }
    // The C's `style->errors` reaches xsltParseStylesheetUser (:6715-6723),
    // which returns -1 — the same rejection, handed back instead of raised so
    // the caller can finish the walk first.
    let rejection = if fatal {
        // Each reason is recorded already.
        Some(Error::Stylesheet(
            diags.last().map(|d| d.message.clone()).unwrap_or_default(),
        ))
    } else {
        None
    };
    (out, rejection)
}

/// Compile the top-level `xsl:variable` and `xsl:param` declarations of one file, in document order. The second value is
/// the first error.
///
/// libxslt goes on after an error, and a declaration with a proper name is registered whatever else is wrong with it
/// (variables.c:2071-2093), so it is in the list: its body is compiled and its name is taken.
pub(super) fn compile_globals(
    doc: &Document,
    top_level: &[(TopLevelKind, NodeId)],
    diags: &mut Vec<CompileDiag>,
) -> (Vec<GlobalVar>, Option<Error>) {
    let mut globals = Vec::new();
    let mut first = None;
    for &(kind, node) in top_level {
        let is_param = match kind {
            TopLevelKind::Variable => false,
            TopLevelKind::Param => true,
            _ => continue,
        };
        let (global, error) = compile_global_var(doc, node, is_param, diags);
        globals.extend(global);
        first = first.or(error);
    }
    (globals, first)
}

/// The registration-time redefinition check over a MERGED global list —
/// `xsltRegisterGlobalVariable` (variables.c:1405-1416) walks the WHOLE `style->variables` list and
/// NEVER compares documents: registering an `xsl:variable` whose (`name`, `nameURI`) matches an
/// already-registered `xsl:variable` of the same style is "redefinition of global variable %s" →
/// `style->errors++` → the stylesheet load fails (xslt.c:6715). An included root is parsed THROUGH
/// the parent style (imports.c:265), so its declarations are in the same list — an included
/// variable redeclaring the principal's (or another include's) is rejected even across an include
/// (the oracle raises XSLTParseError "redefinition of global variable v"). `globals` is the spliced
/// list in registration (document) order, so a walk in order with a seen-set reproduces the check
/// exactly. Params are never flagged (:1407-1408 requires BOTH entries to be variables); a (`name`,
/// `ns_uri`) pair with different URIs is a different key (the namespaced p:np/np).
///
/// `report` gets the later one and the message, once for every earlier one.
pub(super) fn check_global_var_redefinitions(
    globals: &[GlobalVar],
    mut report: impl FnMut(NodeId, String),
) {
    let mut seen: HashMap<(&str, Option<&str>), usize> = HashMap::new();
    for global in globals.iter().filter(|global| !global.is_param) {
        let earlier = seen
            .entry((&global.name, global.ns_uri.as_deref()))
            .or_default();
        for _ in 0..*earlier {
            report(global.node, redefined_variable(&global.name));
        }
        *earlier += 1;
    }
}

/// The message about a second global variable of the same name (variables.c:1411).
fn redefined_variable(name: &str) -> String {
    format!("redefinition of global variable {name}")
}

/// Parse the top-level `xsl:key` declarations —
/// `xsltParseStylesheetKey` (xslt.c:5130), walked in document order during the
/// top-level scan (xslt.c:6228-6231). Every attribute read is
/// `xmlGetNsProp(cur, name, NULL)` → [`plain_attr`] (binding-less attributes
/// only). A missing `@name`/`@match`/`@use`, an unresolvable `@name` prefix and
/// any child are all `style->errors++` → the stylesheet load fails
/// (xslt.c:6715). The `@match`/`@use` EXPRESSION compilation stays in
/// [`crate::runtime::compile_key`] (engine start) — observably the same exit.
///
/// The three `xsltTransformError` arms of this parser (xslt.c:
/// 5163-5182 — the missing `@name`, `@match` and `@use`, each `style->errors++`
/// then `goto error`) and the content-error arm (:5202-5204) RECORD their
/// libxslt diagnostic in `diags` before rejecting, the way the top-level arms
/// already do. The C prints each one AS IT HAPPENS during the
/// top-level walk, so on this road our lines land behind the outer document's
/// earlier ones — the ordering is the job.
///
/// `(keys, Option<Error>)`. xslt.c:6228-6229 runs
/// `xsltParseStylesheetKey` inside the top-level walk and the walk goes on
/// (:6253), so a stylesheet with TWO bad `xsl:key`s records BOTH pairs — the
/// per-element `goto error` (:5166/:5174/:5182/:5205) only ends THAT element, and
/// the walk's `cur = cur->next` carries past it. The partial list survives too.
pub(super) fn parse_keys(
    doc: &Document,
    top_level: &[(TopLevelKind, NodeId)],
    diags: &mut Vec<CompileDiag>,
) -> (Vec<KeyDef>, Option<Error>) {
    let mut keys = Vec::new();
    let mut first_err: Option<Error> = None;
    for &(kind, node) in top_level {
        if kind != TopLevelKind::Key {
            continue;
        }
        if let Err(e) = parse_one_key(doc, node, &mut keys, diags) {
            if first_err.is_none() {
                first_err = Some(e);
            }
        }
    }
    (keys, first_err)
}

/// One `xsl:key` element (xslt.c:5130-5220). The C's four `goto error` arms end
/// the ELEMENT only — a missing `@name` skips the `@match`/`@use` reads and the
/// children check, exactly as the `?` chain below does.
pub(super) fn parse_one_key(
    doc: &Document,
    node: NodeId,
    keys: &mut Vec<KeyDef>,
    diags: &mut Vec<CompileDiag>,
) -> Result<(), Error> {
    let name_raw = plain_attr(doc, node, "name").ok_or_else(|| {
        diags.push(diag_at(
            doc,
            node,
            "xsl:key : error missing name".to_string(),
        ));
        Error::Stylesheet("xsl:key : error missing name".into())
    })?;
    // xslt.c:5150 — `xsltGetQNameURI`, so the BARE line lands in the sink at the key's own
    // position.
    let (name, name_uri) = get_qname_uri(
        doc,
        node,
        name_raw,
        QNameSite::Plain,
        DiagSeverity::Error,
        Some(diags),
    )?;
    let m = plain_attr(doc, node, "match").ok_or_else(|| {
        diags.push(diag_at(
            doc,
            node,
            "xsl:key : error missing match".to_string(),
        ));
        Error::Stylesheet("xsl:key : error missing match".into())
    })?;
    let u = plain_attr(doc, node, "use").ok_or_else(|| {
        diags.push(diag_at(
            doc,
            node,
            "xsl:key : error missing use".to_string(),
        ));
        Error::Stylesheet("xsl:key : error missing use".into())
    })?;
    // xslt.c:5202-5204 — `key->children != NULL` is xsltParseContentError
    // (xslt.c:120-135) → style->errors++. Preprocessing already unlinked
    // comments/PIs and blank text, so a remaining child is a real node.
    // IS_XSLT_ELEM picks the message wording (:126-133).
    if let Some(child) = doc.children(node).first() {
        diags.push(content_error_diag(doc, *child));
        return Err(content_error(doc, *child));
    }
    keys.push(KeyDef {
        name,
        name_uri,
        match_pattern: m.to_string(),
        use_expr: u.to_string(),
        inst: node,
        owner_url: None,
    });
    Ok(())
}

/// The top-level `xsl:decimal-format` declarations —
/// `xsltParseStylesheetDecimalFormat` (xslt.c:1414-1530), run once per element
/// during the top-level walk (xslt.c:6230-6231). Index 0 is the style's DEFAULT
/// (always present, xslt.c:769); named declarations are APPENDED in document
/// order (xslt.c:1461-1465 walks the chain to its tail).
///
/// `(formats, Option<Error>)` — xslt.c:6230-6231 runs
/// `xsltParseStylesheetDecimalFormat` inside the top-level walk and the walk goes
/// on (:6253), so two `xsl:decimal-format`s carrying a child BOTH record their
/// content-error pair. The partial list survives the rejection.
pub(super) fn parse_decimal_formats(
    doc: &Document,
    top_level: &[(TopLevelKind, NodeId)],
    imports: &[Stylesheet],
    diags: &mut Vec<CompileDiag>,
    merged: Option<&Places>,
) -> (Vec<DecimalFormat>, Option<Error>) {
    let mut formats = vec![DecimalFormat::default()];
    // The file of each format, where [`Places`] knows it. Only the pass over the merged tree sees that two
    // formats of the same name stand in different files; the others were reported when their file was compiled.
    let mut files: Vec<Option<usize>> = vec![None];
    // The duplicate check walks the CHAIN (xslt.c:397-406): this style's list
    // first, then every import's subtree in precedence order. The imports are
    // compiled in the FIRST top-level loop (xslt.c:6156-6170), so an import that
    // declared the same (uri, name) WINS the collision.
    let mut chain: Vec<(Option<String>, Option<String>)> = Vec::new();
    for imp in imports.iter().rev() {
        push_chain_formats(imp, &mut chain);
    }
    let mut first_err: Option<Error> = None;
    for &(kind, node) in top_level {
        if kind != TopLevelKind::DecimalFormat {
            continue;
        }
        if let Err(e) =
            parse_decimal_format(doc, node, &mut formats, &mut files, &chain, diags, merged)
        {
            if first_err.is_none() {
                first_err = Some(e);
            }
        }
    }
    (formats, first_err)
}

/// The NAMED formats of one style and of its import subtree in
/// [`Stylesheet::import_chain`] order — the DEFAULT is skipped (the C's walk
/// starts at `style->decimalFormat->next`, xslt.c:398).
pub(super) fn push_chain_formats(
    style: &Stylesheet,
    out: &mut Vec<(Option<String>, Option<String>)>,
) {
    for f in style.decimal_formats.iter().skip(1) {
        out.push((f.ns_uri.clone(), f.name.clone()));
    }
    for imp in style.imports.iter().rev() {
        push_chain_formats(imp, out);
    }
}

/// One `xsl:decimal-format` element (xslt.c:1414-1530). The three early returns
/// (invalid QName, unresolvable prefix, duplicate name) SKIP the attribute loop
/// AND the children check — probes E1/E2/E3 confirm the load still succeeds.
///
/// Without `merged` this is the pass over one file, which reports everything. With it this is the pass over the
/// merged tree, which reports only a second format of the same name in another file: libxslt has one list
/// (`style->decimalFormat`) for the including and the included files (imports.c:265).
#[allow(clippy::too_many_arguments)]
pub(super) fn parse_decimal_format(
    doc: &Document,
    node: NodeId,
    formats: &mut Vec<DecimalFormat>,
    files: &mut Vec<Option<usize>>,
    chain: &[(Option<String>, Option<String>)],
    diags: &mut Vec<CompileDiag>,
    merged: Option<&Places>,
) -> Result<(), Error> {
    // :1426-1466 — `@name`, read binding-less (`xmlGetNsProp(cur, "name", NULL)`;
    // probe B6: a prefix-bound `xsl:name` is NOT read, so the element stays
    // unnamed and edits the DEFAULT). Absent → the DEFAULT is the target.
    let mut target = 0usize;
    if let Some(name_raw) = plain_attr(doc, node, "name") {
        if !validate_qname(name_raw) {
            // :1430-1436 — "Invalid QName" → warnings++ → return (B3/B4/B8).
            // Record libxslt's own pair — the message carries the
            // RAW attribute value and the trailing period (:1431-1432, probed:
            // `Invalid QName 'a b'.` and `Invalid QName ''.`), and the context
            // line is the ELEMENT's own (:1431 passes `cur`, xsltutils.c:780).
            // A warning still reads type "compilation error" (XSLT_REFACTORED
            // is not defined, xsltutils.c:704-712). The recompute
            // re-parses this element, but its own file's pass already recorded
            // the pair, so nothing is recorded then.
            if merged.is_none() {
                diags.push(diag_warning_at(
                    doc,
                    node,
                    format!("xsl:decimal-format: Invalid QName '{name_raw}'."),
                ));
            }
            return Ok(());
        }
        // xslt.c:1440 — `xsltGetQNameURI`, so the BARE line lands in the sink. The cross-file
        // RECOMPUTE re-parses this element, but
        // its own file's pass already recorded the line, so it records nothing
        // — exactly like the Invalid QName arm above.
        // xslt.c:1442 — an unresolvable prefix is a
        // `warnings++` arm (NOT `errors++`), so the recorded bare line carries
        // [`DiagSeverity::Warning`] and the capi parse counts it into
        // `style->warnings`. The load still SUCCEEDS and the element is skipped.
        let (name, ns_uri) = match get_qname_uri(
            doc,
            node,
            name_raw,
            QNameSite::Plain,
            DiagSeverity::Warning,
            if merged.is_some() { None } else { Some(diags) },
        ) {
            Ok(v) => v,
            // :1441-1444 — an unresolvable prefix nulls the pointer →
            // warnings++ → return. The C arm is a bare
            // `warnings++` with no `xsltTransformError`; the line a user sees
            // comes from xsltGetQNameURI's xsltGenericError (xsltutils.c:884-888
            // — probed: `p:f : no namespace bound to prefix p`, no context
            // line), which this code now RECORDS inside `get_qname_uri`.
            Err(_) => return Ok(()),
        };
        // The duplicate check (xslt.c:1445-1452). The ACCUMULATED
        // match is kept with the partner's owner URL so the recompute can tell a
        // cross-file collision (record) from a same-file one (already recorded);
        // a match in the IMPORT CHAIN was recorded by the file's own pass, so it
        // is never re-recorded here.
        let partner_idx = formats
            .iter()
            .skip(1)
            .position(|f| f.ns_uri == ns_uri && f.name.as_deref() == Some(name.as_str()));
        let chain_dup = chain
            .iter()
            .any(|(u, n)| *u == ns_uri && n.as_deref() == Some(name.as_str()));
        if partner_idx.is_some() || chain_dup {
            // :1445-1452 — "%s already exists" → warnings++ → return (D1/I2).
            // `prop` is the LOCAL part AFTER xsltGetQNameURI cut
            // it (xsltutils.c:897 — `*name = xmlStrdup(&qname[len + 1])`), so
            // a prefixed `p:f` prints `f` (probed). The wording keeps libxslt's
            // own typo "Stylestyle" (:1447-1448) and has NO trailing period.
            let message = format!("xsltParseStylestyleDecimalFormat: {name} already exists");
            match merged {
                Some(places) => {
                    // One in an import was reported by the file's own pass.
                    if partner_idx.is_some_and(|i| files[i + 1] != Some(places.file_of(node))) {
                        diags.push(places.diag(doc, node, message, DiagSeverity::Warning));
                    }
                }
                None => diags.push(diag_warning_at(doc, node, message)),
            }
            return Ok(());
        }
        // The C's `xsltNewDecimalFormat` NULL arm (:1453-1459 — "failed
        // creating new decimal-format") is an ALLOCATION failure only, so it
        // is unreachable here and records nothing.
        let fmt = DecimalFormat {
            name: Some(name),
            ns_uri,
            ..DecimalFormat::default()
        };
        files.push(merged.map(|places| places.file_of(node)));
        formats.push(fmt);
        target = formats.len() - 1;
    }
    // :1468-1526 — the ten attribute reads, each `xmlGetNsProp(cur, name, NULL)`
    // = binding-less ([`plain_attr`]); the C frees the old value and re-assigns,
    // so the LAST declaration carrying one wins. An EMPTY value counts as set.
    if let Some(v) = plain_attr(doc, node, "decimal-separator") {
        formats[target].decimal_point = v.to_string();
    }
    if let Some(v) = plain_attr(doc, node, "grouping-separator") {
        formats[target].grouping = v.to_string();
    }
    if let Some(v) = plain_attr(doc, node, "infinity") {
        formats[target].infinity = v.to_string();
    }
    if let Some(v) = plain_attr(doc, node, "minus-sign") {
        formats[target].minus_sign = v.to_string();
    }
    if let Some(v) = plain_attr(doc, node, "NaN") {
        formats[target].no_number = v.to_string();
    }
    if let Some(v) = plain_attr(doc, node, "percent") {
        formats[target].percent = v.to_string();
    }
    if let Some(v) = plain_attr(doc, node, "per-mille") {
        formats[target].permille = v.to_string();
    }
    if let Some(v) = plain_attr(doc, node, "zero-digit") {
        formats[target].zero_digit = v.to_string();
    }
    if let Some(v) = plain_attr(doc, node, "digit") {
        formats[target].digit = v.to_string();
    }
    if let Some(v) = plain_attr(doc, node, "pattern-separator") {
        formats[target].pattern_separator = v.to_string();
    }
    // :1527-1529 — `cur->children != NULL` → xsltParseContentError (xslt.c:120-135)
    // → style->errors++ → FATAL. Preprocessing already unlinked comments/PIs and
    // blank text, so a remaining child is a real node (B7b/B7d/E4/E5/E7).
    // RECORD before rejecting — the C arm prints the pair AND
    // bumps errors++, and the CHILD carries the context line (probed: `element
    // text`, the text node's line being the line its next token opens on).
    if let Some(child) = doc.children(node).first() {
        diags.push(content_error_diag(doc, *child));
        return Err(content_error(doc, *child));
    }
    Ok(())
}

/// Compile one top-level `xsl:variable`/`xsl:param` — `xsltVariableComp`
/// (preproc.c:1808) / `xsltParamComp` (preproc.c:1887) FOLLOWED BY
/// `xsltParseGlobalVariable` / `xsltParseGlobalParam` (variables.c:2049/2113):
/// the mandatory `@name` QName ([`cns_prop`] + [`validate_qname`] +
/// [`get_qname_uri`]), the `@select` compile, the children check and the
/// registration arm.
///
/// The C runs those two functions over the SAME node and NEITHER stops at a name failure —
/// `xsltGetQNameProperty` only `return`s out of ITSELF (preproc.c:1277/1287), so `xsltVariableComp`
/// goes on to read `@select` and walk the children, and `xsltParseGlobalVariable` then adds
/// `xsl:variable : missing name attribute` (variables.c:2077-2080, NO `errors++` — the element is
/// simply never registered). A declaration with a missing `@name`, a bad `@select` AND a bad child
/// therefore prints FOUR pairs in that order. The walk COLLECTS and fails at the end with the FIRST
/// error, and the registration pair is recorded LAST because the C prints it after the precomp.
pub(super) fn compile_global_var(
    doc: &Document,
    node: NodeId,
    is_param: bool,
    diags: &mut Vec<CompileDiag>,
) -> (Option<GlobalVar>, Option<Error>) {
    let kind = if is_param { "param" } else { "variable" };
    let mut first_err: Option<Error> = None;
    let mut name_ok = true;
    let mut name = String::new();
    let mut ns_uri: Option<String> = None;
    // --- `@name`: xsltGetQNameProperty(style, inst, "name", 1, ...) ---
    match cns_prop(doc, node, "name", XSLT_NS) {
        None => {
            // preproc.c:1275-1278 — `style->errors++`.
            let msg = "The attribute 'name' is missing.".to_string();
            diags.push(diag_at(doc, node, msg.clone()));
            name_ok = false;
            first_err = Some(Error::Stylesheet(msg));
        }
        Some(raw) => {
            if !validate_qname(raw) {
                // preproc.c:1284-1288 — `xmlValidateQName(prop, 0)` fails. The
                // message carries the RAW value and the trailing period (probed
                // p2 `a b`, p3 `:v`, p17 `""`).
                let msg =
                    format!("The value '{raw}' of the attribute 'name' is not a valid QName.");
                diags.push(diag_at(doc, node, msg.clone()));
                name_ok = false;
                first_err = Some(Error::Stylesheet(msg));
            } else {
                // preproc.c:1294 — `xsltGetQNameURI2` with the style, so the arm is the
                // `xsltTransformError` PAIR at this element.
                match get_qname_uri(
                    doc,
                    node,
                    raw,
                    QNameSite::Dictionary,
                    DiagSeverity::Error,
                    Some(diags),
                ) {
                    Ok(v) => {
                        name = v.0;
                        ns_uri = v.1;
                    }
                    Err(e) => {
                        // `get_qname_uri` already recorded the
                        // `xsltGetQNameURI2` pair at this element
                        // (xsltutils.c:953-958 — probed p16:
                        // `No namespace bound to prefix 'q'.`).
                        name_ok = false;
                        first_err = Some(e);
                    }
                }
            }
        }
    }
    // --- `@select`: preproc.c:1846-1856 (variable) / :1917-1927 (param) ---
    let mut select = None;
    if let Some(s) = cns_prop(doc, node, "select", XSLT_NS) {
        // libxslt compiles this through xmlXPathCtxtCompile, which tries
        // the XPATH_STREAMING pattern compiler first — so `a |` is ACCEPTED by
        // the judge. [`crate::streampat`] reproduces that gate + normalization;
        // the LocatedError shape (and thus every diagnostic below) is unchanged.
        match crate::streampat::compile_located(s) {
            Ok(expr) => select = Some(expr),
            Err(le) => {
                // libxslt's xmlXPathCompile prints libxml2's OWN XPath-engine error FIRST — the
                // bare `XPath error : ...` block (a xmlGenericError with NO context line) in front
                // of the xsltTransformError pair (probed: message line, then the expression + caret
                // lines when the raise offset is < 100 and < strlen).
                let block = parser::libxml_error_block(s, &le);
                diags.push(CompileDiag {
                    file: None,
                    line: 0,
                    name: String::new(),
                    context: false,
                    message: block.join("\n"),
                    // The block is NODELESS but it belongs at the
                    // DECLARING element's position — the same position as the pair
                    // behind it, so the stable sort keeps the C's order.
                    path: node_path(doc, node),
                    severity: DiagSeverity::Error,
                    imported: false,
                });
                // The C's two wordings DIFFER.
                let msg = if is_param {
                    format!("XSLT-param: could not compile select expression '{s}'.")
                } else {
                    format!("XSLT-variable: Failed to compile the XPath expression '{s}'.")
                };
                first_err.get_or_insert(reject_at(doc, node, diags, msg));
            }
        }
    }
    // --- the children check, gated on `comp->select != NULL` — the ATTRIBUTE's
    // presence, NOT whether the compile succeeded (preproc.c:1849/1922) ---
    if cns_prop(doc, node, "select", XSLT_NS).is_some() {
        if is_param {
            // preproc.c:1929-1931 — ANY surviving child is a WARNING
            // (`style->warnings++`, NO errors++): the load SUCCEEDS and the
            // select still wins (probed p7: rc 0, `<out>1</out>`; p23: TWO
            // children → ONE line). Preprocessing unlinked comments/PIs and
            // blank text, so a surviving child is a real node (p8/p9: silent).
            if !doc.children(node).is_empty() {
                diags.push(diag_warning_at(
                    doc,
                    node,
                    "XSLT-param: The content should be empty since the \
                     attribute 'select' is present."
                        .to_string(),
                ));
            }
        } else {
            // preproc.c:1865-1873 — the NON-refactored arm LOOPS: one pair PER
            // bad child (probed p18: `<a/><b/>` → TWO pairs), comments and
            // blank text skipped, and the walk continues.
            let msg = "XSLT-variable: There must be no child nodes, since the \
                       attribute 'select' was specified.";
            for &c in doc.children(node) {
                let bad = match doc.get(c).kind {
                    NodeKind::Comment => false,
                    NodeKind::Text => !is_blank(doc.get(c).value.as_deref().unwrap_or("")),
                    _ => true,
                };
                if bad {
                    diags.push(diag_at(doc, node, msg.to_string()));
                    if first_err.is_none() {
                        first_err = Some(Error::Stylesheet(msg.to_string()));
                    }
                }
            }
        }
    }
    // --- the registration arm: variables.c:2077-2080 / :2139-2142 ---
    if !name_ok {
        diags.push(diag_at(
            doc,
            node,
            format!("xsl:{kind} : missing name attribute"),
        ));
    }
    let global = name_ok.then(|| GlobalVar {
        // The select's compiled-op depth, computed once so the runtime hands it to eval_with_depth instead of
        // walking the AST per eval.
        depth: select.as_ref().map(compiled_op_depth).unwrap_or(0),
        name,
        ns_uri,
        select,
        is_param,
        node,
        owner_url: None,
    });
    (global, first_err)
}
