//! libxslt's extension-module registry.
//!
//! Ground truth: `third_party/libxslt/libxslt/extensions.c` (the module
//! tables + `xsltExtElementLookup` :1705 / `xsltExtModuleElementLookup`
//! :1736) and `extra.c` (`xsltRegisterAllExtras` :167 — the built-in module
//! registered once by `xsltInit`, xslt.c:232).
//!
//! libxslt keeps TWO global hash tables: module ELEMENTS keyed by
//! (name, URI) → transform callback, and module FUNCTIONS keyed by
//! (name, URI) → XPath callback. `xsltExtElementLookup` consults the
//! per-stylesheet table first (nothing in this crate fills it: what a host
//! registers lives in the C library), then the module tables; a marked extension element whose lookup
//! misses takes the fallback path (transform.c:2843-2873). The XPath layer
//! resolves prefixed function calls through the registered-function hook
//! (`FnResolver`), which libxslt fills from the same module tables.
//!
//! libxslt's own extras in the registry:
//!
//! * the `debug` element (`XSLT_LIBXSLT_NAMESPACE`, extra.c:177) — a
//!   stderr-only dump ([`crate::runtime::TransformContext::ext_debug`]);
//! * the `node-set` function (`XSLT_LIBXSLT_NAMESPACE`,
//!   `XSLT_SAXON_NAMESPACE`, `XSLT_XT_NAMESPACE`, extra.c:168-176) —
//!   `xsltFunctionNodeSet` (extra.c:129).
//!
//! The file-writing extras (`output`/`write`/`document`, extra.c:181-196) are registered as one
//! [`ExtElement::Document`] — the runtime dispatches them by element NAME
//! (transform.c:3396/3414/3449 branch on `inst->name`, not on the registry key): `output` reads
//! @file/ @href, `write` reads @select (an XPath expression!) then @file/@href, `document` reads
//! @href.
//!
//! NOT registered: the `test` module (extensions.c:2270 `xsltRegisterTestModule`). The
//! library does not register it, and a stylesheet that uses `libxslt:test` fails there too.
//!
//! `node-set` semantics (extra.c:129-147, oracle-probed): one argument; an `XPATH_XSLT_TREE` value
//! (our `Value::Rtf`, the fragment's tagged root ref, so `count(node-set($rtf))` = 1) is
//! RETYPED to `XPATH_NODESET`; a plain node-set passes through unchanged; any other type
//! is `XPATH_INVALID_TYPE` (probed: `node-set('abc')` APPLY-FAILs); wrong arity is
//! `XPATH_INVALID_ARITY` (probed: `node-set()` / `node-set('a','b')` APPLY-FAIL). exsl:node-set
//! (libexslt) is a DIFFERENT function — it wraps non-node-set arguments in a fragment — registered
//! under the exsl URI, not here.
//!
//! WHICH of these sites raises the ENGINE twins. libxml2 prints its message-table line (`XPath
//! error : Invalid number of arguments` / `Invalid type`) only where the error goes through
//! `xmlXPathErr`; a site that assigns `ctxt->error` directly prints NOTHING. The macro IS the road:
//! `xmlXPathSetArityError` / `xmlXPathSetTypeError` (xpathInternals.h:66-77 → `xmlXPatherror`,
//! 2.11.9 xpath.c:790-793) and `xmlXPathPopNodeSet` (:2989) all print, so every static-table site
//! below that the C raises that way carries [`EvalError::EngineInvalidArity`] /
//! [`EvalError::EngineInvalidType`] — the fieldless variants. That is all of them here EXCEPT
//! libxslt's own `node-set` (extra.c:133/141, both direct) and libexslt's `math:min` (math.c:62-64,
//! direct, which is why `math_extremum` carries the `is_max` flag as its per-function marker).
//! Measured.

use std::sync::OnceLock;

use safexslt_xpath::eval::{EvalError, FnResolver, FnState, Tree, XsltFunction};
use safexslt_xpath::mode::fixed;
use safexslt_xpath::value::{NodeRef, Value, parse_number};

/// `XSLT_LIBXSLT_NAMESPACE` (extra.h:27).
pub const XSLT_LIBXSLT_NAMESPACE: &str = "http://xmlsoft.org/XSLT/namespace";
/// `XSLT_SAXON_NAMESPACE` (extra.h:34).
pub const XSLT_SAXON_NAMESPACE: &str = "http://icl.com/saxon";
/// `XSLT_XT_NAMESPACE` (extra.h:41).
pub const XSLT_XT_NAMESPACE: &str = "http://www.jclark.com/xt";
/// `XSLT_XALAN_NAMESPACE` (extra.h:48) — the Xalan Redirect extensions.
pub const XSLT_XALAN_NAMESPACE: &str = "org.apache.xalan.xslt.extensions.Redirect";
/// `EXSLT_COMMON_NAMESPACE` (libexslt/exslt.h) — the EXSLT common module
/// (`libexslt/common.c:112-124`). Its `node-set` is a DIFFERENT function from
/// the libxslt extras' `node-set`: libexslt registers it under this URI and
/// wraps a non-node-set argument in a fragment (common.c:26-60), so it is
/// hosted on the XSLT layer's resolver ([`crate::runtime::ExslNodeSetFn`]) —
/// it needs the transform context to build that fragment. `object-type` is
/// pure and lives here.
pub const EXSLT_COMMON_NAMESPACE: &str = "http://exslt.org/common";
/// `EXSLT_SETS_NAMESPACE` (libexslt/exslt.h:48) — the EXSLT sets module
/// (`libexslt/sets.c:258-278` `exsltSetsRegister`). All six functions are
/// pure node-set operations over libxml2's xpath.c set routines and need
/// NO transform context, so they live in the static module table (unlike
/// the common module's `node-set`).
pub const EXSLT_SETS_NAMESPACE: &str = "http://exslt.org/sets";
/// `EXSLT_STRINGS_NAMESPACE` (libexslt/exslt.h:60) — the EXSLT strings module
/// (`libexslt/strings.c:820-845` `exsltStrRegister`). Its five PURE functions
/// (encode-uri, decode-uri, padding, align, concat) need no transform context
/// and live in the static module table; `tokenize`/`split` BUILD a
/// `<token>` fragment, so they are hosted on the XSLT resolver
/// (`crate::runtime::CtxtFns`); `replace` waits.
pub const EXSLT_STRINGS_NAMESPACE: &str = "http://exslt.org/strings";
/// `EXSLT_FUNCTIONS_NAMESPACE` (libexslt/exslt.h:54) — the EXSLT functions
/// module (`libexslt/functions.c:822-837` `exsltFuncRegister`). It puts NOTHING
/// in the FUNCTION table: a `func:function` DEFINITION becomes a callable XPath
/// function only at TRANSFORM time (`exsltFuncInit` → `xsltRegisterExtFunction`,
/// functions.c:65-80), so it lives on the XSLT layer
/// ([`crate::compile::FuncDef`]). Of its
/// two elements, `function` is registered as a TOP-LEVEL element
/// (`xsltRegisterExtModuleTopLevel`, :830) and therefore is NOT in the element
/// table — `element-available('func:function')` is FALSE (function.6 pins
/// exactly that) — while `result` (:833) IS.
pub const EXSLT_FUNCTIONS_NAMESPACE: &str = "http://exslt.org/functions";
/// `EXSLT_MATH_NAMESPACE` (libexslt/exslt.h:42) — the EXSLT math module
/// (`libexslt/math.c:1028-1083` `exsltMathRegister`, 18 functions). Four of them are NODE-SET
/// functions (min, max, highest,
/// lowest — the first four the C registers), which are pure node-set operations
/// over libxml2's xpath.c routines and need NO transform context (
/// like the sets module). The other fourteen take numbers (constant, random, abs,
/// sqrt, power, log, sin, cos, tan, asin, acos, atan, atan2, exp).
pub const EXSLT_MATH_NAMESPACE: &str = "http://exslt.org/math";
/// `EXSLT_DATE_NAMESPACE` (libexslt/exslt.h:66) — the EXSLT dates-and-times
/// module (`libexslt/date.c:3760-3838` `exsltDateRegister`, 25 functions): 19 extract or format
/// (date,
/// date-time, day-abbreviation, day-in-month, day-in-week, day-in-year, day-name,
/// day-of-week-in-month, hour-in-day, leap-year, minute-in-hour,
/// month-abbreviation, month-in-year, month-name, second-in-minute, time,
/// week-in-month, week-in-year, year). All are PURE (the current-time fallback
/// reads the clock / `SOURCE_DATE_EPOCH`, never the transform context), so they
/// join the static table (like sets/math/strings). The 6 arithmetic
/// functions (add, add-duration, difference, duration, seconds, sum) are here too.
pub const EXSLT_DATE_NAMESPACE: &str = "http://exslt.org/dates-and-times";
/// `EXSLT_DYNAMIC_NAMESPACE` (libexslt/exslt.h:72) — the EXSLT dynamic module
/// (`libexslt/dynamic.c:287-296` `exsltDynRegister`, 2 functions and NO
/// elements). BOTH need the transform context — `evaluate` compiles and
/// evaluates an expression string at runtime and `map` applies one per node and
/// builds a fragment — so they are hosted on the XSLT layer
/// (`crate::runtime::CtxtFns`), exactly like the common module's
/// `node-set` and the strings module's `tokenize`/`split`/`replace`. Because the
/// module registers no ELEMENT, `element-available('dyn:...')` is false for every
/// name.
pub const EXSLT_DYNAMIC_NAMESPACE: &str = "http://exslt.org/dynamic";
/// `EXSLT_CRYPTO_NAMESPACE` (libexslt/exslt.h:36) — the EXSLT crypto module
/// (`libexslt/crypto.c:775-792` `exsltCryptoRegister`, 5 functions and NO
/// elements): `md4`, `md5`, `sha1`, `rc4_encrypt`, `rc4_decrypt`. The three
/// hashes are PURE (no transform context: crypto.c:486-567 only pops a string
/// and prints hex), but they join [`crate::runtime::CtxtFns`] anyway so the
/// module answers as ONE unit — and `rc4_*` DO reach it, through
/// `xsltXPathGetTransformContext` (crypto.c:589) to stop the transform on a
/// broken key. The digests themselves live in [`crate::crypto`].
pub const EXSLT_CRYPTO_NAMESPACE: &str = "http://exslt.org/crypto";
/// `XSLT_NAMESPACE` (xslt.h — the same value as [`crate::compile::XSLT_NS`]):
/// `document` is registered under it too (extra.c:193-196, the abandoned
/// XSLT 1.1 draft's `xsl:document`).
pub const XSLT_NAMESPACE: &str = crate::compile::XSLT_NS;
/// `XSLT_DEFAULT_URL` (xslt.h:39) — libxslt's OWN test module, registered by
/// `xsltRegisterTestModule` (extensions.c:2262-2277) from xsltproc's main
/// (xsltproc.c:770), right after `exsltRegisterAll()`. It puts a `test`
/// FUNCTION and a `test` ELEMENT under this URI. Unlike the EXSLT
/// modules it needs NO transform context — both are constant — so they join
/// the static table.
pub const XSLT_DEFAULT_URL: &str = "http://xmlsoft.org/XSLT/";

