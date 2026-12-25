//! From a parsed stylesheet to a [`Stylesheet`]: libxslt's xslt.c.
//!
//! * The root (`xsltParseStylesheetProcess`, xslt.c:6457) is `xsl:stylesheet`, `xsl:transform`, or a
//!   literal result element with an `xsl:version` attribute.
//! * Cleaning (`xsltPreprocessStylesheet`, :3487): comments, processing instructions and blank text
//!   go, unless `xml:space="preserve"` keeps the text. Adjacent text needs no merging, because our
//!   parser already joins it.
//! * A version other than 1.0 and 1.1 switches to forwards-compatible mode (:6135, :6518) with a
//!   warning; unknown top-level elements are then tolerated (:6246).
//! * Namespaces (`xsltGatherNamespaces`, :3692): prefix to URI for XPath, first declaration wins.
//! * Top-level elements (`xsltParseStylesheetTop`, :6116). Any compile error rejects the stylesheet
//!   (:6715).
//! * The children of `xsl:text` move into its place (:4932-5020), so the run only meets plain text.
//!
//! `XSLT_REFACTORED` is not defined in libxslt 1.1.45 (xsltInternals.h:80): the functions ported here
//! are the variants for that case. The submodules hold one part each; [`passes`] lists the steps in
//! their order.

mod ahead;
mod attribute_sets;
mod diagnostics;
mod functions;
mod imports;
mod inherited;
mod merged;
mod namespaces;
mod output;
mod passes;
mod places;
mod preprocess;
mod reading;
mod space_rules;
mod top_level;

pub use ahead::ReadAhead;
pub(crate) use attribute_sets::*;
pub use diagnostics::*;
use functions::*;
pub(crate) use functions::{has_parent, in_func_def, is_module_element};
pub(crate) use imports::*;
pub(crate) use inherited::inherited_namespaces;
use namespaces::*;
use output::*;
use passes::*;
use places::*;
use preprocess::*;
pub(crate) use preprocess::{own_space, space_preserve};
pub(crate) use reading::*;
pub use space_rules::*;
use top_level::*;

use crate::Error;
use crate::parse::{XSLT_PARSE_OPTIONS, parse_at};
// The HOST document-LOADER hook the compile-time import/include road consults
// (runtime.rs's type — the same one the runtime `document()` road rides).
use crate::runtime::{ExtRegHook, HostDocLoaderHook};
use crate::templates::{TemplateRegistry, get_qname_uri, validate_ncname};
use crate::tree::{Document, Node, NodeId, NodeKind};
use safexslt_xpath::ast::Expr;
use safexslt_xpath::parser;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};

use crate::profile::Counts;

/// The XSLT namespace (`xsltConstNamespaceNameXSLT`, xsltInternals.h).
pub const XSLT_NS: &str = "http://www.w3.org/1999/XSL/Transform";

/// The XML namespace (`XML_NAMESPACE_URI`, tree.c) — `xml:space` lives here.
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

/// The hidden `xml` namespace node's local index in every parsed document
/// (`Document::with_doc` creates the root at index 0 and the node at index 1,
/// eagerly) — the arena merge remaps references to it.
const XML_NS_INDEX: u32 = 1;

/// The stylesheet root kind (libxslt `literal_result`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootKind {
    /// `<xsl:stylesheet>` or `<xsl:transform>`.
    Stylesheet,
    /// A literal result element used as a stylesheet: libxslt wraps the whole
    /// document in a single `match="/"` template (xslt.c:6530-6545).
    LiteralResult,
}

/// A recognised top-level element of an `xsl:stylesheet` root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopLevelKind {
    Import,
    Include,
    StripSpace,
    PreserveSpace,
    Output,
    Key,
    DecimalFormat,
    AttributeSet,
    Variable,
    Param,
    Template,
    /// The spine entry an INCLUDED literal-result root
    /// contributes (its implicit `match="/"` template, xslt.c:6519-6544 — `elem`
    /// is the included document's NODE, not an `xsl:` element). It is NOT a
    /// `TopLevelKind::Template`: libxslt builds that template directly instead of
    /// parsing an element, so nothing that reads `xsl:` attributes off the node
    /// (the alias pass, `templates()`) may see it. It exists so the engine-start
    /// walk reaches the body AT the `xsl:include` element's position.
    LiteralResultTemplate,
    NamespaceAlias,
    /// A non-XSLT element: libxslt consults the extension-module top-level hook
    /// and ignores it when no module claims it (xslt.c:6199-6213).
    Foreign,
    /// An `xsl:` element libxslt does not recognise (xslt.c:6246). FATAL unless
    /// `forwards_compatible` — a non-1.0/1.1 declared version makes libxslt ignore
    /// it with a warning. An INCLUDED root's non-1.0/1.1 version sets the
    /// PARENT's flag when the include is parsed, so the decision is deferred until
    /// the includes are loaded (see the position-aware check in `compile_inner`).
    Unknown,
}

impl TopLevelKind {
    /// The `xsl:` local name → kind table (the `xsltParseStylesheetTop`
    /// dispatch chain, xslt.c:6215-6252).
    fn from_xslt_name(name: &str) -> Option<TopLevelKind> {
        Some(match name {
            "import" => TopLevelKind::Import,
            "include" => TopLevelKind::Include,
            "strip-space" => TopLevelKind::StripSpace,
            "preserve-space" => TopLevelKind::PreserveSpace,
            "output" => TopLevelKind::Output,
            "key" => TopLevelKind::Key,
            "decimal-format" => TopLevelKind::DecimalFormat,
            "attribute-set" => TopLevelKind::AttributeSet,
            "variable" => TopLevelKind::Variable,
            "param" => TopLevelKind::Param,
            "template" => TopLevelKind::Template,
            "namespace-alias" => TopLevelKind::NamespaceAlias,
            _ => return None,
        })
    }
}

