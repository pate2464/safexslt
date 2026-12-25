//! Attribute value templates (AVT) — libxslt's `attrvt.c`.
//!
//! An attribute of a literal result element whose value contains `{` or `}` is
//! precompiled at LOAD time into an alternating list of literal strings and
//! XPath expressions ([`compile`], the port of `xsltCompileAttr`, attrvt.c:177),
//! and evaluated when the element is copied ([`eval`], `xsltEvalAVT`,
//! attrvt.c:377 → templates.c:805-830).
//!
//! The C representation is `struct _xsltAttrVT { nb_seg, strstart, segments[] }`
//! where `segments` alternate string / compiled expression, starting with the
//! side named by `strstart`. A second expression immediately after another one
//! pushes a NULL string placeholder to keep the alternation (attrvt.c:292-299);
//! [`Segment::Text`] with an empty string is that placeholder — `xmlStrcat(ret,
//! NULL)` and `xmlStrcat(ret, "")` are both no-ops, so the two are
//! indistinguishable at evaluation time.
//!
//! Two libxml2 quirks decide what a chunk becomes and are reproduced exactly:
//!
//! * `xmlStrncat(NULL, chunk, 0)` returns **NULL**, so an empty literal chunk is
//!   never accumulated (probe p5: `<foo attr="{}"/>` leaves the AVT with zero
//!   segments → the evaluation returns NULL → "Failed to evaluate the AVT").
//! * An unmatched `}` is NOT a stylesheet error (attrvt.c:321-324 raises the
//!   message but does not increment `style->errors`) — the scan simply STOPS
//!   (`goto error` skips the trailing flush), so the accumulated `ret` is
//!   dropped and the AVT keeps only the segments pushed before it. Probed:
//!   `attr="{…}y}z"` evaluates to just the expression's value.
//!
//! An unmatched `{` IS an error (attrvt.c:266-271, `style->errors++` → the
//! stylesheet load fails), as is an expression that will not compile.
//!
//! A SECOND, unrelated mechanism lives at the bottom of this module
//! ([`eval_template`]): libxslt's `xsltEvalAttrValueTemplate`
//! (templates.c:412) re-scans an INSTRUCTION attribute's value at RUNTIME on
//! every read — no precompilation, no `psvi`. It is what the file-writing
//! extension elements (`xt:document`, `saxon:output`, `xalan:write`,
//! `xsl:document`) use for their `href`/`file`/`select`/serialization
//! attributes; the literal-result-element path above never sees them.

use crate::Error;
use crate::tree::{Document, NodeId};
use safexslt_xpath::ast::Expr;
use safexslt_xpath::eval::{Context, Evaluator, Tree, compiled_op_depth};
use safexslt_xpath::mode::fixed;
use safexslt_xpath::value::Value;

/// One compiled segment: either literal text or an XPath expression. The list
/// alternates; [`Avt::strstart`] says which side segment 0 is.
#[derive(Debug, Clone)]
pub enum Segment {
    /// Literal text (`xmlChar *`). An empty text is the NULL placeholder that
    /// keeps two adjacent expressions alternating (attrvt.c:292-299).
    Text(String),
    /// A compiled XPath expression (`xmlXPathCompExprPtr`) and its compiled-op
    /// recursion depth, computed once at engine start so the runtime hands it to
    /// `eval_with_depth` instead of walking the AST per eval.
    Expr(Expr, usize),
}

/// A compiled attribute value template — libxslt's `xsltAttrVT` (attrvt.c:38).
#[derive(Debug, Clone)]
pub struct Avt {
    /// `avt->segments`, alternating text / expression.
    pub segments: Vec<Segment>,
    /// `avt->strstart` — true when segment 0 is literal text.
    pub strstart: bool,
    /// Whether a `}` without its `{` ended the template: C reports it and carries on.
    pub stray_brace: bool,
}