/// True when `uri` names one of the eight EXSLT modules a host registers through
/// libexslt's `exslt*Register` entry points. The registration hook gates ONLY
/// these: libxslt's OWN extras (`node-set`, `output`, `debug`, the test module)
/// sit in other namespaces and are registered by libxslt itself (extra.c,
/// xsltproc.c:770), never by a host, so they stay on. The EXSLT SAXON module is
/// the one exception — its five functions share [`XSLT_SAXON_NAMESPACE`] with
/// libxslt's own extras, so that arm is gated by NAME in the resolver, not here.
pub fn is_exslt_namespace(uri: &str) -> bool {
    matches!(
        uri,
        EXSLT_COMMON_NAMESPACE
            | EXSLT_SETS_NAMESPACE
            | EXSLT_STRINGS_NAMESPACE
            | EXSLT_FUNCTIONS_NAMESPACE
            | EXSLT_MATH_NAMESPACE
            | EXSLT_DATE_NAMESPACE
            | EXSLT_DYNAMIC_NAMESPACE
            | EXSLT_CRYPTO_NAMESPACE
    )
}

/// A registered module ELEMENT. The dispatch mirrors transform.c:2895
/// (`function(ctxt, contextNode, cur, cur->psvi)`): the runtime matches on
/// the variant and runs the ported callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtElement {
    /// `debug` (extra.c:177 → `xsltDebug` :56) — stderr-only template and
    /// variable dump; produces no result nodes.
    Debug,
    /// `output` (extra.c:181, SAXON ns), `write` (extra.c:185, XALAN ns) and
    /// `document` (extra.c:189, XT ns; extra.c:193, XSLT ns) — all three run
    /// `xsltDocumentElem` (transform.c:3366) with `xsltDocumentComp`
    /// (preproc.c:528): the element writes its content to a file named by
    /// @href/@file/@select. `xsl:document` never
    /// reaches the registry — the `is_xslt_elem` arm dispatches it by name
    /// (preproc.c:2331-2334 compiles it directly); the entry exists for
    /// table fidelity.
    Document,
    /// `result` (`EXSLT_FUNCTIONS_NAMESPACE`, functions.c:833-836 →
    /// `exsltFuncResultComp` / `exsltFuncResultElem` :584-815) — stores the
    /// value of the `func:function` being executed. The call reads it.
    FuncResult,
    /// `test` (`XSLT_DEFAULT_URL`, extensions.c:2273-2276 → `xsltExtElementPreCompTest` :2058 /
    /// `xsltExtElementTest` :2102) — libxslt's own test module. The element emits ONE comment node
    /// `libxslt:test element test worked` at the insert point (:2140-2142) and its children are
    /// never processed (transform.c:2906 skip_children); the content and attributes of the
    /// instruction are ignored (probed: `<libxslt:test>content<x>deep</x>` and `<libxslt:test
    /// attr="v"/>` both answer the bare comment).
    Test,
}

/// A registered module FUNCTION, evaluated through the [`XsltFunction`] hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtFunction {
    /// `node-set` (extra.c:168-176 → `xsltFunctionNodeSet` :129).
    NodeSet,
    /// `object-type` (`EXSLT_COMMON_NAMESPACE`, common.c:117-119 →
    /// `exsltObjectTypeFunction` :64-103) — the EXSLT common module's type
    /// probe. The libxslt extras' `node-set` and this module's are registered
    /// under DIFFERENT URIs, so both coexist.
    ExslObjectType,
    /// `difference` (sets.c:21-47 → `xmlXPathDifference`, 2.11.9 xpath.c:4409).
    ExslSetsDifference,
    /// `intersection` (sets.c:56-81 → `xmlXPathIntersection`, :4447).
    ExslSetsIntersection,
    /// `distinct` (sets.c:90-124 → `xmlXPathDistinctSorted`, :4483).
    ExslSetsDistinct,
    /// `has-same-node` (sets.c:133-160 → `xmlXPathHasSameNodes`, :4554).
    ExslSetsHasSameNode,
    /// `leading` (sets.c:169-205 → `xmlXPathNodeLeadingSorted`, :4584).
    ExslSetsLeading,
    /// `trailing` (sets.c:214-250 → `xmlXPathNodeTrailingSorted`, :4690).
    ExslSetsTrailing,
    /// `encode-uri` (strings.c:235-275 → `xmlURIEscapeStr`, 2.11.9 uri.c:1690).
    ExslStrEncodeUri,
    /// `decode-uri` (strings.c:285-332 → `xmlURIUnescapeString`, :1630, gated on
    /// `xmlCheckUTF8`, xmlstring.c:893).
    ExslStrDecodeUri,
    /// `padding` (strings.c:342-412).
    ExslStrPadding,
    /// `align` (strings.c:422-488).
    ExslStrAlign,
    /// `concat` (strings.c:500-544) — the node-set's string values concatenated.
    ExslStrConcat,
    // --- The EXSLT math module's four NODE-SET functions (math.c). ---
    /// `min` (math.c:56-84 → `exsltMathMin` :29-46) — the minimum node number;
    /// NAN when the set is empty or ANY node is NAN.
    ExslMathMin,
    /// `max` (math.c:125-152 → `exsltMathMax` :98-115).
    ExslMathMax,
    /// `highest` (math.c:206-232 → `exsltMathHighest` :165-196) — the nodes
    /// whose number equals the maximum; an EMPTY set when any node is NAN.
    ExslMathHighest,
    /// `lowest` (math.c:286-313 → `exsltMathLowest` :245-276).
    ExslMathLowest,
    // --- The EXSLT math module's fourteen SCALAR functions. --------
    /// `constant` (math.c:346-449) — one of the seven named constants truncated
    /// to `precision` characters, then parsed; NAN on an unknown name, a NAN
    /// precision or a precision < 1.
    ExslMathConstant,
    /// `random` (math.c:460-488) — `rand()/RAND_MAX`, a number in [0, 1].
    ExslMathRandom,
    /// `abs` (math.c:500-528).
    ExslMathAbs,
    /// `sqrt` (math.c:543-571).
    ExslMathSqrt,
    /// `power` (math.c:588-624) — `pow(base, exponent)`, NAN if either is NAN.
    ExslMathPower,
    /// `log` (math.c:636-664) — the NATURAL log.
    ExslMathLog,
    /// `sin` (math.c:679-707).
    ExslMathSin,
    /// `cos` (math.c:722-750).
    ExslMathCos,
    /// `tan` (math.c:765-793).
    ExslMathTan,
    /// `asin` (math.c:808-836).
    ExslMathAsin,
    /// `acos` (math.c:851-879).
    ExslMathAcos,
    /// `atan` (math.c:894-922).
    ExslMathAtan,
    /// `atan2` (math.c:939-976) — `atan2(y, x)`, NAN if either is NAN.
    ExslMathAtan2,
    /// `exp` (math.c:988-1016).
    ExslMathExp,
    // --- The EXSLT dates-and-times module's 19 extract/format functions.
    // --- All pure (current-time fallback reads the clock, not the transform
    // --- context), hosted on the static table. See [`crate::
    // --- exslt_date`] for the ported date.c logic.
    /// `date` (date.c:3169-3198 → `exsltDateDate`) — the date part formatted,
    /// empty string on an unparseable argument.
    ExslDateDate,
    /// `date-time` (date.c:3145-3160 → `exsltDateDateTime`) — the CURRENT
    /// date/time; exactly 0 arguments.
    ExslDateDateTime,
    /// `day-abbreviation` (date.c → `exsltDateDayAbbreviation`).
    ExslDateDayAbbreviation,
    /// `day-in-month` (date.c → `exsltDateDayInMonth`).
    ExslDateDayInMonth,
    /// `day-in-week` (date.c → `exsltDateDayInWeek`).
    ExslDateDayInWeek,
    /// `day-in-year` (date.c → `exsltDateDayInYear`).
    ExslDateDayInYear,
    /// `day-name` (date.c → `exsltDateDayName`).
    ExslDateDayName,
    /// `day-of-week-in-month` (date.c → `exsltDateDayOfWeekInMonth`).
    ExslDateDayOfWeekInMonth,
    /// `hour-in-day` (date.c → `exsltDateHourInDay`).
    ExslDateHourInDay,
    /// `leap-year` (date.c:3281-3305 → `exsltDateLeapYear`) — a BOOLEAN.
    ExslDateLeapYear,
    /// `minute-in-hour` (date.c → `exsltDateMinuteInHour`).
    ExslDateMinuteInHour,
    /// `month-abbreviation` (date.c → `exsltDateMonthAbbreviation`).
    ExslDateMonthAbbreviation,
    /// `month-in-year` (date.c → `exsltDateMonthInYear`).
    ExslDateMonthInYear,
    /// `month-name` (date.c → `exsltDateMonthName`).
    ExslDateMonthName,
    /// `second-in-minute` (date.c → `exsltDateSecondInMinute`).
    ExslDateSecondInMinute,
    /// `time` (date.c:3208-3237 → `exsltDateTime`, note the C's name lacks the
    /// "Date" infix) — the time part formatted, empty string on failure.
    ExslTime,
    /// `week-in-month` (date.c → `exsltDateWeekInMonth`).
    ExslDateWeekInMonth,
    /// `week-in-year` (date.c → `exsltDateWeekInYear`).
    ExslDateWeekInYear,
    /// `year` (date.c:3247-3271 → `exsltDateYear`).
    ExslDateYear,
    // --- The EXSLT dates-and-times module's 6 arithmetic functions.
    // --- All pure (current-time fallback reads the clock), static table
    // ---. See [`crate::exslt_date`].
    /// `add` (date.c:3615-3642 → `exsltDateAdd`) — date + duration, 2 strings.
    ExslDateAdd,
    /// `add-duration` (date.c:3652-3679 → `exsltDateAddDuration`) — duration +
    /// duration, 2 strings.
    ExslDateAddDuration,
    /// `difference` (date.c:3689-3716 → `exsltDateDifference`) — y - x, 2 strings.
    ExslDateDifference,
    /// `duration` (date.c:3726-3753 → `exsltDateDuration`) — 0 or 1 arg.
    ExslDateDuration,
    /// `seconds` (date.c:3582-3605 → `exsltDateSeconds`) — 0 or 1 arg, NUMBER.
    ExslDateSeconds,
    /// `sum` (date.c:2840-2919 → `exsltDateSumFunction`) — a NODE-SET of
    /// duration strings; needs the tree for the string values.
    ExslDateSum,
    /// `test` (`XSLT_DEFAULT_URL`, extensions.c:2270-2272 → `xsltExtFunctionTest` :2008-2049) —
    /// libxslt's own test module. It PUSHES NOTHING on every path, so libxml2's stack check
    /// (`ctxt->valueNr != frame + 1`, 2.11.9 xpath.c:13197-13199) makes the call return the SINGLE
    /// argument untouched when there is exactly ONE (`libxslt:test('SUCCESS')` → `SUCCESS`), and
    /// trip `XPATH_STACK_ERROR` for 0 or 2+ arguments (probe s3.xsl: "Stack usage error" → the
    /// transform fails, exit 10).
    Test,
}