/// A compiled top-level `xsl:variable` / `xsl:param` — libxslt's
/// `xsltStylePreComp` for XSLT_FUNC_VARIABLE / XSLT_FUNC_PARAM
/// (preproc.c:1808 / :1887), limited to the fields the runtime reads. The
/// global-value evaluation (runtime.rs `eval_globals`) and the XPath
/// variable lookup match on (`name`, `ns_uri`).
#[derive(Debug, Clone)]
pub struct GlobalVar {
    /// `comp->name` — the local part of the `@name` QName (mandatory).
    pub name: String,
    /// `comp->ns` — the `@name` URI (None when unprefixed).
    pub ns_uri: Option<String>,
    /// `comp->comp` — the parsed `@select` (None when the attribute is absent,
    /// i.e. a result-tree-fragment variable).
    pub select: Option<Expr>,
    /// The select's compiled-op recursion depth, computed once at engine start
    /// (0 when there is no select) so the runtime hands it to `eval_with_depth`
    /// instead of walking the AST per eval — the shape of `CompiledValueOf.depth`.
    pub depth: usize,
    /// Whether this is an `xsl:param` (vs `xsl:variable`); the redefinition
    /// check only flags variable+variable (variables.c:1407).
    pub is_param: bool,
    /// The declaration element — its (post-preprocessing) children decide the
    /// empty-RTF (`""`) vs non-empty-RTF case.
    pub node: NodeId,
    /// The URL of the DOCUMENT the declaration lives in, when it is
    /// NOT the declaring style's own — i.e. when the declaration came from an
    /// `xsl:include`. `xsltParseStylesheetInclude` (imports.c:252-269) parses
    /// the included root with `style->doc = include->doc` installed, so
    /// `comp->inst` is a node of the INCLUDED document and a one-argument
    /// `document()` resolves against THAT file's URL (functions.c:327-328 —
    /// `tctxt->inst->doc`). `None` = the declaring chain style's own document. Set by
    /// [`Stylesheet::push_spine_globals`].
    pub owner_url: Option<String>,
}

/// A top-level `xsl:key` declaration — what
/// `xsltParseStylesheetKey` (xslt.c:5130) reads off the element before handing
/// the three attribute values to `xsltAddKey` (keys.c:277). The `@match`
/// PATTERN and the `@use` expression are compiled at engine start
/// ([`crate::runtime::compile_key`]); this struct carries the raw values plus
/// the instruction node (`key->inst` — libxslt stores it on the key definition
/// and reads its namespace list back when the key table is built).
#[derive(Debug, Clone)]
pub struct KeyDef {
    /// `@name` split with `xsltGetQNameURI` — the LOCAL part. No NCName
    /// validation runs here (xslt.c:5152's "TODO: Don't use
    /// xsltGetQNameURI()" is not a validation).
    pub name: String,
    /// The `@name` prefix's URI (None when unprefixed).
    pub name_uri: Option<String>,
    /// `@match` — a PATTERN, not an expression: `xsltAddKey` splits it on '|'
    /// (predicate- and quote-aware) and prefixes every alternative that does
    /// not start with '/' with "//" (keys.c:307-345).
    pub match_pattern: String,
    /// `@use` — an XPath expression evaluated once per matched node.
    pub use_expr: String,
    /// The `xsl:key` element itself.
    pub inst: NodeId,
    /// As [`GlobalVar::owner_url`] — the URL of the document the
    /// declaration lives in when it came from an `xsl:include`
    /// (keys.c:687 pins `ctxt->inst = keyDef->inst`, a node of that document).
    pub owner_url: Option<String>,
}

/// One compiled `xsl:decimal-format` — libxslt's `xsltDecimalFormat`
/// (xsltInternals.h:305-322). Index 0 of [`Stylesheet::decimal_formats`] is the
/// style's DEFAULT (name None): `xsltNewStylesheetInternal` creates one for EVERY
/// style (xslt.c:769), and a `xsl:decimal-format` element WITHOUT `@name` edits
/// it in place (xslt.c:1424 — `format = style->decimalFormat`). `format-number()`
/// reads the principal's default for its 1-2-argument form and looks a named
/// format up through the chain for its 3rd argument (functions.c:641/663).
#[derive(Debug, Clone)]
pub struct DecimalFormat {
    /// `self->name` — the LOCAL part of `@name` (None for the default format).
    pub name: Option<String>,
    /// `self->nsUri` — the `@name` prefix's URI (None when unprefixed).
    pub ns_uri: Option<String>,
    /// `self->digit` — the pattern's "any digit" placeholder (default "#").
    pub digit: String,
    /// `self->patternSeparator` — the positive/negative subpattern separator
    /// (default ";").
    pub pattern_separator: String,
    /// `self->minusSign` — the default negative prefix (default "-").
    pub minus_sign: String,
    /// `self->infinity` — the Infinity spelling (default "Infinity").
    pub infinity: String,
    /// `self->noNumber` — the NaN spelling (default "NaN").
    pub no_number: String,
    /// `self->decimalPoint` — the decimal separator (default ".").
    pub decimal_point: String,
    /// `self->grouping` — the grouping separator (default ",").
    pub grouping: String,
    /// `self->percent` — the percent symbol (default "%").
    pub percent: String,
    /// `self->permille` — the per-mille symbol (default U+2030, xslt.c:279).
    pub permille: String,
    /// `self->zeroDigit` — the zero digit (default "0").
    pub zero_digit: String,
}

impl Default for DecimalFormat {
    /// `xsltNewDecimalFormat(NULL, NULL)` (xslt.c:274-300) — the ten default
    /// fields with no name (the DEFAULT format of a style).
    fn default() -> Self {
        Self {
            name: None,
            ns_uri: None,
            digit: "#".to_string(),
            pattern_separator: ";".to_string(),
            minus_sign: "-".to_string(),
            infinity: "Infinity".to_string(),
            no_number: "NaN".to_string(),
            decimal_point: ".".to_string(),
            grouping: ",".to_string(),
            percent: "%".to_string(),
            permille: "\u{2030}".to_string(),
            zero_digit: "0".to_string(),
        }
    }
}

