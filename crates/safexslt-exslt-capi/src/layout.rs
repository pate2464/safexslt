//! The memory layout of the libxml2 and libxslt structures an EXSLT callback
//! touches, plus the enum values it compares against.
//!
//! The real libexslt callbacks read and write these structs THROUGH the host's
//! own libxml2/libxslt (their `valuePop`/`valuePush` macros, the `error` field,
//! the transform context's `state`), so the layout here must be the judge's by
//! construction: libxml2 2.11.9 `xpath.h`/`xpath.c`, libxslt 1.1.45
//! `xsltInternals.h`. The offsets are LLP64 (x64 Windows) and pinned by the
//! tests below; the same numbers `safexslt-capi`'s `libxml2.rs`/`libxslt.rs`
//! pin for its host exchange, re-declared here because this crate may not
//! depend on that crate.
//!
//! Only the fields a callback actually reads or writes are named; a struct may
//! stop early (a prefix view) — the C allocated the full block, and a field
//! beyond the view is never touched through it.

use core::ffi::{c_int, c_long, c_ulong};

// ---------------------------------------------------------------------------
// The XPath error codes (xpath.h:49-76, unnumbered from XPATH_EXPRESSION_OK)
// and the object value types (xpath.h:103-113).
// ---------------------------------------------------------------------------

/// `XPATH_EXPRESSION_OK` (xpath.h:49): no error. Only the callback tests
/// compare against it, so it is not dead-code-checked outside tests.
#[cfg_attr(not(test), allow(dead_code))]
pub const XPATH_EXPRESSION_OK: c_int = 0;
/// `XPATH_EXPR_ERROR` (xpath.h:56): the expression did not compile or evaluate.
pub const XPATH_EXPR_ERROR: c_int = 7;
/// `XPATH_INVALID_TYPE` (xpath.h:60): the argument's type is wrong.
pub const XPATH_INVALID_TYPE: c_int = 11;
/// `XPATH_INVALID_ARITY` (xpath.h:61): the argument count is wrong.
pub const XPATH_INVALID_ARITY: c_int = 12;
/// `XPATH_MEMORY_ERROR` (xpath.h:64): an allocation failed.
pub const XPATH_MEMORY_ERROR: c_int = 15;

/// `XPATH_NODESET` (xpath.h:103).
pub const XPATH_NODESET: c_int = 1;
/// `XPATH_BOOLEAN` (xpath.h:104).
pub const XPATH_BOOLEAN: c_int = 2;
/// `XPATH_NUMBER` (xpath.h:105).
pub const XPATH_NUMBER: c_int = 3;
/// `XPATH_STRING` (xpath.h:106).
pub const XPATH_STRING: c_int = 4;
/// `XPATH_USERS` (xpath.h:111): a user-defined object (a foreign function's).
pub const XPATH_USERS: c_int = 8;
/// `XPATH_XSLT_TREE` (xpath.h:112): a result tree fragment.
pub const XPATH_XSLT_TREE: c_int = 9;

/// `XSLT_STATE_STOPPED` (xsltInternals.h:1674-1678): the walk must stop.
pub const XSLT_STATE_STOPPED: c_int = 2;

/// `XPATH_MAX_STACK_DEPTH` (xpath.c:115): the value stack's hard limit.
pub const XPATH_MAX_STACK_DEPTH: c_int = 1_000_000;

/// `XPATH_UNKNOWN_FUNC_ERROR` (xpath.h:58): no function carries that name and
/// URI. Counted from `XPATH_EXPRESSION_OK` like the other codes above.
pub const XPATH_UNKNOWN_FUNC_ERROR: c_int = 9;

/// `XML_ELEMENT_NODE` (tree.h:160) and `XML_DOCUMENT_NODE` (tree.h:168): the
/// node types the func module's validity checks compare against.
pub const XML_ELEMENT_NODE: c_int = 1;
pub const XML_DOCUMENT_NODE: c_int = 9;