impl XsltFunction for ExtFunction {
    fn call(&self, tree: &dyn Tree, _state: &FnState, args: &[Value]) -> Result<Value, EvalError> {
        match self {
            ExtFunction::NodeSet => {
                if args.len() != 1 {
                    // extra.c:130-135 — XPATH_INVALID_ARITY. libxslt's OWN
                    // `node-set` (NOT libexslt's) assigns `ctxt->error` directly
                    // after `xsltGenericError`, so NO table line prints and this
                    // site keeps the PLAIN twin.
                    return Err(EvalError::InvalidArity);
                }
                match &args[0] {
                    // extra.c:144-146 — an `XPATH_XSLT_TREE` value (our
                    // `Value::Rtf`: the fragment's tagged root ref) is
                    // RETYPED to `XPATH_NODESET` (`Value::Nodes`).
                    Value::Rtf(ns) => Ok(Value::Nodes(ns.clone())),
                    // A plain node-set passes through unchanged.
                    Value::Nodes(ns) => Ok(Value::Nodes(ns.clone())),
                    // extra.c:136-143 — XPATH_INVALID_TYPE for anything else,
                    // assigned directly (extra.c:141): PLAIN, no table line.
                    _ => Err(EvalError::InvalidType),
                }
            }
            ExtFunction::ExslObjectType => object_type(args),
            ExtFunction::ExslSetsDifference => {
                if args.len() != 2 {
                    return Err(EvalError::EngineInvalidArity);
                }
                // sets.c pops arg2 FIRST (:30-38); the order is unobservable
                // (no side effects), so both are checked here.
                let arg2 = pop_node_set(&args[1])?;
                let arg1 = pop_node_set(&args[0])?;
                sets_difference(arg1, arg2)
            }
            ExtFunction::ExslSetsIntersection => {
                if args.len() != 2 {
                    return Err(EvalError::EngineInvalidArity);
                }
                let arg2 = pop_node_set(&args[1])?;
                let arg1 = pop_node_set(&args[0])?;
                sets_intersection(arg1, arg2)
            }
            ExtFunction::ExslSetsDistinct => {
                if args.len() != 1 {
                    return Err(EvalError::EngineInvalidArity);
                }
                let ns = pop_node_set(&args[0])?;
                sets_distinct(ns, tree)
            }
            ExtFunction::ExslSetsHasSameNode => {
                if args.len() != 2 {
                    return Err(EvalError::EngineInvalidArity);
                }
                let arg2 = pop_node_set(&args[1])?;
                let arg1 = pop_node_set(&args[0])?;
                sets_has_same_node(arg1, arg2)
            }
            ExtFunction::ExslSetsLeading => {
                if args.len() != 2 {
                    return Err(EvalError::EngineInvalidArity);
                }
                let arg2 = pop_node_set(&args[1])?;
                let arg1 = pop_node_set(&args[0])?;
                sets_leading(arg1, arg2)
            }
            ExtFunction::ExslSetsTrailing => {
                if args.len() != 2 {
                    return Err(EvalError::EngineInvalidArity);
                }
                let arg2 = pop_node_set(&args[1])?;
                let arg1 = pop_node_set(&args[0])?;
                sets_trailing(arg1, arg2, tree)
            }
            ExtFunction::ExslStrEncodeUri => str_encode_uri(args, tree),
            ExtFunction::ExslStrDecodeUri => str_decode_uri(args, tree),
            ExtFunction::ExslStrPadding => str_padding(args, tree),
            ExtFunction::ExslStrAlign => str_align(args, tree),
            ExtFunction::ExslStrConcat => str_concat(args, tree),
            ExtFunction::ExslMathMin => math_extremum(args, tree, false),
            ExtFunction::ExslMathMax => math_extremum(args, tree, true),
            ExtFunction::ExslMathHighest => math_extreme_nodes(args, tree, true),
            ExtFunction::ExslMathLowest => math_extreme_nodes(args, tree, false),
            ExtFunction::ExslMathConstant => math_constant(args, tree),
            ExtFunction::ExslMathRandom => {
                if !args.is_empty() {
                    return Err(EvalError::EngineInvalidArity);
                }
                Ok(Value::Number(math_random()))
            }
            ExtFunction::ExslMathAbs => math_unary(args, tree, |x| x.abs()),
            ExtFunction::ExslMathSqrt => math_unary(args, tree, |x| x.sqrt()),
            ExtFunction::ExslMathPower => math_binary(args, tree, |a, b| a.powf(b)),
            ExtFunction::ExslMathLog => math_unary(args, tree, |x| x.ln()),
            ExtFunction::ExslMathSin => math_unary(args, tree, |x| x.sin()),
            ExtFunction::ExslMathCos => math_unary(args, tree, |x| x.cos()),
            ExtFunction::ExslMathTan => math_unary(args, tree, |x| x.tan()),
            ExtFunction::ExslMathAsin => math_unary(args, tree, |x| x.asin()),
            ExtFunction::ExslMathAcos => math_unary(args, tree, |x| x.acos()),
            ExtFunction::ExslMathAtan => math_unary(args, tree, |x| x.atan()),
            ExtFunction::ExslMathAtan2 => math_binary(args, tree, |a, b| a.atan2(b)),
            ExtFunction::ExslMathExp => math_unary(args, tree, |x| x.exp()),
            // --- The EXSLT dates-and-times extract/format functions. ---
            // Each takes 0 or 1 argument (date.c:3252 `nargs > 1` → arity error;
            // a 1-argument call pops a STRING via `xmlXPathPopString`, which
            // always succeeds for nargs==1, so no InvalidType is reachable).
            // 0 arguments → the current date/time (date.c:1961-1964).
            ExtFunction::ExslDateDate => date_fn1(args, tree, crate::exslt_date::date),
            ExtFunction::ExslDateDateTime => {
                if !args.is_empty() {
                    return Err(EvalError::EngineInvalidArity);
                }
                Ok(date_result_to_value(crate::exslt_date::date_time()))
            }
            ExtFunction::ExslDateDayAbbreviation => {
                date_fn1(args, tree, crate::exslt_date::day_abbreviation)
            }
            ExtFunction::ExslDateDayInMonth => {
                date_fn1(args, tree, crate::exslt_date::day_in_month)
            }
            ExtFunction::ExslDateDayInWeek => {
                date_fn1(args, tree, crate::exslt_date::day_in_week_fn)
            }
            ExtFunction::ExslDateDayInYear => {
                date_fn1(args, tree, crate::exslt_date::day_in_year_fn)
            }
            ExtFunction::ExslDateDayName => date_fn1(args, tree, crate::exslt_date::day_name),
            ExtFunction::ExslDateDayOfWeekInMonth => {
                date_fn1(args, tree, crate::exslt_date::day_of_week_in_month)
            }
            ExtFunction::ExslDateHourInDay => date_fn1(args, tree, crate::exslt_date::hour_in_day),
            ExtFunction::ExslDateLeapYear => date_fn1(args, tree, crate::exslt_date::leap_year),
            ExtFunction::ExslDateMinuteInHour => {
                date_fn1(args, tree, crate::exslt_date::minute_in_hour)
            }
            ExtFunction::ExslDateMonthAbbreviation => {
                date_fn1(args, tree, crate::exslt_date::month_abbreviation)
            }
            ExtFunction::ExslDateMonthInYear => {
                date_fn1(args, tree, crate::exslt_date::month_in_year)
            }
            ExtFunction::ExslDateMonthName => date_fn1(args, tree, crate::exslt_date::month_name),
            ExtFunction::ExslDateSecondInMinute => {
                date_fn1(args, tree, crate::exslt_date::second_in_minute)
            }
            ExtFunction::ExslTime => date_fn1(args, tree, crate::exslt_date::time),
            ExtFunction::ExslDateWeekInMonth => {
                date_fn1(args, tree, crate::exslt_date::week_in_month)
            }
            ExtFunction::ExslDateWeekInYear => {
                date_fn1(args, tree, crate::exslt_date::week_in_year)
            }
            ExtFunction::ExslDateYear => date_fn1(args, tree, crate::exslt_date::year),
            // --- The EXSLT dates-and-times arithmetic functions. ---
            // add / add-duration / difference each take EXACTLY 2 string args
            // (date.c:3619/3656/3693 `nargs != 2` → arity error). The C pops the
            // SECOND arg first (:3623/:3660/:3697) then the first; the order is
            // unobservable (no side effects), so x = args[0], y = args[1].
            ExtFunction::ExslDateAdd => {
                if args.len() != 2 {
                    return Err(EvalError::EngineInvalidArity);
                }
                let x = pop_string(&args[0], tree);
                let y = pop_string(&args[1], tree);
                Ok(date_result_to_value(crate::exslt_date::add(&x, &y)))
            }
            ExtFunction::ExslDateAddDuration => {
                if args.len() != 2 {
                    return Err(EvalError::EngineInvalidArity);
                }
                let x = pop_string(&args[0], tree);
                let y = pop_string(&args[1], tree);
                Ok(date_result_to_value(crate::exslt_date::add_duration(
                    &x, &y,
                )))
            }
            ExtFunction::ExslDateDifference => {
                if args.len() != 2 {
                    return Err(EvalError::EngineInvalidArity);
                }
                let x = pop_string(&args[0], tree);
                let y = pop_string(&args[1], tree);
                Ok(date_result_to_value(crate::exslt_date::difference(&x, &y)))
            }
            // duration / seconds take 0 or 1 arg (date.c:3731/3587). With 1 arg
            // the C pops a STRING then (for duration) casts it to a number via
            // `xmlXPathCastStringToNumber` = `parse_number` (xpath.c:4520); with
            // 0 args, duration uses `seconds(NULL)` (the current time).
            ExtFunction::ExslDateDuration => {
                if args.len() > 1 {
                    return Err(EvalError::EngineInvalidArity);
                }
                let secs = if args.is_empty() {
                    crate::exslt_date::seconds_value(None)
                } else {
                    parse_number(&pop_string(&args[0], tree))
                };
                Ok(date_result_to_value(crate::exslt_date::duration(secs)))
            }
            ExtFunction::ExslDateSeconds => {
                if args.len() > 1 {
                    return Err(EvalError::EngineInvalidArity);
                }
                let arg = if args.is_empty() {
                    None
                } else {
                    Some(pop_string(&args[0], tree))
                };
                Ok(date_result_to_value(crate::exslt_date::seconds(
                    arg.as_deref(),
                )))
            }
            // sum takes EXACTLY 1 NODE-SET arg (date.c:2849 `nargs != 1`). An
            // empty set → empty string (:2865-2870); otherwise each node's string
            // value is parsed as a duration and added (:2878-2906).
            ExtFunction::ExslDateSum => {
                if args.len() != 1 {
                    return Err(EvalError::EngineInvalidArity);
                }
                let ns = pop_node_set(&args[0])?;
                if ns.is_empty() {
                    return Ok(Value::Str(String::new()));
                }
                let mut strs: Vec<String> = Vec::with_capacity(ns.len());
                for &n in ns {
                    strs.push(tree.string_value(n));
                }
                Ok(date_result_to_value(crate::exslt_date::sum(&strs)))
            }
            // --- libxslt's own test module (extensions.c:2008-2049). ---
            // The function pushes NOTHING, so the value left on the stack is
            // libxml2's own: with ONE argument the call answers that argument
            // unchanged (any type — a node-set stays a node-set), and with 0 or
            // 2+ the stack check fails (XPATH_STACK_ERROR).
            ExtFunction::Test => {
                if args.len() != 1 {
                    return Err(EvalError::StackError);
                }
                Ok(args[0].clone())
            }
        }
    }
}

