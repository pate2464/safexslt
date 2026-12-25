//! The steps of [`Stylesheet::compile_inner`], one function each: versions, imports, includes, unknown elements,
//! templates, function definitions and `xsl:text`.
//!
//! libxslt walks the top level once (`xsltParseStylesheetTop`, xslt.c:6116). We make one pass per kind of element, so
//! every message has a place, and [`compile_diag_lines`] puts them back into document order.

use super::*;
use crate::templates::Head;

/// What a stylesheet takes over from the one that loads it. libxslt parses an included document into the including
/// style (imports.c:252-269), so all of that style's state counts; an imported one is a new style (imports.c:171).
#[derive(Clone, Copy)]
pub(crate) struct Outer<'a> {
    /// The cycle check: `chain[0]` is the style that parses this document (its URL and its stack of includes), the
    /// rest are libxslt's `style->parent` chain (imports.c:68-99).
    pub(super) chain: &'a [CycleLevel],
    /// Has the including style seen a version other than 1.0 and 1.1? Then unknown elements are allowed (xslt.c:6246).
    pub(super) forwards_compatible: bool,
    /// The namespaces of extension elements (`style->nsDefs`).
    pub(super) extension_uris: &'a [String],
    /// The excluded namespaces (`style->exclPrefixTab`): nothing is taken off it after an include (imports.c:259-263).
    pub(super) excluded: &'a [String],
    /// Is this document read by an `xsl:include`?
    pub(super) included: bool,
    /// Is the EXSLT functions module in `style->extInfos`?
    pub(super) functions_active: bool,
    pub(super) hooks: Hooks<'a>,
}

impl<'a> Outer<'a> {
    /// For a principal or an imported stylesheet, which start with nothing.
    pub(super) fn new(chain: &'a [CycleLevel], hooks: Hooks<'a>) -> Self {
        Outer {
            chain,
            forwards_compatible: false,
            extension_uris: &[],
            excluded: &[],
            included: false,
            functions_active: false,
            hooks,
        }
    }
}

/// What a host program may decide while a stylesheet and everything it loads is compiled.
#[derive(Clone, Copy)]
pub(crate) struct Hooks<'a> {
    /// Loads the documents instead of us (`xsltSetLoaderFunc`).
    pub(super) loader: Option<&'a HostDocLoaderHook>,
    /// Is this EXSLT name registered? Without a hook all of them are, as after `exsltRegisterAll`.
    pub(super) registered: Option<&'a ExtRegHook>,
}

impl Hooks<'_> {
    /// Without the functions module `func:function` is any foreign element (xslt.c:6202, functions.c:830-832).
    pub(super) fn has_functions(self) -> bool {
        self.registered
            .is_none_or(|hook| hook("function", crate::extensions::EXSLT_FUNCTIONS_NAMESPACE))
    }
}

/// What the passes rejected. libxslt counts errors, goes on, and looks at the count at the end (xslt.c:6715), so a
/// stylesheet with two mistakes gets two messages.
#[derive(Default)]
pub(super) struct Failures(Vec<Error>);

impl Failures {
    /// Count an error, whose message is in the diagnostics or in the error itself.
    pub(super) fn note(&mut self, error: Option<Error>) {
        self.0.extend(error);
    }

    /// Was anything rejected? Messages that only an error has go into `diags`, after all others.
    pub(super) fn report(self, diags: &mut Vec<CompileDiag>) -> bool {
        for error in &self.0 {
            if let Some(text) = unreported_rejection(diags, error) {
                let message = text.to_string();
                diags.push(bare_diag(message, vec![u32::MAX]));
            }
        }
        !self.0.is_empty()
    }
}

/// The error of something whose messages are in the diagnostics.
pub(super) fn already_reported() -> Error {
    Error::Stylesheet(String::new())
}

/// Is the version one that relaxes the check for unknown elements? Records the warnings (xslt.c:6135-6148 and
/// 6506-6524). Fails when a literal result element has no `xsl:version`: then this is no stylesheet at all.
pub(super) fn check_version(
    doc: &Document,
    root: NodeId,
    kind: RootKind,
    diags: &mut Vec<CompileDiag>,
) -> Result<bool, Error> {
    let version = match kind {
        RootKind::Stylesheet => plain_attr(doc, root, "version"),
        RootKind::LiteralResult => xslt_attr(doc, root, "version"),
    };
    let (message, newer) = match (version, kind) {
        (Some("1.0" | "1.1"), _) => return Ok(false),
        (Some(_), _) => ("xsl:version: only 1.1 features are supported", true),
        (None, RootKind::Stylesheet) => (
            "xsl:version is missing: document may not be a stylesheet",
            false,
        ),
        (None, RootKind::LiteralResult) => {
            let message = "xsltParseStylesheetProcess : document is not a stylesheet";
            diags.push(diag_at(doc, root, message.to_string()));
            return Err(Error::Stylesheet(String::new()));
        }
    };
    diags.push(diag_warning_at(doc, root, message.to_string()));
    Ok(newer)
}

