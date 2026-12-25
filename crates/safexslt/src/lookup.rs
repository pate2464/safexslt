//! Runtime template lookup: the port of libxslt's
//! `xsltGetTemplate` (pattern.c:2277-2492) and `xsltFindTemplate`
//! (imports.c:403), plus the built-in default-rule dispatch that runs when no
//! template matches (`xsltDefaultProcessOneNode`, transform.c:1895).
//!
//! [`get_template`] is the heart of XSLT template selection. Given a candidate
//! node and the mode it is applied in, it:
//! 1. looks up the NAMED pattern lists (`templatesHash`, keyed name + mode +
//!    modeURI) — the first match wins (the list is priority-sorted, ties
//!    later-first);
//! 2. looks up the GENERIC list for the node's kind (elemMatch / attrMatch /
//!    piMatch / commentMatch / textMatch / rootMatch) with the priority /
//!    position conflict loop (:2398-2410): an entry is tested only while it
//!    beats the current best — higher priority, or equal priority and a LATER
//!    stylesheet position;
//! 3. for document / text / PI / comment nodes, ALSO scans elemMatch
//!    (:2414-2447) — element-oriented patterns like `node()` can match those
//!    kinds too.
//!
//! Oracle probes confirmed every rule: the priority ordering (default priorities — `*`/`node()`
//! -0.5, `foo`/`@foo` 0, multi-step 0.5 — decide before position), the position tie-break on EQUAL
//! priority (named vs generic), within-bucket ordering (the later template sits at the head and
//! wins), document-node routing, and the built-in default rules (elements are NOT copied, text IS
//! copied, comments/PIs are dropped).
//!
//! The import loop (:2295 / :2487): both lookups
//! walk the precedence chain and the FIRST style that finds a template wins —
//! cross-style priority conflicts do NOT happen (`ret != NULL` returns out of
//! the C's `while (curstyle != NULL)` loop, pattern.c:2483-2485), so `priority`
//! and the position tie-break reset at every style step. The C's
//! `xsltGetTemplate(ctxt, node, style)` with a NON-NULL `style` is for `xsl:apply-imports`
//! (transform.c:4689). The `keyed_match` section
//! (:2449-2480): nodes carrying `XSLT_SOURCE_NODE_HAS_KEY`
//! scan [`TemplateRegistry::key`] through the same priority / position conflict
//! loop, and a stylesheet with key templates computes every pending key
//! definition first (via the [`KeyResolver`] the runtime passes).

use crate::matcher::{KeyResolver, MatchResult, test_comp_match_keys};
use crate::templates::{PatternEntry, TemplateRegistry, XSLT_PAT_NO_PRIORITY};
use crate::tree::{NodeId, NodeKind};
use safexslt_xpath::eval::{EvalError, FnResolver, Kind, Tree};

/// A template the lookups found: the index of the OWNING style in the import
/// precedence chain (`chain[0]` is the principal stylesheet — `import_chain()`)
/// and the index within that style's [`TemplateRegistry::templates`].
///
/// The owning style matters because a template's BODY, its inherited namespace
/// list and its extension / exclude prefixes all belong to the style that
/// DECLARED it (transform.c:2923 `templ->style`), not to the top stylesheet.
pub type MatchedTemplate = (usize, usize);