/// The node types (tree.h:160-177) the host-tree copy walks: text, CDATA,
/// entity reference, PI and comment. Attribute and namespace nodes live in the
/// `properties`/`nsDef` chains (handled separately), and document-type and
/// document-fragment nodes never sit in a children list, so they need no
/// constant here.
pub const XML_TEXT_NODE: c_int = 3;
pub const XML_CDATA_SECTION_NODE: c_int = 4;
pub const XML_ENTITY_REF_NODE: c_int = 5;
pub const XML_PI_NODE: c_int = 7;
pub const XML_COMMENT_NODE: c_int = 8;

/// `XML_NAMESPACE_DECL` (tree.h:177): a namespace declaration node — the type
/// the dynamic module's map walks past (through the `ns->next` field) to reach
/// the element that owns it.
pub const XML_NAMESPACE_DECL: c_int = 18;

/// `XSLT_RVT_LOCAL` (variables.h:46) and `XSLT_RVT_FUNC_RESULT`
/// (variables.h:55): the result-tree-fragment lifetimes the module stamps and
/// re-stamps (`func:result` marks its fragment, the function call re-marks
/// what it returns as local).
pub const XSLT_RVT_LOCAL: c_int = 1;
pub const XSLT_RVT_FUNC_RESULT: c_int = 2;

/// `_xmlXPathObject` (xpath.h:124-139) — the callbacks switch on `type` and
/// nothing else, but the FULL struct is declared so the size pin is a real
/// check: libxml2's own `xmlXPathFreeObject` reads the other fields through
/// the host's layout, and a drifted view here would be caught. LLP64:
/// `type`@0, `nodesetval`@8, `boolval`@16, `floatval`@24, `stringval`@32,
/// `user`@40, `index`@48, `user2`@56, `index2`@64 — size 72.
#[repr(C)]
pub struct XmlXPathObject {
    pub type_: c_int,
    pub nodesetval: *mut core::ffi::c_void,
    pub boolval: c_int,
    pub floatval: f64,
    pub stringval: *mut core::ffi::c_char,
    pub user: *mut core::ffi::c_void,
    pub index: c_int,
    pub user2: *mut core::ffi::c_void,
    pub index2: c_int,
}

/// `_xmlNodeSet` (xpath.h:83-88) — the node-set the math module's node-set
/// functions build (`xmlXPathNodeSetCreate`) and empty (`xmlXPathEmptyNodeSet`):
/// `nodeNr`@0, `nodeMax`@4, `nodeTab`@8. LLP64, size 16.
#[repr(C)]
pub struct XmlNodeSet {
    pub nodeNr: c_int,
    pub nodeMax: c_int,
    pub nodeTab: *mut *mut core::ffi::c_void,
}

/// `_xmlXPathParserContext` (xpath.h:387-404) — the value stack a callback
/// pops and pushes through: `error`@16, `context`@24, `value`@32, `valueNr`@40,
/// `valueMax`@44, `valueTab`@48. The prefix stops at `valueTab` (the last
/// field a callback touches); `comp`/`xptr`/`ancestor`/`valueFrame` sit after
/// it and are never read here. LLP64, size 88 for the full struct.
#[repr(C)]
pub struct XmlXPathParserContext {
    pub cur: *const core::ffi::c_char,
    pub base: *const core::ffi::c_char,
    pub error: c_int,
    pub context: *mut core::ffi::c_void,
    pub value: *mut XmlXPathObject,
    pub valueNr: c_int,
    pub valueMax: c_int,
    pub valueTab: *mut *mut XmlXPathObject,
}

/// `_xmlNode` (tree.h:491-510) — the node the func module walks (the param
/// chain, the sibling and parent validity checks) and reads `ns`/`href` off.
/// LLP64: `_private`@0, `type`@8, `name`@16, `children`@24, `last`@32,
/// `parent`@40, `next`@48, `prev`@56, `doc`@64, `ns`@72, `content`@80,
/// `properties`@88, `nsDef`@96, `psvi`@104, `line`@112, `extra`@114 — size 120.
#[repr(C)]
pub struct XmlNode {
    pub _private: *mut core::ffi::c_void,
    pub type_: c_int,
    pub name: *const core::ffi::c_char,
    pub children: *mut XmlNode,
    pub last: *mut XmlNode,
    pub parent: *mut XmlNode,
    pub next: *mut XmlNode,
    pub prev: *mut XmlNode,
    pub doc: *mut XmlDoc,
    pub ns: *mut XmlNs,
    pub content: *mut core::ffi::c_char,
    pub properties: *mut core::ffi::c_void,
    pub nsDef: *mut XmlNs,
    pub psvi: *mut core::ffi::c_void,
    pub line: u16,
    pub extra: u16,
}

