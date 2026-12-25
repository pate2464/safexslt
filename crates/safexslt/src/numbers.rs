//! The `xsl:number` engine — the port of libxslt's numbers.c lines
//! 1-887 (`xsltNumberComp` in preproc.c:1390-1506 at compile time, the
//! formatting/level engine at runtime). numbers.c:981-1412 is
//! `xsltFormatNumberConversion` — the `format-number()` function.
//!
//! Ground truth: `third_party/libxslt/libxslt/numbers.c`, `preproc.c`, `templates.c` and libxml2's
//! `xpath.c`/`tree.c` (the namespace-node chaining below). Every quirk the oracle exhibits is
//! ported faithfully; checked against the real one:
//!
//! * `@grouping-size` ABSENT → `groupingCharacter = 0` — grouping is inactive
//!   even when `@grouping-separator` IS present (preproc.c:1494-1496; probe
//!   gsize-absent: `value="1234" grouping-separator="."` → "1234").
//! * An empty `@grouping-separator` → `xsltGetUTF8Char("")` → -1 → 0 → no
//!   grouping.
//! * `@grouping-size` parses with `sscanf "%d"` semantics: leading blanks,
//!   optional sign, digits, stop at the first non-digit — " 3"→3, "+2"→2,
//!   "4x"→4, "abc"→0 (probe gsize-odd; "abc" leaves the memset 0).
//! * An invalid `@level` is warning-only (stderr + `style->warnings++`, the
//!   load does NOT fail); `@level` stays NULL and — with no `@value` — the
//!   compile-time default sets it to "single".
//! * `@format` uses `xsltEvalStaticAttrValueTemplate` semantics: absent →
//!   `has_format=0`, format="" (static empty → the default token); present
//!   without `{` → static; present WITH `{` → dynamic (re-evaluated at
//!   runtime through the AVT machinery — numbers.c:787, the path).
//! * Format-tokenizer quirks: "2" → token '0' width 1
//!   (a non-`1` digit falls into the "other token" arm — it is NOT a digit-one
//!   or digit-zero); "11" → ONE token width 1 (the second '1' is skipped as a
//!   trailing alnum); "01" → width 2; an ALL-zero token ("00") → width RESET
//!   to 1 (numbers.c:416-417).
//! * `level="any"` ALWAYS inserts (even cnt=0 → "0"); a
//!   negative value is clamped to 0 with a stderr error;
//!   `number("abc")` → NaN → "NaN"; -Infinity → 0
//!   (the `< 0.0` clamp fires before the Inf switch).
//! * Namespace nodes reached as the context node are libxml2's XPath DUPLICATES
//!   whose `ns->next` is the PARENT element (xpath.c:2635-2636 + the comment
//!   at :2640-2643) — so the level walks move ns → parent (probe bug-199:
//!   root → "a(1)", foo → "b(2)", bar → "c(3)"). Our tree's ns nodes carry
//!   their element as parent, so `parent()` IS the faithful move.
//! * `count=""` → `xsltCompilePattern` errors (`end == 0`, pattern.c:1971) →
//!   `style->errors++` → the stylesheet LOAD fails.
//!   [`compile_pattern`] already models all three paths.
//!
//! Divergences (recorded, none observable on realistic inputs):
//! * The C's 500-byte decimal buffer-overflow error path (numbers.c:200/210/
//!   :224 — "Internal buffer size exceeded") needs a format token of ~498
//!   consecutive zeros; our [`format_decimal`] builds a `Vec` and cannot
//!   overflow. Same for the C's `int` cast of an overflowing `sscanf` (we
//!   clamp to the i32 range like glibc).
//! * `xsltCheckInstructionElement` (preproc.c:2263-2265) can only fail inside a func:function body
//!   whose functions URI is not in `extInfos`; the walk over the bodies handles that and records the placement pair AND
//!   the failing `@count`/`@from` payload of one `xsl:number` in dispatch order (placement pair
//!   FIRST, then the pattern payload). Template and global bodies keep the old shape: their parent
//!   chain always reaches `xsl:template` / `xsl:variable`.
//! * The pattern-match cache clearing (numbers.c:863-871) — our engine has
//!   no cache, so there is nothing to clear.
//! * The C's `@lang` / `@letter-value` reads are stderr/warning-only NO-OPs
//!   (XSLT_TODO). It records `@letter-value`'s three
//!   `style->warnings++` arms (preproc.c:1467/1472/1477); `@lang` increments NO
//!   counter and prints only its own (unmatchable XSLT_TODO path) line, so the
//!   read stays skipped (stderr is not compared).
//! * A non-duplicate namespace node (parse-tree style, `ns->next` = the next
//!   nsDef-chain entry) would move differently in C; xsl:number never sees one
//!   (the context node comes from an XPath node-set, which duplicates ns
//!   nodes), so the parent move is exact for every reachable case.

use crate::Error;
use crate::compile::{
    CompileDiag, DecimalFormat, DiagSeverity, DiagSink, XSLT_NS, cns_prop, diag_at_url,
};
use crate::matcher::{KeyResolver, MatchResult, test_comp_match_list_keys};
use crate::pattern::{CompiledPattern, PatOp, compile_pattern, null_pattern_diag};
use crate::tree::{Document, NodeId};
use safexslt_xpath::chvalid::{is_digit, is_letter};
use safexslt_xpath::eval::{EvalError, FnResolver, Kind, Tree, VarResolver, beside};
use safexslt_xpath::mode::fixed;

/// `MAX_TOKENS` (numbers.c:42) — the format-token cap.
const MAX_TOKENS: usize = 1024;
/// `DEFAULT_SEPARATOR` (numbers.c:40).
const DEFAULT_SEPARATOR: &str = ".";
/// `alpha_upper_list` / `alpha_lower_list` (numbers.c:61-62).
const ALPHA_UPPER: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const ALPHA_LOWER: &[u8] = b"abcdefghijklmnopqrstuvwxyz";

/// The 'A'/'a'/'I'/'i' token codepoints (numbers.c:543-555) — const patterns
/// (an `as` cast is not a pattern).
const TOKEN_ALPHA_UPPER: u32 = 'A' as u32;
const TOKEN_ALPHA_LOWER: u32 = 'a' as u32;
const TOKEN_ROMAN_UPPER: u32 = 'I' as u32;
const TOKEN_ROMAN_LOWER: u32 = 'i' as u32;

/// `default_token` (numbers.c:63-67) — used when the format has NO tokens.
fn default_token() -> FormatToken {
    FormatToken {
        separator: Some(DEFAULT_SEPARATOR.to_string()),
        token: '0' as u32,
        width: 1,
    }
}

/// `xsltIsDigitZero` (numbers.c:146-164) — the XML 1.0 Digit zeros of the 14
/// scripts libxslt knows. `IS_DIGIT_ONE(x)` = `IS_DIGIT_ZERO(x - 1)`
/// (numbers.c:144); the wrapping subtraction keeps the C's `int` behaviour for
/// x = 0 (no match).
fn is_digit_zero(ch: u32) -> bool {
    matches!(
        ch,
        0x0030
            | 0x0660
            | 0x06F0
            | 0x0966
            | 0x09E6
            | 0x0A66
            | 0x0AE6
            | 0x0B66
            | 0x0C66
            | 0x0CE6
            | 0x0D66
            | 0x0E50
            | 0x0ED0
            | 0x0F20
    )
}

/// `IS_DIGIT_ONE` (numbers.c:144).
fn is_digit_one(ch: u32) -> bool {
    is_digit_zero(ch.wrapping_sub(1))
}

/// `xsltIsLetterDigit` (numbers.c:124-128): `xmlIsBaseCharQ ||
/// xmlIsIdeographicQ || xmlIsDigitQ` — [`is_letter`] OR [`is_digit`] from the
/// character tables (the same predicates libxml2 uses).
fn is_letter_digit(c: char) -> bool {
    is_letter(c) || is_digit(c)
}

/// One format token — `xsltFormatToken` (numbers.c:46-50). `separator` is the
/// non-alnum run BETWEEN this token and the previous one (C: `tokens[i].separator`
/// for i > 0; `tokens[0].separator` stays NULL → [`insert_numbers`] falls back
/// to [`DEFAULT_SEPARATOR`]).
#[derive(Debug, Clone, PartialEq)]
pub struct FormatToken {
    pub separator: Option<String>,
    /// The token codepoint: '0' (decimal, used as `digit_zero`), 'A'/'a'
    /// (alpha), 'I'/'i' (roman), or a digit-zero codepoint of a non-Latin
    /// script (bug-219: ٠١ → token 0x0660).
    pub token: u32,
    pub width: usize,
}

/// The tokenized format — `xsltFormat` (numbers.c:52-59).
#[derive(Debug, Clone, PartialEq)]
pub struct Format {
    pub start: Option<String>,
    pub tokens: Vec<FormatToken>,
    pub end: Option<String>,
}