/// `xsltGetTemplate` (pattern.c:2277): find the template that applies to `node`
/// in the given mode, or None when nothing matches.
///
/// `chain` is the import precedence order (`Stylesheet::import_chain()`: the
/// principal style first, then each import's whole subtree, last-declared
/// imports first — `xsltNextImport`, imports.c:297-310). The FIRST style that
/// finds a template wins (pattern.c:2483-2485 returns out of the chain loop),
/// so cross-style priority conflicts do NOT happen: `priority` and the position
/// tie-break restart at every step.
///
/// `mode` / `mode_uri` are the mode the template is being applied in (None = no
/// mode); they key the named lookup and are compared against each pattern's
/// stamped mode. `context_size` / `proximity_position` are passed through to
/// [`test_comp_match`] . A pattern's
/// prefixes are NOT a parameter: each compiled pattern carries its
/// own in-scope list, `comp->nsList`.
/// A predicate that fails to EVALUATE is a NON-match: the walk
/// continues, and libxslt's XSLT_STATE_STOPPED (templates.c:98) is raised through
/// the xpath crate's PatternStopSink when a transform context is present — NOT
/// propagated as an [`Err`].
///
/// `tree` is the dispatch view: libxslt reads the candidate's
/// type/name off `node->type`/`node->name` itself, so a fragment candidate is
/// looked up against its OWNING document (the runtime passes a [`TreeSet`] over
/// the input + fragments).
#[allow(clippy::too_many_arguments)]
pub fn get_template(
    chain: &[&TemplateRegistry],
    tree: &dyn Tree,
    node: NodeId,
    mode: Option<&str>,
    mode_uri: Option<&str>,
    context_size: usize,
    proximity_position: usize,
) -> Result<Option<MatchedTemplate>, EvalError> {
    // No key resolver: keyed templates are never found (the runtime
    // passes the transform's resolver via get_template_keys). No function
    // resolver either (the runtime passes CtxtFns through the _keys
    // variant; registered functions inside a predicate raise UnknownFunction).
    // The walk_node pin is moot without a resolver — current() raises
    // UnknownFunction either way — so the candidate is passed.
    get_template_keys(
        chain,
        tree,
        node,
        node,
        mode,
        mode_uri,
        context_size,
        proximity_position,
        None,
        None,
    )
}

/// [`get_template`] with the key-table resolver: the `keyed_match`
/// section (:2449-2480) scans each style's `keyMatch` bucket for nodes carrying
/// `XSLT_SOURCE_NODE_HAS_KEY`, computing every pending key definition first
/// when the stylesheet has key templates and the definitions are still pending.
///
/// `funcs` is threaded into every [`test_comp_match_keys`] call — a `key()` / `generate-id()`
/// inside a match PREDICATE resolves through it (templates.c:80: the predicate runs on the
/// transform's `xpathCtxt`, whose function hash carries the XSLT registrations. None → they raise
/// UnknownFunction → a NON-match, with the STOPPED state raised through the PatternStopSink.
///
/// `walk_node` — the libxslt `tctxt->node` at match time (the node the
/// walk started from: the candidate's PARENT in a default walk, the candidate
/// itself under apply-templates, transform.c:5090). It reaches only the DIRECT
/// (consecutive-predicate) re-evaluation, where a `current()` answers it
/// (pattern.c:560-566 moves just `xpathCtxt->node`).
#[allow(clippy::too_many_arguments)]
pub fn get_template_keys(
    chain: &[&TemplateRegistry],
    tree: &dyn Tree,
    node: NodeId,
    walk_node: NodeId,
    mode: Option<&str>,
    mode_uri: Option<&str>,
    context_size: usize,
    proximity_position: usize,
    keys: Option<&dyn KeyResolver>,
    funcs: Option<&dyn FnResolver>,
) -> Result<Option<MatchedTemplate>, EvalError> {
    // The C's chain loop (pattern.c:2295-2492): `ret`/`priority` are per-style,
    // and a hit returns out of the loop — the first style in precedence order
    // that matches wins, with NO conflict against another style's templates.
    for (style_pos, registry) in chain.iter().enumerate() {
        match lookup_style(
            registry,
            tree,
            node,
            walk_node,
            mode,
            mode_uri,
            context_size,
            proximity_position,
            keys,
            funcs,
        )? {
            StyleLookup::Found(idx) => return Ok(Some((style_pos, idx))),
            StyleLookup::None => {}
            StyleLookup::Abort => return Ok(None),
        }
    }
    Ok(None)
}