/// `_xmlNs` (tree.h:391-398) — the namespace declaration a function's QName
/// prefix resolves to; `href` is the key its data is stored under. LLP64:
/// `next`@0, `type`@8, `href`@16, `prefix`@24, `_private`@32, `context`@40 —
/// size 48.
#[repr(C)]
pub struct XmlNs {
    pub next: *mut XmlNs,
    pub type_: c_int,
    pub href: *const core::ffi::c_char,
    pub prefix: *const core::ffi::c_char,
    pub _private: *mut core::ffi::c_void,
    pub context: *mut XmlDoc,
}

/// `_xmlDoc` (tree.h:553-588) — the prefix the func module touches: `doc` (the
/// node's document, for the namespace lookups) and `compression`, the only
/// field it writes (the `func:result` container is stamped XSLT_RVT_FUNC_RESULT);
/// the saxon module reads `url` (saxon:systemId answers the document's URI,
/// saxon.c:208-212), so the fields between `compression` and `url` are declared
/// whole — `url` must land where libxml2 puts it. LLP64: `_private`@0, `type`@8,
/// `name`@16, `children`@24, `last`@32, `parent`@40, `next`@48, `prev`@56,
/// `doc`@64, `compression`@72, `standalone`@76, `intSubset`@80, `extSubset`@88,
/// `oldNs`@96, `version`@104, `encoding`@112, `ids`@120, `refs`@128, `url`@136.
#[repr(C)]
pub struct XmlDoc {
    pub _private: *mut core::ffi::c_void,
    pub type_: c_int,
    pub name: *mut core::ffi::c_char,
    pub children: *mut XmlNode,
    pub last: *mut XmlNode,
    pub parent: *mut XmlNode,
    pub next: *mut XmlNode,
    pub prev: *mut XmlNode,
    pub doc: *mut XmlDoc,
    pub compression: c_int,
    pub standalone: c_int,
    pub intSubset: *mut core::ffi::c_void,
    pub extSubset: *mut core::ffi::c_void,
    pub oldNs: *mut XmlNs,
    pub version: *const core::ffi::c_char,
    pub encoding: *const core::ffi::c_char,
    pub ids: *mut core::ffi::c_void,
    pub refs: *mut core::ffi::c_void,
    pub url: *const core::ffi::c_char,
}

/// `_xmlError` (xmlerror.h:78-92) — the error record the XPath context embeds
/// as `lastError`. The dynamic module's view of the context must lay it out
/// field for field (size 88 on Windows, pinned below) so `depth` lands where
/// libxml2 puts it. LLP64: `domain`@0, `code`@4, `message`@8, `level`@16,
/// `file`@24, `line`@32, `str1`@40, `str2`@48, `str3`@56, `int1`@64, `int2`@68,
/// `ctxt`@72, `node`@80.
#[repr(C)]
pub struct XmlError {
    pub domain: c_int,
    pub code: c_int,
    pub message: *mut core::ffi::c_char,
    pub level: c_int,
    pub file: *mut core::ffi::c_char,
    pub line: c_int,
    pub str1: *mut core::ffi::c_char,
    pub str2: *mut core::ffi::c_char,
    pub str3: *mut core::ffi::c_char,
    pub int1: c_int,
    pub int2: c_int,
    pub ctxt: *mut core::ffi::c_void,
    pub node: *mut core::ffi::c_void,
}

