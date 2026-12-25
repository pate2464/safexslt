//! Template registration and conflict resolution: the libxslt
//! machinery that turns a stylesheet's `xsl:template` elements into a
//! priority-ordered registry the runtime lookup walks.
//!
//! Ground truth: `third_party/libxslt/libxslt/pattern.c` (1.1.45, matches the
//! oracle) and `xslt.c`. The pieces ported here:
//!
//! * [`TemplateRegistry::add_template`] — `xsltParseStylesheetTemplate`
//!   (xslt.c:5382, the NON-refactored variant — `XSLT_REFACTORED` is not
//!   defined) + `xsltAddTemplate` (pattern.c:2030):
//!   - attribute parsing: `@mode`/`@name` go through [`get_qname_uri`]
//!     (`xsltGetQNameURI`, xsltutils.c:837 — the magical `xml:` prefix, and
//!     the unresolvable-prefix error that sets the caller's pointer to NULL →
//!     `style->errors++`; a leading ':' is NOT an error — the pointer stays
//!     set, xsltutils.c:858-859); `@mode` gets NO NCName check
//!     in the ACTIVE parser (:5421-5444 — the :5266 check belongs to the DEAD
//!     refactored variant); only `@name`'s local part is
//!     validated (:5467-5471 → probes E1/E2);
//!     `@priority` is `xmlXPathStringEvalNumber` cast to float (xslt.c:5457,
//!     our [`safexslt_xpath::value::parse_number`]); `@name`'s local part must
//!     be a valid NCName (`xmlValidateNCName`, tree.c:355 → [`validate_ncname`]).
//!   - registration order (pattern.c:2044-2097): position, then the named
//!     registration with the duplicate-name check (:2055-2063 → FATAL), then
//!     the match/name requirement (:2069-2077 — neither → FATAL, name-only →
//!     registered without patterns), then the pattern compile (:2080-2083 —
//!     `Ok(None)` is path B: the template stays unregistered, NO error).
//!   - bucket assignment by `steps[0].op` (:2102-2154): ATTR/PI/ELEM with a
//!     value → the `templatesHash` name lists (keyed name + mode + modeURI);
//!     ATTR without value → attrMatch; PI without value → piMatch; COMMENT →
//!     commentMatch; TEXT → textMatch; ROOT → rootMatch; KEY → keyMatch;
//!     PARENT/ANCESTOR/ID/NS/ALL/NODE → elemMatch. The END/PREDICATE arm is
//!     libxslt's defensive "invalid compiled pattern" — unreachable for
//!     compiled patterns, kept as an error for fidelity.
//!   - the priority-list insertion (:2173-2186 / :2194-2205): head-insert
//!     when the head's priority `<=` the new one — **on a tie the LATER
//!     stylesheet template ends up FIRST** — else insert before the first
//!     entry with priority `<=` the new one, appending when none qualifies.
//!     A NaN priority compares false everywhere → appended last (as in C).
//!   - an explicit `@priority` overrides the compiled default on every
//!     alternative (:2096-2097); without it each alternative keeps its own
//!     pattern-derived default priority.
//! * [`TemplateRegistry::add_literal_result_template`] — xslt.c:6530-6544: a
//!   literal-result stylesheet gets ONE implicit template with `match="/"`
//!   whose elem is the document node.
//!   [`TemplateRegistry::add_folded_literal_template`] is
//!   the same registration for a literal-result root FOLDED IN from an
//!   `xsl:include` — its elem is the included document's node in the
//!   merged arena and it carries that file's owner URL.
//!
//! libxslt stores the pattern alternatives as `next`-chained lists hanging off
//! `style->templatesHash` (keyed name+mode+modeURI) and the seven generic
//! `style->xxxMatch` lists; we model them as `Vec`s + a `BTreeMap` with the
//! same insertion order (document order, ties later-first). `position`
//! (xsltInternals.h:295) is the document-order index — libxslt prepends to
//! `style->templates` and computes `position = next->position + 1`
//! (pattern.c:2044), which yields the same number.
//!
//! Matching is [`crate::matcher`], choosing [`crate::lookup`]. libxslt has no registered built-in
//! templates: when the lookup finds nothing, the run applies `xsltDefaultProcessOneNode`
//! (transform.c:1895). The inherited namespace list (`xsltGetInheritedNsList`) is filled in at the
//! end of the compile, because folding included stylesheets in still changes the node ids.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::Error;
use crate::compile::{
    CompileDiag, DiagSeverity, QNameSite, after_content, diag_at_url, diag_line_at_sev, plain_attr,
    unbound_prefix_line,
};
use crate::pattern::{
    CompiledPattern, NsList, PatOp, ScopeCache, compile_pattern, compile_pattern_in,
    null_pattern_diag,
};
use crate::runtime::diag_at_inst;
use crate::tree::{Document, NodeId};

/// The XML namespace URI — the target of the magical `xml:` prefix in
/// [`get_qname_uri`] (xsltutils.c:874-881, `XML_XML_NAMESPACE`).
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

/// `XSLT_PAT_NO_PRIORITY` (xsltInternals.h:215): `xsltNewTemplate` gives every
/// template this priority (xslt.c:429); `xsltAddTemplate` only overrides the
/// compiled pattern's default when the template's priority differs from it
/// (pattern.c:2096-2097). `f32` matches libxslt's `float priority`.
pub const XSLT_PAT_NO_PRIORITY: f32 = -12345789.0;

/// A registered `xsl:template` — libxslt's `xsltTemplate`
/// (xsltInternals.h:265), limited to the fields registration needs.
#[derive(Debug, Clone)]
pub struct Template {
    /// The `xsl:template` element (`templ->elem`); the literal-result implicit
    /// template uses the document node instead (xslt.c:6542).
    pub elem: NodeId,
    /// `templ->name` / `templ->nameURI` — the local part and URI of the
    /// `@name` QName (both None when `@name` is absent).
    pub name: Option<String>,
    pub name_uri: Option<String>,
    /// `templ->mode` / `templ->modeURI` — the `@mode` QName split the same way.
    pub mode: Option<String>,
    pub mode_uri: Option<String>,
    /// `templ->match` (xslt.c:5449-5453) — the RAW `@match` attribute value, NOT
    /// QName-split (`ret->match = prop`). `xsltDebug` (extra.c:65-67)
    /// prints it as a SECOND `name %s ` clause next to `templ->name`, so the
    /// literal attribute string is what reaches stderr.
    pub r#match: Option<String>,
    /// `templ->priority`: [`XSLT_PAT_NO_PRIORITY`] without `@priority`, else
    /// the parsed value (xslt.c:5455-5460).
    pub priority: f32,
    /// `templ->position` — the document-order index (pattern.c:2044-2045);
    /// the lookup uses it to break priority ties.
    pub position: usize,
    /// The URL of the DOCUMENT this template's `elem` lives in, when
    /// it is NOT the owning style's own — i.e. when the template came from an
    /// `xsl:include` (`xsltParseStylesheetInclude`, imports.c:252-269, parses
    /// the included root with `style->doc = include->doc` installed). A
    /// one-argument `document()` inside the body then resolves against that
    /// file's URL (functions.c:327-328 — `tctxt->inst->doc`). `None` = the
    /// owning style's own document.
    ///
    /// `Arc<str>`, not `String`: the runtime pins this URL on EVERY template
    /// application (`DeclOwner::Url`), so the pin must clone cheaply — a
    /// refcount bump, not a string copy. `Arc`, not `Rc`: the compiled
    /// stylesheet must stay Send + Sync.
    pub owner_url: Option<Arc<str>>,
    /// `templ->inheritedNs` / `templ->inheritedNsNr` (xsltInternals.h:281-282):
    /// the namespace declarations the template body inherits, computed ONCE at
    /// load by `xsltGetInheritedNsList` (xslt.c:1111-1182, called from the
    /// template's registration xslt.c:5419) and read per apply
    /// (transform.c:2924-2931). Filled by
    /// [`crate::compile::Stylesheet::fill_inherited_ns`] after the registry is
    /// final; an EMPTY list behaves exactly like the C's uncached NULL — the
    /// copy sites skip the block (runtime/copying.rs).
    pub inherited_ns: NsList,
}