/// The compiled `xsl:output` settings — every field
/// `xsltParseStylesheetOutput` (xslt.c:1194-1397) extracts. `version` appears
/// twice: [`Stylesheet::version`] is the declaration version (default "1.0"),
/// while [`Self::version`] keeps the RAW attribute (None when absent) for the
/// html doctype computation. Every read is
/// `xmlGetNsProp(cur, name, NULL)` — plain, no-namespace attributes only
/// ([`plain_attr`]); when several `xsl:output` elements are present the LAST
/// one carrying an attribute wins (the C frees and re-assigns per element),
/// while `cdata-section-elements` ACCUMULATES across elements (first-wins on
/// the exact (name, URI) pair — `xmlHashAddEntry2`, hash.c:415).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OutputSettings {
    /// `style->version` RAW (xslt.c:1205-1210): the last `xsl:output/@version`,
    /// None when no `xsl:output` ever carried it. [`Stylesheet::version`] is
    /// the DECLARATION version (default "1.0"); the html doctype computation
    /// (transform.c:5908/5919 — `version == NULL` unlinks the DTD, so no
    /// doctype) needs the raw value.
    pub version: Option<String>,
    /// `style->encoding` — written into the declaration as it is.
    pub encoding: Option<String>,
    /// `style->method` — the LOCAL part after [`resolve_method`]; None for the
    /// warning cases (empty, leading ':', "xml:" only, unknown unprefixed) and
    /// when no `@method` is present.
    pub method: Option<String>,
    /// `style->methodURI` — the namespace URI when `@method` carries a
    /// resolvable prefix ("xml:" maps to the XML namespace). A non-None URI
    /// makes `xsltSaveResultTo` fail with "unknown output method" (writes
    /// nothing — the oracle reports an empty success, probes c/d/L).
    pub method_uri: Option<String>,
    /// `style->doctypeSystem` / `style->doctypePublic`. NOT html-only — the XML
    /// branch attaches them too (transform.c:6137-6160, consumed );
    /// the html branch uses them through `htmlNewDoc` (transform.c:5916).
    pub doctype_system: Option<String>,
    pub doctype_public: Option<String>,
    /// `style->standalone`: None = -1 (attribute omitted), Some(false) = "no",
    /// Some(true) = "yes"; any other value is FATAL (xslt.c:1277-1279).
    pub standalone: Option<bool>,
    /// `style->indent`: None = -1 (default), Some(false) = 0, Some(true) = 1;
    /// any other value is FATAL (xslt.c:1291-1293). 0 suppresses the trailing
    /// and comment-sibling newlines (xsltutils.c:1711/1717).
    pub indent: Option<bool>,
    /// `style->omitXmlDeclaration`: 0/1; any other value is FATAL
    /// (xslt.c:1305-1308). None = 0 (declaration written).
    pub omit_xml_declaration: Option<bool>,
    /// `style->cdataSection` as (local name, namespace URI) pairs in
    /// first-wins order — consumed at transform/save time
    /// (transform.c:909/1015). Unprefixed tokens fall back to the default
    /// namespace in scope (bug 339570 fix, xslt.c:1372-1376).
    pub cdata_section: Vec<(String, Option<String>)>,
    /// Whether any `xsl:output` carried `cdata-section-elements` — libxslt
    /// creates the `style->cdataSection` hash the moment the attribute is
    /// present (xslt.c:1313-1317), even when its value is empty, so an EMPTY
    /// hash differs from NULL to a host program reading the field.
    pub cdata_present: bool,
    /// `style->mediaType` — not read by the XML save path; kept for the
    /// HTML/xhtml dump.
    pub media_type: Option<String>,
}

/// One `func:function` DEFINITION: libexslt's
/// `exsltFuncFunctionData` (functions.c:21-25), stored in the stylesheet-level
/// extension hash by `exsltFuncFunctionComp` (:493-582) under the key
/// (`ns->href`, local name) (:570).
///
/// `uri`/`name` are that key. `nargs` counts the LEADING `xsl:param` children
/// (:539-543) and `content` is the first child AFTER them (:538 — the C keeps
/// `func->content` pointing at the first non-param child and reaches the first
/// param through `func->content->prev`, :330). `node` is the `func:function`
/// element itself: `xsltParseTemplateContent(style, inst)` (:528) precomputes
/// its whole body, which [`crate::runtime::compile_instructions`] walks.
#[derive(Debug, Clone)]
pub struct FuncDef {
    pub uri: String,
    pub name: String,
    pub nargs: usize,
    /// `func->content` — None when the function has NO children at all
    /// (`inst->children` is NULL, :538).
    pub content: Option<NodeId>,
    pub node: NodeId,
    /// The URL of the DOCUMENT the definition
    /// lives in when it came from an `xsl:include` — `xsltPrintErrorContext`
    /// prints `node->doc->URL` (xsltutils.c:695-696), and the merged arena
    /// gives every node the principal's document. `None` = the declaring style's
    /// own document. Stamped by [`Stylesheet::collect_one_include`].
    pub owner_url: Option<String>,
}

/// A file read by `xsl:include`. Its nodes are in the including stylesheet's document.
#[derive(Debug, Clone)]
pub struct IncludedFile {
    /// The `xsl:include` element.
    pub include: NodeId,
    /// The root element of the file.
    pub root: NodeId,
    /// The file's own address.
    pub url: Option<String>,
}

