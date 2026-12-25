//! EXSLT `func:function` definitions: which ones are accepted and what their bodies may contain (libexslt functions.c, preproc.c).

use super::*;

/// The extension-module TOP-LEVEL hook: libxslt's
/// `xsltParseStylesheetTop` sends every non-XSLT top-level element through
/// `xsltExtModuleTopLevelLookup(cur->name, cur->ns->href)` (xslt.c:6199-6213,
/// and the same lookup in the import/include loops at xslt.c:5974), and the ONLY
/// element registered there in all of libxslt/libexslt is `func:function`
/// (libexslt/functions.c:830-832 `xsltRegisterExtModuleTopLevel`). Anything
/// else stays inert, exactly as [`TopLevelKind::Foreign`] already is.
///
/// The definitions of one file, also those that stand twice in it: [`Stylesheet::finish_declarations`] looks for them.
/// Their bodies were checked before, by [`check_func_body`].
pub(super) fn compile_func_defs(
    doc: &Document,
    top_level: &[(TopLevelKind, NodeId)],
) -> Vec<FuncDef> {
    let nodes = top_level
        .iter()
        .filter(|&&(kind, _)| kind == TopLevelKind::Foreign);
    let nodes = nodes
        .map(|&(_, node)| node)
        .filter(|&node| is_func_def(doc, node));
    nodes
        .filter_map(|node| compile_func_def(doc, node))
        .collect()
}

/// The `func:function` top-level filter, shared by the load-time
/// `xsltParseTemplateContent` move and [`compile_func_defs`]: libexslt
/// registers ONLY `function` in the EXSLT functions module's top-level table
/// (functions.c:830-832 `xsltRegisterExtModuleTopLevel`), and xslt.c:6191
/// already rejected a NULL-namespace element, so a missing `ns` never
/// matches.
pub(super) fn is_func_def(doc: &Document, node: NodeId) -> bool {
    let elem = doc.get(node);
    match elem.ns {
        Some(ns) => {
            doc.get(ns).value.as_deref() == Some(crate::extensions::EXSLT_FUNCTIONS_NAMESPACE)
                && elem.name == "function"
        }
        None => false,
    }
}

/// The name/prefix gate of `exsltFuncFunctionComp` (functions.c:502-525): `@name` must split as a
/// QName (:509-515) AND its prefix must resolve in the scope at the element (:518-525). BOTH gates
/// are non-fatal early returns, so a gated-out element's body is NEVER precomputed (no placement
/// pairs) and it never registers (the functions URI stays OUT of `extInfos`). Probed: a colon-less
/// first func prints the bare "not a QName" line and the SECOND func's body is still
/// placement-checked. This is the SAME gate [`compile_func_def`] runs — the two must agree, or the
/// registration state would drift from the body walks.
///
/// The error is the line that libexslt prints.
pub(super) fn func_gate(doc: &Document, node: NodeId) -> Result<(), String> {
    let Some((prefix, _local)) = plain_attr(doc, node, "name").and_then(split_qname2) else {
        return Err("func:function: not a QName".to_string());
    };
    match search_ns_uri(doc, node, prefix) {
        Some(_) => Ok(()),
        None => Err(format!("func:function: undeclared prefix {prefix}")),
    }
}

/// The 21 instruction names the non-REFACTORED
/// `xsltStylePreCompute` (preproc.c:2205-2339) hands to
/// `xsltCheckInstructionElement`. NOT in the set: `with-param`/`when`/`sort`
/// (parent check only → "element %s is not allowed within that context", a
/// DIFFERENT message), `template`/`output`/`key`/`attribute-set`/… (top-level
/// check → "only allowed as child of stylesheet", also different) and
/// `stylesheet`/`transform` (root check). `param`/`variable` are checked only when
/// they are NOT top-level (:2273/:2277) — inside a func body they never are.
pub(super) const PLACEMENT_CHECKED: &[&str] = &[
    "apply-templates",
    "value-of",
    "copy",
    "copy-of",
    "if",
    "choose",
    "for-each",
    "apply-imports",
    "attribute",
    "element",
    "text",
    "comment",
    "number",
    "processing-instruction",
    "call-template",
    "param",
    "variable",
    "otherwise",
    "message",
    "fallback",
    "document",
];

