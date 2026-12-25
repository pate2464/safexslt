//! The pass that cleans a stylesheet before it is compiled: blank text nodes and `xsl:text` (xslt.c, `xsltPreprocessStylesheet`).

use super::*;

/// `xmlNodeGetSpacePreserve` (libxml2 2.11.9 tree.c:5252): walk up from `node`
/// (an element); the FIRST `xml:space` attribute found decides — "preserve" →
/// true, "default" → false, any other value keeps walking; nothing found →
/// -1, which the preprocessing's `!= 1` test treats as "not preserved".
/// Used to decide whether a whitespace-only text node survives preprocessing.
pub(crate) fn space_preserve(doc: &Document, node: NodeId) -> bool {
    let mut cur = Some(node);
    while let Some(n) = cur {
        if let Some(preserved) = own_space(doc, n) {
            return preserved;
        }
        cur = doc.parent(n);
    }
    false
}

/// What the `xml:space` attribute of `node` itself says: whether space is preserved. `None` without a valid one.
pub(crate) fn own_space(doc: &Document, node: NodeId) -> Option<bool> {
    if doc.get(node).kind != NodeKind::Element {
        return None;
    }
    let mut attributes = doc.attributes(node).iter().map(|&a| (a, doc.get(a)));
    attributes.find_map(|(id, a)| {
        if a.name != "space" || doc.namespace_uri(id) != Some(XML_NS) {
            return None;
        }
        match a.value.as_deref() {
            Some("preserve") => Some(true),
            Some("default") => Some(false),
            _ => None,
        }
    })
}

/// `xsltPreprocessStylesheet` (xslt.c:3487), called on the root element by
/// `xsltParseStylesheetProcess` (xslt.c:6495) BEFORE the top-level scan:
///
/// * comments and PIs are removed (xslt.c:3631-3634 — every node that is
///   neither an element nor text; CDATA cannot occur because the parser
///   merges it into text under NOCDATA);
/// * whitespace-only text nodes are removed UNLESS an ancestor of their
///   parent carries `xml:space="preserve"` (xslt.c:3613-3617);
/// * `xsl:text` children are skipped verbatim (xslt.c:3558-3561);
/// * children of a FOREIGN top-level element are skipped ONLY when its URI is
///   NOT a declared extension (xslt.c:3642-3646 → `xsltCheckExtURI`,
///   extensions.c:1256, which walks `style->nsDefs` comparing HREFs):
///   the check requires the child to have a namespace binding and the parent
///   to be the `xsl:stylesheet` root. A URI registered through the root's
///   `extension-element-prefixes` (`ext_uris`, resolved BEFORE the walk,
///   xslt.c:6488 vs 6495) KEEPS its content preprocessed — a `func:function`
///   body with the prefix declared loses its blank text/comments/PIs. An
///   undefined-prefix top-level element (ns == None) does NOT match the check,
///   so its children are preprocessed normally.
/// * ORDER (xslt.c:3556-3610): the per-node exclude push and the decl-move run
///   BEFORE the foreign-skip check, and a push > 0 recurses into the children
///   REGARDLESS of the check (xslt.c:3605-3610) — so even a skipped foreign
///   top-level element relocates its excluded declarations onto the root.
/// * exclude-result-prefixes: every non-XSLT element pushes its
///   `xsl:exclude-result-prefixes` hrefs onto a scoped stack (xslt.c:3564), and
///   the decl-move (xslt.c:3567-3599) relocates the excluded declarations off
///   every NON-ROOT element onto the stylesheet root. The stack is seeded with
///   the root-level table (`exclude_ns`) and popped when each element's subtree
///   is done, so a per-node exclusion applies to the element's own declarations
///   and to its descendants, but NOT to the inherited list (popped before
///   xsltGetInheritedNsList runs).
///
/// Document-level nodes (siblings of the root) are never visited — libxslt
/// starts the walk AT the root element (xslt.c:6495 passes `cur` = root).
pub(super) fn preprocess(
    doc: &mut Document,
    root: NodeId,
    styleelem: bool,
    exclude_ns: &[String],
    ext_uris: &[String],
    diags: &mut Vec<CompileDiag>,
) {
    // The exclusion stack starts with the root-level table (xslt.c:6487/6490
    // pushed it before the walk).
    let mut stack = exclude_ns.to_vec();
    if !styleelem {
        // A literal result element as the root is part of this walk too (xslt.c:3564), after
        // its exclusions were read with those of a stylesheet element.
        let pushed = node_exclude_push(doc, root, &mut stack, |prefix| {
            undefined_exclusion(doc, root, prefix, diags);
        });
        stack.truncate(stack.len() - pushed);
    }
    preprocess_element(doc, root, styleelem, root, &mut stack, ext_uris, diags);
}