/// One registered pattern alternative pointing at its template — libxslt's
/// `xsltCompMatch` linked through `next` (pattern.c:100), modelled as the
/// entries of a `Vec` in insertion order.
#[derive(Debug, Clone)]
pub struct PatternEntry {
    /// The compiled alternative. `comp.priority` carries the explicit
    /// `@priority` override stamped by `xsltAddTemplate` (:2096-2097).
    pub comp: CompiledPattern,
    /// Index into [`TemplateRegistry::templates`] (libxslt `pat->template`).
    pub template: usize,
}

/// The registered template machinery of a stylesheet — libxslt's
/// `style->templates`, `style->namedTemplates`, `style->templatesHash` and the
/// seven generic pattern lists (xsltInternals.h). The lookup
/// (`xsltGetTemplate`) walks these.
#[derive(Debug, Clone, Default)]
pub struct TemplateRegistry {
    /// `style->templates` — document order. libxslt PREPENDS while parsing,
    /// so its list is reversed; `position` is the document-order index either
    /// way (pattern.c:2044-2045).
    pub templates: Vec<Template>,
    /// `style->namedTemplates`: (name, nameURI) → template index. Duplicate
    /// (name, nameURI) pairs are a FATAL error (pattern.c:2055-2063).
    pub named: BTreeMap<(String, Option<String>), usize>,
    /// `style->templatesHash`: (name, mode, modeURI) → the priority-sorted
    /// pattern list for that lookup name. The mode pair keys come from the
    /// template's `@mode` (pattern.c:2159-2166).
    pub by_name: BTreeMap<(String, Option<String>, Option<String>), Vec<PatternEntry>>,
    /// `style->elemMatch` — element/generic patterns (`*`, `node()`, `p:*`,
    /// `id()`, PARENT/ANCESTOR-led patterns). Priority-sorted.
    pub elem: Vec<PatternEntry>,
    /// `style->attrMatch` — `@*`/`@node()`.
    pub attr: Vec<PatternEntry>,
    /// `style->piMatch` — `processing-instruction()`.
    pub pi: Vec<PatternEntry>,
    /// `style->commentMatch` — `comment()`.
    pub comment: Vec<PatternEntry>,
    /// `style->textMatch` — `text()`.
    pub text: Vec<PatternEntry>,
    /// `style->rootMatch` — `/`-led patterns and the literal-result implicit
    /// template.
    pub root: Vec<PatternEntry>,
    /// `style->keyMatch` — `key()`-led patterns.
    pub key: Vec<PatternEntry>,
    /// The namespaces for the pattern of the template that was added last.
    scope: ScopeCache,
}

impl TemplateRegistry {
    /// All compiled patterns, to change them.
    pub(crate) fn patterns_mut(&mut self) -> impl Iterator<Item = &mut CompiledPattern> {
        // Whoever changes the patterns gives the nodes new numbers.
        self.scope = ScopeCache::default();
        let named = self.by_name.values_mut().flatten();
        let lists = [
            &mut self.elem,
            &mut self.attr,
            &mut self.pi,
            &mut self.comment,
            &mut self.text,
            &mut self.root,
            &mut self.key,
        ];
        let others = lists.into_iter().flatten();
        named.chain(others).map(|entry| &mut entry.comp)
    }

    /// Parse and register one top-level `xsl:template` element —
    /// `xsltParseStylesheetTemplate` (xslt.c:5382) + `xsltAddTemplate`
    /// (pattern.c:2030).
    ///
    /// Every `style->errors++` outcome is an [`Err`] (the stylesheet load
    /// fails — xslt.c:6715); the path-B "compiles to nothing" outcome
    /// ([`compile_pattern`] `Ok(None)`) is NOT an error: the template is
    /// accepted but left unregistered (pattern.c:2082-2083, xslt.c:5497
    /// ignores the -1).
    ///
    /// `diags` is the libxslt compile-diagnostic sink — every
    /// [`xsltTransformError`] site this parser reaches RECORDS its pair (the
    /// `xsltPrintErrorContext` context line and the message) before rejecting.
    ///
    /// A template whose `@mode` or `@name` has an unbound prefix, or whose `@name` is no name, is not registered
    /// (xslt.c:5431-5479), and its body is not compiled. The other errors come after the body was compiled.
    ///
    /// `owner_url` is the included file it stands in, `None` for the style's own; `file` is the one to name in
    /// messages.
    pub fn add_template(
        &mut self,
        doc: &Document,
        tmpl: NodeId,
        owner_url: Option<String>,
        file: Option<&str>,
        diags: &mut Vec<CompileDiag>,
    ) -> Result<(), Error> {
        // xslt.c:5405-5410: the template struct exists from parse start (it is
        // linked into style->templates before any error path), so push it now;
        // position = the document-order index (pattern.c:2044-2045).
        let position = self.templates.len();

        let Head {
            mode,
            mode_uri,
            match_pat,
            priority,
            name,
            name_uri,
        } = Head::read(doc, tmpl, file, diags)?;

        self.templates.push(Template {
            elem: tmpl,
            name: name.clone(),
            name_uri: name_uri.clone(),
            mode: mode.clone(),
            mode_uri: mode_uri.clone(),
            // xslt.c:5449-5453 — the RAW attribute, cloned: `match_pat` is moved
            // into the pattern compile at :281.
            r#match: match_pat.clone(),
            priority,
            position,
            // Borrowed, not moved — `xsltAddTemplate`'s pattern compile
            // below needs the SAME url for its context line.
            owner_url: owner_url.as_deref().map(Arc::from),
            // Filled once by `Stylesheet::fill_inherited_ns` at the end of
            // the compile (libxslt: xslt.c:5419 → templ->inheritedNs).
            inherited_ns: NsList::default(),
        });
        let index = self.templates.len() - 1;

        // Both of its own errors name the template's element and its own file.
        let mut reject = |message: String| {
            diags.push(after_content(diag_at_inst(
                doc,
                file,
                tmpl,
                message.clone(),
            )));
            Error::Stylesheet(message)
        };

        // --- xsltAddTemplate (pattern.c:2044-2229) -------------------------
        // Named registration with the duplicate check (:2048-2067). The key is
        // (name, nameURI): the same name in two URIs is NOT a duplicate.
        if let Some(n) = &name {
            let key = (n.clone(), name_uri.clone());
            if self.named.contains_key(&key) {
                return Err(reject(format!("xsl:template: error duplicate name '{n}'")));
            }
            self.named.insert(key, index);
        }
        // match == NULL (:2069-2077): name-only templates register without
        // patterns; neither attribute is a FATAL error.
        let Some(match_pat) = match_pat else {
            if name.is_none() {
                return Err(reject(
                    "xsl:template: need to specify match or name attribute".to_string(),
                ));
            }
            return Ok(());
        };
        // Compile the pattern (:2080-2083, novar=1 — template patterns forbid
        // $var references). Ok(None) is path B: accepted, unregistered.
        let scope = self.scope.of(doc, tmpl);
        let list = compile_pattern_in(&match_pat, doc, tmpl, scope, file).inspect_err(|error| {
            // The error has all the lines.
            let mut diag = diag_at_inst(doc, file, tmpl, error.verbatim().to_string());
            diag.context = false;
            diags.push(after_content(diag));
        })?;
        let Some(list) = list else {
            diags.push(after_content(null_pattern_diag(doc, file, tmpl)));
            return Ok(());
        };
        for mut comp in list {
            // An explicit @priority overrides the compiled default on EVERY
            // alternative (:2096-2097); without it each keeps its own default.
            if priority != XSLT_PAT_NO_PRIORITY {
                comp.priority = priority;
            }
            // comp->mode / comp->modeURI (:2092-2095): the template's @mode,
            // interned by libxslt (we store owned strings). The matcher compares
            // these against the applied mode.
            comp.mode = mode.clone();
            comp.mode_uri = mode_uri.clone();
            let entry = PatternEntry {
                comp,
                template: index,
            };
            self.register(entry, mode.as_deref(), mode_uri.as_deref())?;
        }
        Ok(())
    }