/// One style's share of [`get_template_keys`] — the whole body of the C's
/// per-style loop, with `priority` starting at [`XSLT_PAT_NO_PRIORITY`] and
/// `ret` NULL (pattern.c:2296-2297 / :2282-2283).
#[allow(clippy::too_many_arguments)]
fn lookup_style(
    registry: &TemplateRegistry,
    tree: &dyn Tree,
    node: NodeId,
    walk_node: NodeId,
    mode: Option<&str>,
    mode_uri: Option<&str>,
    context_size: usize,
    proximity_position: usize,
    keys: Option<&dyn KeyResolver>,
    funcs: Option<&dyn FnResolver>,
) -> Result<StyleLookup, EvalError> {
    let kind = tree.kind(node);
    let mut ret: Option<usize> = None;
    let mut priority: f32 = XSLT_PAT_NO_PRIORITY;

    // --- named-list lookup (:2298-2350) ------------------------------------
    // The templatesHash is selected by node type (:2302-2332): an element
    // contributes its name UNLESS the name starts with a space (those route to
    // rootMatch in the generic section); an attribute / PI contributes its
    // (local) name; document / text / namespace / comment contribute none. The
    // C's `default: return(NULL)` arm is unreachable — every node kind is listed.
    let mut name: Option<String> = None;
    match kind {
        Kind::Element => {
            let n = tree.name(node);
            if !n.starts_with(' ') {
                name = Some(n);
            }
        }
        Kind::Attribute | Kind::Pi => name = Some(tree.name(node)),
        // Entity references contribute no name (an undeclared tolerated one is
        // never a template match target).
        Kind::Root | Kind::Text | Kind::Namespace | Kind::Comment | Kind::EntityRef => {}
    }
    if let Some(name) = name {
        let key = (name, mode.map(str::to_string), mode_uri.map(str::to_string));
        if let Some(list) = registry.by_name.get(&key) {
            // First match wins — the list is priority-sorted, ties later-first.
            for entry in list {
                // The work guard pins the matcher's candidate work (crate::work).
                #[cfg(debug_assertions)]
                crate::work::note_match_tried();
                match test_comp_match_keys(
                    tree,
                    &entry.comp,
                    node,
                    walk_node,
                    mode,
                    mode_uri,
                    context_size,
                    proximity_position,
                    // Template patterns compile with XML_XPATH_NOVAR
                    // (pattern.c:2080-2081) — a `$var` is a LOAD error there,
                    // so no variable resolver is installed.
                    None,
                    keys,
                    funcs,
                )? {
                    MatchResult::Yes => {
                        ret = Some(entry.template);
                        priority = entry.comp.priority;
                        break;
                    }
                    MatchResult::No | MatchResult::Error => {}
                }
            }
        }
    }

    // --- generic list (:2353-2410) -----------------------------------------
    let generic: Option<&[PatternEntry]> = match kind {
        Kind::Element => {
            if tree.name(node).starts_with(' ') {
                Some(&registry.root)
            } else {
                Some(&registry.elem)
            }
        }
        Kind::Attribute => Some(&registry.attr),
        Kind::Pi => Some(&registry.pi),
        Kind::Root => Some(&registry.root),
        Kind::Text => Some(&registry.text),
        Kind::Comment => Some(&registry.comment),
        // Namespace declarations and entity references match no template.
        Kind::Namespace | Kind::EntityRef => None,
    };
    if let Some(list) = generic {
        scan_conflict(
            registry,
            tree,
            list,
            node,
            walk_node,
            mode,
            mode_uri,
            context_size,
            proximity_position,
            keys,
            funcs,
            &mut ret,
            &mut priority,
        )?;
    }

    // --- second elemMatch scan (:2411-2447) --------------------------------
    // "Some of the tests for elements can also apply to documents": document /
    // text / PI / comment nodes ALSO scan elemMatch, so element-oriented
    // patterns (e.g. `node()`) can match those kinds. (Document / text take the
    // first branch, PI / comment the second — the bodies are identical.)
    if matches!(kind, Kind::Root | Kind::Text | Kind::Pi | Kind::Comment) {
        scan_conflict(
            registry,
            tree,
            &registry.elem,
            node,
            walk_node,
            mode,
            mode_uri,
            context_size,
            proximity_position,
            keys,
            funcs,
            &mut ret,
            &mut priority,
        )?;
    }

    // --- keyed_match (:2449-2480) ------------------------------------------
    // A node carrying XSLT_SOURCE_NODE_HAS_KEY (set while a key table is built,
    // keys.c:842) scans the stylesheet's keyMatch templates through the same
    // priority / position conflict loop. Otherwise, when any stylesheet in the
    // chain has key templates AND key definitions are still pending for this
    // document, compute them all and re-test the flag; a compute failure
    // aborts the lookup entirely (`goto error` → NULL, discarding `ret` —
    // unreachable for an input-document candidate, see KeyResolver).
    if let Some(k) = keys {
        let mut has_key = k.node_has_key(node);
        if !has_key && k.has_templ_key_patterns() && k.keys_pending() {
            // A failing key definition propagates its Err here (the
            // XSLT_STATE_STOPPED equivalent) so the lookup fails the transform.
            if !k.compute_all_keys(node)? {
                return Ok(StyleLookup::Abort);
            }
            has_key = k.node_has_key(node);
        }
        if has_key {
            scan_conflict(
                registry,
                tree,
                &registry.key,
                node,
                walk_node,
                mode,
                mode_uri,
                context_size,
                proximity_position,
                keys,
                funcs,
                &mut ret,
                &mut priority,
            )?;
        }
    }

    match ret {
        Some(idx) => Ok(StyleLookup::Found(idx)),
        None => Ok(StyleLookup::None),
    }
}