/// `xmlUTF8Strsize` (xmlstring.c:945) — the BYTE length of the first `len`
/// characters of `s`, clamped to the whole string when it has fewer. (The C
/// stops at the NUL, which for a Rust `&str` is past the end.)
fn utf8_size(s: &str, len: usize) -> usize {
    s.char_indices().nth(len).map_or(s.len(), |(i, _)| i)
}

/// `xmlUTF8Strndup` (xmlstring.c:979) — the first `len` CHARACTERS (its
/// `xmlUTF8Strsize` call makes it character-, not byte-, based).
fn utf8_strndup(s: &str, len: usize) -> &str {
    &s[..utf8_size(s, len)]
}

/// `IS_UNRESERVED` (uri.c:126) — alphanumerics or a MARK (`-_.!~*'()`, uri.c:100).
fn is_unreserved(c: u8) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(
            c,
            b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
        )
}

const URI_HEX: &[u8; 16] = b"0123456789ABCDEF";

/// `xmlURIEscapeStr` (2.11.9 uri.c:1690) — every byte that is NOT `@`, NOT
/// `IS_UNRESERVED` and NOT in `list` becomes an UPPERCASE `%XX`. BYTE-wise: a
/// multi-byte character is escaped one byte at a time (`uri.xsl`'s 👌 →
/// `%F0%9F%91%8C`). `str[0] == 0` returns the empty string (:1698-1699) — the
/// caller's empty-string guard makes it unreachable here.
fn uri_escape_str(s: &str, list: &[u8]) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for &c in s.as_bytes() {
        if c == b'@' || is_unreserved(c) || list.contains(&c) {
            out.push(c as char);
        } else {
            out.push('%');
            out.push(URI_HEX[(c >> 4) as usize] as char);
            out.push(URI_HEX[(c & 0xF) as usize] as char);
        }
    }
    out
}

fn is_hex(c: u8) -> bool {
    c.is_ascii_hexdigit()
}

fn hex_val(c: u8) -> u8 {
    match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        _ => c - b'A' + 10,
    }
}

/// `xmlURIUnescapeString` (2.11.9 uri.c:1630) with `len = 0` (the whole string)
/// and no target buffer. The `%XX` branch needs `len > 2`, i.e. at least THREE
/// bytes still UNPROCESSED — so a trailing `%4` is copied literally.
fn uri_unescape(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    let mut len = s.len();
    while len > 0 {
        if len > 2 && s[i] == b'%' && is_hex(s[i + 1]) && is_hex(s[i + 2]) {
            out.push(hex_val(s[i + 1]) * 16 + hex_val(s[i + 2]));
            i += 3;
            len -= 3;
        } else {
            out.push(s[i]);
            i += 1;
            len -= 1;
        }
    }
    out
}

/// `xmlCheckUTF8` (xmlstring.c:893) — the LENIENT validity check libxslt uses
/// before it keeps an unescaped URI: 1..4 bytes, every continuation byte
/// `10xxxxxx`, no range or overlong check. A truncated sequence (the C reads the
/// NUL, which is not `10xxxxxx`) fails, exactly like reading past the end here.
fn check_utf8(b: &[u8]) -> bool {
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let len = if c & 0x80 == 0x00 {
            1
        } else if c & 0xe0 == 0xc0 {
            2
        } else if c & 0xf0 == 0xe0 {
            3
        } else if c & 0xf8 == 0xf0 {
            4
        } else {
            return false;
        };
        for k in 1..len {
            match b.get(i + k) {
                Some(&x) if x & 0xc0 == 0x80 => {}
                _ => return false,
            }
        }
        i += len;
    }
    true
}

/// The `str_len <= 0` / invalid-UTF-8 early return shared by encode-uri,
/// decode-uri and padding (`xmlXPathReturnEmptyString`).
fn empty_string() -> Value {
    Value::Str(String::new())
}

/// The encoding argument's check, shared by encode-uri (:244-254) and
/// decode-uri (:294-304): `xmlUTF8Strlen(tmp) != 5 || xmlStrcmp(tmp, "UTF-8")`.
///
/// The C's "answer" here is the EMPTY STRING — but that early return never pops
/// the arguments still on the XPath stack, so libxml2's post-call check
/// (`ctxt->valueNr != frame + 1`, 2.11.9 xpath.c:13197) raises
/// `XPATH_STACK_ERROR` and the transform FAILS instead (oracle-probed:
/// `str:encode-uri('a b', true(), 'utf-8')` and `str:decode-uri('a b', 'Utf-8')`
/// both end with "XPath evaluation returned no result."; the 'UTF-8' form
/// answers fine). xalan/exslt-strings strings6 and strings9 hold exactly those
/// shapes — they only "passed" before because BOTH sides failed.
fn encoding_argument(enc: &Value, tree: &dyn Tree) -> Result<(), EvalError> {
    let enc = enc.as_string(&|n: NodeRef| tree.string_value(n));
    if enc.chars().count() != 5 || enc != "UTF-8" {
        return Err(EvalError::StackError);
    }
    Ok(())
}

/// `exsltStrEncodeUriFunction` (strings.c:235-275). ARITY 2..3 (:239); the
/// THIRD argument is the encoding and MUST be exactly "UTF-8" (:244-254 — see
/// [`encoding_argument`], which FAILS the run). `escape_all` (:256) picks the
/// exception list (:270): `-_.!~*'()` when true, `-_.!~*'();/?:@&=+$,[]` when
/// false. An empty string answers empty (:261-268).
fn str_encode_uri(args: &[Value], tree: &dyn Tree) -> Result<Value, EvalError> {
    if args.len() < 2 || args.len() > 3 {
        return Err(EvalError::EngineInvalidArity);
    }
    if let Some(enc) = args.get(2) {
        encoding_argument(enc, tree)?;
    }
    let escape_all = args[1].as_boolean();
    let s = args[0].as_string(&|n: NodeRef| tree.string_value(n));
    if s.is_empty() {
        return Ok(empty_string());
    }
    let list: &[u8] = if escape_all {
        b"-_.!~*'()"
    } else {
        b"-_.!~*'();/?:@&=+$,[]"
    };
    Ok(Value::Str(uri_escape_str(&s, list)))
}

/// `exsltStrDecodeUriFunction` (strings.c:285-332). ARITY 1..2 (:289), same
/// encoding check (:294-304 — [`encoding_argument`], which FAILS the run). The
/// unescaped bytes must pass `xmlCheckUTF8` (:319) or the WHOLE result is thrown
/// away for an empty string — libxslt's own FIXME (:320-321) says so.
///
/// DIVERGENCE (recorded, unobservable): `check_utf8` accepts sequences Rust's
/// UTF-8 validator rejects (overlong forms, surrogates), and `Value::Str` is a
/// `String`, so such a result is lossy here. No corpus shape produces one.
fn str_decode_uri(args: &[Value], tree: &dyn Tree) -> Result<Value, EvalError> {
    if args.is_empty() || args.len() > 2 {
        return Err(EvalError::EngineInvalidArity);
    }
    let sv = &|n: NodeRef| tree.string_value(n);
    if let Some(enc) = args.get(1) {
        encoding_argument(enc, tree)?;
    }
    let s = args[0].as_string(sv);
    if s.is_empty() {
        return Ok(empty_string());
    }
    let bytes = uri_unescape(s.as_bytes());
    if !check_utf8(&bytes) {
        return Ok(empty_string());
    }
    Ok(Value::Str(String::from_utf8_lossy(&bytes).into_owned()))
}

/// `exsltStrPaddingFunction` (strings.c:342-412). ARITY 1..2; the SECOND
/// argument is the padding string, defaulting to one SPACE (:369-372) — and an
/// EMPTY explicit string takes that same default (:361 `str_len <= 0`). The
/// count is capped at 100000, NaN/negative → 0 (:375-382), and `number <= 0`
/// answers the empty string (:384-388). The loop (:398-405) appends the whole
/// padding string while `number >= str_len` (str_len is a CHARACTER count) and
/// then a prefix of the remaining `number` characters.
fn str_padding(args: &[Value], tree: &dyn Tree) -> Result<Value, EvalError> {
    if args.is_empty() || args.len() > 2 {
        return Err(EvalError::EngineInvalidArity);
    }
    let sv = &|n: NodeRef| tree.string_value(n);
    let mut str_ = String::new();
    let mut str_len = 0usize;
    if args.len() == 2 {
        str_ = args[1].as_string(sv);
        str_len = str_.chars().count();
    }
    let floatval = args[0].as_number(sv);
    if str_len == 0 {
        str_ = " ".to_string();
        str_len = 1;
    }
    let number: i64 = if floatval.is_nan() || floatval < 0.0 {
        0
    } else if floatval >= 100000.0 {
        100000
    } else {
        floatval as i64
    };
    if number <= 0 {
        return Ok(empty_string());
    }
    let mut out = String::with_capacity(number as usize);
    let mut n = number;
    while n >= str_len as i64 {
        out.push_str(&str_);
        n -= str_len as i64;
    }
    if n > 0 {
        out.push_str(utf8_strndup(&str_, n as usize));
    }
    Ok(Value::Str(out))
}

