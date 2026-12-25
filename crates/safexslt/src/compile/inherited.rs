//! The template's inherited namespace list — `xsltGetInheritedNsList`
//! (xslt.c:1111-1182): the declarations the template's literal result elements
//! pick up when they are copied (transform.c:2924-2931, gated on
//! `templ->inheritedNs != NULL`). libxslt computes the list ONCE at the
//! template's registration (xslt.c:5419, cached on `templ->inheritedNs`,
//! xsltInternals.h:281-282) with the extension tokens and the excluded hrefs
//! in effect while the body is PARSED — the registration-position cut
//! [`Stylesheet::ext_tokens`] / [`Stylesheet::exclude_ns_upto`] model.
//!
//! The fill runs at the END of the compile ([`Stylesheet::fill_inherited_ns`],
//! called from `compile_at`): registration happens inside `compile_inner`, but
//! the include folds rebuild the registries and rebase the NodeIds after that,
//! so the list is only final once the folds are done. The result is a pure
//! function of the template's `elem` and the style's cut at that position —
//! all invariant during the transform — so caching it per template is exactly
//! what the per-apply call computed, minus the recomputation.

use super::*;
use crate::pattern::NsList;

/// `xsltGetInheritedNsList` (xslt.c:1111): the namespace declarations a
/// template inherits. Walks UP from the template element, collecting each
/// ancestor element's declarations, skipping the XSLT namespace (:1128), the
/// registered EXTENSION prefixes (:1131-1133), the
/// EXCLUDED hrefs (:1139-1142, `style->exclPrefixTab` holds URIs)
/// and shadowed bindings (:1146-1150 — innermost wins). The exclusion check
/// sits BEFORE the shadowing dedup and `goto skip_ns` fires: an excluded
/// declaration never claims its prefix (probe ctrlB: the default decl is
/// dropped from the inherited list; probed A1/B1-ctrlC: excluded prefixes
/// do not leak onto first-level LREs). Returns `(prefix, href)` pairs;
/// prefix `""` is the default namespace. Empty for a literal-result template
/// (its elem is the document node, which has no ancestors).
pub(crate) fn inherited_namespaces(
    doc: &Document,
    elem: NodeId,
    ext_prefixes: &[String],
    exclude_ns: &[String],
) -> Vec<(String, String)> {
    let mut result: Vec<(String, String)> = Vec::new();
    let mut prefixes: Vec<String> = Vec::new();
    let mut cur = Some(elem);
    while let Some(node) = cur {
        if doc.get(node).kind == NodeKind::Element {
            for &ns in doc.namespace_declarations(node) {
                let ns_node = doc.get(ns);
                let href = ns_node.value.clone().unwrap_or_default();
                // :1128-1129 — the XSLT namespace is already excluded.
                if href == XSLT_NS {
                    continue;
                }
                // :1131-1133 — a declaration whose prefix is a registered
                // extension token is NOT inherited (bug-220: `<r>` must not
                // carry xmlns:ext). The C guard requires `cur->prefix != NULL`
                // — our tree stores the default-ns declaration with prefix "",
                // which is therefore never skipped.
                let prefix = ns_node.name.clone();
                if !prefix.is_empty() && ext_prefixes.contains(&prefix) {
                    continue;
                }
                // :1139-1142 — the excluded namespaces. Href-based
                // (exclPrefixTab holds URIs, resolved from the root's tokens),
                // checked BEFORE the shadowing dedup: an excluded declaration
                // never claims its prefix (the C's `goto skip_ns`).
                if exclude_ns.contains(&href) {
                    continue;
                }
                // :1146-1150 — skip shadowed bindings (innermost wins).
                if prefixes.contains(&prefix) {
                    continue;
                }
                prefixes.push(prefix.clone());
                // One without a namespace only hides others.
                if ns_node.value.is_some() {
                    result.push((prefix, href));
                }
            }
        }
        cur = doc.parent(node);
    }
    result
}

impl Stylesheet {
    /// The extension-prefix TOKENS in effect while the body rooted at `node` is
    /// parsed — a PREFIX of [`Self::extension_prefixes`], cut at the node's
    /// registration boundary ([`Self::ext_upto`]). A node that is not on the
    /// spine (a style's own literal-result root's implicit template, or a chain
    /// style's definition folded in from elsewhere) sees all of them.
    pub fn ext_tokens(&self, node: NodeId) -> &[String] {
        let upto = self
            .ext_upto
            .get(&node)
            .map(|u| (*u as usize).min(self.extension_prefixes.len()))
            .unwrap_or(self.extension_prefixes.len());
        &self.extension_prefixes[..upto]
    }

    /// The excluded HREFs in effect while the body rooted at `node` is parsed —
    /// a PREFIX of [`Self::exclude_ns`] cut at the node's registration boundary
    /// ([`Self::excl_upto`]), exactly like [`Self::ext_tokens`]. libxslt's
    /// exclusion stack accumulates across includes and is never popped
    /// (imports.c:259-263), so `xsltGetInheritedNsList` (xslt.c:5419, run at the
    /// template's parse) sees only the hrefs pushed by the includes parsed
    /// BEFORE the template. A node that is not on the spine sees all of them.
    pub fn exclude_ns_upto(&self, node: NodeId) -> &[String] {
        let upto = self
            .excl_upto
            .get(&node)
            .map(|u| (*u).min(self.exclude_ns.len()))
            .unwrap_or(self.exclude_ns.len());
        &self.exclude_ns[..upto]
    }

    /// Fill every registered template's `inherited_ns` — the compile-time
    /// counterpart of libxslt's registration-time `xsltGetInheritedNsList`
    /// (xslt.c:5419, cached on `templ->inheritedNs`, read per apply at
    /// transform.c:2924-2931). Runs ONCE at the end of `compile_at`, after the
    /// include folds have rebuilt the registries and rebased the NodeIds, so
    /// each template sees the extension/exclusion cut in effect at ITS
    /// registration position. Recurses into the import chain (a chain style's
    /// includes were folded after its own compile).
    pub(super) fn fill_inherited_ns(&mut self) {
        // The elems first: `ext_tokens`/`exclude_ns_upto` borrow `self` while
        // the assignment below needs `&mut self.registry`.
        let elems: Vec<NodeId> = self.registry.templates.iter().map(|t| t.elem).collect();
        // Neighbours without declarations of their own have the same list, unless a file was included between them.
        let mut last: Option<(Option<NodeId>, usize, usize, NsList)> = None;
        for (i, &elem) in elems.iter().enumerate() {
            let ext = self.ext_tokens(elem);
            let excl = self.exclude_ns_upto(elem);
            let parent = self.doc.parent(elem);
            let own = !self.doc.namespace_declarations(elem).is_empty();
            let list = match &last {
                Some((above, tokens, hrefs, list))
                    if !own && *above == parent && *tokens == ext.len() && *hrefs == excl.len() =>
                {
                    Arc::clone(list)
                }
                _ => NsList::from(inherited_namespaces(&self.doc, elem, ext, excl)),
            };
            if !own {
                last = Some((parent, ext.len(), excl.len(), Arc::clone(&list)));
            }
            self.registry.templates[i].inherited_ns = list;
        }
        for imp in &mut self.imports {
            imp.fill_inherited_ns();
        }
    }
}