impl Avt {
    /// Evaluate the template — `xsltEvalAVT` (attrvt.c:377-405).
    /// `tree` resolves the string-value of a node-set's first node (the same
    /// conversion `xsltEvalXPathStringNs` applies via `xmlXPathConvertString`).
    ///
    /// The result IS the C's `ret`: `Ok(None)` when it is NULL,
    /// `Ok(Some(s))` when it is a string. The CALLER decides what that means
    /// (templates.c:809-827) — this module cannot, because the text depends on
    /// the attribute's namespace binding, which only the caller knows.
    ///
    /// A failing expression is NOT fatal here. attrvt.c:390-399 reads
    /// `tmp = xsltEvalXPathStringNs(...)` and appends only `if (tmp != NULL)`,
    /// so a NULL result SKIPS the chunk and the loop CARRIES ON; templates.c:166
    /// has already set `XSLT_STATE_STOPPED` with no message. `on_fail` reports
    /// that per segment, so the caller can raise the state and tell the two NULL
    /// shapes apart: `Ok(None)` WITH a failure means an expression ran and
    /// returned NULL (STOPPED), while `Ok(None)` WITHOUT one means NO expression
    /// ran at all — a ZERO-SEGMENT template (`{}`, attrvt.c:236-241) or a stray
    /// `}` (attrvt.c:321-325) — and the state was never touched.
    ///
    /// The accumulator follows `xmlStrcat` (xmlstring.c:423-437): `len == 0`
    /// returns `cur` unchanged, so an EMPTY chunk never starts a NULL
    /// accumulator. That is why the NULL placeholder between two expressions
    /// (attrvt.c:292-299) cannot rescue a failed first expression, and why an
    /// expression that converts to `""` DOES start one (the C assigns `ret = tmp`
    /// directly on the NULL arm).
    pub fn eval(
        &self,
        eval: &Evaluator,
        ctx: &Context,
        tree: &dyn Tree,
        on_fail: &mut impl FnMut(),
    ) -> Result<Option<String>, Error> {
        let mut ret: Option<String> = None;
        let mut str = self.strstart;
        for seg in &self.segments {
            if str {
                let Segment::Text(text) = seg else {
                    // Alternation is a compile-time invariant.
                    return Err(Error::Runtime("AVT segment mismatch".into()));
                };
                // attrvt.c:388 — `xmlStrcat(ret, segment)`.
                ret = accum(ret, text);
            } else {
                let Segment::Expr(expr, depth) = seg else {
                    return Err(Error::Runtime("AVT segment mismatch".into()));
                };
                // attrvt.c:390-399 — only a non-NULL `tmp` is appended.
                match eval.eval_with_depth(expr, *depth, ctx) {
                    Ok(value) => {
                        let value = string_value(value, tree);
                        ret = Some(match ret {
                            Some(ret) => ret + &value,
                            None => value,
                        });
                    }
                    // templates.c:166 — `ctxt->state = XSLT_STATE_STOPPED`, and
                    // the chunk is skipped. Nothing is logged HERE.
                    Err(_) => on_fail(),
                }
            }
            str = !str;
        }
        Ok(ret)
    }
}

/// `xmlStrcat` semantics on the accumulator: appending to a NULL accumulator
/// with an empty chunk yields NULL (no allocation), everything else a string.
/// Whether the value of an attribute has to be read as a template when the stylesheet runs.
///
/// libxslt asks only for a `{` (templates.c:473), so it keeps `}}` as it is and takes a
/// single `}` for text. The corrected mode reads both braces.
pub fn is_template(raw: &str) -> bool {
    raw.contains('{') || fixed() && raw.contains('}')
}

fn concat(ret: Option<String>, chunk: &str) -> String {
    match ret {
        Some(mut s) => {
            s.push_str(chunk);
            s
        }
        None => chunk.to_string(),
    }
}

/// The string value of an evaluated expression — `xmlXPathConvertString`
/// (xpath.c:4554): a node-set takes its first node's string-value in document
/// order (empty set → ""), an RTF the same way, anything else converts.
fn string_value(value: Value, tree: &dyn Tree) -> String {
    match value {
        Value::Str(s) => s,
        Value::Nodes(nodes) | Value::Rtf(nodes) => match nodes.first() {
            Some(&n) => tree.string_value(n),
            None => String::new(),
        },
        other => other.as_string(&|_| String::new()),
    }
}

/// `xmlStrncat(ret, chunk, len)` — the accumulator update used while scanning.
/// NULL stays NULL for an empty chunk (libxml2's `buf == NULL && len == 0`
/// early return); otherwise the chunk is appended.
fn accum(ret: Option<String>, chunk: &str) -> Option<String> {
    if chunk.is_empty() {
        ret
    } else {
        Some(concat(ret, chunk))
    }
}

// ---------------------------------------------------------------------------------
// The RUNTIME path: `xsltAttrTemplateValueProcessNode`.
// ---------------------------------------------------------------------------------