/// A compiled stylesheet: the parsed tree plus the structure libxslt's
/// front-end extracts from it.
#[derive(Debug, Clone)]
pub struct Stylesheet {
    /// The parsed stylesheet document. After the arena merge every CHAIN
    /// style (the principal and its imports) SHARES ONE `Arc<Document>` —
    /// the merged arena — so a DocBook sheet's dozens of imports no longer
    /// each clone the whole ~1.5 MB arena (an include style keeps its OWN
    /// parsed doc; it is folded and dropped without a clone). The arena is
    /// read-only after the merge, so the sharing is safe; `Arc` (not `Rc`)
    /// because the compiled stylesheet must stay `Send + Sync`.
    pub doc: Arc<Document>,
    /// The style's OWN document URL — `doc.url` before the merge, preserved
    /// across it. A chain style's shared doc carries the PRINCIPAL's URL, so
    /// every reader that needs the OWNING file's URL (`node->doc->URL` in
    /// `xsltPrintErrorContext`, xsltutils.c:695-696 — the one-argument
    /// `document()` base, functions.c:327-328) reads THIS, never `doc.url`.
    pub doc_url: Option<String>,
    /// What the profiler counted in the runs so far. They all add to it, as in C, where the templates keep the counts.
    pub(crate) counted: Arc<Mutex<Counts>>,
    /// The root element node (`xsl:stylesheet`/`xsl:transform`, or the
    /// literal-result element).
    pub root: NodeId,
    pub kind: RootKind,
    /// `style->version`: `xsl:output/@version` (last declaration wins),
    /// default "1.0" (xslt.c:1205). Drives the result declaration version.
    pub version: String,
    /// The rest of the compiled `xsl:output` settings — everything
    /// `xsltParseStylesheetOutput` extracts besides `version`. Defaults when
    /// the stylesheet carries no `xsl:output` (a literal-result stylesheet
    /// never has top-level output elements).
    pub output: OutputSettings,
    /// prefix → URI gathered from every prefixed namespace declaration in the
    /// tree (`xsltGatherNamespaces`); feeds the XPath [`PrefixResolver`].
    pub namespaces: BTreeMap<String, String>,
    /// The top-level elements in document order, categorised. Empty for a
    /// literal-result stylesheet (its whole body is one implicit template).
    pub top_level: Vec<(TopLevelKind, NodeId)>,
    /// `style->forwards_compatible` (xslt.c:6146/6522): the declared version
    /// is neither "1.0" nor "1.1" — a warning, never fatal, and it relaxes the
    /// unknown-top-level-element rejection (xslt.c:6246). Set from the root's
    /// unprefixed `@version` (stylesheet kind) or from `xsl:version`
    /// (literal-result kind).
    pub forwards_compatible: bool,
    /// How many of [`Self::top_level`] were parsed before a version other than 1.0 and 1.1 was
    /// seen, in this file or an included one. `None`: no file declares one.
    pub newer_from: Option<usize>,
    /// The registered template machinery: `style->templates`,
    /// `style->namedTemplates`, `style->templatesHash` and the generic pattern
    /// lists, built by [`TemplateRegistry::add_template`] for every top-level
    /// `xsl:template` (or the single implicit `match="/"` template for a
    /// literal-result stylesheet, xslt.c:6530-6544). The runtime lookup
    /// (`xsltGetTemplate`) walks this.
    pub registry: TemplateRegistry,
    /// The top-level `xsl:variable` / `xsl:param` declarations in document
    /// order — libxslt's `style->variables` list (built by
    /// `xsltRegisterGlobalVariable`, variables.c:1375, which PREPENDS, so the
    /// C list is reversed; the evaluation order in `xsltEvalGlobalVariables`
    /// is nonetheless document order). Empty for a literal-result stylesheet.
    pub globals: Vec<GlobalVar>,
    /// The top-level `xsl:key` declarations in document order —
    /// libxslt's `style->keys` list, which `xsltAddKey` APPENDS to (keys.c:405
    /// "keep the provided order so add the new one at the end"), so duplicate
    /// names are allowed and the first declaration's table wins.
    pub keys: Vec<KeyDef>,
    /// The `func:function` DEFINITIONS in registration order —
    /// libxslt's stylesheet-level `EXSLT_FUNCTIONS_NAMESPACE` hash
    /// (`xsltStyleStylesheetLevelGetExtData`, functions.c:555-561), whose
    /// contents `exsltFuncInit` (:141-172) turns into registered XPath
    /// functions at transform time. Order = the principal's own declarations
    /// first, then [`Stylesheet::import_chain`] (the `xsltNextImport` walk,
    /// imports.c:297-310) and then the folded includes, each (`uri`, `name`)
    /// registered ONCE — first wins (`exsltFuncRegisterImportFunc`'s
    /// `xmlHashLookup2` check, functions.c:107).
    pub func_defs: Vec<FuncDef>,
    /// The compiled `xsl:decimal-format` declarations — libxslt's
    /// `style->decimalFormat` chain (xsltInternals.h:1560). Index 0 is the
    /// style's DEFAULT (always present, xslt.c:769); the named declarations are
    /// APPENDED in document order (xslt.c:1461-1465 walks to the tail). Every
    /// entry is [`DecimalFormat`]; lookups go through [`Self::decimal_format_by_qname`].
    pub decimal_formats: Vec<DecimalFormat>,
    /// The extension-prefix TOKENS registered by the stylesheet root's
    /// `extension-element-prefixes` attribute. Each token
    /// is a prefix in scope at the root, or the literal "#default" for the
    /// root's default namespace — the TOKEN itself is stored, not its URI
    /// (xslt.c:1617 `xsltParseStylesheetExtPrefix` + xslt.c:1663 registering
    /// `prefix` → token; extensions.c:567 `xsltNewExtDef`). The roots are the
    /// ONLY registration sites in the non-refactored build (xslt.c:6488/6491);
    /// per-node attributes are ignored (probes D/E/E2/M). An unresolvable
    /// token is a warning only (xslt.c:1653-1657, `style->warnings++`) and is
    /// skipped. Detection is PREFIX-based: an element is an extension element
    /// when its bound prefix — or "#default" for no prefix (extensions.c:
    /// 1224-1225) — equals a token (xslt.c:5022-5023). Marked elements are
    /// looked up in the module registry (the debug
    /// element + node-set function); a miss takes the xsl:fallback path
    /// (transform.c:2843-2873).
    pub extension_prefixes: Vec<String>,
    /// How many LEADING entries of [`Self::extension_prefixes`] are
    /// visible while a given top-level BODY is parsed — keyed by the spine node
    /// whose body is walked (an `xsl:template` / global / `func:function` /
    /// attribute-set element, or an included literal-result root's document node).
    ///
    /// libxslt registers an INCLUDED root's tokens on the PARENT style as the
    /// include is parsed (imports.c:265 → xslt.c:6488
    /// `xsltParseStylesheetExtPrefix(ret, cur, 1)` with `ret` = the PARENT), and
    /// everything that reads them does so WHEN THE BODY IS PARSED: the extension
    /// mark (xslt.c:5022-5029 → preproc.c:2357-2365) and the inherited-namespace
    /// list (xslt.c:5419 `xsltGetInheritedNsList`, cached on the template). So a
    /// principal template written ABOVE the `xsl:include` sees neither the
    /// include's tokens, and one written AFTER sees them.
    ///
    /// `extension_prefixes` is ordered by REGISTRATION (the style's own root
    /// tokens first, then each include's new tokens in the order the includes are
    /// parsed — [`Stylesheet::collect_one_include`), and registration is
    /// append-only, so the visible set at any position is always a PREFIX of the
    /// list; one `u32` per node is therefore enough. A node that is NOT on the
    /// spine (a style's own literal-result root's implicit template) sees all of
    /// them. Built by [`Stylesheet::merge_includes_into_principal`] beside the
    /// spine splice; a style with no includes sees all of them everywhere.
    pub ext_upto: BTreeMap<NodeId, u32>,
    /// The REGISTERED extension HREFs (URIs, NOT tokens) — the set
    /// `xsltRegisterExtPrefix`'s tail fires the module's `styleInitFunc` for, one
    /// per URI that a module is registered under (extensions.c:583-597 →
    /// `xsltStyleGetExtData` → `xsltStyleInitializeStylesheetModule`, which fills
    /// `style->extInfos`). Built as `ext_registered` in [`Self::compile_inner`]:
    /// the style's own root tokens resolved in scope at the root, plus each
    /// INCLUDE's own root tokens as it loads (libxslt parses an include THROUGH
    /// the parent, xslt.c:6488, so its tokens register on the parent's table).
    /// A NESTED include's own URIs are not unioned (the parent unions only the
    /// child's ROOT tokens) — the same limitation the preprocessing `extra_ext`
    /// seed has. The capi reads this off the engine to fire the module road
    /// (`crates/safexslt-capi/src/extdata.rs`).
    pub ext_uris: Vec<String>,
    /// The HREFs (URIs, NOT tokens) of the namespaces excluded from the
    /// result by the stylesheet root's `exclude-result-prefixes` attribute
    /// (`style->exclPrefixTab`, xslt.c:1753
    /// `xsltParseStylesheetExcludePrefix` + xslt.c:150 `exclPrefixPush`).
    /// Unlike the extension tokens, each token is RESOLVED to the URI bound
    /// to it in scope at the root ("#default" = the root's default-namespace
    /// URI, xslt.c:1785-1788 `xmlSearchNs`), duplicates are refused
    /// (exclPrefixPush xslt.c:164-168), and an unresolvable token is a
    /// WARNING only (xslt.c:1789-1793, `style->warnings++`) — skipped, the
    /// stylesheet still loads. Two consumers read it:
    /// `xsltGetInheritedNsList` skips an inherited declaration whose href
    /// matches (xslt.c:1139-1142 → runtime `inherited_namespaces`, through
    /// [`Self::exclude_ns_upto`]), and the preprocessing decl-move
    /// (xslt.c:3567-3599) RELOCATES matching declarations off every NON-ROOT
    /// element onto the stylesheet root before the transform runs (the root
    /// itself is exempt). The attribute form follows the root kind
    /// exactly like `extension_prefixes`: stylesheet root → UNPREFIXED
    /// attribute, literal-result root → xsl:-qualified.
    /// Per-node `xsl:exclude-result-prefixes` on a NON-stylesheet element
    /// (xslt.c:3564) is ported separately: `node_exclude_push` (the
    /// preprocessing walk) pushes a scoped stack for the decl-move and pops
    /// it after the subtree (xslt.c:3609-3610), so per-node exclusions never
    /// reach this table — they cannot affect the inherited list either.
    pub exclude_ns: Vec<String>,
    /// How many LEADING entries of [`Self::exclude_ns`] were on the exclusion
    /// stack while a given top-level body is parsed — keyed by the spine node,
    /// exactly like [`Self::ext_upto`].
    ///
    /// libxslt pushes an INCLUDED root's hrefs onto the parent's
    /// `exclPrefixTab` as the include parses (imports.c:265 → xslt.c:6487) and
    /// NEVER pops them (the imports.c:259-263 TODO), so the stack state when
    /// `xsltGetInheritedNsList` runs (xslt.c:5419, at the template's parse)
    /// differs per position: a template parsed ABOVE an excluding include does
    /// not see its hrefs, one BELOW does. The docbook corpus shows it — a module
    /// included before the modules that exclude `xlink` still inherits it.
    /// Registration is append-only with href dedup (exclPrefixPush xslt.c:164-168),
    /// so the visible set at any position is a PREFIX of [`Self::exclude_ns`];
    /// a node NOT on the spine sees all of them. Built beside the spine splice in
    /// [`Stylesheet::merge_includes_into_principal`].
    pub excl_upto: BTreeMap<NodeId, usize>,
    /// libxslt's `style->nsAliases` (namespaces.c:277-285) — the
    /// literal (stylesheet) namespace URI → the result namespace URI, built by
    /// [`parse_namespace_alias`] for every top-level `xsl:namespace-alias`.
    /// `xmlHashAddEntry` does NOT replace an existing key (it calls
    /// `xmlHashUpdateInternal` with `update = 0`, hash.c:436-446), so the FIRST
    /// declaration of a literal URI wins — probe p18: `a`→`b` then `a`→`c` keeps
    /// `b`. The value `None` is libxslt's `UNDEFINED_DEFAULT_NS`
    /// sentinel (namespaces.h:30, `(xmlChar *) -1L`): `result-prefix="#default"`
    /// with no default namespace in scope. Two runtime consumers read it, with
    /// DIFFERENT scopes: `xsltGetNamespace` (the element binding) and the
    /// inheritedNs block (transform.c:2941-2950) walk the import CHAIN, while
    /// `xsltCopyNamespaceList` (the LRE's own declarations, namespaces.c:773)
    /// reads `ctxt->style->nsAliases` ONLY ("TODO apply cascading").
    pub ns_aliases: BTreeMap<String, Option<String>>,
    /// libxslt's `style->defaultAlias` (namespaces.c:259-275) — set when
    /// `stylesheet-prefix="#default"` resolves to NO namespace in scope and
    /// `result-prefix` names a bound prefix; the LAST declaration wins (the C's
    /// own "BUG TODO" at namespaces.c:262-271). Consumed at COMPILE time by
    /// [`apply_default_alias_binding`]: every literal result element in a
    /// template body with no namespace binding is bound to the namespace in
    /// scope whose URI equals it (xslt.c:5035-5039). It is NOT part of the
    /// alias hash — a `#default` literal URI never lands in [`ns_aliases`].
    pub default_alias: Option<String>,
    /// The compiled `xsl:strip-space` / `xsl:preserve-space` declarations — libxslt's
    /// `style->stripSpaces` + `style->stripAll`. The
    /// runtime's `apply_strip_spaces` (transform.c:5652) consumes it at
    /// transform start to strip the input's ignorable whitespace.
    pub space_rules: SpaceRules,
    /// The imported stylesheets — libxslt's `style->imports`, which
    /// PREPENDS every import (imports.c:173-174); we keep DOCUMENT order and
    /// let [`Stylesheet::import_chain`] reverse it into the precedence order.
    /// Populated during compilation from the top-level `xsl:import` elements
    /// (libxslt processes them in the FIRST top-level loop, xslt.c:6156-6170,
    /// before any other element). Each child is a fully compiled stylesheet
    /// (its own imports, templates, keys, globals — recursively); a child's
    /// compile error fails this load (imports.c:171-181).
    pub imports: Vec<Stylesheet>,
    /// The included stylesheets — libxslt's `style->includes`. Unlike
    /// imports, an include parses the included root INTO the SAME stylesheet
    /// (`xsltParseStylesheetProcess(style, include->doc)`, imports.c:265), so its
    /// templates/variables/keys register DIRECTLY into the principal's
    /// registry/globals/keys — there is NO precedence separation. We keep each
    /// included document compiled as a child here purely for the arena merge and
    /// the artifact move ([`Stylesheet::merge_includes_into_principal`]); after
    /// that move the `includes` are folded in and this list is cleared.
    pub includes: Vec<Stylesheet>,
    /// The files that `xsl:include` read into this stylesheet, nested ones too.
    pub included_files: Vec<IncludedFile>,
    /// (node, url) for every top-level `xsl:attribute-set` that came from an `xsl:include` — the
    /// INCLUDED file's URL. An attribute set is NOT an artifact (no
    /// `Template`/`GlobalVar`/`KeyDef`/`FuncDef` carries it), so the fold stamps the top-level NODE
    /// here ([`Stylesheet::splice_include_top_level`]) and the engine-start walk looks the node up
    /// when it compiles the set: `xsltPrintErrorContext` prints `node->doc->URL`
    /// (xsltutils.c:695-696), and the merged arena gives every node the principal's document. The
    /// set's NESTED body's payloads must name THAT file. The principal's own sets are NOT stamped —
    /// `None` falls back to `doc.url`.
    pub attr_set_owners: Vec<(NodeId, String)>,
    /// Whether the EXSLT-functions URI is registered in this
    /// style's `extInfos` by the END of its compile walk — libxslt's
    /// `xsltCheckInstructionElement` ext escape (preproc.c:118/141-144) looks the
    /// ANCESTOR's href up in `style->extInfos`, and a `func:function` body is
    /// only exempt when the functions URI is already there. It gets there either
    /// from an `extension-element-prefixes` token bound to it (extensions.c:583-597
    /// — `xsltStyleGetExtData` fires at PREFIX-registration time, BEFORE the
    /// top-level walk) or from the first gated `func:function` registration
    /// (functions.c:560, AFTER that body's walk at :528). The PARENT reads this
    /// field off a loaded INCLUDE (the include parses INTO the parent's style, so
    /// its registrations persist in the parent's hash); an IMPORT's state stays
    /// in the imported style (imports.c:171 — a fresh `extInfos`).
    pub ext_funcs_registered: bool,
    /// Whether something at the top level is wrong. libxslt only counts errors and goes on (xslt.c:6715), so the
    /// stylesheet is built all the same, to look at its bodies too. [`Stylesheet::compile`] never returns such a one.
    pub(crate) rejected: bool,
    /// The place of the `xsl:import` or `xsl:include` that loaded this file, empty for the principal.
    pub(crate) loaded_at: Vec<u32>,
    /// Whether [`crate::runtime::check_bodies`] has reported what is wrong with the bodies,
    /// so that a run prints no warning a second time.
    pub bodies_checked: bool,
    /// The compiled bodies, once a run or [`crate::runtime::check_bodies`] needed them.
    pub(crate) bodies: crate::runtime::CompiledBodies,
}

