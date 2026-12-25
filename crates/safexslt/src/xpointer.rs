//! XPointer fragments — the part after `#` in a `document()` URI.
//!
//! libxslt hands the fragment to libxml2's `xmlXPtrEval` from a FRESH XPath context over the loaded
//! document (`xptrctxt = xmlXPathNewContext(doc)`, functions.c:154-185). That context has NO
//! namespaces, NO variables and NO libxslt functions — only libxml2's core XPath ones — so a
//! prefixed name inside the expression is an undefined-prefix error while `count()` / `string()` /
//! `position()` work. [`crate::runtime`]'s `eval_xpointer` mirrors that with an `Evaluator` over
//! the loaded tree, `vars`/`funcs` unset and an empty prefix map — which the `xmlns()` scheme
//! (:1048-1079) then grows one registration at a time (`xmlXPathRegisterNs`, :1075) for the LATER
//! parts of the cascade.
//!
//! GROUND TRUTH: `third_party/libxml2/xpointer.c` is libxml2 **2.16** (only the
//! trimmed 673-line file), but the oracle bundles **2.11.9** whose `xpointer.c`
//! is 2974 lines. The 2.11.9 source is in `third_party/release-src/libxml2-2.11.9/xpointer.c`
//! and every line reference below is to THAT file.
//!
//! WHAT IS IMPLEMENTED: the entry point, the FullXPtr cascade, the `xpointer()` / `xpath1()` scheme
//! (xpointer-2.11.9.c:1005-1025 — the body is evaluated as a full XPath expression with the context
//! node set to the DOCUMENT node, proximity 1 and size 1; that is the shape `documents/fragment`
//! uses, `#xpointer(//p[1])`), the BARE NAME, the CHILD SEQUENCE and the `element()` scheme
//! (:1187-1225, :1026-1047, :894-916), the `xmlns()` scheme (:1048-1079, `XPTR_XMLNS_SCHEME`), and
//! the XPATH_STREAMING cascade anomaly: a body that stream-compiles (no `[`/`(`/`@` and no `:`
//! either, since the context's `nsNr` is always 0 here — xpath-2.11.9.c:14037-14106) leaves
//! `comp->stream` set, so a LATER body carrying a predicate is never evaluated and the fragment
//! resolves EMPTY — `#xpointer(//nope)xpointer(//p[1])` → empty, while
//! `#xpointer(//nope)xpointer(/test)` → `<test>`, and
//! `#xmlns(t=urn:t)xpointer(//t:p)xpointer(//p[1])` → the `<p>` (probe11 P2,
//! `tests/cases/3b-pfx`). See [`stream_compileable`].
//!
//! WHAT IS NOT:
//! * the location-set machinery (`range()`, `string-range()`, `start-point()`, `end-point()`,
//!   `here()`, `origin()`, `range-to()`, `xmlXPtrBuildNodeList`) — **the oracle's libxml2 is built
//!   WITHOUT `LIBXML_XPTR_LOCS_ENABLED`**: `xmlXPtrNewContext` (:1321-1340) registers none of them,
//!   so every one of those expressions is an unknown-function error and the fragment resolves to an
//!   EMPTY node-set. There is nothing to port.
//!
//! EVERY failure path lands on an EMPTY node-set, never on a transform error:
//! `xmlXPtrEval` nulls `res` whenever `ctxt->error != XPATH_EXPRESSION_OK`
//! (:1408-1411) and libxslt then does `if (resObj == NULL) resObj =
//! xmlXPathNewNodeSet(NULL)` (functions.c:186-188). The one `xsltTransformError`
//! in that path ("XPointer does not select a node set", functions.c:174-180)
//! needs a non-NULL `resObj` whose type is NOT `XPATH_NODESET` — unreachable,
//! because `xmlXPtrEval` already rejects every non-node-set (:1372-1379) and
//! location sets are compiled out. So a bad fragment is silently empty.

use safexslt_xpath::eval::{EvalError, Pushed};
use safexslt_xpath::value::NodeRef;

use crate::parse::parser::{is_name_char, is_name_start, is_ncname_char, is_ncname_start};

/// What one `xpointer()` / `xpath1()` body produced.
///
/// The three arms mirror the C's value-stack + error state after
/// `xmlXPathEvalExpr` (xpointer-2.11.9.c:1023): a node-set, a value of another
/// type, or a failed evaluation that left `ctxt->error` set.
#[derive(Clone)]
pub enum Body {
    /// The expression evaluated to a node-set (possibly empty).
    Nodes(Vec<NodeRef>),
    /// The expression evaluated to a number, a string or a boolean —
    /// "improper values … equivalent to a sub-resource error", the stack is
    /// cleaned up and the cascade continues (:1152-1165).
    Other,
    /// The expression failed to compile or evaluate: a HARD stop for the whole
    /// cascade (:1126-1128), because the error is neither OK nor
    /// `XML_XPTR_UNKNOWN_SCHEME`.
    Error,
}

/// One XPointer part's contribution to the cascade
/// (`xmlXPtrEvalFullXPtr`, xpointer-2.11.9.c:1116-1174).
enum Outcome {
    /// A NON-EMPTY node-set — this part wins and the fragment is it
    /// (:1146-1151).
    Win(Vec<NodeRef>),
    /// Nothing usable: an empty node-set, a non-node-set value, or an unknown
    /// scheme. The cascade tries the next part (:1130-1172).
    Continue,
    /// A syntax error — the cascade stops here and the fragment is empty
    /// (:1126-1128).
    Stop,
}

/// One raise libxml2 makes while a fragment is evaluated, as
/// [`crate::runtime`] prints it.
///
/// libxml2's XPointer cascade raises errors through TWO handlers, and the two
/// print differently:
/// * `xmlXPathErr` (2.11.9 xpath.c:704-756) — the `XP_ERROR(...)` sites in
///   xpointer.c. Domain `XML_FROM_XPATH` → the channel `XPath `, the message is a
///   `xmlXPathErrorMessages[code]` entry, and error.c:430-442 appends the
///   `str1` (= `ctxt->base`) line plus `int1` (= `ctxt->cur - ctxt->base`)
///   spaces and a `^` WHEN `int1 < 100 && int1 < strlen(str1)`.
/// * `xmlXPtrErr` (2.11.9 xpointer.c:95-130) — the two sites that carry their OWN
///   message. Domain `XML_FROM_XPOINTER` → error.c:352-353's channel is
///   **`parser `**, and the dump block is `XML_FROM_XPATH`-only (:430), so those
///   two lines are NEVER followed by an expression or a caret.
///
/// Every raise leaves `ctxt->error` non-OK, so `xmlXPtrEval` nulls the result
/// (:1408-1411) and the fragment is EMPTY — the raise is stderr-only.
#[derive(Debug, Clone, PartialEq)]
pub struct XptrRaise {
    /// `XML_FROM_XPATH` (the `XPath ` channel + the dump block) versus
    /// `XML_FROM_XPOINTER` (the `parser ` channel, no dump block).
    pub xpath: bool,
    /// The message body, WITHOUT its trailing newline (error.c:409-417 adds one).
    pub message: String,
    /// `str1` — `ctxt->base` at the raise: the whole FRAGMENT for the sites that
    /// run before a scheme swaps `base` to its body buffer, the BODY for the ones
    /// inside the `element()` / `xmlns()` arms.
    pub base: String,
    /// `int1` — `ctxt->cur - ctxt->base` at the raise.
    pub pos: usize,
    /// A libxml2 DEBUG line printed straight through
    /// `xmlGenericError` (2.11.9 xpath.c:13119-13121, :13147-13148,
    /// :13172-13174, :13182-13184). Those four sites do NOT go through
    /// `xmlXPathErr`, so there is no `XPath ` / `parser ` channel and no
    /// `str1`/`int1` dump block: the line IS the message.
    pub bare: bool,
}

impl XptrRaise {
    /// `XP_ERROR(XPATH_EXPR_ERROR)` (xpointer-2.11.9.c:965, :1042, :1262, :1274).
    fn expr_error(base: &str, pos: usize) -> Self {
        Self {
            xpath: true,
            message: "Invalid expression".to_string(),
            base: base.to_string(),
            pos,
            bare: false,
        }
    }

    /// The COMPILE block of a body our XPath parser rejects: the
    /// SAME `xmlXPathErr` shape as [`Self::expr_error`] (`xpath: true`, the
    /// `str1`/`int1` dump block), but the message is the caller's table entry
    /// rather than always "Invalid expression", and the offset is the parser's
    /// own raise offset.
    ///
    /// Built HERE, in the module that owns the raise shapes, so the compile
    /// block travels through the cascade's SINK like every other raise instead
    /// of being printed on the spot — see [`compile_raise`].
    fn compile_error(message: &str, base: &str, pos: usize) -> Self {
        Self {
            xpath: true,
            message: message.to_string(),
            base: base.to_string(),
            pos,
            bare: false,
        }
    }

    /// A raise from INSIDE the body's evaluation
    /// (`xmlXPathCompOpEval`, reached through `xmlXPathEvalExpr`,
    /// xpointer-2.11.9.c:1023 → xpath-2.11.9.c:12002-12049). Same handler as the
    /// cascade's own sites, but the OFFSET differs: at EVAL time `ctxt->base` is
    /// the BODY buffer and `ctxt->cur` sits on its NUL — the trailing-character
    /// check (:12035) has already run — so `int1 == strlen(str1)` and
    /// error.c:430-442's `int1 < strlen(str1)` is FALSE. The block is therefore
    /// ALWAYS the bare message line, whatever the body's length: probe1.py e22
    /// (a 101-byte body) and e23 (204 bytes) both answer ONE line.
    fn eval_error(message: impl Into<String>, body: &str) -> Self {
        Self {
            xpath: true,
            message: message.into(),
            base: body.to_string(),
            pos: body.len(),
            bare: false,
        }
    }