/// `xsltCheckInstructionElement`'s parent-chain walk
/// (preproc.c:120-147), which runs to the DOCUMENT node. Two ways out, tested
/// per ancestor in the C's own order:
///
/// * an ancestor that is an XSLT-namespace `template`/`param`/`attribute`/`variable`
///   (:128-136 — the ns match is [`is_xslt_elem`] plus the name). This is why an
///   `xsl:if` inside a body-level `xsl:variable` prints NOTHING even in the
///   first func: the variable is an allowed ancestor;
/// * the ext escape (:141-144): an ancestor whose href sits in `style->extInfos`. In this build
///   only the FUNCTIONS URI can be there — the only libexslt module registered via
///   `xsltRegisterExtModuleFull` (extensions.c:596-597 looks the URI up in `xsltExtensionsHash`;
///   functions.c:824 is the sole built-in entry: a declared `math` prefix does NOT exempt) — and
///   the only such ancestor of a func-body instruction is the func element itself
///   ([`is_func_def`]). So [`ext_funcs`] exempts EVERY instruction in the body (probed: the SECOND
///   func's `xsl:if` compiles; `txtA`: an `extension-element-prefixes` token exempts even the
///   FIRST).
///
/// The walk is UNBOUNDED (it runs to the root) so a NESTED allowed ancestor —
/// a body-level `xsl:variable` wrapping the instruction — is found before the
/// func element is reached. Above the func element only the stylesheet root
/// remains (name "stylesheet", XSLT ns — never an allowed ancestor, never in
/// `extInfos`), so the walk always terminates.
pub(super) fn placement_allowed(doc: &Document, inst: NodeId, ext_funcs: bool) -> bool {
    let mut cur = doc.parent(inst);
    while let Some(p) = cur {
        if is_xslt_elem(doc, p)
            && matches!(
                doc.get(p).name.as_str(),
                "template" | "param" | "attribute" | "variable"
            )
        {
            return true;
        }
        if ext_funcs && is_func_def(doc, p) {
            return true;
        }
        cur = doc.parent(p);
    }
    false
}

/// The parents that an instruction must stand directly in, for the four that have such a rule (preproc.c:2208-2283).
pub(crate) fn required_parents(name: &str) -> Option<&'static [&'static str]> {
    match name {
        "with-param" => Some(&["apply-templates", "call-template"]),
        "sort" => Some(&["apply-templates", "for-each"]),
        "when" | "otherwise" => Some(&["choose"]),
        _ => None,
    }
}

/// Whether an element stands in a `func:function`.
pub(crate) fn in_func_def(doc: &Document, inst: NodeId) -> bool {
    std::iter::successors(doc.parent(inst), |&node| doc.parent(node))
        .any(|node| is_func_def(doc, node))
}

/// Whether an element belongs to a module that `extension-element-prefixes` made active, other than the functions one:
/// Saxon's (saxon.c:300) and libxslt's own test module (extensions.c:2266). `extension_uris` are the namespaces named
/// there. A namespace without a module changes nothing (extensions.c:583-597).
pub(crate) fn is_module_element(doc: &Document, node: NodeId, extension_uris: &[String]) -> bool {
    use crate::extensions::{XSLT_DEFAULT_URL, XSLT_SAXON_NAMESPACE};
    doc.namespace_uri(node).is_some_and(|uri| {
        [XSLT_SAXON_NAMESPACE, XSLT_DEFAULT_URL].contains(&uri)
            && extension_uris.iter().any(|active| active == uri)
    })
}

/// Whether the parent of `inst` is one of the XSLT elements in `allowed`.
pub(crate) fn has_parent(doc: &Document, inst: NodeId, allowed: &[&str]) -> bool {
    doc.parent(inst)
        .is_some_and(|p| is_xslt_elem(doc, p) && allowed.contains(&doc.get(p).name.as_str()))
}