/// `exsltStrAlignFunction` (strings.c:422-488). ARITY 2..3; the THIRD argument
/// is the alignment and NULL means "left" (:431-434, `xmlStrEqual(NULL, …)` is
/// false). Lengths are CHARACTER counts. Equal lengths return `str` unchanged
/// (:452); a longer `str` is truncated to `padding_l` characters (:459-460);
/// otherwise "right" prefixes `padding_l - str_l` characters of the padding,
/// "center" splits the gap in half with the extra character going RIGHT
/// (`left = (padding_l - str_l) / 2`, :466), and anything else (including the
/// NULL alignment) appends the padding tail (:474-480).
fn str_align(args: &[Value], tree: &dyn Tree) -> Result<Value, EvalError> {
    if args.len() < 2 || args.len() > 3 {
        return Err(EvalError::EngineInvalidArity);
    }
    let sv = &|n: NodeRef| tree.string_value(n);
    let alignment = args.get(2).map(|v| v.as_string(sv));
    let padding = args[1].as_string(sv);
    let s = args[0].as_string(sv);
    let str_l = s.chars().count();
    let padding_l = padding.chars().count();
    if str_l == padding_l {
        return Ok(Value::Str(s));
    }
    if str_l > padding_l {
        return Ok(Value::Str(utf8_strndup(&s, padding_l).to_string()));
    }
    let mut out = String::with_capacity(padding_l);
    match alignment.as_deref() {
        Some("right") => {
            out.push_str(utf8_strndup(&padding, padding_l - str_l));
            out.push_str(&s);
        }
        Some("center") => {
            let left = (padding_l - str_l) / 2;
            out.push_str(utf8_strndup(&padding, left));
            out.push_str(&s);
            out.push_str(&padding[utf8_size(&padding, left + str_l)..]);
        }
        // NULL alignment, "left", or anything else.
        _ => {
            out.push_str(&s);
            out.push_str(&padding[utf8_size(&padding, str_l)..]);
        }
    }
    Ok(Value::Str(out))
}

/// `exsltStrConcatFunction` (strings.c:500-544). ARITY exactly 1 (:505) and the
/// argument must be a node-set OR a result tree fragment (:510,
/// `xmlXPathStackIsNodeSet` — xpathInternals.h:202-205); anything else is
/// `XPATH_INVALID_TYPE`. An empty set answers the empty string (:517-521),
/// otherwise every node contributes `xmlXPathCastNodeToString` =
/// `xmlNodeGetContent` (:533, 2.11.9 xpath.c:5701).
fn str_concat(args: &[Value], tree: &dyn Tree) -> Result<Value, EvalError> {
    if args.len() != 1 {
        return Err(EvalError::EngineInvalidArity);
    }
    let ns = match &args[0] {
        Value::Nodes(ns) | Value::Rtf(ns) => ns,
        _ => return Err(EvalError::EngineInvalidType),
    };
    if ns.is_empty() {
        return Ok(empty_string());
    }
    let mut out = String::new();
    for &n in ns {
        out.push_str(&tree.string_value(n));
    }
    Ok(Value::Str(out))
}

/// `xmlXPathPopNodeSet` (2.11.9 xpath.c:2979): the argument must be a
/// node-set OR a result tree fragment — `xmlXPathStackIsNodeSet`
/// (xpathInternals.h:202-205) accepts `XPATH_NODESET` **and**
/// `XPATH_XSLT_TREE` — anything else raises `XPATH_INVALID_TYPE`
/// (`xmlXPathSetTypeError`, 2.11.9 xpath.c:2989) — and that macro PRINTS the
/// table line, so this code raises [`EvalError::EngineInvalidType`] here.
/// Every caller in this file pops through the C's `xmlXPathPopNodeSet` (sets.c
/// all six, math.c, date.c's `sum`), so the shared helper needs no per-caller
/// flag. An RTF's node-set is its ONE fragment-root ref
/// (`xmlXPathNewValueTree`, libxslt variables.c:997 / functions.c:795), so
/// [`Value::Rtf`] contributes exactly that vector.
fn pop_node_set(arg: &Value) -> Result<&Vec<NodeRef>, EvalError> {
    match arg {
        Value::Nodes(ns) | Value::Rtf(ns) => Ok(ns),
        _ => Err(EvalError::EngineInvalidType),
    }
}

/// Node-set containment — `xmlXPathNodeSetContains` (2.11.9 xpath.c:3583).
/// For namespace nodes the C compares `(next, prefix)` instead of the raw
/// pointer (two duplicates of one declaration under one collecting element
/// are distinct mallocs); our [`NodeRef`] already carries that identity —
/// `ns_owner` IS `ns->next`, so same declaration + same collector
/// ⟺ equal refs, and the two rules agree on every reachable shape. (Only
/// `set:leading()` and `set:trailing()` look for the copy itself: [`stops_at`].)
fn contains(nodes: &[NodeRef], value: &NodeRef) -> bool {
    nodes.iter().any(|c| c == value)
}

/// `xmlXPathDifference` (2.11.9 xpath.c:4409) — nodes1 minus nodes2, in
/// nodes1's document order. An EMPTY nodes2 returns nodes1 ITSELF (sets.c:42-43
/// skips the free when `ret == arg1`; the clone is unobservable). `AddUnique`
/// does NOT dedup (:2845 "optimized version when we are sure the node is not
/// already in the set") — node-sets arrive duplicate-free, so a plain push
/// matches.
fn sets_difference(arg1: &[NodeRef], arg2: &[NodeRef]) -> Result<Value, EvalError> {
    if arg2.is_empty() {
        return Ok(Value::Nodes(arg1.to_vec()));
    }
    let mut ret = Vec::new();
    for &cur in arg1 {
        if !contains(arg2, &cur) {
            ret.push(cur);
        }
    }
    Ok(Value::Nodes(ret))
}

/// `xmlXPathIntersection` (2.11.9 xpath.c:4447) — the nodes of nodes1 that
/// are ALSO in nodes2, in nodes1's order. An empty operand yields an empty
/// NEW set (:4455-4460 — the loop degenerates to the same answer).
fn sets_intersection(arg1: &[NodeRef], arg2: &[NodeRef]) -> Result<Value, EvalError> {
    let mut ret = Vec::new();
    for &cur in arg1 {
        if contains(arg2, &cur) {
            ret.push(cur);
        }
    }
    Ok(Value::Nodes(ret))
}

/// `xmlXPathDistinctSorted` (2.11.9 xpath.c:4483) — the FIRST node of each
/// distinct STRING VALUE (`xmlXPathCastNodeToString` = `xmlNodeGetContent`,
/// :5701), in the input's document order. The dedup key is the string value,
/// NOT node identity: two different nodes with the same content collapse to
/// the first. An empty input returns the input itself (:4489-4490).
fn sets_distinct(ns: &[NodeRef], tree: &dyn Tree) -> Result<Value, EvalError> {
    if ns.is_empty() {
        return Ok(Value::Nodes(ns.to_vec()));
    }
    let mut seen = std::collections::HashSet::new();
    let mut ret = Vec::new();
    for &cur in ns {
        // :4500 — xmlHashLookup on the string value; HashSet::insert is the
        // same "not seen before" test.
        if seen.insert(tree.string_value(cur)) {
            ret.push(cur);
        }
    }
    Ok(Value::Nodes(ret))
}

/// `xmlXPathHasSameNodes` (2.11.9 xpath.c:4554) — true iff the two sets share
/// at least one node; an empty operand is false (:4560-4562).
fn sets_has_same_node(arg1: &[NodeRef], arg2: &[NodeRef]) -> Result<Value, EvalError> {
    if arg1.is_empty() || arg2.is_empty() {
        return Ok(Value::Bool(false));
    }
    Ok(Value::Bool(arg1.iter().any(|cur| contains(arg2, cur))))
}

/// Whether `set:leading()` and `set:trailing()` stop at this node. Each node-set of the original has its own copies
/// of namespace nodes, and it looks for the same copy (xpath.c:4603, :4707), so it goes on to the end.
fn stops_at(node: NodeRef) -> bool {
    fixed() || node.ns_owner.is_none()
}

/// `xmlXPathNodeLeadingSorted` (2.11.9 xpath.c:4584) via sets.c:198-199 —
/// the nodes of `nodes` that PRECEDE `node` (its FIRST ref, arg2[0]), in
/// document order. An empty arg2 returns `nodes` itself (sets.c:191-197);
/// `node` absent from `nodes` (or `nodes` empty) yields an EMPTY set
/// (:4595-4597). The loop breaks at the first ref equal to `node` (:4603 —
/// pointer-strict in the C; see [`contains`] for the ns nuance).
fn sets_leading(nodes: &[NodeRef], arg2: &[NodeRef]) -> Result<Value, EvalError> {
    if arg2.is_empty() {
        return Ok(Value::Nodes(nodes.to_vec()));
    }
    let node = arg2[0];
    if nodes.is_empty() || !contains(nodes, &node) {
        return Ok(Value::Nodes(Vec::new()));
    }
    let mut ret = Vec::new();
    let stops = stops_at(node);
    for &cur in nodes {
        if stops && cur == node {
            break;
        }
        ret.push(cur);
    }
    Ok(Value::Nodes(ret))
}

/// `xmlXPathNodeTrailingSorted` (2.11.9 xpath.c:4690) via sets.c:243-244 —
/// the nodes of `nodes` that FOLLOW `node`, returned in DOCUMENT order: the C
/// collects them from the END backwards (:4705-4710) and then sorts the result
/// (:4712, bug 413451). Reversing the collected tail is exactly that sort
/// (the input is document-ordered). Same empty/absent rules as leading.
fn sets_trailing(nodes: &[NodeRef], arg2: &[NodeRef], tree: &dyn Tree) -> Result<Value, EvalError> {
    if arg2.is_empty() {
        return Ok(Value::Nodes(nodes.to_vec()));
    }
    let node = arg2[0];
    if nodes.is_empty() || !contains(nodes, &node) {
        return Ok(Value::Nodes(Vec::new()));
    }
    let mut ret = Vec::new();
    let stops = stops_at(node);
    for &cur in nodes.iter().rev() {
        if stops && cur == node {
            break;
        }
        ret.push(cur);
    }
    if fixed() {
        ret.reverse();
    } else {
        // Namespaces keep the wrong order, because the original's order has none for them.
        safexslt_xpath::eval::sort_nodes(tree, &mut ret);
    }
    Ok(Value::Nodes(ret))
}