impl Stylesheet {
    /// Compile a parsed stylesheet document — the libxslt
    /// `xsltParseStylesheetUser` + `xsltParseStylesheetProcess` front-end.
    pub fn compile(doc: Document) -> Result<Stylesheet, Error> {
        Self::compile_at(doc, None)
    }

    /// [`Stylesheet::compile`] with the stylesheet document's base URI — the
    /// URL libxslt's `xmlNodeGetBase` reports for every node of the document
    /// (imports.c:135): the base `xsl:import` hrefs resolve against and the
    /// cycle check compares URIs. The pipeline passes the stylesheet file path; a library caller
    /// without a URL gets None (no cycle detection,
    /// hrefs resolve against the working directory — faithful: libxml2 with a
    /// NULL `doc->URL` never matches in `xmlStrEqual`).
    pub fn compile_at(doc: Document, base_uri: Option<&str>) -> Result<Stylesheet, Error> {
        // No host loader: every import and include comes from a file. Nobody asked for the messages, so the error
        // has them.
        let mut diags = Vec::new();
        Self::compile_at_with_diags(doc, base_uri, &mut diags, None, None).map_err(|error| {
            match error {
                Error::Stylesheet(text) if text.is_empty() => {
                    Error::Stylesheet(compile_diag_lines(&diags).join("\n"))
                }
                error => error,
            }
        })
    }