    /// Register the implicit template of a literal-result stylesheet
    /// (xslt.c:6530-6544): ONE template with `match="/"`, elem = the document
    /// node, no name/mode, default priority. The stylesheet's OWN document node
    /// and no owner URL (it is not folded in from an include).
    pub fn add_literal_result_template(&mut self, doc: &Document) -> Result<(), Error> {
        self.add_folded_literal_template(doc, doc.root(), None)
    }

    /// Register the implicit template of a LITERAL-RESULT stylesheet
    /// that was FOLDED IN from an `xsl:include` — the same fields
    /// [`Self::add_literal_result_template`] stamps, but for an `elem` that is
    /// NOT this style's own document node and an `owner_url` naming the included
    /// file.
    ///
    /// libxslt does NOT re-parse an included literal-result root as a top-level
    /// `xsl:template`: `xsltParseStylesheetInclude` (imports.c:265) calls
    /// `xsltParseStylesheetProcess(style, include->doc)`, which takes the
    /// `literal_result` branch (xslt.c:6519-6544) and builds the template
    /// DIRECTLY — `xsltNewTemplate`, `template->match = "/"`,
    /// `template->elem = (xmlNodePtr) doc`, `template->content = doc->children`
    /// — then `xsltAddTemplate`. Going through [`Self::add_template`] instead
    /// would re-read `@match`/`@name` off the DOCUMENT node, which carries no
    /// attributes, and fail with "need to specify match or name attribute".
    pub fn add_folded_literal_template(
        &mut self,
        doc: &Document,
        elem: NodeId,
        owner_url: Option<String>,
    ) -> Result<(), Error> {
        let position = self.templates.len();
        self.templates.push(Template {
            elem,
            name: None,
            name_uri: None,
            mode: None,
            mode_uri: None,
            // xslt.c:6536 — `template->match = xmlStrdup("/")`.
            r#match: Some("/".to_string()),
            priority: XSLT_PAT_NO_PRIORITY,
            position,
            owner_url: owner_url.map(Arc::from),
            // Filled by `Stylesheet::fill_inherited_ns`; a literal-result
            // template's elem is a DOCUMENT node, so the fill leaves it
            // empty (xsltGetInheritedNsList walks no ancestors).
            inherited_ns: NsList::default(),
        });
        let index = self.templates.len() - 1;
        // "/" compiles to [Root, End] → rootMatch; it always compiles. The
        // context node only seeds the pattern's namespace scope (`ns_scope_of`),
        // which is empty for a document node — and "/" carries no names.
        let list =
            compile_pattern("/", doc, elem, true, None)?.expect("the root pattern always compiles");
        for comp in list {
            let entry = PatternEntry {
                comp,
                template: index,
            };
            self.register(entry, None, None)?;
        }
        Ok(())
    }

    /// Place one registered alternative into its bucket and priority-sorted
    /// list (pattern.c:2102-2206).
    fn register(
        &mut self,
        entry: PatternEntry,
        mode: Option<&str>,
        mode_uri: Option<&str>,
    ) -> Result<(), Error> {
        let bucket = bucket_of(&entry)?;
        match bucket {
            Bucket::Named(name) => {
                let key = (name, mode.map(str::to_string), mode_uri.map(str::to_string));
                let list = self.by_name.entry(key).or_default();
                insert_entry(list, entry);
            }
            Bucket::Elem => insert_entry(&mut self.elem, entry),
            Bucket::Attr => insert_entry(&mut self.attr, entry),
            Bucket::Pi => insert_entry(&mut self.pi, entry),
            Bucket::Comment => insert_entry(&mut self.comment, entry),
            Bucket::Text => insert_entry(&mut self.text, entry),
            Bucket::Root => insert_entry(&mut self.root, entry),
            Bucket::Key => insert_entry(&mut self.key, entry),
        }
        Ok(())
    }
}

/// The attributes of an `xsl:template` element.
pub(crate) struct Head {
    mode: Option<String>,
    mode_uri: Option<String>,
    match_pat: Option<String>,
    priority: f32,
    name: Option<String>,
    name_uri: Option<String>,
}

