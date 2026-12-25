//! Namespaces of a stylesheet: `namespace-alias`, `exclude-result-prefixes`, `extension-element-prefixes` (namespaces.c, xslt.c).

use super::*;

impl Stylesheet {
    /// One `xsl:namespace-alias` pass over the top level in DOCUMENT
    /// order — libxslt's `xsltParseStylesheetTop` second loop (xslt.c:6172-6245)
    /// interleaves the alias declarations with the template/variable
    /// registration, and the compile-time defaultAlias rebinding
    /// (xslt.c:5035-5039, inside `xsltParseTemplateContent`) sees only the
    /// aliases declared BEFORE the element it is parsing. Probe p1/p2 pin the
    /// ordering: an alias declared AFTER a template leaves that template's
    /// literal result elements UNBOUND. Recurses into the import chain (a chain
    /// style's includes were folded after its own compile_at).
    ///
    /// An INCLUDED literal-result root's spine entry is bound too — libxslt parses that root
    /// through the parent style (`xsltParseStylesheetProcess`, xslt.c:6530-6545 →
    /// `xsltParseTemplateContent(ret, doc)`), so the PARENT's `defaultAlias` at the include's
    /// position reaches its body. Probed: the judge answers `<res:out>`, an unbound `out` answers
    /// `<out>`.
    ///
    /// The bindings are COLLECTED here and APPLIED once at the very end, against the PRINCIPAL's
    /// arena. libxml2 has ONE tree, so a binding a chain style makes while parsing its own body is
    /// visible to everybody; our merge SHARES one arena across the chain (`refresh_docs`), and the
    /// apply goes through `Arc::make_mut` so the binding lands in the principal's (cloned) arena
    /// only — a chain style's own share never sees it.
    /// Probed (an IMPORT declaring the `#default` alias and including a literal-result root): the
    /// judge binds, a clone-local binding does not. Applying against `self.doc` is the same tree
    /// the runtime reads.
    pub(super) fn run_alias_pass(&mut self) {
        let mut pending: Vec<(NodeId, String)> = Vec::new();
        self.collect_alias_bindings(&mut pending);
        for (node, href) in pending {
            if self.doc.get(node).ns.is_some() {
                continue; // idempotent: an element already bound stays bound
            }
            if let Some(decl) = find_ns_by_href(&self.doc, node, &href) {
                // The arena is SHARED with the chain styles (one `Arc`), and a
                // binding must land in the PRINCIPAL's arena ONLY — the
                // engine-start walk of a chain style reads its own (unbound)
                // share. `make_mut` clones the arena once (the principal's doc is
                // shared by then), keeping exactly that split; with no imports it
                // mutates in place.
                Arc::make_mut(&mut self.doc).set_namespace(node, Some(decl));
            }
        }
    }

    /// The walk half of [`Self::run_alias_pass`]: accumulate the alias hash and
    /// `default_alias` field of THIS style in document order, recursing into the
    /// import chain, and record every element the `defaultAlias` rebinding
    /// (xslt.c:5035-5039) would bind into `pending`.
    pub(super) fn collect_alias_bindings(&mut self, pending: &mut Vec<(NodeId, String)>) {
        let mut aliases: BTreeMap<String, Option<String>> = BTreeMap::new();
        let mut default_alias: Option<String> = None;
        for &(kind, node) in &self.top_level {
            match kind {
                TopLevelKind::NamespaceAlias => {
                    parse_namespace_alias(&self.doc, node, &mut aliases, &mut default_alias);
                }
                // An INCLUDED literal-result root's spine entry (its
                // `elem` is the included DOCUMENT node) rides the same arm — the
                // C parses that body with `xsltParseTemplateContent(ret, doc)`
                // (xslt.c:6537), whose loop reaches :5035-5039 for the root
                // element and every descendant. `node` is a DOCUMENT node here,
                // not an `xsl:` element, so nothing reads attributes off it —
                // the walk only descends through children.
                TopLevelKind::Template
                | TopLevelKind::Variable
                | TopLevelKind::Param
                | TopLevelKind::LiteralResultTemplate => {
                    if let Some(alias) = default_alias.as_deref() {
                        collect_default_alias_binding(&self.doc, node, alias, pending);
                    }
                }
                _ => {}
            }
        }
        self.ns_aliases = aliases;
        self.default_alias = default_alias;
        for imp in self.imports.iter_mut() {
            imp.collect_alias_bindings(pending);
        }
    }
}