    /// [`Stylesheet::compile_at`] with the libxslt compile-time diagnostics
    /// collected into `diags` — libxslt writes each one as it
    /// happens, so the caller that must reproduce xsltproc's stderr reads them
    /// back here, also after a failure. An empty error means that its reasons are in `diags`. [`compile_diag_lines`]
    /// puts the messages into libxslt's order.
    ///
    /// `doc_loader` is the HOST document-LOADER hook (runtime.rs's
    /// [`HostDocLoaderHook`]) — `xsltSetLoaderFunc`'s callback. When a host
    /// stored one, every `xsl:import`/`xsl:include` href loads through it
    /// (imports.c:163-164, documents.c:449-450, both `XSLT_LOAD_STYLESHEET`)
    /// and the engine's file road never runs; `None` on every CLI/library run
    /// keeps the file road UNCHANGED.
    ///
    /// `ext_reg` is the EXSLT REGISTRATION hook (runtime.rs's [`ExtRegHook`]) —
    /// the answer to "is this EXSLT name registered?". The `func:function`
    /// top-level road fires a definition only when the host registered the
    /// functions module (xslt.c:6202); `None` on every CLI/library run keeps
    /// every name on, as `exsltRegisterAll` leaves them.
    pub fn compile_at_with_diags(
        doc: Document,
        base_uri: Option<&str>,
        diags: &mut Vec<CompileDiag>,
        doc_loader: Option<HostDocLoaderHook>,
        ext_reg: Option<ExtRegHook>,
    ) -> Result<Stylesheet, Error> {
        // The principal has no including style — no parent flag, no
        // extension URI table and no exclusion stack. Its
        // cycle-check chain is ONE level: its own document URL (`doc->URL`, the
        // canonicalised name — imports.c:75) with an EMPTY includes stack.
        let chain = [CycleLevel::own(
            doc.url.clone().or_else(|| base_uri.map(str::to_string)),
        )];
        // The principal starts with an EMPTY `extInfos` —
        // nothing registered it yet (its own prefix tokens are folded into
        // `ext_funcs_initial` inside).
        let hooks = Hooks {
            loader: doc_loader.as_ref(),
            registered: ext_reg.as_ref(),
        };
        let mut style = Stylesheet::compile_inner(doc, Outer::new(&chain, hooks), diags)?;
        // Pre-flatten the include tree — libxslt parses each
        // included root through the PARENT style (imports.c:252-265 →
        // xsltParseStylesheetProcess → xsltParseStylesheetTop), so an
        // included document's OWN `xsl:import` elements attach to the
        // PRINCIPAL's import chain and its own `xsl:include` elements fold
        // recursively. The move must happen BEFORE the arena merge so the
        // attached imports are absorbed with the principal's own imports.
        style.place_loaded_files();
        style.flatten_include_imports();
        // An IMPORTED style's own includes fold into THAT style, not
        // the principal — libxslt parses an imported doc as its own style
        // (xslt.c:6565 xsltParseStylesheetImportedDoc → xsltParseStylesheetUser →
        // xsltParseStylesheetTop), so its xsl:include elements run
        // xsltParseStylesheetInclude against the IMPORTED style. Same two-step
        // shape as the principal: attach the include tree's imports first (before
        // the merge so they absorb with the style's own imports), fold after it.
        style.flatten_chain_include_imports();
        // The arena merge — every imported AND included document
        // is absorbed into the principal arena with an index rebase, so all chain
        // NodeIds are valid against `style.doc`.
        let places = style.merge_imports();
        // Fold the included stylesheets' templates/variables/keys into the style that includes them, the principal or
        // an import (imports keep their precedence chain; includes do not).
        let rejected = style.finish_declarations(&places, false, diags);
        // The inherited namespace lists are computed ONCE per template, here —
        // libxslt's own shape: `xsltGetInheritedNsList` runs at the template's
        // registration (xslt.c:5419) and caches the pairs on
        // `templ->inheritedNs`; the transform reads the cache per apply
        // (transform.c:2924-2931). After BOTH include folds, so every template
        // sees the extension/exclusion cut at its registration position and the
        // NodeIds rebased into the merged arena.
        style.fill_inherited_ns();
        // The import-chain func_defs merge runs HERE — after the arena
        // merge rebased the chain's defs — so the cloned imported defs carry their
        // merged-arena NodeIds (compile_inner runs before the merge).
        //
        // It must run AFTER both include folds. libxslt's
        // `exsltFuncInit` (functions.c:141-172) scans the PRINCIPAL's hash first
        // — which already holds every INCLUDED definition, because an include is
        // parsed INTO the principal at compile time (imports.c:265) — and only
        // then walks `xsltNextImport`, copying in an imported definition only
        // when its key is NOT there yet (`exsltFuncRegisterImportFunc`,
        // :100-118). So an INCLUDE beats an IMPORT. Merging the chain first put
        // the imported def ahead of the included one and the import won
        // (probe own/imp-inc: the oracle answers "from the include").
        // Folding the chain styles' includes first also makes THEIR included
        // definitions chain-reachable, as `xsltNextImport` does.
        style.merge_chain_func_defs();
        // The `xsl:namespace-alias` pass runs LAST, over the FINAL
        // top_level — the include entries have already been spliced in at their
        // document-order position (merge_includes_into_principal), so an
        // included document's alias registers into the PRINCIPAL exactly like
        // libxslt's same-style parse (imports.c:265 → xsltParseStylesheetTop,
        // probe p14). It recurses into the import chain because a chain style's
        // own includes were folded AFTER its own compile_at ran. The binding is
        // idempotent (an already-bound element is skipped), so a style that went
        // through compile_at twice is unaffected.
        style.run_alias_pass();
        // libxslt compiles the bodies while it reads the top level, so their messages stand between the others. Without
        // any others a run compiles the bodies when it needs them.
        if rejected || !diags.is_empty() {
            let (messages, failed) = crate::runtime::body_messages(&style)?;
            style.bodies_checked = true;
            for (node, mut message) in messages {
                message.path = node.map_or(vec![u32::MAX], |node| places.path(&style.doc, node));
                diags.push(message);
            }
            if rejected || failed {
                return Err(already_reported());
            }
        }
        Ok(style)
    }