    /// One of libxml2's four DEBUG lines, printed by a bare
    /// `xmlGenericError` with NO channel prefix and NO dump block.
    fn debug_line(message: impl Into<String>) -> Self {
        Self {
            xpath: false,
            message: message.into(),
            base: String::new(),
            pos: 0,
            bare: true,
        }
    }

    /// `XP_ERROR(XPTR_SYNTAX_ERROR)` (xpointer-2.11.9.c:1002, :1061, :1070).
    fn syntax_error(base: &str, pos: usize) -> Self {
        Self {
            xpath: true,
            message: "Syntax error".to_string(),
            base: base.to_string(),
            pos,
            bare: false,
        }
    }

    /// An `xmlXPtrErr` raise (:1081-1082, :1194-1195) — `parser ` channel, no
    /// `str1`/`int1` dump (error.c:430 is `XML_FROM_XPATH`-only).
    fn xptr_error(message: impl Into<String>) -> Self {
        Self {
            xpath: false,
            message: message.into(),
            base: String::new(),
            pos: 0,
            bare: false,
        }
    }

    /// The lines [`crate::runtime`] writes to stderr for this raise.
    pub fn lines(&self) -> Vec<String> {
        if self.bare {
            vec![self.message.clone()]
        } else if self.xpath {
            safexslt_xpath::parser::error_block(&self.base, self.pos, &self.message)
        } else {
            vec![format!("parser error : {}", self.message)]
        }
    }
}

/// Write ONE cascade's raises to stderr, bare lines with no file or
/// element prefix. Both roads that evaluate an XPointer share this sink, because
/// in both the XPointer context's `error` handler is NULL and libxml2 falls back
/// to `xmlGenericError` (error.c:649-651):
/// * the `document()` fragment ([`crate::runtime::TransformContext::
///   eval_xpointer`]) — `xmlXPathNewContext` leaves `error` NULL (functions.c:154);
/// * the `<xi:include xpointer="…">` attribute ([`crate::runtime::xptr_over`] via
///   [`crate::xinclude::Ctxt::select`]) — `xmlXPtrNewContext` also leaves it NULL
///   (xinclude-2.11.9.c:1437).
///
/// The raises are stderr-only in themselves: they change the result only through the cascade's own
/// error state, and a LATER successful part resets it (`ctxt->error = XPATH_EXPRESSION_OK` at the
/// top of every part, :1122), so a cascade whose FIRST part raises an `XML_XPTR_UNKNOWN_SCHEME`
/// still goes on to the next part (:1126-1128) and can SUCCEED — printing a line and including the
/// resource anyway. That is why the caller prints BEFORE it looks at the node-set.
pub fn print_raises(raises: &[XptrRaise]) {
    for r in raises {
        if r.bare {
            crate::runtime::emit_log_entry(&r.message);
        } else if r.xpath {
            crate::runtime::emit_xpath_block(&r.base, r.pos, &r.message);
        } else {
            for line in r.lines() {
                crate::stderr::line(format_args!("{line}"));
            }
        }
    }
}

/// The COMPILE block libxml2 prints when a BODY fails to COMPILE.
///
/// `xmlXPtrEvalXPtrPart` (:1005-1025) hands the body to `xmlXPathEvalExpr`
/// (xpath-2.11.9.c:14394-14432), which — when `xmlXPathTryStreamCompile`
/// rejects it, the normal road — runs `xmlXPathCompileExpr` and raises through
/// `xmlXPathErr` (:704-756). So the block is EXACTLY the shape the cascade's own
/// sites produce: the `XPath ` channel plus the `str1`/`int1` dump, with
/// `str1` = the BODY buffer (`ctxt->base` was swapped to it at :1012) and
/// `int1` = the compiler's stop offset.
///
/// WHY IT IS A SINK ENTRY AND NOT AN IMMEDIATE PRINT. Both halves of a cascade share ONE order in
/// libxml2 — every part appends to the same stderr stream as it runs. Printing on the spot here,
/// while the other raises wait for the caller's [`print_raises`], would change that order. A
/// fragment whose FIRST part raises a line that does not stop the
/// cascade (`foo(bar)xpointer(1+)`, an unknown scheme) therefore printed our block BEFORE `parser
/// error : unsupported scheme 'foo'` — the reverse of the judge (all six DIFF on order alone, same
/// rc and same stdout).
///
/// The MESSAGE text comes from [`safexslt_xpath::parser::error_text`] and the
/// offset from the located error, so the block is the SAME one
/// [`crate::runtime::emit_eval_xpath_error`] would have written — [`Self::lines`]
/// renders it through [`safexslt_xpath::parser::error_block`], which is the
/// function that helper calls.
pub fn compile_raise(le: &safexslt_xpath::parser::LocatedError, body: &str) -> XptrRaise {
    XptrRaise::compile_error(safexslt_xpath::parser::error_text(le), body, le.pos)
}

/// The lines libxml2 prints when a BODY's EVALUATION fails.
///
/// `xmlXPtrEvalXPtrPart` (:1005-1025) hands the body to `xmlXPathEvalExpr`
/// (xpath-2.11.9.c:12002-12049), which COMPILES it and then runs
/// `xmlXPathCompOpEval`. A failure inside the RUN raises through
/// `xmlXPathErr` (:704-756) — the very handler the cascade's own nine sites use,
/// so the same `XPath ` channel and the same `str1`/`int1` dump block — except
/// that at EVAL time `ctxt->cur` sits on the body's NUL, so `int1 ==
/// strlen(str1)` and the dump block is off ([`XptrRaise::eval_error`]).
///
/// Four of libxml2's sites do NOT raise at all: they print a bare
/// `xmlGenericError` DEBUG line and set `ctxt->error` themselves
/// (:13119-13123, :13147-13150, :13153-13158, :13172-13176, :13182-13185), so
/// the cascade still stops but NO `XPath error :` line follows. Two of those
/// (:13147-13150, :13153-13158 — "parameter error") are the value-stack shapes
/// our evaluator does not model; the other two are [`EvalError::UndefinedRefPrefix`]
/// and the unknown-function line that PRECEDES `XPATH_UNKNOWN_FUNC_ERROR` (:13189).
///
/// The ARITY and TYPE raises ARE mapped, and they need no stack model: `CHECK_ARITY` / `CHECK_TYPE`
/// / `XP_ERROR0` all go through `xmlXPathErr` (xpathInternals.h:256-266, :275-292), so the line is
/// the fixed message table entry (xpath.c:604-633) and — `int1 == strlen(str1)` at EVAL time —
/// always bare. Measured a01-a15 and `probe2.py` t01-t03, q04/q05.
///
/// The pair of `xmlXPtrEval` TAIL lines (:1372-1407, the
/// `parser ` channel) IS mapped, and it needs the values the failed call left
/// PUSHED, not a count: [`EvalError::StackLeft`] carries them (the xpath crate's
/// [`Pushed`]), and [`tail_lines`] applies the C's two tests. An argument COUNT
/// would answer a WRONG subset — probe1 a05/a08/a13 print tail2 only while
/// a01/a02/a06 print both, with the same count.
///
/// An EMPTY result means "libxml2 prints nothing here": [`EvalError::StackError`]
/// (the XPointer context registers NO functions — module doc above, functions.c:154
/// — so :13197-13199 cannot fire from a fragment), plus the codes no XPointer
/// body can reach (a context with `vars`/`funcs` unset cannot raise
/// [`EvalError::TransformError`], and [`EvalError::ExprError`] is libexslt's
/// `saxon:expression`), plus every raise with NO stack record — a name-test
/// prefix or a syntax error leaves the stack empty, because
/// `xmlXPathNodeCollectAndTest`'s undefined-prefix site (:12010-12015) returns
/// BEFORE the `error:` label that pushes the result set (:12531).
pub fn eval_raise(err: &EvalError, body: &str) -> Vec<XptrRaise> {
    // The TAIL lines come AFTER the raise, and a wrapped raise
    // keeps its own code, so unwrapping first and appending is the C's order.
    if let EvalError::StackLeft(inner) = err {
        let mut raises = eval_raise(&inner.0, body);
        raises.extend(tail_lines(&inner.1));
        return raises;
    }
    match err {
        // :12010-12015 — `xmlXPathNodeCollectAndTest`, the name-test prefix.
        EvalError::UndefinedPrefix(_) => {
            vec![XptrRaise::eval_error("Undefined namespace prefix", body)]
        }
        // :13109-13113 — `XPATH_OP_VARIABLE`, no registered value.
        EvalError::UndefinedVariable(_) => vec![XptrRaise::eval_error("Undefined variable", body)],
        // :13181-13189 — the DEBUG line first, THEN the raise.
        EvalError::UnknownFunction(name) => vec![
            XptrRaise::debug_line(format!("xmlXPathCompOpEval: function {name} not found")),
            XptrRaise::eval_error("Unregistered function", body),
        ],
        // `CHECK_ARITY` (functions.c) / `XP_ERROR0` (:12621,
        // :12761, :13049). Message table xpath.c:617 and :616.
        EvalError::InvalidArity => {
            vec![XptrRaise::eval_error("Invalid number of arguments", body)]
        }
        EvalError::InvalidType => vec![XptrRaise::eval_error("Invalid type", body)],
        // The same two codes raised by libxml2's OWN engine. An
        // XPointer fragment registers NO functions, so only these two are
        // reachable here, and the line is the same either way; the plain twins
        // stay mapped for the fragments that build one by hand.
        EvalError::EngineInvalidArity => {
            vec![XptrRaise::eval_error("Invalid number of arguments", body)]
        }
        EvalError::EngineInvalidType => vec![XptrRaise::eval_error("Invalid type", body)],
        // :13119-13123 / :13172-13176 — a DEBUG line and NOTHING else.
        EvalError::UndefinedRefPrefix(payload) => {
            let (kind, name, prefix) = (&payload.0, &payload.1, &payload.2);
            vec![XptrRaise::debug_line(format!(
                "xmlXPathCompOpEval: {kind} {name} bound to undefined prefix {prefix}"
            ))]
        }
        _ => Vec::new(),
    }
}