impl Head {
    /// Read them. A template with an error here is not registered, and nobody looks at its body.
    pub(crate) fn read(
        doc: &Document,
        tmpl: NodeId,
        file: Option<&str>,
        diags: &mut Vec<CompileDiag>,
    ) -> Result<Head, Error> {
        // --- attribute parsing (xslt.c:5424-5489) --------------------------
        // @mode: xmlGetNsProp(template, "mode", NULL) + xsltGetQNameURI; a
        // NULL pointer back means errors++ (goto error skips registration —
        // fatal either way).
        let mut mode: Option<String> = None;
        let mut mode_uri: Option<String> = None;
        if let Some(v) = plain_attr(doc, tmpl, "mode") {
            // xslt.c:5431 — `xsltGetQNameURI`, so the BARE line.
            let (local, uri) = get_qname_uri(
                doc,
                tmpl,
                v,
                QNameSite::Plain,
                DiagSeverity::Error,
                Some(diags),
            )?;
            mode = Some(local);
            mode_uri = uri;
        }
        // @match.
        let match_pat = plain_attr(doc, tmpl, "match").map(str::to_string);
        // @priority: xmlXPathStringEvalNumber cast to float (:5457). Garbage
        // (including the empty string) is NaN — which then compares false
        // everywhere, exactly as in C.
        let mut priority = XSLT_PAT_NO_PRIORITY;
        if let Some(v) = plain_attr(doc, tmpl, "priority") {
            priority = safexslt_xpath::value::parse_number(v) as f32;
        }
        // @name: QName split + NCName validation of the local part (:5462-5489).
        let mut name: Option<String> = None;
        let mut name_uri: Option<String> = None;
        if let Some(v) = plain_attr(doc, tmpl, "name") {
            let (local, uri) = get_qname_uri(
                doc,
                tmpl,
                v,
                QNameSite::Plain,
                DiagSeverity::Error,
                Some(diags),
            )?;
            if !validate_ncname(&local) {
                // xslt.c:5474-5479 — `xsltTransformError(NULL, style, template, "xsl:template :
                // error invalid name '%s'\n", prop)` + `errors++` (FATAL). The context line carries
                // the TEMPLATE node's own file/line/name (`element template`), and `prop` is the
                // LOCAL part `xsltGetQNameURI` cut the attribute value at (xsltutils.c:893), so
                // `name="p:"` prints `''` and `name="p:a:b"` prints `'a:b'` — NOT the raw value.
                // The recorded line and our rejection text are the SAME string (the rule: the two
                // cannot drift).
                let message = invalid_name_message(&local);
                diags.push(diag_at_inst(doc, file, tmpl, message.clone()));
                return Err(Error::Stylesheet(message));
            }
            name = Some(local);
            name_uri = uri;
        }
        Ok(Head {
            mode,
            mode_uri,
            match_pat,
            priority,
            name,
            name_uri,
        })
    }
}

/// The lookup bucket a compiled alternative lands in, from `steps[0].op`
/// (pattern.c:2102-2154).
enum Bucket {
    /// The `templatesHash` name lists (ATTR/PI/ELEM with a value).
    Named(String),
    Elem,
    Attr,
    Pi,
    Comment,
    Text,
    Root,
    Key,
}

fn bucket_of(entry: &PatternEntry) -> Result<Bucket, Error> {
    let step = &entry.comp.steps[0];
    // The END/PREDICATE arm (:2125-2134, "invalid compiled pattern") is
    // libxslt's defensive error — unreachable for compiled patterns (the last
    // pattern step always precedes the predicates in the reversed list). Kept
    // as an error for fidelity; it never frees anything here.
    if matches!(step.op, PatOp::End | PatOp::Predicate) {
        return Err(Error::Stylesheet(
            "xsltAddTemplate: invalid compiled pattern".into(),
        ));
    }
    // ATTR/PI/ELEM with a value select by name; the value-less forms fall
    // through to their generic lists (and ELEM/NS/ID/ALL/NODE/PARENT/ANCESTOR
    // to elemMatch).
    if matches!(step.op, PatOp::Attr | PatOp::Elem | PatOp::Pi) {
        if let Some(v) = &step.value {
            return Ok(Bucket::Named(v.clone()));
        }
    }
    Ok(match step.op {
        PatOp::Attr => Bucket::Attr,
        PatOp::Pi => Bucket::Pi,
        PatOp::Root => Bucket::Root,
        PatOp::Key => Bucket::Key,
        PatOp::Comment => Bucket::Comment,
        PatOp::Text => Bucket::Text,
        // Parent/Ancestor/Id/Ns/All/Node → elemMatch (:2109-2124); Elem and
        // Node without a value also land there (:2147-2153).
        _ => Bucket::Elem,
    })
}

/// Insert into a priority-sorted list — `xsltAddTemplate`'s insertion
/// (pattern.c:2173-2186 for the hash lists, :2194-2205 for the generic ones;
/// the two blocks are identical):
///
/// * head-insert when the head's priority `<=` the new one — **on a tie the
///   LATER stylesheet template ends up FIRST** (the C comment at :2168-2172:
///   "one must choose among the matching template rules that are left, the one
///   that occurs last in the stylesheet");
/// * else walk to the first entry with priority `<=` the new one and insert
///   before it; append when none qualifies.
///
/// A NaN priority compares false everywhere → the entry appends last, exactly
/// as in C (and in Rust).
fn insert_entry(list: &mut Vec<PatternEntry>, entry: PatternEntry) {
    let pos = list
        .iter()
        .position(|e| e.comp.priority <= entry.comp.priority)
        .unwrap_or(list.len());
    list.insert(pos, entry);
}

/// The message of the ONE `xsltTransformError` site
/// `xsltParseStylesheetTemplate` reaches on a load that a user can write
/// (xslt.c:5475-5476). `local` is the LOCAL part of `@name` after
/// `xsltGetQNameURI` cut it, which is what the C prints. The other arm, the
/// operation-limit check (:5393-5400, `"XSLT parser operation limit exceeded"`
/// with `node = NULL` → a bare `compilation error` context line), is UNREACHABLE
/// from the CLI: `opLimit` is only ever set by libxslt's own fuzz harness
/// (tests/fuzz/fuzz.c:310), never by `xsltproc`, and our compile has no
/// operation counter. The two `goto error` arms (:5432-5434 `@mode`, :5470-5472
/// `@name`) are `style->errors++` with NO message — their line is
/// `xsltGetQNameURI`'s `xsltGenericError`, the debt.
fn invalid_name_message(local: &str) -> String {
    format!("xsl:template : error invalid name '{local}'")
}