/// Warn about a prefix in `exclude-result-prefixes` that isn't declared (xslt.c:1789-1793).
fn undefined_exclusion(doc: &Document, elem: NodeId, prefix: &str, diags: &mut Vec<CompileDiag>) {
    let message = format!("xsl:exclude-result-prefixes : undefined namespace {prefix}");
    let mut diag = diag_warning_at(doc, elem, message);
    // This walk is over before libxslt looks at the first top-level element.
    diag.path.clear();
    diags.push(diag);
}

pub(super) fn preprocess_element(
    doc: &mut Document,
    elem: NodeId,
    styleelem: bool,
    root: NodeId,
    stack: &mut Vec<String>,
    ext_uris: &[String],
    diags: &mut Vec<CompileDiag>,
) {
    /// What is left to do. No recursion: a stylesheet can be nested deeper than our stack allows.
    enum Step {
        /// Look at this child of the element.
        Child(NodeId, NodeId),
        /// The element with these many exclusions is over.
        Leave(usize),
    }
    fn enter(doc: &Document, elem: NodeId, left: &mut Vec<Step>) {
        let children = doc.children(elem).iter().rev();
        left.extend(children.map(|&child| Step::Child(elem, child)));
    }
    let mut left = Vec::new();
    enter(doc, elem, &mut left);
    while let Some(step) = left.pop() {
        let (parent, c) = match step {
            Step::Child(parent, child) => (parent, child),
            Step::Leave(pushed) => {
                stack.truncate(stack.len() - pushed);
                continue;
            }
        };
        match doc.get(c).kind {
            NodeKind::Comment | NodeKind::Pi => doc.unlink(c),
            NodeKind::Text => {
                if is_blank(doc.get(c).value.as_deref().unwrap_or(""))
                    && !space_preserve(doc, parent)
                {
                    doc.unlink(c);
                }
            }
            NodeKind::Element => {
                // xsl:text: keep its content verbatim (xslt.c:3558-3561) — no
                // push, no decl-move, children skipped.
                if is_xslt_elem(doc, c) && doc.get(c).name == "text" {
                    continue;
                }
                // Per-node exclude-result-prefixes push (xslt.c:3564,
                // non-XSLT elements only — an XSLT element leaves exclPrefixes=0).
                // The push runs BEFORE the foreign-skip check (xslt.c:3564 vs
                // 3642), and a push > 0 recurses into the children REGARDLESS
                // of the check (xslt.c:3605-3610). The push is scoped: popped
                // after the subtree (xslt.c:3609-3610).
                let pushed = if is_xslt_elem(doc, c) {
                    0
                } else {
                    node_exclude_push(doc, c, stack, |prefix| {
                        undefined_exclusion(doc, c, prefix, diags);
                    })
                };
                // The decl-move (xslt.c:3567-3599) also runs before the check —
                // even a skipped foreign top-level element relocates its excluded
                // declarations onto the root.
                decl_move(doc, c, root, stack);
                // Foreign top-level child of a NON-extension URI: skip
                // its content (xslt.c:3642-3646). `xsltCheckExtURI`
                // (extensions.c:1256) compares the child's ns HREF against the
                // registered extension URIs — a DECLARED extension keeps its
                // content preprocessed (blank text/comments/PIs removed like
                // everywhere else).
                let foreign_skip = parent == root
                    && styleelem
                    && doc.get(c).ns.is_some()
                    && !is_xslt_elem(doc, c)
                    && !ext_uris
                        .iter()
                        .any(|u| doc.namespace_uri(c) == Some(u.as_str()));
                if pushed == 0 && foreign_skip {
                    continue;
                }
                if pushed > 0 {
                    left.push(Step::Leave(pushed));
                }
                enter(doc, c, &mut left);
            }
            _ => {}
        }
    }
}