/// The two `xmlXPtrEval` TAIL lines (xpointer-2.11.9.c:1372-1407)
/// that a FAILED body leaves behind, both on the `parser ` channel and both with
/// NO dump block (error.c:430's expression/caret block is `XML_FROM_XPATH`-only,
/// so [`XptrRaise::xptr_error`] is the right shape).
///
/// The C runs the cascade and only THEN looks at the value stack, which the
/// cascade returned from at :1126-1128 WITHOUT cleaning. Its two tests over the
/// leftovers — `pushed`, FIRST ARGUMENT DEEPEST, so the LAST element is the top:
///
/// * **tail1** (:1372-1376) fires when `ctxt->value` is non-NULL and NOT a
///   node-set, i.e. the TOP is a [`Pushed::Scalar`]. An EMPTY stack answers
///   NEITHER line: the condition is false AND the `else` branch's `valuePop`
///   (:1381) returns NULL on an empty stack (:2828-2829).
/// * **tail2** (:1403-1406) fires when the drain loop (:1384-1402) counts at
///   least one item. The `else` branch's `valuePop` takes the TOP before the
///   drain runs, so a node-set on top is removed and does not count — that is
///   why `nosuchfn(//a)` and `nosuchfn(//p)` print NEITHER (probe1 b03/b04) —
///   and the drain skips a 1-node set holding the DOCUMENT node (:1394-1396),
///   which is why `last(/)` prints NEITHER (probe2 q03).
///
/// Measured over every TOP-LEVEL shape with no exception: a01-a13 and b01-b04, `probe2.py` q01-q05;
/// the PREDICATE road's six shapes (probe2 p01-p05) are explained by the xpath crate's
/// `Evaluator::note_predicate_stack`, which puts the pushed target set on top.
fn tail_lines(pushed: &[Pushed]) -> Vec<XptrRaise> {
    let top = pushed.last().copied();
    let tail1 = matches!(top, Some(Pushed::Scalar));
    // The `else` branch's valuePop (:1381) eats the top when tail1 does not fire;
    // `saturating_sub` keeps the EMPTY stack (`last` is None) on the empty slice.
    let counted = if tail1 {
        pushed
    } else {
        &pushed[..pushed.len().saturating_sub(1)]
    };
    let mut raises = Vec::new();
    if tail1 {
        raises.push(XptrRaise::xptr_error(
            "xmlXPtrEval: evaluation failed to return a node set",
        ));
    }
    if counted.iter().any(|p| !matches!(p, Pushed::Doc)) {
        raises.push(XptrRaise::xptr_error(
            "xmlXPtrEval: object(s) left on the eval stack",
        ));
    }
    raises
}

/// What the fragment evaluator asks of the tree, beyond evaluating an
/// `xpointer()` body.
///
/// A trait, not three closures, because the bare-name / child-sequence /
/// `element()` forms need the tree's ID table, its document node and its child
/// lists — and [`crate::runtime`] answers all four from one loaded [`Document`].
pub trait Host {
    /// One `xpointer()` / `xpath1()` body, evaluated as a full XPath
    /// expression over the loaded document.
    ///
    /// `sink` collects the raises libxml2 prints for a FAILED
    /// evaluation ([`eval_raise`]). It is the cascade's OWN sink, so the lines
    /// come out in PART order — a cascade of `foo(bar)xpointer(//u:p)` prints the
    /// unsupported-scheme line FIRST and the prefix line SECOND (probe1.py e08),
    /// which a host that printed on its own could not guarantee.
    fn eval_body(&mut self, body: &str, sink: &mut Vec<XptrRaise>) -> Body;
    /// `xmlXPathIdFunction` for a BARE NAME (xpointer-2.11.9.c:1198-1203): the
    /// ELEMENT whose ID equals `name`, or None when no such ID is registered.
    fn id(&mut self, name: &str) -> Option<NodeRef>;
    /// `xmlXPathRoot` (xpath.c:8436) — the DOCUMENT node a ChildSeq starts from
    /// (:1254, :1030).
    fn root(&mut self) -> NodeRef;
    /// `xmlXPtrGetNthChild` (:894-916) over [`Self`]'s tree: the `no`-th
    /// element/document child of `node`, or None.
    fn nth_child(&mut self, node: NodeRef, no: i32) -> Option<NodeRef>;
    /// `xmlXPathRegisterNs` (:1075), called by the `xmlns()` scheme: bind
    /// `prefix` to `uri` in the XPointer context so LATER parts of the cascade
    /// see it. A re-registration overwrites (libxml2's `xmlHashUpdateEntry`).
    /// Nothing is pushed on the value stack — the part contributes no nodes.
    fn register_ns(&mut self, prefix: &str, uri: &str);
}

/// libxml2's `SKIP_BLANKS` (xpath.c): space, tab, CR and LF.
fn skip_blanks(s: &[char], p: &mut usize) {
    while matches!(s.get(*p), Some(' ' | '\t' | '\r' | '\n')) {
        *p += 1;
    }
}

/// `xmlXPathParseName` (xpath.c:8199) → `xmlScanName(ptr, XML_MAX_NAME_LENGTH,
/// 0)` (parser.c:3088): a NameStartChar followed by NameChar\*. With flags 0
/// the scan does NOT stop at ':' (so `#x:pointer` names the part `x:pointer`,
/// an unknown scheme), and a name that does not START with a name-start char
/// yields NULL → `XP_ERROR(XPATH_EXPR_ERROR)`.
///
/// Char-based, not byte-based: every structural character this scanner meets
/// (`(`, `)`, `^`, `/`, `0-9`, the blanks) is ASCII, and the name classes come
/// from [`crate::parse::parser`]'s XML-1.0 (5th ed) ports, so a non-ASCII name
/// is scanned the same way libxml2 scans it byte-wise.
fn parse_name(s: &[char], p: &mut usize) -> Option<String> {
    let c = *s.get(*p)?;
    if !is_name_start(c) {
        return None;
    }
    let start = *p;
    *p += 1;
    while matches!(s.get(*p), Some(ch) if is_name_char(*ch)) {
        *p += 1;
    }
    Some(s[start..*p].iter().collect())
}

/// `xmlXPathParseNCName` (xpath-2.11.9.c:9748) — the `xmlns()` scheme's prefix
/// scanner (xpointer-2.11.9.c:1055). Unlike [`parse_name`] it does NOT stop
/// after a NameStartChar-only scan: ':' is excluded from BOTH the first and the
/// continuation characters (the complex path's `(!qualified) || (c != ':')`
/// clauses), so `xmlns(t:p=…)` yields the prefix `t` and then fails at the '='
/// check. The C's ASCII fast path (accepting a name only when the next char is
/// one of `' ' '>' '/' '[' ']' ':' '@' '*'`) and its complex path always agree
/// on the scanned span, so the char-based scan below is exact — 0xB7 included,
/// because chvalid.h classifies it as an Extender (`xmlIsExtender_ch`).
///
/// The C's huge-name guard (a name over `XML_MAX_NAME_LENGTH` = 50000 bytes is
/// `XP_ERRORNULL`) is NOT ported: a 50 KB fragment URI is unreachable from a
/// stylesheet in practice, and both sides would end at the same EMPTY node-set.
fn parse_ncname(s: &[char], p: &mut usize) -> Option<String> {
    let c = *s.get(*p)?;
    if !is_ncname_start(c) {
        return None;
    }
    let start = *p;
    *p += 1;
    while matches!(s.get(*p), Some(ch) if is_ncname_char(*ch)) {
        *p += 1;
    }
    Some(s[start..*p].iter().collect())
}

/// `StringWithBalancedParens` (xpointer-2.11.9.c:963-1003) — the body of a
/// part, from just after its `(` to the matching `)`. `s[*p]` must be `'('`.
///
/// The caret rule (:989-993): a `^` whose NEXT character is `)`, `(` or `^` is
/// CONSUMED AND DROPPED, and the character after it is written and scanned
/// normally — so `^)` writes a literal `)` WITHOUT closing the part, and `^^`
/// writes one `^`. Any other `^` is written verbatim.
///
/// `None` when the part is unterminated: the loop ran to the end of the
/// fragment with `level != 0`, which is `XPTR_SYNTAX_ERROR` (:999-1003).
fn extract_body(s: &[char], p: &mut usize) -> Option<String> {
    debug_assert!(s.get(*p) == Some(&'('));
    *p += 1;
    let mut level: i32 = 1;
    let mut body = String::new();
    while *p < s.len() {
        let c = s[*p];
        if c == ')' {
            level -= 1;
            if level == 0 {
                *p += 1;
                return Some(body);
            }
        } else if c == '(' {
            level += 1;
        } else if c == '^' && matches!(s.get(*p + 1), Some(')') | Some('(') | Some('^')) {
            // Drop the caret, then write the character it escapes.
            *p += 1;
            body.push(s[*p]);
            *p += 1;
            continue;
        }
        body.push(c);
        *p += 1;
    }
    None
}