/// `xsltNumberFormatTokenize` (numbers.c:363-463) — char-space port (the
/// strings are valid UTF-8; `xsltGetUTF8CharZ` reads the codepoint at `ix`,
/// 0 at the end). `at()` mirrors the C's read-past-the-end-yields-0, and the
/// invariant "val ⟺ at(ix)" lets the skip loops read `at(ix)` directly.
pub fn tokenize_format(format: &str) -> Format {
    let chars: Vec<char> = format.chars().collect();
    let len = chars.len();
    let at = |i: usize| -> char { if i < len { chars[i] } else { '\0' } };
    let mut ix = 0usize;
    let mut start: Option<String> = None;
    let mut end: Option<String> = None;
    let mut tokens: Vec<FormatToken> = Vec::new();

    // The leading non-alphanumeric run (numbers.c:379-385).
    while !is_letter_digit(at(ix)) {
        if at(ix) == '\0' {
            break;
        }
        ix += 1;
    }
    if ix > 0 {
        start = Some(chars[..ix].iter().collect());
    }

    // Up to MAX_TOKENS tokens (numbers.c:388-462).
    while tokens.len() < MAX_TOKENS {
        if at(ix) == '\0' {
            break;
        }
        // The separator of token i > 0 is the PREVIOUS iteration's end run
        // (numbers.c:397-400).
        let separator = if tokens.is_empty() { None } else { end.take() };
        let mut val = at(ix) as u32;
        let mut width = 1usize;
        let token: u32;
        if is_digit_one(val) || is_digit_zero(val) {
            // numbers.c:403-418: consume the zero run, then a trailing digit-one.
            while is_digit_zero(val) {
                width += 1;
                ix += 1;
                val = at(ix) as u32;
            }
            if is_digit_one(val) {
                token = val - 1;
                ix += 1;
            } else {
                token = '0' as u32;
                // :416-417 — the width RESET (the all-zero token quirk).
                width = 1;
            }
        } else if val == 'A' as u32 || val == 'a' as u32 || val == 'I' as u32 || val == 'i' as u32 {
            token = val;
            ix += 1;
        } else {
            // numbers.c:426-435 — "any other format token": '0' width 1, and
            // ix is NOT advanced (the char is consumed by the alnum skip below).
            token = '0' as u32;
            width = 1;
        }
        // Skip the remaining alnum characters of the token (numbers.c:445-448).
        while is_letter_digit(at(ix)) {
            ix += 1;
        }
        // The trailing non-alnum run (numbers.c:453-461).
        let j = ix;
        while !is_letter_digit(at(ix)) {
            if at(ix) == '\0' {
                break;
            }
            ix += 1;
        }
        end = if ix > j {
            Some(chars[j..ix].iter().collect())
        } else {
            None
        };
        tokens.push(FormatToken {
            separator,
            token,
            width,
        });
    }
    Format { start, tokens, end }
}

/// A compiled `xsl:number` — libxslt's `xsltNumberData` (numbersInternals.h)
/// as filled by `xsltNumberComp` (preproc.c:1390-1506). Every attribute read
/// uses `xsltGetCNsProp`/libxslt's own `xsltGetNsProp` semantics
/// ([`cns_prop`]); `@letter-value` is a warning-only NO-OP that IS read (its
/// three arms record), `@lang` increments no counter and is
/// not read at all (module doc).
#[derive(Debug, Clone)]
pub struct CompiledNumber {
    /// `numdata.value` — the static `@value` string (None = absent → the
    /// level walk decides).
    pub value: Option<String>,
    /// `numdata.has_format` — the `@format` attribute is PRESENT.
    pub has_format: bool,
    /// `numdata.format` — the static value; None = dynamic (present WITH
    /// `{`, re-evaluated at runtime). Absent → `Some("")` (the C's
    /// `xmlDictLookup(dict, "", 0)`).
    pub format: Option<String>,
    /// `numdata.countPat` — the compiled `@count` (None = absent or an empty
    /// alternative → the DEFAULT count comparison).
    pub count_pat: Option<Vec<CompiledPattern>>,
    /// `numdata.fromPat` — the compiled `@from` (None = absent/empty).
    pub from_pat: Option<Vec<CompiledPattern>>,
    /// `numdata.level` — "single"/"multiple"/"any"; an INVALID value stays
    /// None (warning-only), and with no `@value` the compile-time default
    /// sets "single" (preproc.c:1500-1505).
    pub level: Option<String>,
    /// `numdata.groupingCharacter` — the first codepoint of
    /// `@grouping-separator` (0 = inactive; an empty separator → 0 too).
    pub grouping_char: u32,
    /// `numdata.digitsPerGroup` — `sscanf("%d")` of `@grouping-size`
    /// (0 when absent or unparseable).
    pub digits_per_group: i32,
}

/// The `style->warnings++` diag of an `xsl:number` arm, with
/// the engine-start walk's FILE override: `owner_url` names the DOCUMENT the
/// number lives in (an `xsl:include`d body), so `None` falls back to the
/// document's own URL. Same shape as `runtime.rs`'s `diag_warning_inst` — this
/// module re-derives it because a leaf must not import the engine module.
fn number_warning(
    doc: &Document,
    owner_url: Option<&str>,
    inst: NodeId,
    message: String,
) -> CompileDiag {
    diag_at_url(
        doc,
        owner_url.or(doc.url.as_deref()),
        inst,
        message,
        DiagSeverity::Warning,
    )
}

/// `xsltNumberComp` (preproc.c:1390-1506) — the compile-time port. A failing
/// `@count`/`@from` pattern is `style->errors++` → the load fails
/// ([`Error::Stylesheet`]); an invalid `@level` and every `@letter-value` are
/// warning-only and leave the RESULT unchanged (recorded through `warn`, [`DiagSink`]).
///
/// `owner_url` names the DOCUMENT the `xsl:number` lives in when it is not the style's own — an
/// `xsl:include`d body. `xsltPrintErrorContext` reads `node->doc->URL` (xsltutils.c:695-696), which
/// for such a node is the INCLUDED file, and the merged arena cannot tell. `None` = the declaring
/// style's own document (the judge prints `inc2.xsl`).
///
/// With `warn`, a failing pattern is recorded there too and the other attributes are still looked at.
pub fn compile_number(
    doc: &Document,
    owner_url: Option<&str>,
    inst: NodeId,
    mut warn: Option<&mut dyn DiagSink>,
) -> Result<CompiledNumber, Error> {
    let value = cns_prop(doc, inst, "value", XSLT_NS).map(str::to_string);
    // xsltEvalStaticAttrValueTemplate (templates.c:459-483): found = the
    // attribute is PRESENT; the static value is NULL iff it contains '{'.
    let (has_format, format) = match cns_prop(doc, inst, "format", XSLT_NS) {
        None => (false, Some(String::new())),
        Some(raw) if crate::attrvt::is_template(raw) => (true, None),
        Some(raw) => (true, Some(raw.to_string())),
    };
    // count/from: compiled ONLY when the attribute is present (preproc.c:
    // 1428-1440) — novar = false (variables ARE allowed in number patterns,
    // numbers.c:850; bug-214). An empty alternative ("||") → None without
    // errors++; a wholly empty string ("") → Err (pattern.c:1971).
    // `owner_url` is handed to both patterns, so an INCLUDED
    // body's `@count`/`@from` context line names the INCLUDED file.
    let mut pattern = |name: &str| -> Result<Option<Vec<CompiledPattern>>, Error> {
        let Some(text) = cns_prop(doc, inst, name, XSLT_NS) else {
            return Ok(None);
        };
        let list = match (
            compile_pattern(text, doc, inst, false, owner_url),
            &mut warn,
        ) {
            (Err(error), Some(sink)) => {
                sink.record_error(error)?;
                return Ok(None);
            }
            (list, _) => list?,
        };
        if let (None, Some(s)) = (&list, warn.as_mut()) {
            s.record_warning(null_pattern_diag(doc, owner_url, inst));
        }
        Ok(list)
    };
    let count_pat = pattern("count")?;
    let from_pat = pattern("from")?;
    // xsltNumberComp's `style->warnings++` arms, recorded
    // THROUGH the sink as they happen (preproc.c:1451 / :1467 / :1472 / :1477).
    let mut record = |msg: String, severity| {
        if let Some(s) = warn.as_mut() {
            let mut diag = number_warning(doc, owner_url, inst, msg);
            diag.severity = severity;
            s.record_warning(diag);
        }
    };
    // level: the three valid values; anything else → warning-only, stays None
    // (preproc.c:1443-1452 — the arm is `style->warnings++` at :1451, so the
    // default below still sets "single" and the RESULT is unchanged).
    let mut level = match cns_prop(doc, inst, "level", XSLT_NS) {
        Some(l) if l == "single" || l == "multiple" || l == "any" => Some(l.to_string()),
        Some(l) => {
            let message = format!("xsl:number : invalid value {l} for level");
            record(message, DiagSeverity::Warning);
            None
        }
        None => None,
    };
    // preproc.c:1455-1460: a message, but no `style->warnings++`. The line `Unimplemented block at` that follows it and two
    // of the `@letter-value` messages names a file on the computer where libxslt was built, so we leave it out.
    if cns_prop(doc, inst, "lang", XSLT_NS).is_some() {
        let message = "xsl:number : lang attribute not implemented".to_string();
        record(message, DiagSeverity::Error);
    }
    // preproc.c:1463-1479 — `@letter-value` is a NO-OP in libxslt 1.1.45 (both values are XSLT_TODO
    // and nothing is stored), but the C READS it and warns on EVERY value: 'alphabetic' (:1467),
    // 'traditional' (:1472), anything else (:1477). Probed: exit 0, three pairs, and `<n3></n3>` …
    // unchanged — only the recording is new.
    if let Some(lv) = cns_prop(doc, inst, "letter-value", XSLT_NS) {
        let message = match lv {
            "alphabetic" => "xsl:number : letter-value 'alphabetic' not implemented".to_string(),
            "traditional" => "xsl:number : letter-value 'traditional' not implemented".to_string(),
            other => format!("xsl:number : invalid value {other} for letter-value"),
        };
        record(message, DiagSeverity::Warning);
    }
    // grouping-separator: the FIRST UTF-8 char (preproc.c:1478-1485); an
    // empty string → xsltGetUTF8Char fails → -1 → 0.
    let mut grouping_char = 0u32;
    if let Some(sep) = cns_prop(doc, inst, "grouping-separator", XSLT_NS) {
        grouping_char = sep.chars().next().map_or(0, |c| c as u32);
    }
    // grouping-size: sscanf("%d"); ABSENT → groupingCharacter = 0 (the quirk:
    // grouping needs BOTH attributes — preproc.c:1488-1496).
    let mut digits_per_group = 0i32;
    match cns_prop(doc, inst, "grouping-size", XSLT_NS) {
        Some(s) => digits_per_group = sscanf_int(s),
        None => grouping_char = 0,
    }
    // The compile-time default (preproc.c:1499-1505).
    if value.is_none() && level.is_none() {
        level = Some("single".to_string());
    }
    Ok(CompiledNumber {
        value,
        has_format,
        format,
        count_pat,
        from_pat,
        level,
        grouping_char,
        digits_per_group,
    })
}