/// `xsltAttrTemplateValueProcessNode` (templates.c:281-380) — the runtime
/// brace-substitution scan for INSTRUCTION attributes. This is a SECOND,
/// unrelated mechanism to [`compile`]/[`Avt::eval`]: there is no precompiled
/// `psvi`, the `{…}` runs are re-scanned and re-evaluated on every read, and
/// the expression is compiled fresh each time.
///
/// Two accumulator rules decide what a chunk contributes (both probed):
///
/// * a LITERAL chunk goes through `xmlStrncat`, whose `buf == NULL && len == 0`
///   early return keeps a NULL accumulator NULL — so an empty literal run never
///   starts the result;
/// * an EXPRESSION result goes through `xmlStrcat`, which does NOT have that
///   guard — an expression that converts to `""` still turns the accumulator
///   into a non-NULL empty string (probe b3: `href="{$e}"` with `$e = ""`
///   yields `""`, i.e. "URL computation failed", not "not found").
///
/// Braces that do not pair are NOT fatal here. Both `xsltTransformError` sites (:319 and :365)
/// raise the STATE from OK to ERROR only (xsltutils.c:770-772); `CHECK_STOPPED` tests STOPPED
/// (xsltInternals.h:1811), so the walk goes ON and a later `<xt:document>` STILL WRITES ITS FILE —
/// while an [`Err`] unwind writes NOTHING (the judge answers rc 9 with `files=['1y}', 'out.xml']`
/// and friends, ours wrote nothing). The doc's old claim that an immediate `Err` is
/// "observationally exact" was the trap: one failing element cannot show unwind-vs-continue.
///
/// The two arms are NOT the same control flow: :319 LOGS and
/// RETURNS what it accumulated (the `goto exit` at :322 lands on the cleanup
/// label :375-379, a plain `return`), while :365 LOGS and CARRIES ON inside the
/// scan loop. [`on_log`] records the pair at the point the C logs it, so its
/// place in the log order is exact.
///
/// A failing expression does NOT fail here: libxslt's
/// `xsltEvalXPathStringNs` sets `XSLT_STATE_STOPPED` (templates.c:166) and
/// hands back NULL, which the `val != NULL` guard (:350-353) turns into a
/// SKIPPED chunk — the accumulator stays whatever it was. The STOPPED state
/// still nulls the final result (transform.c:6173); the apply-stylesheet net
/// reports that. So `eval` returns `Ok(None)` for a failed expression (the
/// caller notes the STOPPED state) and `Ok(Some(v))` for a successful one.
pub fn eval_template<F, L>(raw: &str, eval: &F, on_log: &L) -> Result<Option<String>, Error>
where
    F: Fn(&str) -> Result<Option<String>, Error>,
    L: Fn(&str),
{
    let bytes = raw.as_bytes();
    let len = bytes.len();
    if len == 0 {
        // :291-292 — an EMPTY value is `xmlStrndup("", 0)`: a non-NULL empty
        // string, NOT NULL. Callers that treat NULL as "attribute absent"
        // (every `xsltEvalAttrValueTemplate` site) would skip the attribute.
        return Ok(Some(String::new()));
    }
    // C's `ret` — NULL until the first chunk lands.
    let mut ret: Option<String> = None;
    // C's `str` — the start of the not-yet-emitted literal run.
    let mut base = 0usize;
    let mut cur = 0usize;

    while cur < len {
        match bytes[cur] {
            b'{' => {
                if bytes.get(cur + 1) == Some(&b'{') {
                    // :296-303 — escaped '{': emit the first brace literally.
                    cur += 1;
                    ret = accum(ret, &raw[base..cur]);
                    cur += 1;
                    base = cur;
                    continue;
                }
                // :304-306 — flush the literal run; `str` moves to the '{'.
                ret = accum(ret, &raw[base..cur]);
                base = cur;
                cur += 1;
                // :307-317 — scan to the closing '}', skipping quoted literals
                // so a `{` inside `'…'` stays inside the expression.
                while cur < len && bytes[cur] != b'}' {
                    if bytes[cur] == b'\'' || bytes[cur] == b'"' {
                        let delim = bytes[cur];
                        cur += 1;
                        while cur < len && bytes[cur] != delim {
                            cur += 1;
                        }
                        if cur < len {
                            cur += 1;
                        }
                    } else {
                        cur += 1;
                    }
                }
                if cur >= len {
                    // :318-323 — unmatched '{': LOG and RETURN. `xsltTransformError`
                    // raises the state OK->ERROR only, `goto exit` (:322) lands on
                    // the cleanup label (:375-379) — a plain `return` of what was
                    // accumulated — so the walk goes ON (probe6 U2/U5/U8).
                    // :321 appends the rest of the value FROM the '{' first.
                    on_log("xsltAttrTemplateValueProcessNode: unmatched '{'");
                    ret = accum(ret, &raw[base..]);
                    return Ok(ret);
                }
                base += 1;
                let expr = &raw[base..cur];
                if expr.starts_with('{') {
                    // :328-330 — unreachable: `base` is the character right
                    // after the opening '{', which the escape branch above
                    // already consumed. Kept for the C's shape.
                    ret = Some(concat(ret, expr));
                } else {
                    // :350-353 — `if (val != NULL)`: a NULL expression result
                    // (STOPPED noted by the caller) leaves `ret` untouched.
                    if let Some(value) = eval(expr)? {
                        ret = Some(concat(ret, &value));
                    }
                }
                cur += 1;
                base = cur;
            }
            b'}' => {
                cur += 1;
                if bytes.get(cur) == Some(&b'}') {
                    // :357-363 — escaped '}': emit the first brace literally.
                    ret = accum(ret, &raw[base..cur]);
                    cur += 1;
                    base = cur;
                } else {
                    // :364-367 — unmatched '}': LOG and CARRY ON inside the scan
                    // loop (`cur` is already past the '}'). The trailing literal
                    // run (:371-373) then appends everything from `str`, the brace
                    // INCLUDED — probe6 U1 `href="{1}y}"` yields "1y}" on the
                    // judge, and our `Err` unwind wrote NOTHING there.
                    on_log("xsltAttrTemplateValueProcessNode: unmatched '}'");
                }
            }
            _ => cur += 1,
        }
    }
    if cur != base {
        // :371-373 — the trailing literal run.
        ret = accum(ret, &raw[base..cur]);
    }
    Ok(ret)
}

/// `xsltEvalAttrValueTemplate` (templates.c:412-441) — read one attribute of
/// `inst` and run its value through [`eval_template`]. `ns` is the namespace
/// URI argument of `xsltGetNsProp` (xsltutils.c:166): `None` delegates to
/// `xmlGetProp` (the name-only [`name_only_attr`] match, bindings ignored),
/// `Some(uri)` uses the two-branch [`cns_prop`] match. A missing attribute is
/// `Ok(None)`; the C's other NULL guards (`inst->type != XML_ELEMENT_NODE`)
/// are covered by both helpers.
pub fn eval_attr_value_template<F, L>(
    doc: &Document,
    inst: NodeId,
    name: &str,
    ns: Option<&str>,
    eval: &F,
    on_log: &L,
) -> Result<Option<String>, Error>
where
    F: Fn(&str) -> Result<Option<String>, Error>,
    L: Fn(&str),
{
    let raw = match ns {
        None => crate::compile::name_only_attr(doc, inst, name),
        Some(uri) => crate::compile::cns_prop(doc, inst, name, uri),
    };
    let Some(raw) = raw else {
        return Ok(None);
    };
    // `on_log` is the C's `xsltTransformError(ctxt, NULL, inst, …)`
    // for the two unpaired-brace arms (:319/:365); the caller passes the
    // instruction the C names in its context line.
    eval_template(raw, eval, on_log)
}