/// `xmlXPtrGetNthChild` (xpointer-2.11.9.c:894-916) over a prepared child
/// list: the `no`-th child that COUNTS — an ELEMENT or a DOCUMENT node
/// (:905-907) — or None.
///
/// The loop is ported literally, including its two quirks:
/// * `no == 0` never breaks out of the body (`i` starts at 0 and is only
///   incremented), so the loop exits on `i > no` and returns the child AFTER
///   the first counted one. Unreachable from [`child_seq`], which rejects
///   `indx <= 0` at :901 — but the walk itself keeps the shape.
/// * when the list runs out before `no` counted children are found, `cur` is
///   NULL and the function returns NULL (:909-910).
pub fn get_nth_child(
    kids: &[NodeRef],
    no: i32,
    counted: impl Fn(NodeRef) -> bool,
) -> Option<NodeRef> {
    let mut i: i32 = 0;
    let mut idx = 0usize;
    loop {
        if i > no {
            // The `for` condition failed: `cur` is the node after the last one
            // processed, which may be past the end of the list.
            return kids.get(idx).copied();
        }
        let Some(&cur) = kids.get(idx) else {
            return None; // cur == NULL
        };
        if counted(cur) {
            i += 1;
            if i == no {
                return Some(cur);
            }
        }
        idx += 1; // cur = cur->next
    }
}

/// `xmlXPtrEvalChildSeq` (xpointer-2.11.9.c:1187-1225).
///
/// `name` is None for a ChildSeq that starts from the DOCUMENT node (the
/// caller already pushed `xmlXPathRoot`) and `Some(n)` for a BARE NAME, which
/// is looked up as an ID (:1198-1203: `valuePush(string); xmlXPathIdFunction`).
///
/// `None` back means the fragment ERRORED. That is the CHILDSEQ_START warning (:1191-1195): when
/// the sequence starts from the document node and its first `/` is NOT followed by `1`,
/// `xmlXPtrErr` sets `ctxt->error` (`XML_XPTR_CHILDSEQ_START`, :99-100) — and `xmlXPtrEval` nulls
/// the result at :1408-1411 even though a node WAS selected. Oracle-confirmed: `#/01` selects
/// `<test>` internally but resolves to EMPTY (count 0), while `#/1/01/1` — whose sequence starts
/// with `/1`, so no warning — resolves normally (probe8 C14).
fn child_seq(
    s: &[char],
    p: &mut usize,
    name: Option<String>,
    host: &mut impl Host,
    sink: &mut Vec<XptrRaise>,
) -> Option<Vec<NodeRef>> {
    if name.is_none() && s.get(*p) == Some(&'/') && s.get(*p + 1) != Some(&'1') {
        // :1191-1195 — CHILDSEQ_START, fatal (see above). `xmlXPtrErr` prints
        // its own message on the `parser ` channel; C then keeps walking the
        // `/N` loop, but `xmlXPtrEval` nulls the result anyway (:1408-1411), so
        // the early return selects the same EMPTY node-set.
        sink.push(XptrRaise::xptr_error(
            "warning: ChildSeq not starting by /1",
        ));
        return None;
    }
    let mut nodes: Vec<NodeRef> = match &name {
        Some(n) => host.id(n).into_iter().collect(),
        None => vec![host.root()],
    };
    while s.get(*p) == Some(&'/') {
        *p += 1;
        // :1207-1222 — the digits, with libxml2's INT_MAX overflow guard.
        let mut child: i32 = 0;
        let mut overflow = false;
        while let Some(&c) = s.get(*p) {
            if !c.is_ascii_digit() {
                break;
            }
            let d = i32::try_from(c as u32 - u32::from(b'0')).unwrap_or(0);
            if child > i32::MAX / 10 {
                overflow = true;
            } else {
                child *= 10;
            }
            if child > i32::MAX - d {
                overflow = true;
            } else {
                child += d;
            }
            *p += 1;
        }
        if overflow {
            child = 0;
        }
        // `xmlXPtrGetChildNo` (:894-916): an index <= 0, an empty node-set or a
        // node-set of anything other than ONE node all yield an EMPTY node-set.
        if child <= 0 || nodes.len() != 1 {
            nodes = Vec::new();
            continue;
        }
        nodes = host.nth_child(nodes[0], child).into_iter().collect();
    }
    Some(nodes)
}

/// The `element()` scheme (xpointer-2.11.9.c:1026-1047).
///
/// `buffer[0] == '/'` → `xmlXPathRoot` + a ChildSeq from the document node;
/// otherwise a NAME is parsed and the sequence starts from its ID lookup
/// (:1035-1046 — `element(doc)` is an ID lookup, probe8 D6, and `element(d1/1)`
/// is D8). A body whose first character is not a NameStartChar is
/// `XP_ERROR(XPATH_EXPR_ERROR)`, a HARD stop for the cascade (:1036-1041).
fn eval_element(
    body: &str,
    host: &mut impl Host,
    sink: &mut Vec<XptrRaise>,
    frag: &str,
    after: usize,
) -> Outcome {
    let s: Vec<char> = body.chars().collect();
    let mut p = 0usize;
    if s.first() == Some(&'/') {
        return match child_seq(&s, &mut p, None, host, sink) {
            Some(nodes) if !nodes.is_empty() => Outcome::Win(nodes),
            Some(_) => Outcome::Continue,
            None => Outcome::Stop,
        };
    }
    let name = match parse_name(&s, &mut p) {
        Some(n) => n,
        // :1036-1041 — XPATH_EXPR_ERROR. The arm RESTORES `ctxt->base` /
        // `ctxt->cur` to `oldBase` / `oldCur` BEFORE the raise, so the raise sits
        // on the WHOLE FRAGMENT at the offset just past this part's ')' — NOT on
        // the body buffer. Probe e01 (`#element(1)`, fragment 9 chars, part ends
        // at 9) prints the BARE line: `int1 == strlen(str1)` kills the dump.
        None => {
            sink.push(XptrRaise::expr_error(frag, after));
            return Outcome::Stop;
        }
    };
    match child_seq(&s, &mut p, Some(name), host, sink) {
        Some(nodes) if !nodes.is_empty() => Outcome::Win(nodes),
        Some(_) => Outcome::Continue,
        None => Outcome::Stop,
    }
}

/// The `xmlns()` scheme (xpointer-2.11.9.c:1048-1079, `XPTR_XMLNS_SCHEME`).
///
/// It parses an NCName (:1055 — with NO `SKIP_BLANKS` first, so a leading blank is a syntax error),
/// requires `=` (:1063-1071), skips blanks after it (:1073) and calls
/// `xmlXPathRegisterNs(ctxt->context, prefix, ctxt->cur)` (:1075) — the URI is everything from the
/// cursor to the END of the body, so trailing blanks and text become part of the URI (there is no
/// end-of-body check). NOTHING is pushed on the value stack: the part's only effect is that later
/// parts of the cascade see the prefix — `#xmlns(t=urn:t)xpointer(//t:p)` selects over a namespaced
/// document.
///
/// A malformed body is `XPTR_SYNTAX_ERROR` (:1056-1077) — neither OK nor
/// `XML_XPTR_UNKNOWN_SCHEME` — so the cascade STOPS (:1126-1128) and the next
/// part is never tried (probe8 E6/E7/E8; E7/E9 also fail URI parsing upstream,
/// which is the gap, not this scheme's).
///
/// `xmlXPathRegisterNs` (xpath-2.11.9.c:5093) has NO `xml` special case — it
/// registers the prefix like any other — but `xmlXPathNsLookup` (:5141-5144)
/// answers `xml` with the XML namespace BEFORE consulting the table, exactly
/// like the evaluator's own special case, so an `xmlns(xml=…)` registration is
/// inert and needs no handling here.
fn eval_xmlns(
    body: &str,
    host: &mut impl Host,
    sink: &mut Vec<XptrRaise>,
    frag: &str,
    after: usize,
) -> Outcome {
    let s: Vec<char> = body.chars().collect();
    let mut p = 0usize;
    let prefix = match parse_ncname(&s, &mut p) {
        // :1056-1062 — XPTR_SYNTAX_ERROR, raised after the arm restores
        // `base`/`cur`, so it sits on the FRAGMENT at the part's end.
        Some(pfx) => pfx,
        None => {
            sink.push(XptrRaise::syntax_error(frag, after));
            return Outcome::Stop;
        }
    };
    skip_blanks(&s, &mut p);
    if s.get(p) != Some(&'=') {
        // :1063-1071 — a NUL cursor fails too. Same restore-before-raise, so the
        // offset is the PART'S END, not the '=' position inside the body:
        // `#xmlns(t:p=urn:t)` ends the part at the fragment's end and
        // prints the BARE `Syntax error` line.
        sink.push(XptrRaise::syntax_error(frag, after));
        return Outcome::Stop;
    }
    p += 1; // NEXT (:1072)
    skip_blanks(&s, &mut p);
    // :1075 — the URI runs to the end of the body, blanks and text included.
    let uri: String = s[p..].iter().collect();
    host.register_ns(&prefix, &uri);
    Outcome::Continue // the value stack stays empty
}