/// `exsltObjectTypeFunction` (libexslt/common.c:64-103) — the name of the
/// argument's XPath type. The C switches on `obj->type`:
///
/// | libxml2 type      | our [`Value`]      | answer     |
/// |-------------------|--------------------|------------|
/// | `XPATH_STRING`    | `Str`              | `string`   |
/// | `XPATH_NUMBER`    | `Number`           | `number`   |
/// | `XPATH_BOOLEAN`   | `Bool`             | `boolean`  |
/// | `XPATH_NODESET`   | `Nodes`            | `node-set` |
/// | `XPATH_XSLT_TREE` | `Rtf`        | `RTF`      |
/// | `XPATH_USERS`     | —                  | `external` |
///
/// `XPATH_USERS` becomes reachable : libexslt's `saxon:expression`
/// stores a compiled XPath expression in it (saxon.c:78-118 →
/// [`Value::External`]), so `object-type.1`'s last line prints "external"
/// (:91-92). The C's `default` arm (`object-type() invalid arg` +
/// `XPATH_INVALID_TYPE`, :94-99) still has no counterpart — no value we produce
/// reaches it, and it would be a PLAIN raise anyway: common.c:97 assigns
/// `ctxt->error` directly, so it prints no table line. ARITY is
/// `xmlXPathSetArityError` (:68-71) — the ENGINE twin, NOT
/// [`ExtFunction::NodeSet`]'s marker: libxslt's own `node-set` assigns
/// `ctxt->error` directly (extra.c:133/141) and prints nothing.
fn object_type(args: &[Value]) -> Result<Value, EvalError> {
    if args.len() != 1 {
        return Err(EvalError::EngineInvalidArity);
    }
    Ok(Value::Str(match &args[0] {
        Value::Str(_) => "string".to_string(),
        Value::Number(_) => "number".to_string(),
        Value::Bool(_) => "boolean".to_string(),
        Value::Nodes(_) => "node-set".to_string(),
        Value::Rtf(_) => "RTF".to_string(),
        Value::External(_) => "external".to_string(),
    }))
}

/// `xmlXPathCastNodeToNumber` (2.11.9 xpath.c:4556 → :4532): parse the node's
/// string-value. An empty/blank string is NAN (`parse_number("")` = NAN), which
/// is exactly what the math functions test for.
fn node_number(n: NodeRef, tree: &dyn Tree) -> f64 {
    parse_number(&tree.string_value(n))
}

/// `exsltMathMin`/`exsltMathMax` (math.c:29-46 / :98-115). Both pop a node-set
/// (`xmlXPathPopNodeSet`, 2.11.9 xpath.c:2123 — a node-set OR an RTF, else
/// `XPATH_INVALID_TYPE`), take EVERY node's number, and answer NAN when the set
/// is empty or ANY node is NAN. `is_max` picks the comparison (`cur > ret` for
/// max, `cur < ret` for min). The nodes arrive in DOCUMENT ORDER (the engine
/// sorts every function argument), so no re-sort is needed. The C's
/// `value->user`/`boolval` juggling (:68-72, :137-141) only defers an RTF's
/// free — memory-only, unobservable.
///
/// The C SPLITS the two wrappers' arity marker, so this shared
/// helper needs a per-function one — `is_max` IS that flag. `exsltMathMaxFunction`
/// (math.c:129-132) raises through `xmlXPathSetArityError`, which IS
/// [`EvalError::EngineInvalidArity`]; `exsltMathMinFunction` (math.c:61-65) logs
/// `math:min: invalid number of arguments` through `xsltGenericError` and then
/// assigns `ctxt->error` DIRECTLY, which prints NO table line. The type arm below is shared and
/// safe: both wrappers pop
/// through `xmlXPathPopNodeSet`.
fn math_extremum(args: &[Value], tree: &dyn Tree, is_max: bool) -> Result<Value, EvalError> {
    if args.len() != 1 {
        if is_max {
            return Err(EvalError::EngineInvalidArity);
        }
        crate::runtime::bare_generic_line("math:min: invalid number of arguments");
        return Err(EvalError::InvalidArity);
    }
    let ns = pop_node_set(&args[0])?;
    if ns.is_empty() {
        return Ok(Value::Number(f64::NAN));
    }
    let mut ret = node_number(ns[0], tree);
    if ret.is_nan() {
        return Ok(Value::Number(f64::NAN));
    }
    for &n in &ns[1..] {
        let cur = node_number(n, tree);
        if cur.is_nan() {
            return Ok(Value::Number(f64::NAN));
        }
        if (is_max && cur > ret) || (!is_max && cur < ret) {
            ret = cur;
        }
    }
    Ok(Value::Number(ret))
}

/// `exsltMathHighest`/`exsltMathLowest` (math.c:165-196 / :245-276). Both pop a
/// node-set and collect the nodes whose number EQUALS the running extreme, in
/// iteration order. `xmlXPathNodeSetAddUnique` (2.11.9 xpath.c:2845) APPENDS
/// (no dedup, no sort in 2.11.9), so equal-valued nodes all accumulate; a
/// STRICTLY larger (highest) / smaller (lowest) value EMPTIES the set and
/// restarts; ANY NAN empties it and stops. An empty input, or a NAN first node,
/// yields an EMPTY set (not NAN — the C returns the empty node-set). The C's
/// `EmptyNodeSet`/`xmlXPathNodeSetFreeNodes` churn is memory-only.
fn math_extreme_nodes(args: &[Value], tree: &dyn Tree, is_max: bool) -> Result<Value, EvalError> {
    if args.len() != 1 {
        return Err(EvalError::EngineInvalidArity);
    }
    let ns = pop_node_set(&args[0])?;
    let mut ret: Vec<NodeRef> = Vec::new();
    if ns.is_empty() {
        return Ok(Value::Nodes(ret));
    }
    let mut extreme = node_number(ns[0], tree);
    if extreme.is_nan() {
        return Ok(Value::Nodes(ret));
    }
    ret.push(ns[0]);
    for &n in &ns[1..] {
        let cur = node_number(n, tree);
        if cur.is_nan() {
            ret.clear();
            return Ok(Value::Nodes(ret));
        }
        let beats = if is_max { cur > extreme } else { cur < extreme };
        if beats {
            extreme = cur;
            ret.clear();
            ret.push(n);
        } else if cur == extreme {
            ret.push(n);
        }
        // else: strictly on the wrong side — skipped (the C's `continue`).
    }
    Ok(Value::Nodes(ret))
}

// ----------------------------------------------------------------------
// The EXSLT math module's fourteen SCALAR functions (libexslt/
// math.c). Every one pops its arguments with `xmlXPathPopNumber` /
// `xmlXPathPopString` (2.11.9 xpath.c:2074 / :2099): a NUMBER passes through,
// anything else is cast (`xmlXPathCastToNumberInternal` :1930 — a node-set or
// RTF parses the FIRST node's string-value, a string parses, a bool is 1/0, an
// XPATH_USERS is NaN). [`Value::as_number`] / [`Value::as_string`] are exactly
// those casts, and [`Evaluator::eval_args`] has already sorted every node-set
// argument into document order, so `first()` is the C's first node.
// ----------------------------------------------------------------------

/// `xmlXPathPopNumber` for one argument (xpath.c:2074): the value's number cast.
fn pop_number(arg: &Value, tree: &dyn Tree) -> f64 {
    arg.as_number(&|n: NodeRef| tree.string_value(n))
}

/// `xmlXPathPopString` for one argument (xpath.c:2099): the value's string cast.
fn pop_string(arg: &Value, tree: &dyn Tree) -> String {
    arg.as_string(&|n: NodeRef| tree.string_value(n))
}

/// Convert a [`crate::exslt_date::DateResult`] to the XPath value the C returns:
/// `Num` → `xmlXPathReturnNumber`, `Str` → `xmlXPathReturnString` /
/// `xmlXPathReturnEmptyString`, `Bool` → `xmlXPathNewBoolean` (leap-year).
fn date_result_to_value(res: crate::exslt_date::DateResult) -> Value {
    match res {
        crate::exslt_date::DateResult::Num(n) => Value::Number(n),
        crate::exslt_date::DateResult::Str(s) => Value::Str(s),
        crate::exslt_date::DateResult::Bool(b) => Value::Bool(b),
    }
}

/// The shared shape of the 18 dates-and-times functions that take 0 or 1 string
/// argument (date.c:3252 `nargs > 1` → arity error; `nargs == 1` pops a string,
/// `nargs == 0` → the current date/time). `f` is the ported date.c routine.
fn date_fn1(
    args: &[Value],
    tree: &dyn Tree,
    f: impl FnOnce(Option<&str>) -> crate::exslt_date::DateResult,
) -> Result<Value, EvalError> {
    if args.len() > 1 {
        return Err(EvalError::EngineInvalidArity);
    }
    let arg = if args.is_empty() {
        None
    } else {
        Some(pop_string(&args[0], tree))
    };
    Ok(date_result_to_value(f(arg.as_deref())))
}

/// The unary scalar wrappers — `exsltMathAbs/Sqrt/Log/Sin/Cos/Tan/Asin/Acos/
/// Atan/Exp` (math.c:500-1016). Each pops ONE number, answers NAN when the
/// argument is NAN (`xmlXPathIsNaN`), else the libm call. The libm call itself
/// already yields NAN/Infinity for out-of-domain inputs (sqrt(-1), log(-1),
/// asin(2)), exactly as Rust's `f64` methods do, so the explicit NAN test only
/// propagates a NAN argument. `f` is the libm function (Rust's std maps these
/// to the system libm, the same one the oracle's MSVC CRT uses).
fn math_unary(args: &[Value], tree: &dyn Tree, f: impl Fn(f64) -> f64) -> Result<Value, EvalError> {
    if args.len() != 1 {
        return Err(EvalError::EngineInvalidArity);
    }
    let num = pop_number(&args[0], tree);
    if num.is_nan() {
        return Ok(Value::Number(f64::NAN));
    }
    Ok(Value::Number(f(num)))
}

