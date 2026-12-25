//! The EXSLT dates-and-times module — the port of libexslt's `date.c`: the
//! current date and time (`date:date-time()`/`date:date()`/`date:time()`), the
//! field getters (`date:year()`, `date:month-in-year()`, ...), under
//! EXSLT_DATE_NAMESPACE, registered into our libxslt.dll by
//! [`crate::exsltDateRegister`] (date.c:3760-3838) and into one XPath context by
//! [`crate::exsltDateXpathCtxtRegister`] (date.c:3845-3956).
//!
//! WHERE THE CALLBACKS RUN. Our libxslt.dll's engine answers these names from
//! its OWN EXSLT table, so a transform through it never consults the registry —
//! the entries below are the drop-in's contract, not its road. The registered
//! callbacks run wherever a libxslt that DOES dispatch them meets this library:
//! the unit-test process (its loader picks the real libxslt.dll from PATH, so
//! the callbacks run inside libxml2's own XPath engine) and any host that pairs
//! our `exslt.dll` with the real `libxslt.dll`. The ports are therefore real
//! ports of date.c, not stubs.
//!
//! WHAT IS IMPORTED AND WHY. The registration entry point is libxslt's own
//! `xsltRegisterExtModuleFunction`; the value helpers the callbacks pop, wrap
//! and push (`xmlXPathPopString`, `xmlXPathNewFloat`, `xmlXPathNewBoolean`,
//! `xmlXPathNewCString`, `xmlXPathWrapString`, `xmlStrdup`, `xmlFree`) are
//! libxml2's exported data/value helpers — the gate allows their `xml*` names
//! (none of the banned XPath-eval / parse / serialize roads). The macros
//! (`xmlXPathSetArityError`, `xmlXPathSetTypeError`, `xmlXPathCheckError`,
//! `xmlXPathReturnString`/`Number`/`Boolean`/`EmptyString`) are NOT functions —
//! their bodies are ported, on top of the common module's `value_push`/`set_error`.
//!
//! THE DATE VALUE IS INTERNAL. `exsltDateVal`/`exsltDateDurVal` (date.c:82-102)
//! are created, mutated and freed inside the crate and are NEVER handed to the
//! host, so their layout is unobservable: they are plain Rust structs here, not
//! the C's bitfield-packed blocks. The answers are identical; only the packing
//! differs.
//!
//! THE CURRENT TIME comes from the engine, which knows the time zone and `SOURCE_DATE_EPOCH`.
//!
//! The imports link through raw-dylib against `libxslt.dll`/`libxml2.dll` on
//! Windows and through `-lxslt`/`-lxml2` elsewhere, so [`register_date`]
//! registers on every platform.

use core::ffi::{c_char, c_int, c_long, c_void};

// The layout mirrors and the value-stack / error helpers the common module
// already ports.
use crate::common::{set_error, value_push, xsltRegisterExtModuleFunction};
use crate::date_fmt::{format_date, format_date_time, format_time};
use crate::layout::{
    XPATH_EXPRESSION_OK, XPATH_INVALID_ARITY, XPATH_INVALID_TYPE, XmlXPathObject,
    XmlXPathParserContext,
};

// ---------------------------------------------------------------------------
// The libxml2 imports (the host's libxml2 — the data-exchange surface). The
// names the gate allows: `xml*`, and none of the banned XPath-eval / parse /
// serialize roads.
// ---------------------------------------------------------------------------
#[cfg_attr(windows, link(name = "libxml2", kind = "raw-dylib"))]
#[cfg_attr(not(windows), link(name = "xml2"))]
unsafe extern "C" {
    /// `xmlXPathPopString` (xpath.c:2952-2967): pop the top value and cast it
    /// to a fresh string (the caller frees it).
    pub(super) fn xmlXPathPopString(ctxt: *mut XmlXPathParserContext) -> *mut c_char;

    /// `xmlXPathNewFloat` (xpath.c:5180-): a number value object.
    pub(super) fn xmlXPathNewFloat(val: f64) -> *mut XmlXPathObject;

    /// `xmlXPathNewBoolean` (xpath.c:5217-): a boolean value object.
    pub(super) fn xmlXPathNewBoolean(val: c_int) -> *mut XmlXPathObject;

    /// `xmlXPathNewCString` (xpath.c:5303-5306): a string object from a C
    /// string (it copies).
    pub(super) fn xmlXPathNewCString(val: *const c_char) -> *mut XmlXPathObject;

    /// `xmlXPathWrapString` (xpath.c:5276-5293): wrap a string in a value
    /// object, TAKING OWNERSHIP of the string (it is not copied and not freed
    /// here; on an allocation failure the string is freed and NULL returned).
    pub(super) fn xmlXPathWrapString(val: *mut c_char) -> *mut XmlXPathObject;

    /// `xmlStrdup` (xmlstring.c): a freshly allocated copy of a C string.
    pub(super) fn xmlStrdup(val: *const c_char) -> *mut c_char;

    /// `xmlFree` (XMLPUBVAR DATA symbol): the allocator's free, a function
    /// pointer `xmlMemSetup` reassigns — declared `static`, like the other
    /// crates' copies.
    pub(super) static xmlFree: unsafe extern "C" fn(*mut c_void);

    /// `xmlXPathRegisterNs` (xpathInternals.h): bind a prefix to a URI in one
    /// XPath context.
    pub(super) fn xmlXPathRegisterNs(
        ctxt: *mut c_void,
        prefix: *const c_char,
        ns_uri: *const c_char,
    ) -> c_int;

    /// `xmlXPathRegisterFuncNS` (xpathInternals.h): register an XPath function
    /// callback under (name, URI) in one XPath context.
    pub(super) fn xmlXPathRegisterFuncNS(
        ctxt: *mut c_void,
        name: *const c_char,
        ns_uri: *const c_char,
        function: Option<unsafe extern "C" fn(*mut XmlXPathParserContext, c_int)>,
    ) -> c_int;
}

// ---------------------------------------------------------------------------
// The date type enum (date.c:67-77) and the calendar tables (date.c:124-168).
// ---------------------------------------------------------------------------

/// `EXSLT_UNKNOWN` (date.c:68).
pub(super) const EXSLT_UNKNOWN: c_int = 0;
/// `XS_TIME` (date.c:69): a left-truncated time.
pub(super) const XS_TIME: c_int = 1;
/// `XS_GDAY` (date.c:70).
pub(super) const XS_GDAY: c_int = 2;
/// `XS_GMONTH` (date.c:71).
pub(super) const XS_GMONTH: c_int = 4;
/// `XS_GMONTHDAY` (date.c:72).
pub(super) const XS_GMONTHDAY: c_int = 6;
/// `XS_GYEAR` (date.c:73).
pub(super) const XS_GYEAR: c_int = 8;
/// `XS_GYEARMONTH` (date.c:74).
pub(super) const XS_GYEARMONTH: c_int = 12;
/// `XS_DATE` (date.c:75).
pub(super) const XS_DATE: c_int = 14;
/// `XS_DATETIME` (date.c:76).
pub(super) const XS_DATETIME: c_int = 15;

// The time constants the duration machinery uses (date.c:151-158).
/// `SECS_PER_MIN` (date.c:151).
pub(super) const SECS_PER_MIN: c_long = 60;
/// `MINS_PER_HOUR` (date.c:152).
/// `MINS_PER_HOUR` (date.c:153) — part of the module's constant block; the
/// duration machinery uses the per-minute/per-hour constants instead.
#[allow(dead_code)]
pub(super) const MINS_PER_HOUR: c_long = 60;
/// `HOURS_PER_DAY` (date.c:153).
pub(super) const HOURS_PER_DAY: c_long = 24;
/// `SECS_PER_HOUR` (date.c:154): `MINS_PER_HOUR * SECS_PER_MIN`.
pub(super) const SECS_PER_HOUR: c_long = 3600;
/// `SECS_PER_DAY` (date.c:155): `HOURS_PER_DAY * SECS_PER_HOUR`.
pub(super) const SECS_PER_DAY: c_long = 86400;
/// `MINS_PER_DAY` (date.c:156): `HOURS_PER_DAY * MINS_PER_HOUR`.
pub(super) const MINS_PER_DAY: c_long = 1440;
/// `DAYS_PER_EPOCH` (date.c:157): `400 * 365 + 100 - 4 + 1`, the leap cycle.
pub(super) const DAYS_PER_EPOCH: c_long = 146097;
/// `YEARS_PER_EPOCH` (date.c:158).
pub(super) const YEARS_PER_EPOCH: c_long = 400;

/// `YEAR_MAX` (date.c:170): `LONG_MAX`, the year parse's overflow bound.
pub(super) const YEAR_MAX: c_long = c_long::MAX;
/// `YEAR_MIN` (date.c:171): `-LONG_MAX + 1`, the year's lower bound.
pub(super) const YEAR_MIN: c_long = -c_long::MAX + 1;