/// `sscanf(prop, "%d", &digitsPerGroup)` (preproc.c:1489) — skip leading
/// blanks, an optional sign, then digits; stop at the first non-digit. No
/// conversion (e.g. "abc") leaves the memset 0. The C's overflow is UB; glibc
/// clamps, so we clamp to the i32 range (unreachable for realistic sizes).
fn sscanf_int(s: &str) -> i32 {
    let b = s.as_bytes();
    let mut i = 0usize;
    while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c) {
        i += 1;
    }
    let mut neg = false;
    if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
        neg = b[i] == b'-';
        i += 1;
    }
    let mut val: i64 = 0;
    let mut digits = 0usize;
    while i < b.len() && b[i].is_ascii_digit() {
        val = val * 10 + (b[i] - b'0') as i64;
        digits += 1;
        i += 1;
    }
    if digits == 0 {
        return 0;
    }
    if neg {
        val = -val;
    }
    if val > i32::MAX as i64 {
        i32::MAX
    } else if val < i32::MIN as i64 {
        i32::MIN
    } else {
        val as i32
    }
}

/// The decimal digits of a whole number, the last one first. libxslt divides by ten again and again instead, and gets
/// wrong digits for numbers above 2 to the power of 53.
fn digits_from_the_end(number: f64) -> Vec<u8> {
    let text = number.abs().to_string();
    text.bytes().rev().map(|digit| digit - b'0').collect()
}

/// `xsltNumberFormatDecimal` (numbers.c:167-238) — the digits of `number`
/// written back-to-front from `digit_zero`, with the grouping separator
/// inserted at every `digits_per_group`-th digit (i > 0). The C's 500-byte
/// buffer cannot overflow for any finite f64 (≤ 309 digits + separators), so
/// its error paths are not modelled (module doc).
fn format_decimal(
    comp: &CompiledNumber,
    out: &mut String,
    number: f64,
    digit_zero: u32,
    width: usize,
) {
    let exact_digits = fixed().then(|| digits_from_the_end(number));
    let mut digits: Vec<u32> = Vec::new();
    let mut i = 0usize;
    let mut n = number;
    loop {
        // :195-196 — stop once the width is reached AND nothing is left.
        if i >= width && n.abs() < 1.0 {
            break;
        }
        // :197-206 — the grouping separator (i > 0, both params active).
        if i > 0
            && comp.grouping_char != 0
            && comp.digits_per_group > 0
            && i % comp.digits_per_group as usize == 0
        {
            digits.push(comp.grouping_char);
        }
        // :208 — `digit_zero + (int)fmod(number, 10.0)`; number ≥ 0 here
        // (insert_numbers clamped it), so Rust's `%` (fmod semantics) matches.
        let digit = match &exact_digits {
            Some(digits) => digits.get(i).copied().unwrap_or(0).into(),
            None => (n % 10.0) as u32,
        };
        digits.push(digit_zero + digit);
        n /= 10.0;
        i += 1;
    }
    digits.reverse();
    for &c in &digits {
        if let Some(ch) = char::from_u32(c) {
            out.push(ch);
        }
    }
}

/// `xsltNumberFormatAlpha` (numbers.c:241-285) — the bijective base-26
/// representation. The C does ALL arithmetic in `double` (the `number--` /
/// `fmod` / `/=` sequence with fractional intermediates), so the port keeps
/// f64 throughout — IEEE-754 determinism makes it identical (probe bug-187:
/// value="9007199254740992" → "bktxhsoghkkf"). The 64-iteration cap is
/// `sizeof(temp_string) - 1` (:277). Below 1.0 → the decimal fallback WITH
/// the grouping params (:264-270).
fn format_alpha(comp: &CompiledNumber, out: &mut String, number: f64, upper: bool) {
    if number < 1.0 {
        format_decimal(comp, out, number, '0' as u32, 1);
        return;
    }
    let list: &[u8] = if upper { ALPHA_UPPER } else { ALPHA_LOWER };
    let alpha_size = 26.0f64;
    let mut buf: Vec<u8> = Vec::new();
    let mut n = number;
    for _ in 0..64 {
        n -= 1.0;
        let idx = (n % alpha_size) as usize;
        buf.push(list[idx]);
        n /= alpha_size;
        if n < 1.0 {
            break;
        }
    }
    buf.reverse();
    out.push_str(&String::from_utf8_lossy(&buf));
}

/// `xsltNumberFormatRoman` (numbers.c:288-360) — the greedy M/CM/D/CD/C/XC/
/// L/XL/X/IX/V/IV/I subtraction. Below 1.0 or above 5000.0 → the decimal
/// fallback (:297-303). `number` is always integer-valued here (insert_numbers
/// rounds first).
fn format_roman(comp: &CompiledNumber, out: &mut String, number: f64, upper: bool) {
    if number < 1.0 || number > 5000.0 {
        format_decimal(comp, out, number, '0' as u32, 1);
        return;
    }
    let mut n = number;
    while n >= 1000.0 {
        out.push(if upper { 'M' } else { 'm' });
        n -= 1000.0;
    }
    if n >= 900.0 {
        out.push_str(if upper { "CM" } else { "cm" });
        n -= 900.0;
    }
    while n >= 500.0 {
        out.push(if upper { 'D' } else { 'd' });
        n -= 500.0;
    }
    if n >= 400.0 {
        out.push_str(if upper { "CD" } else { "cd" });
        n -= 400.0;
    }
    while n >= 100.0 {
        out.push(if upper { 'C' } else { 'c' });
        n -= 100.0;
    }
    if n >= 90.0 {
        out.push_str(if upper { "XC" } else { "xc" });
        n -= 90.0;
    }
    while n >= 50.0 {
        out.push(if upper { 'L' } else { 'l' });
        n -= 50.0;
    }
    if n >= 40.0 {
        out.push_str(if upper { "XL" } else { "xl" });
        n -= 40.0;
    }
    while n >= 10.0 {
        out.push(if upper { 'X' } else { 'x' });
        n -= 10.0;
    }
    if n >= 9.0 {
        out.push_str(if upper { "IX" } else { "ix" });
        n -= 9.0;
    }
    while n >= 5.0 {
        out.push(if upper { 'V' } else { 'v' });
        n -= 5.0;
    }
    if n >= 4.0 {
        out.push_str(if upper { "IV" } else { "iv" });
        n -= 4.0;
    }
    while n >= 1.0 {
        out.push(if upper { 'I' } else { 'i' });
        n -= 1.0;
    }
}

