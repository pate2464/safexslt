//! Import-chain resolution and the principal-document merge — the second
//! `impl Stylesheet` block, split out so the compile module stays small:
//! the import-precedence chain walk ([`Stylesheet::import_chain`]), the
//! chain-aware decimal-format lookup (`format-number()`'s third argument),
//! the per-field `XSLT_GET_IMPORT_*` merge for the output settings
//! ([`Stylesheet::effective_output`]), and the arena merge that folds import
//! and include styles into the principal stylesheet ([`Stylesheet::absorb`],
//! [`Stylesheet::refresh_docs`]).

use super::imports::{rebase_node_in_place, rebase_style, rebased_node};
use super::{DecimalFormat, OutputSettings, Places, RootKind, Stylesheet, TopLevelKind};
use crate::tree::{Document, NodeId};
use std::sync::Arc;

impl Stylesheet {
    /// [`Self::newer_from`] for the list of top-level elements with the included files in it.
    pub(super) fn first_newer_version(&self) -> Option<usize> {
        let mut before = 0;
        let found = self.count_to_newer_version(true, &mut before);
        found.then_some(before)
    }

    /// Count the elements in front of the first file that declares a newer version. An included
    /// file is parsed where its `xsl:include` stands (imports.c:265).
    fn count_to_newer_version(&self, principal: bool, before: &mut usize) -> bool {
        if self.newer_from == Some(0) {
            return true;
        }
        if self.kind == RootKind::LiteralResult {
            *before += self.registry.templates.len();
            return false;
        }
        let mut included = self.includes.iter();
        for &(kind, _) in &self.top_level {
            let include = kind == TopLevelKind::Include;
            if include
                && included
                    .next()
                    .is_some_and(|child| child.count_to_newer_version(false, before))
            {
                return true;
            }
            // The `xsl:include` elements of an included file are not in the list.
            if principal || !include {
                *before += 1;
            }
        }
        false
    }

    /// The import-precedence chain ([`xsltNextImport`], imports.c:297-310):
    /// this stylesheet first, then its imports in REVERSE document order
    /// (libxslt PREPENDS to `style->imports`, imports.c:173-174 — the LAST
    /// declared import has the highest precedence), each import followed by
    /// its own subtree (pre-order DFS). The runtime lookup walks this
    /// order and the FIRST matching style wins (pattern.c:2295-2488) —
    /// cross-style priority conflicts do not happen.
    pub fn import_chain(&self) -> Vec<&Stylesheet> {
        let mut out = Vec::new();
        self.push_chain(&mut out);
        out
    }