/// Load the `xsl:import`s. libxslt does this in a loop of its own, before everything else (xslt.c:6156-6170).
pub(super) fn load_imports(
    doc: &Document,
    top_level: &[(TopLevelKind, NodeId)],
    outer: Outer,
    failures: &mut Failures,
    diags: &mut Vec<CompileDiag>,
) -> Vec<Stylesheet> {
    let mut imports = Vec::new();
    for &(kind, node) in top_level {
        if kind == TopLevelKind::Import {
            match load_import(doc, node, outer, diags) {
                Ok(style) => {
                    failures.note(style.rejected.then(already_reported));
                    imports.push(style);
                }
                Err(error) => failures.note(Some(error)),
            }
        }
    }
    imports
}

/// The included stylesheets, and what they and the elements between them leave behind in this style.
pub(super) struct Included {
    pub(super) styles: Vec<Stylesheet>,
    /// The namespaces of extension elements, those of the included roots too.
    pub(super) extension_uris: Vec<String>,
    /// Is the functions module active after the last element?
    pub(super) functions_active: bool,
    /// For each include, its index in the top level and whether its document made the functions module active.
    functions_after: Vec<(usize, bool)>,
}

/// Load the `xsl:include`s (xslt.c:6219). Each sees the state of this style at its position: `outer` is the state
/// before the first element. An `xsl:include` without a stylesheet is taken off `top_level`, where each stands for one
/// of the styles.
pub(super) fn load_includes(
    doc: &Document,
    top_level: &mut Vec<(TopLevelKind, NodeId)>,
    outer: Outer,
    failures: &mut Failures,
    diags: &mut Vec<CompileDiag>,
) -> Included {
    let has_functions = outer.hooks.has_functions();
    let mut forwards_compatible = outer.forwards_compatible;
    let mut excluded = outer.excluded.to_vec();
    let mut result = Included {
        styles: Vec::new(),
        extension_uris: outer.extension_uris.to_vec(),
        functions_active: outer.functions_active,
        functions_after: Vec::new(),
    };
    let mut missing = Vec::new();
    for (index, &(kind, node)) in top_level.iter().enumerate() {
        // A definition makes the module active (functions.c:560), one without a proper name does not.
        if has_functions
            && kind == TopLevelKind::Foreign
            && is_func_def(doc, node)
            && func_gate(doc, node).is_ok()
        {
            result.functions_active = true;
        }
        if kind != TopLevelKind::Include {
            continue;
        }
        let here = Outer {
            forwards_compatible,
            extension_uris: &result.extension_uris,
            excluded: &excluded,
            functions_active: result.functions_active,
            ..outer
        };
        let style = match load_include(doc, node, here, diags) {
            Ok(style) => style,
            Err(error) => {
                failures.note(Some(error));
                missing.push(node);
                continue;
            }
        };
        failures.note(style.rejected.then(already_reported));
        forwards_compatible |= style.forwards_compatible;
        let uris = extension_uris(&style.doc, style.root, style.kind);
        add_missing(&mut result.extension_uris, &uris);
        add_missing(&mut excluded, &style.exclude_ns);
        result.functions_active |= style.ext_funcs_registered;
        result
            .functions_after
            .push((index - missing.len(), style.ext_funcs_registered));
        result.styles.push(style);
    }
    top_level.retain(|(_, node)| !missing.contains(node));
    result
}

/// Append those of `more` that `list` does not have.
pub(super) fn add_missing(list: &mut Vec<String>, more: &[String]) {
    for item in more {
        if !list.contains(item) {
            list.push(item.clone());
        }
    }
}

/// Reject the unknown XSLT elements at the top level (xslt.c:6245-6251). They are allowed after a version other than
/// 1.0 and 1.1, also one in an include, but only from that include on.
pub(super) fn check_unknown_elements(
    doc: &Document,
    top_level: &[(TopLevelKind, NodeId)],
    mut forwards_compatible: bool,
    includes: &[Stylesheet],
    failures: &mut Failures,
    diags: &mut Vec<CompileDiag>,
) {
    let mut includes = includes.iter();
    for &(kind, node) in top_level {
        match kind {
            TopLevelKind::Include => {
                if let Some(style) = includes.next() {
                    forwards_compatible |= Stylesheet::include_forwards_compatible(style);
                }
            }
            TopLevelKind::Unknown if !forwards_compatible => {
                let name = &doc.get(node).name;
                let message = format!("xsltParseStylesheetTop: unknown {name} element");
                diags.push(diag_at(doc, node, message.clone()));
                failures.note(Some(Error::Stylesheet(message)));
            }
            _ => {}
        }
    }
}