/// `xsltNumberFormatInsertNumbers` (numbers.c:466-579). The numbers are
/// inserted in REVERSED order (the multiple-level array is innermost-first),
/// each rounded `floor(number + 0.5)` (XSLT 2.0 semantics), negatives clamped
/// to 0 (with a stderr error in C — not observed, not emitted). Token
/// selection: token i for i < nTokens, the LAST token for the overflow, and
/// [`default_token`] when there are no tokens (its separator "." then prints
/// between the numbers — probe multi-default: level multiple with no format →
/// "1.1").
pub fn insert_numbers(comp: &CompiledNumber, numbers: &[f64], tokens: &Format, out: &mut String) {
    if let Some(s) = &tokens.start {
        out.push_str(s);
    }
    let numbers_max = numbers.len();
    for i in 0..numbers_max {
        let mut number = numbers[numbers_max - 1 - i];
        // :486 — round to nearest (NaN survives: floor(NaN) = NaN).
        number = (number + 0.5).floor();
        // :496-501 — negative → 0 (-Infinity clamps here, BEFORE the Inf
        // switch below; NaN is not < 0 and survives).
        if number < 0.0 {
            crate::runtime::report_without_context("xsl-number : negative value");
            number = 0.0;
        }
        let token = if i < tokens.tokens.len() {
            &tokens.tokens[i]
        } else if !tokens.tokens.is_empty() {
            &tokens.tokens[tokens.tokens.len() - 1]
        } else {
            &default_token()
        };
        // :524-529 — the separator, except for the first number.
        if i > 0 {
            match &token.separator {
                Some(s) => out.push_str(s),
                None => out.push_str(DEFAULT_SEPARATOR),
            }
        }
        if number == f64::INFINITY {
            // :531-537 — xmlXPathIsInf switch (the -Inf arm is unreachable:
            // the clamp above turned it into 0).
            out.push_str(if number > 0.0 {
                "Infinity"
            } else {
                "-Infinity"
            });
        } else if number.is_nan() {
            // :539-541
            out.push_str("NaN");
        } else {
            match token.token {
                TOKEN_ALPHA_UPPER => format_alpha(comp, out, number, true),
                TOKEN_ALPHA_LOWER => format_alpha(comp, out, number, false),
                TOKEN_ROMAN_UPPER => format_roman(comp, out, number, true),
                TOKEN_ROMAN_LOWER => format_roman(comp, out, number, false),
                t if is_digit_zero(t) => format_decimal(comp, out, number, t, token.width),
                // :556-566 — a token that is none of these outputs NOTHING per
                // number (unreachable through the tokenizer; ported for fidelity).
                _ => {}
            }
        }
    }
    if let Some(s) = &tokens.end {
        out.push_str(s);
    }
}

/// `xsltTestCompMatchCount` (numbers.c:582-616) — the count comparison. With a
/// compiled `@count` pattern the pattern list decides (mode-less, variables
/// ALLOWED — numbers.c:850); otherwise the DEFAULT ([`default_count_matches`]).
/// An evaluation failure propagates as `Err` — libxslt sets XSLT_STATE_STOPPED
/// there, so the transform halts (observationally: the run fails).
///
/// `funcs` — the count patterns run on the same `xpathCtxt` as
/// template matching (numbers.c:588 → xsltTestCompMatchList), so registered
/// functions inside a count pattern's predicate resolve through it.
#[allow(clippy::too_many_arguments)]
fn test_count(
    tree: &dyn Tree,
    tested: NodeId,
    orig: NodeId,
    count_pat: Option<&[CompiledPattern]>,
    vars: Option<&dyn VarResolver>,
    context_size: usize,
    proximity_position: usize,
    keys: Option<&dyn KeyResolver>,
    funcs: Option<&dyn FnResolver>,
) -> Result<bool, EvalError> {
    match count_pat {
        Some(pats) => {
            // The walk_node pin for a DIRECT count pattern is `orig` —
            // the number's CONTEXT node. numbers.c never moves `tctxt->node`
            // (no assignment anywhere in the level walks), so a `current()`
            // inside the re-evaluated pattern answers the node xsl:number was
            // applied to, not the tested candidate.
            let r = test_comp_match_list_keys(
                tree,
                tested,
                orig,
                pats,
                context_size,
                proximity_position,
                vars,
                keys,
                funcs,
            )?;
            Ok(r == MatchResult::Yes)
        }
        None => Ok(default_count_matches(tree, tested, orig)),
    }
}

/// The default count comparison (numbers.c:594-615): same kind; namespace
/// nodes always match; same name (the C compares `node->name` where NULL ==
/// NULL — so text matches comment and our "" stores agree); same namespace
/// binding (pointer identity ≈ [`NodeId`] equality; different bindings compare
/// their hrefs).
fn default_count_matches(tree: &dyn Tree, a: NodeId, b: NodeId) -> bool {
    if tree.kind(a) != tree.kind(b) {
        return false;
    }
    if tree.kind(a) == Kind::Namespace {
        return true;
    }
    if !tree.same_name(a, b) {
        return false;
    }
    // The original compares its internal types and names of texts: a CDATA section has another type and a
    // text without output escaping another name. In the specification all of them are texts.
    let kind_of_text = |n| (tree.is_cdata(n), tree.is_unescaped(n));
    if !crate::is_fixed() && kind_of_text(a) != kind_of_text(b) {
        return false;
    }
    let ba = tree.ns_binding(a);
    let bb = tree.ns_binding(b);
    if ba == bb {
        return true;
    }
    match (ba, bb) {
        (Some(x), Some(y)) => tree.string_value(x) == tree.string_value(y),
        _ => false,
    }
}

/// `xsltNumberFormatGetAnyLevel` (numbers.c:619-670) — walk backward from
/// `node`, counting matches; `from` breaks AFTER counting the current node.
/// ALWAYS returns exactly one number (cnt — possibly 0 → "0"). The move:
/// namespace/attribute → parent (the XPath duplicate's `ns->next` IS the
/// parent element — xpath.c:2635), otherwise the previous sibling's
/// deepest-last descendant or the parent. The C's DTD/XINCLUDE prev-skip
/// (:648-650) is a no-op: our trees carry no such node kinds (module doc).
#[allow(clippy::too_many_arguments)]
pub fn get_any_level(
    tree: &dyn Tree,
    node: NodeId,
    count_pat: Option<&[CompiledPattern]>,
    from_pat: Option<&[CompiledPattern]>,
    vars: Option<&dyn VarResolver>,
    context_size: usize,
    proximity_position: usize,
) -> Result<Vec<f64>, EvalError> {
    // No key resolver: a KEY step inside a count/from pattern never matches
    // (xsl:number passes the transform's resolver via
    // get_any_level_keys). No function resolver either (the runtime
    // passes CtxtFns through the _keys variant).
    get_any_level_keys(
        tree,
        node,
        count_pat,
        from_pat,
        vars,
        context_size,
        proximity_position,
        None,
        None,
    )
}

/// [`get_any_level`] with the key-table resolver and the function
/// resolver.
#[allow(clippy::too_many_arguments)]
pub fn get_any_level_keys(
    tree: &dyn Tree,
    node: NodeId,
    count_pat: Option<&[CompiledPattern]>,
    from_pat: Option<&[CompiledPattern]>,
    vars: Option<&dyn VarResolver>,
    context_size: usize,
    proximity_position: usize,
    keys: Option<&dyn KeyResolver>,
    funcs: Option<&dyn FnResolver>,
) -> Result<Vec<f64>, EvalError> {
    // Patterns without predicates only ask about the nodes. Then the tree of the node can answer all of it, which saves
    // looking for that tree once for each question.
    let simple = |list: Option<&[CompiledPattern]>| {
        let mut steps = list.into_iter().flatten().flat_map(|p| &p.steps);
        steps.all(|step| !matches!(step.op, PatOp::Predicate | PatOp::Key | PatOp::Id))
    };
    let mut answer = Ok(0);
    let mut count = |tree: &dyn Tree| {
        answer = count_any_level(
            tree,
            node,
            count_pat,
            from_pat,
            vars,
            context_size,
            proximity_position,
            keys,
            funcs,
        );
    };
    if simple(count_pat) && simple(from_pat) {
        tree.in_tree_of(node, &mut count);
    } else {
        count(tree);
    }
    answer.map(|count| vec![count as f64])
}