/// `xsltGatherNamespaces` (xslt.c:3692): walk the whole tree and collect every
/// PREFIXED namespace declaration into prefix → URI. First declaration wins; a
/// prefix reused for a different URI is only a warning (libxslt `warnings++`),
/// so the first URI is kept. The default namespace (prefix "") is skipped —
/// libxml2 stores it with `prefix == NULL` and the loop tests `prefix != NULL`.
/// The hidden `xml` declaration is never in an element's `ns_defs`, so it is
/// never gathered (the evaluator special-cases `xml`).
pub(super) fn gather_namespaces(doc: &Document) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for n in doc.document_order() {
        if doc.get(n).kind != NodeKind::Element {
            continue;
        }
        for &ns in doc.namespace_declarations(n) {
            let prefix = doc.get(ns).name.as_str();
            if prefix.is_empty() {
                continue;
            }
            if let Some(href) = doc.get(ns).value.as_deref() {
                map.entry(prefix.to_string())
                    .or_insert_with(|| href.to_string());
            }
        }
    }
    map
}

/// `xsltParseStylesheetExtPrefix` (xslt.c:1617, non-refactored) for the
/// stylesheet ROOT — the only registration site in this build (xslt.c:6488 for
/// xsl:stylesheet/xsl:transform with isXsltElem=1, xslt.c:6491 for a
/// literal-result root with isXsltElem=0; per-node attributes on templates /
/// LREs are IGNORED — probes D/E/E2/M). The attribute form depends on the root
/// kind: an xsl:stylesheet root reads the UNPREFIXED
/// `extension-element-prefixes` (`xmlGetNsProp` with NULL = no-namespace
/// attributes only), a literal-result root the xsl:-qualified one
/// (`xmlGetNsProp` with XSLT_NAMESPACE — tree.c:6149-6152 requires a binding
/// whose href matches, so an unprefixed attribute never matches).
/// Split on blanks (`IS_BLANK`), resolve each token in scope at the root
/// ("#default" = the root's default namespace, `xmlSearchNs` with NULL; any
/// other token = `xmlSearchNs` by prefix) and register the TOKEN itself
/// (xslt.c:1663 → extensions.c:567 stores prefix → token). An unresolvable
/// token is a WARNING only (xslt.c:1653-1657: `xsltTransformError` +
/// `style->warnings++`) — skipped, the stylesheet still loads (probe G).
/// Duplicate tokens register once — the first wins (`xsltRegisterExtPrefix`
/// returns -1 on a duplicate prefix and the caller ignores it, xslt.c:1663).
///
/// Returns `(registered tokens, UNRESOLVED tokens)`. The C
/// warns per unresolvable token occurrence (the loop has no break, :1641-1668),
/// so the second list keeps DUPLICATES; the caller records one [`CompileDiag`]
/// per entry. The token "xml" is NEVER unresolved: `xmlSearchNsSafe`'s special
/// case (tree.c:5669-5675, `IS_STR_XML`) resolves it to the document's xml decl
/// before the nsDef walk, so the C takes the registered arm and prints no
/// warning — our ns_defs never carry the xml decl, so it is still NOT registered
/// here (existing behavior, unobservable), but it must not warn either.
pub(super) fn extension_prefixes(
    doc: &Document,
    root: NodeId,
    kind: RootKind,
) -> (Vec<String>, Vec<String>) {
    let value = match kind {
        RootKind::Stylesheet => plain_attr(doc, root, "extension-element-prefixes"),
        RootKind::LiteralResult => xslt_attr(doc, root, "extension-element-prefixes"),
    };
    let Some(value) = value else {
        return (Vec::new(), Vec::new());
    };
    let mut result: Vec<String> = Vec::new();
    let mut unresolved: Vec<String> = Vec::new();
    for token in value.split([' ', '\t', '\n', '\r']) {
        if token.is_empty() {
            continue;
        }
        let resolvable = if token == "#default" {
            default_namespace(doc, root).is_some()
        } else {
            namespace_for_prefix(doc, root, token).is_some()
        };
        if !resolvable {
            // Warning only (xslt.c:1653-1657) — the token is NOT registered, but
            // it IS reported unless it is the magical "xml" (tree.c:5669-5675).
            if token != "xml" {
                unresolved.push(token.to_string());
            }
            continue;
        }
        if !result.iter().any(|t| t == token) {
            result.push(token.to_string());
        }
    }
    (result, unresolved)
}