/// `xsltCompileAttr` (attrvt.c:177) — precompile one attribute of a literal
/// result element. Returns `Ok(None)` when the attribute carries no template
/// (no value, or no `{`/`}` at all, attrvt.c:197-198), `Ok(Some(avt))` when it
/// does, and `Err` on an unmatched `{` (attrvt.c:266-271) or an expression that
/// will not compile (:282-289) — both are `style->errors++` → the load fails.
///
/// An unmatched `}` is NOT an error (:321-324): the scan stops, the trailing
/// flush is skipped and whatever segments were already pushed stay.
/// `owner_url` is the URL of the DOCUMENT the attribute lives
/// in when it came from an `xsl:include`: the AVT pair's context line names
/// `node->doc->URL` (xsltutils.c:695-696), and the merged arena gives every
/// node the principal's document. `None` = the declaring style's own document.
pub fn compile(
    doc: &Document,
    attr: NodeId,
    owner_url: Option<&str>,
) -> Result<Option<Avt>, Error> {
    let node = doc.get(attr);
    // :186-195 — the value must be a single text node; our tree stores the
    // value directly on the attribute (no child nodes).
    let Some(raw) = node.value.as_deref() else {
        return Ok(None);
    };
    if !raw.contains('{') && !raw.contains('}') {
        return Ok(None);
    }

    let bytes = raw.as_bytes();
    let len = bytes.len();
    let mut cur = 0usize;
    // C's `str` — the start of the not-yet-emitted literal run.
    let mut base = 0usize;
    // C's `ret` — the accumulated literal chunk, NULL when empty.
    let mut ret: Option<String> = None;
    let mut segments: Vec<Segment> = Vec::new();
    let mut strstart = false;
    let mut lastavt = false;
    let mut stopped = false;

    while cur < len {
        match bytes[cur] {
            b'{' => {
                if bytes.get(cur + 1) == Some(&b'{') {
                    // :229-235 — escaped '{': emit the first brace literally.
                    cur += 1;
                    ret = accum(ret, &raw[base..cur]);
                    cur += 1;
                    base = cur;
                    continue;
                }
                if bytes.get(cur + 1) == Some(&b'}') {
                    // :236-241 — `{}` is an EMPTY template: the text before it
                    // is emitted and nothing is compiled.
                    ret = accum(ret, &raw[base..cur]);
                    cur += 2;
                    base = cur;
                    continue;
                }
                if ret.is_some() || cur > base {
                    // :242-252 — flush the literal run before the expression.
                    ret = accum(ret, &raw[base..cur]);
                    base = cur;
                    if segments.is_empty() {
                        strstart = true;
                    }
                    segments.push(Segment::Text(ret.take().unwrap_or_default()));
                    lastavt = false;
                }
                cur += 1;
                // :255-265 — scan to the closing brace, skipping quoted
                // literals so a `{` inside `'…'` does not end the expression
                // (bug539741).
                while cur < len && bytes[cur] != b'}' {
                    if bytes[cur] == b'\'' || bytes[cur] == b'"' {
                        let delim = bytes[cur];
                        cur += 1;
                        while cur < len && bytes[cur] != delim {
                            cur += 1;
                        }
                        if cur < len {
                            cur += 1;
                        }
                    } else {
                        cur += 1;
                    }
                }
                if cur >= len {
                    // :266-272 — unmatched '{' is FATAL.
                    let owner = doc.parent(attr).unwrap_or(attr);
                    let line = crate::runtime::diag_at_inst(
                        doc,
                        owner_url,
                        owner,
                        format!("Attribute '{}': The AVT has an unmatched '{{'.", node.name),
                    );
                    return Err(Error::Stylesheet(
                        crate::compile::compile_diag_lines(&[line]).join("\n"),
                    ));
                }
                base += 1;
                let expr = &raw[base..cur];
                // attrvt.c:282 compiles through xmlXPathCtxtCompile → the XPATH_STREAMING gate
                // applies. libxslt raises libxml2's `XPath error :` block FIRST and THEN the
                // xsltTransformError pair, whose node is `attr->parent` — the literal result
                // ELEMENT, not the attribute (attrvt.c:283-284: `line 3 element a`).
                let compiled = crate::streampat::compile_located(expr).map_err(|le| {
                    let owner = doc.parent(attr).unwrap_or(attr);
                    let name = node.name.clone();
                    Error::Stylesheet(crate::compile::engine_xpath_error(
                        doc,
                        owner_url,
                        owner,
                        expr,
                        &le,
                        &format!(
                            "Attribute '{name}': Failed to compile the expression '{expr}' in the AVT."
                        ),
                    ))
                })?;
                if segments.is_empty() {
                    strstart = false;
                }
                if lastavt {
                    // :292-299 — the NULL placeholder between two expressions.
                    segments.push(Segment::Text(String::new()));
                }
                // The expression's compiled-op depth, computed once at engine
                // start so the runtime hands it to eval_with_depth instead of
                // walking the AST per eval.
                let depth = compiled_op_depth(&compiled);
                segments.push(Segment::Expr(compiled, depth));
                lastavt = true;
                cur += 1;
                base = cur;
            }
            b'}' => {
                cur += 1;
                if bytes.get(cur) == Some(&b'}') {
                    // :315-319 — escaped '}': emit the first brace literally.
                    ret = accum(ret, &raw[base..cur]);
                    cur += 1;
                    base = cur;
                } else {
                    // :321-325 — unmatched '}': a MESSAGE only (no
                    // `style->errors++`), and `goto error` skips the flush
                    // below, so the pending literal run is dropped.
                    stopped = true;
                    break;
                }
            }
            _ => cur += 1,
        }
    }

    if !stopped && (ret.is_some() || cur > base) {
        // :329-338 — the trailing literal run.
        if segments.is_empty() {
            strstart = true;
        }
        segments.push(Segment::Text(concat(ret.take(), &raw[base..cur])));
    }

    Ok(Some(Avt {
        segments,
        strstart,
        stray_brace: stopped,
    }))
}