/// The walk of [`get_any_level_keys`].
#[allow(clippy::too_many_arguments)]
fn count_any_level(
    tree: &dyn Tree,
    node: NodeId,
    count_pat: Option<&[CompiledPattern]>,
    from_pat: Option<&[CompiledPattern]>,
    vars: Option<&dyn VarResolver>,
    context_size: usize,
    proximity_position: usize,
    keys: Option<&dyn KeyResolver>,
    funcs: Option<&dyn FnResolver>,
) -> Result<i64, EvalError> {
    // Most patterns only match elements, and about half of the nodes are texts.
    let elements_only = |list: &[CompiledPattern]| {
        let mut first = list.iter().map(|p| p.steps.first());
        first.all(|step| step.is_some_and(|s| matches!(s.op, PatOp::Elem | PatOp::All | PatOp::Ns)))
    };
    let count_elements = count_pat.is_some_and(elements_only);
    let from_pat = from_pat.map(|list| (list, elements_only(list)));
    let mut cnt: i64 = 0;
    let listed = Listed::new(tree, node, count_pat, from_pat.map(|(list, _)| list));
    let (start, mut listed) = match listed {
        Some(mut listed) => (listed.next(), Some(listed)),
        None => (Some(node), None),
    };
    let mut cur = start;
    while let Some(c) = cur {
        let kind = tree.kind(c);
        if (kind == Kind::Element || !count_elements)
            && test_count(
                tree,
                c,
                node,
                count_pat,
                vars,
                context_size,
                proximity_position,
                keys,
                funcs,
            )?
        {
            cnt += 1;
        }
        if let Some((pats, only_elements)) = from_pat {
            if (kind == Kind::Element || !only_elements)
                && test_comp_match_list_keys(
                    tree,
                    c,
                    node,
                    pats,
                    context_size,
                    proximity_position,
                    vars,
                    keys,
                    funcs,
                )? == MatchResult::Yes
            {
                break;
            }
        }
        if kind == Kind::Root {
            break;
        }
        cur = match kind {
            _ if listed.is_some() => listed.as_mut().and_then(Listed::next),
            Kind::Namespace | Kind::Attribute => above(tree, c),
            // :660 is the same walk.
            _ => tree.node_before(c),
        };
    }
    Ok(cnt)
}

/// The elements that can match one of the patterns, from a node back to the start of its document.
struct Listed<'t> {
    doc: safexslt_xpath::value::DocId,
    /// What is left for each of the names.
    lists: Vec<&'t [u32]>,
}