/// The extension URI table — what `xsltCheckExtURI`
/// (extensions.c:1256-1272) walks: `style->nsDefs`, a list of (prefix, URI)
/// pairs filled by `xsltRegisterExtPrefix` (extensions.c:538-575) from the
/// root's `extension-element-prefixes` TOKENS, resolved in scope at the root
/// (xslt.c:1655-1663). Registration runs BEFORE `xsltPreprocessStylesheet`
/// (xslt.c:6488 vs 6495), so the check at xslt.c:3646 compares the child's ns
/// HREF against these. Registration dedups by TOKEN (the non-refactored path
/// compares `def->prefix`, extensions.c:561-565; the caller ignores the -1),
/// but the CHECK compares HREFs — so the URI set is exactly the resolvable
/// tokens' hrefs, deduped (two tokens resolving to one URI behave the same
/// either way). Unresolvable tokens were already dropped by
/// [`extension_prefixes`] (warning only, xslt.c:1653-1657). An INCLUDED root's
/// tokens register on the PARENT (the same xslt.c:6488 call parses the included
/// root THROUGH it), so [`Stylesheet::compile_inner`] unions the parent's table
/// (`extra_ext`) into the child's.
pub(super) fn extension_uris(doc: &Document, root: NodeId, kind: RootKind) -> Vec<String> {
    // SILENT — the root's own compile_inner already recorded the
    // unresolved-token warnings; this road (the include merge at the caller) must
    // not record them a second time.
    let (tokens, _) = extension_prefixes(doc, root, kind);
    ext_uris_from_tokens(doc, root, &tokens)
}

/// Map registered extension TOKENS to their in-scope HREFs, deduped — the body
/// of the old [`extension_uris`] loop, split out so the root's compile_inner can
/// record the unresolved-token warnings WITHOUT re-resolving.
pub(super) fn ext_uris_from_tokens(doc: &Document, root: NodeId, tokens: &[String]) -> Vec<String> {
    let mut uris: Vec<String> = Vec::new();
    for token in tokens {
        let href = if token == "#default" {
            default_namespace(doc, root)
        } else {
            namespace_for_prefix(doc, root, token)
        };
        if let Some(href) = href {
            if !uris.contains(&href) {
                uris.push(href);
            }
        }
    }
    uris
}

