//! The table of HTML elements and boolean attributes (HTMLparser.c, HTMLtree.c).

// Port of libxslt's `method="html"` result-saving path:
// `xsltSaveResultTo` (xsltutils.c:1595-1606) calls `htmlSetMetaEncoding` and then
// `htmlDocContentDumpFormatOutput(buf, result, encoding,
// indent)` where `indent` has already been normalised (`-1` → `1`), so the
// HTML branch indents BY DEFAULT (unlike the XML branch, which needs an
// explicit `indent="yes"`). The dump is libxml2 2.11.9's
// `htmlNodeDumpFormatOutput` (HTMLtree.c:739-960) — an iterative walk whose
// newline rules depend on siblings and parent — plus `htmlAttrDumpOutput`
// (:667), `htmlDtdDumpOutput` (:633) and the `html40ElementTable`
// (HTMLparser.c:773).
//
// The oracle's html attribute values ARE entity-encoded (probe U-*/T-*:
// `&`→`&amp;`, `<`→`&lt;`, `>`→`&gt;`, `&{…}` raw) even though the 2.11.9
// `htmlAttrDumpOutput` source shows no encode call — the oracle (real
// libxslt/libxml2 2.11.9) escapes them anyway, so the probes win.
// The encode runs BEFORE the URI escape (probe U-lt: `x<y` → `x&lt;y`, not
// `x%3Cy`); the two commute for every probed input because `&`, `<`, `>` are
// all in the URI pass-through list.
//
// Empty result: libxslt returns zero bytes BEFORE the dump
// (xsltutils.c:1573-1576), so [`serialize_html`] is never reached with no
// children by the pipeline; faithfully it still writes the doctype (if any)
// plus a single "\n" (the document-node case, HTMLtree.c:769-771).
// ======================================================================

/// One `html40ElementTable` entry, reduced to the three fields the dump reads
/// (`empty`, `saveEndTag`, `isinline`) plus the table's own name. The C struct
/// has 14 fields; the rest (startTag/endTag/depr/dtd/contents/attrs) are parse-
/// time only and never touched by the serializer.
#[derive(Debug, Clone, Copy)]
pub(super) struct HtmlElem {
    pub(super) name: &'static str,
    pub(super) empty: bool,
    pub(super) save_end_tag: bool,
    pub(super) is_inline: bool,
}