/// The `xsl:text` load-time child-move — `xsltParseTemplateContent`'s
/// xsl:text branch (xslt.c:4932-5020). Every `xsl:text` element in a template
/// body (or a global variable/param body, variables.c:2090/2152) is replaced
/// by its children — the runtime sequence constructor then copies plain text
/// nodes; the `xsl:text` element itself never reaches the engine (libxslt's
/// `xsltText` is unreachable: `xsltTextComp` is marked obsolete, preproc.c:811,
/// "xsl:text won't be compiled, but removed from the tree").
///
/// The children validation (xslt.c:4965-4980): a comment child is skipped (tolerated, and moved out
/// like the rest — the sequence constructor ignores comments); text is OK (CDATA is merged into
/// text by the parser); ANYTHING ELSE is "xslt:text content problem" → `style->errors++` → the load
/// fails. The counter is read only at the END (xslt.c:6715), so the walk CONTINUES past an offender
/// and the [`Err`] is the FIRST one recorded — the diagnostic sink gets EVERY pair.
///
/// `disable-output-escaping` (xslt.c:4945-4963): read via
/// [`plain_attr`] — `xmlGetNsProp(cur, ..., NULL)` matches BINDING-LESS
/// attributes only, so a prefixed `xsl:disable-output-escaping` does NOT match
/// (probe P3: escaped). "yes" (case-sensitive) marks every text child with
/// the `xmlStringTextNoenc` equivalent ([`crate::tree::Node::noenc`]); any
/// other value is warning-only (`style->warnings++`, never fatal — probes
/// P4/P4b: "maybe"/"YES" accepted, escaped). Comments are never marked.
/// The warning is RECORDED from both of libxslt's sites —
/// [`record_doe_warnings`].
///
/// The walk recurses through EVERY other element's children (xslt.c:5052) —
/// xsl instructions, literal result elements and local variable bodies alike —
/// but NOT into an `xsl:text`'s own children (they were just moved out; they
/// are text/comment nodes, nothing to descend into).
///
/// `diags` is the libxslt compile-diagnostic sink. This walk has
/// TWO diagnostic sites, and both record through it (see [`record_doe_warnings`]
/// and [`TEXT_CONTENT_ERROR`]).
pub(super) fn move_text_children(
    doc: &mut Document,
    parent: NodeId,
    diags: &mut Vec<CompileDiag>,
) -> Result<(), Error> {
    // xslt.c:4917-5077 is ONE flat walk and `style->errors` is read only at the END (:6715), so an
    // offender does NOT stop it: collect every one and fail with the FIRST (the rule of the
    // top-level template loop; probed — two pairs, exit 5).
    let mut first_err: Option<Error> = None;
    // What is left, the next one last. No recursion: a stylesheet can be nested deeper than our stack allows.
    let mut left: Vec<NodeId> = doc.children(parent).iter().rev().copied().collect();
    while let Some(child) = left.pop() {
        if doc.get(child).kind != NodeKind::Element {
            continue; // text/comment/PI: nothing to do
        }
        if is_xslt_elem(doc, child) && doc.get(child).name == "text" {
            record_doe_warnings(doc, child, diags);
            // xslt.c:4945-4947: xmlGetNsProp(cur, "disable-output-escaping",
            // NULL) — binding-less only; "yes" (:4953-4954) → noesc, anything
            // else but "no" is a warning (:4955-4960, style->warnings++), no effect.
            let noesc = plain_attr(doc, child, "disable-output-escaping") == Some("yes");
            let text_kids = doc.children(child).to_vec();
            let mut bad = false;
            for c in text_kids {
                match doc.get(c).kind {
                    NodeKind::Comment => {}
                    NodeKind::Text => {
                        if noesc {
                            // xslt.c:4977-4978: text->name = xmlStringTextNoenc
                            doc.get_mut(c).noenc = true;
                        }
                    }
                    _ => {
                        diags.push(diag_at(doc, child, TEXT_CONTENT_ERROR.to_string()));
                        bad = true;
                        break;
                    }
                }
            }
            if bad {
                // xslt.c:4975 `break` leaves `text` non-NULL, so the `text == NULL`
                // test at :4985 FAILS and the children are NOT moved out — the
                // `xsl:text` element stays in the tree. Unobservable (the load
                // fails at :6715), but the WALK goes on (:5018-5019 `delete = cur;
                // goto skip_children`), which is why the next offender still prints.
                if first_err.is_none() {
                    first_err = Some(Error::Stylesheet(TEXT_CONTENT_ERROR.to_string()));
                }
                continue;
            }
            // Replace the element by its children (xslt.c:4985-5016 moves each
            // child before it; :5018 unlinks the emptied element — the children
            // take its slot in document order).
            let children = doc.children(child).to_vec();
            doc.replace_with(child, children);
        } else {
            left.extend(doc.children(child).iter().rev());
        }
    }
    match first_err {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// Run [`move_text_children`] over every body, COLLECTING: libxslt reads
/// `style->errors` only at the END of `xsltParseStylesheetProcess`
/// (xslt.c:6715), so a bad `xsl:text` in one template does not stop the walk
/// into the next one — every body is visited and the load fails with the FIRST
/// error. The bodies are handed over in the order the C parses them.
pub(super) fn move_text_bodies(
    doc: &mut Document,
    bodies: &[NodeId],
    diags: &mut Vec<CompileDiag>,
) -> Result<(), Error> {
    let mut first_err: Option<Error> = None;
    for &b in bodies {
        if let Err(e) = move_text_children(doc, b, diags) {
            if first_err.is_none() {
                first_err = Some(e);
            }
        }
    }
    match first_err {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// `xsl:text: disable-output-escaping allows only yes or no` (xslt.c:4957-4958)
/// — a WARNING (`style->warnings++`, the load SUCCEEDS, exit 0) printed with the
/// `xsl:text` node's own context line.
pub(super) const DOE_WARNING: &str = "xsl:text: disable-output-escaping allows only yes or no";

/// `xsltParseTemplateContent: xslt:text content problem` (xslt.c:4972-4973) — `style->errors++`
/// (FATAL, read at xslt.c:6715) with the `xsl:text` node's own context line. A PI or an element
/// child of `xsl:text` is neither XML_TEXT_NODE nor XML_CDATA_SECTION_NODE (:4970-4971).
pub(super) const TEXT_CONTENT_ERROR: &str = "xsltParseTemplateContent: xslt:text content problem";

/// The `disable-output-escaping` warning of ONE `xsl:text`, recorded from BOTH sites that raise it
/// — libxslt prints the SAME pair TWICE (probed: two identical pairs on stderr, exit 0):
///
/// * `xsltTextComp` (preproc.c:840-851), reached through `xsltStylePreCompute`
///   at xslt.c:4930 — BEFORE the branch below — and it reads the attribute with
///   `xsltGetCNsProp(..., XSLT_NAMESPACE)` ([`cns_prop`]), so a binding-less
///   attribute on an xsl element AND one prefixed with a prefix BOUND to the
///   XSLT namespace both match;
/// * `xsltParseTemplateContent` itself (xslt.c:4945-4960), which reads it
///   BINDING-LESS (`xmlGetNsProp(..., NULL)` = [`plain_attr`]).
///
/// So: an unprefixed bad value warns twice, `xsl:disable-output-escaping="maybe"`
/// warns ONCE (probed t9 — the binding-less read misses it), and a value bound to
/// another namespace warns NEITHER (probed t10 — both reads miss it). `noesc`
/// comes from the BINDING-LESS read only. The XSLT_REFACTORED
/// twins (xslt.c:4561-4567, preproc.c's refactored `xsltTextComp`) are dead code.
pub(super) fn record_doe_warnings(doc: &Document, node: NodeId, diags: &mut Vec<CompileDiag>) {
    // xslt.c:4930 → preproc.c:846-850.
    if let Some(v) = cns_prop(doc, node, "disable-output-escaping", XSLT_NS) {
        if v != "yes" && v != "no" {
            diags.push(diag_warning_at(doc, node, DOE_WARNING.to_string()));
        }
    }
    // xslt.c:4955-4960.
    if let Some(v) = plain_attr(doc, node, "disable-output-escaping") {
        if v != "yes" && v != "no" {
            diags.push(diag_warning_at(doc, node, DOE_WARNING.to_string()));
        }
    }
}