/// `daysInMonth` / `daysInMonthLeap` (date.c:124-127).
const DAYS_IN_MONTH: [c_long; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
const DAYS_IN_MONTH_LEAP: [c_long; 12] = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

/// `dayInYearByMonth` / `dayInLeapYearByMonth` (date.c:160-163).
const DAY_IN_YEAR_BY_MONTH: [c_long; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
const DAY_IN_LEAP_YEAR_BY_MONTH: [c_long; 12] =
    [0, 31, 60, 91, 121, 152, 182, 213, 244, 274, 305, 335];

/// `IS_LEAP(y)` (date.c:121-122): the leap-year test the C uses — divisible by
/// 4, and not by 100 unless by 400. Bitwise, exactly as the C writes it (the
/// C runs it on the internal `year`, which may be negative for BC years).
const fn is_leap(y: c_long) -> bool {
    (y & 3 == 0) && (y % 25 != 0 || y & 15 == 0)
}

/// `MAX_DAYINMONTH(yr, mon)` (date.c:129-130).
pub(super) const fn max_day_in_month(yr: c_long, mon: c_int) -> c_long {
    if is_leap(yr) {
        DAYS_IN_MONTH_LEAP[(mon - 1) as usize]
    } else {
        DAYS_IN_MONTH[(mon - 1) as usize]
    }
}

/// `DAY_IN_YEAR(day, month, year)` (date.c:165-168).
pub(super) const fn day_in_year(day: c_long, month: c_int, year: c_long) -> c_long {
    let base = if is_leap(year) {
        DAY_IN_LEAP_YEAR_BY_MONTH[(month - 1) as usize]
    } else {
        DAY_IN_YEAR_BY_MONTH[(month - 1) as usize]
    };
    base + day
}

/// `exsltDateVal` (date.c:82-92) — an INTERNAL date value. The C packs the
/// month/day/hour/min/time-zone into bitfields; the struct never leaves the
/// crate, so the packing is unobservable and plain fields carry the same
/// values. `year` is the C's `long` (4 bytes on x64 Windows), `sec` the C's
/// `double`. The formatter sibling (`date_fmt.rs`) reads the fields.
#[derive(Clone, Copy)]
pub(super) struct ExsltDateVal {
    pub(super) type_: c_int,
    pub(super) year: c_long,
    pub(super) mon: c_int,
    pub(super) day: c_int,
    pub(super) hour: c_int,
    pub(super) min: c_int,
    pub(super) sec: f64,
    pub(super) tz_flag: c_int,
    pub(super) tzo: c_int,
}

// ---------------------------------------------------------------------------
// The value-validation macros (date.c:113-149) and the parse/format helpers.
// ---------------------------------------------------------------------------

/// `VALID_MONTH` (date.c:114).
const fn valid_month(mon: c_int) -> bool {
    mon >= 1 && mon <= 12
}
/// `VALID_DAY` (date.c:116) — used only when the month is unknown.
const fn valid_day(day: c_int) -> bool {
    day >= 1 && day <= 31
}
/// `VALID_HOUR` (date.c:117).
const fn valid_hour(hr: c_int) -> bool {
    hr >= 0 && hr <= 23
}
/// `VALID_MIN` (date.c:118).
const fn valid_min(min: c_int) -> bool {
    min >= 0 && min <= 59
}
/// `VALID_SEC` (date.c:119).
const fn valid_sec(sec: f64) -> bool {
    sec >= 0.0 && sec < 60.0
}
/// `VALID_TZO` (date.c:120).
const fn valid_tzo(tzo: c_int) -> bool {
    tzo > -1440 && tzo < 1440
}
/// `VALID_DATE` (date.c:137-138).
const fn valid_date(dt: &ExsltDateVal) -> bool {
    valid_month(dt.mon) && valid_mday(dt)
}
/// `VALID_MDAY` (date.c:132-135). The C promotes the bitfield `day` to the
/// `long` the macro answers; the cast carries that promotion on every platform
/// (`c_long` is 32-bit on Windows, 64-bit on Linux).
const fn valid_mday(dt: &ExsltDateVal) -> bool {
    dt.day as c_long <= max_day_in_month(dt.year, dt.mon)
}
/// `VALID_TIME` (date.c:144-146) — the C's hour/min are unsigned bitfields, so
/// only the upper bounds apply.
pub(super) const fn valid_time(dt: &ExsltDateVal) -> bool {
    dt.hour <= 23 && dt.min <= 59 && valid_sec(dt.sec) && valid_tzo(dt.tzo)
}
/// `VALID_DATETIME` (date.c:148-149).
pub(super) const fn valid_datetime(dt: &ExsltDateVal) -> bool {
    valid_date(dt) && valid_time(dt)
}

/// `IS_TZO_CHAR(c)` (date.c:110-111): the character a time zone may start with.
const fn is_tzo_char(c: u8) -> bool {
    c == 0 || c == b'Z' || c == b'+' || c == b'-'
}

/// Reads byte `p` of a NUL-terminated buffer, answering 0 past the end (the C
/// reads the NUL terminator and stops there; clamping keeps the port in bounds).
fn ch(b: &[u8], p: usize) -> u8 {
    if p < b.len() { b[p] } else { 0 }
}

// ---------------------------------------------------------------------------
// The create / current roads (date.c:600-789).
// ---------------------------------------------------------------------------

/// `exsltDateCreateDate` (date.c:600-620): a zeroed date with `mon`/`day` set
/// to 1 and `type` kept unless it is `EXSLT_UNKNOWN`.
pub(super) fn create_date(type_: c_int) -> ExsltDateVal {
    let mut dt = ExsltDateVal {
        type_: EXSLT_UNKNOWN,
        year: 0,
        mon: 1,
        day: 1,
        hour: 0,
        min: 0,
        sec: 0.0,
        tz_flag: 0,
        tzo: 0,
    };
    if type_ != EXSLT_UNKNOWN {
        dt.type_ = type_;
    }
    dt
}

/// `exsltDateCurrent` (date.c:678-789): the current date and time, from the engine.
pub(super) fn current_date() -> Option<ExsltDateVal> {
    let now = safexslt::exslt_date::date_current();
    let mut dt = create_date(XS_DATETIME);
    dt.year = now.year as c_long;
    dt.mon = now.mon as _;
    dt.day = now.day as _;
    dt.hour = now.hour as _;
    dt.min = now.min as _;
    dt.sec = now.sec;
    dt.tz_flag = 0;
    dt.tzo = now.tzo as _;
    Some(dt)
}

// ---------------------------------------------------------------------------
// The parse helpers (date.c:189-557, 799-939). The cursor is an index into a
// NUL-terminated byte buffer; each helper advances it and answers 0 or the C's
// error code.
// ---------------------------------------------------------------------------

/// `_exsltDateParseGYear` (date.c:189-234).
fn parse_g_year(dt: &mut ExsltDateVal, b: &[u8], p: &mut usize) -> c_int {
    let mut isneg = 0;
    let mut digcnt = 0;
    let first = ch(b, *p);
    if !(first.is_ascii_digit()) && first != b'-' && first != b'+' {
        return -1;
    }
    if first == b'-' {
        isneg = 1;
        *p += 1;
    }
    let first_char = ch(b, *p);
    while ch(b, *p).is_ascii_digit() {
        if dt.year >= YEAR_MAX / 10 {
            return -1;
        }
        dt.year = dt.year * 10 + (ch(b, *p) - b'0') as c_long;
        *p += 1;
        digcnt += 1;
    }
    if digcnt < 4 || (digcnt > 4 && first_char == b'0') {
        return 1;
    }
    if dt.year == 0 {
        return 2;
    }
    if isneg != 0 {
        dt.year = -dt.year + 1;
    }
    0
}

/// `PARSE_2_DIGITS` + `_exsltDateParseGMonth` (date.c:285-372). Answers the C's
/// `ret` codes: 0 ok, 1 not two digits, 2 the validator rejects.
fn parse_2_digits(
    dt: &mut ExsltDateVal,
    field: Field,
    b: &[u8],
    p: &mut usize,
    validate: fn(c_int) -> bool,
) -> c_int {
    let c0 = ch(b, *p);
    let c1 = ch(b, *p + 1);
    if !c0.is_ascii_digit() || !c1.is_ascii_digit() {
        *p += 2;
        return 1;
    }
    let val = (c0 - b'0') as c_int * 10 + (c1 - b'0') as c_int;
    if !validate(val) {
        *p += 2;
        return 2;
    }
    dt.set_field(field, val);
    *p += 2;
    0
}

/// The date field `PARSE_2_DIGITS` fills. The hour is not here: the C parses it
/// into a local variable and commits it only once the first `:` confirms the
/// string is a time, so `parse_time` writes `dt.hour` directly.
#[derive(Clone, Copy)]
enum Field {
    Mon,
    Day,
    Min,
}

impl ExsltDateVal {
    fn set_field(&mut self, field: Field, val: c_int) {
        match field {
            Field::Mon => self.mon = val,
            Field::Day => self.day = val,
            Field::Min => self.min = val,
        }
    }
}

/// `_exsltDateParseGDay` (date.c:385-403).
fn parse_g_day(dt: &mut ExsltDateVal, b: &[u8], p: &mut usize) -> c_int {
    parse_2_digits(dt, Field::Day, b, p, valid_day)
}

/// `_exsltDateParseTime` (date.c:438-480): `hh:mm:ss[.frac]`. The hour is parsed
/// into a temporary (the C's `hour` var) and only committed once the first `:`
/// confirms the string is a time. The C works on a LOCAL cursor and writes it
/// back only on success (date.c:471), so a failed probe leaves the caller's
/// position untouched; the port mirrors that with `q`.
fn parse_time(dt: &mut ExsltDateVal, b: &[u8], p: &mut usize) -> c_int {
    let mut q = *p;
    let c0 = ch(b, q);
    let c1 = ch(b, q + 1);
    if !c0.is_ascii_digit() || !c1.is_ascii_digit() {
        return 1;
    }
    let hour = (c0 - b'0') as c_int * 10 + (c1 - b'0') as c_int;
    q += 2;
    if !valid_hour(hour) {
        return 2;
    }
    if ch(b, q) != b':' {
        return 1;
    }
    q += 1;
    dt.hour = hour;
    let ret = parse_2_digits(dt, Field::Min, b, &mut q, valid_min);
    if ret != 0 {
        return ret;
    }
    if ch(b, q) != b':' {
        return 1;
    }
    q += 1;
    // PARSE_FLOAT: a 2-digit integer part, then an optional fraction.
    let f0 = ch(b, q);
    let f1 = ch(b, q + 1);
    if !f0.is_ascii_digit() || !f1.is_ascii_digit() {
        return 1;
    }
    let mut sec = (f0 - b'0') as f64 * 10.0 + (f1 - b'0') as f64;
    q += 2;
    if ch(b, q) == b'.' {
        q += 1;
        if !ch(b, q).is_ascii_digit() {
            return 1;
        }
        let mut mult = 1.0;
        while ch(b, q).is_ascii_digit() {
            mult /= 10.0;
            sec += (ch(b, q) - b'0') as f64 * mult;
            q += 1;
        }
    }
    dt.sec = sec;
    if !valid_time(dt) {
        return 2;
    }
    *p = q;
    0
}

/// `_exsltDateParseTimeZone` (date.c:493-557): `Z`, `±hh:mm`, or absent (the
/// C's `case 0` arm leaves the offset 0 and `tz_flag` 0). The C works on a LOCAL
/// cursor and writes it back only on success (date.c:548), so a failed probe —
/// e.g. the `RETURN_TYPE_IF_VALID` probe that lands on a date `-` separator —
/// leaves the caller's position untouched; the port mirrors that with `q`.
fn parse_time_zone(dt: &mut ExsltDateVal, b: &[u8], p: &mut usize) -> c_int {
    let mut q = *p;
    match ch(b, q) {
        0 => {
            dt.tz_flag = 0;
            dt.tzo = 0;
        }
        b'Z' => {
            dt.tz_flag = 1;
            dt.tzo = 0;
            q += 1;
        }
        b'+' | b'-' => {
            let isneg = ch(b, q) == b'-';
            q += 1;
            let h0 = ch(b, q);
            let h1 = ch(b, q + 1);
            if !h0.is_ascii_digit() || !h1.is_ascii_digit() {
                return 1;
            }
            let tmp = (h0 - b'0') as c_int * 10 + (h1 - b'0') as c_int;
            q += 2;
            if !valid_hour(tmp) {
                return 2;
            }
            if ch(b, q) != b':' {
                return 1;
            }
            q += 1;
            let m0 = ch(b, q);
            let m1 = ch(b, q + 1);
            if !m0.is_ascii_digit() || !m1.is_ascii_digit() {
                return 1;
            }
            let mval = (m0 - b'0') as c_int * 10 + (m1 - b'0') as c_int;
            if !valid_min(mval) {
                return 2;
            }
            q += 2;
            let mut tzo = tmp * 60 + mval;
            if isneg {
                tzo = -tzo;
            }
            if !valid_tzo(tzo) {
                return 2;
            }
            dt.tzo = tzo;
        }
        _ => return 1,
    }
    *p = q;
    0
}

/// `exsltDateParse` (date.c:799-939): the orchestrator. Answers `None` on any
/// error (the C's `goto error` frees the date and returns NULL). The C's leading
/// character guard (date.c:820) is `(*cur != '-') && (*cur < '0') && (*cur >
/// '9')`, which is never true — reproduced verbatim, so it never fires.
/// The date parse on a NUL-terminated buffer — the C's `exsltDateParse` body.
/// The duration tests build date values through it.
pub(super) fn parse_date(s: &[u8]) -> Option<ExsltDateVal> {
    if s.is_empty() {
        return None;
    }
    let mut dt = create_date(EXSLT_UNKNOWN);
    let mut p = 0usize;

    // RETURN_TYPE_IF_VALID(t): if a time zone starts here, parse it; on success
    // at the end of the string, stamp the type and answer it.
    macro_rules! return_type_if_valid {
        ($t:expr) => {
            if is_tzo_char(ch(s, p)) {
                let ret = parse_time_zone(&mut dt, s, &mut p);
                if ret == 0 {
                    if ch(s, p) != 0 {
                        return None;
                    }
                    dt.type_ = $t;
                    return Some(dt);
                }
            }
        };
    }

    if ch(s, 0) == b'-' && ch(s, 1) == b'-' {
        // An incomplete date: xs:gDay (---DD), xs:gMonth (--MM) or
        // xs:gMonthDay (--MM-DD).
        p += 2;
        if ch(s, p) == b'-' {
            p += 1;
            if parse_g_day(&mut dt, s, &mut p) != 0 {
                return None;
            }
            return_type_if_valid!(XS_GDAY);
            return None;
        }
        if parse_g_month(&mut dt, s, &mut p) != 0 {
            return None;
        }
        if ch(s, p) != b'-' {
            return None;
        }
        p += 1;
        if ch(s, p) == b'-' {
            p += 1;
            return_type_if_valid!(XS_GMONTH);
            return None;
        }
        if parse_g_day(&mut dt, s, &mut p) != 0 {
            return None;
        }
        return_type_if_valid!(XS_GMONTHDAY);
        return None;
    }

    // A right-truncated date or an xs:time: try a time first, then fall back.
    if ch(s, p).is_ascii_digit() && parse_time(&mut dt, s, &mut p) == 0 {
        return_type_if_valid!(XS_TIME);
    }

    // The date fallback restarts at the beginning.
    p = 0;
    if parse_g_year(&mut dt, s, &mut p) != 0 {
        return None;
    }
    return_type_if_valid!(XS_GYEAR);
    if ch(s, p) != b'-' {
        return None;
    }
    p += 1;
    if parse_g_month(&mut dt, s, &mut p) != 0 {
        return None;
    }
    return_type_if_valid!(XS_GYEARMONTH);
    if ch(s, p) != b'-' {
        return None;
    }
    p += 1;
    if parse_g_day(&mut dt, s, &mut p) != 0 || !valid_date(&dt) {
        return None;
    }
    return_type_if_valid!(XS_DATE);
    if ch(s, p) != b'T' {
        return None;
    }
    p += 1;
    if parse_time(&mut dt, s, &mut p) != 0 {
        return None;
    }
    if parse_time_zone(&mut dt, s, &mut p) != 0 || ch(s, p) != 0 || !valid_datetime(&dt) {
        return None;
    }
    dt.type_ = XS_DATETIME;
    Some(dt)
}

/// `_exsltDateParseGMonth` (date.c:354-372).
fn parse_g_month(dt: &mut ExsltDateVal, b: &[u8], p: &mut usize) -> c_int {
    parse_2_digits(dt, Field::Mon, b, p, valid_month)
}

// ---------------------------------------------------------------------------
// The EXSLT functions (date.c:1835-2702). Each takes the argument's C string
// (NULL = the current date and time) and answers the C's value. The
// type-dispatching formatter `exsltDateFormat` and `exsltFormatLong` are not
// here: only the duration machinery (add / add-duration / seconds) calls them,
// so they land with it.
// ---------------------------------------------------------------------------

/// Parses a non-NULL argument string; the C's `exsltDateParse` on the popped
/// value. NULL is handled by the caller (the current-date road).
pub(super) fn parse_input(dateTime: *const c_char) -> Option<ExsltDateVal> {
    // SAFETY: the caller checked the pointer is non-NULL; it is a live
    // NUL-terminated C string — the value `xmlXPathPopString` answered.
    let cstr = unsafe { core::ffi::CStr::from_ptr(dateTime) };
    parse_date(cstr.to_bytes_with_nul())
}

/// The shared preamble of the getters: NULL answers the current date, a string
/// is parsed, and the C's per-function type filter rejects a type outside
/// `allowed` (the filter only runs on an explicit argument — the current date is
/// always `XS_DATETIME`, which every list admits). `None` = the C's NaN/empty.
fn getter_load(dateTime: *const c_char, allowed: &[c_int]) -> Option<ExsltDateVal> {
    let dt = if dateTime.is_null() {
        current_date()?
    } else {
        parse_input(dateTime)?
    };
    if !dateTime.is_null() && !allowed.contains(&dt.type_) {
        return None;
    }
    Some(dt)
}

/// `exsltDateDateTime` (date.c:1835-1848): the current date and time.
fn date_date_time() -> Option<*mut c_char> {
    let cur = current_date()?;
    format_date_time(&cur)
}

/// `exsltDateDate` (date.c:1866-1890): the date part of a date/time string.
fn date_date(dateTime: *const c_char) -> Option<*mut c_char> {
    let dt = getter_load(dateTime, &[XS_DATETIME, XS_DATE])?;
    format_date(&dt)
}

/// `exsltDateTime` (date.c:1908-1932): the time part of a date/time string.
fn date_time(dateTime: *const c_char) -> Option<*mut c_char> {
    let dt = getter_load(dateTime, &[XS_DATETIME, XS_TIME])?;
    format_time(&dt)
}

/// `_exsltDateDayInWeek` (date.c:1504-1518): the day-in-week (Sunday = 0) from
/// a day-in-year and a year. 0001-01-01 was a Monday.
fn day_in_week(yday: c_long, yr: c_long) -> c_long {
    if yr <= 0 {
        // Compute the modulus twice to avoid integer overflow.
        let mut ret = (yr % 7 - 2 + (yr / 4 - yr / 100 + yr / 400) + yday) % 7;
        if ret < 0 {
            ret += 7;
        }
        ret
    } else {
        (yr % 7 - 1 + (yr - 1) / 4 - (yr - 1) / 100 + (yr - 1) / 400 + yday) % 7
    }
}

/// `exsltDateYear` (date.c:1954-1982).
fn date_year(dateTime: *const c_char) -> f64 {
    let dt = match getter_load(dateTime, &[XS_DATETIME, XS_DATE, XS_GYEARMONTH, XS_GYEAR]) {
        Some(dt) => dt,
        None => return f64::NAN,
    };
    let mut year = dt.year;
    if year <= 0 {
        year -= 1; // Adjust for the missing year 0.
    }
    year as f64
}

/// `exsltDateMonthInYear` (date.c:2054-2080).
fn date_month_in_year(dateTime: *const c_char) -> f64 {
    let dt = match getter_load(
        dateTime,
        &[XS_DATETIME, XS_DATE, XS_GYEARMONTH, XS_GMONTH, XS_GMONTHDAY],
    ) {
        Some(dt) => dt,
        None => return f64::NAN,
    };
    dt.mon as f64
}

/// `exsltDateWeekInYear` (date.c:2201-2244): ISO 8601 week numbering.
fn date_week_in_year(dateTime: *const c_char) -> f64 {
    let dt = match getter_load(dateTime, &[XS_DATETIME, XS_DATE]) {
        Some(dt) => dt,
        None => return f64::NAN,
    };
    let mut diy = day_in_year(dt.day as c_long, dt.mon, dt.year);
    let diw = (day_in_week(diy, dt.year) + 6) % 7;
    diy += 3 - diw;
    if diy < 1 {
        let mut year = dt.year - 1;
        if year == 0 {
            year -= 1;
        }
        diy += day_in_year(31, 12, year);
    } else if diy > day_in_year(31, 12, dt.year) {
        diy -= day_in_year(31, 12, dt.year);
    }
    ((diy - 1) / 7 + 1) as f64
}

/// `exsltDateWeekInMonth` (date.c:2267-2299).
fn date_week_in_month(dateTime: *const c_char) -> f64 {
    let dt = match getter_load(dateTime, &[XS_DATETIME, XS_DATE]) {
        Some(dt) => dt,
        None => return f64::NAN,
    };
    let fdiy = day_in_year(1, dt.mon, dt.year);
    let fdiw = (day_in_week(fdiy, dt.year) + 6) % 7;
    ((dt.day as c_long + fdiw - 1) / 7 + 1) as f64
}

/// `exsltDateDayInYear` (date.c:2319-2344).
fn date_day_in_year(dateTime: *const c_char) -> f64 {
    let dt = match getter_load(dateTime, &[XS_DATETIME, XS_DATE]) {
        Some(dt) => dt,
        None => return f64::NAN,
    };
    day_in_year(dt.day as c_long, dt.mon, dt.year) as f64
}

/// `exsltDateDayInMonth` (date.c:2366-2391).
fn date_day_in_month(dateTime: *const c_char) -> f64 {
    let dt = match getter_load(dateTime, &[XS_DATETIME, XS_DATE, XS_GMONTHDAY, XS_GDAY]) {
        Some(dt) => dt,
        None => return f64::NAN,
    };
    dt.day as f64
}

/// `exsltDateDayOfWeekInMonth` (date.c:2412-2437).
fn date_day_of_week_in_month(dateTime: *const c_char) -> f64 {
    let dt = match getter_load(dateTime, &[XS_DATETIME, XS_DATE]) {
        Some(dt) => dt,
        None => return f64::NAN,
    };
    ((dt.day as c_long - 1) / 7 + 1) as f64
}

/// `exsltDateDayInWeek` (date.c:2459-2486): 1 = Sunday .. 7 = Saturday.
fn date_day_in_week(dateTime: *const c_char) -> f64 {
    let dt = match getter_load(dateTime, &[XS_DATETIME, XS_DATE]) {
        Some(dt) => dt,
        None => return f64::NAN,
    };
    let diy = day_in_year(dt.day as c_long, dt.mon, dt.year);
    (day_in_week(diy, dt.year) + 1) as f64
}

/// `exsltDateHourInDay` (date.c:2588-2612).
fn date_hour_in_day(dateTime: *const c_char) -> f64 {
    let dt = match getter_load(dateTime, &[XS_DATETIME, XS_TIME]) {
        Some(dt) => dt,
        None => return f64::NAN,
    };
    dt.hour as f64
}

/// `exsltDateMinuteInHour` (date.c:2632-2656).
fn date_minute_in_hour(dateTime: *const c_char) -> f64 {
    let dt = match getter_load(dateTime, &[XS_DATETIME, XS_TIME]) {
        Some(dt) => dt,
        None => return f64::NAN,
    };
    dt.min as f64
}

/// `exsltDateSecondInMinute` (date.c:2678-2702).
fn date_second_in_minute(dateTime: *const c_char) -> f64 {
    let dt = match getter_load(dateTime, &[XS_DATETIME, XS_TIME]) {
        Some(dt) => dt,
        None => return f64::NAN,
    };
    dt.sec
}

/// `exsltDateLeapYear` (date.c:2004-2031): a boolean object, or NaN when the
/// year is unknown. Unlike the number getters it builds the value object here.
fn date_leap_year(dateTime: *const c_char) -> *mut XmlXPathObject {
    let dt = if dateTime.is_null() {
        current_date()
    } else {
        match parse_input(dateTime) {
            Some(d)
                if d.type_ == XS_DATETIME
                    || d.type_ == XS_DATE
                    || d.type_ == XS_GYEARMONTH
                    || d.type_ == XS_GYEAR =>
            {
                Some(d)
            }
            _ => None,
        }
    };
    // SAFETY: `xmlXPathNewFloat`/`xmlXPathNewBoolean` build a value object the
    // caller (the leap-year callback) pushes onto the stack; libxml2 owns it.
    unsafe {
        match dt {
            None => xmlXPathNewFloat(f64::NAN),
            Some(d) => xmlXPathNewBoolean(is_leap(d.year) as c_int),
        }
    }
}

// The English month/day name tables (date.c:2108-2122, 2157-2171, 2511-2520,
// 2552-2561); row 0 is the empty string the C answers for an unknown month/day.
static MONTH_NAMES: [&core::ffi::CStr; 13] = [
    c"",
    c"January",
    c"February",
    c"March",
    c"April",
    c"May",
    c"June",
    c"July",
    c"August",
    c"September",
    c"October",
    c"November",
    c"December",
];
static MONTH_ABBREVIATIONS: [&core::ffi::CStr; 13] = [
    c"", c"Jan", c"Feb", c"Mar", c"Apr", c"May", c"Jun", c"Jul", c"Aug", c"Sep", c"Oct", c"Nov",
    c"Dec",
];
static DAY_NAMES: [&core::ffi::CStr; 8] = [
    c"",
    c"Sunday",
    c"Monday",
    c"Tuesday",
    c"Wednesday",
    c"Thursday",
    c"Friday",
    c"Saturday",
];
static DAY_ABBREVIATIONS: [&core::ffi::CStr; 8] =
    [c"", c"Sun", c"Mon", c"Tue", c"Wed", c"Thu", c"Fri", c"Sat"];

/// The C's name-table index: a month/day in range, else 0 (the empty string).
fn name_index(value: f64, lo: f64, hi: f64) -> usize {
    if !value.is_nan() && value >= lo && value <= hi {
        value as usize
    } else {
        0
    }
}

/// `exsltDateMonthName` (date.c:2105-2129).
fn date_month_name(dateTime: *const c_char) -> *const c_char {
    let month = date_month_in_year(dateTime);
    MONTH_NAMES[name_index(month, 1.0, 12.0)]
        .as_ptr()
        .cast::<c_char>()
}

/// `exsltDateMonthAbbreviation` (date.c:2154-2178).
fn date_month_abbreviation(dateTime: *const c_char) -> *const c_char {
    let month = date_month_in_year(dateTime);
    MONTH_ABBREVIATIONS[name_index(month, 1.0, 12.0)]
        .as_ptr()
        .cast::<c_char>()
}

/// `exsltDateDayName` (date.c:2508-2527).
fn date_day_name(dateTime: *const c_char) -> *const c_char {
    let day = date_day_in_week(dateTime);
    DAY_NAMES[name_index(day, 1.0, 7.0)]
        .as_ptr()
        .cast::<c_char>()
}

/// `exsltDateDayAbbreviation` (date.c:2549-2568).
fn date_day_abbreviation(dateTime: *const c_char) -> *const c_char {
    let day = date_day_in_week(dateTime);
    DAY_ABBREVIATIONS[name_index(day, 1.0, 7.0)]
        .as_ptr()
        .cast::<c_char>()
}

// ---------------------------------------------------------------------------
// The ported macros and the shared callback preambles (date.c:3144-3755).
// ---------------------------------------------------------------------------

/// `xmlXPathCheckError` (xpathInternals.h:81): an error was raised.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
pub(super) unsafe fn check_error(ctxt: *mut XmlXPathParserContext) -> bool {
    // SAFETY: the caller's contract — `ctxt` is a live context; the read is the
    // macro's own field check (xpathInternals.h:81).
    unsafe { (*ctxt).error != XPATH_EXPRESSION_OK }
}

/// `xmlXPathSetArityError` (xpathInternals.h:51) — `xmlXPathSetError`
/// (xpathInternals.h:41): print through libxml2's road, record the arity error.
/// The file/line are the C's call site for shape only; libxml2 2.11.9 ignores
/// them (xpath.c:768-771).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
pub(super) unsafe fn arity_error(ctxt: *mut XmlXPathParserContext) {
    // SAFETY: the caller's contract — `ctxt` is a live context; [`set_error`] is
    // the macro's own two steps (common.rs).
    unsafe { set_error(ctxt, XPATH_INVALID_ARITY, "date.c", 0) }
}

/// `xmlXPathSetTypeError` (xpathInternals.h:56): record the type error.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
pub(super) unsafe fn type_error(ctxt: *mut XmlXPathParserContext) {
    // SAFETY: the caller's contract — `ctxt` is a live context; [`set_error`] is
    // the macro's own two steps (common.rs).
    unsafe { set_error(ctxt, XPATH_INVALID_TYPE, "date.c", 0) }
}

/// `xmlXPathReturnNumber` (xpathInternals.h:111-112): push a number onto the
/// stack — `valuePush(ctxt, xmlXPathNewFloat(val))`.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
pub(super) unsafe fn return_number(ctxt: *mut XmlXPathParserContext, val: f64) {
    // SAFETY: the caller's contract — `ctxt` is a live context; the constructor
    // and the push are the macro's own two steps.
    unsafe {
        value_push(ctxt, xmlXPathNewFloat(val));
    }
}

/// `xmlXPathReturnString` (xpathInternals.h:101-102): push a string onto the
/// stack — `valuePush(ctxt, xmlXPathWrapString(str))`. `WrapString` TAKES
/// OWNERSHIP of `str`; the stack (ultimately libxml2's free road) frees it.
///
/// # Safety
///
/// `ctxt` must be a live parser context; `val` must be a live string this
/// function takes ownership of.
pub(super) unsafe fn return_string(ctxt: *mut XmlXPathParserContext, val: *mut c_char) {
    // SAFETY: the caller's contract — `ctxt` is a live context, `val` is a live
    // string this function takes ownership of; the wrap and the push are the
    // macro's own two steps.
    unsafe {
        value_push(ctxt, xmlXPathWrapString(val));
    }
}

/// `xmlXPathReturnEmptyString` (xpathInternals.h:106-107): push the empty
/// string — `valuePush(ctxt, xmlXPathNewCString(""))`.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
pub(super) unsafe fn return_empty_string(ctxt: *mut XmlXPathParserContext) {
    // SAFETY: the caller's contract — `ctxt` is a live context; `c""` is a
    // static NUL-terminated string and [`xmlXPathNewCString`] copies it.
    unsafe {
        value_push(ctxt, xmlXPathNewCString(c"".as_ptr()));
    }
}

/// The shared preamble of the 0-or-1-argument callbacks (date.c:3314-3325 and
/// its twins): a wrong arity raises, then one argument pops a string (a pop
/// error raises the type error). `None` means "returned early"; the popped
/// string (NULL when there was no argument) is the caller's to free.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
pub(super) unsafe fn pop_arg(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) -> Option<*mut c_char> {
    // SAFETY: the caller's contract — `ctxt` is a live context; the arity check,
    // the pop and the error checks are the C's own steps in the same order.
    unsafe {
        if !(0..=1).contains(&nargs) {
            arity_error(ctxt);
            return None;
        }
        if nargs == 1 {
            let dt = xmlXPathPopString(ctxt);
            if check_error(ctxt) {
                type_error(ctxt);
                return None;
            }
            Some(dt)
        } else {
            Some(core::ptr::null_mut())
        }
    }
}

/// The number-getter callback shape (the X_IN_Y macro, date.c:3307-3333, and
/// `exsltDateYearFunction`, date.c:3246-3271): pop the optional argument, run
/// the getter, free the argument, push the number.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe fn number_callback(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
    getter: impl FnOnce(*const c_char) -> f64,
) {
    // SAFETY: the caller's contract — `ctxt` is a live context; every step is the
    // C's own (date.c:3314-3332).
    unsafe {
        let dt = match pop_arg(ctxt, nargs) {
            Some(dt) => dt,
            None => return,
        };
        let ret = getter(dt.cast::<c_char>());
        if !dt.is_null() {
            xmlFree(dt.cast::<c_void>());
        }
        return_number(ctxt, ret);
    }
}

/// The name-getter callback shape (date.c:3351-3379 and its twins): pop the
/// optional argument, run the getter (a static table entry, never NULL), free
/// the argument, push a fresh copy of the name.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe fn name_callback(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
    getter: impl FnOnce(*const c_char) -> *const c_char,
) {
    // SAFETY: the caller's contract — `ctxt` is a live context; every step is the
    // C's own (date.c:3357-3378).
    unsafe {
        let dt = match pop_arg(ctxt, nargs) {
            Some(dt) => dt,
            None => return,
        };
        let ret = getter(dt.cast::<c_char>());
        if !dt.is_null() {
            xmlFree(dt.cast::<c_void>());
        }
        if ret.is_null() {
            return_empty_string(ctxt);
        } else {
            return_string(ctxt, xmlStrdup(ret));
        }
    }
}