/// Whether an element's own namespace binding carries one of the stylesheet's
/// extension-prefix TOKENS (xslt.c:5022-5023: `cur->ns != NULL` plus
/// `xsltCheckExtPrefix`). Such elements take the extension precompute branch
/// and their attributes are NEVER AVT-compiled (probed: an extension element
/// keeps its attribute value verbatim).
///
/// The token is the element's bound PREFIX, and an UNPREFIXED element
/// compares against the literal "#default" (extensions.c:1224-1225 — libxml2
/// stores the default-ns declaration with prefix NULL, our tree with ""). The runtime side
/// (`TransformContext::is_extension_element`) maps it the same way. Probed: an unprefixed element
/// in a
/// shadowed default ns IS an extension element, and general/bug-100
/// (`extension-element-prefixes="#default"` + `<test/>`) depends on it.
pub(crate) fn is_extension_element(doc: &Document, node: NodeId, ext_prefixes: &[String]) -> bool {
    let ns = match doc.get(node).ns {
        Some(ns) => ns,
        None => return false,
    };
    let prefix = doc.get(ns).name.clone();
    let token = if prefix.is_empty() {
        "#default"
    } else {
        prefix.as_str()
    };
    ext_prefixes.iter().any(|t| t == token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_that_are_templates() {
        assert!(is_template("a{b}"));
        assert!(!is_template("a}}b"));
        let _mode = safexslt_xpath::mode::Mode::Fixed.enter();
        assert!(is_template("a}}b"));
        assert!(!is_template("ab"));
    }
    use crate::parse::XSLT_PARSE_OPTIONS;
    use crate::parse::parser::parse_at;
    use crate::tree::NodeKind;

    fn attr_of(src: &str, elem: usize, attr: usize) -> (Document, NodeId) {
        let doc = parse_at(src.as_bytes(), Some("test.xml"), XSLT_PARSE_OPTIONS).expect("parse");
        let elems: Vec<NodeId> = doc
            .children(doc.root())
            .iter()
            .copied()
            .filter(|&n| doc.get(n).kind == NodeKind::Element)
            .collect();
        let e = elems[elem];
        let attrs = doc.attributes(e).to_vec();
        (doc, attrs[attr])
    }

    fn text_segments(avt: &Avt) -> Vec<String> {
        avt.segments
            .iter()
            .map(|s| match s {
                Segment::Text(t) => t.clone(),
                Segment::Expr(..) => "<expr>".to_string(),
            })
            .collect()
    }

    #[test]
    fn no_braces_is_not_a_template() {
        let (doc, attr) = attr_of(r#"<a x="plain"/>"#, 0, 0);
        assert!(compile(&doc, attr, None).unwrap().is_none());
    }

    #[test]
    fn empty_value_is_not_a_template() {
        let (doc, attr) = attr_of(r#"<a x=""/>"#, 0, 0);
        assert!(compile(&doc, attr, None).unwrap().is_none());
    }

    #[test]
    fn plain_text_becomes_one_segment() {
        // No braces at all → None; a brace forces at least one segment.
        let (doc, attr) = attr_of(r#"<a x="{a}"/>"#, 0, 0);
        let avt = compile(&doc, attr, None).unwrap().unwrap();
        assert!(!avt.strstart);
        assert_eq!(text_segments(&avt), vec!["<expr>"]);
    }

    #[test]
    fn leading_and_trailing_text() {
        let (doc, attr) = attr_of(r#"<a x="pre{a}post"/>"#, 0, 0);
        let avt = compile(&doc, attr, None).unwrap().unwrap();
        assert!(avt.strstart);
        assert_eq!(text_segments(&avt), vec!["pre", "<expr>", "post"]);
    }

    #[test]
    fn two_adjacent_expressions_get_a_placeholder() {
        let (doc, attr) = attr_of(r#"<a x="{$a}{$a}"/>"#, 0, 0);
        let avt = compile(&doc, attr, None).unwrap().unwrap();
        assert_eq!(text_segments(&avt), vec!["<expr>", "", "<expr>"]);
    }

    #[test]
    fn escaped_braces_are_literal() {
        // probe p1: "{{escaped curly brackets}}" → "{escaped curly brackets}"
        let (doc, attr) = attr_of(r#"<a x="{{escaped curly brackets}}"/>"#, 0, 0);
        let avt = compile(&doc, attr, None).unwrap().unwrap();
        assert_eq!(text_segments(&avt), vec!["{escaped curly brackets}"]);
        // probe p2-b126-c/d/e: the asymmetric escape forms.
        for (src, expect) in [
            (r"{{$a", vec!["{$a"]),
            (r"$a}}", vec!["$a}"]),
            (r"{{$a}}", vec!["{$a}"]),
            (r"{{{a}}}", vec!["{", "<expr>", "}"]),
        ] {
            let (doc, attr) = attr_of(&format!(r#"<a x="{src}"/>"#), 0, 0);
            let avt = compile(&doc, attr, None).unwrap().unwrap();
            assert_eq!(text_segments(&avt), expect, "source {src}");
        }
    }

    #[test]
    fn empty_template_keeps_no_segment() {
        // probe p5: `<a x="{}"/>` → zero segments (xmlStrncat(NULL, "", 0)).
        let (doc, attr) = attr_of(r#"<a x="{}"/>"#, 0, 0);
        let avt = compile(&doc, attr, None).unwrap().unwrap();
        assert!(avt.segments.is_empty());
        // probe p5b: `a{}b` → the text on both sides coalesces into one chunk.
        let (doc, attr) = attr_of(r#"<a x="a{}b"/>"#, 0, 0);
        let avt = compile(&doc, attr, None).unwrap().unwrap();
        assert_eq!(text_segments(&avt), vec!["ab"]);
    }

    #[test]
    fn unmatched_brace_is_fatal() {
        let (doc, attr) = attr_of(r#"<a x="{a"/>"#, 0, 0);
        let err = compile(&doc, attr, None).unwrap_err();
        assert!(
            matches!(&err, Error::Stylesheet(m) if m.contains("unmatched '{'")),
            "{err}"
        );
    }

    #[test]
    fn unmatched_brace_is_not_an_error_but_stops_the_scan() {
        // probe p4/p4b: `}` alone compiles (no style->errors++) with zero
        // segments → the evaluation fails at runtime.
        let (doc, attr) = attr_of(r#"<a x="}"/>"#, 0, 0);
        let avt = compile(&doc, attr, None).unwrap().unwrap();
        assert!(avt.segments.is_empty());
        // probe r2: `{…}y}z` keeps ONLY the expression — the pending literal
        // run is dropped by the `goto error`.
        let (doc, attr) = attr_of(r#"<a x="{'v'}y}z"/>"#, 0, 0);
        let avt = compile(&doc, attr, None).unwrap().unwrap();
        assert_eq!(text_segments(&avt), vec!["<expr>"]);
        // text before the stray brace is kept when it was already flushed.
        let (doc, attr) = attr_of(r#"<a x="p{a}q}z"/>"#, 0, 0);
        let avt = compile(&doc, attr, None).unwrap().unwrap();
        assert_eq!(text_segments(&avt), vec!["p", "<expr>"]);
    }

    #[test]
    fn quoted_braces_do_not_end_the_expression() {
        // probe p6b: `pre{'a}b'}/` → "pre" + expr + "/".
        let (doc, attr) = attr_of(r#"<a x="pre{'a}b'}/"/>"#, 0, 0);
        let avt = compile(&doc, attr, None).unwrap().unwrap();
        assert_eq!(text_segments(&avt), vec!["pre", "<expr>", "/"]);
        // probe p20: a brace inside a quoted literal is part of the expression.
        let (doc, attr) = attr_of(r#"<a x="{concat('{','}')}"/>"#, 0, 0);
        let avt = compile(&doc, attr, None).unwrap().unwrap();
        assert_eq!(text_segments(&avt), vec!["<expr>"]);
    }

    #[test]
    fn extension_prefix_elements_are_recognised() {
        // xslt.c:5022-5023 — `cur->ns != NULL` plus the token match. Our tree
        // keeps the prefix on the binding node.
        let doc = parse_at(
            br#"<a xmlns:d="urn:d"><d:b/></a>"#,
            Some("test.xml"),
            XSLT_PARSE_OPTIONS,
        )
        .expect("parse");
        let a = doc.first_child(doc.root()).unwrap();
        let b = doc.first_child(a).unwrap();
        // A prefix-bound element matches its token.
        assert!(is_extension_element(&doc, b, &["d".to_string()]));
        assert!(!is_extension_element(&doc, b, &["e".to_string()]));
        // An unprefixed element with NO binding has no ns at all → never an
        // extension element, whatever the tokens are.
        assert!(!is_extension_element(&doc, a, &["".to_string()]));
        assert!(!is_extension_element(&doc, a, &["#default".to_string()]));
        assert!(!is_extension_element(&doc, a, &["d".to_string()]));
    }

    #[test]
    fn default_namespace_token_marks_an_unprefixed_element() {
        // extensions.c:1224-1225 — an element bound by the DEFAULT
        // namespace compares against the literal "#default" (libxml2 stores that
        // declaration's prefix as NULL). general/bug-100 is exactly this shape.
        let doc = parse_at(
            br#"<r xmlns="urn:d"><t/></r>"#,
            Some("test.xml"),
            XSLT_PARSE_OPTIONS,
        )
        .expect("parse");
        let r = doc.first_child(doc.root()).unwrap();
        let t = doc.first_child(r).unwrap();
        assert!(is_extension_element(&doc, t, &["#default".to_string()]));
        assert!(!is_extension_element(&doc, t, &["".to_string()]));
        // The binding's URI is NOT a token — detection is prefix/token-based,
        // not URI-based (probe F2: "#default" does not match a prefix-bound
        // element on the same URI).
        assert!(!is_extension_element(&doc, t, &["urn:d".to_string()]));
    }

    #[test]
    fn bad_expression_is_fatal() {
        let (doc, attr) = attr_of(r#"<a x="{1 +}"/>"#, 0, 0);
        let err = compile(&doc, attr, None).unwrap_err();
        assert!(matches!(err, Error::Stylesheet(_)), "{err}");
    }

    #[test]
    fn the_two_accumulators_follow_xmlstrcat() {
        // `xsltEvalAVT` uses `xmlStrcat` for BOTH arms but they
        // differ: the text arm is `ret = xmlStrcat(ret, segment)`, whose
        // `len == 0` guard (xmlstring.c:427-428) returns `cur` UNCHANGED, so an
        // empty chunk never starts a NULL accumulator; the expression arm assigns
        // `ret = tmp` directly when `ret` is NULL, so an expression that converts
        // to "" DOES start one. [`accum`] is the first, [`concat`] the second.
        assert_eq!(accum(None, ""), None, "an empty chunk is a no-op on NULL");
        assert_eq!(accum(None, "a").as_deref(), Some("a"));
        assert_eq!(accum(Some("a".to_string()), "").as_deref(), Some("a"));
        assert_eq!(accum(Some("a".to_string()), "b").as_deref(), Some("ab"));
        assert_eq!(
            concat(None, "").to_string(),
            "",
            "the expr arm still starts it"
        );
        assert_eq!(concat(Some("a".to_string()), "").to_string(), "a");
        // The probe p5 shape: `a{}b` coalesces into ONE non-empty text chunk, so
        // the accumulator starts even though the `{}` itself contributed nothing.
        let (doc, attr) = attr_of(r#"<a x="a{}b"/>"#, 0, 0);
        let avt = compile(&doc, attr, None).unwrap().unwrap();
        assert_eq!(text_segments(&avt), vec!["ab"]);
    }

    // ------------------------------------------------------------------
    // The RUNTIME scan (`xsltAttrTemplateValueProcessNode`). The stub evaluator marks every
    // expression, which pins the SEGMENTATION exactly; the brace rules are the oracle probes of our
    // probes.
    // ------------------------------------------------------------------

    fn mark(e: &str) -> Result<Option<String>, Error> {
        Ok(Some(format!("<{e}>")))
    }

    /// The no-log form. The segmentation tests below only pin
    /// what the scan RETURNS; the two brace arms' LOGGING is pinned by
    /// [`logs_for`] and by the runtime tests in `runtime.rs` (the FILE is the
    /// pin, the rule).
    fn nolog(_msg: &str) {}

    fn ev<F: Fn(&str) -> Result<Option<String>, Error>>(
        raw: &str,
        eval: &F,
    ) -> Result<Option<String>, Error> {
        eval_template(raw, eval, &nolog)
    }

    /// Runs the scan with a COLLECTING logger and hands back what it returned
    /// plus every message it logged, in order.
    fn logs_for<F: Fn(&str) -> Result<Option<String>, Error>>(
        raw: &str,
        eval: &F,
    ) -> (Option<String>, Vec<String>) {
        let seen = std::cell::RefCell::new(Vec::new());
        let out = eval_template(raw, eval, &|msg: &str| {
            seen.borrow_mut().push(msg.to_string());
        })
        .unwrap();
        (out, seen.into_inner())
    }

    #[test]
    fn runtime_scan_is_the_identity_for_a_brace_free_value() {
        assert_eq!(ev("plain", &mark).unwrap().as_deref(), Some("plain"));
        // :291-292 — an empty value is a non-NULL empty string.
        assert_eq!(ev("", &mark).unwrap().as_deref(), Some(""));
    }

    #[test]
    fn runtime_scan_substitutes_each_expression() {
        assert_eq!(ev("{a}", &mark).unwrap().as_deref(), Some("<a>"));
        assert_eq!(ev("p{a}q", &mark).unwrap().as_deref(), Some("p<a>q"));
        assert_eq!(ev("{a}{b}", &mark).unwrap().as_deref(), Some("<a><b>"));
        // probe a10: literal text on both sides.
        assert_eq!(
            ev("p{1}q.xml", &mark).unwrap().as_deref(),
            Some("p<1>q.xml")
        );
        // probe a21: two adjacent expressions.
        assert_eq!(ev("{1}{2}", &mark).unwrap().as_deref(), Some("<1><2>"));
    }

    #[test]
    fn runtime_scan_escaped_braces_are_literal() {
        // probe a8/b10: `{{x}}` → the literal "{x}".
        assert_eq!(ev("{{x}}", &mark).unwrap().as_deref(), Some("{x}"));
        assert_eq!(ev("{{}}", &mark).unwrap().as_deref(), Some("{}"));
        // probe a22's prefix form: an escaped brace does not start an expression.
        assert_eq!(ev("{{$a}}", &mark).unwrap().as_deref(), Some("{$a}"));
    }

    #[test]
    fn runtime_scan_an_unmatched_open_brace_logs_and_returns() {
        // templates.c:318-323 is a LOG-ONLY raiser,
        // NOT fatal: `xsltTransformError` raises the state OK->ERROR only
        // (xsltutils.c:770-772) and the `goto exit` (:322) lands on the cleanup
        // label (:375-379), a plain `return` of what was accumulated. The old
        // test asserted an `Err` here — that was the trap ("an immediate Err
        // is observationally exact"); probe6 U2/U5/U8 show the judge writes the
        // later file where our unwind wrote NOTHING.
        //
        // :321 appends the rest of the value FROM the '{' before leaving.
        let (out, logs) = logs_for("{x", &mark);
        assert_eq!(out.as_deref(), Some("{x"));
        assert_eq!(
            logs,
            vec!["xsltAttrTemplateValueProcessNode: unmatched '{'".to_string()]
        );
    }

    #[test]
    fn runtime_scan_an_unmatched_close_brace_logs_and_carries_on() {
        // templates.c:364-367 is the SAME class but a CARRY-ON, not
        // a return (the rule: the scan's CARRY label cannot tell them apart).
        // The loop continues with `cur` past the '}', so the trailing literal
        // run (:371-373) appends everything from `str` — the brace INCLUDED.
        // probe6 U1 `href="{1}y}"` yields the file "1y}" on the judge.
        let (out, logs) = logs_for("{1}y}z", &mark);
        assert_eq!(out.as_deref(), Some("<1>y}z"));
        assert_eq!(
            logs,
            vec!["xsltAttrTemplateValueProcessNode: unmatched '}'".to_string()]
        );
        // A lone '}' is the same arm: the whole value is the trailing run.
        let (out, logs) = logs_for("}", &mark);
        assert_eq!(out.as_deref(), Some("}"));
        assert_eq!(
            logs,
            vec!["xsltAttrTemplateValueProcessNode: unmatched '}'".to_string()]
        );
    }

    #[test]
    fn runtime_scan_keeps_a_brace_inside_a_quoted_literal() {
        // probe a11: `concat('{',1)` stays one expression.
        assert_eq!(
            ev("{concat('{',1)}", &mark).unwrap().as_deref(),
            Some("<concat('{',1)>")
        );
    }

    #[test]
    fn runtime_scan_empty_expression_still_runs_the_evaluator() {
        // probe a5/a20: `{}` and `{ }` compile an EMPTY expression, which
        // fails — the evaluator is still called (the C compiles "" and the
        // compile fails → the expression yields nothing).
        let err = ev("{}", &|e: &str| {
            Err(Error::Runtime(format!("empty expression {e:?}")))
        })
        .unwrap_err();
        assert!(matches!(&err, Error::Runtime(_)), "{err}");
    }

    #[test]
    fn runtime_scan_expression_result_replaces_a_null_accumulator() {
        // probe b3: an expression that yields "" turns the NULL accumulator
        // into a non-NULL empty string (xmlStrcat has no empty guard).
        assert_eq!(
            ev("{e}", &|_e: &str| Ok(Some(String::new())))
                .unwrap()
                .as_deref(),
            Some("")
        );
        // probe b1: the trailing literal is then appended to it.
        assert_eq!(
            ev("{e}x", &|_e: &str| Ok(Some(String::new())))
                .unwrap()
                .as_deref(),
            Some("x")
        );
    }

    #[test]
    fn runtime_scan_failed_expression_skips_the_chunk() {
        // templates.c:350-353: a NULL expression result
        // (STOPPED noted by the caller) leaves the accumulator UNCHANGED.
        assert_eq!(ev("{e}", &|_e: &str| Ok(None)).unwrap(), None);
        // Literal runs around the skipped chunk still land (accum's rules):
        assert_eq!(
            ev("p{e}q", &|_e: &str| Ok(None)).unwrap().as_deref(),
            Some("pq")
        );
        // A leading literal starts the accumulator even though the chunk
        // was skipped — `href="x{1+}y"` yields "xy" in libxslt, not NULL.
        assert_eq!(
            ev("p{e}", &|_e: &str| Ok(None)).unwrap().as_deref(),
            Some("p")
        );
    }

    #[test]
    fn runtime_scan_reads_the_attribute_by_namespace() {
        let doc = parse_at(
            br#"<a xmlns:d="urn:d" d:href="{v}"/>"#,
            Some("test.xml"),
            XSLT_PARSE_OPTIONS,
        )
        .expect("parse");
        let a = doc.first_child(doc.root()).unwrap();
        // name-only (ns = None): a prefix-bound @href still matches by name.
        assert_eq!(
            eval_attr_value_template(&doc, a, "href", None, &mark, &nolog)
                .unwrap()
                .as_deref(),
            Some("<v>")
        );
        // With a ns argument: the 2-branch match (binding href == namespace).
        assert_eq!(
            eval_attr_value_template(&doc, a, "href", Some("urn:d"), &mark, &nolog)
                .unwrap()
                .as_deref(),
            Some("<v>")
        );
        assert_eq!(
            eval_attr_value_template(&doc, a, "href", Some("urn:other"), &mark, &nolog).unwrap(),
            None
        );
        // A missing attribute is None — the caller's "not found" path.
        assert_eq!(
            eval_attr_value_template(&doc, a, "nope", None, &mark, &nolog).unwrap(),
            None
        );
    }
}