/// Whether an ANY_NODE step ([`alt_shape`]) is possible at all: it takes a `.` behind a `//`. Nearly every expression is
/// done with this question.
fn has_any_node_step(body: &str) -> bool {
    body.contains("//") && body.contains('.')
}

/// `xmlXPathTryStreamCompile` (xpath-2.11.9.c:14037-14106): can this `xpointer()`
/// body be compiled to a STREAMABLE pattern? Three gates, in the C's order:
/// * :14050-14051 — a body carrying `[`, `(` or `@` is never stream-compiled.
/// * :14063-14066 — a `:` disqualifies the body UNLESS the context's namespace
///   list is non-empty and the `:` is not the verbose-axis `::`. **In the
///   `document()` path that list is ALWAYS empty**, so a `:` always disqualifies
///   (see below) — no prefixed QName is ever stream-compiled.
/// * :14086-14090 — `xmlPatterncompile` must succeed AND the pattern must come
///   out streamable ([`pattern_compiles`]).
///
/// XPATH_STREAMING is what makes the FullXPtr cascade anomalous: a stream-compilable part REPLACES
/// `ctxt->comp` with a STREAM comp (xpath-2.11.9.c:14402-14407) and `comp->stream` STAYS set, so a
/// LATER part that fails the stream compile has its steps appended to the still-stream-flagged comp
/// — but `xmlXPathRunEval` (:13881-13913) checks `comp->stream` FIRST and re-runs the EARLIER
/// pattern, so the later body is never evaluated. That is the anomaly:
/// `#xpointer(//nope)xpointer(//p[1])` resolves EMPTY.
///
/// **Why `nsNr` is always 0 here** (the oracle-verified correction):
/// libxslt builds the XPointer context with `xmlXPathNewContext(doc)`
/// (functions.c:156), which memsets it (xpath-2.11.9.c:6103) — `namespaces` stays
/// NULL and `nsNr` stays 0. The `xmlns()` scheme registers through
/// `xmlXPathRegisterNs` (:5093-5122), which writes to **`ctxt->nsHash`** and
/// never touches `namespaces`/`nsNr`; `xmlXPathNsLookup` falls back to the hash
/// (:5156), so an XPath EVALUATION sees the registration (probe8 E1/E2) but
/// `xmlXPathTryStreamCompile` builds its array from `namespaces`/`nsNr`
/// (:14070-14083) and sees NOTHING. The C's gate is therefore
/// `(ctxt == NULL) || (ctxt->nsNr == 0) || (tmp[1] == ':')` → NULL for any body
/// with a ':', and the `::` clause is redundant. Probe11 P1-P7 confirmed it:
/// `#xmlns(t=urn:t)xpointer(//t:p)xpointer(//p[1])` resolves to 1 node, not 0.
pub(crate) fn stream_compileable(body: &str) -> bool {
    // `[`, `(` and `@` are :14050-14051, `:` is :14063-14066 (nsNr == 0 always, see above). The others can't stand in a
    // path of names, so the compilation below would refuse them, only later.
    let never = |b| {
        matches!(
            b,
            b'[' | b'('
                | b'@'
                | b':'
                | b'$'
                | b'\''
                | b'"'
                | b'='
                | b'<'
                | b'>'
                | b'!'
                | b'+'
                | b','
        )
    };
    if body.bytes().any(never) {
        return false;
    }
    pattern_compiles(body) // :14086-14090
}

/// pattern-2.11.9.c:161-162 — the two "from" flags `xmlCompilePathPattern`
/// sets on a compiled alternative (:1226-1230) and `xmlPatterncompile` mixes
/// (:2395-2405). They are never both set: the first character decides — but
/// in XPATH mode a NON-`/` alternative gets CUR too (see [`path_from`]).
const PAT_FROM_ROOT: u8 = 1;
const PAT_FROM_CUR: u8 = 2;

/// Whether `xmlPatterncompile` (pattern-2.11.9.c:2340-2433) compiles `body` to a
/// STREAMABLE pattern. For the restricted input that reaches it here — no `[`, `(`,
/// `@` or `:` (gate (b) rejected those) — that is exactly "every `|` alternative
/// is a COMPLETE simple location path AND the root/current kinds do not mix"
/// ([`path_pattern`], the port of `xmlCompilePathPattern`). A number, a string
/// literal, an incomplete path (`foo/`, `//`, `/`) or any trailing character
/// FAILS to compile, so it is not streamable and takes the normal (non-stream) path.
///
/// REACHABLE through `document()`: `xmlParseURI` rejects a LITERAL `|` (uri-2.11.9.c:108-111
/// IS_UNWISE, :852 fails the URI), but `%7C` IS a pchar — ISA_PCT_ENCODED (:173-175) — so
/// `xmlParse3986Fragment` (:266-283) accepts it and unescapes it to a real `|` before
/// `xmlXPtrEval`. percent-unescapes the URI pieces, which is what delivers it. Probed V1-V9 against
/// the oracle.
pub(crate) fn pattern_compiles(body: &str) -> bool {
    // :2352-2415 — the pattern is split at EVERY '|' and each alternative is
    // compiled on its own; a failing alternative kills the whole pattern
    // (:2389-2390 `goto error`). Only then does the mixing rule run: the first
    // alternative carrying a "from" flag sets `type`, and a LATER alternative
    // carrying the OPPOSITE flag makes the pattern non-streamable (:2395-2405).
    //
    // in XPATH mode EVERY compiled alternative carries a flag — `XML_PATTERN_NOTPATTERN` (:71-73)
    // INCLUDES the XPATH bit, so :1228's `|| NOTPATTERN` arm is always true and a non-`/`
    // alternative is CUR too ([`path_from`]). So streamable now means "all alternatives are the
    // same kind": all start `/` (ROOT) or all don't (CUR). Probed: `/a|b|` and `a|/b|` FAIL while
    // `//a|//b|`, `a|b|` and `x|a|b|` compile STREAM.
    //
    // The loop advances `or` past each '|' and then tests `*or != 0` (:2354),
    // so a body ENDING in '|' produces no trailing empty alternative: `foo|`
    // compiles as just `foo` (probe12 V7-V9 — the oracle answers `/test`, ours
    // answered '' while splitting on '|' and rejecting the ""). An EMPTY body
    // never enters the loop at all, so `ret` stays NULL and it is not
    // streamable; `"".split('|')` == [""] fails [`path_pattern`] the same way.
    let alts: Vec<&str> = body.split('|').collect();
    let last = alts.len() - 1;
    let alts: &[&str] = if last > 0 && alts[last].is_empty() {
        &alts[..last]
    } else {
        &alts[..]
    };
    let mut kind = 0u8;
    let mut streamable = true;
    for alt in alts {
        let s: Vec<char> = alt.chars().collect();
        let mut p = 0usize;
        if !path_pattern(&s, &mut p) {
            return false;
        }
        let from = path_from(&s);
        if streamable {
            if kind == 0 {
                kind = from;
            } else if from != 0 && from != kind {
                // The C tests the two flags separately (:2398-2404); since a
                // kind is ROOT *or* CUR and never both, "different and set" is
                // exactly "the opposite flag".
                streamable = false;
            }
        }
    }
    streamable
}

/// :1225-1230 — which "from" flag an alternative carries: a leading `/` is PAT_FROM_ROOT,
/// EVERYTHING ELSE is PAT_FROM_CUR. The :1228 arm is `(CUR == '.') || (ctxt->comp->flags &
/// XML_PATTERN_NOTPATTERN)`, and `XML_PATTERN_NOTPATTERN` (:71-73) is `XPATH | XSSEL | XSFIELD` —
/// in XPATH mode the XPATH bit is ALWAYS set, so the arm is always true. Probed: `/a|b|`, `a|/b|`,
/// `//a|b|` and ` /a|b |` FAIL (mixed kinds) while `//a|//b|` and `a|b|` compile STREAM.
fn path_from(s: &[char]) -> u8 {
    let mut p = 0usize;
    skip_blanks(s, &mut p);
    if s.get(p) == Some(&'/') {
        PAT_FROM_ROOT
    } else {
        PAT_FROM_CUR
    }
}

/// `xmlCompilePathPattern` (pattern-2.11.9.c:1224-1309), restricted to the input
/// that reaches it. True iff the whole body is a complete path — no incomplete
/// expression (`/`, `//`, `foo/`, `.//`) and no trailing characters (:1302-1306).
fn path_pattern(s: &[char], p: &mut usize) -> bool {
    skip_blanks(s, p);
    // :1232-1248 — a leading `//` or `.//` is a descendant continuation.
    if s.get(*p) == Some(&'/') && s.get(*p + 1) == Some(&'/') {
        *p += 2;
    } else if s.get(*p) == Some(&'.') && s.get(*p + 1) == Some(&'/') && s.get(*p + 2) == Some(&'/')
    {
        *p += 3;
        skip_blanks(s, p);
        if s.get(*p).is_none() {
            return false; // :1243-1248 — incomplete `.//`
        }
    }
    // :1260-1272 — a single leading `/` selects the document root.
    if s.get(*p) == Some(&'/') {
        *p += 1;
        skip_blanks(s, p);
        if s.get(*p).is_none() {
            return false; // :1266-1271 — incomplete `/`
        }
    }
    if !step_pattern(s, p) {
        return false;
    }
    skip_blanks(s, p);
    // :1277-1300 — `/` separated steps (`//` descendant, `/` parent). The C has NO blank-skip
    // between the loop and the trailing check (:1302): trailing blanks are consumed only INSIDE a
    // NAME step (:1049-1052), which is why `a/b |` compiles but `*/* |` does not.
    while s.get(*p) == Some(&'/') {
        if s.get(*p + 1) == Some(&'/') {
            *p += 2;
            skip_blanks(s, p);
            if !step_pattern(s, p) {
                return false;
            }
        } else {
            *p += 1;
            skip_blanks(s, p);
            if s.get(*p).is_none() {
                return false; // :1290-1295 — incomplete `/`
            }
            if !step_pattern(s, p) {
                return false;
            }
        }
    }
    s.get(*p).is_none() // :1302-1306 — trailing text is an error
}