/// The string-returning callback shape (date.c:3168-3198 and its twins): pop the
/// optional argument, run the getter (a fresh string or NULL), free the
/// argument, push the string or the empty string. The C's `xsltGenericDebug`
/// line on the NULL arm writes to `xsltGenericDebugContext`, which is NULL
/// unless a host installs a debug function, so the port omits it (unobservable).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe fn str_callback(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
    getter: impl FnOnce(*const c_char) -> Option<*mut c_char>,
) {
    // SAFETY: the caller's contract — `ctxt` is a live context; every step is the
    // C's own (date.c:3173-3197).
    unsafe {
        let dt = match pop_arg(ctxt, nargs) {
            Some(dt) => dt,
            None => return,
        };
        let ret = getter(dt.cast::<c_char>());
        if !dt.is_null() {
            xmlFree(dt.cast::<c_void>());
        }
        match ret {
            Some(r) => return_string(ctxt, r),
            None => return_empty_string(ctxt),
        }
    }
}

// ---------------------------------------------------------------------------
// The 19 non-duration function callbacks (date.c:3144-3755), in the
// registration order; the six duration callbacks live in `date_dur.rs` and are
// spliced into the table below.
// ---------------------------------------------------------------------------

/// `date:date()` (date.c:3168-3198).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_date_date_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live context; [`str_callback`]
    // is the C's own shape.
    unsafe { str_callback(ctxt, nargs, date_date) }
}