/// `xsltGetQNameURI` (xsltutils.c:837): split `qname` at the FIRST ':' and
/// resolve the prefix against the namespaces in scope at `node`.
///
/// * `Ok((local, uri))` — success; `uri` is `Some` only when the name was
///   prefixed. The magical `xml:` prefix (the first four bytes "xml:") resolves
///   to [`XML_NS`] without a declaration — but a bare `"xml:"` (nothing after
///   the colon) returns the pointer UNCHANGED with a NULL URI, so the caller
///   uses the whole string as the name (xsltutils.c:876-877). An EMPTY name
///   behaves the same (:846-847).
/// * A LEADING ':' (:858-859, "nasty but valid") ALSO returns NULL with the
///   pointer UNCHANGED — the caller keeps the WHOLE string as the name with no
///   URI; it is NOT an error. Probes: `<xsl:key name=":x">` loads and
///   `key(':x',…)` matches (C1); a template `mode=":m"` loads (D4 — the ACTIVE
///   parser xslt.c:5382 does no NCName check on @mode). Only the
///   unresolvable-prefix path (:884-892) sets the caller's pointer to NULL.
/// * `Err(_)` — libxslt's error path that sets the caller's pointer to NULL
///   (→ `style->errors++`): the prefix is not bound (:884-892). Callers that
///   must reject a leading ':' do it themselves (`xsl:template @name`'s
///   NCName check, xslt.c:5467-5471; the variable/param paths'
///   `xmlValidateQName`, preproc.c:1284).
///
/// The two libxslt functions write DIFFERENT unbound-prefix lines,
/// so the caller says which one it is ([`QNameSite`]) and hands a diagnostic
/// sink when it has one. [`QNameSite::Plain`] records the BARE
/// `xsltGenericError` line and [`QNameSite::Dictionary`] the `xsltTransformError`
/// pair; the returned `Error` carries the SAME text, so the line a user reads and
/// the line the CLI prints on the failure road cannot drift.
/// `diags` is `None` where no sink is threaded (the engine-start sites, whose
/// precomp has no `compile_inner` sink — the reach problem).
/// `severity` is the caller's arm counter — the recorded
/// unbound-prefix line carries it, so decimal-format's `warnings++` (xslt.c:1442)
/// is counted while every `errors++` caller stays uncounted.
pub(crate) fn get_qname_uri(
    doc: &Document,
    node: NodeId,
    qname: &str,
    site: QNameSite,
    severity: DiagSeverity,
    diags: Option<&mut Vec<CompileDiag>>,
) -> Result<(String, Option<String>), Error> {
    if qname.is_empty() {
        // (qname == NULL) || (*qname == 0) → return NULL, pointer unchanged.
        return Ok((String::new(), None));
    }
    if qname.starts_with(':') {
        // "nasty but valid" (:858-859): NULL returned, *name UNCHANGED → the
        // caller uses the whole string as the name, no URI.
        return Ok((qname.to_string(), None));
    }
    if let Some(local) = qname.strip_prefix("xml:") {
        if local.is_empty() {
            // qname[4] == 0 → return NULL, pointer unchanged: the caller uses
            // the whole "xml:" as the name with no URI (xsltutils.c:876-877).
            return Ok((qname.to_string(), None));
        }
        return Ok((local.to_string(), Some(XML_NS.to_string())));
    }
    match qname.find(':') {
        None => Ok((qname.to_string(), None)),
        Some(idx) => {
            let prefix = &qname[..idx];
            let local = &qname[idx + 1..];
            match doc.resolve_namespace(node, prefix) {
                Some(href) => Ok((local.to_string(), Some(href.to_string()))),
                // The line libxslt writes here, recorded AND
                // returned as the rejection text (xsltutils.c:884-888 for Plain,
                // :953-958 for Dictionary).
                None => {
                    let line = unbound_prefix_line(qname, prefix, site);
                    if let Some(sink) = diags {
                        // Per-caller severity. decimal-format's
                        // unbound-prefix arm (xslt.c:1442) is a `warnings++`, so it
                        // passes [`DiagSeverity::Warning`] and the capi parse counts
                        // it; every other caller is an `errors++` arm or a no-counter
                        // one, passing Error (the count reads ONLY Warning).
                        let diag = match site {
                            QNameSite::Plain => diag_line_at_sev(doc, node, line.clone(), severity),
                            QNameSite::Dictionary => {
                                diag_at_url(doc, doc.url.as_deref(), node, line.clone(), severity)
                            }
                        };
                        sink.push(diag);
                    }
                    Err(Error::Stylesheet(line))
                }
            }
        }
    }
}

