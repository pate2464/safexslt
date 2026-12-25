//! `xsl:strip-space` and `xsl:preserve-space`: which elements lose their blank text (imports.c, xslt.c).

use super::*;

/// The compiled `xsl:strip-space` / `xsl:preserve-space` declarations — libxslt's
/// `style->stripSpaces` hash + `style->stripAll` (`xsltParseStylesheetPreserveSpace` xslt.c:1542 /
/// `xsltParseStylesheetStripSpace` xslt.c:1683). Consumed at transform start by
/// `xsltApplyStripSpaces` (transform.c:5652), which strips the blank text-node children of the
/// input elements [`SpaceRules::find_elem_space_handling`] marks for stripping. `xml:space` does
/// NOT interact with this: the stripping is driven purely by these declarations.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpaceRules {
    /// (local name, namespace URI or None) → strip? `true` = "strip",
    /// `false` = "preserve". libxslt's `stripSpaces` hash keyed (name, URI);
    /// `xmlHashAddEntry2` does NOT overwrite an existing key (hash.c — the
    /// FIRST declaration of a pair wins, probes A/B), so [`Self::lookup`]
    /// returns the first match. A local name of "*" (from a "p:*" token)
    /// matches any element in that URI through the fallback lookup
    /// (imports.c:362).
    pub entries: Vec<(String, Option<String>, bool)>,
    /// `style->stripAll`: 1 = `xsl:strip-space elements="*"`, -1 =
    /// `xsl:preserve-space elements="*"`, 0 = neither. A single int, so the
    /// LAST "*" declaration in document order wins. Consulted only when no
    /// entry matches the element (imports.c:375-378).
    pub strip_all: i8,
    /// Whether libxslt's `style->stripSpaces` hash EXISTS (non-NULL) — the
    /// capi mirror fill needs it because an EMPTY hash differs from NULL to a
    /// host program reading the field: `xsl:strip-space`
    /// creates the hash BEFORE reading `@elements` (xslt.c:1690-1693), so the
    /// hash exists even when the attribute is missing (a warning only);
    /// `xsl:preserve-space` checks `@elements` FIRST (xslt.c:1549-1555) and
    /// creates the hash only when it is present (xslt.c:1557-1562). Not part
    /// of [`Self::needs_space_handling`]: the runtime walk strips nothing for
    /// an empty hash, so gating on entries/`strip_all` stays observably
    /// equivalent for the transform (the note above).
    pub hash_present: bool,
}

impl SpaceRules {
    /// `xsltNeedElemSpaceHandling` (imports.c:322): whether the transform runs
    /// `xsltApplyStripSpaces` at all. libxslt gates on `stripSpaces != NULL` —
    /// the hash is created as soon as a strip-space/preserve-space element is
    /// SEEN (xslt.c:1557/1690, BEFORE the `elements` attribute is read), so a
    /// declaration with a MISSING `elements` attr opens the gate too. The walk
    /// then strips nothing when there are no entries and stripAll == 0, so
    /// gating on "any entry or stripAll" is observably equivalent and skips the
    /// walk for the common no-declaration stylesheets.
    pub fn needs_space_handling(&self) -> bool {
        !self.entries.is_empty() || self.strip_all != 0
    }

    /// `xsltFindElemSpaceHandling` (imports.c:349) for one element of ONE
    /// stylesheet: does its whitespace get stripped? An explicit entry for the
    /// element's (name, URI) wins; otherwise `stripAll` decides (1 → strip,
    /// -1/0 → keep). A namespace-bound element looks up (name, href) then
    /// ("*", href); an unbound element only (name, NULL). The CHAIN walk over
    /// the import precedence (runtime.rs `elem_space_stripped`)
    /// consults one style at a time through [`Self::find_entry`].
    pub fn find_elem_space_handling(&self, doc: &Document, node: NodeId) -> bool {
        self.find_entry(doc, node).unwrap_or(self.strip_all == 1)
    }

    /// The ENTRY lookup of [`Self::find_elem_space_handling`] split out so the
    /// chain walk can consult one style at a time: `None` = no entry matched,
    /// and the caller then applies that style's `strip_all` (imports.c:369-378).
    pub fn find_entry(&self, doc: &Document, node: NodeId) -> Option<bool> {
        self.find_entry_by_name(
            doc.get(node).name.as_bytes(),
            doc.namespace_uri(node).map(str::as_bytes),
        )
    }

    /// [`Self::find_entry`] keyed by the NAME + namespace URI as BYTES instead of
    /// arena nodes. The capi's host-document walk reads the pair off
    /// libxml2's mirrors, where a name need not be valid UTF-8 and a round trip
    /// through `String` would corrupt it.
    pub fn find_entry_by_name(&self, name: &[u8], uri: Option<&[u8]>) -> Option<bool> {
        match uri {
            Some(href) => self
                .lookup(name, Some(href))
                .or_else(|| self.lookup(b"*", Some(href))),
            None => self.lookup(name, None),
        }
    }