/// `xsltParseStylesheetExcludePrefix` (xslt.c:1753, non-refactored) for the
/// stylesheet ROOT — the only site in this build for the normal kinds
/// (xslt.c:6487 with isXsltElem=1 for xsl:stylesheet/xsl:transform, xslt.c:6490
/// with isXsltElem=0 for a literal-result root). The attribute form follows
/// the same asymmetry as [`extension_prefixes`]: the isXsltElem=1 branch reads
/// the UNPREFIXED attribute (`xmlGetNsProp` with NULL — no-namespace attrs
/// only, tree.c:6618-6627), the isXsltElem=0 branch the xsl:-qualified one
/// (probes A1 read / A2 invisible / A5b read / A4b the plain form on a
/// literal-result root is invisible). Split on blanks (IS_BLANK), resolve
/// each token IN SCOPE AT THE ROOT and push the HREF (xslt.c:1785-1795):
/// "#default" → `xmlSearchNs(doc, root, NULL)` = the root's default-ns URI;
/// any other token → `xmlSearchNs` by prefix. An unresolvable token is a
/// WARNING only (xslt.c:1789-1793) — skipped, the stylesheet still loads.
/// Duplicate hrefs are refused (`exclPrefixPush`, xslt.c:164-168).
/// A token "xml" resolves to the XML-ns URI in the C (xmlSearchNs's special
/// case) — our hidden `xml` decl is not in the root's ns_defs, so the token
/// is skipped here; unobservable (the xml decl is never inherited or dumped).
///
/// Returns `(pushed hrefs, UNRESOLVED tokens)`. The C warns per
/// unresolvable token occurrence (the loop has no break, :1774-1801), so the
/// second list keeps DUPLICATES; the caller records one [`CompileDiag`] per
/// entry. "xml" is NEVER unresolved (xmlSearchNsSafe's special case,
/// tree.c:5669-5675) — it must not warn, exactly as in [`extension_prefixes`].
pub(super) fn exclude_result_prefixes(
    doc: &Document,
    root: NodeId,
    kind: RootKind,
) -> (Vec<String>, Vec<String>) {
    let value = match kind {
        RootKind::Stylesheet => plain_attr(doc, root, "exclude-result-prefixes"),
        RootKind::LiteralResult => xslt_attr(doc, root, "exclude-result-prefixes"),
    };
    let Some(value) = value else {
        return (Vec::new(), Vec::new());
    };
    let mut result: Vec<String> = Vec::new();
    let mut unresolved: Vec<String> = Vec::new();
    for token in value.split([' ', '\t', '\n', '\r']) {
        if token.is_empty() {
            continue;
        }
        let href = if token == "#default" {
            default_namespace(doc, root)
        } else {
            namespace_for_prefix(doc, root, token)
        };
        // Warning only (xslt.c:1789-1793) — the token is NOT pushed, but it IS
        // reported unless it is the magical "xml" (tree.c:5669-5675).
        let Some(href) = href else {
            if token != "xml" {
                unresolved.push(token.to_string());
            }
            continue;
        };
        // exclPrefixPush (xslt.c:164-168): duplicates are refused.
        if !result.contains(&href) {
            result.push(href);
        }
    }
    (result, unresolved)
}

/// `xmlSearchNs(doc, root, NULL)`: the root's default-namespace declaration
/// (prefix ""), or None when the root declares no default namespace.
pub(super) fn default_namespace(doc: &Document, root: NodeId) -> Option<String> {
    doc.namespace_declarations(root)
        .iter()
        .copied()
        .find(|&ns| doc.get(ns).name.is_empty())
        .and_then(|ns| doc.get(ns).value.clone())
}

/// `xmlSearchNs(doc, root, prefix)`: the URI bound to `prefix` in scope at the
/// root. The root carries no ancestor declarations, so its own `ns_defs` are
/// the whole scope.
pub(super) fn namespace_for_prefix(doc: &Document, root: NodeId, prefix: &str) -> Option<String> {
    doc.namespace_declarations(root)
        .iter()
        .copied()
        .find(|&ns| doc.get(ns).name == prefix)
        .and_then(|ns| doc.get(ns).value.clone())
}

/// The per-node `xsl:exclude-result-prefixes` push (xslt.c:3564 →
/// `xsltParseStylesheetExcludePrefix` with isXsltElem=0, xslt.c:1753). Reads
/// the element's XSLT-qualified attribute, resolves each token IN SCOPE AT THE
/// ELEMENT (`xmlSearchNs` walks the ancestor chain, xslt.c:1785-1788) and pushes
/// the HREF onto the exclusion stack (`exclPrefixPush` dedups, xslt.c:164-168).
/// "#default" resolves to the default-ns URI in scope. An unresolvable token is
/// a WARNING only (xslt.c:1789-1793): `undefined` gets it. Returns the number of NEW hrefs
/// pushed (the caller pops exactly that many after the subtree).
pub(super) fn node_exclude_push(
    doc: &Document,
    elem: NodeId,
    stack: &mut Vec<String>,
    mut undefined: impl FnMut(&str),
) -> usize {
    let Some(value) = xslt_attr(doc, elem, "exclude-result-prefixes") else {
        return 0;
    };
    let value = value.to_string();
    let mut pushed = 0;
    for token in value.split([' ', '\t', '\n', '\r']) {
        if token.is_empty() {
            continue;
        }
        let href = if token == "#default" {
            doc.resolve_namespace(elem, "").map(str::to_string)
        } else {
            doc.resolve_namespace(elem, token).map(str::to_string)
        };
        let Some(href) = href else {
            // The namespace of "xml" is always known (tree.c:6139), and never copied or excluded.
            if token != "xml" {
                undefined(token);
            }
            continue;
        };
        if !stack.contains(&href) {
            stack.push(href);
            pushed += 1;
        }
    }
    pushed
}