/// `date:date-time()` (date.c:3144-3159): takes no argument.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_date_date_time_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live context; every step is the
    // C's own (date.c:3149-3158).
    unsafe {
        if nargs != 0 {
            arity_error(ctxt);
            return;
        }
        match date_date_time() {
            Some(r) => return_string(ctxt, r),
            None => return_empty_string(ctxt),
        }
    }
}

/// `date:day-abbreviation` (date.c:2549-2568 + its callback).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_date_day_abbreviation_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — `ctxt` is a live context; [`name_callback`]
    // is the C's own shape.
    unsafe { name_callback(ctxt, nargs, date_day_abbreviation) }
}

/// `date:day-in-month` (date.c:2366-2391 + its X_IN_Y callback).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_date_day_in_month_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — `ctxt` is a live context; [`number_callback`]
    // is the C's own shape.
    unsafe { number_callback(ctxt, nargs, date_day_in_month) }
}

/// `date:day-in-week` (date.c:2459-2486 + its X_IN_Y callback).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_date_day_in_week_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — `ctxt` is a live context; [`number_callback`]
    // is the C's own shape.
    unsafe { number_callback(ctxt, nargs, date_day_in_week) }
}

/// `date:day-in-year` (date.c:2319-2344 + its X_IN_Y callback).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_date_day_in_year_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — `ctxt` is a live context; [`number_callback`]
    // is the C's own shape.
    unsafe { number_callback(ctxt, nargs, date_day_in_year) }
}