impl<'t> Listed<'t> {
    /// None when the tree has no list for one of the names, or when a pattern matches other nodes too.
    fn new(
        tree: &'t dyn Tree,
        mut node: NodeId,
        count: Option<&[CompiledPattern]>,
        from: Option<&[CompiledPattern]>,
    ) -> Option<Self> {
        let default = match count {
            Some(_) => None,
            None if tree.kind(node) == Kind::Element => Some(tree.name(node)),
            None => return None,
        };
        while matches!(tree.kind(node), Kind::Attribute | Kind::Namespace) {
            node = above(tree, node)?;
        }
        let place = tree.docord(node)?;
        let mut names: Vec<&str> = default.as_deref().into_iter().collect();
        for pattern in count.into_iter().chain(from).flatten() {
            let step = pattern.steps.first()?;
            let name = step.value.as_deref().filter(|_| step.op == PatOp::Elem)?;
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let mut lists = Vec::new();
        for name in names {
            let list = tree.elements_named(name)?;
            lists.push(&list[..list.partition_point(|&other| other <= place)]);
        }
        Some(Listed {
            doc: node.doc,
            lists,
        })
    }

    fn next(&mut self) -> Option<NodeId> {
        let list = self.lists.iter_mut().max_by_key(|list| list.last())?;
        let (&last, rest) = list.split_last()?;
        *list = rest;
        Some(NodeId::new(self.doc, last))
    }
}

/// The parent; for a namespace the element it was found at (xpath.c:2635).
fn above(tree: &dyn Tree, node: NodeId) -> Option<NodeId> {
    match node.ns_owner {
        Some(owner) => Some(NodeId::new(node.doc, owner.node())),
        None => tree.parent(node),
    }
}

/// `xsltNumberFormatGetMultipleLevel` (numbers.c:673-725) — the ancestor walk
/// (innermost first), `from` breaks BEFORE counting, the preceding-sibling
/// count skips namespace nodes (their `prev` chain is meaningless). Capped at
/// `max` (1 for single, 1024 for multiple — numbers.c:798-804).
#[allow(clippy::too_many_arguments)]
pub fn get_multiple_level(
    tree: &dyn Tree,
    node: NodeId,
    count_pat: Option<&[CompiledPattern]>,
    from_pat: Option<&[CompiledPattern]>,
    vars: Option<&dyn VarResolver>,
    context_size: usize,
    proximity_position: usize,
    max: usize,
) -> Result<Vec<f64>, EvalError> {
    // No key resolver: a KEY step inside a count/from pattern never matches
    // (xsl:number passes the transform's resolver via
    // get_multiple_level_keys). No function resolver either (the
    // runtime passes CtxtFns through the _keys variant).
    get_multiple_level_keys(
        tree,
        node,
        count_pat,
        from_pat,
        vars,
        context_size,
        proximity_position,
        max,
        None,
        None,
    )
}

/// [`get_multiple_level`] with the key-table resolver and the
/// function resolver.
#[allow(clippy::too_many_arguments)]
pub fn get_multiple_level_keys(
    tree: &dyn Tree,
    node: NodeId,
    count_pat: Option<&[CompiledPattern]>,
    from_pat: Option<&[CompiledPattern]>,
    vars: Option<&dyn VarResolver>,
    context_size: usize,
    proximity_position: usize,
    max: usize,
    keys: Option<&dyn KeyResolver>,
    funcs: Option<&dyn FnResolver>,
) -> Result<Vec<f64>, EvalError> {
    let mut amounts: Vec<f64> = Vec::new();
    let mut ancestor = Some(node);
    while let Some(a) = ancestor {
        if tree.kind(a) == Kind::Root {
            break;
        }
        if let Some(pats) = from_pat {
            if test_comp_match_list_keys(
                tree,
                a,
                node,
                pats,
                context_size,
                proximity_position,
                vars,
                keys,
                funcs,
            )? == MatchResult::Yes
            {
                break;
            }
        }
        if test_count(
            tree,
            a,
            node,
            count_pat,
            vars,
            context_size,
            proximity_position,
            keys,
            funcs,
        )? {
            let mut cnt = 1i64;
            if tree.kind(a) != Kind::Namespace {
                let mut preceding = beside(tree, a, false);
                while let Some(p) = preceding {
                    if test_count(
                        tree,
                        p,
                        node,
                        count_pat,
                        vars,
                        context_size,
                        proximity_position,
                        keys,
                        funcs,
                    )? {
                        cnt += 1;
                    }
                    preceding = beside(tree, p, false);
                }
            }
            amounts.push(cnt as f64);
            // :709-710 — `if (amount >= max) break`.
            if amounts.len() >= max {
                break;
            }
        }
        // The move up: namespace → parent as well (the duplicate's `ns->next`
        // IS the parent element — xpath.c:2635; the C's NULL-stop arm only
        // fires for non-duplicate ns nodes, which xsl:number never sees).
        ancestor = above(tree, a);
    }
    Ok(amounts)
}

// ---------------------------------------------------------------------------
// format-number(): numbers.c:889-1412
//
// `xsltFormatNumberPreSuffix` + `xsltFormatNumberConversion`, the JDK 1.1 DecimalFormat port
// libxslt uses for `format-number()`. The C walks the format with raw `xmlChar *` byte pointers, so
// this port walks `&[u8]` with byte offsets and mirrors every pointer quirk (the stale `len`
// back-up, the NUL-reading `xmlStrncmp`, the `zeroDigit[0]` BYTE).
// ---------------------------------------------------------------------------

/// `SYMBOL_QUOTE` (numbers.c:37).
const SYMBOL_QUOTE: u8 = b'\'';
/// `DBL_MAX_10_EXP` (numbers.c:1332-1341).
const DBL_MAX_10_EXP: i64 = 308;

/// A byte read that yields 0 past the end of `b` — the C's NUL terminator.
/// The C really does read past its own buffer end in two spots (the grouping
/// `xmlStrncmp` when the grouping is longer than the rest of the format, and
/// `xmlUTF8Strpos`); modelling those reads as 0 keeps the loops terminating
/// exactly where the C's NUL checks stop them.
fn byte_at(b: &[u8], i: usize) -> u8 {
    if i < b.len() { b[i] } else { 0 }
}

/// `xmlUTF8Strsize(utf, 1)` (xmlstring.c:945) — the byte length of the first
/// UTF-8 char at `i`; 0 at (or past) the end of the string.
fn utf8_char_size(b: &[u8], i: usize) -> usize {
    let ch0 = byte_at(b, i);
    if ch0 == 0 {
        return 0;
    }
    // `ch = *ptr++` then `while ((ch <<= 1) & 0x80) { if (*ptr == 0) break; ptr++; }`
    let mut ch = i64::from(ch0);
    let mut ptr = i + 1;
    if ch0 & 0x80 != 0 {
        loop {
            ch <<= 1;
            if ch & 0x80 == 0 {
                break;
            }
            if byte_at(b, ptr) == 0 {
                break;
            }
            ptr += 1;
        }
    }
    ptr - i
}

/// `xmlStrncmp(a, ai, b, n) == 0` (xmlstring.c:206). The loop exits on the
/// first differing byte OR when `len` runs out OR when `b` ends — so a
/// SHORTER `b` still MATCHES a longer `a` (the C's `while (*str2++ != 0)`).
fn str_n_cmp(a: &[u8], ai: usize, b: &[u8], bi: usize, n: usize) -> bool {
    if n == 0 {
        return true;
    }
    let mut k = 0usize;
    let mut len = n;
    loop {
        if byte_at(a, ai + k) != byte_at(b, bi + k) {
            return false;
        }
        len -= 1;
        if len == 0 {
            return true;
        }
        if byte_at(b, bi + k + 1) == 0 {
            return true;
        }
        k += 1;
    }
}

/// `xsltUTF8Charcmp(utf1, utf2) == 0` (numbers.c:111) — the first char of `b`
/// at byte offset `i` equals the first char of `fld`. A zero-length first char
/// makes the C return -1, which is never equal.
fn char_eq(b: &[u8], i: usize, fld: &str) -> bool {
    let len = utf8_char_size(b, i);
    if len < 1 {
        return false;
    }
    str_n_cmp(b, i, fld.as_bytes(), 0, len)
}

/// `IS_SPECIAL(self, letter)` (numbers.c:136-141).
fn is_special(fmt: &DecimalFormat, b: &[u8], i: usize) -> bool {
    char_eq(b, i, &fmt.zero_digit)
        || char_eq(b, i, &fmt.digit)
        || char_eq(b, i, &fmt.decimal_point)
        || char_eq(b, i, &fmt.grouping)
        || char_eq(b, i, &fmt.pattern_separator)
}

/// `xmlUTF8Strloc(utf, utfchar)` (xmlstring.c:1035) — the CHAR index of the
/// first char equal to `needle`'s first char, None when there is none. An
/// EMPTY needle makes `xmlStrncmp(..., 0)` return 0, so index 0 always matches.
fn utf8_char_loc(b: &[u8], needle: &str) -> Option<usize> {
    let nb = needle.as_bytes();
    let size = utf8_char_size(nb, 0);
    let mut i = 0usize;
    let mut chars = 0usize;
    loop {
        let ch = byte_at(b, i);
        if ch == 0 {
            return None;
        }
        if size == 0 || str_n_cmp(b, i, nb, 0, size) {
            return Some(chars);
        }
        i += 1;
        chars += 1;
        if ch & 0x80 != 0 {
            if ch & 0xC0 != 0xC0 {
                return None;
            }
            let mut c = i64::from(ch);
            loop {
                c <<= 1;
                if c & 0x80 == 0 {
                    break;
                }
                let nx = byte_at(b, i);
                i += 1;
                if nx & 0xC0 != 0x80 {
                    return None;
                }
            }
        }
    }
}

/// `xmlUTF8Strpos(utf, pos)` (xmlstring.c:1003) — the byte offset of char
/// `pos`; None when the walk hits the end or a malformed char first.
fn utf8_pos(b: &[u8], pos: usize) -> Option<usize> {
    let mut i = 0usize;
    for _ in 0..pos {
        let ch = byte_at(b, i);
        if ch == 0 {
            return None;
        }
        i += 1;
        if ch & 0x80 != 0 {
            if ch & 0xC0 != 0xC0 {
                return None;
            }
            let mut c = i64::from(ch);
            loop {
                c <<= 1;
                if c & 0x80 == 0 {
                    break;
                }
                let nx = byte_at(b, i);
                i += 1;
                if nx & 0xC0 != 0x80 {
                    return None;
                }
            }
        }
    }
    Some(i)
}

/// `xsltGetUTF8Char(utf, &len)` (xsltutils.c:251-306) — the first char's
/// codepoint and its byte length; None on the error path (which also zeroes
/// `len`, so the caller passes 0/0 to `xsltNumberFormatDecimal`).
fn get_utf8_char(b: &[u8]) -> Option<(u32, usize)> {
    if b.is_empty() {
        return None;
    }
    let c = b[0];
    if c & 0x80 == 0 {
        return Some((u32::from(c), 1));
    }
    if b.len() < 2 || b[1] & 0xC0 != 0x80 {
        return None;
    }
    if c & 0xE0 != 0xE0 {
        return Some((u32::from(c & 0x1f) << 6 | u32::from(b[1] & 0x3f), 2));
    }
    if b.len() < 3 || b[2] & 0xC0 != 0x80 {
        return None;
    }
    if c & 0xF0 != 0xF0 {
        return Some((
            u32::from(c & 0x0f) << 12 | u32::from(b[1] & 0x3f) << 6 | u32::from(b[2] & 0x3f),
            3,
        ));
    }
    if b.len() < 4 || c & 0xF8 != 0xF0 || b[3] & 0xC0 != 0x80 {
        return None;
    }
    Some((
        u32::from(c & 0x07) << 18
            | u32::from(b[1] & 0x3f) << 12
            | u32::from(b[2] & 0x3f) << 6
            | u32::from(b[3] & 0x3f),
        4,
    ))
}

/// `xsltCopyCharMultiByte(out, val)` (numbers.c:83-101) — append `val` as
/// UTF-8 and return the number of bytes written (0 for a negative value or
/// one above 0x10FFFF, which write NOTHING).
fn copy_char_multibyte(out: &mut Vec<u8>, val: i64) -> usize {
    if val < 0 {
        return 0;
    }
    let start = out.len();
    if val >= 0x80 {
        let bits: i64 = if val < 0x800 {
            out.push(((val >> 6) | 0xC0) as u8);
            0
        } else if val < 0x10000 {
            out.push(((val >> 12) | 0xE0) as u8);
            6
        } else if val < 0x110000 {
            out.push(((val >> 18) | 0xF0) as u8);
            12
        } else {
            out.truncate(start);
            return 0;
        };
        let mut b = bits;
        while b >= 0 {
            out.push(((val >> b) & 0x3f) as u8 | 0x80);
            b -= 6;
        }
    } else {
        out.push(val as u8);
    }
    out.len() - start
}

/// The first char's bytes of `s` (empty when `s` is empty) — the
/// `xmlBufferAdd(buf, field, xmlUTF8Strsize(field, 1))` idiom.
fn first_char_bytes(s: &str) -> &[u8] {
    let b = s.as_bytes();
    let n = utf8_char_size(b, 0);
    &b[..n.min(b.len())]
}

/// `xsltFormatNumberInfo` (numbersInternals.h:55) — the parse state of one
/// pattern, built at :1021-1029.
#[derive(Debug, Clone, Copy)]
pub struct FormatNumberInfo {
    /// `integer_hash` — the '#' count of the integer part.
    pub integer_hash: i64,
    /// `integer_digits` — the zeroDigit count of the integer part.
    pub integer_digits: i64,
    /// `frac_digits` — the zeroDigit count of the fraction.
    pub frac_digits: i64,
    /// `frac_hash` — the '#' count of the fraction.
    pub frac_hash: i64,
    /// `group` — -1 until a grouping char resets it, then the distance to the
    /// next separator (it counts digits, not positions).
    pub group: i64,
    /// `multiplier` — 1, 100 (percent) or 1000 (permille).
    pub multiplier: i64,
    /// `add_decimal` — a decimalPoint char was present.
    pub add_decimal: bool,
    /// `is_multiplier_set` — a percent/permille was already consumed.
    pub is_multiplier_set: bool,
    /// `is_negative_pattern` — the -ve subpattern is being parsed.
    pub is_negative_pattern: bool,
}

impl FormatNumberInfo {
    /// The :1021-1029 initialization.
    fn new() -> Self {
        Self {
            integer_hash: 0,
            integer_digits: 0,
            frac_digits: 0,
            frac_hash: 0,
            group: -1,
            multiplier: 1,
            add_decimal: false,
            is_multiplier_set: false,
            is_negative_pattern: false,
        }
    }
}

/// `xsltFormatNumberPreSuffix` (numbers.c:889-937) — consume the prefix or
/// suffix at `*pos`, returning its length in BYTES (quote chars excluded) or
/// -1 on error. A quoted char is skipped without being counted; a
/// percent/permille sets the multiplier and IS counted.
fn format_number_pre_suffix(
    fmt: &DecimalFormat,
    b: &[u8],
    pos: &mut usize,
    info: &mut FormatNumberInfo,
) -> i64 {
    let mut count: i64 = 0;
    loop {
        // :901-902 — the end of the string ends the run.
        if byte_at(b, *pos) == 0 {
            return count;
        }
        // :904-907 — an escaped char: step over the quote, the NEXT char is
        // counted verbatim (and a quote at the very end is an error).
        if byte_at(b, *pos) == SYMBOL_QUOTE {
            *pos += 1;
            if byte_at(b, *pos) == 0 {
                return -1;
            }
        } else if is_special(fmt, b, *pos) {
            // :908-909 — a special char ends the prefix/suffix.
            return count;
        } else if char_eq(b, *pos, &fmt.percent) {
            if info.is_multiplier_set {
                return -1;
            }
            info.multiplier = 100;
            info.is_multiplier_set = true;
        } else if char_eq(b, *pos, &fmt.permille) {
            if info.is_multiplier_set {
                return -1;
            }
            info.multiplier = 1000;
            info.is_multiplier_set = true;
        }
        let len = utf8_char_size(b, *pos);
        if len < 1 {
            return -1;
        }
        count += i64::try_from(len).unwrap_or(i64::MAX);
        *pos += len;
    }
}

/// `xsltNumberFormatDecimal` (numbers.c:167-238) — the digits of `number`
/// written back-to-front from `digit_zero`, with the grouping separator every
/// `digits_per_group`-th digit. `digit_zero` is the FIRST BYTE of zeroDigit
/// (the C's `self->zeroDigit[0]`, numbers.c:1353) — for a multi-byte zeroDigit
/// the digits come out as `xsltCopyCharMultiByte(byte + d)`, which is the
/// documented quirk. The C's 500-byte buffer cannot overflow for a finite f64
/// (≤ 309 digits + separators), so its error paths are not modelled.
fn format_number_decimal(
    out: &mut Vec<u8>,
    number: f64,
    digit_zero: i64,
    width: i64,
    digits_per_group: i64,
    grouping_char: i64,
) {
    let exact_digits = fixed().then(|| digits_from_the_end(number));
    let mut digits: Vec<Vec<u8>> = Vec::new();
    let mut i: i64 = 0;
    let mut n = number;
    loop {
        // :195-196 — stop once the width is reached and nothing is left.
        if i >= width && n.abs() < 1.0 {
            break;
        }
        // :197-206 — the grouping separator before the digit (i > 0).
        if i > 0 && grouping_char != 0 && digits_per_group > 0 && i % digits_per_group == 0 {
            let mut g = Vec::new();
            copy_char_multibyte(&mut g, grouping_char);
            if !g.is_empty() {
                digits.push(g);
            }
        }
        // :208-227 — `digit_zero + (int)fmod(number, 10.0)`, ASCII below
        // 0x80, `xsltCopyCharMultiByte` above it.
        let digit = match &exact_digits {
            Some(digits) => digits.get(i as usize).copied().unwrap_or(0).into(),
            None => (n % 10.0) as i64,
        };
        let val = digit_zero + digit;
        let mut buf = Vec::new();
        copy_char_multibyte(&mut buf, val);
        if buf.is_empty() {
            // Unreachable: val is 0..=264 for every reachable digit_zero.
            digits.push(vec![0]);
        } else {
            digits.push(buf);
        }
        n /= 10.0;
        i += 1;
    }
    digits.reverse();
    for d in digits {
        out.extend_from_slice(&d);
    }
}

/// A pattern in which every quoted character has a quote of its own in front of it.
///
/// A quote starts and ends a quoted text, and two stand for one quote (JDK `DecimalFormat`).
/// libxslt lets a quote protect the one character behind it, so `0'x'` ends with a quote that
/// protects nothing. This form means the same to both.
fn quote_each_character(format: &str) -> String {
    let mut out = String::with_capacity(format.len());
    let mut quoted = false;
    let mut chars = format.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' {
            if chars.next_if_eq(&'\'').is_none() {
                quoted = !quoted;
                continue;
            }
            out.push('\'');
        } else if quoted {
            out.push('\'');
        }
        out.push(c);
    }
    out
}