    pub(super) fn lookup(&self, name: &[u8], uri: Option<&[u8]>) -> Option<bool> {
        self.entries
            .iter()
            .find(|e| e.0.as_bytes() == name && e.1.as_deref().map(str::as_bytes) == uri)
            .map(|e| e.2)
    }
}

/// `xsltNeedElemSpaceHandling` (imports.c:322-334) across a PRECOMPUTED import
/// chain: the transform runs `xsltApplyStripSpaces` as soon as ANY style in the
/// precedence carries a strip-space / preserve-space declaration. The capi walks
/// the HOST's tree node by node, so it builds the chain ONCE and passes
/// it rather than rebuilding it per node.
pub fn chain_needs_space_handling(chain: &[&Stylesheet]) -> bool {
    chain.iter().any(|s| s.space_rules.needs_space_handling())
}

/// `xsltFindElemSpaceHandling` (imports.c:349-383) for one element NAME +
/// namespace URI across a precomputed chain: per style in precedence order an
/// ENTRY match wins, otherwise `strip_all == 1` strips and `strip_all == -1`
/// preserves; a style with neither continues to the next. Chain exhausted →
/// preserve (0). Shared by the arena walk (runtime.rs `elem_space_stripped`) and
/// the capi's host-document walk, so both trees strip identically.
pub fn chain_elem_space_stripped(chain: &[&Stylesheet], name: &[u8], uri: Option<&[u8]>) -> bool {
    for s in chain {
        if let Some(strip) = s.space_rules.find_entry_by_name(name, uri) {
            return strip;
        }
        if s.space_rules.strip_all == 1 {
            return true;
        }
        if s.space_rules.strip_all == -1 {
            return false;
        }
    }
    false
}

/// Parse the top-level `xsl:strip-space` / `xsl:preserve-space` declarations —
/// `xsltParseStylesheetStripSpace` (xslt.c:1683) /
/// `xsltParseStylesheetPreserveSpace` (xslt.c:1542), walked in document order
/// during the top-level scan (xslt.c:6222-6225). Each element's `elements`
/// attribute is plain, no-namespace (`xmlGetNsProp(cur, "elements", NULL)` →
/// [`plain_attr`]); a blank-separated token list. "*" sets `stripAll` (1 =
/// strip, -1 = preserve — a single int, so the LAST "*" wins); any other token
/// is split with [`space_qname`] and keyed (local, URI) → strip/preserve. A
/// MISSING `elements` attr is a warning only (xslt.c:1696-1701 / :1550-1555 —
/// `xsltParseStylesheet{Strip,Preserve}Space: missing elements attribute`,
/// `warnings++`) and adds nothing to the rules (libxslt still creates the empty
/// hash, which strips nothing).
///
/// The warning's PAIR is recorded through `xsltTransformError` — the context line (`compilation
/// error: file <url> line <n> element strip-space`) plus the function's OWN name in the message
/// (preserve names `xsltParseStylesheetPreserveSpace`). The load SUCCEEDS: probed → judge rc 0 +
/// both pairs; probed (an include whose child declares one, plus a principal declaration after it)
/// → the child's pair first, at the include's position; our probes (an import) → same shape. An
/// EMPTY `@elements=""` is PRESENT (`xmlGetNsProp` answers `""`), so it warns nothing (probed:
/// stderr empty).
///
/// A declaration with a CHILD is a parse-content error (xslt.c:1735/1596 → `xsltParseContentError`,
/// xslt.c:120-135 → `errors++` → FATAL at xslt.c:6715). Probed: `child.xsl` (`>x<`) → rc 5 + `The
/// element 'text' is not allowed at this position.`, `pchild.xsl` (`<b/>`) → rc 5 + `The element
/// 'b' …`, `xchild.xsl` (`<xsl:sort/>`) → rc 5 + `The XSLT-element 'sort' …`. The check reads the
/// PREPROCESSED children (comments/PIs/blank text already unlinked), so it fires only for a
/// non-blank text, CDATA or element child, and reports ONLY THE FIRST child (`twochildren.xsl`: one
/// pair). It is GATED on `@elements` being present — the C returns before it on the
/// missing-attribute road (`noelemchild.xsl`: rc 0 + the warning pair only). Like every other
/// top-level rejection the pair rides `first_err` while the walk CONTINUES (the C's `errors++` arms
/// never stop xslt.c:6175), so the rules built so far survive and later declarations still record
/// their lines.
///
/// `diags` rides along — an UNBOUND-prefix token is a WARNING (xslt.c:1585/1724 →
/// `xsltGetQNameURI`, xsltutils.c:884-888) that prints the bare line and keeps the load SUCCEEDING
/// (probed: rc 0, the transformation runs). The include fold's recompute passes `None`: the
/// declaring document's own `compile_inner` pass already recorded the line (stamped at the
/// include's position), so re-recording here would print it twice — the same guard as the
/// `xsl:decimal-format` recompute above.
pub(super) fn parse_space_rules(
    doc: &Document,
    top_level: &[(TopLevelKind, NodeId)],
    mut diags: Option<&mut Vec<CompileDiag>>,
) -> (SpaceRules, Option<Error>) {
    let mut rules = SpaceRules::default();
    let mut first_err: Option<Error> = None;
    for &(kind, node) in top_level {
        let strip = match kind {
            TopLevelKind::StripSpace => true,
            TopLevelKind::PreserveSpace => false,
            _ => continue,
        };
        if strip {
            // xslt.c:1690-1693: the hash is created BEFORE
            // `@elements` is read, so a strip-space declaration always creates
            // it (a missing attribute is a warning only, :1696-1701).
            rules.hash_present = true;
        }
        let Some(elements) = plain_attr(doc, node, "elements") else {
            // xslt.c:1696-1701 (strip) / :1550-1555 (preserve):
            // `xsltTransformError(NULL, style, cur, "<own function>: missing
            // elements attribute\n")` then `style->warnings++` and RETURN — the
            // declaration keys nothing and the load SUCCEEDS. Each function names
            // ITSELF in the message, so the word depends on the kind.
            if let Some(sink) = diags.as_deref_mut() {
                let fname = if strip {
                    "xsltParseStylesheetStripSpace"
                } else {
                    "xsltParseStylesheetPreserveSpace"
                };
                sink.push(diag_warning_at(
                    doc,
                    node,
                    format!("{fname}: missing elements attribute"),
                ));
            }
            continue;
        };
        // With `@elements` present the hash exists for either
        // kind: preserve creates it here (xslt.c:1557-1562, AFTER the check
        // above), strip already did (xslt.c:1690, before the check).
        rules.hash_present = true;
        let elements = elements.to_string();
        for token in elements.split([' ', '\t', '\n', '\r']) {
            if token.is_empty() {
                continue;
            }
            if token == "*" {
                rules.strip_all = if strip { 1 } else { -1 };
                continue;
            }
            if let Some((name, uri)) = space_qname(doc, node, token, diags.as_deref_mut()) {
                rules.entries.push((name, uri, strip));
            }
        }
        // xslt.c:1735 (strip) / :1596 (preserve): AFTER the
        // tokens are keyed, `cur->children != NULL` → `xsltParseContentError`
        // (xslt.c:120-135, IS_XSLT_ELEM picks the wording) → `style->errors++` →
        // the load is rejected at xslt.c:6715. Only the FIRST child is reported,
        // and the rules above SURVIVE (the C already added them) — the walk goes
        // on, so this collects like [`parse_keys`] instead of stopping.
        if let Some(child) = doc.children(node).first() {
            if let Some(sink) = diags.as_deref_mut() {
                sink.push(content_error_diag(doc, *child));
            }
            if first_err.is_none() {
                first_err = Some(content_error(doc, *child));
            }
        }
    }
    (rules, first_err)
}