/// The preprocessing decl-move (xslt.c:3567-3599): for a NON-ROOT element with
/// namespace declarations and a non-empty exclusion stack, every declaration
/// whose href is excluded AND whose prefix is non-empty is RELOCATED onto the
/// stylesheet root (`move_namespace`). The C's `ns->prefix != NULL` check
/// (xslt.c:3578) means a DEFAULT-ns declaration is never moved (probe P7:
/// `xmlns="urn:def"` with `#default` excluded stays on the element). The
/// relocated decl reappears via the inherited list — it lands on the root, which
/// `xsltGetInheritedNsList` walks up to — and for a literal-result stylesheet on
/// the output root. The root itself is exempt (`root != cur`,
/// xslt.c:3573), so a literal-result root keeps its own declarations.
pub(super) fn decl_move(doc: &mut Document, elem: NodeId, root: NodeId, stack: &[String]) {
    if elem == root || stack.is_empty() {
        return;
    }
    let defs = doc.namespace_declarations(elem).to_vec();
    for ns in defs {
        let prefix = doc.get(ns).name.clone();
        if prefix.is_empty() {
            continue; // default-ns declaration: never moved (xslt.c:3578)
        }
        let Some(href) = doc.get(ns).value.clone() else {
            continue;
        };
        if stack.contains(&href) {
            doc.move_namespace(elem, root, ns);
        }
    }
}

/// The namespace resolution `xsltNamespaceAlias` performs:
/// `xmlSearchNs(node->doc, node, prefix)` (tree.c:5743-5749 →
/// `xmlSearchNsSafe`:5654-5723). [`Document::resolve_namespace`] walks the
/// ancestor chain comparing declaration NAMES, which covers every prefix
/// EXCEPT the two shapes the C's search treats differently:
///
/// * `""` — libxml2's default declaration carries prefix NULL and `xmlStrEqual(NULL, "")` is 0
///   (:5688), so an EMPTY prefix NEVER resolves: probed (`stylesheet-prefix=""` with
///   `xmlns="urn:def"` in scope) answers `prefix  not bound to any namespace` and registers NOTHING
/// * `"xml"` — the IS_STR_XML shortcut (:5669-5675) answers the XML declaration (href [`XML_NS`])
///   without any lookup: `stylesheet-prefix="xml"` is silent.
///
/// `#default` is NOT handled here — the C passes NULL for it
/// (namespaces.c:216-217/239-240), which IS the default-declaration search;
/// [`Document::resolve_namespace`] with `""` matches our tree's default
/// declaration exactly (the probes p1-p18 pin it).
pub(super) fn alias_search_ns(doc: &Document, node: NodeId, prefix: &str) -> Option<String> {
    if prefix.is_empty() {
        return None;
    }
    if prefix == "xml" {
        return Some(XML_NS.to_string());
    }
    doc.resolve_namespace(node, prefix).map(str::to_string)
}