/// The parsed pattern (the C's locals at numbers.c:989-1005) — everything the
/// OUTPUT_NUMBER half needs.
struct PatternParts {
    prefix: usize,
    prefix_length: i64,
    suffix: usize,
    suffix_length: i64,
    default_sign: bool,
    info: FormatNumberInfo,
}

/// The parse half of `xsltFormatNumberConversion` (numbers.c:1031-1273): the
/// +ve prefix / number part / suffix, then the -ve subpattern. None = a format
/// error, the C's `found_error = 1; goto OUTPUT_NUMBER`.
fn parse_pattern(fmt: &DecimalFormat, b: &[u8], number: f64) -> Option<PatternParts> {
    let grouping_bytes = fmt.grouping.as_bytes();
    let mut info = FormatNumberInfo::new();
    let mut pos = 0usize;
    // :1037-1042 — the +ve prefix.
    let mut prefix = pos;
    let mut prefix_length = format_number_pre_suffix(fmt, b, &mut pos, &mut info);
    if prefix_length < 0 {
        return None;
    }
    let mut suffix;
    let mut suffix_length;
    let mut default_sign = false;

    // :1051-1100 — the integer part.
    let self_grouping_len = grouping_bytes.len();
    let mut delayed_multiplier: i64 = 0;
    let mut len: usize = 0;
    while byte_at(b, pos) != 0
        && !char_eq(b, pos, &fmt.decimal_point)
        && !char_eq(b, pos, &fmt.pattern_separator)
    {
        if delayed_multiplier != 0 {
            info.multiplier = delayed_multiplier;
            info.is_multiplier_set = true;
            delayed_multiplier = 0;
        }
        if char_eq(b, pos, &fmt.digit) {
            if info.integer_digits > 0 {
                return None;
            }
            info.integer_hash += 1;
            if info.group >= 0 {
                info.group += 1;
            }
        } else if char_eq(b, pos, &fmt.zero_digit) {
            info.integer_digits += 1;
            if info.group >= 0 {
                info.group += 1;
            }
        } else if self_grouping_len > 0 && str_n_cmp(b, pos, grouping_bytes, 0, self_grouping_len) {
            // :1073-1078 — a grouping char resets the group count.
            info.group = 0;
            pos += self_grouping_len;
            continue;
        } else if char_eq(b, pos, &fmt.percent) {
            if info.is_multiplier_set {
                return None;
            }
            delayed_multiplier = 100;
        } else if char_eq(b, pos, &fmt.permille) {
            if info.is_multiplier_set {
                return None;
            }
            delayed_multiplier = 1000;
        } else {
            break;
        }
        len = utf8_char_size(b, pos);
        if len < 1 {
            return None;
        }
        pos += len;
    }

    // :1103-1111 — the decimal point.
    if byte_at(b, pos) != 0 && char_eq(b, pos, &fmt.decimal_point) {
        info.add_decimal = true;
        len = utf8_char_size(b, pos);
        if len < 1 {
            return None;
        }
        pos += len;
    }

    // :1113-1160 — the fraction.
    while byte_at(b, pos) != 0 {
        if char_eq(b, pos, &fmt.zero_digit) {
            if info.frac_hash != 0 {
                return None;
            }
            info.frac_digits += 1;
        } else if char_eq(b, pos, &fmt.digit) {
            info.frac_hash += 1;
        } else if char_eq(b, pos, &fmt.percent) {
            if info.is_multiplier_set {
                return None;
            }
            delayed_multiplier = 100;
            len = utf8_char_size(b, pos);
            if len < 1 {
                return None;
            }
            pos += len;
            continue;
        } else if char_eq(b, pos, &fmt.permille) {
            if info.is_multiplier_set {
                return None;
            }
            delayed_multiplier = 1000;
            len = utf8_char_size(b, pos);
            if len < 1 {
                return None;
            }
            pos += len;
            continue;
        } else if !char_eq(b, pos, &fmt.grouping) {
            break;
        }
        len = utf8_char_size(b, pos);
        if len < 1 {
            return None;
        }
        pos += len;
        if delayed_multiplier != 0 {
            info.multiplier = delayed_multiplier;
            delayed_multiplier = 0;
            info.is_multiplier_set = true;
        }
    }

    // :1166-1169 — a trailing percent/permille belongs to the SUFFIX:
    // step back over the char just consumed. `len` is always fresh here
    // (every assignment of `delayed_multiplier` assigns `len` in the same
    // iteration).
    if delayed_multiplier != 0 {
        pos = pos.saturating_sub(len);
        delayed_multiplier = 0;
    }

    // :1171-1178 — the +ve suffix.
    suffix = pos;
    suffix_length = format_number_pre_suffix(fmt, b, &mut pos, &mut info);
    if suffix_length < 0 || (byte_at(b, pos) != 0 && !char_eq(b, pos, &fmt.pattern_separator)) {
        return None;
    }

    // :1184-1273 — the -ve subpattern.
    if number < 0.0 {
        // The first separator, which libxslt also finds between quotes; the positive half ends
        // at the right one.
        let separator = if !fixed() {
            utf8_char_loc(b, &fmt.pattern_separator)
        } else if byte_at(b, pos) == 0 {
            None
        } else {
            utf8_char_loc(&b[pos..], &fmt.pattern_separator)
        };
        let from = if fixed() { pos } else { 0 };
        match separator {
            // :1190-1193 — no -ve pattern: default signing.
            None => default_sign = true,
            Some(j) => {
                // :1196 — xmlUTF8Strpos NULL would dereference NULL in the
                // C; unreachable for a separator found inside the string.
                pos = from + utf8_pos(&b[from..], j + 1)?;
                info.is_negative_pattern = true;
                info.is_multiplier_set = false;

                let nprefix = pos;
                let nprefix_length = format_number_pre_suffix(fmt, b, &mut pos, &mut info);
                if nprefix_length < 0 {
                    return None;
                }

                // :1213-1232 — the -ve "number" part is NOT parsed: the loop
                // only scans special chars (and percent/permille) until the
                // first other char.
                while byte_at(b, pos) != 0 {
                    if char_eq(b, pos, &fmt.percent) || char_eq(b, pos, &fmt.permille) {
                        if info.is_multiplier_set {
                            return None;
                        }
                        info.is_multiplier_set = true;
                        delayed_multiplier = 1;
                    } else if is_special(fmt, b, pos) {
                        delayed_multiplier = 0;
                    } else {
                        break;
                    }
                    len = utf8_char_size(b, pos);
                    if len < 1 {
                        return None;
                    }
                    pos += len;
                }
                if delayed_multiplier != 0 {
                    // :1233-1236 — the trailing percent is the -ve suffix.
                    info.is_multiplier_set = false;
                    pos = pos.saturating_sub(len);
                }

                // :1239-1253 — the -ve suffix.
                let mut nsuffix = 0usize;
                let mut nsuffix_length = 0i64;
                if byte_at(b, pos) != 0 {
                    nsuffix = pos;
                    nsuffix_length = format_number_pre_suffix(fmt, b, &mut pos, &mut info);
                    if nsuffix_length < 0 {
                        return None;
                    }
                }
                if byte_at(b, pos) != 0 {
                    return None;
                }

                // :1258-1267 — discard the -ve prefix/suffix when they are
                // byte-identical to the +ve ones (then default_sign stays 0).
                // The lengths don't count quotes, so two different texts can look the same here.
                if fixed()
                    || nprefix_length != prefix_length
                    || nsuffix_length != suffix_length
                    || (nprefix_length > 0
                        && !str_n_cmp(
                            b,
                            nprefix,
                            b,
                            prefix,
                            usize::try_from(prefix_length).unwrap_or(0),
                        ))
                    || (nsuffix_length > 0
                        && !str_n_cmp(
                            b,
                            nsuffix,
                            b,
                            suffix,
                            usize::try_from(suffix_length).unwrap_or(0),
                        ))
                {
                    prefix = nprefix;
                    prefix_length = nprefix_length;
                    suffix = nsuffix;
                    suffix_length = nsuffix_length;
                }
            }
        }
    }
    Some(PatternParts {
        prefix,
        prefix_length,
        suffix,
        suffix_length,
        default_sign,
        info,
    })
}