    /// Compile one document, with everything it imports and includes, but without merging those into it.
    ///
    /// `diags` gets the messages of this document and of all it loads. It is never cleared.
    fn compile_inner(
        mut doc: Document,
        outer: Outer,
        diags: &mut Vec<CompileDiag>,
    ) -> Result<Stylesheet, Error> {
        let root = stylesheet_root(&doc)?;
        ahead::expect(&doc, root);
        let kind = root_kind(&doc, root);
        let has_functions = outer.hooks.has_functions();

        // xslt.c:6487-6495: first the attributes of the root, then the preprocessing, which needs them.
        let (exclude_ns, undefined) = exclude_result_prefixes(&doc, root, kind);
        for prefix in &undefined {
            let message = format!("xsl:exclude-result-prefixes : undefined namespace {prefix}");
            diags.push(diag_warning_at(&doc, root, message));
        }
        let (extension_prefixes, undefined) = extension_prefixes(&doc, root, kind);
        for prefix in &undefined {
            let message = format!("xsl:extension-element-prefix : undefined namespace {prefix}");
            diags.push(diag_warning_at(&doc, root, message));
        }
        let mut extension_uris = ext_uris_from_tokens(&doc, root, &extension_prefixes);
        add_missing(&mut extension_uris, outer.extension_uris);
        let mut excluded = outer.excluded.to_vec();
        add_missing(&mut excluded, &exclude_ns);
        // Naming the functions module as an extension prefix makes it active too (extensions.c:583-597).
        let functions_active = outer.functions_active
            || extension_uris
                .iter()
                .any(|uri| uri == crate::extensions::EXSLT_FUNCTIONS_NAMESPACE);
        let is_stylesheet = kind == RootKind::Stylesheet;
        preprocess(
            &mut doc,
            root,
            is_stylesheet,
            &excluded,
            &extension_uris,
            diags,
        );
        let mut forwards_compatible = check_version(&doc, root, kind, diags)?;

        // A literal result element has no top level (xslt.c:6500-6545): the passes over it find nothing.
        let mut failures = Failures::default();
        let (mut top_level, misplaced) = if is_stylesheet {
            categorize_top_level(&doc, root, diags)
        } else {
            (Vec::new(), None)
        };
        failures.note(misplaced);
        let imports = load_imports(&doc, &top_level, outer, &mut failures, diags);
        let here = Outer {
            forwards_compatible: forwards_compatible || outer.forwards_compatible,
            extension_uris: &extension_uris,
            excluded: &excluded,
            functions_active,
            ..outer
        };
        let included = load_includes(&doc, &mut top_level, here, &mut failures, diags);
        let includes = &included.styles;
        check_unknown_elements(
            &doc,
            &top_level,
            here.forwards_compatible,
            includes,
            &mut failures,
            diags,
        );
        let newer_from = forwards_compatible.then_some(0);
        forwards_compatible |= includes.iter().any(Self::include_forwards_compatible);
        let version = stylesheet_version(&doc, &top_level);
        let output = parse_output_settings(&doc, &top_level, diags).unwrap_or_else(|error| {
            failures.note(Some(error));
            OutputSettings::default()
        });

        // One map of prefixes serves the included documents too. In libxslt their expressions see the namespaces of
        // their own elements before the map (xpath.c:4014-4024).
        let mut namespaces = gather_namespaces(&doc);
        for (prefix, uri) in includes.iter().flat_map(|style| &style.namespaces) {
            namespaces
                .entry(prefix.clone())
                .or_insert_with(|| uri.clone());
        }

        // With includes the templates are registered when their final order is known.
        let later = outer.included || !includes.is_empty();
        let (registry, bodies, error) = register_templates(&doc, kind, &top_level, later, diags)?;
        failures.note(error);
        let (globals, error) = compile_globals(&doc, &top_level, diags);
        failures.note(error);
        let (keys, error) = parse_keys(&doc, &top_level, diags);
        failures.note(error);
        let mut func_defs = Vec::new();
        if has_functions {
            let active = functions_active;
            prepare_functions(
                &mut doc,
                &top_level,
                active,
                &included,
                &mut failures,
                diags,
            );
            func_defs = compile_func_defs(&doc, &top_level);
        }
        let decimal_formats = if is_stylesheet {
            let (formats, error) = parse_decimal_formats(&doc, &top_level, &imports, diags, None);
            failures.note(error);
            formats
        } else {
            vec![DecimalFormat::default()]
        };
        // After the checks above, which look at the children of the xsl:text elements.
        failures.note(unwrap_text(&mut doc, &bodies, &globals, &top_level, diags).err());
        let (space_rules, error) = parse_space_rules(&doc, &top_level, Some(diags));
        failures.note(error);

        let rejected = failures.report(diags);
        // Without includes every top-level element sees all of the root's prefixes; merging the includes changes this.
        let nodes = || top_level.iter().map(|&(_, node)| node);
        let ext_upto = nodes()
            .map(|node| (node, extension_prefixes.len() as u32))
            .collect();
        let excl_upto = nodes().map(|node| (node, exclude_ns.len())).collect();
        Ok(Stylesheet {
            // Merging gives all styles one tree, with the principal's URL.
            doc_url: doc.url.clone(),
            counted: Arc::default(),
            doc: Arc::new(doc),
            root,
            kind,
            version,
            output,
            namespaces,
            ext_upto,
            excl_upto,
            top_level,
            forwards_compatible,
            newer_from,
            registry,
            globals,
            keys,
            func_defs,
            decimal_formats,
            extension_prefixes,
            ext_uris: included.extension_uris,
            exclude_ns,
            space_rules,
            imports,
            includes: included.styles,
            ext_funcs_registered: included.functions_active,
            rejected,
            loaded_at: Vec::new(),
            bodies_checked: false,
            bodies: Default::default(),
            // `compile_at` fills these when it merges the includes.
            ns_aliases: BTreeMap::new(),
            default_alias: None,
            attr_set_owners: Vec::new(),
            included_files: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests;