/// `xmlCompileStepPattern` (pattern-2.11.9.c:1005-1212), restricted as above: a
/// `.` (self), a `*` (any element) or an NCName. False on a missing name
/// (:1042-1047) or a name followed by `*` (:1194-1200).
///
/// The `::` verbose-axis branch (:1055-1193) and the prefixed-QName branch
/// (:1056-1103, including its "no namespace bound to prefix" error at
/// :1081-1087) are NOT ported: gate (b) of [`stream_compileable`] rejects every
/// body carrying a ':', so `pattern_compiles` never sees one. Porting them would
/// be dead code — the C's own prefix-bound check is unreachable from `document()`.
///
/// the trailing-blank asymmetry (pattern.c:1049-1052): a NAME step skips the blanks that FOLLOW it,
/// but the `.` (:1012-1019) and bare `*` (:1038-1041) steps return WITHOUT one. So `a|b |` compiles
/// (the name step of `b ` eats the blank) but `*/* |` and `a/. |` do NOT (the last step leaves the
/// trailing blank, and :1302-1306 then sees trailing text). Probed.
fn step_pattern(s: &[char], p: &mut usize) -> bool {
    skip_blanks(s, p);
    if s.get(*p) == Some(&'.') {
        *p += 1; // :1012-1019 — self::node(); no trailing-blank skip (see above)
        return true;
    }
    if s.get(*p) == Some(&'@') {
        return false; // :1020-1035 — unreachable (`@` is filtered), mirror the reject
    }
    if parse_ncname(s, p).is_none() {
        if s.get(*p) == Some(&'*') {
            *p += 1; // :1038-1041 — `*` → any element; no trailing-blank skip
            return true;
        }
        return false; // :1042-1047 — Name expected
    }
    // :1049-1052 — a NAME step skips the blanks that follow it.
    if matches!(s.get(*p), Some(' ' | '\t' | '\r' | '\n')) {
        skip_blanks(s, p);
    }
    if s.get(*p) == Some(&':') {
        return false; // :1053-1193 — a verbose axis or a prefixed QName (unreachable)
    }
    if s.get(*p) == Some(&'*') {
        return false; // :1194-1200 — a name followed by `*` is an error
    }
    true // :1201-1203 — a plain element name test
}

/// One compiled pattern step — the restricted subset of pattern.c's `xmlStepOp`
/// that the stream gate lets through. `Root` is `XML_OP_ROOT`, `Ancestor` is
/// `XML_OP_ANCESTOR` (a `//`), `Parent` is `XML_OP_PARENT` (a single `/`),
/// `Elem` is `XML_OP_ELEM` (None = the `.` self step with a NULL value,
/// Some(name) = an element name test) and `All` is `XML_OP_ALL` (a `*`). The
/// attribute, namespace and verbose-axis ops are unreachable: the gate rejects
/// every body carrying `@` or `:`.
#[derive(Debug, PartialEq)]
enum PatOp {
    Root,
    Ancestor,
    Parent,
    Elem(Option<String>),
    All,
}

/// `xmlCompilePathPattern` (pattern.c:1224-1309) + `xmlCompileStepPattern`
/// (:1005-1212) over the restricted subset, recording the compiled step sequence
/// that `xmlStreamCompile` (:1568-1740) consumes. None on any compile error
/// [`path_pattern`] rejects — an incomplete `/`, `.//` or trailing `/`, a
/// missing name, a name followed by `*`, trailing text — so it agrees with
/// [`path_pattern`] on acceptance (pinned by `emit_ops_agrees_with_path_pattern`).
fn emit_ops(s: &[char], p: &mut usize) -> Option<Vec<PatOp>> {
    let mut ops = Vec::new();
    skip_blanks(s, p);
    // :1232-1248 — a leading `//` or `.//` is a descendant continuation.
    if s.get(*p) == Some(&'/') && s.get(*p + 1) == Some(&'/') {
        ops.push(PatOp::Ancestor);
        *p += 2;
    } else if s.get(*p) == Some(&'.') && s.get(*p + 1) == Some(&'/') && s.get(*p + 2) == Some(&'/')
    {
        ops.push(PatOp::Ancestor);
        *p += 3;
        skip_blanks(s, p);
        s.get(*p)?; // :1243-1248 — incomplete `.//`
    }
    // :1260-1272 — a single leading `/` selects the document root.
    if s.get(*p) == Some(&'/') {
        ops.push(PatOp::Root);
        *p += 1;
        skip_blanks(s, p);
        s.get(*p)?; // :1266-1271 — incomplete `/`
    }
    emit_step(s, p, &mut ops)?;
    skip_blanks(s, p);
    // :1277-1300 — `/` separated steps (`//` descendant, `/` parent). The C has
    // no blank-skip between the loop and the trailing check, so a trailing blank
    // survives only when the LAST step was a NAME step (see [`step_pattern`]).
    while s.get(*p) == Some(&'/') {
        if s.get(*p + 1) == Some(&'/') {
            ops.push(PatOp::Ancestor);
            *p += 2;
            skip_blanks(s, p);
            emit_step(s, p, &mut ops)?;
        } else {
            ops.push(PatOp::Parent);
            *p += 1;
            skip_blanks(s, p);
            s.get(*p)?; // :1290-1295 — incomplete `/`
            emit_step(s, p, &mut ops)?;
        }
    }
    if s.get(*p).is_none() {
        Some(ops) // :1302-1306
    } else {
        None
    }
}

/// `xmlCompileStepPattern` (:1005-1212) over the restricted subset, mirroring
/// [`step_pattern`]'s acceptance — including the trailing-blank asymmetry (a
/// NAME step skips the blanks that follow it; `.` and `*` do not).
fn emit_step(s: &[char], p: &mut usize, ops: &mut Vec<PatOp>) -> Option<()> {
    skip_blanks(s, p);
    if s.get(*p) == Some(&'.') {
        *p += 1; // :1012-1019 — self::node(); no trailing-blank skip
        ops.push(PatOp::Elem(None));
        return Some(());
    }
    if s.get(*p) == Some(&'@') {
        return None; // :1020-1035 — unreachable (`@` is filtered by the gate)
    }
    let name = parse_ncname(s, p);
    if name.is_none() {
        if s.get(*p) == Some(&'*') {
            *p += 1; // :1038-1041 — `*`; no trailing-blank skip
            ops.push(PatOp::All);
            return Some(());
        }
        return None; // :1042-1047 — Name expected
    }
    // :1049-1052 — a NAME step skips the blanks that follow it.
    if matches!(s.get(*p), Some(' ' | '\t' | '\r' | '\n')) {
        skip_blanks(s, p);
    }
    if s.get(*p) == Some(&':') {
        return None; // :1053-1193 — unreachable (a verbose axis / prefixed QName)
    }
    if s.get(*p) == Some(&'*') {
        return None; // :1194-1200 — a name followed by `*` is an error
    }
    ops.push(PatOp::Elem(name)); // :1201-1203
    Some(())
}

/// What one `|` alternative of a stream-compiled expression compiles to on the
/// XPATH_STREAMING road — the shape `xmlStreamCompile` (pattern.c:1568-1740)
/// builds for it.
enum AltShape {
    /// The bare `.` alternative: the 0-step stream of the special case
    /// (pattern.c:1579-1590). It contributes the min_depth == 0 prepend.
    BareDot,
    /// The single ANY_NODE step (pattern.c:1631-1666): a `//` continuation with
    /// only `.` steps after it — `//.`, `//./.`, `.//.`. Its stream matches EVERY
    /// node the walk pushes, so the whole expression answers the full preorder
    /// walk (and any same-kind sibling alternative is a subset of it).
    SingleAny,
    /// A MULTI-step ANY branch (`//a//.`, `//a//b//.`): a named step survives
    /// before the ANY_NODE step (pattern.c:1631-1666 — the `//` flag lets the
    /// named step through). The stream road answers the node set the normal road
    /// builds, but in DOCUMENT order, so it takes the `StreamDocOrder` marker.
    MultiAny,
    /// Stream-compiles to something else — an element-only pattern (`//a`,
    /// `//a/.`). The normal road answers the same node set in the same order.
    Other,
    /// The alternative does not stream-compile: a ROOT op after position 0
    /// (pattern.c:1610-1611 — the `///x` shape) or no stream step at all
    /// (:1727-1728). Then `xmlPatternStreamable` is 0 and the whole expression
    /// takes the normal road.
    NotStreamable,
}