    fn push_chain<'a>(&'a self, out: &mut Vec<&'a Stylesheet>) {
        out.push(self);
        for imp in self.imports.iter().rev() {
            imp.push_chain(out);
        }
    }

    /// `xsltDecimalFormatGetByQName` (xslt.c:388-408) — the chain-aware
    /// lookup `format-number()`'s THIRD argument uses (functions.c:663).
    /// A NULL name (libxslt) answers with the style's OWN default; otherwise walk
    /// the import chain ([`Self::import_chain`] order) and take the FIRST
    /// (`nsUri`, `name`) match, skipping every DEFAULT (the C's walk starts at
    /// `style->decimalFormat->next`). Probes I1/I5 confirm an imported format is
    /// reachable; D2 confirms two formats may share a local name under different
    /// URIs.
    pub fn decimal_format_by_qname(
        &self,
        ns_uri: Option<&str>,
        name: Option<&str>,
    ) -> Option<&DecimalFormat> {
        let Some(name) = name else {
            // xslt.c:394-395 — `name == NULL` → the style's own default.
            return self.decimal_formats.first();
        };
        self.find_named_format(ns_uri, name)
    }

    /// The chain walk behind [`Self::decimal_format_by_qname`]: this style's
    /// named formats first, then each import (REVERSE document order — the
    /// `xsltNextImport` precedence) followed by its own subtree.
    fn find_named_format<'a>(
        &'a self,
        ns_uri: Option<&str>,
        name: &str,
    ) -> Option<&'a DecimalFormat> {
        for f in self.decimal_formats.iter().skip(1) {
            if ns_uri == f.ns_uri.as_deref() && f.name.as_deref() == Some(name) {
                return Some(f);
            }
        }
        for imp in self.imports.iter().rev() {
            if let Some(f) = imp.find_named_format(ns_uri, name) {
                return Some(f);
            }
        }
        None
    }

    /// The `XSLT_GET_IMPORT_PTR`/`XSLT_GET_IMPORT_INT` chain merge
    /// (imports.h:27/40) — libxslt reads the output settings through the
    /// import precedence chain: walk [`Self::import_chain`] (principal first,
    /// then imports in reverse document order) and take the FIRST style whose
    /// field is set, PER FIELD. The cascade fields are `encoding`, `method`,
    /// `doctype_public`, `doctype_system`, the RAW `version`, `standalone`,
    /// `indent` and `omit_xml_declaration` (transform.c:5905-5909,
    /// xsltutils.c:1588-1590/1660-1661/1751-1889). The raw `version` only
    /// feeds the html doctype ids (transform.c:5938/6124 — `xsltGetHTMLIDs`);
    /// the DECLARATION version stays the principal's own (`xmlNewDoc(style->
    /// version)`, transform.c:5986 — [`Stylesheet::version`] is NOT merged;
    /// probe H9: an imported version="1.1" still prints `<?xml version="1.0"?>`).
    ///
    /// NOT chain-read (stay principal-only): `method_uri` — the save-time "unknown output method"
    /// check reads `style->methodURI` directly (xsltutils.c:1578, so an import-only prefixed method
    /// does NOT trip it); `cdata_section` — transform.c:910/1015 read `ctxt->style->cdataSection`
    /// and `ctxt->style` is never swapped; `media_type` — never read. Probe-confirmed: G1-G4 +
    /// H1-H10 — H1: the LAST declared import wins (chain order), H1b: the principal wins over both
    /// imports, H6: a nested chain reaches the deepest style.
    pub fn effective_output(&self) -> OutputSettings {
        let mut out = OutputSettings::default();
        for style in self.import_chain() {
            let o = &style.output;
            if out.encoding.is_none() {
                out.encoding = o.encoding.clone();
            }
            if out.method.is_none() {
                out.method = o.method.clone();
            }
            if out.doctype_public.is_none() {
                out.doctype_public = o.doctype_public.clone();
            }
            if out.doctype_system.is_none() {
                out.doctype_system = o.doctype_system.clone();
            }
            if out.version.is_none() {
                out.version = o.version.clone();
            }
            if out.standalone.is_none() {
                out.standalone = o.standalone;
            }
            if out.indent.is_none() {
                out.indent = o.indent;
            }
            if out.omit_xml_declaration.is_none() {
                out.omit_xml_declaration = o.omit_xml_declaration;
            }
        }
        // Principal-only reads (see the doc comment above).
        out.method_uri = self.output.method_uri.clone();
        out.cdata_section = self.output.cdata_section.clone();
        out.media_type = self.output.media_type.clone();
        out
    }

    /// Append one style's document into `merged` at a fresh offset, rebase the
    /// NodeIds the style stores, then recurse into its own imports.
    ///
    /// The style's OWN arena is never read again once absorbed (an import style
    /// gets the merged `Arc` back, an include style is folded and dropped — only
    /// `doc.url` is read), so its nodes are MOVED, strings and all, instead of
    /// cloned: one less allocation per node over the whole closure. A document
    /// that is not uniquely owned falls back to the copy.
    pub(super) fn absorb(merged: &mut Document, style: &mut Stylesheet, places: &mut Places) {
        let offset = merged.nodes.len() as u32;
        places.add(offset, style);
        match Arc::get_mut(&mut style.doc) {
            Some(doc) => {
                for mut node in std::mem::take(&mut doc.nodes) {
                    rebase_node_in_place(&mut node, offset);
                    merged.nodes.push(node);
                }
            }
            None => {
                for node in &style.doc.nodes {
                    merged.nodes.push(rebased_node(node, offset));
                }
            }
        }
        rebase_style(style, offset);
        for imp in style.imports.iter_mut() {
            Stylesheet::absorb(merged, imp, places);
        }
        // Nested includes' documents are absorbed too (depth-first).
        // An include's OWN imports were pre-moved into the principal chain by
        // `flatten_include_imports`, so there is no double absorption; a nested
        // include's own imports are likewise gone from `inc.imports` when its
        // parent's absorption runs.
        for inc in style.includes.iter_mut() {
            Stylesheet::absorb(merged, inc, places);
        }
    }

    /// Give every CHAIN style the merged arena as its `doc` (recursively
    /// through its imports), so each Stylesheet's own rebased NodeIds resolve
    /// in it. [`Document::get`] panics on an out-of-range index, so a stale doc
    /// would be a live hazard, not merely untidy. The arena is SHARED by `Arc`
    /// — one clone of the whole merged arena per import style cost 18-36 ms on
    /// the DocBook sheets, and the nodes are identical for every chain style
    /// anyway; each style's own URL is in [`Stylesheet::doc_url`]. Include styles are NOT
    /// refreshed: an
    /// include is folded into its parent and then dropped, its fold resolves
    /// the rebased ids against the PARENT's merged arena, and nothing else ever
    /// reads an include style's doc.
    pub(super) fn refresh_docs(imports: &mut [Stylesheet], merged: &Arc<Document>) {
        for imp in imports.iter_mut() {
            imp.doc = Arc::clone(merged);
            Stylesheet::refresh_docs(&mut imp.imports, merged);
        }
    }

    /// The top-level `xsl:template` nodes, in document order.
    pub fn templates(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.top_level
            .iter()
            .filter(|&&(k, _)| k == TopLevelKind::Template)
            .map(|&(_, n)| n)
    }

    /// The top-level `xsl:output` nodes, in document order.
    pub fn outputs(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.top_level
            .iter()
            .filter(|&&(k, _)| k == TopLevelKind::Output)
            .map(|&(_, n)| n)
    }
}