/// The binary scalar wrappers — `exsltMathPower` / `exsltMathAtan2` (math.c:
/// 588-624 / :939-976). Each pops TWO numbers and answers NAN when EITHER is
/// NAN. The C pops the LAST argument first (stack top), but there are no side
/// effects between the pops, so the order is unobservable and both
/// are read here in source order. `f(base, exponent)` = `pow`, `f(y, x)` =
/// `atan2` — the first source argument is the one the C calls the base / y.
fn math_binary(
    args: &[Value],
    tree: &dyn Tree,
    f: impl Fn(f64, f64) -> f64,
) -> Result<Value, EvalError> {
    if args.len() != 2 {
        return Err(EvalError::EngineInvalidArity);
    }
    let a = pop_number(&args[0], tree);
    let b = pop_number(&args[1], tree);
    if a.is_nan() || b.is_nan() {
        return Ok(Value::Number(f64::NAN));
    }
    Ok(Value::Number(f(a, b)))
}

/// The seven named constants — `EXSLT_PI` … `EXSLT_SQRT1_2` (math.c:317-329).
/// The names are matched EXACTLY (case-sensitive, `xmlStrEqual`); note the C's
/// own typo "SQRRT2" (three R's) is the real name.
const EXSLT_PI: &str = "3.1415926535897932384626433832795028841971693993751";
const EXSLT_E: &str = "2.71828182845904523536028747135266249775724709369996";
const EXSLT_SQRT2: &str = "1.41421356237309504880168872420969807856967187537694";
const EXSLT_LN2: &str = "0.69314718055994530941723212145817656807550013436025";
const EXSLT_LN10: &str = "2.30258509299404568402";
const EXSLT_LOG2E: &str = "1.4426950408889634074";
const EXSLT_SQRT1_2: &str = "0.70710678118654752440";

/// A constant of `math:constant`, given as text, rounded to `digits` digits.
///
/// libxslt cuts the text instead, and counts the point and a zero in front of it as digits.
pub fn constant_with_digits(constant: &str, digits: f64) -> f64 {
    let number: f64 = constant.parse().unwrap_or(f64::NAN);
    // 17 digits name every number.
    if digits >= 17.0 {
        return number;
    }
    let after_the_first = (digits as usize).saturating_sub(1);
    format!("{number:.after_the_first$e}")
        .parse()
        .unwrap_or(number)
}

/// `exsltMathConstant` (math.c:346-418) via `exsltMathConstantFunction`
/// (:428-449). Pops `precision` (the LAST argument — stack top) then `name`
/// (the FIRST); the order is unobservable (no side effects between the pops).
/// NAN when the name is unknown, the precision is NAN, or the precision < 1.
/// Otherwise the constant's digits are truncated to `(int)precision` characters
/// (the whole string when `precision` exceeds its length) and parsed — every
/// constant is ASCII, so the byte slice is character-safe.
fn math_constant(args: &[Value], tree: &dyn Tree) -> Result<Value, EvalError> {
    if args.len() != 2 {
        return Err(EvalError::EngineInvalidArity);
    }
    let precision = pop_number(&args[1], tree);
    let name = pop_string(&args[0], tree);
    if precision.is_nan() || precision < 1.0 {
        return Ok(Value::Number(f64::NAN));
    }
    let full: &str = match name.as_str() {
        "PI" => EXSLT_PI,
        "E" => EXSLT_E,
        "SQRRT2" => EXSLT_SQRT2,
        "LN2" => EXSLT_LN2,
        "LN10" => EXSLT_LN10,
        "LOG2E" => EXSLT_LOG2E,
        "SQRT1_2" => EXSLT_SQRT1_2,
        _ => return Ok(Value::Number(f64::NAN)),
    };
    if fixed() {
        return Ok(Value::Number(constant_with_digits(full, precision)));
    }
    // `len = strlen(const); if (precision <= len) len = (int)precision;` — the
    // cast only runs when `precision <= len <= 52`, so it is always in range.
    let mut len = full.len();
    if precision <= len as f64 {
        len = precision as usize;
    }
    Ok(Value::Number(parse_number(&full[..len])))
}

/// `exsltMathRandom` (math.c:460-467) — the C is `rand() / RAND_MAX`, a number
/// in [0, 1]. The numbers come from the CRT's own generator ([`crate::rng`]), probed against the
/// judge: `srand(seed)` then
/// `state = state * 214013 + 2531011 (mod 2^32)`, `(state >> 16) & 0x7fff`,
/// `RAND_MAX = 32767`. An UNS seeded run is still not reproducible — xsltproc.c:538
/// seeds `time(NULL)` — and a SEEDED one is not comparable either, because the
/// judge burns 12 + (non-"/" templates) `rand()` calls before the first
/// observable value. What this pins is the C's own
/// arithmetic: every value is `k / 32767` in [0, 1].
fn math_random() -> f64 {
    crate::rng::rand() as f64 / crate::rng::RAND_MAX as f64
}

/// The module tables — libxslt's `xsltElementsHash` / `xsltFunctionsHash`
/// (extensions.c), keyed by (URI, local name). A `Vec` with first-match-wins
/// lookup models the hash (libxslt's `xmlHashAdd2` refuses duplicates, so
/// the first registration of a key sticks).
#[derive(Debug, Clone, Default)]
pub struct ExtensionRegistry {
    elements: Vec<(&'static str, &'static str, ExtElement)>,
    functions: Vec<(&'static str, &'static str, ExtFunction)>,
}

impl ExtensionRegistry {
    /// An empty registry — libxslt's state before `xsltInit`.
    pub fn new() -> Self {
        Self::default()
    }

    /// [`xsltRegisterAllExtras`] (extra.c:167), restricted to the elements
    /// and functions implemented in this step (see the module doc). The
    /// registration ORDER mirrors the C (functions first, then elements).
    pub fn with_builtins() -> Self {
        let mut reg = Self::new();
        reg.functions
            .push((XSLT_LIBXSLT_NAMESPACE, "node-set", ExtFunction::NodeSet));
        reg.functions
            .push((XSLT_SAXON_NAMESPACE, "node-set", ExtFunction::NodeSet));
        reg.functions
            .push((XSLT_XT_NAMESPACE, "node-set", ExtFunction::NodeSet));
        reg.elements
            .push((XSLT_LIBXSLT_NAMESPACE, "debug", ExtElement::Debug));
        // extra.c:181-196 — the file-writing elements,
        // in registration order.
        reg.elements
            .push((XSLT_SAXON_NAMESPACE, "output", ExtElement::Document));
        reg.elements
            .push((XSLT_XALAN_NAMESPACE, "write", ExtElement::Document));
        reg.elements
            .push((XSLT_XT_NAMESPACE, "document", ExtElement::Document));
        reg.elements
            .push((XSLT_NAMESPACE, "document", ExtElement::Document));
        // `exsltCommonRegister` (libexslt/common.c:112-124): the common
        // module's `document` ELEMENT (comp = xsltDocumentComp, func =
        // xsltDocumentElem — the same callback as the extras', so it reuses
        // [`ExtElement::Document`]) and its `object-type` function. The module's
        // `node-set` is registered by the XSLT layer instead (see the constant's
        // doc): it needs the transform context.
        reg.elements
            .push((EXSLT_COMMON_NAMESPACE, "document", ExtElement::Document));
        reg.functions.push((
            EXSLT_COMMON_NAMESPACE,
            "object-type",
            ExtFunction::ExslObjectType,
        ));
        // `exsltSetsRegister` (libexslt/sets.c:258-278): the sets
        // module's six functions, in registration order. All pure (no transform
        // context), so they join the static table.
        for (name, func) in [
            ("difference", ExtFunction::ExslSetsDifference),
            ("intersection", ExtFunction::ExslSetsIntersection),
            ("distinct", ExtFunction::ExslSetsDistinct),
            ("has-same-node", ExtFunction::ExslSetsHasSameNode),
            ("leading", ExtFunction::ExslSetsLeading),
            ("trailing", ExtFunction::ExslSetsTrailing),
        ] {
            reg.functions.push((EXSLT_SETS_NAMESPACE, name, func));
        }
        // `exsltStrRegister` (libexslt/strings.c:820-845), in the C's
        // registration order, minus the three functions that BUILD a fragment
        // (tokenize/split/replace — hosted on the XSLT resolver).
        for (name, func) in [
            ("encode-uri", ExtFunction::ExslStrEncodeUri),
            ("decode-uri", ExtFunction::ExslStrDecodeUri),
            ("padding", ExtFunction::ExslStrPadding),
            ("align", ExtFunction::ExslStrAlign),
            ("concat", ExtFunction::ExslStrConcat),
        ] {
            reg.functions.push((EXSLT_STRINGS_NAMESPACE, name, func));
        }
        // `exsltMathRegister` (libexslt/math.c:1028-1083), in the
        // C's registration order: the four NODE-SET functions first (c-1), then
        // the fourteen scalar ones (c-2). All pure (no transform context), so
        // they join the static table.
        for (name, func) in [
            ("min", ExtFunction::ExslMathMin),
            ("max", ExtFunction::ExslMathMax),
            ("highest", ExtFunction::ExslMathHighest),
            ("lowest", ExtFunction::ExslMathLowest),
            ("constant", ExtFunction::ExslMathConstant),
            ("random", ExtFunction::ExslMathRandom),
            ("abs", ExtFunction::ExslMathAbs),
            ("sqrt", ExtFunction::ExslMathSqrt),
            ("power", ExtFunction::ExslMathPower),
            ("log", ExtFunction::ExslMathLog),
            ("sin", ExtFunction::ExslMathSin),
            ("cos", ExtFunction::ExslMathCos),
            ("tan", ExtFunction::ExslMathTan),
            ("asin", ExtFunction::ExslMathAsin),
            ("acos", ExtFunction::ExslMathAcos),
            ("atan", ExtFunction::ExslMathAtan),
            ("atan2", ExtFunction::ExslMathAtan2),
            ("exp", ExtFunction::ExslMathExp),
        ] {
            reg.functions.push((EXSLT_MATH_NAMESPACE, name, func));
        }
        // `exsltDateRegister` (libexslt/date.c:3760-3838): all 25
        // functions, in the C's registration order. The 19 extract/format ones
        // landed, the 6 arithmetic ones (add, add-duration, difference,
        // duration, seconds, sum). All pure (the current-time fallback
        // reads the clock, not the transform context), so they join the static
        // table.
        for (name, func) in [
            ("add", ExtFunction::ExslDateAdd),
            ("add-duration", ExtFunction::ExslDateAddDuration),
            ("date", ExtFunction::ExslDateDate),
            ("date-time", ExtFunction::ExslDateDateTime),
            ("day-abbreviation", ExtFunction::ExslDateDayAbbreviation),
            ("day-in-month", ExtFunction::ExslDateDayInMonth),
            ("day-in-week", ExtFunction::ExslDateDayInWeek),
            ("day-in-year", ExtFunction::ExslDateDayInYear),
            ("day-name", ExtFunction::ExslDateDayName),
            (
                "day-of-week-in-month",
                ExtFunction::ExslDateDayOfWeekInMonth,
            ),
            ("difference", ExtFunction::ExslDateDifference),
            ("duration", ExtFunction::ExslDateDuration),
            ("hour-in-day", ExtFunction::ExslDateHourInDay),
            ("leap-year", ExtFunction::ExslDateLeapYear),
            ("minute-in-hour", ExtFunction::ExslDateMinuteInHour),
            ("month-abbreviation", ExtFunction::ExslDateMonthAbbreviation),
            ("month-in-year", ExtFunction::ExslDateMonthInYear),
            ("month-name", ExtFunction::ExslDateMonthName),
            ("second-in-minute", ExtFunction::ExslDateSecondInMinute),
            ("seconds", ExtFunction::ExslDateSeconds),
            ("sum", ExtFunction::ExslDateSum),
            ("time", ExtFunction::ExslTime),
            ("week-in-month", ExtFunction::ExslDateWeekInMonth),
            ("week-in-year", ExtFunction::ExslDateWeekInYear),
            ("year", ExtFunction::ExslDateYear),
        ] {
            reg.functions.push((EXSLT_DATE_NAMESPACE, name, func));
        }
        // `exsltFuncRegister` (libexslt/functions.c:822-837): the
        // module's only ELEMENT is `result`. `function` goes through
        // `xsltRegisterExtModuleTopLevel` (:830) instead, so it is NOT here and
        // `element-available('func:function')` stays false (function.6).
        reg.elements
            .push((EXSLT_FUNCTIONS_NAMESPACE, "result", ExtElement::FuncResult));
        // `xsltRegisterTestModule` (extensions.c:2262-2277), which
        // xsltproc's main calls right after `exsltRegisterAll()`
        // (xsltproc.c:769-770), so these two entries come LAST. The function
        // is registered first (:2270) and the element second (:2273). Both are
        // constant (the module data is just the string "test data"), so no
        // transform context is needed.
        reg.functions
            .push((XSLT_DEFAULT_URL, "test", ExtFunction::Test));
        reg.elements
            .push((XSLT_DEFAULT_URL, "test", ExtElement::Test));
        reg
    }