/// `date:day-name` (date.c:2508-2527 + its callback).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_date_day_name_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live context; [`name_callback`]
    // is the C's own shape.
    unsafe { name_callback(ctxt, nargs, date_day_name) }
}

/// `date:day-of-week-in-month` (date.c:2412-2437 + its X_IN_Y callback).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_date_day_of_week_in_month_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — `ctxt` is a live context; [`number_callback`]
    // is the C's own shape.
    unsafe { number_callback(ctxt, nargs, date_day_of_week_in_month) }
}

/// `date:hour-in-day` (date.c:2588-2612 + its X_IN_Y callback).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_date_hour_in_day_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — `ctxt` is a live context; [`number_callback`]
    // is the C's own shape.
    unsafe { number_callback(ctxt, nargs, date_hour_in_day) }
}

/// `date:leap-year` (date.c:3280-3305): pushes a boolean (or NaN) object.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_date_leap_year_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live context; every step is the
    // C's own (date.c:3286-3304).
    unsafe {
        let dt = match pop_arg(ctxt, nargs) {
            Some(dt) => dt,
            None => return,
        };
        let ret = date_leap_year(dt.cast::<c_char>());
        if !dt.is_null() {
            xmlFree(dt.cast::<c_void>());
        }
        value_push(ctxt, ret);
    }
}