/// `_xmlXPathContext` (xpath.h:300-372) — the evaluation context. The func
/// module touches a prefix of it (the evaluation node and namespace list
/// `func:result` swaps in behind the transform, and the function name/URI the
/// engine stamps before it calls a registered function); the dynamic module
/// reads `depth` and lifts it around a nested evaluation, so the fields between
/// `functionURI` and `depth` are declared whole — `depth` must land at
/// libxml2's own offset. LLP64: `doc`@0, `node`@8, ..., `namespaces`@80,
/// `nsNr`@88, ..., `function`@168, `functionURI`@176, ..., `lastError`@232
/// (size 88), `opLimit`@352, `opCount`@356, `depth`@360 — size 368 on Windows.
/// `error` is the structured-error callback pointer (xpath.h:356); `opLimit`/
/// `opCount` are `unsigned long` (4 bytes on Windows, 8 on Linux — `c_ulong`
/// tracks both, and this crate never allocates the struct).
#[repr(C)]
pub struct XmlXPathContext {
    pub doc: *mut XmlDoc,
    pub node: *mut XmlNode,
    pub nb_variables: c_int,
    pub max_variables: c_int,
    pub varHash: *mut core::ffi::c_void,
    pub nb_types: c_int,
    pub max_types: c_int,
    pub types: *mut core::ffi::c_void,
    pub nb_funcs: c_int,
    pub max_funcs: c_int,
    pub funcHash: *mut core::ffi::c_void,
    pub nb_axis: c_int,
    pub max_axis: c_int,
    pub axis: *mut core::ffi::c_void,
    pub namespaces: *mut *mut XmlNs,
    pub nsNr: c_int,
    pub user: *mut core::ffi::c_void,
    pub contextSize: c_int,
    pub proximityPosition: c_int,
    pub xptr: c_int,
    pub here: *mut XmlNode,
    pub origin: *mut XmlNode,
    pub nsHash: *mut core::ffi::c_void,
    pub varLookupFunc: *mut core::ffi::c_void,
    pub varLookupData: *mut core::ffi::c_void,
    pub extra: *mut core::ffi::c_void,
    pub function: *const core::ffi::c_char,
    pub functionURI: *const core::ffi::c_char,
    pub funcLookupFunc: *mut core::ffi::c_void,
    pub funcLookupData: *mut core::ffi::c_void,
    pub tmpNsList: *mut *mut XmlNs,
    pub tmpNsNr: c_int,
    pub userData: *mut core::ffi::c_void,
    pub error: *mut core::ffi::c_void,
    pub lastError: XmlError,
    pub debugNode: *mut XmlNode,
    pub dict: *mut core::ffi::c_void,
    pub flags: c_int,
    pub cache: *mut core::ffi::c_void,
    pub opLimit: c_ulong,
    pub opCount: c_ulong,
    pub depth: c_int,
}

/// `_xsltElemPreComp` (xsltInternals.h:473-483) — the precomputed-element
/// header `xsltInitElemPreComp` fills and the stylesheet's `preComps` chain
/// links through; a module's precomp struct starts with it. LLP64: `next`@0,
/// `type`@8, `func`@16, `inst`@24, `free`@32 — size 40.
#[repr(C)]
pub struct XsltElemPreComp {
    pub next: *mut core::ffi::c_void,
    pub type_: c_int,
    pub func: *mut core::ffi::c_void,
    pub inst: *mut core::ffi::c_void,
    pub free: *mut core::ffi::c_void,
}

/// `_xsltStackElem` (xsltInternals.h:1420-1437) — the variable/param stack
/// entry `xsltParseStylesheetCallerParam` builds; the module chains the params,
/// stamps `computed`/`value` and frees the chain. LLP64: `next`@0, `comp`@8,
/// `computed`@16, `name`@24, `nameURI`@32, `select`@40, `tree`@48, `value`@56,
/// `fragment`@64, `level`@72, `context`@80, `flags`@88 — size 96.
#[repr(C)]
pub struct XsltStackElem {
    pub next: *mut XsltStackElem,
    pub comp: *mut core::ffi::c_void,
    pub computed: c_int,
    pub name: *const core::ffi::c_char,
    pub nameURI: *const core::ffi::c_char,
    pub select: *const core::ffi::c_char,
    pub tree: *mut XmlNode,
    pub value: *mut XmlXPathObject,
    pub fragment: *mut XmlDoc,
    pub level: c_int,
    pub context: *mut core::ffi::c_void,
    pub flags: c_int,
}