/// One style's outcome in the chain loop — the C's `ret` at the end of a
/// per-style iteration (pattern.c:2483-2491).
enum StyleLookup {
    /// A template matched in this style (its index in the style's registry).
    Found(usize),
    /// Nothing matched — walk to the next style in precedence order.
    None,
    /// `goto error` (:2474) — a key computation failed: the WHOLE lookup
    /// returns NULL, discarding anything found so far and skipping the rest of
    /// the chain.
    Abort,
}

/// One generic-list scan with the priority / position conflict loop
/// (:2398-2410, :2418-2430, :2434-2446 — the three copies are identical). An
/// entry is tested only while it beats the current best: higher priority, or
/// equal priority and a LATER stylesheet position. The lists are priority-sorted
/// (ties later-first), so the first entry that beats AND matches wins; once an
/// entry fails to beat, none of the rest can either, and the scan stops.
#[allow(clippy::too_many_arguments)]
fn scan_conflict(
    registry: &TemplateRegistry,
    tree: &dyn Tree,
    list: &[PatternEntry],
    node: NodeId,
    walk_node: NodeId,
    mode: Option<&str>,
    mode_uri: Option<&str>,
    context_size: usize,
    proximity_position: usize,
    keys: Option<&dyn KeyResolver>,
    funcs: Option<&dyn FnResolver>,
    ret: &mut Option<usize>,
    priority: &mut f32,
) -> Result<(), EvalError> {
    for entry in list {
        let beats = match *ret {
            None => true,
            Some(r) => {
                entry.comp.priority > *priority
                    || (entry.comp.priority == *priority
                        && registry.templates[entry.template].position
                            > registry.templates[r].position)
            }
        };
        if !beats {
            break;
        }
        // The work guard pins the matcher's candidate work (crate::work).
        #[cfg(debug_assertions)]
        crate::work::note_match_tried();
        match test_comp_match_keys(
            tree,
            &entry.comp,
            node,
            walk_node,
            mode,
            mode_uri,
            context_size,
            proximity_position,
            // NOVAR for template patterns (pattern.c:2080-2081) — see above.
            None,
            keys,
            funcs,
        )? {
            MatchResult::Yes => {
                *ret = Some(entry.template);
                *priority = entry.comp.priority;
                break;
            }
            MatchResult::No | MatchResult::Error => {}
        }
    }
    Ok(())
}

/// `xsltFindTemplate` (imports.c:403): find a NAMED template (for
/// `xsl:call-template`), walking the import precedence chain and returning the
/// OWNING style's position plus its index in [`TemplateRegistry::templates`],
/// or None when no template in the chain carries that (name, nameURI). The
/// FIRST style that declares the name wins (imports.c:415-421 — the
/// `namedTemplates` hash lookup per style), and a NULL name returns None (the
/// C's `name == NULL` guard, imports.c:411).
pub fn find_template(
    chain: &[&TemplateRegistry],
    name: &str,
    name_uri: Option<&str>,
) -> Option<MatchedTemplate> {
    let key = (name.to_string(), name_uri.map(str::to_string));
    for (style_pos, registry) in chain.iter().enumerate() {
        if let Some(&idx) = registry.named.get(&key) {
            return Some((style_pos, idx));
        }
    }
    None
}