/// `date:minute-in-hour` (date.c:2632-2656 + its X_IN_Y callback).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_date_minute_in_hour_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — `ctxt` is a live context; [`number_callback`]
    // is the C's own shape.
    unsafe { number_callback(ctxt, nargs, date_minute_in_hour) }
}

/// `date:month-abbreviation` (date.c:2154-2178 + its callback).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_date_month_abbreviation_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — `ctxt` is a live context; [`name_callback`]
    // is the C's own shape.
    unsafe { name_callback(ctxt, nargs, date_month_abbreviation) }
}

/// `date:month-in-year` (date.c:2054-2080 + its X_IN_Y callback).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_date_month_in_year_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — `ctxt` is a live context; [`number_callback`]
    // is the C's own shape.
    unsafe { number_callback(ctxt, nargs, date_month_in_year) }
}

/// `date:month-name` (date.c:2105-2129 + its callback).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_date_month_name_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — `ctxt` is a live context; [`name_callback`]
    // is the C's own shape.
    unsafe { name_callback(ctxt, nargs, date_month_name) }
}

/// `date:second-in-minute` (date.c:2678-2702 + its X_IN_Y callback).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_date_second_in_minute_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — `ctxt` is a live context; [`number_callback`]
    // is the C's own shape.
    unsafe { number_callback(ctxt, nargs, date_second_in_minute) }
}

/// `date:time` (date.c:3207-3237).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_date_time_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live context; [`str_callback`]
    // is the C's own shape.
    unsafe { str_callback(ctxt, nargs, date_time) }
}

/// `date:week-in-month` (date.c:2267-2299 + its X_IN_Y callback).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_date_week_in_month_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — `ctxt` is a live context; [`number_callback`]
    // is the C's own shape.
    unsafe { number_callback(ctxt, nargs, date_week_in_month) }
}

/// `date:week-in-year` (date.c:2201-2244 + its X_IN_Y callback).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_date_week_in_year_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — `ctxt` is a live context; [`number_callback`]
    // is the C's own shape.
    unsafe { number_callback(ctxt, nargs, date_week_in_year) }
}

/// `date:year` (date.c:3246-3271).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe extern "C" fn exslt_date_year_function(ctxt: *mut XmlXPathParserContext, nargs: c_int) {
    // SAFETY: the caller's contract — `ctxt` is a live context; [`number_callback`]
    // is the C's own shape.
    unsafe { number_callback(ctxt, nargs, date_year) }
}

// ---------------------------------------------------------------------------
// The registration (date.c:3760-3956).
// ---------------------------------------------------------------------------

const DATE_NS: &core::ffi::CStr = c"http://exslt.org/dates-and-times";

/// The 25 ported functions in `exsltDateRegister`'s order (date.c:3763-3837):
/// the nineteen non-duration callbacks above plus the six duration callbacks
/// from [`crate::date_dur`]. Both entry points register the same 25; the date
/// module has no context-unsafe member.
const DATE_FUNCTIONS: [(
    &core::ffi::CStr,
    unsafe extern "C" fn(*mut XmlXPathParserContext, c_int),
); 25] = [
    (c"add", crate::date_dur::exslt_date_add_function),
    (
        c"add-duration",
        crate::date_dur::exslt_date_add_duration_function,
    ),
    (c"date", exslt_date_date_function),
    (c"date-time", exslt_date_date_time_function),
    (c"day-abbreviation", exslt_date_day_abbreviation_function),
    (c"day-in-month", exslt_date_day_in_month_function),
    (c"day-in-week", exslt_date_day_in_week_function),
    (c"day-in-year", exslt_date_day_in_year_function),
    (c"day-name", exslt_date_day_name_function),
    (
        c"day-of-week-in-month",
        exslt_date_day_of_week_in_month_function,
    ),
    (
        c"difference",
        crate::date_dur::exslt_date_difference_function,
    ),
    (c"duration", crate::date_dur::exslt_date_duration_function),
    (c"hour-in-day", exslt_date_hour_in_day_function),
    (c"leap-year", exslt_date_leap_year_function),
    (c"minute-in-hour", exslt_date_minute_in_hour_function),
    (
        c"month-abbreviation",
        exslt_date_month_abbreviation_function,
    ),
    (c"month-in-year", exslt_date_month_in_year_function),
    (c"month-name", exslt_date_month_name_function),
    (c"second-in-minute", exslt_date_second_in_minute_function),
    (c"seconds", crate::date_dur::exslt_date_seconds_function),
    (c"sum", crate::date_dur::exslt_date_sum_function),
    (c"time", exslt_date_time_function),
    (c"week-in-month", exslt_date_week_in_month_function),
    (c"week-in-year", exslt_date_week_in_year_function),
    (c"year", exslt_date_year_function),
];

/// The registration `exsltDateRegister` (date.c:3760-3838) makes: the 25 ported
/// functions under EXSLT_DATE_NAMESPACE.
pub(super) fn register_date() {
    // SAFETY: the names and the URI are static NUL-terminated strings this crate
    // owns; the callbacks are code addresses stored by the registry, never
    // called through this view.
    unsafe {
        for (name, func) in DATE_FUNCTIONS {
            xsltRegisterExtModuleFunction(name.as_ptr(), DATE_NS.as_ptr(), Some(func));
        }
    }
}

/// The registration `exsltDateXpathCtxtRegister` (date.c:3845-3956) makes: the
/// prefix bound to EXSLT_DATE_NAMESPACE and the 25 functions registered in one
/// XPath context, for use OUTSIDE XSLT. Answers 0 when all succeed, -1 when the
/// context or prefix is missing or any registration fails.
pub(super) fn register_date_xpath_ctxt(ctxt: *mut c_void, prefix: *const c_char) -> c_int {
    {
        // SAFETY: the caller's contract — `ctxt` is NULL or a live XPath context,
        // `prefix` is NULL or a live C string; the registrations store the
        // callback pointers, never call them.
        unsafe {
            if ctxt.is_null() || prefix.is_null() {
                return -1;
            }
            if xmlXPathRegisterNs(ctxt, prefix, DATE_NS.as_ptr()) != 0 {
                return -1;
            }
            for (name, func) in DATE_FUNCTIONS {
                if xmlXPathRegisterFuncNS(ctxt, name.as_ptr(), DATE_NS.as_ptr(), Some(func)) != 0 {
                    return -1;
                }
            }
            0
        }
    }
}

// ---------------------------------------------------------------------------
// The tests. Every one is Windows-only: the test imports keep the Windows
// raw-dylib form and the test process loads the REAL libxslt.dll from PATH (the
// gate puts third_party/capi/bin there), so the registered callbacks run inside
// libxml2's own XPath engine — the drop-in's real road.
// ---------------------------------------------------------------------------

#[cfg(all(test, windows))]
use crate::common::{
    xmlDocSetRootElement, xmlFreeDoc, xmlMalloc, xmlNewDoc, xmlNewNode, xsltApplyStylesheet,
    xsltExtModuleFunctionLookup, xsltFreeStylesheet, xsltInitGlobals, xsltParseStylesheetFile,
    xsltSaveResultToString,
};