/// Add the text in front of the digits or behind them: `length` bytes of the pattern `b` from `at`, without
/// the quotes, which don't count.
fn push_affix(out: &mut Vec<u8>, b: &[u8], mut at: usize, length: i64) {
    let mut done: i64 = 0;
    while done < length {
        if byte_at(b, at) == SYMBOL_QUOTE {
            at += 1;
        }
        let size = utf8_char_size(b, at);
        if size == 0 {
            // Unreachable: only whole characters are counted.
            break;
        }
        let end = (at + size).min(b.len());
        out.extend_from_slice(&b[at..end]);
        at += size;
        done += i64::try_from(size).unwrap_or(i64::MAX);
    }
}

/// `xsltFormatNumberConversion` (numbers.c:981-1411) — the `format-number()`
/// conversion. `self` is never NULL and none of its ten fields is NULL in our
/// model (a [`DecimalFormat`] always carries them), so the C's NULL guards
/// collapse to their non-NULL arms. Returns the converted string.
pub fn format_number_conversion(fmt: &DecimalFormat, format: &str, mut number: f64) -> String {
    let quoted = if fixed() {
        quote_each_character(format)
    } else {
        format.to_string()
    };
    let b = quoted.as_bytes();
    // :1007-1011 — only a message.
    if format.is_empty() {
        crate::runtime::report_without_context(
            "xsltFormatNumberConversion : Invalid format (0-length)",
        );
    }
    // :1013-1019 — NaN short-circuits to noNumber.
    if number.is_nan() {
        return fmt.no_number.clone();
    }
    let parts = match parse_pattern(fmt, b, number) {
        Some(p) => p,
        // :1276-1289 — the error fallback: the default "#.####" shape. The C
        // leaves is_multiplier_set / is_negative_pattern as the parse left
        // them; nothing reads them after this point.
        None => {
            crate::runtime::report_without_context(&format!(
                "xsltFormatNumberConversion : error in format string '{format}', using default"
            ));
            PatternParts {
                prefix: 0,
                prefix_length: 0,
                suffix: 0,
                suffix_length: 0,
                default_sign: number < 0.0,
                info: FormatNumberInfo {
                    integer_hash: 0,
                    integer_digits: 1,
                    frac_digits: 1,
                    frac_hash: 4,
                    group: -1,
                    multiplier: 1,
                    add_decimal: true,
                    is_multiplier_set: false,
                    is_negative_pattern: false,
                },
            }
        }
    };
    let PatternParts {
        prefix,
        prefix_length,
        suffix,
        suffix_length,
        default_sign,
        mut info,
    } = parts;

    // :1292-1308 — the multiplier, then the Infinity arms (xmlStrcat(NULL, x)
    // is strdup(x), so +Inf is the bare infinity and -Inf is minusSign + it).
    number *= info.multiplier as f64;
    if number.is_infinite() && !fixed() {
        if number.is_sign_negative() {
            let mut r = first_char_bytes(&fmt.minus_sign).to_vec();
            r.extend_from_slice(fmt.infinity.as_bytes());
            return String::from_utf8_lossy(&r).into_owned();
        }
        return fmt.infinity.clone();
    }

    let mut out: Vec<u8> = Vec::new();
    // :1316-1317 — the default negative sign.
    if default_sign {
        out.extend_from_slice(first_char_bytes(&fmt.minus_sign));
    }
    // :1320-1327 — the prefix, quote chars skipped.
    push_affix(&mut out, b, prefix, prefix_length);
    // The text around the number belongs to Infinity too (the DecimalFormat of the JDK).
    if number.is_infinite() {
        out.extend_from_slice(fmt.infinity.as_bytes());
        push_affix(&mut out, b, suffix, suffix_length);
        return String::from_utf8_lossy(&out).into_owned();
    }

    // :1330-1344 — round to frac_digits + frac_hash digits.
    number = number.abs();
    let mut exp10 = info.frac_digits + info.frac_hash;
    if exp10 > DBL_MAX_10_EXP {
        if info.frac_digits > DBL_MAX_10_EXP {
            info.frac_digits = DBL_MAX_10_EXP;
            info.frac_hash = 0;
        } else {
            info.frac_hash = DBL_MAX_10_EXP - info.frac_digits;
        }
        exp10 = DBL_MAX_10_EXP;
    }
    let scale = 10f64.powf(exp10 as f64);
    // A whole number needs no rounding, and a large one would only get worse by it.
    if !(fixed() && number.fract() == 0.0) {
        number += 0.5 / scale;
        number -= number % (1.0 / scale);
    }

    // :1347-1361 — the integer part. The grouping char is decoded with
    // xsltGetUTF8Char over the WHOLE grouping string; an empty grouping falls
    // back to ',' / 1 (unreachable grouping: group stays -1 without one).
    let grouping_bytes = fmt.grouping.as_bytes();
    let grouping_char: i64 = if grouping_bytes.is_empty() {
        // :1361 — the empty-grouping arm passes ',' / 1.
        i64::from(b',')
    } else {
        // :1352 — the codepoint of the grouping's first char (0 when it is
        // not decodable, which also zeroes the length → nothing is written).
        i64::from(get_utf8_char(grouping_bytes).map_or(0, |(c, _)| c))
    };
    let digit_zero = if fixed() {
        fmt.zero_digit
            .chars()
            .next()
            .map_or(0, |c| i64::from(u32::from(c)))
    } else {
        i64::from(byte_at(fmt.zero_digit.as_bytes(), 0))
    };
    format_number_decimal(
        &mut out,
        number.floor(),
        digit_zero,
        info.integer_digits,
        info.group,
        grouping_char,
    );

    // :1364-1368 — java treats '.#' like '.0'.
    if info.integer_digits + info.integer_hash + info.frac_digits == 0 && info.frac_hash > 0 {
        info.frac_digits += 1;
        info.frac_hash -= 1;
    }

    // :1371-1374 — the leading zero.
    if number.floor() == 0.0 && info.integer_digits + info.frac_digits == 0 {
        out.extend_from_slice(first_char_bytes(&fmt.zero_digit));
    }

    // :1377-1397 — the fractional part.
    if info.frac_digits + info.frac_hash == 0 {
        if info.add_decimal {
            out.extend_from_slice(first_char_bytes(&fmt.decimal_point));
        }
    } else {
        number -= number.floor();
        if number != 0.0 || info.frac_digits != 0 {
            out.extend_from_slice(first_char_bytes(&fmt.decimal_point));
            number = (scale * number + 0.5).floor();
            let mut fj = info.frac_hash;
            while fj > 0 {
                if number % 10.0 >= 1.0 {
                    break;
                }
                number /= 10.0;
                fj -= 1;
            }
            format_number_decimal(
                &mut out,
                number.floor(),
                digit_zero,
                info.frac_digits + fj,
                0,
                0,
            );
        }
    }

    // :1399-1406 — the suffix, quote chars skipped.
    push_affix(&mut out, b, suffix, suffix_length);

    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests;