/// `xmlStreamCompile` (pattern.c:1568-1740) for one alternative that
/// [`path_pattern`] already accepted: simulate its step flags and count the
/// stream steps it adds, to tell the bare `.`, the single ANY_NODE and the
/// remaining shapes apart.
fn alt_shape(alt: &str) -> AltShape {
    let s: Vec<char> = alt.chars().collect();
    let mut p = 0usize;
    let Some(ops) = emit_ops(&s, &mut p) else {
        return AltShape::NotStreamable;
    };
    // :1579-1590 — the bare `.` is its own 0-step stream (FINAL_IS_ANY_NODE, no
    // steps); the loop below would reject it for adding no step, so test first.
    if ops.len() == 1 && matches!(ops[0], PatOp::Elem(None)) {
        return AltShape::BareDot;
    }
    // :1604-1711 — the step loop. ANCESTOR sets the descendant flag; a step that
    // ADDS a stream step (an element name, `*`) clears it; the ELEM(NULL) self
    // step is skipped unless it is LAST and the flag is set — then it is the
    // ANY_NODE step; ROOT is only legal at position 0.
    let mut desc = false;
    let mut nb_step = 0usize;
    let mut any_node = false;
    for (i, op) in ops.iter().enumerate() {
        match op {
            PatOp::Root => {
                if i != 0 {
                    return AltShape::NotStreamable; // :1610-1611
                }
            }
            PatOp::Ancestor => desc = true, // :1700-1710
            PatOp::Parent => {}             // :1698-1699 — a no-op, the flag survives
            PatOp::Elem(None) => {
                if i == ops.len() - 1 && desc {
                    any_node = true; // :1641-1666
                    nb_step += 1;
                    desc = false;
                }
                // else :1668-1671 — skip; a non-final self step adds nothing and
                // leaves the descendant flag set (so `//./.` still reaches ANY).
            }
            PatOp::Elem(Some(_)) | PatOp::All => {
                nb_step += 1; // :1674-1680 / :1690-1697
                desc = false;
            }
        }
    }
    // :1727-1728 — a stream with no step at all fails to compile.
    if nb_step == 0 {
        return AltShape::NotStreamable;
    }
    if any_node && nb_step == 1 {
        AltShape::SingleAny
    } else if any_node {
        // :1631-1666 — a named step survived before the ANY_NODE step.
        AltShape::MultiAny
    } else {
        AltShape::Other
    }
}

/// Whether `body` takes the XPATH_STREAMING road to a FULL preorder walk — the
/// `//.`-shaped divergence family. It answers `Some((from_root, prepend))` when
/// every alternative stream-compiles, the kinds do not mix, and at least one
/// alternative is the single ANY_NODE step (`//.`, `//./.`, `.//.`): the judge
/// then evaluates the whole expression with `xmlXPathRunStreamEval`
/// (xpath.c:13625-13850) as a document-order tree walk instead of the ext-sorted
/// node-set the normal road builds. `from_root` is the alternatives' common kind
/// (the walk starts at the document node and adds it, or at the context node and
/// excludes it); `prepend` is true when a bare `.` alternative contributes the
/// min_depth == 0 context/document node first (xpath.c:13663-13678) — which can
/// only happen on the current-kind road, since a bare `.` is current-kind and
/// kinds may not mix (pattern.c:2395-2405).
///
/// `None` means the normal road: the gate rejects the body, an alternative does
/// not stream-compile, or no alternative is the single ANY_NODE — an element-only
/// or multi-step-ANY expression, where the normal answer already matches the
/// judge (an element-only stream matches in document order, which the ext
/// comparator also produces).
pub(crate) fn stream_walk_family(body: &str) -> Option<(bool, bool)> {
    if !has_any_node_step(body) || !stream_compileable(body) {
        return None; // the gate (:14050-14090)
    }
    // The same alternative split as [`pattern_compiles`]: split at every '|',
    // drop a trailing empty one (:2354-2365).
    let alts: Vec<&str> = body.split('|').collect();
    let last = alts.len() - 1;
    let alts: &[&str] = if last > 0 && alts[last].is_empty() {
        &alts[..last]
    } else {
        &alts[..]
    };
    let mut kind = 0u8;
    let mut single_any = false;
    let mut prepend = false;
    for alt in alts {
        let chars: Vec<char> = alt.chars().collect();
        match alt_shape(alt) {
            AltShape::BareDot => prepend = true,
            AltShape::SingleAny => single_any = true,
            // A multi-step ANY branch is a subset of the single-ANY alternative
            // (same kind, fewer nodes), so it adds nothing to this walk.
            AltShape::Other | AltShape::MultiAny => {}
            AltShape::NotStreamable => return None,
        }
        let from = path_from(&chars);
        if kind != 0 && from != kind {
            return None; // mixed kinds — the gate already rejects these
        }
        kind = from;
    }
    if !single_any {
        return None;
    }
    Some((kind == PAT_FROM_ROOT, prepend))
}

/// Whether `body` is a MULTI-step ANY family that takes the XPATH_STREAMING road
/// to a DOCUMENT-order answer but is NOT the single-ANY preorder walk: every
/// alternative stream-compiles, the kinds do not mix, and AT LEAST ONE
/// alternative resolves to a multi-step ANY branch (`//a//.`, `//a//b//.`). The
/// judge then evaluates with `xmlXPathRunStreamEval` (xpath.c:13625-13850) — a
/// preorder tree walk that visits each node once, so the answer is the SAME node
/// set the normal road builds (unions dedup by node identity on both roads), in
/// DOCUMENT order — so the result is the `StreamDocOrder` marker that re-orders
/// the normal answer.
///
/// The union shape follows from the walk: once ONE branch is a multi-step ANY, the whole pattern
/// stream-compiles (the gate only checks kind consistency, and [`pattern_compiles`] already rejects
/// mixed kinds), so the judge walks the whole expression — every alternative's nodes come out in
/// preorder together. Probed: `//a//.|//b//.`, `//a//.|//b`, `//a//.|//zz`, `.//a//.|.//b//.` and
/// `.//a//.|.` all answer in DOCUMENT order on the judge while the ext sort inverts a comment
/// before its following sibling element.
///
/// `false` means the normal road: the gate rejects the body (mixed kinds — both
/// roads then ext-sort identically), an alternative does not stream-compile, no
/// alternative is a multi-step ANY (element-only unions already agree: the ext
/// comparator answers element-only sets in document order), or a single-ANY
/// alternative is present (those take the [`stream_walk_family`] marker, which
/// [`crate::streampat::compile_located`] checks FIRST).
pub(crate) fn multi_any_family(body: &str) -> bool {
    if !has_any_node_step(body) || !stream_compileable(body) {
        return false; // the gate (:14050-14090)
    }
    // The same alternative split as [`pattern_compiles`]: split at every '|',
    // drop a trailing empty one (:2354-2365).
    let alts: Vec<&str> = body.split('|').collect();
    let last = alts.len() - 1;
    let alts: &[&str] = if last > 0 && alts[last].is_empty() {
        &alts[..last]
    } else {
        &alts[..]
    };
    let mut any_multi = false;
    for alt in alts {
        match alt_shape(alt) {
            AltShape::MultiAny => any_multi = true,
            // Element-only and bare-`.` alternatives join the same walk; they
            // add their nodes to the union in document order like the rest.
            AltShape::Other | AltShape::BareDot => {}
            // A single-ANY alternative routes the WHOLE expression to the
            // StreamWalk marker (checked before this family, and kinds may not
            // mix, so it can never coexist here); a non-streamable alternative
            // was already rejected by the gate above.
            AltShape::SingleAny | AltShape::NotStreamable => return false,
        }
    }
    any_multi
}

/// Evaluate one `xpointer()` / `xpath1()` body as a FULL XPath expression with the
/// context node = the document node, proximity 1 and size 1 (xpointer-2.11.9.c:1005-1025).
fn eval_xpointer_body(body: &str, host: &mut impl Host, sink: &mut Vec<XptrRaise>) -> Outcome {
    match host.eval_body(body, sink) {
        Body::Nodes(nodes) if !nodes.is_empty() => Outcome::Win(nodes),
        Body::Nodes(_) | Body::Other => Outcome::Continue,
        Body::Error => Outcome::Stop,
    }
}