/// Check where the instructions of a function's body stand. `exsltFuncFunctionComp` compiles the body like that of a
/// template (functions.c:528), and `xsltStylePreCompute` wants each instruction in a template, a variable or a param.
///
/// This runs while the `xsl:text` elements are still in the tree. libxslt doesn't look into them (xslt.c:5018-5019).
///
/// `active` tells whether the functions module is among the stylesheet's extensions, which allows everything. The
/// first definition only makes it active after its own body was compiled (functions.c:560). `extension_uris` are for
/// [`is_module_element`]. The first error is returned.
pub(super) fn check_func_body(
    doc: &Document,
    body: NodeId,
    active: bool,
    extension_uris: &[String],
    diags: &mut Vec<CompileDiag>,
) -> Option<Error> {
    let active = active || is_module_element(doc, body, extension_uris);
    let mut first = None;
    for &child in doc.children(body) {
        if doc.get(child).kind != NodeKind::Element {
            continue;
        }
        if is_xslt_elem(doc, child) {
            let name = doc.get(child).name.as_str();
            // xsltCheckParentElement (preproc.c:163-205).
            if required_parents(name).is_some_and(|allowed| !has_parent(doc, child, allowed))
                && !active
            {
                let message = format!("element {name} is not allowed within that context");
                first = first.or(Some(reject_at(doc, child, diags, message)));
            }
            // preproc.c:2239-2249
            let in_set = name == "attribute"
                && is_xslt_elem(doc, body)
                && doc.get(body).name == "attribute-set";
            if !in_set
                && PLACEMENT_CHECKED.contains(&name)
                && !placement_allowed(doc, child, active)
            {
                let message =
                    format!("element {name} only allowed within a template, variable or param");
                first = first.or(Some(reject_at(doc, child, diags, message)));
            }
            if name == "text" {
                continue;
            }
        }
        first = first.or(check_func_body(doc, child, active, extension_uris, diags));
    }
    first
}

/// `exsltFuncFunctionComp` (functions.c:493-582). THREE of its checks are
/// NON-FATAL — `xsltGenericError` and a plain `return`, with no `style->errors++`
/// (:509-515 "not a QName", :518-525 "undeclared prefix", :562-568 "no
/// stylesheet data") — so the load SUCCEEDS and the definition is simply never
/// registered; a call to it then fails as an unknown function. Only the
/// DUPLICATE registration (:570-576) is `style->errors++` → fatal; [`Stylesheet::finish_declarations`] checks that.
pub(super) fn compile_func_def(doc: &Document, inst: NodeId) -> Option<FuncDef> {
    // :502-515 — `@name` is read UNPREFIXED (`xmlGetProp`, :505) and cut at the
    // first colon (`xmlSplitQName2`, tree.c:220-255).
    let (prefix, local) = plain_attr(doc, inst, "name").and_then(split_qname2)?;
    // :517-525 — `xmlSearchNs(inst->doc, inst, prefix)`: the declarations in
    // scope AT the element (the preprocessing decl-move has already run).
    let uri = search_ns_uri(doc, inst, prefix)?;
    // :538-543 — `func->content = inst->children` advanced past the LEADING
    // `xsl:param` elements, `nargs` counting them. A non-param child (or no
    // children at all) stops the walk — RAW, exactly as the C: no significance
    // filtering. libxslt's
    // `xsltPreprocessStylesheet` descends into a `func:function` body only when
    // its URI is a DECLARED extension (xslt.c:3642-3646 → `xsltCheckExtURI`),
    // and OUR preprocessing now mirrors that — declared bodies are cleaned
    // (blank text/comments/PIs gone), undeclared ones keep theirs. A leading
    // blank text in an UNDECLARED body therefore stops the walk here too
    // (content = the text node, nargs = 0), as in the C (functions.c:539-543:
    // `IS_XSLT_ELEM` on a text node is false, so the loop stops at once).
    let kids: Vec<NodeId> = doc.children(inst).to_vec();
    let mut content = None;
    let mut nargs = 0usize;
    for &c in &kids {
        if is_xslt_elem(doc, c) && doc.get(c).name == "param" {
            nargs += 1;
            continue;
        }
        content = Some(c);
        break;
    }
    Some(FuncDef {
        uri,
        name: local.to_string(),
        nargs,
        content,
        node: inst,
        // The declaring document's own URL is unknown here (this runs per
        // document, before any fold) — an include stamps it below.
        owner_url: None,
    })
}

/// The message about a second function of the same name (functions.c:571).
pub(super) fn duplicate_function(uri: &str, name: &str) -> String {
    format!("Failed to register function {{{uri}}}{name}")
}