/// The ONE warning `xsltNamespaceAlias` (namespaces.c:200-255, the LIVE non-refactored branch)
/// prints for a declaration, or `None` when it is well-formed. The C prints AT MOST ONE pair per
/// element — every site returns or `goto error` — through `xsltTransformError(NULL, style, node,
/// ...)`, i.e. with the ELEMENT's own context line (xsltutils.c:780), and NONE of them bumps
/// `style->errors` — the load SUCCEEDS (probed rc 0 on all four arms). The sites,
/// in the C's order:
///
/// * :204-207 `namespace-alias: stylesheet-prefix attribute missing` (RETURN);
/// * :210-213 `namespace-alias: result-prefix attribute missing` (goto error);
/// * :225-229 `namespace-alias: prefix %s not bound to any namespace` with
///   `stylePrefix` (goto error);
/// * :248-252 the same message with `resultPrefix` (goto error);
/// * :279-282 `namespace-alias: cannot create hash table` — allocation-only,
///   unreachable from the CLI.
///
/// Both attributes are read BINDING-LESS (`xmlGetNsProp(node, ..., NULL)` = [`plain_attr`]), so a
/// prefixed `xsl:stylesheet-prefix` does NOT count and reads as missing.
pub(super) fn namespace_alias_warning(doc: &Document, node: NodeId) -> Option<String> {
    let style_prefix = match plain_attr(doc, node, "stylesheet-prefix") {
        Some(v) => v.to_string(),
        None => return Some("namespace-alias: stylesheet-prefix attribute missing".into()),
    };
    let result_prefix = match plain_attr(doc, node, "result-prefix") {
        Some(v) => v.to_string(),
        None => return Some("namespace-alias: result-prefix attribute missing".into()),
    };
    if style_prefix != "#default" && alias_search_ns(doc, node, &style_prefix).is_none() {
        return Some(format!(
            "namespace-alias: prefix {style_prefix} not bound to any namespace"
        ));
    }
    if result_prefix != "#default" && alias_search_ns(doc, node, &result_prefix).is_none() {
        return Some(format!(
            "namespace-alias: prefix {result_prefix} not bound to any namespace"
        ));
    }
    None
}

/// One `xsl:namespace-alias` declaration — namespaces.c:180-286, the
/// NON-refactored path (`XSLT_REFACTORED` is not defined, so the refactored
/// `xsltNsAlias` list at :74-160 is dead code). Both attributes are read with
/// `xmlGetNsProp(node, ..., NULL)` = BINDING-LESS attributes only
/// ([`plain_attr`]); a missing one or an unresolvable prefix is a WARNING that
/// skips the declaration (no `style->errors++` — `xsltTransformError(NULL,
/// style, ...)` only prints, xsltutils.c:762-785, so the load succeeds: probes
/// p3/p4/p5). [`namespace_alias_warning`] owns that skip
/// decision AND the message; the walk ([`categorize_top_level`]) records the
/// line, parsing never records, so the recorded line and the skip cannot drift. `#default` resolves
/// through `xmlSearchNs` with a
/// NULL prefix = the default namespace in scope.
pub(super) fn parse_namespace_alias(
    doc: &Document,
    node: NodeId,
    aliases: &mut BTreeMap<String, Option<String>>,
    default_alias: &mut Option<String>,
) {
    // The C printed its ONE warning here and returned / `goto error` — the
    // declaration is skipped. (The warning line itself was recorded at the
    // walk; this call site never records, so an include's line is never
    // re-printed at the merge recompute.)
    if namespace_alias_warning(doc, node).is_some() {
        return;
    }
    let style_prefix = match plain_attr(doc, node, "stylesheet-prefix") {
        Some(v) => v.to_string(),
        // Unreachable — the check above answered None, so the attribute IS
        // present. Kept as the C's shape (:203-208).
        None => return,
    };
    let result_prefix = match plain_attr(doc, node, "result-prefix") {
        Some(v) => v.to_string(),
        // Unreachable, as above (:209-214).
        None => return,
    };
    // :203-221 — the literal (stylesheet) namespace URI; `#default` with none
    // in scope leaves it NULL (and `literalNs` itself NULL).
    let literal: Option<String> = if style_prefix == "#default" {
        doc.resolve_namespace(node, "").map(str::to_string)
    } else {
        // :222-232 — [`alias_search_ns`] is the C's `xmlSearchNs` (:223).
        match alias_search_ns(doc, node, &style_prefix) {
            Some(h) => Some(h),
            // Unreachable mirror of the warning's third arm (:225-229).
            None => return,
        }
    };
    // :236-256 — the result namespace URI. `None` IS the
    // UNDEFINED_DEFAULT_NS sentinel: `#default` with no default namespace in
    // scope (the prefixed branch never yields `None` — it returns instead).
    let target: Option<String> = if result_prefix == "#default" {
        doc.resolve_namespace(node, "").map(str::to_string)
    } else {
        // :245-255 — [`alias_search_ns`] is the C's `xmlSearchNs` (:246).
        match alias_search_ns(doc, node, &result_prefix) {
            Some(h) => Some(h),
            // Unreachable mirror of the warning's fourth arm (:248-252).
            None => return,
        }
    };
    // :258-285 — the two storage shapes. `xmlHashAddEntry` does NOT replace an
    // existing key (hash.c:436-446, `update = 0` → return 0), so the FIRST
    // declaration of a literal URI wins.
    match literal {
        None => {
            // :259-275 — `#default` with no namespace in scope: the special
            // `style->defaultAlias` field (overwritten by every declaration —
            // the C's own "BUG TODO" at :262-271).
            if let Some(t) = target {
                *default_alias = Some(t);
            }
        }
        Some(lit) => {
            aliases.entry(lit).or_insert(target);
        }
    }
}