/// `_xsltStylesheet` (xsltInternals.h:1476-) — the prefix the func module
/// touches: `errors`, the count a `func:function`/`func:result` validity
/// failure bumps, is the only field it writes. The judge's build does NOT
/// define XSLT_REFACTORED, so the fields under that ifdef are absent. LLP64:
/// `errors`@292.
#[repr(C)]
pub struct XsltStylesheet {
    pub parent: *mut core::ffi::c_void,
    pub next: *mut core::ffi::c_void,
    pub imports: *mut core::ffi::c_void,
    pub docList: *mut core::ffi::c_void,
    pub doc: *mut XmlDoc,
    pub stripSpaces: *mut core::ffi::c_void,
    pub stripAll: c_int,
    pub cdataSection: *mut core::ffi::c_void,
    pub variables: *mut core::ffi::c_void,
    pub templates: *mut core::ffi::c_void,
    pub templatesHash: *mut core::ffi::c_void,
    pub rootMatch: *mut core::ffi::c_void,
    pub keyMatch: *mut core::ffi::c_void,
    pub elemMatch: *mut core::ffi::c_void,
    pub attrMatch: *mut core::ffi::c_void,
    pub parentMatch: *mut core::ffi::c_void,
    pub textMatch: *mut core::ffi::c_void,
    pub piMatch: *mut core::ffi::c_void,
    pub commentMatch: *mut core::ffi::c_void,
    pub nsAliases: *mut core::ffi::c_void,
    pub attributeSets: *mut core::ffi::c_void,
    pub nsHash: *mut core::ffi::c_void,
    pub nsDefs: *mut core::ffi::c_void,
    pub keys: *mut core::ffi::c_void,
    pub method: *const core::ffi::c_char,
    pub methodURI: *const core::ffi::c_char,
    pub version: *const core::ffi::c_char,
    pub encoding: *const core::ffi::c_char,
    pub omitXmlDeclaration: c_int,
    pub decimalFormat: *mut core::ffi::c_void,
    pub standalone: c_int,
    pub doctypePublic: *const core::ffi::c_char,
    pub doctypeSystem: *const core::ffi::c_char,
    pub indent: c_int,
    pub mediaType: *const core::ffi::c_char,
    pub preComps: *mut core::ffi::c_void,
    pub warnings: c_int,
    pub errors: c_int,
}