#[cfg(all(test, windows))]
#[link(name = "libxml2", kind = "raw-dylib")]
unsafe extern "C" {
    // A real XPath context, for the per-context registration test — test-only.
    pub(super) fn xmlXPathNewContext(doc: *mut c_void) -> *mut c_void;
    pub(super) fn xmlXPathFunctionLookupNS(
        ctxt: *mut c_void,
        name: *const c_char,
        ns_uri: *const c_char,
    ) -> *mut c_void;
    pub(super) fn xmlXPathFreeContext(ctxt: *mut c_void);
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    // ---- the parse helpers (pure) ----

    #[test]
    fn the_date_parse_reads_a_full_date_time() {
        let dt = parse_date(b"2024-01-31T10:20:30\0").expect("a valid xs:dateTime");
        assert_eq!(dt.type_, XS_DATETIME);
        assert_eq!(dt.year, 2024);
        assert_eq!(dt.mon, 1);
        assert_eq!(dt.day, 31);
        assert_eq!(dt.hour, 10);
        assert_eq!(dt.min, 20);
        assert_eq!(dt.sec, 30.0);
    }

    #[test]
    fn the_date_parse_reads_each_right_truncation() {
        let d = parse_date(b"2024-01-31\0").expect("xs:date");
        assert_eq!(d.type_, XS_DATE);
        assert_eq!(d.year, 2024);
        assert_eq!(d.mon, 1);
        assert_eq!(d.day, 31);

        let t = parse_date(b"10:20:30\0").expect("xs:time");
        assert_eq!(t.type_, XS_TIME);
        assert_eq!(t.hour, 10);
        assert_eq!(t.min, 20);
        assert_eq!(t.sec, 30.0);

        let gm = parse_date(b"2024-01\0").expect("xs:gYearMonth");
        assert_eq!(gm.type_, XS_GYEARMONTH);
        assert_eq!(gm.year, 2024);
        assert_eq!(gm.mon, 1);

        let gy = parse_date(b"2024\0").expect("xs:gYear");
        assert_eq!(gy.type_, XS_GYEAR);
        assert_eq!(gy.year, 2024);
    }

    #[test]
    fn the_date_parse_reads_the_incomplete_dates() {
        let gd = parse_date(b"---31\0").expect("xs:gDay");
        assert_eq!(gd.type_, XS_GDAY);
        assert_eq!(gd.day, 31);

        let gmd = parse_date(b"--02-29\0").expect("xs:gMonthDay");
        assert_eq!(gmd.type_, XS_GMONTHDAY);
        assert_eq!(gmd.mon, 2);
        assert_eq!(gmd.day, 29);
    }

    #[test]
    fn the_date_parse_reads_a_time_zone() {
        let z = parse_date(b"2024-01-31T10:20:30Z\0").expect("xs:dateTime Z");
        assert_eq!(z.type_, XS_DATETIME);
        assert_eq!(z.tz_flag, 1);
        assert_eq!(z.tzo, 0);

        let plus = parse_date(b"2024-01-31T10:20:30+05:30\0").expect("xs:dateTime +05:30");
        assert_eq!(plus.tzo, 330);

        let minus = parse_date(b"2024-01-31T10:20:30-03:45\0").expect("xs:dateTime -03:45");
        assert_eq!(minus.tzo, -225);
    }

    #[test]
    fn the_date_parse_rejects_invalid_strings() {
        assert!(parse_date(b"not-a-date\0").is_none());
        assert!(parse_date(b"2024-13-01\0").is_none()); // month 13
        assert!(parse_date(b"2024-02-30\0").is_none()); // Feb 30
        assert!(parse_date(b"25:00:00\0").is_none()); // hour 25
        assert!(parse_date(b"\0").is_none()); // empty
    }

    // ---- the calendar helpers (pure) ----

    #[test]
    fn the_leap_year_test_matches_the_calendar() {
        assert!(is_leap(2024));
        assert!(!is_leap(2023));
        assert!(is_leap(2000));
        assert!(!is_leap(1900));
        assert!(is_leap(1600));
    }

    #[test]
    fn the_day_in_year_and_week_count_from_the_calendar() {
        assert_eq!(day_in_year(1, 1, 2024), 1);
        assert_eq!(day_in_year(31, 1, 2024), 31);
        // 2024 is a leap year: March 1 is day 61.
        assert_eq!(day_in_year(1, 3, 2024), 61);
        // 2024-01-01 was a Monday (Sunday = 0), 2024-01-31 a Wednesday (= 3).
        assert_eq!(day_in_week(1, 2024), 1);
        assert_eq!(day_in_week(31, 2024), 3);
    }

    #[test]
    fn the_current_date_is_the_one_of_the_engine() {
        let engine = safexslt::exslt_date::date_current();
        let ours = current_date().unwrap();
        assert_eq!(
            (ours.year as i64, ours.mon as i64),
            (engine.year as i64, engine.mon as i64)
        );
        assert_eq!(ours.tzo as i64, engine.tzo as i64);
    }

    // ---- the field getters ----

    #[test]
    fn the_field_getters_read_a_date_string() {
        assert_eq!(date_year(c"2024-01-31".as_ptr()), 2024.0);
        assert_eq!(date_month_in_year(c"2024-01-31".as_ptr()), 1.0);
        assert_eq!(date_day_in_month(c"2024-01-31".as_ptr()), 31.0);
        assert_eq!(date_day_in_year(c"2024-01-31".as_ptr()), 31.0);
        assert_eq!(date_day_of_week_in_month(c"2024-01-31".as_ptr()), 5.0);
        assert_eq!(date_week_in_year(c"2024-01-31".as_ptr()), 5.0);
        assert_eq!(date_week_in_month(c"2024-01-31".as_ptr()), 5.0);
        assert_eq!(date_day_in_week(c"2024-01-31".as_ptr()), 4.0); // Wednesday
    }

    #[test]
    fn the_time_getters_read_a_time_string() {
        assert_eq!(date_hour_in_day(c"10:20:30".as_ptr()), 10.0);
        assert_eq!(date_minute_in_hour(c"10:20:30".as_ptr()), 20.0);
        assert_eq!(date_second_in_minute(c"10:20:30".as_ptr()), 30.0);
    }

    #[test]
    fn the_getters_answer_nan_for_a_wrong_type_or_bad_string() {
        // year() rejects a time string; hour-in-day() rejects a date string.
        assert!(date_year(c"10:20:30".as_ptr()).is_nan());
        assert!(date_hour_in_day(c"2024-01-31".as_ptr()).is_nan());
        // An unparseable string is NaN everywhere.
        assert!(date_year(c"nope".as_ptr()).is_nan());
        assert!(date_month_in_year(c"nope".as_ptr()).is_nan());
    }

    #[test]
    fn the_name_getters_read_the_tables() {
        // SAFETY: each getter answers a pointer into a NUL-terminated static
        // table entry, so reading it back through CStr is sound.
        unsafe {
            assert_eq!(
                core::ffi::CStr::from_ptr(date_month_name(c"2024-01-31".as_ptr()))
                    .to_str()
                    .unwrap(),
                "January"
            );
            assert_eq!(
                core::ffi::CStr::from_ptr(date_month_abbreviation(c"2024-12-01".as_ptr()))
                    .to_str()
                    .unwrap(),
                "Dec"
            );
            // 2024-01-31 was a Wednesday.
            assert_eq!(
                core::ffi::CStr::from_ptr(date_day_name(c"2024-01-31".as_ptr()))
                    .to_str()
                    .unwrap(),
                "Wednesday"
            );
            assert_eq!(
                core::ffi::CStr::from_ptr(date_day_abbreviation(c"2024-01-31".as_ptr()))
                    .to_str()
                    .unwrap(),
                "Wed"
            );
        }
    }

    #[test]
    fn the_formatters_split_a_date_time() {
        // SAFETY: date_date/date_time answer an xmlStrdup'd string (libxml2's
        // allocator); the test reads it back and releases it with xmlFree.
        unsafe {
            let d = date_date(c"2024-01-31T10:20:30".as_ptr()).expect("the date part");
            assert_eq!(core::ffi::CStr::from_ptr(d).to_str().unwrap(), "2024-01-31");
            xmlFree(d.cast::<c_void>());

            let t = date_time(c"2024-01-31T10:20:30".as_ptr()).expect("the time part");
            assert_eq!(core::ffi::CStr::from_ptr(t).to_str().unwrap(), "10:20:30");
            xmlFree(t.cast::<c_void>());

            // A time zone is kept on both halves (date.c:1334, 1359).
            let dz = date_date(c"2024-01-31T10:20:30Z".as_ptr()).expect("the date with Z");
            assert_eq!(
                core::ffi::CStr::from_ptr(dz).to_str().unwrap(),
                "2024-01-31Z"
            );
            xmlFree(dz.cast::<c_void>());

            let tz = date_time(c"2024-01-31T10:20:30Z".as_ptr()).expect("the time with Z");
            assert_eq!(core::ffi::CStr::from_ptr(tz).to_str().unwrap(), "10:20:30Z");
            xmlFree(tz.cast::<c_void>());
        }
    }

    // ---- the registration ----

    #[test]
    fn the_date_register_fills_the_module_registry() {
        // Serializes against the other registry-touching tests (see the lock).
        let _guard = crate::exslt_reg_lock();
        unsafe {
            register_date();
            for (name, _) in DATE_FUNCTIONS {
                assert!(
                    !xsltExtModuleFunctionLookup(name.as_ptr(), DATE_NS.as_ptr()).is_null(),
                    "{} is not registered",
                    name.to_str().unwrap()
                );
            }
        }
    }

    #[test]
    fn the_xpath_ctxt_register_binds_the_prefix_and_functions() {
        // Serializes against the other tests that enter libxml2/libxslt.
        let _guard = crate::exslt_reg_lock();
        unsafe {
            // A missing context or prefix answers -1 (date.c:3848-3849).
            assert_eq!(
                register_date_xpath_ctxt(core::ptr::null_mut(), c"d".as_ptr()),
                -1
            );
            assert_eq!(
                register_date_xpath_ctxt(
                    xmlXPathNewContext(core::ptr::null_mut()),
                    core::ptr::null()
                ),
                -1
            );

            let ctxt = xmlXPathNewContext(core::ptr::null_mut());
            assert!(!ctxt.is_null());
            assert_eq!(register_date_xpath_ctxt(ctxt, c"d".as_ptr()), 0);
            // The lookup only reads the context's own table, so the global
            // registry the other tests fill does not interfere. All 19 are
            // reachable per context (date.c:3850-3952).
            for (name, _) in DATE_FUNCTIONS {
                assert!(
                    !xmlXPathFunctionLookupNS(ctxt, name.as_ptr(), DATE_NS.as_ptr()).is_null(),
                    "{} is not registered per context",
                    name.to_str().unwrap()
                );
            }
            xmlXPathFreeContext(ctxt);
        }
    }

    // ---- the hermetic parser context and the arity errors ----

    /// The full `_xmlXPathParserContext` size (xpath.h:387-404): the hermetic
    /// contexts allocate it in full so every field a libxml2 road reads sits
    /// inside the block. Duplicated from the sets module's test helpers, which
    /// are private to that module.
    const PARSER_CONTEXT_SIZE: usize = 88;

    /// A zero-filled parser context with a one-slot value stack — the shape the
    /// host's own exchange builds and libxml2's `xmlXPathNewParserContext`
    /// leaves (xpath.c:6240-6264). `one` is parked on the stack when present.
    ///
    /// # Safety
    ///
    /// The caller owns the block and frees it through [`free_ctxt`].
    unsafe fn hermetic_ctxt(one: Option<*mut XmlXPathObject>) -> *mut XmlXPathParserContext {
        // SAFETY: the caller's contract — this test helper owns the block it
        // allocates and frees through [`free_ctxt`]; the writes are the field
        // setup `xmlXPathNewParserContext` leaves (xpath.c:6240-6264).
        unsafe {
            let ctxt = xmlMalloc(PARSER_CONTEXT_SIZE).cast::<XmlXPathParserContext>();
            core::ptr::write_bytes(ctxt.cast::<u8>(), 0, PARSER_CONTEXT_SIZE);
            let tab = xmlMalloc(core::mem::size_of::<*mut XmlXPathObject>())
                .cast::<*mut XmlXPathObject>();
            core::ptr::write_bytes(
                tab.cast::<u8>(),
                0,
                core::mem::size_of::<*mut XmlXPathObject>(),
            );
            (*ctxt).valueTab = tab;
            (*ctxt).valueMax = 1;
            if let Some(obj) = one {
                *tab = obj;
                (*ctxt).valueNr = 1;
                (*ctxt).value = obj;
            }
            ctxt
        }
    }

    /// Frees a hermetic context's stack and block (the objects on it are freed
    /// by the caller first).
    ///
    /// # Safety
    ///
    /// `ctxt` must be a hermetic block from [`hermetic_ctxt`].
    unsafe fn free_ctxt(ctxt: *mut XmlXPathParserContext) {
        // SAFETY: the caller's contract — `ctxt` is a hermetic block from
        // [`hermetic_ctxt`]; the frees release the stack and the block.
        unsafe {
            xmlFree((*ctxt).valueTab.cast::<c_void>());
            xmlFree(ctxt.cast::<c_void>());
        }
    }

    #[test]
    fn the_date_functions_raise_on_a_wrong_argument_count() {
        // Serializes against the other tests that enter libxml2/libxslt.
        let _guard = crate::exslt_reg_lock();
        unsafe {
            // year() with two arguments: arity (date.c:3252-3255).
            let ctxt = hermetic_ctxt(None);
            exslt_date_year_function(ctxt, 2);
            assert_eq!((*ctxt).error, XPATH_INVALID_ARITY);
            assert_eq!((*ctxt).valueNr, 0);
            free_ctxt(ctxt);

            // date-time() takes no argument: arity with one (date.c:3149-3152).
            let ctxt = hermetic_ctxt(None);
            exslt_date_date_time_function(ctxt, 1);
            assert_eq!((*ctxt).error, XPATH_INVALID_ARITY);
            assert_eq!((*ctxt).valueNr, 0);
            free_ctxt(ctxt);
        }
    }

    // ---- the end-to-end transform through the real libxslt.dll ----

    /// The stylesheet the end-to-end test transforms — one whose output the
    /// real xsltproc answered.
    const STYLE_XSL: &str = "<?xml version=\"1.0\"?>\n\
<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xmlns:d=\"http://exslt.org/dates-and-times\">\n\
<xsl:output method=\"xml\"/>\n\
<xsl:template match=\"/\">\n\
<o>\n\
<a><xsl:value-of select=\"d:year('2024-01-31')\"/></a>\n\
<b><xsl:value-of select=\"d:month-in-year('2024-01-31')\"/></b>\n\
<c><xsl:value-of select=\"d:day-in-month('2024-01-31')\"/></c>\n\
<e><xsl:value-of select=\"d:month-name('2024-01-31')\"/></e>\n\
<f><xsl:value-of select=\"d:day-name('2024-01-31')\"/></f>\n\
<g><xsl:value-of select=\"d:date('2024-01-31T10:20:30')\"/></g>\n\
<h><xsl:value-of select=\"d:time('2024-01-31T10:20:30')\"/></h>\n\
<i><xsl:value-of select=\"d:day-in-week('2024-01-31')\"/></i>\n\
</o>\n\
</xsl:template>\n\
</xsl:stylesheet>\n";

    /// The real xsltproc's stdout bytes for [`STYLE_XSL`] over `<r/>` (recorded 2026-12-23).
    const EXPECTED: &[u8] = b"<?xml version=\"1.0\"?>\n\
<o xmlns:d=\"http://exslt.org/dates-and-times\"><a>2024</a><b>1</b><c>31</c><e>January</e><f>Wednesday</f><g>2024-01-31</g><h>10:20:30</h><i>4</i></o>\n";

    #[test]
    fn the_date_module_transforms_end_to_end() {
        // Serializes against the other registry-touching tests (see the lock).
        let _guard = crate::exslt_reg_lock();
        unsafe {
            xsltInitGlobals();
            register_date();

            // The stylesheet path must carry FORWARD slashes: libxslt resolves
            // hrefs as URIs, and a backslash path fails to load. The URI is a
            // CString: a Rust String's buffer is NOT NUL-terminated, and libxslt
            // reads it as a C string, running past the end into heap garbage.
            let path = std::env::temp_dir()
                .join(format!("safexslt-exslt-date-{}.xsl", std::process::id()));
            std::fs::write(&path, STYLE_XSL).unwrap();
            let uri = std::ffi::CString::new(path.to_str().unwrap().replace('\\', "/")).unwrap();
            let style = xsltParseStylesheetFile(uri.as_ptr().cast::<c_char>());
            assert!(!style.is_null(), "the stylesheet did not parse");

            // The input: <r/> — the stylesheet answers from fixed date strings,
            // so the input document carries nothing.
            let doc = xmlNewDoc(c"1.0".as_ptr());
            let root = xmlNewNode(core::ptr::null_mut(), c"r".as_ptr());
            xmlDocSetRootElement(doc, root);

            let res = xsltApplyStylesheet(style, doc, core::ptr::null_mut());
            assert!(!res.is_null(), "the transform produced no result");
            let mut txt: *mut c_void = core::ptr::null_mut();
            let mut len: c_int = 0;
            xsltSaveResultToString(&mut txt, &mut len, res, style);
            assert!(len > 0, "the result serialized to nothing");
            let got = std::slice::from_raw_parts(txt.cast::<u8>(), len as usize);
            assert_eq!(got, EXPECTED);

            xmlFree(txt);
            xmlFreeDoc(res);
            xmlFreeDoc(doc);
            xsltFreeStylesheet(style);
            std::fs::remove_file(&path).ok();
        }
    }
}