/// Split one `elements` token with `xsltGetQNameURI` (xsltutils.c:837) — the
/// NON-error variant strip-space/preserve-space use. An unresolvable prefix
/// returns None (the C sets the pointer to NULL, and `xmlHashAddEntry2`
/// refuses a NULL name, so the token keys nothing — probe F: the element stays
/// preserved); a leading ':' keeps the whole token with a NULL URI (:858-859);
/// "xml:" maps to the XML namespace (:874-881); an unprefixed token has a
/// NULL URI (:868-869).
///
/// The unbound-prefix arm is a WARNING, not an error — the C
/// writes the BARE `xsltGenericError` line (`%s:%s : no namespace bound to
/// prefix %s`, xsltutils.c:884-888) and the load SUCCEEDS. `diags` records it
/// at the element's position (the [`QNameSite::Plain`] shape, via
/// [`unbound_prefix_line`]); `None` = no sink (the include fold's recompute).
pub(super) fn space_qname(
    doc: &Document,
    node: NodeId,
    token: &str,
    diags: Option<&mut Vec<CompileDiag>>,
) -> Option<(String, Option<String>)> {
    if token.starts_with(':') {
        return Some((token.to_string(), None));
    }
    if let Some(local) = token.strip_prefix("xml:") {
        if local.is_empty() {
            return Some((token.to_string(), None));
        }
        return Some((local.to_string(), Some(XML_NS.to_string())));
    }
    match token.find(':') {
        None => Some((token.to_string(), None)),
        Some(idx) => {
            let prefix = &token[..idx];
            let local = &token[idx + 1..];
            match doc.resolve_namespace(node, prefix) {
                Some(href) => Some((local.to_string(), Some(href.to_string()))),
                None => {
                    if let Some(sink) = diags {
                        sink.push(diag_line_at(
                            doc,
                            node,
                            unbound_prefix_line(token, prefix, QNameSite::Plain),
                        ));
                    }
                    None
                }
            }
        }
    }
}