/// `_xsltTransformContext` (xsltInternals.h:1680-) — the FULL transform
/// context the func module reads and writes: the variable scope
/// (`varsNr`/`varsBase`), the insertion point (`insert`), the context variable,
/// the XPath context, the recursion guard (`depth`/`maxTemplateDepth`) and the
/// state. The judge's build does NOT define XSLT_REFACTORED. LLP64 (`long` is
/// 4 bytes on x64 Windows): size 504, `style`@0, `varsNr`@48, `varsBase`@64,
/// `node`@128, `output`@144, `insert`@152, `xpathCtxt`@160, `state`@168,
/// `inst`@184, `contextVariable`@424, `depth`@452, `maxTemplateDepth`@456.
#[repr(C)]
pub struct XsltTransformContext {
    pub style: *mut XsltStylesheet,
    pub type_: c_int,
    pub templ: *mut core::ffi::c_void,
    pub templNr: c_int,
    pub templMax: c_int,
    pub templTab: *mut *mut core::ffi::c_void,
    pub vars: *mut core::ffi::c_void,
    pub varsNr: c_int,
    pub varsMax: c_int,
    pub varsTab: *mut *mut core::ffi::c_void,
    pub varsBase: c_int,
    pub extFunctions: *mut core::ffi::c_void,
    pub extElements: *mut core::ffi::c_void,
    pub extInfos: *mut core::ffi::c_void,
    pub mode: *const core::ffi::c_char,
    pub modeURI: *const core::ffi::c_char,
    pub docList: *mut core::ffi::c_void,
    pub document: *mut core::ffi::c_void,
    pub node: *mut XmlNode,
    pub nodeList: *mut core::ffi::c_void,
    pub output: *mut XmlDoc,
    pub insert: *mut XmlNode,
    pub xpathCtxt: *mut XmlXPathContext,
    pub state: c_int,
    pub globalVars: *mut core::ffi::c_void,
    pub inst: *mut XmlNode,
    pub xinclude: c_int,
    pub outputFile: *const core::ffi::c_char,
    pub profile: c_int,
    pub prof: c_long,
    pub profNr: c_int,
    pub profMax: c_int,
    pub profTab: *mut c_long,
    pub _private: *mut core::ffi::c_void,
    pub extrasNr: c_int,
    pub extrasMax: c_int,
    pub extras: *mut core::ffi::c_void,
    pub styleList: *mut core::ffi::c_void,
    pub sec: *mut core::ffi::c_void,
    pub error: *mut core::ffi::c_void,
    pub errctx: *mut core::ffi::c_void,
    pub sortfunc: *mut core::ffi::c_void,
    pub tmpRVT: *mut XmlDoc,
    pub persistRVT: *mut XmlDoc,
    pub ctxtflags: c_int,
    pub lasttext: *const core::ffi::c_char,
    pub lasttsize: c_int,
    pub lasttuse: c_int,
    pub debugStatus: c_int,
    pub traceCode: *mut c_ulong,
    pub parserOptions: c_int,
    pub dict: *mut core::ffi::c_void,
    pub tmpDoc: *mut XmlDoc,
    pub internalized: c_int,
    pub nbKeys: c_int,
    pub hasTemplKeyPatterns: c_int,
    pub currentTemplateRule: *mut core::ffi::c_void,
    pub initialContextNode: *mut XmlNode,
    pub initialContextDoc: *mut XmlDoc,
    pub cache: *mut core::ffi::c_void,
    pub contextVariable: *mut core::ffi::c_void,
    pub localRVT: *mut XmlDoc,
    pub localRVTBase: *mut XmlDoc,
    pub keyInitLevel: c_int,
    pub depth: c_int,
    pub maxTemplateDepth: c_int,
    pub maxTemplateVars: c_int,
    pub opLimit: c_ulong,
    pub opCount: c_ulong,
    pub sourceDocDirty: c_int,
    pub currentId: c_ulong,
    pub newLocale: *mut core::ffi::c_void,
    pub freeLocale: *mut core::ffi::c_void,
    pub genSortKey: *mut core::ffi::c_void,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The layout pins: the same offsets `safexslt-capi` pins for its host
    /// exchange, so the two views of the judge's structs cannot drift apart.
    /// The numbers of Windows; `layout_checks.rs` has those of every system.
    #[cfg(windows)]
    #[test]
    fn the_struct_layouts_match_the_judges_build() {
        assert_eq!(core::mem::size_of::<XmlXPathObject>(), 72);
        assert_eq!(core::mem::offset_of!(XmlXPathObject, type_), 0);

        assert_eq!(core::mem::size_of::<XmlNodeSet>(), 16);
        assert_eq!(core::mem::offset_of!(XmlNodeSet, nodeNr), 0);
        assert_eq!(core::mem::offset_of!(XmlNodeSet, nodeMax), 4);
        assert_eq!(core::mem::offset_of!(XmlNodeSet, nodeTab), 8);

        assert_eq!(core::mem::offset_of!(XmlXPathParserContext, cur), 0);
        assert_eq!(core::mem::offset_of!(XmlXPathParserContext, base), 8);
        assert_eq!(core::mem::offset_of!(XmlXPathParserContext, error), 16);
        assert_eq!(core::mem::offset_of!(XmlXPathParserContext, context), 24);
        assert_eq!(core::mem::offset_of!(XmlXPathParserContext, value), 32);
        assert_eq!(core::mem::offset_of!(XmlXPathParserContext, valueNr), 40);
        assert_eq!(core::mem::offset_of!(XmlXPathParserContext, valueMax), 44);
        assert_eq!(core::mem::offset_of!(XmlXPathParserContext, valueTab), 48);

        assert_eq!(core::mem::offset_of!(XsltTransformContext, insert), 152);
        assert_eq!(core::mem::offset_of!(XsltTransformContext, state), 168);
        assert_eq!(core::mem::offset_of!(XsltTransformContext, inst), 184);

        assert_eq!(core::mem::size_of::<XmlNode>(), 120);
        assert_eq!(core::mem::offset_of!(XmlNode, type_), 8);
        assert_eq!(core::mem::offset_of!(XmlNode, name), 16);
        assert_eq!(core::mem::offset_of!(XmlNode, children), 24);
        assert_eq!(core::mem::offset_of!(XmlNode, parent), 40);
        assert_eq!(core::mem::offset_of!(XmlNode, next), 48);
        assert_eq!(core::mem::offset_of!(XmlNode, doc), 64);
        assert_eq!(core::mem::offset_of!(XmlNode, ns), 72);

        assert_eq!(core::mem::size_of::<XmlNs>(), 48);
        assert_eq!(core::mem::offset_of!(XmlNs, href), 16);

        assert_eq!(core::mem::offset_of!(XmlDoc, compression), 72);
        assert_eq!(core::mem::offset_of!(XmlDoc, standalone), 76);
        assert_eq!(core::mem::offset_of!(XmlDoc, oldNs), 96);
        assert_eq!(core::mem::offset_of!(XmlDoc, version), 104);
        assert_eq!(core::mem::offset_of!(XmlDoc, ids), 120);
        assert_eq!(core::mem::offset_of!(XmlDoc, url), 136);

        assert_eq!(core::mem::offset_of!(XmlXPathContext, node), 8);
        assert_eq!(core::mem::offset_of!(XmlXPathContext, namespaces), 80);
        assert_eq!(core::mem::offset_of!(XmlXPathContext, nsNr), 88);
        assert_eq!(core::mem::offset_of!(XmlXPathContext, function), 168);
        assert_eq!(core::mem::offset_of!(XmlXPathContext, functionURI), 176);

        assert_eq!(core::mem::size_of::<XmlError>(), 88);
        assert_eq!(core::mem::offset_of!(XmlError, str1), 40);

        // The Windows (LLP64) values: `opLimit`/`opCount` are 4 bytes there,
        // so `depth` sits at 360 and the whole context is 368 bytes.
        assert_eq!(core::mem::offset_of!(XmlXPathContext, lastError), 232);
        assert_eq!(core::mem::offset_of!(XmlXPathContext, depth), 360);
        assert_eq!(core::mem::size_of::<XmlXPathContext>(), 368);

        assert_eq!(core::mem::size_of::<XsltElemPreComp>(), 40);
        assert_eq!(core::mem::offset_of!(XsltElemPreComp, next), 0);
        assert_eq!(core::mem::offset_of!(XsltElemPreComp, type_), 8);
        assert_eq!(core::mem::offset_of!(XsltElemPreComp, func), 16);
        assert_eq!(core::mem::offset_of!(XsltElemPreComp, inst), 24);
        assert_eq!(core::mem::offset_of!(XsltElemPreComp, free), 32);

        assert_eq!(core::mem::size_of::<XsltStackElem>(), 96);
        assert_eq!(core::mem::offset_of!(XsltStackElem, next), 0);
        assert_eq!(core::mem::offset_of!(XsltStackElem, computed), 16);
        assert_eq!(core::mem::offset_of!(XsltStackElem, value), 56);

        assert_eq!(core::mem::offset_of!(XsltStylesheet, errors), 292);

        assert_eq!(core::mem::offset_of!(XsltTransformContext, style), 0);
        assert_eq!(core::mem::offset_of!(XsltTransformContext, varsNr), 48);
        assert_eq!(core::mem::offset_of!(XsltTransformContext, varsBase), 64);
        assert_eq!(core::mem::offset_of!(XsltTransformContext, node), 128);
        assert_eq!(core::mem::offset_of!(XsltTransformContext, output), 144);
        assert_eq!(core::mem::offset_of!(XsltTransformContext, xpathCtxt), 160);
        assert_eq!(
            core::mem::offset_of!(XsltTransformContext, contextVariable),
            424
        );
        assert_eq!(core::mem::offset_of!(XsltTransformContext, depth), 452);
        assert_eq!(
            core::mem::offset_of!(XsltTransformContext, maxTemplateDepth),
            456
        );
        assert_eq!(core::mem::size_of::<XsltTransformContext>(), 504);
    }
}