/// The compile-time rebinding `xsltParseTemplateContent` does at
/// xslt.c:5035-5039 — with a `defaultAlias` set, every element of a template
/// body that has NO namespace binding is bound to the namespace in scope whose
/// URI equals it (`xmlSearchNsByHref`, tree.c:5801-5846: the element's own
/// declarations first, then its ancestors). The walk descends through ALL
/// element children (xslt.c:5052); xsl elements are skipped by the binding test
/// itself (they are bound to the XSLT namespace) and `xsl:text`'s children can
/// never be elements. Probe p2 binds `<root>`/`<child>`; p1 (the alias declared
/// AFTER the template) leaves them unbound.
///
/// It RECORDS `(node, href)` instead of writing the tree — the C
/// writes straight into the one libxml2 tree, but our chain styles read a CLONE
/// of the merged arena, so the write has to happen against the principal's
/// `doc` (see [`Stylesheet::run_alias_pass`]). The search still runs here, on
/// this style's own arena: the clone holds the same nodes and the same parent
/// chain, so `xmlSearchNsByHref` finds the same declaration.
pub(super) fn collect_default_alias_binding(
    doc: &Document,
    node: NodeId,
    alias: &str,
    out: &mut Vec<(NodeId, String)>,
) {
    let kids = doc.children(node).to_vec();
    for child in kids {
        if doc.get(child).kind != NodeKind::Element {
            continue;
        }
        if doc.get(child).ns.is_none() {
            // The DECL is not stored: [`Stylesheet::run_alias_pass`] re-searches
            // it in the principal's arena before writing.
            if find_ns_by_href(doc, child, alias).is_some() {
                out.push((child, alias.to_string()));
            }
        }
        collect_default_alias_binding(doc, child, alias, out);
    }
}

/// `xmlSearchNsByHref` (tree.c:5801-5846): the first declaration whose href
/// matches, scanning `node`'s own declarations and then its ancestors. The
/// XML-namespace shortcut (:5817-5823) and the attribute `xmlNsInScope` guard
/// (:5839-5840) are unreachable here — the caller passes an element and a
/// user-declared URI.
pub(super) fn find_ns_by_href(doc: &Document, node: NodeId, href: &str) -> Option<NodeId> {
    let mut cur = Some(node);
    while let Some(n) = cur {
        for &ns in doc.namespace_declarations(n) {
            if doc.get(ns).value.as_deref() == Some(href) {
                return Some(ns);
            }
        }
        cur = doc.parent(n);
    }
    None
}

/// `xmlSplitQName2` (tree.c:220-255): cut at the FIRST colon. NULL when the
/// value carries no colon (:239), when the colon is the FIRST character
/// ("nasty but valid", :229-230) or when it is the LAST one (:239-240) — so an
/// empty prefix and an empty local name are both rejected.
pub(super) fn split_qname2(name: &str) -> Option<(&str, &str)> {
    if name.is_empty() || name.starts_with(':') {
        return None;
    }
    let i = name.find(':')?;
    if i + 1 >= name.len() {
        return None;
    }
    Some((&name[..i], &name[i + 1..]))
}

/// `xmlSearchNs(doc, node, prefix)` (tree.c:6043) over the stylesheet tree, with
/// the hidden `xml` declaration's EXACT, case-sensitive rule (tree.c:6139-6172 —
/// the same one [`crate::runtime::search_stylesheet_ns`] applies).
pub(super) fn search_ns_uri(doc: &Document, inst: NodeId, prefix: &str) -> Option<String> {
    if prefix == "xml" {
        return Some(XML_NS.to_string());
    }
    doc.resolve_namespace(inst, prefix).map(str::to_string)
}