/// `xmlXPtrEvalXPtrPart` (xpointer-2.11.9.c:952-1086) for ONE part.
///
/// `stream_active` is the body of the most recent STREAM-compiled part (the C's
/// `ctxt->comp->stream`, which persists across the whole fragment because one
/// parser context serves every part — :1367). See [`stream_compileable`] for the
/// XPATH_STREAMING anomaly this reproduces.
fn eval_part(
    s: &[char],
    p: &mut usize,
    name: &str,
    host: &mut impl Host,
    stream_active: &mut Option<String>,
    sink: &mut Vec<XptrRaise>,
    frag: &str,
) -> Outcome {
    if s.get(*p) != Some(&'(') {
        // :963-966 — a part without `(` is XPATH_EXPR_ERROR. `ctxt->base` is still
        // the WHOLE FRAGMENT (no scheme arm has run for THIS part), and `cur` sits
        // on the character the name stopped at, so `int1` is that offset.
        sink.push(XptrRaise::expr_error(frag, *p));
        return Outcome::Stop;
    }
    let body = match extract_body(s, p) {
        Some(b) => b,
        // :999-1003 — the part is UNTERMINATED: the scan ran to the end of the
        // fragment, so `cur - base` equals `strlen(base)` and error.c:430-442's
        // `int1 < strlen(str1)` is FALSE — the block is the bare
        // `XPath error : Syntax error` line, never an expression or a caret.
        None => {
            sink.push(XptrRaise::syntax_error(frag, s.len()));
            return Outcome::Stop;
        }
    };
    // The offset just past this part's ')'. Every scheme arm captures it as
    // `oldCur` (:1029/:1051/:1072) and RESTORES `base`/`cur` before its raise, so
    // that is where its `int1` comes from.
    let after = *p;
    if name == "xpointer" || name == "xpath1" {
        if stream_compileable(&body) {
            // :14402-14407 — stream-compiled: replace `ctxt->comp` with a STREAM
            // comp and remember it, so later non-streamable parts re-run it.
            *stream_active = Some(body.clone());
            // The STREAM comp runs what `xmlPatterncompile` BUILT, not the raw
            // body: its loop tests `*or != 0` after `or++` (:2354, :2414), so a
            // body ending in '|' compiles to the alternatives BEFORE it. `/test|`
            // therefore runs `/test`, while our XPath parser would reject the
            // trailing '|' — probe12 V7-V9 (oracle `/test`, we said ''). A
            // streamable body can carry at most ONE such '|' (`foo||bar` has an
            // empty middle alternative and fails [`pattern_compiles`]).
            let body = body.strip_suffix('|').unwrap_or(&body);
            eval_xpointer_body(body, host, sink)
        } else if stream_active.is_some() {
            // :13881-13913 — `comp->stream` is still set from an earlier stream
            // part, so `xmlXPathRunEval` re-runs THAT pattern instead of this
            // body. The earlier part did not win (else the cascade ended), so its
            // re-run is an empty node-set or a non-node-set → continue.
            //
            // The body is still COMPILED before that re-run. `xmlXPathEvalExpr`
            // (xpath-2.11.9.c:14394-14432) tries `xmlXPathTryStreamCompile` on the LATER body
            // first, which fails here, and only then runs `xmlXPathCompileExpr`; a body that does
            // not compile raises its block through `xmlXPathErr` and `CHECK_ERROR` (:14416) returns
            // BEFORE `xmlXPathRunEval`, so `ctxt->error` is non-OK and the cascade stops at
            // xpointer-2.11.9.c:1126-1128 — a LATER part never runs either. S01-s05 measured
            // exactly this (the judge prints the block, we printed nothing), and s06-s08 are the
            // controls: a body failing at EVAL time prints NOTHING on this road, because it is
            // never evaluated.
            match safexslt_xpath::parser::parse_located(&body) {
                Ok(_) => Outcome::Continue,
                Err(le) => {
                    sink.push(compile_raise(&le, &body));
                    Outcome::Stop
                }
            }
        } else {
            eval_xpointer_body(&body, host, sink)
        }
    } else if name == "element" {
        eval_element(&body, host, sink, frag, after)
    } else if name == "xmlns" {
        eval_xmlns(&body, host, sink, frag, after)
    } else {
        // :1080-1083 — every other scheme is `XML_XPTR_UNKNOWN_SCHEME`, which
        // the cascade is allowed to continue past (:1126-1128). `xmlXPtrErr`
        // prints on the `parser ` channel; unlike the `xmlXPathErr` sites it has
        // NO "only report the first error" guard (2.11.9 xpointer.c:95-130), so a
        // cascade of two unknown schemes prints TWO lines.
        sink.push(XptrRaise::xptr_error(format!(
            "unsupported scheme '{}'",
            name
        )));
        Outcome::Continue
    }
}

/// `xmlXPtrEvalFullXPtr` (xpointer-2.11.9.c:1116-1174): parts are evaluated
/// left to right and the FIRST one whose value is a non-empty node-set wins.
/// `stream_active` tracks the XPATH_STREAMING comp state across the cascade.
fn full_xptr(
    s: &[char],
    p: &mut usize,
    name: &str,
    host: &mut impl Host,
    sink: &mut Vec<XptrRaise>,
    frag: &str,
) -> Vec<NodeRef> {
    let mut next = Some(name.to_string());
    let mut stream_active: Option<String> = None;
    while let Some(part) = next.take() {
        match eval_part(s, p, &part, host, &mut stream_active, sink, frag) {
            Outcome::Win(nodes) => return nodes,
            Outcome::Stop => return Vec::new(),
            Outcome::Continue => {}
        }
        skip_blanks(s, p);
        next = parse_name(s, p);
    }
    Vec::new()
}

/// `xmlXPtrEval` (xpointer-2.11.9.c:1356-1415) → `xmlXPtrEvalXPointer`
/// (:1238-1275): evaluate the fragment `frag` and return the node-set it
/// selects — EMPTY when the fragment selects nothing or fails.
///
/// `host` answers for the tree (see [`Host`]); the runtime passes an
/// [`Evaluator`] over the loaded document (see `TransformContext::
/// eval_xpointer`).
///
/// Three shapes: a ChildSeq from the document node (`#/1/2`, :1254-1256), a FullXPtr (`name(...)`,
/// :1263-1266) and a BARE NAME / child sequence (`#p1`, `#d1/1`, :1267-1270). Note the "Short
/// evaluation" return at :1263-1266: when the first part is a FullXPtr the trailing-text check at
/// :1272-1274 is SKIPPED, so `#xpointer(//p[1])junk` still selects — while for the other two shapes
/// trailing text is `XP_ERROR(XPATH_EXPR_ERROR)` and the fragment is EMPTY.
pub fn eval_fragment(frag: &str, host: &mut impl Host) -> Vec<NodeRef> {
    eval_fragment_reported(frag, host).0
}

/// [`eval_fragment`] plus the raises libxml2 makes on the way: the
/// node-set is unchanged, the `Vec<XptrRaise>` is what [`eval_fragment_reported`]
/// 's caller prints to stderr. The XInclude road ([`crate::runtime::xptr_over`])
/// keeps the plain entry point.
///
/// The third element is `xptr_null`: whether the C's `xmlXPtrEval` would answer NULL. It splits the
/// EMPTY selection in two (xinclude-2.11.9.c: :1444-1450 vs :1467-1472), and the difference is
/// OBSERVABLE — with a `<xi:fallback>` a recorded error still fails the pass at :2385 (`nbErrors >
/// 0` → rc 6, EMPTY stdout) while an unrecorded one lets the fallback answer rc 0:
/// * `true` (NULL → the caller records "XPointer evaluation failed"): every raise
///   site (`ctxt->error != XPATH_EXPRESSION_OK` nulls `res`, :1408-1411) and a
///   FullXPtr whose parts all fail to win — its cleanup (:1160-1165) drains the
///   value stack, so `valuePop` answers NULL (:1381).
/// * `false` (a VALID, possibly EMPTY node-set object → the caller records NOTHING):
///   a completed BARE NAME / child sequence / `/`-leading ChildSeq. The ID
///   function and `xmlXPtrGetChildNo` (:894-916) always leave a node-set on the
///   stack, so `xmlXPtrEval` answers a real object even when nothing is selected,
///   and :1467-1472 takes the `goto error` arm with NO message.
pub fn eval_fragment_reported(
    frag: &str,
    host: &mut impl Host,
) -> (Vec<NodeRef>, Vec<XptrRaise>, bool) {
    let s: Vec<char> = frag.chars().collect();
    let mut p = 0usize;
    let mut sink: Vec<XptrRaise> = Vec::new();
    // `ctxt->base` for every raise the cascade makes outside the `xpointer()`
    // arm: the WHOLE fragment, never the body buffer (each scheme arm restores
    // `base`/`cur` before its `XP_ERROR`).
    let base = frag.to_string();
    skip_blanks(&s, &mut p);
    let nodes = if s.get(p) == Some(&'/') {
        // :1254-1256 — `xmlXPathRoot` + a ChildSeq from the document node. A
        // COMPLETED ChildSeq leaves a node-set on the stack (valid object,
        // `xptr_null = false`); only the CHILDSEQ_START fatal (:1193-1195, which
        // returns None) nulls it.
        match child_seq(&s, &mut p, None, host, &mut sink) {
            Some(nodes) => nodes,
            None => return (Vec::new(), sink, true),
        }
    } else {
        let name = match parse_name(&s, &mut p) {
            Some(n) => n,
            // :1260-1262 — no name at all: XPATH_EXPR_ERROR → an empty node-set.
            // `cur` is where SKIP_BLANKS + the failed scan left it, so an EMPTY
            // fragment raises at offset 0 of an EMPTY base — no dump block.
            None => {
                sink.push(XptrRaise::expr_error(&base, p));
                return (Vec::new(), sink, true);
            }
        };
        if s.get(p) == Some(&'(') {
            // :1263-1266 — "Short evaluation": return BEFORE the trailing-text
            // check below. An EMPTY FullXPtr result means the cascade drained the
            // value stack (:1160-1165), so the C answers NULL (`xptr_null`).
            let nodes = full_xptr(&s, &mut p, &name, host, &mut sink, &base);
            let null = nodes.is_empty();
            return (nodes, sink, null);
        }
        // :1267-1270 — a bare name and/or a child sequence. Both leave a
        // (possibly EMPTY) node-set, so the C answers a VALID object
        // (`xptr_null = false`) — the ID miss is :1467-1472's silent `goto error`.
        match child_seq(&s, &mut p, Some(name), host, &mut sink) {
            Some(nodes) => nodes,
            None => return (Vec::new(), sink, true),
        }
    };
    // :1271-1274 — trailing text is XPATH_EXPR_ERROR → an empty node-set.
    skip_blanks(&s, &mut p);
    if p < s.len() {
        sink.push(XptrRaise::expr_error(&base, p));
        return (Vec::new(), sink, true);
    }
    (nodes, sink, false)
}

#[cfg(test)]
mod tests;