/// Register the templates in document order (xslt.c:6242), or the one that a literal result element stands for
/// (xslt.c:6530-6544). The second value is the first error.
///
/// `later` says that merging the included files registers them, in their final order and with the messages. Then this only
/// lists those whose body is compiled.
pub(super) fn register_templates(
    doc: &Document,
    kind: RootKind,
    top_level: &[(TopLevelKind, NodeId)],
    later: bool,
    diags: &mut Vec<CompileDiag>,
) -> Result<(TemplateRegistry, Vec<NodeId>, Option<Error>), Error> {
    let mut registry = TemplateRegistry::default();
    if kind == RootKind::LiteralResult {
        registry.add_literal_result_template(doc)?;
        return Ok((registry, vec![doc.root()], None));
    }
    let url = doc.url.as_deref();
    if later {
        let elements = top_level.iter().filter(|e| e.0 == TopLevelKind::Template);
        let good = |node: &NodeId| Head::read(doc, *node, url, &mut Vec::new()).is_ok();
        let bodies = elements.map(|e| e.1).filter(good).collect();
        return Ok((registry, bodies, None));
    }
    let mut first = None;
    for &(kind, node) in top_level {
        if kind == TopLevelKind::Template {
            let result = registry.add_template(doc, node, None, url, diags);
            first = first.or(result.err());
        }
    }
    let bodies = registry.templates.iter().map(|t| t.elem).collect();
    Ok((registry, bodies, first))
}

/// Check the bodies of the `func:function` definitions and take their `xsl:text` elements out
/// (`exsltFuncFunctionComp`, functions.c:528). `active` is the state of the functions module before the first element.
pub(super) fn prepare_functions(
    doc: &mut Document,
    top_level: &[(TopLevelKind, NodeId)],
    mut active: bool,
    included: &Included,
    failures: &mut Failures,
    diags: &mut Vec<CompileDiag>,
) {
    let mut bodies = Vec::new();
    let mut includes = included.functions_after.iter().copied().peekable();
    for (order, &(kind, node)) in top_level.iter().enumerate() {
        if kind != TopLevelKind::Foreign || !is_func_def(doc, node) {
            continue;
        }
        bodies.push(node);
        while let Some((_, after)) = includes.next_if(|&(include, _)| include < order) {
            active |= after;
        }
        if let Err(message) = func_gate(doc, node) {
            // Printed, but not counted as an error (functions.c:509-525).
            diags.push(diag_line_at(doc, node, message));
            continue;
        }
        // libxslt checks where each instruction stands while the xsl:text elements are still there. The first
        // definition is checked before it makes the module active (functions.c:560), so it is stricter.
        failures.note(check_func_body(
            doc,
            node,
            active,
            &included.extension_uris,
            diags,
        ));
        active = true;
    }
    failures.note(move_text_bodies(doc, &bodies, diags).err());
}

/// Replace every `xsl:text` in a template, a global variable or an attribute set by its content
/// (`xsltParseTemplateContent`, xslt.c:4932-5020).
pub(super) fn unwrap_text(
    doc: &mut Document,
    templates: &[NodeId],
    globals: &[GlobalVar],
    top_level: &[(TopLevelKind, NodeId)],
    diags: &mut Vec<CompileDiag>,
) -> Result<(), Error> {
    let mut bodies = templates.to_vec();
    bodies.extend(globals.iter().map(|g| g.node));
    for &(kind, node) in top_level {
        // libxslt does not look into an attribute set without a name (attributes.c:380-386), and in the others only
        // at the xsl:attribute children (attributes.c:436-469).
        if kind == TopLevelKind::AttributeSet
            && plain_attr(doc, node, "name").is_some_and(|name| !name.is_empty())
        {
            bodies.extend(doc.children(node).iter().copied().filter(|&child| {
                let element = doc.get(child);
                element.kind == NodeKind::Element
                    && is_xslt_elem(doc, child)
                    && element.name == "attribute"
            }));
        }
    }
    move_text_bodies(doc, &bodies, diags)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_reported_once() {
        let error = |text: &str| Some(Error::Stylesheet(text.to_string()));
        let mut diags = vec![bare_diag("first".to_string(), vec![3])];
        let mut failures = Failures::default();
        failures.note(None);
        failures.note(error("first"));
        failures.note(error(""));
        failures.note(error("second"));
        assert!(failures.report(&mut diags));
        assert_eq!(compile_diag_lines(&diags), ["first", "second"]);
    }

    #[test]
    fn nothing_noted_is_no_rejection() {
        let mut diags = Vec::new();
        assert!(!Failures::default().report(&mut diags));
        assert!(diags.is_empty());
    }

    #[test]
    fn versions_and_their_warnings() {
        let check = |text: &str| {
            let doc = crate::parse::parser::parse(text.as_bytes()).unwrap();
            let root = stylesheet_root(&doc).unwrap();
            let mut diags = Vec::new();
            let kind = root_kind(&doc, root);
            let newer = check_version(&doc, root, kind, &mut diags);
            (newer.ok(), diags.len())
        };
        let xsl = "xmlns:xsl='http://www.w3.org/1999/XSL/Transform'";
        let sheet = |more: &str| check(&format!("<xsl:stylesheet {xsl} {more}/>"));
        assert_eq!(sheet("version='1.1'"), (Some(false), 0));
        assert_eq!(sheet("version='2.0'"), (Some(true), 1));
        assert_eq!(sheet(""), (Some(false), 1));
        let literal = |more: &str| check(&format!("<out {xsl} {more}/>"));
        assert_eq!(literal("xsl:version='1.0'"), (Some(false), 0));
        assert_eq!(literal("version='1.0'"), (None, 1));
    }
}