/// `xmlValidateNCName(value, 0)` (tree.c:355) via `xmlScanName` with
/// `XML_SCAN_NC` (parser.c:3088): the FIRST character must be a 5th-edition
/// NameStartChar, the rest NameChars, and ':' STOPS the scan (so a ':' anywhere
/// is invalid even though it is a name char); the whole string must be
/// consumed. An empty string is invalid (`cur == value` → 1).
pub(crate) fn validate_ncname(s: &str) -> bool {
    let mut iter = s.chars();
    match iter.next() {
        None => return false,
        Some(c) if c == ':' || !crate::parse::parser::is_name_start(c) => return false,
        Some(_) => {}
    }
    iter.all(|c| c != ':' && crate::parse::parser::is_name_char(c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile::{Stylesheet, TopLevelKind, compile_diag_lines};
    use crate::parse::{XSLT_PARSE_OPTIONS, parse, parse_at};
    use crate::tree::{NodeId, NodeKind};

    const XSLT_NS: &str = "http://www.w3.org/1999/XSL/Transform";

    /// A stylesheet root declaring `xmlns:p="urn:p"`, with the given children.
    fn sheet(body: &str) -> String {
        format!(
            r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="{XSLT_NS}" xmlns:p="urn:p">
{body}
</xsl:stylesheet>
"#
        )
    }

    fn compile(xsl: &str) -> Result<Stylesheet, Error> {
        let doc = parse(xsl.as_bytes()).map_err(|e| Error::Xml(format!("stylesheet: {e}")))?;
        Stylesheet::compile(doc)
    }

    /// What the rejection of a stylesheet says.
    fn rejection(xsl: &str) -> String {
        compile(xsl).unwrap_err().verbatim().to_string()
    }

    fn tmpl(xsl: &str) -> NodeId {
        let s = compile(xsl).unwrap();
        s.top_level
            .iter()
            .find(|&&(k, _)| k == TopLevelKind::Template)
            .map(|&(_, n)| n)
            .expect("a template")
    }

    /// The registered pattern lists of a compiled stylesheet, as counts:
    /// [by_name, elem, attr, pi, comment, text, root, key].
    fn list_counts(s: &Stylesheet) -> [usize; 8] {
        let r = &s.registry;
        [
            r.by_name.len(),
            r.elem.len(),
            r.attr.len(),
            r.pi.len(),
            r.comment.len(),
            r.text.len(),
            r.root.len(),
            r.key.len(),
        ]
    }

    #[test]
    fn identity_registers_attr_and_elem_alternatives() {
        let xsl = format!(
            r#"<?xml version="1.0"?>
<xsl:stylesheet version="1.0" xmlns:xsl="{XSLT_NS}">
  <xsl:template match="@*|node()">
    <xsl:copy><xsl:apply-templates select="@*|node()"/></xsl:copy>
  </xsl:template>
</xsl:stylesheet>
"#
        );
        let s = compile(&xsl).unwrap();
        // "@*" → attrMatch, "node()" → elemMatch; no named lists.
        assert_eq!(list_counts(&s), [0, 1, 1, 0, 0, 0, 0, 0]);
        assert_eq!(s.registry.templates.len(), 1);
        let t = &s.registry.templates[0];
        assert_eq!(t.name, None);
        assert_eq!(t.mode, None);
        assert_eq!(t.priority, XSLT_PAT_NO_PRIORITY);
        assert_eq!(t.position, 0);
        assert_eq!(s.registry.elem[0].template, 0);
        assert_eq!(s.registry.attr[0].template, 0);
    }

    #[test]
    fn named_template_registers_without_patterns() {
        let s = compile(&sheet(r#"  <xsl:template name="x"/>"#)).unwrap();
        assert_eq!(s.registry.named.len(), 1);
        assert_eq!(s.registry.named.get(&("x".to_string(), None)), Some(&0));
        // No patterns anywhere (match is absent → named-only, pattern.c:2076).
        assert_eq!(list_counts(&s), [0; 8]);
        assert_eq!(s.registry.templates.len(), 1);
        assert_eq!(s.registry.templates[0].name.as_deref(), Some("x"));
    }

    #[test]
    fn duplicate_named_template_is_fatal() {
        let s = compile(&sheet(
            r#"  <xsl:template name="x"/>
  <xsl:template name="x"/>"#,
        ));
        assert!(s.is_err());
        // The same name in a DIFFERENT URI is not a duplicate (pattern.c:2055).
        let s2 = compile(&sheet(
            r#"  <xsl:template name="p:x"/>
  <xsl:template name="x"/>"#,
        ));
        assert!(s2.is_ok());
    }

    #[test]
    fn template_without_match_or_name_is_fatal() {
        assert!(compile(&sheet(r#"  <xsl:template/>"#)).is_err());
    }

    #[test]
    fn name_and_match_register_both() {
        let s = compile(&sheet(r#"  <xsl:template name="x" match="foo"/>"#)).unwrap();
        assert_eq!(s.registry.named.len(), 1);
        // "foo" → ELEM with a value → the named list ("foo", no mode).
        let list = s
            .registry
            .by_name
            .get(&("foo".to_string(), None, None))
            .unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].template, 0);
    }

    #[test]
    fn priority_attribute_overrides_the_default() {
        let s = compile(&sheet(r#"  <xsl:template match="foo" priority="2"/>"#)).unwrap();
        let list = s
            .registry
            .by_name
            .get(&("foo".to_string(), None, None))
            .unwrap();
        assert_eq!(list[0].comp.priority, 2.0);
        // Garbage (and the empty string) parse to NaN — xmlXPathStringEvalNumber
        // returns NaN for both, and NaN != XSLT_PAT_NO_PRIORITY so it overrides.
        let s2 = compile(&sheet(r#"  <xsl:template match="foo" priority="abc"/>"#)).unwrap();
        let l2 = s2
            .registry
            .by_name
            .get(&("foo".to_string(), None, None))
            .unwrap();
        assert!(l2[0].comp.priority.is_nan());
        let s3 = compile(&sheet(r#"  <xsl:template match="foo" priority=""/>"#)).unwrap();
        let l3 = s3
            .registry
            .by_name
            .get(&("foo".to_string(), None, None))
            .unwrap();
        assert!(l3[0].comp.priority.is_nan());
        // A negative explicit priority keeps the template's own value too.
        let s4 = compile(&sheet(r#"  <xsl:template match="foo" priority="-0.5"/>"#)).unwrap();
        assert_eq!(s4.registry.templates[0].priority, -0.5);
    }

    #[test]
    fn tie_gives_the_later_template_the_head() {
        // Two identical patterns: both priority 0 → head-insert on ties →
        // the SECOND stylesheet template ends up first (pattern.c:2173).
        let s = compile(&sheet(
            r#"  <xsl:template match="foo"/>
  <xsl:template match="foo"/>"#,
        ))
        .unwrap();
        let list = s
            .registry
            .by_name
            .get(&("foo".to_string(), None, None))
            .unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].template, 1); // later template first
        assert_eq!(list[1].template, 0);
    }

    #[test]
    fn higher_priority_templates_come_first() {
        // Insertion order: T1 (default 0), T2 (-1), T3 (+1).
        // T2: head 0 <= -1 is false → append → [T1, T2].
        // T3: head 0 <= 1 → head-insert → [T3, T1, T2].
        let s = compile(&sheet(
            r#"  <xsl:template match="foo"/>
  <xsl:template match="foo" priority="-1"/>
  <xsl:template match="foo" priority="1"/>"#,
        ))
        .unwrap();
        let list = s
            .registry
            .by_name
            .get(&("foo".to_string(), None, None))
            .unwrap();
        let order: Vec<usize> = list.iter().map(|e| e.template).collect();
        assert_eq!(order, vec![2, 0, 1]);
    }

    #[test]
    fn path_b_template_is_accepted_but_unregistered() {
        // match=" " compiles to NOTHING without an error (pattern.c:1873):
        // the template exists but no pattern list holds it.
        let s = compile(&sheet(r#"  <xsl:template match=" "/>"#)).unwrap();
        assert_eq!(s.registry.templates.len(), 1);
        assert_eq!(list_counts(&s), [0; 8]);
        // A wholly empty pattern IS fatal (pattern.c:1971).
        assert!(compile(&sheet(r#"  <xsl:template match=""/>"#)).is_err());
        // A failing alternative is fatal too.
        assert!(compile(&sheet(r#"  <xsl:template match="foo bar"/>"#)).is_err());
    }

    #[test]
    fn buckets_follow_steps0_op() {
        // (match, expected bucket) — one pattern per stylesheet so the counts
        // are unambiguous.
        let cases: &[(&str, usize)] = &[
            ("*", 1),                        // ALL → elemMatch
            ("node()", 1),                   // NODE → elemMatch
            ("p:*", 1),                      // NS → elemMatch (pattern.c:2121)
            ("id('x')", 1),                  // ID → elemMatch (:2119)
            ("@*", 2),                       // ATTR null → attrMatch
            ("text()", 5),                   // TEXT → textMatch
            ("comment()", 4),                // COMMENT → commentMatch
            ("processing-instruction()", 3), // PI null → piMatch
            ("/", 6),                        // ROOT → rootMatch
            ("key('k','v')", 7),             // KEY → keyMatch
        ];
        for (match_pat, slot) in cases {
            let s = compile(&sheet(&format!(r#"  <xsl:template match="{match_pat}"/>"#))).unwrap();
            let c = list_counts(&s);
            assert_eq!(c[*slot], 1, "match={match_pat:?}");
        }
        // Named-list cases: "foo/bar" → by_name "bar"; "@foo" → "foo";
        // "processing-instruction('x')" → "x"; "child::foo" → "foo".
        for (match_pat, name) in [
            ("foo/bar", "bar"),
            ("@foo", "foo"),
            ("processing-instruction('x')", "x"),
            ("child::foo", "foo"),
            ("//foo", "foo"),
        ] {
            let s = compile(&sheet(&format!(r#"  <xsl:template match="{match_pat}"/>"#))).unwrap();
            assert!(
                s.registry
                    .by_name
                    .contains_key(&(name.to_string(), None, None)),
                "match={match_pat:?} should register under '{name}'"
            );
        }
    }

    #[test]
    fn mode_splitting_and_keying() {
        // mode="m" → key ("foo", Some("m"), None).
        let s = compile(&sheet(r#"  <xsl:template match="foo" mode="m"/>"#)).unwrap();
        assert!(
            s.registry
                .by_name
                .contains_key(&("foo".to_string(), Some("m".to_string()), None))
        );
        assert_eq!(s.registry.templates[0].mode.as_deref(), Some("m"));
        // Prefixed mode: local "m", URI from the prefix.
        let s2 = compile(&sheet(r#"  <xsl:template match="foo" mode="p:m"/>"#)).unwrap();
        let t = &s2.registry.templates[0];
        assert_eq!(t.mode.as_deref(), Some("m"));
        assert_eq!(t.mode_uri.as_deref(), Some("urn:p"));
        assert!(s2.registry.by_name.contains_key(&(
            "foo".to_string(),
            Some("m".to_string()),
            Some("urn:p".to_string())
        )));
        // The magical xml: prefix.
        let s3 = compile(&sheet(r#"  <xsl:template match="foo" mode="xml:x"/>"#)).unwrap();
        let t3 = &s3.registry.templates[0];
        assert_eq!(t3.mode.as_deref(), Some("x"));
        assert_eq!(
            t3.mode_uri.as_deref(),
            Some("http://www.w3.org/XML/1998/namespace")
        );
        // An unresolvable prefix is fatal (xsltutils.c:884-892) — DEFERRED to the
        // engine-start walk.
        assert_eq!(
            rejection(&sheet(r#"  <xsl:template match="foo" mode="q:m"/>"#)),
            "q:m : no namespace bound to prefix q"
        );
        // A leading ':' is NOT an error: xsltGetQNameURI returns NULL leaving
        // *name unchanged (xsltutils.c:858-859) and the ACTIVE template parser
        // (xslt.c:5421-5444) does no NCName check on @mode → the whole string
        // is the mode (probe D4: mode=":m" loads, key registers under ":m").
        let s6 = compile(&sheet(r#"  <xsl:template match="foo" mode=":m"/>"#)).unwrap();
        let t6 = &s6.registry.templates[0];
        assert_eq!(t6.mode.as_deref(), Some(":m"));
        assert_eq!(t6.mode_uri, None);
        assert!(s6.registry.by_name.contains_key(&(
            "foo".to_string(),
            Some(":m".to_string()),
            None
        )));
        // A trailing ':' with a bound prefix → local "" + URI; still no NCName
        // check on @mode (probe D3: mode="p:" loads).
        let s7 = compile(&sheet(r#"  <xsl:template match="foo" mode="p:"/>"#)).unwrap();
        let t7 = &s7.registry.templates[0];
        assert_eq!(t7.mode.as_deref(), Some(""));
        assert_eq!(t7.mode_uri.as_deref(), Some("urn:p"));
        // An empty mode is NOT an error: the whole string is the name (:846).
        let s4 = compile(&sheet(r#"  <xsl:template match="foo" mode=""/>"#)).unwrap();
        assert_eq!(s4.registry.templates[0].mode.as_deref(), Some(""));
        // A bare "xml:" keeps the whole string (xsltutils.c:876-877).
        let s5 = compile(&sheet(r#"  <xsl:template match="foo" mode="xml:"/>"#)).unwrap();
        let t5 = &s5.registry.templates[0];
        assert_eq!(t5.mode.as_deref(), Some("xml:"));
        assert_eq!(t5.mode_uri, None);
    }

    #[test]
    fn name_qname_and_ncname_rules() {
        // Prefixed name.
        let s = compile(&sheet(r#"  <xsl:template name="p:x"/>"#)).unwrap();
        let t = &s.registry.templates[0];
        assert_eq!(t.name.as_deref(), Some("x"));
        assert_eq!(t.name_uri.as_deref(), Some("urn:p"));
        // An unresolvable prefix is fatal (xsltutils.c:884-892) — DEFERRED to the
        // engine-start walk.
        assert_eq!(
            rejection(&sheet(r#"  <xsl:template name="q:x"/>"#)),
            "q:x : no namespace bound to prefix q"
        );
        // A leading ':' survives get_qname_uri unchanged (no URI, whole name)
        // but then fails the NCName check (xslt.c:5467-5471; probe E1:
        // "xsl:template : error invalid name ':x'").
        assert!(compile(&sheet(r#"  <xsl:template name=":x"/>"#)).is_err());
        // A trailing ':' with a bound prefix → local "" → NCName("") is
        // invalid (probe E2: "xsl:template : error invalid name ''").
        assert!(compile(&sheet(r#"  <xsl:template name="p:"/>"#)).is_err());
        // NCName validation of the local part (xslt.c:5474): digits, empty,
        // and embedded ':' (from a:b:c splitting) are invalid.
        assert!(compile(&sheet(r#"  <xsl:template name="1foo"/>"#)).is_err());
        assert!(compile(&sheet(r#"  <xsl:template name=""/>"#)).is_err());
        assert!(compile(&sheet(r#"  <xsl:template name="p:a:b"/>"#)).is_err());
        // Valid names with '.', '-', '_' pass.
        assert!(compile(&sheet(r#"  <xsl:template name="a-b_c.d"/>"#)).is_ok());
        // The magical xml: prefix works for names too.
        let s2 = compile(&sheet(r#"  <xsl:template name="xml:x"/>"#)).unwrap();
        let t2 = &s2.registry.templates[0];
        assert_eq!(t2.name.as_deref(), Some("x"));
        assert_eq!(
            t2.name_uri.as_deref(),
            Some("http://www.w3.org/XML/1998/namespace")
        );
    }

    /// Compile with the diagnostic sink and return the stderr lines
    /// the CLI prints for them (the `xsltPrintErrorContext` context line and the
    /// message, in order).
    fn compile_with_diags(xsl: &str) -> (Result<Stylesheet, Error>, Vec<String>) {
        // `parse_at` with the base URI is what gives the document its URL and its
        // line numbers (the same shape compile.rs's own sink tests use).
        let doc = parse_at(xsl.as_bytes(), Some("style.xsl"), XSLT_PARSE_OPTIONS).expect("parses");
        let mut diags = Vec::new();
        let r = Stylesheet::compile_at_with_diags(doc, Some("style.xsl"), &mut diags, None, None);
        (r, compile_diag_lines(&diags))
    }

    #[test]
    fn an_invalid_name_records_the_libxslt_pair() {
        // xslt.c:5474-5479: the context line carries the TEMPLATE node's own file/line/name
        // (`element template` — libxml2 splits the prefix off), and the message carries the LOCAL
        // part. Probed (line 4 there, rc 5).
        let (r, lines) = compile_with_diags(&sheet(r#"  <xsl:template name="1foo"/>"#));
        assert!(r.is_err(), "style->errors++ must fail the load");
        assert_eq!(
            lines,
            vec![
                "compilation error: file style.xsl line 3 element template".to_string(),
                "xsl:template : error invalid name '1foo'".to_string(),
            ]
        );
    }

    /// `xsltGetQNameURI`'s unbound-prefix arm (xsltutils.c:884-888) is a BARE `xsltGenericError`:
    /// the WHOLE value, the local part, then the prefix again, with NO context line. Both `@name`
    /// (:5469) and `@mode` (:5260/5431) resolve through it. Probed.
    #[test]
    fn an_unbound_template_prefix_records_the_bare_line() {
        let (r, lines) =
            compile_with_diags(&sheet(r#"  <xsl:template name="zz:k"><o/></xsl:template>"#));
        assert!(r.is_err());
        assert_eq!(lines, ["zz:k : no namespace bound to prefix zz"]);
    }

    #[test]
    fn an_unbound_template_mode_prefix_records_the_bare_line() {
        let (r, lines) = compile_with_diags(&sheet(
            r#"  <xsl:template mode="zz:m" match="/"><o/></xsl:template>"#,
        ));
        assert!(r.is_err());
        assert_eq!(lines, ["zz:m : no namespace bound to prefix zz"]);
    }

    /// xslt.c:5432-5437 `goto error`s on a bad `@mode` BEFORE
    /// `@name` is read (:5469), so a template carrying BOTH unbound prefixes
    /// writes ONE line, not two. The engine-start walk stops at the first failure
    /// the same way.
    #[test]
    fn a_mode_rejected_before_name_prints_one_line_only() {
        assert_eq!(
            rejection(&sheet(
                r#"  <xsl:template mode="zz:m" name="qq:n" match="/"><o/></xsl:template>"#,
            )),
            "zz:m : no namespace bound to prefix zz"
        );
    }

    #[test]
    fn the_invalid_name_message_carries_the_local_part() {
        // `xsltGetQNameURI` CUTS the attribute value at the colon
        // (xsltutils.c:893), so the message prints what is left — probes
        // p2-pfx/p3-colon/p4-abc against the judge.
        for (attr, expected) in [
            ("p:", "''"),       // local "" (probe p2)
            (":x", "':x'"),     // leading ':' → unchanged (probe p3)
            ("p:a:b", "'a:b'"), // local after the FIRST colon (probe p4)
            ("", "''"),         // empty → unchanged (xsltutils.c:846)
            ("1foo", "'1foo'"),
        ] {
            let (_, lines) =
                compile_with_diags(&sheet(&format!(r#"  <xsl:template name="{attr}"/>"#)));
            assert_eq!(
                lines.last().map(String::as_str),
                Some(format!("xsl:template : error invalid name {expected}").as_str()),
                "name={attr:?}"
            );
        }
    }

    #[test]
    fn every_bad_template_records_its_pair_in_document_order() {
        // libxslt CONTINUES the top-level walk after `style->errors++` (it is only READ at the end,
        // xslt.c:6715), so both pairs are written.
        let (r, lines) = compile_with_diags(&sheet(
            r#"  <xsl:template name="1one"/>
  <xsl:template name="2two"/>"#,
        ));
        assert!(r.is_err());
        assert_eq!(
            lines,
            vec![
                "compilation error: file style.xsl line 3 element template".to_string(),
                "xsl:template : error invalid name '1one'".to_string(),
                "compilation error: file style.xsl line 4 element template".to_string(),
                "xsl:template : error invalid name '2two'".to_string(),
            ]
        );
    }

    #[test]
    fn a_valid_template_records_no_diagnostics() {
        // The control (probe p7-ok): a named template, a prefixed one and a mode
        // all parse cleanly, so NOTHING is recorded.
        let (r, lines) = compile_with_diags(&sheet(
            r#"  <xsl:template name="good"/>
  <xsl:template name="p:good" mode="m"/>
  <xsl:template match="/" name="xml:good"/>"#,
        ));
        assert!(r.is_ok(), "{r:?}");
        assert!(lines.is_empty(), "got: {lines:?}");
    }

    #[test]
    fn positions_are_document_order() {
        let s = compile(&sheet(
            r#"  <xsl:template name="a"/>
  <xsl:template name="b"/>
  <xsl:template name="c"/>"#,
        ))
        .unwrap();
        let pos: Vec<usize> = s.registry.templates.iter().map(|t| t.position).collect();
        assert_eq!(pos, vec![0, 1, 2]);
    }

    #[test]
    fn literal_result_gets_the_implicit_root_template() {
        // xslt.c:6530-6544: one implicit template with match="/".
        let xsl = r#"<?xml version="1.0"?>
<foo xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xsl:version="1.0">hi</foo>
"#;
        let doc = parse(xsl.as_bytes()).unwrap();
        let root = doc.root();
        let s = Stylesheet::compile(doc).unwrap();
        assert_eq!(s.registry.templates.len(), 1);
        let t = &s.registry.templates[0];
        assert_eq!(t.elem, root); // the document node (xslt.c:6542)
        assert_eq!(t.priority, XSLT_PAT_NO_PRIORITY);
        assert_eq!(s.registry.root.len(), 1);
        assert_eq!(s.registry.root[0].comp.priority, 0.5); // "/" default
        assert_eq!(s.registry.root[0].template, 0);
    }

    #[test]
    fn folded_literal_template_stamps_elem_and_owner_url() {
        // The folded registration takes an EXPLICIT elem (the
        // included document's node in the merged arena) and an owner URL —
        // `add_literal_result_template` is the same call with `doc.root()` and
        // no URL. xslt.c:6530-6544: match="/", no name/mode, default priority.
        let xsl = r#"<?xml version="1.0"?>
<foo xmlns:xsl="http://www.w3.org/1999/XSL/Transform" xsl:version="1.0">hi</foo>
"#;
        let doc = parse(xsl.as_bytes()).unwrap();
        let mut reg = TemplateRegistry::default();
        reg.add_folded_literal_template(&doc, doc.root(), Some("inc.xsl".to_string()))
            .unwrap();
        assert_eq!(reg.templates.len(), 1);
        let t = &reg.templates[0];
        assert_eq!(t.elem, doc.root());
        assert_eq!(t.name, None);
        assert_eq!(t.mode, None);
        assert_eq!(t.priority, XSLT_PAT_NO_PRIORITY);
        assert_eq!(t.position, 0);
        assert_eq!(t.owner_url.as_deref(), Some("inc.xsl"));
        // "/" → rootMatch, default priority 0.5 (pattern.c:1959).
        assert_eq!(reg.root.len(), 1);
        assert_eq!(reg.root[0].comp.priority, 0.5);
        assert_eq!(reg.root[0].template, 0);
        // The two entry points agree: a principal literal-result template is
        // the same registration with elem = its own document node, no URL.
        let mut reg2 = TemplateRegistry::default();
        reg2.add_literal_result_template(&doc).unwrap();
        assert_eq!(reg2.templates[0].elem, doc.root());
        assert_eq!(reg2.templates[0].owner_url, None);
    }

    #[test]
    fn ncname_validation_matches_libxml2() {
        // xmlValidateNCName(value, 0): 5th-edition classes, ':' stops the scan.
        assert!(validate_ncname("foo"));
        assert!(validate_ncname("_x"));
        assert!(validate_ncname("a-b"));
        assert!(validate_ncname("a.b"));
        assert!(!validate_ncname(""));
        assert!(!validate_ncname("1foo"));
        assert!(!validate_ncname(":foo"));
        assert!(!validate_ncname("foo bar"));
        assert!(!validate_ncname("foo:bar")); // ':' stops the NC scan
        // U+00AA is Alphabetic but NOT an XML letter (the two-table split): invalid as a name start.
        assert!(!validate_ncname("\u{00AA}"));
        assert!(validate_ncname("\u{3042}")); // Hiragana is a valid name char
    }

    #[test]
    fn tree_kinds_of_registered_elems() {
        // Sanity: the registered elem is the xsl:template element node.
        let xsl = sheet(r#"  <xsl:template name="x"/>"#);
        let s = compile(&xsl).unwrap();
        let t = tmpl(&xsl);
        assert_eq!(s.registry.templates[0].elem, t);
        assert_eq!(s.doc.get(t).kind, NodeKind::Element);
        assert_eq!(s.doc.get(t).name.as_str(), "template");
    }
}