/// What the built-in template rules do for one node when NO registered template
/// matches — the dispatch of `xsltDefaultProcessOneNode` (transform.c:1895).
/// The XSLT 1.0 built-in rules are:
///
/// ```text
/// <xsl:template match="*|/">        <xsl:apply-templates/>      </xsl:template>
/// <xsl:template match="text()|@*">  <xsl:value-of select="."/>  </xsl:template>
/// <xsl:template match="comment()">                       (do nothing)</xsl:template>
/// <xsl:template match="processing-instruction()">        (do nothing)</xsl:template>
/// ```
///
/// Note the surprises the oracle probes confirmed: an element with no matching
/// template is NOT copied (only its children are processed), a comment / PI is
/// DROPPED, and text / attribute values ARE copied. The result-tree mechanics
/// (copying text, recursing into children, the depth limit) are the engine's job; this only
/// decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefaultAction {
    /// Document / element: process the node's children (`apply-templates`).
    ApplyTemplates,
    /// Text / attribute: copy the node's text into the result. For an attribute
    /// that is its value (the first text child, transform.c:1943-1967).
    CopyText,
    /// Comment / PI / namespace declaration: nothing — dropped (transform.c:1968).
    Skip,
}

/// The built-in default rule for a node of kind `kind`.
pub fn default_action(kind: NodeKind) -> DefaultAction {
    match kind {
        NodeKind::Root | NodeKind::Element => DefaultAction::ApplyTemplates,
        NodeKind::Text | NodeKind::Attribute => DefaultAction::CopyText,
        // An entity reference is dropped like comment/PI/ns-decl — the built-in
        // rules never copy it.
        NodeKind::Comment | NodeKind::Pi | NodeKind::Namespace | NodeKind::EntityRef => {
            DefaultAction::Skip
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile::Stylesheet;
    use crate::parse::parse;
    use crate::tree::Document;

    const XSLT_NS: &str = "http://www.w3.org/1999/XSL/Transform";

    fn sheet(body: &str) -> String {
        format!(
            r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="{XSLT_NS}" xmlns:p="urn:p">
{body}
</xsl:stylesheet>
"#
        )
    }

    fn compile(xsl: &str) -> Stylesheet {
        let doc = parse(xsl.as_bytes()).unwrap();
        Stylesheet::compile(doc).unwrap()
    }

    fn src(xml: &str) -> Document {
        parse(xml.as_bytes()).unwrap()
    }

    fn find_el(doc: &Document, name: &str) -> NodeId {
        doc.document_order()
            .iter()
            .copied()
            .find(|&n| doc.get(n).kind == NodeKind::Element && doc.get(n).name == name)
            .expect("element present")
    }

    fn find_of_kind(doc: &Document, kind: NodeKind) -> NodeId {
        doc.document_order()
            .iter()
            .copied()
            .find(|&n| doc.get(n).kind == kind)
            .expect("node of kind present")
    }

    #[test]
    fn named_template_lookup() {
        let s = compile(&sheet(r#"  <xsl:template match="foo">x</xsl:template>"#));
        let doc = src("<r><foo/></r>");
        let foo = find_el(&doc, "foo");
        let idx = get_template(&[&s.registry], &doc, foo, None, None, 1, 1).unwrap();
        assert_eq!(idx, Some((0, 0)));
        // a different element does not match
        let bar = find_el(&doc, "r");
        let idx2 = get_template(&[&s.registry], &doc, bar, None, None, 1, 1).unwrap();
        assert_eq!(idx2, None);
    }

    #[test]
    fn generic_elem_lookup() {
        // `*` → elemMatch (priority -0.5); matches any element.
        let s = compile(&sheet(r#"  <xsl:template match="*">x</xsl:template>"#));
        let doc = src("<r><foo/></r>");
        let foo = find_el(&doc, "foo");
        let idx = get_template(&[&s.registry], &doc, foo, None, None, 1, 1).unwrap();
        assert_eq!(idx, Some((0, 0)));
        // the document root is NOT matched by `*`
        let idx2 = get_template(&[&s.registry], &doc, doc.root(), None, None, 1, 1).unwrap();
        assert_eq!(idx2, None);
    }

    #[test]
    fn priority_decides_named_vs_generic() {
        // Probe A1/A2: priority decides before position.
        let s = compile(&sheet(
            r#"  <xsl:template match="foo">A</xsl:template>
  <xsl:template match="*" priority="2">B</xsl:template>"#,
        ));
        let doc = src("<r><foo/></r>");
        let foo = find_el(&doc, "foo");
        // generic priority 2 beats named priority 0
        let idx = get_template(&[&s.registry], &doc, foo, None, None, 1, 1).unwrap();
        assert_eq!(idx, Some((0, 1)));

        // Reverse: named priority 2 beats generic (default -0.5).
        let s2 = compile(&sheet(
            r#"  <xsl:template match="foo" priority="2">A</xsl:template>
  <xsl:template match="*">B</xsl:template>"#,
        ));
        let idx2 = get_template(&[&s2.registry], &doc, foo, None, None, 1, 1).unwrap();
        assert_eq!(idx2, Some((0, 0)));
    }

    #[test]
    fn position_tiebreak_named_vs_generic() {
        // Probe P1/P2: on EQUAL priority the LATER stylesheet position wins.
        // named (pos 0) vs generic (pos 1) → later generic wins.
        let s = compile(&sheet(
            r#"  <xsl:template match="foo" priority="0">A</xsl:template>
  <xsl:template match="*" priority="0">B</xsl:template>"#,
        ));
        let doc = src("<r><foo/></r>");
        let foo = find_el(&doc, "foo");
        let idx = get_template(&[&s.registry], &doc, foo, None, None, 1, 1).unwrap();
        assert_eq!(idx, Some((0, 1)));

        // generic (pos 0) vs named (pos 1) → later named wins.
        let s2 = compile(&sheet(
            r#"  <xsl:template match="*" priority="0">B</xsl:template>
  <xsl:template match="foo" priority="0">A</xsl:template>"#,
        ));
        let idx2 = get_template(&[&s2.registry], &doc, foo, None, None, 1, 1).unwrap();
        assert_eq!(idx2, Some((0, 1)));
    }

    #[test]
    fn within_bucket_later_at_head_wins() {
        // Probe P3/P4: two elemMatch patterns, equal priority — the later
        // template is head-inserted and wins (the first list entry is tested).
        let s = compile(&sheet(
            r#"  <xsl:template match="node()" priority="0">A</xsl:template>
  <xsl:template match="*" priority="0">B</xsl:template>"#,
        ));
        let doc = src("<r><foo/></r>");
        let foo = find_el(&doc, "foo");
        let idx = get_template(&[&s.registry], &doc, foo, None, None, 1, 1).unwrap();
        assert_eq!(idx, Some((0, 1))); // `*` (later) is at the head
    }

    #[test]
    fn mode_filtering() {
        let s = compile(&sheet(
            r#"  <xsl:template match="foo">A</xsl:template>
  <xsl:template match="foo" mode="m">B</xsl:template>"#,
        ));
        let doc = src("<r><foo/></r>");
        let foo = find_el(&doc, "foo");
        // no mode → the mode-less template
        let idx = get_template(&[&s.registry], &doc, foo, None, None, 1, 1).unwrap();
        assert_eq!(idx, Some((0, 0)));
        // mode "m" → the mode template
        let idx2 = get_template(&[&s.registry], &doc, foo, Some("m"), None, 1, 1).unwrap();
        assert_eq!(idx2, Some((0, 1)));
    }

    #[test]
    fn named_attribute_lookup() {
        // `@x` → ATTR with value → named list "x".
        let s = compile(&sheet(r#"  <xsl:template match="@x">A</xsl:template>"#));
        let doc = src(r#"<r x="v"/>"#);
        let r = find_el(&doc, "r");
        let attr = doc.attributes(r)[0];
        let idx = get_template(&[&s.registry], &doc, attr, None, None, 1, 1).unwrap();
        assert_eq!(idx, Some((0, 0)));
    }

    #[test]
    fn attr_generic_lookup() {
        // `@*` → ATTR without value → attrMatch.
        let s = compile(&sheet(r#"  <xsl:template match="@*">A</xsl:template>"#));
        let doc = src(r#"<r x="v"/>"#);
        let r = find_el(&doc, "r");
        let attr = doc.attributes(r)[0];
        let idx = get_template(&[&s.registry], &doc, attr, None, None, 1, 1).unwrap();
        assert_eq!(idx, Some((0, 0)));
    }

    #[test]
    fn text_and_comment_lookup() {
        let s = compile(&sheet(
            r#"  <xsl:template match="text()">T</xsl:template>
  <xsl:template match="comment()">C</xsl:template>"#,
        ));
        let doc = src("<r>hi<!--c--></r>");
        let text = find_of_kind(&doc, NodeKind::Text);
        let idx = get_template(&[&s.registry], &doc, text, None, None, 1, 1).unwrap();
        assert_eq!(idx, Some((0, 0)));
        let comment = find_of_kind(&doc, NodeKind::Comment);
        let idx2 = get_template(&[&s.registry], &doc, comment, None, None, 1, 1).unwrap();
        assert_eq!(idx2, Some((0, 1)));
    }

    #[test]
    fn node_template_matches_text_via_second_scan() {
        // node() → elemMatch. A text node scans textMatch (empty) THEN elemMatch
        // (:2414-2447), so node() matches the text node.
        let s = compile(&sheet(r#"  <xsl:template match="node()">N</xsl:template>"#));
        let doc = src("<r>hi</r>");
        let text = find_of_kind(&doc, NodeKind::Text);
        let idx = get_template(&[&s.registry], &doc, text, None, None, 1, 1).unwrap();
        assert_eq!(idx, Some((0, 0)));
    }

    #[test]
    fn document_node_lookup() {
        // "/" → rootMatch; matches the document node.
        let s = compile(&sheet(r#"  <xsl:template match="/">D</xsl:template>"#));
        let doc = src("<r/>");
        let idx = get_template(&[&s.registry], &doc, doc.root(), None, None, 1, 1).unwrap();
        assert_eq!(idx, Some((0, 0)));
        // node() does NOT match the document node (probe: Node op rejects root).
        let s2 = compile(&sheet(r#"  <xsl:template match="node()">N</xsl:template>"#));
        let idx2 = get_template(&[&s2.registry], &doc, doc.root(), None, None, 1, 1).unwrap();
        assert_eq!(idx2, None);
    }

    #[test]
    fn leading_space_element_routes_to_root() {
        // An element whose name starts with a space routes to rootMatch
        // (:2358-2359), not elemMatch — and the Root op matches it (:642).
        let s = compile(&sheet(
            r#"  <xsl:template match="/">D</xsl:template>
  <xsl:template match="*">G</xsl:template>"#,
        ));
        let mut doc = Document::new();
        let root = doc.root();
        let spacey = doc.new_element(root, " foo");
        // rootMatch finds "/" (Root op matches a leading-space element);
        // `*` (elemMatch) is never scanned for this node.
        let idx = get_template(&[&s.registry], &doc, spacey, None, None, 1, 1).unwrap();
        assert_eq!(idx, Some((0, 0)));
    }

    #[test]
    fn no_match_returns_none() {
        let s = compile(&sheet(r#"  <xsl:template match="bar">B</xsl:template>"#));
        let doc = src("<r><foo/></r>");
        let foo = find_el(&doc, "foo");
        let idx = get_template(&[&s.registry], &doc, foo, None, None, 1, 1).unwrap();
        assert_eq!(idx, None);
    }

    #[test]
    fn predicate_eval_failure_is_a_non_match() {
        // A pattern with an undefined-prefix predicate fails to
        // EVALUATE, but the failure is now a NON-match, not a propagated Err:
        // `test_predicate_match_keys` answers Ok(false) (the per-candidate walk
        // CONTINUES) and the STOPPED state is raised through the xpath crate's
        // PatternStopSink (templates.c:98), which this resolver-less call does
        // not carry. So `get_template` answers Ok(None).
        let s = compile(&sheet(
            r#"  <xsl:template match="foo[q:b]">X</xsl:template>"#,
        ));
        let doc = src("<r><foo/></r>");
        let foo = find_el(&doc, "foo");
        assert!(
            get_template(&[&s.registry], &doc, foo, None, None, 1, 1)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn find_named_template() {
        let s = compile(&sheet(
            r#"  <xsl:template name="x">X</xsl:template>
  <xsl:template name="p:y">Y</xsl:template>"#,
        ));
        assert_eq!(find_template(&[&s.registry], "x", None), Some((0, 0)));
        assert_eq!(
            find_template(&[&s.registry], "y", Some("urn:p")),
            Some((0, 1))
        );
        assert_eq!(find_template(&[&s.registry], "z", None), None);
        // the same local name with a different (absent) URI is not found
        assert_eq!(find_template(&[&s.registry], "y", None), None);
    }

    #[test]
    fn chain_lookup_first_style_wins() {
        // Two registries walked in precedence order — the FIRST style
        // that matches wins, with NO cross-style priority conflict (pattern.c:
        // 2483-2485 returns out of the chain loop). The import's higher-priority
        // `*` must NOT beat the principal's `foo`.
        let a = compile(&sheet(r#"  <xsl:template match="foo">A</xsl:template>"#));
        let b = compile(&sheet(
            r#"  <xsl:template match="*" priority="9">B</xsl:template>"#,
        ));
        let doc = src("<r><foo/></r>");
        let foo = find_el(&doc, "foo");
        let chain: [&TemplateRegistry; 2] = [&a.registry, &b.registry];
        assert_eq!(
            get_template(&chain, &doc, foo, None, None, 1, 1).unwrap(),
            Some((0, 0))
        );
        // Reversed order → the second style's template wins.
        let reversed: [&TemplateRegistry; 2] = [&b.registry, &a.registry];
        assert_eq!(
            get_template(&reversed, &doc, foo, None, None, 1, 1).unwrap(),
            Some((0, 0))
        );
        // A style with NO match is skipped and the lookup continues.
        let empty = compile(&sheet(""));
        let chain2: [&TemplateRegistry; 2] = [&empty.registry, &a.registry];
        assert_eq!(
            get_template(&chain2, &doc, foo, None, None, 1, 1).unwrap(),
            Some((1, 0))
        );
        // find_template walks the chain too — first style declaring the name.
        let named_a = compile(&sheet(r#"  <xsl:template name="n">A</xsl:template>"#));
        let named_b = compile(&sheet(r#"  <xsl:template name="n">B</xsl:template>"#));
        let chain3: [&TemplateRegistry; 2] = [&named_a.registry, &named_b.registry];
        assert_eq!(find_template(&chain3, "n", None), Some((0, 0)));
        let chain4: [&TemplateRegistry; 2] = [&empty.registry, &named_b.registry];
        assert_eq!(find_template(&chain4, "n", None), Some((1, 0)));
    }

    #[test]
    fn default_action_dispatch() {
        assert_eq!(
            default_action(NodeKind::Root),
            DefaultAction::ApplyTemplates
        );
        assert_eq!(
            default_action(NodeKind::Element),
            DefaultAction::ApplyTemplates
        );
        assert_eq!(default_action(NodeKind::Text), DefaultAction::CopyText);
        assert_eq!(default_action(NodeKind::Attribute), DefaultAction::CopyText);
        assert_eq!(default_action(NodeKind::Comment), DefaultAction::Skip);
        assert_eq!(default_action(NodeKind::Pi), DefaultAction::Skip);
        assert_eq!(default_action(NodeKind::Namespace), DefaultAction::Skip);
    }
}