/// `html40ElementTable` (HTMLparser.c:773-1051), 92 entries. Lookup is
/// CASE-INSENSITIVE (`htmlTagLookup` bsearches via `xmlStrcasecmp`); a linear
/// scan finds the same unique entry. `info == NULL` (unknown name, or an
/// element carrying a namespace binding) suppresses every newline rule.
///
/// Only `li` has `saveEndTag != 0` WITHOUT `empty` — the empty elements
/// (area/base/basefont/br/col/frame/hr/img/input/isindex/link/meta/param) are
/// caught by the `empty` arm first. `html`/`body` carry `saveEndTag == 0`, so
/// the saveEndTag arm's table-name exclusion for them is redundant but kept.
pub(super) const HTML_ELEMENTS: &[HtmlElem] = &[
    HtmlElem {
        name: "a",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "abbr",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "acronym",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "address",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "applet",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "area",
        empty: true,
        save_end_tag: true,
        is_inline: false,
    },
    HtmlElem {
        name: "b",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "base",
        empty: true,
        save_end_tag: true,
        is_inline: false,
    },
    HtmlElem {
        name: "basefont",
        empty: true,
        save_end_tag: true,
        is_inline: true,
    },
    HtmlElem {
        name: "bdo",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "big",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "blockquote",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "body",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "br",
        empty: true,
        save_end_tag: true,
        is_inline: true,
    },
    HtmlElem {
        name: "button",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "caption",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "center",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "cite",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "code",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "col",
        empty: true,
        save_end_tag: true,
        is_inline: false,
    },
    HtmlElem {
        name: "colgroup",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "dd",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "del",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "dfn",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "dir",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "div",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "dl",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "dt",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "em",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "embed",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "fieldset",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "font",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "form",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "frame",
        empty: true,
        save_end_tag: true,
        is_inline: false,
    },
    HtmlElem {
        name: "frameset",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "h1",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "h2",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "h3",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "h4",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "h5",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "h6",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "head",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "hr",
        empty: true,
        save_end_tag: true,
        is_inline: false,
    },
    HtmlElem {
        name: "html",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "i",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "iframe",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "img",
        empty: true,
        save_end_tag: true,
        is_inline: true,
    },
    HtmlElem {
        name: "input",
        empty: true,
        save_end_tag: true,
        is_inline: true,
    },
    HtmlElem {
        name: "ins",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "isindex",
        empty: true,
        save_end_tag: true,
        is_inline: false,
    },
    HtmlElem {
        name: "kbd",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "label",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "legend",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "li",
        empty: false,
        save_end_tag: true,
        is_inline: false,
    },
    HtmlElem {
        name: "link",
        empty: true,
        save_end_tag: true,
        is_inline: false,
    },
    HtmlElem {
        name: "map",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "menu",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "meta",
        empty: true,
        save_end_tag: true,
        is_inline: false,
    },
    HtmlElem {
        name: "noframes",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "noscript",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "object",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "ol",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "optgroup",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "option",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "p",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "param",
        empty: true,
        save_end_tag: true,
        is_inline: false,
    },
    HtmlElem {
        name: "pre",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "q",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "s",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "samp",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "script",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "select",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "small",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "span",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "strike",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "strong",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "style",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "sub",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "sup",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "table",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "tbody",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "td",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "textarea",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "tfoot",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "th",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "thead",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "title",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "tr",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "tt",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "u",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
    HtmlElem {
        name: "ul",
        empty: false,
        save_end_tag: false,
        is_inline: false,
    },
    HtmlElem {
        name: "var",
        empty: false,
        save_end_tag: false,
        is_inline: true,
    },
];

/// `htmlTagLookup` (HTMLparser.c): case-insensitive table search.
pub(super) fn html_tag_lookup(name: &str) -> Option<&'static HtmlElem> {
    HTML_ELEMENTS
        .iter()
        .find(|e| e.name.eq_ignore_ascii_case(name))
}

/// The reader-side `empty` flag: `htmlTagLookup(name)->empty`
/// (HTMLparser.c:1416 + the html40ElementTable entries) — the HTML parser
/// closes an empty element right after its start tag. The C bsearches the
/// sorted table case-insensitively; the parser's callers pass the LOWERCASED
/// name htmlParseHTMLName produces and the entries are unique, so this
/// answers identically.
pub(crate) fn html_tag_is_empty(name: &str) -> bool {
    html_tag_lookup(name).is_some_and(|e| e.empty)
}

/// Whether the name is IN html40ElementTable (`info != NULL`) — the HTML reader's
/// XML_HTML_UNKNOWN_TAG check (HTMLparser.c:4706): an unknown tag is RECORDED as an error ("Tag %s
/// invalid") but the element is still opened (probed: exit 0).
pub(crate) fn html_tag_known(name: &str) -> bool {
    html_tag_lookup(name).is_some()
}

/// `htmlBooleanAttrs` (HTMLtree.c:305) — case-insensitive (`htmlIsBooleanAttr`).
/// A boolean attribute is dumped as a bare name, no `="value"`. Exposed
/// `pub(crate)` for the HTML reader's second user (SAX2.c:1140 turns a
/// valueless boolean attribute's value INTO its name), one table,
/// two users, as with [`html_tag_is_empty`].
pub(crate) fn html_is_boolean_attr(name: &str) -> bool {
    const BOOLEAN: &[&str] = &[
        "checked", "compact", "declare", "defer", "disabled", "ismap", "multiple", "nohref",
        "noresize", "noshade", "nowrap", "readonly", "selected",
    ];
    BOOLEAN.iter().any(|b| b.eq_ignore_ascii_case(name))
}