    /// [`xsltExtModuleElementLookup`] (extensions.c:1736) — the element
    /// registered under `uri`/`name`, or None.
    pub fn lookup_element(&self, uri: &str, name: &str) -> Option<ExtElement> {
        self.elements
            .iter()
            .find(|(u, n, _)| *u == uri && *n == name)
            .map(|(_, _, e)| *e)
    }

    /// [`xsltExtModuleFunctionLookup`] (extensions.c) — the function
    /// registered under `uri` (None = unprefixed) / `name`, or None.
    pub fn lookup_function(&self, uri: Option<&str>, name: &str) -> Option<&ExtFunction> {
        // An unprefixed call looks up (name, NULL) — every registered
        // function carries a URI, so it can never match (libxslt's
        // xmlHashLookup2 with a NULL URI key).
        let uri = uri?;
        self.functions
            .iter()
            .find(|(u, n, _)| *u == uri && *n == name)
            .map(|(_, _, f)| f)
    }
}

/// The process-wide module tables — libxslt registers the built-in extras
/// ONCE in `xsltInit` (xslt.c:232) and every transform sees the same tables.
/// A `OnceLock` keeps the single-init shape.
static EXTRAS: OnceLock<ExtensionRegistry> = OnceLock::new();

/// The built-in module tables (the same tables `xsltInit` fills).
pub fn extras() -> &'static ExtensionRegistry {
    EXTRAS.get_or_init(ExtensionRegistry::with_builtins)
}

/// The [`FnResolver`] view of the module tables, installed as `funcs` on
/// every evaluator (libxslt resolves prefixed extension calls through the
/// XPath context's registered-function hook — extensions.c:631 fills
/// `funcHash` for the EXSLT modules; the extras land in the same table).
pub struct ExtrasFnResolver;

impl FnResolver for ExtrasFnResolver {
    fn lookup(&self, local: &str, ns_uri: Option<&str>) -> Option<&dyn XsltFunction> {
        extras()
            .lookup_function(ns_uri, local)
            .map(|f| f as &dyn XsltFunction)
    }
}

/// The singleton resolver — a unit struct, so it is const-constructible and
/// every evaluator site shares one instance.
pub static EXTRAS_FN: ExtrasFnResolver = ExtrasFnResolver;

/// The registry KIND one EXSLT name lands in, mirroring libxslt's three
/// process-global hashes (extensions.c:93-95) plus the top-level table
/// (extensions.c:1869 `xsltTopLevelsHash`): a FUNCTION goes in `xsltFunctionsHash`
/// (answered by the XPath resolver), an ELEMENT in `xsltElementsHash` (answered by
/// the element dispatch), and a TOP-LEVEL element in `xsltTopLevelsHash` (answered
/// by `xsltParseStylesheetTop`'s foreign-element road, xslt.c:6202). The only
/// TOP-LEVEL name libexslt registers is `func:function` (functions.c:830-832).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExsltRegKind {
    /// An XPath function — `xsltRegisterExtModuleFunction` (extensions.c:1423).
    Function,
    /// An element — `xsltRegisterExtModuleElement` (extensions.c:1661).
    Element,
    /// A top-level instruction — `xsltRegisterExtModuleTopLevel` (extensions.c:1862).
    TopLevel,
}

/// One EXSLT name a host registers through libexslt's `exslt*Register` entry
/// points: the local name, the namespace URI, and the registry it lands in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExsltRegistration {
    /// The local name, without the namespace prefix.
    pub name: &'static str,
    /// The namespace URI the name is registered under.
    pub uri: &'static str,
    /// Which registry the name lands in (function, element or top-level).
    pub kind: ExsltRegKind,
}

/// The EXSLT functions the XSLT resolver answers DIRECTLY — each builds a result
/// fragment or evaluates an expression, so it needs the transform context and is
/// NOT in the static extras table. Mirrors the resolver's arms in
/// `runtime/functions.rs` (the C sources cited there); keep the two in step.
const RESOLVER_EXSLT_FUNCTIONS: &[(&str, &str)] = &[
    (EXSLT_COMMON_NAMESPACE, "node-set"),
    (EXSLT_STRINGS_NAMESPACE, "tokenize"),
    (EXSLT_STRINGS_NAMESPACE, "split"),
    (EXSLT_STRINGS_NAMESPACE, "replace"),
    (XSLT_SAXON_NAMESPACE, "expression"),
    (XSLT_SAXON_NAMESPACE, "eval"),
    (XSLT_SAXON_NAMESPACE, "evaluate"),
    (XSLT_SAXON_NAMESPACE, "systemId"),
    (XSLT_SAXON_NAMESPACE, "line-number"),
    (EXSLT_CRYPTO_NAMESPACE, "md4"),
    (EXSLT_CRYPTO_NAMESPACE, "md5"),
    (EXSLT_CRYPTO_NAMESPACE, "sha1"),
    (EXSLT_CRYPTO_NAMESPACE, "rc4_encrypt"),
    (EXSLT_CRYPTO_NAMESPACE, "rc4_decrypt"),
    (EXSLT_DYNAMIC_NAMESPACE, "evaluate"),
    (EXSLT_DYNAMIC_NAMESPACE, "map"),
];

/// The list of `xsltproc --dumpextensions` (`xsltDebugDumpExtensions`, extensions.c:2367-2403).
///
/// The real program goes through its hash tables, so its lines come in another order in every process. Here the
/// order is always the same.
pub fn registered_names() -> String {
    let names = exslt_registrations();
    let of = |kind| names.iter().filter(move |entry| entry.kind == kind);
    // xsltproc registers the test module too (extensions.c:2263-2277).
    let test = format!("{{{XSLT_DEFAULT_URL}}}test\n");
    let mut text = String::from("Registered XSLT Extensions\n--------------------------\n");
    for (title, kind, more) in [
        (
            "Registered extension functions",
            ExsltRegKind::Function,
            test.as_str(),
        ),
        (
            "\nRegistered top-level extension elements",
            ExsltRegKind::TopLevel,
            "",
        ),
        (
            "\nRegistered instruction extension elements",
            ExsltRegKind::Element,
            test.as_str(),
        ),
    ] {
        text.push_str(title);
        text.push_str(":\n");
        for entry in of(kind) {
            text.push_str(&format!("{{{}}}{}\n", entry.uri, entry.name));
        }
        text.push_str(more);
    }
    text.push_str("\nRegistered extension modules:\n");
    for uri in [
        XSLT_DEFAULT_URL,
        XSLT_SAXON_NAMESPACE,
        EXSLT_FUNCTIONS_NAMESPACE,
    ] {
        text.push_str(uri);
        text.push('\n');
    }
    text
}

/// Every EXSLT name a host registers — the static extras table's EXSLT entries
/// (the pure functions plus the `document`/`result` elements) together with the
/// resolver's transform-context functions. This is the set libexslt's
/// `exsltRegisterAll` fills for a host, so the capi's per-run registration gate
/// sees the whole module set (an unregistered module goes dark, as in the C).
pub fn exslt_registrations() -> Vec<ExsltRegistration> {
    let mut out: Vec<ExsltRegistration> = Vec::new();
    let reg = extras();
    for (uri, name, _) in &reg.elements {
        if is_exslt_namespace(uri) {
            out.push(ExsltRegistration {
                name,
                uri,
                kind: ExsltRegKind::Element,
            });
        }
    }
    for (uri, name, _) in &reg.functions {
        if is_exslt_namespace(uri) {
            out.push(ExsltRegistration {
                name,
                uri,
                kind: ExsltRegKind::Function,
            });
        }
    }
    for &(uri, name) in RESOLVER_EXSLT_FUNCTIONS {
        out.push(ExsltRegistration {
            name,
            uri,
            kind: ExsltRegKind::Function,
        });
    }
    // `func:function` is the TOP-LEVEL instruction `exsltFuncRegister` registers
    // (functions.c:830-832 `xsltRegisterExtModuleTopLevel`) — the one name
    // `xsltParseStylesheetTop`'s foreign road looks up (xslt.c:6202). It is NOT a
    // function or an element, so it is not in the tables above; it rides its own
    // entry so the registration gate sees the func module registered.
    out.push(ExsltRegistration {
        name: "function",
        uri: EXSLT_FUNCTIONS_NAMESPACE,
        kind: ExsltRegKind::TopLevel,
    });
    out
}

#[cfg(test)]
mod tests;
