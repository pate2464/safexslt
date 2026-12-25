//! EXSLT Dates and Times — a port of `third_party/libxslt/libexslt/date.c`. Ground truth is the C
//! file; every function below cites its
//! date.c line range. The module registers 25 XPath functions under
//! [`crate::extensions::EXSLT_DATE_NAMESPACE`]: 19 that extract
//! or format, and 6 that calculate.
//!
//! The date value is a tagged union of the XML Schema datatypes (date.c:67-92):
//! the `type` field is a BITMASK (`XS_DATETIME = XS_DATE | XS_TIME`, …), so the
//! C's ordered comparisons (`x->type < XS_GYEAR`) and bitwise tests
//! (`type & XS_TIME`) are reproduced with the same u8 constants. A `year` of 0
//! is illegal (XML Schema has no year 0); internally year 0 is allowed and the
//! value is shifted when parsing/formatting (date.c:219-224, :1977).
//!
//! The current-time fallback (date.c:678-789 `exsltDateCurrent`) reads
//! `SOURCE_DATE_EPOCH` when set (a UTC `gmtime`, so `tzo = 0`, `tz_flag = 0`)
//! and otherwise the system clock. The variable is read with libxslt's `strtol`
//! (date.c:702), not a strict integer parse: a MALFORMED value still
//! yields a number ("123abc" → 123, "abc" → 0) and only an overflow falls back.
//! Without it the time is the local one ([`crate::local_time`]).

// ----------------------------------------------------------------------
// date.c:67-77 — the datatype bitmask.
// ----------------------------------------------------------------------
/// `EXSLT_UNKNOWN` (date.c:68).
pub const EXSLT_UNKNOWN: u8 = 0;
/// `XS_TIME` (date.c:69).
pub const XS_TIME: u8 = 1;
/// `XS_GDAY` (date.c:70).
pub const XS_GDAY: u8 = 2;
/// `XS_GMONTH` (date.c:71).
pub const XS_GMONTH: u8 = 4;
/// `XS_GMONTHDAY` (date.c:72).
pub const XS_GMONTHDAY: u8 = 6;
/// `XS_GYEAR` (date.c:73).
pub const XS_GYEAR: u8 = 8;
/// `XS_GYEARMONTH` (date.c:74).
pub const XS_GYEARMONTH: u8 = 12;
/// `XS_DATE` (date.c:75).
pub const XS_DATE: u8 = 14;
/// `XS_DATETIME` (date.c:76).
pub const XS_DATETIME: u8 = 15;

/// date.c:82-92 — a parsed date/time value. `mon`/`day`/`hour`/`min` are the
/// C's bitfields (4/5/5/6 bits); `sec` is a double; `tzo` is the C's
/// `signed int :12` minutes offset. `year` is `long` in the C (32-bit on
/// Windows, 64-bit on Linux); we keep it in i64 and bound it with the
/// platform's LONG_MAX / LONG_MIN like every date.c guard does.
#[derive(Debug, Clone, PartialEq)]
pub struct DateVal {
    pub typ: u8,
    pub year: i64,
    pub mon: u8,
    pub day: u8,
    pub hour: u8,
    pub min: u8,
    pub sec: f64,
    pub tz_flag: bool,
    pub tzo: i32,
}

/// date.c:97-102 — a parsed duration. `mon` stores years as `years * 12`;
/// `sec` holds `0 <= sec < SECS_PER_DAY`.
#[derive(Debug, Clone, PartialEq)]
pub struct DurVal {
    pub mon: i64,
    pub day: i64,
    pub sec: f64,
}

// ----------------------------------------------------------------------
// date.c:110-168 — validation macros and tables.
// ----------------------------------------------------------------------
/// date.c:124-127.
const DAYS_IN_MONTH: [i64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
const DAYS_IN_MONTH_LEAP: [i64; 12] = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
/// date.c:160-163.
const DAY_IN_YEAR_BY_MONTH: [i64; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
const DAY_IN_LEAP_YEAR_BY_MONTH: [i64; 12] =
    [0, 31, 60, 91, 121, 152, 182, 213, 244, 274, 305, 335];

const SECS_PER_MIN: i64 = 60;
const SECS_PER_HOUR: i64 = 3600;
const SECS_PER_DAY: i64 = 86400;
const MINS_PER_DAY: i64 = 1440;
const HOURS_PER_DAY: i64 = 24;

/// libexslt's `exsltDateVal.year` / `exsltDateDurVal.day` are C `long` (date.c:73, :84), whose size
/// is platform-dependent: 32-BIT on Windows (LLP64, MSVC), 64-BIT on Linux/macOS (LP64). So EVERY
/// overflow guard in date.c is bounded by the platform's `LONG_MAX`, and a value past it makes the
/// C return NULL → the empty string (or NAN for a number). We keep the fields in i64 on both
/// platforms (the guards stop the arithmetic well inside the range, so the two agree) but bound
/// them with these constants — the Windows side probed, the Linux side by the difftest case
/// `own/exslt-date-extremes` (its judge is 64-bit `long`).
#[cfg(windows)]
const LONG_MAX: i64 = i32::MAX as i64; // 2147483647
#[cfg(not(windows))]
const LONG_MAX: i64 = i64::MAX; // 9223372036854775807
#[cfg(windows)]
const LONG_MIN: i64 = i32::MIN as i64; // -2147483648
#[cfg(not(windows))]
const LONG_MIN: i64 = i64::MIN; // -9223372036854775808
/// `YEAR_MAX` / `YEAR_MIN` (date.c:170-171): `LONG_MAX` and `-LONG_MAX + 1`
/// (-2147483647 on Windows, -9223372036854775806 on Linux).
const YEAR_MAX: i64 = LONG_MAX;
const YEAR_MIN: i64 = -LONG_MAX + 1;

/// `IS_LEAP` (date.c:121-122): divisible by 4 and (not divisible by 25 or
/// divisible by 16). Rust's `/`/`%`/`&` on `i64` match C99 two's-complement
/// behaviour, so negative years follow the C exactly.
pub fn is_leap(y: i64) -> bool {
    (y & 3) == 0 && (y % 25 != 0 || (y & 15) == 0)
}

/// `VALID_MONTH` (date.c:114).
fn valid_month(mon: i64) -> bool {
    (1..=12).contains(&mon)
}
/// `VALID_DAY` (date.c:116).
fn valid_day(day: i64) -> bool {
    (1..=31).contains(&day)
}
/// `VALID_HOUR` (date.c:117).
fn valid_hour(hr: i64) -> bool {
    (0..=23).contains(&hr)
}
/// `VALID_MIN` (date.c:118).
fn valid_min(min: i64) -> bool {
    (0..=59).contains(&min)
}
/// `VALID_SEC` (date.c:119).
fn valid_sec(sec: f64) -> bool {
    (0.0..60.0).contains(&sec)
}
/// `VALID_TZO` (date.c:120).
fn valid_tzo(tzo: i32) -> bool {
    tzo > -1440 && tzo < 1440
}
/// `MAX_DAYINMONTH` (date.c:129-130).
fn max_day_in_month(year: i64, mon: u8) -> i64 {
    if is_leap(year) {
        DAYS_IN_MONTH_LEAP[(mon - 1) as usize]
    } else {
        DAYS_IN_MONTH[(mon - 1) as usize]
    }
}
/// `VALID_MDAY` (date.c:132-135).
fn valid_mday(dt: &DateVal) -> bool {
    dt.day as i64 <= max_day_in_month(dt.year, dt.mon)
}
/// `VALID_DATE` (date.c:137-138).
fn valid_date(dt: &DateVal) -> bool {
    valid_month(dt.mon as i64) && valid_mday(dt)
}
/// `VALID_TIME` (date.c:144-146).
fn valid_time(dt: &DateVal) -> bool {
    dt.hour <= 23 && dt.min <= 59 && valid_sec(dt.sec) && valid_tzo(dt.tzo)
}
/// `VALID_DATETIME` (date.c:148-149).
fn valid_datetime(dt: &DateVal) -> bool {
    valid_date(dt) && valid_time(dt)
}

/// `exsltDateCreateDate` (date.c:600-620): zeroed, `mon = day = 1`, type set
/// unless `EXSLT_UNKNOWN`.
fn create_date(typ: u8) -> DateVal {
    DateVal {
        typ,
        year: 0,
        mon: 1,
        day: 1,
        hour: 0,
        min: 0,
        sec: 0.0,
        tz_flag: false,
        tzo: 0,
    }
}

/// `exsltDateCreateDuration` (date.c:643-657): zeroed.
fn create_duration() -> DurVal {
    DurVal {
        mon: 0,
        day: 0,
        sec: 0.0,
    }
}

// ----------------------------------------------------------------------
// date.c:189-557 — the sub-parsers. The C walks a `const xmlChar *` cursor;
// [`P`] mirrors it over the input bytes, reading a byte past the end as 0 (the
// C's NUL terminator).
// ----------------------------------------------------------------------
struct P<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> P<'a> {
    /// `cur[off]`, 0 past the end (the C reads the NUL).
    fn at(&self, off: usize) -> u8 {
        let p = self.i + off;
        if p < self.b.len() { self.b[p] } else { 0 }
    }
    /// `*cur`.
    fn cur(&self) -> u8 {
        self.at(0)
    }
}

/// `IS_TZO_CHAR` (date.c:110-111).
fn is_tzo_char(c: u8) -> bool {
    c == 0 || c == b'Z' || c == b'+' || c == b'-'
}

/// `PARSE_2_DIGITS` (date.c:285-297): two digits, validated by `valid`; the
/// cursor always advances by 2. Returns `(code, value)` — code 0 ok, 1 a
/// non-digit, 2 out of range (value only meaningful when code == 0).
fn parse_2_digits<F>(p: &mut P, valid: F) -> (i32, i64)
where
    F: Fn(i64) -> bool,
{
    let c0 = p.at(0);
    let c1 = p.at(1);
    p.i += 2;
    if !c0.is_ascii_digit() || !c1.is_ascii_digit() {
        return (1, 0);
    }
    let val = (c0 - b'0') as i64 * 10 + (c1 - b'0') as i64;
    if !valid(val) {
        return (2, 0);
    }
    (0, val)
}

/// `PARSE_FLOAT` (date.c:329-341): a 2-digit integer part (always `>= 0`, so
/// `VALID_ALWAYS`) plus an optional `.fff` fraction. Returns `(code, value)`.
fn parse_float(p: &mut P) -> (i32, f64) {
    let (code, int) = parse_2_digits(p, |_| true);
    if code != 0 {
        return (code, 0.0);
    }
    let mut val = int as f64;
    if p.cur() == b'.' {
        p.i += 1;
        if !p.cur().is_ascii_digit() {
            return (1, 0.0);
        }
        let mut mult = 1.0;
        while p.cur().is_ascii_digit() {
            mult /= 10.0;
            val += (p.cur() - b'0') as f64 * mult;
            p.i += 1;
        }
    }
    (0, val)
}

/// `_exsltDateParseGYear` (date.c:189-234). Returns 0 ok, -1/1/2 error.
fn parse_gyear(dt: &mut DateVal, p: &mut P) -> i32 {
    let c = p.cur();
    if !(c.is_ascii_digit() || c == b'-' || c == b'+') {
        return -1;
    }
    let mut isneg = false;
    if c == b'-' {
        isneg = true;
        p.i += 1;
    }
    let first_char = p.cur();
    let mut digcnt = 0usize;
    while p.cur().is_ascii_digit() {
        // date.c:207: `dt->year >= YEAR_MAX / 10` — the platform's `long`
        // bound. On Windows (32-bit) a 10-digit year is only accepted while
        // the first 9 digits stay below 214748364 ("1234567890" parses,
        // "2147483647" and everything past it fail; probed); on Linux
        // (64-bit) the guard is 922337203685477580, so years up to
        // 9223372036854775799 parse.
        if dt.year >= YEAR_MAX / 10 {
            return -1;
        }
        dt.year = dt.year * 10 + (p.cur() - b'0') as i64;
        p.i += 1;
        digcnt += 1;
    }
    if digcnt < 4 || (digcnt > 4 && first_char == b'0') {
        return 1;
    }
    if dt.year == 0 {
        return 2;
    }
    if isneg {
        dt.year = -dt.year + 1;
    }
    0
}

/// `_exsltDateParseGMonth` (date.c:354-372).
fn parse_gmonth(dt: &mut DateVal, p: &mut P) -> i32 {
    let (code, val) = parse_2_digits(p, valid_month);
    if code != 0 {
        return code;
    }
    dt.mon = val as u8;
    0
}

/// `_exsltDateParseGDay` (date.c:385-403).
fn parse_gday(dt: &mut DateVal, p: &mut P) -> i32 {
    let (code, val) = parse_2_digits(p, valid_day);
    if code != 0 {
        return code;
    }
    dt.day = val as u8;
    0
}

/// `_exsltDateParseTime` (date.c:438-480).
fn parse_time(dt: &mut DateVal, p: &mut P) -> i32 {
    let (code, hour) = parse_2_digits(p, valid_hour);
    if code != 0 {
        return code;
    }
    if p.cur() != b':' {
        return 1;
    }
    p.i += 1;
    dt.hour = hour as u8;
    let (code, min) = parse_2_digits(p, valid_min);
    if code != 0 {
        return code;
    }
    dt.min = min as u8;
    if p.cur() != b':' {
        return 1;
    }
    p.i += 1;
    let (code, sec) = parse_float(p);
    if code != 0 {
        return code;
    }
    dt.sec = sec;
    if !valid_time(dt) {
        return 2;
    }
    0
}

/// `_exsltDateParseTimeZone` (date.c:493-557). `tz_flag` is set ONLY for an
/// explicit `Z` (the C leaves it untouched for `+`/`-`). The C updates the
/// caller's `*str` ONLY on success, so a FAILED parse must leave the cursor
/// unchanged — `RETURN_TYPE_IF_VALID` falls through and keeps parsing from the
/// same position. [`parse_timezone`] therefore saves/restores `p.i`.
fn parse_timezone(dt: &mut DateVal, p: &mut P) -> i32 {
    let start = p.i;
    let code = parse_timezone_body(dt, p);
    if code != 0 {
        p.i = start;
    }
    code
}

fn parse_timezone_body(dt: &mut DateVal, p: &mut P) -> i32 {
    match p.cur() {
        0 => {
            dt.tz_flag = false;
            dt.tzo = 0;
        }
        b'Z' => {
            dt.tz_flag = true;
            dt.tzo = 0;
            p.i += 1;
        }
        b'+' | b'-' => {
            let isneg = p.cur() == b'-';
            p.i += 1;
            let (code, hh) = parse_2_digits(p, valid_hour);
            if code != 0 {
                return code;
            }
            if p.cur() != b':' {
                return 1;
            }
            p.i += 1;
            dt.tzo = hh as i32 * 60;
            let (code, mm) = parse_2_digits(p, valid_min);
            if code != 0 {
                return code;
            }
            dt.tzo += mm as i32;
            if isneg {
                dt.tzo = -dt.tzo;
            }
            if !valid_tzo(dt.tzo) {
                return 2;
            }
        }
        _ => return 1,
    }
    0
}

/// The `RETURN_TYPE_IF_VALID` macro (date.c:806-815) as a tri-state: the C
/// either RETURNS the typed date, `goto error`s (trailing garbage after a valid
/// time zone), or FALLS THROUGH to the next parse attempt.
enum TzResult {
    Returned(DateVal),
    FallThrough,
    Error,
}

fn try_tz(dt: &mut DateVal, p: &mut P, typ: u8) -> TzResult {
    if is_tzo_char(p.cur()) {
        let code = parse_timezone(dt, p);
        if code == 0 {
            if p.cur() != 0 {
                return TzResult::Error;
            }
            dt.typ = typ;
            return TzResult::Returned(dt.clone());
        }
    }
    TzResult::FallThrough
}

/// `exsltDateParse` (date.c:799-939). `None` is the C's NULL (error).
pub fn parse_date(s: &str) -> Option<DateVal> {
    let mut dt = create_date(EXSLT_UNKNOWN);
    let mut p = P {
        b: s.as_bytes(),
        i: 0,
    };
    // date.c:820's first-char guard is `(*cur!='-') && (*cur<'0') && (*cur>'9')`
    // — the last two conjuncts are mutually exclusive, so it is ALWAYS false and
    // never returns; the C's own bug, reproduced by omitting it.

    if p.at(0) == b'-' && p.at(1) == b'-' {
        // An incomplete date: xs:gDay / xs:gMonth / xs:gMonthDay (date.c:827-872).
        p.i += 2;
        if p.cur() == b'-' {
            p.i += 1; // ---DD
            if parse_gday(&mut dt, &mut p) != 0 {
                return None;
            }
            return match try_tz(&mut dt, &mut p, XS_GDAY) {
                TzResult::Returned(d) => Some(d),
                _ => None, // the C `goto error`s on fall-through here
            };
        }
        if parse_gmonth(&mut dt, &mut p) != 0 {
            return None;
        }
        if p.cur() != b'-' {
            return None;
        }
        p.i += 1;
        if p.cur() == b'-' {
            p.i += 1; // --MM--
            return match try_tz(&mut dt, &mut p, XS_GMONTH) {
                TzResult::Returned(d) => Some(d),
                _ => None,
            };
        }
        // --MM-DD
        if parse_gday(&mut dt, &mut p) != 0 {
            return None;
        }
        return match try_tz(&mut dt, &mut p, XS_GMONTHDAY) {
            TzResult::Returned(d) => Some(d),
            _ => None,
        };
    }

    // A right-truncated date or an xs:time: try xs:time, then fall back (date.c:
    // 878-884). A successful time parse that does not yield XS_TIME falls
    // through to the date parsing below (the C resets `cur = dateTime` but keeps
    // `dt`); for every corpus shape that fallback then fails, so `dt`'s leftover
    // time fields are never observed.
    if p.cur().is_ascii_digit() && parse_time(&mut dt, &mut p) == 0 {
        match try_tz(&mut dt, &mut p, XS_TIME) {
            TzResult::Returned(d) => return Some(d),
            TzResult::Error => return None,
            TzResult::FallThrough => {}
        }
    }

    // Fallback: right-truncated date parsing (date.c:886-933). Reset the cursor.
    p.i = 0;
    if parse_gyear(&mut dt, &mut p) != 0 {
        return None;
    }
    match try_tz(&mut dt, &mut p, XS_GYEAR) {
        TzResult::Returned(d) => return Some(d),
        TzResult::Error => return None,
        TzResult::FallThrough => {}
    }
    if p.cur() != b'-' {
        return None;
    }
    p.i += 1;
    if parse_gmonth(&mut dt, &mut p) != 0 {
        return None;
    }
    match try_tz(&mut dt, &mut p, XS_GYEARMONTH) {
        TzResult::Returned(d) => return Some(d),
        TzResult::Error => return None,
        TzResult::FallThrough => {}
    }
    if p.cur() != b'-' {
        return None;
    }
    p.i += 1;
    if parse_gday(&mut dt, &mut p) != 0 || !valid_date(&dt) {
        return None;
    }
    match try_tz(&mut dt, &mut p, XS_DATE) {
        TzResult::Returned(d) => return Some(d),
        TzResult::Error => return None,
        TzResult::FallThrough => {}
    }
    if p.cur() != b'T' {
        return None;
    }
    p.i += 1;
    if parse_time(&mut dt, &mut p) != 0 {
        return None;
    }
    let code = parse_timezone(&mut dt, &mut p);
    if code != 0 || p.cur() != 0 || !valid_datetime(&dt) {
        return None;
    }
    dt.typ = XS_DATETIME;
    Some(dt)
}

/// `exsltDateParseDuration` (date.c:949-1108). `None` is the C's NULL.
pub fn parse_duration(s: &str) -> Option<DurVal> {
    let mut p = P {
        b: s.as_bytes(),
        i: 0,
    };
    let mut isneg = false;
    if p.cur() == b'-' {
        isneg = true;
        p.i += 1;
    }
    if p.cur() != b'P' {
        return None;
    }
    p.i += 1;
    if p.cur() == 0 {
        return None;
    }
    let mut dur = create_duration();
    let mut seq: usize = 0;
    let mut secs: i64 = 0;
    let mut sec_frac: f64 = 0.0;
    let desig = b"YMDHMS";

    while p.cur() != 0 {
        let mut num: i64 = 0;
        let mut has_digits = false;
        let mut has_frac = false;
        if seq >= desig.len() {
            return None;
        }
        if p.cur() == b'T' {
            if seq > 3 {
                return None;
            }
            p.i += 1;
            seq = 3;
        } else if seq == 3 {
            return None;
        }
        // date.c:1001-1005: the digit loop is bounded by the platform's
        // `LONG_MAX` — at most 10 digits on Windows (32-bit), 19 on Linux
        // (64-bit).
        while p.cur().is_ascii_digit() {
            let digit = (p.cur() - b'0') as i64;
            if num > LONG_MAX / 10 {
                return None;
            }
            num *= 10;
            if num > LONG_MAX - digit {
                return None;
            }
            num += digit;
            has_digits = true;
            p.i += 1;
        }
        if p.cur() == b'.' {
            let mut mult = 1.0;
            p.i += 1;
            has_frac = true;
            while p.cur().is_ascii_digit() {
                mult /= 10.0;
                sec_frac += (p.cur() - b'0') as f64 * mult;
                has_digits = true;
                p.i += 1;
            }
        }
        loop {
            if p.cur() == desig[seq] {
                break;
            }
            seq += 1;
            if seq == 3 || seq == desig.len() {
                return None;
            }
        }
        p.i += 1;
        if !has_digits || (has_frac && seq != 5) {
            return None;
        }
        // date.c:1030-1075: every accumulation is guarded by the platform's
        // `LONG_MAX`.
        match seq {
            0 => {
                if num > LONG_MAX / 12 {
                    return None;
                }
                dur.mon = num * 12;
            }
            1 => {
                if dur.mon > LONG_MAX - num {
                    return None;
                }
                dur.mon += num;
            }
            2 => dur.day = num,
            3 => {
                let days = num / HOURS_PER_DAY;
                if dur.day > LONG_MAX - days {
                    return None;
                }
                dur.day += days;
                secs = (num % HOURS_PER_DAY) * SECS_PER_HOUR;
            }
            4 => {
                let days = num / MINS_PER_DAY;
                if dur.day > LONG_MAX - days {
                    return None;
                }
                dur.day += days;
                secs += (num % MINS_PER_DAY) * SECS_PER_MIN;
            }
            5 => {
                let days = num / SECS_PER_DAY;
                if dur.day > LONG_MAX - days {
                    return None;
                }
                dur.day += days;
                secs += num % SECS_PER_DAY;
            }
            _ => unreachable!(),
        }
        seq += 1;
    }

    let days = secs / SECS_PER_DAY;
    if dur.day > LONG_MAX - days {
        return None;
    }
    dur.day += days;
    dur.sec = (secs % SECS_PER_DAY) as f64 + sec_frac;

    if isneg {
        dur.mon = -dur.mon;
        dur.day = -dur.day;
        if dur.sec != 0.0 {
            dur.sec = SECS_PER_DAY as f64 - dur.sec;
            dur.day -= 1;
        }
    }
    Some(dur)
}

// ----------------------------------------------------------------------
// date.c:245-1412 — the formatters. The C writes into a 100-byte buffer with
// `*cur < end` guards; our `String` grows, and no corpus date reaches 99 chars,
// so the guards are dropped (output is identical).
// ----------------------------------------------------------------------

/// `exsltFormatGYear` (date.c:245-271): a `-` for `yr <= 0`, then the year's
/// digits (continuous, no year 0) padded to 4.
fn format_gyear(out: &mut String, yr: i64) {
    if yr <= 0 {
        out.push('-');
    }
    let mut year = if yr <= 0 { -yr + 1 } else { yr };
    let mut tmp: Vec<u8> = Vec::new();
    while year > 0 && tmp.len() < 99 {
        tmp.push(b'0' + (year % 10) as u8);
        year /= 10;
    }
    while tmp.len() < 4 {
        tmp.push(b'0');
    }
    for &c in tmp.iter().rev() {
        out.push(c as char);
    }
}

/// `exsltFormat2Digits` (date.c:308-315).
fn format_2_digits(out: &mut String, num: u8) {
    out.push((b'0' + (num / 10) % 10) as char);
    out.push((b'0' + num % 10) as char);
}

/// `exsltFormatYearMonthDay` (date.c:414-424): `CCYY-MM-DD`.
fn format_year_month_day(out: &mut String, dt: &DateVal) {
    format_gyear(out, dt.year);
    out.push('-');
    format_2_digits(out, dt.mon);
    out.push('-');
    format_2_digits(out, dt.day);
}

/// `exsltFormatTimeZone` (date.c:568-584): `Z` for offset 0, else `±HH:MM`.
fn format_time_zone(out: &mut String, tzo: i32) {
    if tzo == 0 {
        out.push('Z');
    } else {
        let a = (tzo.unsigned_abs()) as i64;
        out.push(if tzo < 0 { '-' } else { '+' });
        format_2_digits(out, (a / 60) as u8);
        out.push(':');
        format_2_digits(out, (a % 60) as u8);
    }
}

/// `exsltFormatTwoDigits` (date.c:1256-1263): 2 digits, or NOTHING when the
/// value is outside `0..100`.
fn format_two_digits(out: &mut String, num: i64) {
    if !(0..100).contains(&num) {
        return;
    }
    out.push((b'0' + (num / 10) as u8) as char);
    out.push((b'0' + (num % 10) as u8) as char);
}

/// `exsltFormatNanoseconds` (date.c:1129-1144): `.ddddddddd` for `nsecs > 0`.
fn format_nanoseconds(out: &mut String, mut nsecs: i64) {
    if nsecs > 0 {
        out.push('.');
        let mut p10 = 100_000_000i64;
        while nsecs > 0 {
            let digit = nsecs / p10;
            out.push((b'0' + digit as u8) as char);
            nsecs -= digit * p10;
            p10 /= 10;
        }
    }
}

/// `exsltFormatTime` (date.c:1266-1289): `HH:MM:SS[.nnnnnnnnn]`.
fn format_time(out: &mut String, dt: &DateVal) {
    format_two_digits(out, dt.hour as i64);
    out.push(':');
    format_two_digits(out, dt.min as i64);
    out.push(':');
    let tmp = dt.sec.floor();
    let int_secs = tmp as i64;
    let mut nsecs = ((dt.sec - tmp) * 1_000_000_000.0 + 0.5).floor() as i64;
    if nsecs > 999_999_999 {
        nsecs = 999_999_999;
    }
    format_two_digits(out, int_secs);
    format_nanoseconds(out, nsecs);
}

/// `exsltDateFormatDateTime` (date.c:1299-1315).
fn format_datetime(dt: &DateVal) -> Option<String> {
    if !valid_datetime(dt) {
        return None;
    }
    let mut out = String::new();
    format_year_month_day(&mut out, dt);
    out.push('T');
    format_time(&mut out, dt);
    format_time_zone(&mut out, dt.tzo);
    Some(out)
}

/// `exsltDateFormatDate` (date.c:1325-1340).
fn format_date(dt: &DateVal) -> Option<String> {
    if !valid_datetime(dt) {
        return None;
    }
    let mut out = String::new();
    format_year_month_day(&mut out, dt);
    if dt.tz_flag || dt.tzo != 0 {
        format_time_zone(&mut out, dt.tzo);
    }
    Some(out)
}

/// `exsltDateFormatTime` (date.c:1350-1365).
fn format_time_only(dt: &DateVal) -> Option<String> {
    if !valid_time(dt) {
        return None;
    }
    let mut out = String::new();
    format_time(&mut out, dt);
    if dt.tz_flag || dt.tzo != 0 {
        format_time_zone(&mut out, dt.tzo);
    }
    Some(out)
}

/// `exsltDateFormat` (date.c:1377-1412) — the generic formatter used by `add`.
pub fn format(dt: &DateVal) -> Option<String> {
    match dt.typ {
        XS_DATETIME => format_datetime(dt),
        XS_DATE => format_date(dt),
        XS_TIME => format_time_only(dt),
        _ => {
            if dt.typ & XS_GYEAR != 0 {
                let mut out = String::new();
                format_gyear(&mut out, dt.year);
                if dt.typ == XS_GYEARMONTH {
                    out.push('-');
                    format_2_digits(&mut out, dt.mon);
                }
                if dt.tz_flag || dt.tzo != 0 {
                    format_time_zone(&mut out, dt.tzo);
                }
                Some(out)
            } else {
                None
            }
        }
    }
}

/// `exsltDateFormatDuration` (date.c:1154-1253). Used; landed here
/// because `duration`-family formatting is shared.
pub fn format_duration(dur: &DurVal) -> Option<String> {
    if dur.sec == 0.0 && dur.day == 0 && dur.mon == 0 {
        return Some("P0D".to_string());
    }
    let mut secs = dur.sec;
    let mut days = dur.day;
    let mut months = dur.mon;
    let mut out = String::new();
    if days < 0 {
        if secs != 0.0 {
            secs = SECS_PER_DAY as f64 - secs;
            days += 1;
        }
        days = -days;
        out.push('-');
    }
    if months < 0 {
        months = -months;
        out.push('-');
    }
    out.push('P');
    if months >= 12 {
        let years = months / 12;
        months -= years * 12;
        format_long(&mut out, years);
        out.push('Y');
    }
    if months != 0 {
        format_long(&mut out, months);
        out.push('M');
    }
    if days != 0 {
        format_long(&mut out, days);
        out.push('D');
    }
    let tmp = secs.floor();
    let mut int_secs = tmp as i64;
    let mut nsecs = ((secs - tmp) * 1_000_000_000.0 + 0.5).floor() as i64;
    if nsecs >= 1_000_000_000 {
        nsecs -= 1_000_000_000;
        int_secs += 1;
    }
    if int_secs > 0 || nsecs > 0 {
        out.push('T');
        if int_secs >= SECS_PER_HOUR {
            let hours = int_secs / SECS_PER_HOUR;
            int_secs -= hours * SECS_PER_HOUR;
            format_long(&mut out, hours);
            out.push('H');
        }
        if int_secs >= SECS_PER_MIN {
            let mins = int_secs / SECS_PER_MIN;
            int_secs -= mins * SECS_PER_MIN;
            format_long(&mut out, mins);
            out.push('M');
        }
        if int_secs > 0 || nsecs > 0 {
            format_long(&mut out, int_secs);
            format_nanoseconds(&mut out, nsecs);
            out.push('S');
        }
    }
    Some(out)
}

/// `exsltFormatLong` (date.c:1110-1126).
fn format_long(out: &mut String, mut num: i64) {
    let mut buf: Vec<u8> = Vec::new();
    for _ in 0..20 {
        buf.push(b'0' + (num % 10) as u8);
        num /= 10;
        if num == 0 {
            break;
        }
    }
    for &c in buf.iter().rev() {
        out.push(c as char);
    }
}

// ----------------------------------------------------------------------
// date.c:678-789 — the current-time fallback.
// ----------------------------------------------------------------------

/// Civil date from a Unix timestamp (UTC). Howard Hinnant's `days_from_civil`
/// inverse; used by [`date_current`].
fn unix_to_civil(secs: i64) -> (i64, u8, u8, u8, u8, u8) {
    let days = secs.div_euclid(SECS_PER_DAY);
    let rem = secs.rem_euclid(SECS_PER_DAY);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (
        year,
        m as u8,
        d as u8,
        (rem / SECS_PER_HOUR) as u8,
        ((rem % SECS_PER_HOUR) / SECS_PER_MIN) as u8,
        (rem % SECS_PER_MIN) as u8,
    )
}

/// libxslt's `strtol(source_date_epoch, NULL, 10)` (date.c:702) — how the C reads
/// `SOURCE_DATE_EPOCH`. It skips leading whitespace, takes AT MOST one sign and
/// then STOPS at the first character that is not a digit, so "123abc" → 123,
/// "1e3" → 1, "0x10" → 0, "abc" → 0 and "" → 0 (no digit at all is 0, NOT an
/// error). Only an overflow sets errno (ERANGE), and date.c:703 then abandons the
/// override and uses the system clock.
///
/// The honoured range is the platform's `long`: `i32::MIN..=i32::MAX` on
/// Windows (PROBED: 2147483647 is honoured, 2147483648 and 4294967296 fall
/// back to the clock), the whole i64 range on Linux (LP64 `strtol`) — whose
/// negative end is asymmetric: "-9223372036854775808" IS LONG_MIN (errno 0),
/// not ERANGE. Anything past the range is ERANGE → `None`.
///
/// `None` = the C's `errno != 0` (ERANGE).
fn source_epoch_strtol(raw: &[u8]) -> Option<i64> {
    let mut i = 0;
    // `isspace` in the C locale: ' ', \t, \n, \v, \f, \r.
    while i < raw.len() && (raw[i] == b' ' || (0x09..=0x0d).contains(&raw[i])) {
        i += 1;
    }
    let mut negative = false;
    if i < raw.len() && (raw[i] == b'+' || raw[i] == b'-') {
        negative = raw[i] == b'-';
        i += 1;
    }
    // Accumulate in i128: the magnitude can reach 2^63 (the "-" + LONG_MIN
    // digits) without overflowing, and a digit string longer than that
    // overflows i128 too — where C is also ERANGE, so both roads answer
    // None.
    let mut acc: i128 = 0;
    let mut digits = 0;
    while i < raw.len() && raw[i].is_ascii_digit() {
        digits += 1;
        acc = acc.checked_mul(10)?.checked_add((raw[i] - b'0') as i128)?;
        i += 1;
    }
    if digits == 0 {
        return Some(0);
    }
    let value = if negative { -acc } else { acc };
    if value < LONG_MIN as i128 || value > LONG_MAX as i128 {
        return None;
    }
    Some(value as i64)
}

/// `exsltDateCurrent` (date.c:678-789): the local time and how far it is from UTC. With `SOURCE_DATE_EPOCH` it is that
/// time in UTC.
pub fn date_current() -> DateVal {
    // date.c:699-703: the variable is read with `strtol`, so a MALFORMED value
    // ("123abc", "abc", "") still yields a number and only ERANGE falls back.
    let fixed = std::env::var_os("SOURCE_DATE_EPOCH")
        .and_then(|v| source_epoch_strtol(v.to_string_lossy().as_bytes()));
    let (secs, offset) = fixed.map_or_else(
        || {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
            let secs = now.map_or(0, |now| now.as_secs() as i64);
            (secs, crate::local_time::offset(secs))
        },
        |secs| (secs, 0),
    );
    let (year, mon, day, hour, min, sec) = unix_to_civil(secs + offset);
    DateVal {
        typ: XS_DATETIME,
        year,
        mon,
        day,
        hour,
        min,
        sec: sec as f64,
        tz_flag: false,
        tzo: (offset / 60) as _,
    }
}

// ----------------------------------------------------------------------
// The 19 "extract/format" functions (date.c:1835-2702 + wrappers :3144-3753).
// Each takes the popped argument (`None` = no argument → current time) and
// answers a [`DateResult`]; the arity/string-pop lives in extensions.rs.
// ----------------------------------------------------------------------

/// What an XPath date function returns.
#[derive(Debug, Clone, PartialEq)]
pub enum DateResult {
    /// `xmlXPathReturnNumber`.
    Num(f64),
    /// `xmlXPathReturnString` / `xmlXPathReturnEmptyString`.
    Str(String),
    /// `xmlXPathNewBoolean` (leap-year).
    Bool(bool),
}

/// Parse the argument or fall back to the current time. `None` when the string
/// does not parse (the C's `exsltDateParse` → NULL).
fn parse_arg(arg: Option<&str>) -> Option<DateVal> {
    match arg {
        None => Some(date_current()),
        Some(s) => parse_date(s),
    }
}

/// `exsltDateYear` (date.c:1954-1982): year, adjusted for the missing year 0.
pub fn year(arg: Option<&str>) -> DateResult {
    let dt = match parse_arg(arg) {
        Some(d) => d,
        None => return DateResult::Num(f64::NAN),
    };
    if dt.typ != XS_DATETIME && dt.typ != XS_DATE && dt.typ != XS_GYEARMONTH && dt.typ != XS_GYEAR {
        return DateResult::Num(f64::NAN);
    }
    let mut y = dt.year;
    if y <= 0 {
        y -= 1;
    }
    DateResult::Num(y as f64)
}

/// `exsltDateLeapYear` (date.c:2004-2031): a BOOLEAN for a valid year-bearing
/// date, NAN otherwise.
pub fn leap_year(arg: Option<&str>) -> DateResult {
    let dt = match parse_arg(arg) {
        Some(d) => d,
        None => return DateResult::Num(f64::NAN),
    };
    if dt.typ != XS_DATETIME && dt.typ != XS_DATE && dt.typ != XS_GYEARMONTH && dt.typ != XS_GYEAR {
        return DateResult::Num(f64::NAN);
    }
    DateResult::Bool(is_leap(dt.year))
}

/// `exsltDateMonthInYear` (date.c:2054-2080).
pub fn month_in_year(arg: Option<&str>) -> DateResult {
    let dt = match parse_arg(arg) {
        Some(d) => d,
        None => return DateResult::Num(f64::NAN),
    };
    if dt.typ != XS_DATETIME
        && dt.typ != XS_DATE
        && dt.typ != XS_GYEARMONTH
        && dt.typ != XS_GMONTH
        && dt.typ != XS_GMONTHDAY
    {
        return DateResult::Num(f64::NAN);
    }
    DateResult::Num(dt.mon as f64)
}

const MONTH_NAMES: [&str; 13] = [
    "",
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const MONTH_ABBREVIATIONS: [&str; 13] = [
    "", "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const DAY_NAMES: [&str; 8] = [
    "",
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const DAY_ABBREVIATIONS: [&str; 8] = ["", "Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/// `exsltDateMonthName` (date.c:2105-2129) via `exsltDateMonthInYear`.
pub fn month_name(arg: Option<&str>) -> DateResult {
    name_from(month_in_year(arg), &MONTH_NAMES)
}

/// `exsltDateMonthAbbreviation` (date.c:2154-2178).
pub fn month_abbreviation(arg: Option<&str>) -> DateResult {
    name_from(month_in_year(arg), &MONTH_ABBREVIATIONS)
}

/// The shared `index = (int)month` mapping (date.c:2126-2128): NAN or out of
/// `1..=12` → index 0 → the empty string.
fn name_from(res: DateResult, names: &[&str]) -> DateResult {
    let month = match res {
        DateResult::Num(n) => n,
        _ => f64::NAN,
    };
    let index = if (1.0..=12.0).contains(&month) {
        month as usize
    } else {
        0
    };
    DateResult::Str(names[index].to_string())
}

/// `DAY_IN_YEAR` (date.c:165-168).
fn day_in_year(day: u8, mon: u8, year: i64) -> i64 {
    let base = if is_leap(year) {
        DAY_IN_LEAP_YEAR_BY_MONTH[(mon - 1) as usize]
    } else {
        DAY_IN_YEAR_BY_MONTH[(mon - 1) as usize]
    };
    base + day as i64
}

/// `_exsltDateDayInWeek` (date.c:1504-1518): 0 = Sunday.
fn day_in_week(yday: i64, yr: i64) -> i64 {
    if yr <= 0 {
        let mut ret = (yr % 7 - 2 + (yr / 4 - yr / 100 + yr / 400) + yday) % 7;
        if ret < 0 {
            ret += 7;
        }
        ret
    } else {
        (yr % 7 - 1 + ((yr - 1) / 4 - (yr - 1) / 100 + (yr - 1) / 400) + yday) % 7
    }
}

/// `exsltDateWeekInYear` (date.c:2201-2244): ISO 8601 week number.
pub fn week_in_year(arg: Option<&str>) -> DateResult {
    let dt = match parse_arg(arg) {
        Some(d) => d,
        None => return DateResult::Num(f64::NAN),
    };
    if dt.typ != XS_DATETIME && dt.typ != XS_DATE {
        return DateResult::Num(f64::NAN);
    }
    let mut diy = day_in_year(dt.day, dt.mon, dt.year);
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
    let ret = (diy - 1) / 7 + 1;
    DateResult::Num(ret as f64)
}

/// `exsltDateWeekInMonth` (date.c:2267-2299).
pub fn week_in_month(arg: Option<&str>) -> DateResult {
    let dt = match parse_arg(arg) {
        Some(d) => d,
        None => return DateResult::Num(f64::NAN),
    };
    if dt.typ != XS_DATETIME && dt.typ != XS_DATE {
        return DateResult::Num(f64::NAN);
    }
    let fdiy = day_in_year(1, dt.mon, dt.year);
    let fdiw = (day_in_week(fdiy, dt.year) + 6) % 7;
    let ret = (dt.day as i64 + fdiw - 1) / 7 + 1;
    DateResult::Num(ret as f64)
}

/// `exsltDateDayInYear` (date.c:2319-2344).
pub fn day_in_year_fn(arg: Option<&str>) -> DateResult {
    let dt = match parse_arg(arg) {
        Some(d) => d,
        None => return DateResult::Num(f64::NAN),
    };
    if dt.typ != XS_DATETIME && dt.typ != XS_DATE {
        return DateResult::Num(f64::NAN);
    }
    DateResult::Num(day_in_year(dt.day, dt.mon, dt.year) as f64)
}

/// `exsltDateDayInMonth` (date.c:2366-2391).
pub fn day_in_month(arg: Option<&str>) -> DateResult {
    let dt = match parse_arg(arg) {
        Some(d) => d,
        None => return DateResult::Num(f64::NAN),
    };
    if dt.typ != XS_DATETIME && dt.typ != XS_DATE && dt.typ != XS_GMONTHDAY && dt.typ != XS_GDAY {
        return DateResult::Num(f64::NAN);
    }
    DateResult::Num(dt.day as f64)
}

/// `exsltDateDayOfWeekInMonth` (date.c:2412-2437).
pub fn day_of_week_in_month(arg: Option<&str>) -> DateResult {
    let dt = match parse_arg(arg) {
        Some(d) => d,
        None => return DateResult::Num(f64::NAN),
    };
    if dt.typ != XS_DATETIME && dt.typ != XS_DATE {
        return DateResult::Num(f64::NAN);
    }
    DateResult::Num(((dt.day as i64 - 1) / 7 + 1) as f64)
}

/// `exsltDateDayInWeek` (date.c:2459-2486): 1 = Sunday … 7 = Saturday.
pub fn day_in_week_fn(arg: Option<&str>) -> DateResult {
    let dt = match parse_arg(arg) {
        Some(d) => d,
        None => return DateResult::Num(f64::NAN),
    };
    if dt.typ != XS_DATETIME && dt.typ != XS_DATE {
        return DateResult::Num(f64::NAN);
    }
    let diy = day_in_year(dt.day, dt.mon, dt.year);
    DateResult::Num((day_in_week(diy, dt.year) + 1) as f64)
}

/// `exsltDateDayName` (date.c:2508-2527) via `exsltDateDayInWeek`.
pub fn day_name(arg: Option<&str>) -> DateResult {
    day_name_from(day_in_week_fn(arg), &DAY_NAMES)
}

/// `exsltDateDayAbbreviation` (date.c:2549-2568).
pub fn day_abbreviation(arg: Option<&str>) -> DateResult {
    day_name_from(day_in_week_fn(arg), &DAY_ABBREVIATIONS)
}

/// The shared `index = (int)day` mapping (date.c:2524-2526): NAN or out of
/// `1..=7` → index 0 → the empty string.
fn day_name_from(res: DateResult, names: &[&str]) -> DateResult {
    let day = match res {
        DateResult::Num(n) => n,
        _ => f64::NAN,
    };
    let index = if (1.0..=7.0).contains(&day) {
        day as usize
    } else {
        0
    };
    DateResult::Str(names[index].to_string())
}

/// `exsltDateHourInDay` (date.c:2588-2612).
pub fn hour_in_day(arg: Option<&str>) -> DateResult {
    time_field(arg, |dt| dt.hour as f64)
}

/// `exsltDateMinuteInHour` (date.c:2632-2656).
pub fn minute_in_hour(arg: Option<&str>) -> DateResult {
    time_field(arg, |dt| dt.min as f64)
}

/// `exsltDateSecondInMinute` (date.c:2678-2702).
pub fn second_in_minute(arg: Option<&str>) -> DateResult {
    time_field(arg, |dt| dt.sec)
}

/// The shared `xs:dateTime`/`xs:time` type check + field extraction.
fn time_field(arg: Option<&str>, f: impl Fn(&DateVal) -> f64) -> DateResult {
    let dt = match parse_arg(arg) {
        Some(d) => d,
        None => return DateResult::Num(f64::NAN),
    };
    if dt.typ != XS_DATETIME && dt.typ != XS_TIME {
        return DateResult::Num(f64::NAN);
    }
    DateResult::Num(f(&dt))
}

/// `exsltDateDate` (date.c:1866-1890) via `exsltDateDateFunction` (:3168-3198).
pub fn date(arg: Option<&str>) -> DateResult {
    let dt = match parse_arg(arg) {
        Some(d) => d,
        None => return DateResult::Str(String::new()),
    };
    if dt.typ != XS_DATETIME && dt.typ != XS_DATE {
        return DateResult::Str(String::new());
    }
    match format_date(&dt) {
        Some(s) => DateResult::Str(s),
        None => DateResult::Str(String::new()),
    }
}

/// `exsltDateTime` (date.c:1908-1932) via `exsltDateTimeFunction` (:3207-3237).
pub fn time(arg: Option<&str>) -> DateResult {
    let dt = match parse_arg(arg) {
        Some(d) => d,
        None => return DateResult::Str(String::new()),
    };
    if dt.typ != XS_DATETIME && dt.typ != XS_TIME {
        return DateResult::Str(String::new());
    }
    match format_time_only(&dt) {
        Some(s) => DateResult::Str(s),
        None => DateResult::Str(String::new()),
    }
}

/// `exsltDateDateTime` (date.c:1835-1848) via `exsltDateDateTimeFunction`
/// (:3144-3159): the current date/time, always 0 arguments.
pub fn date_time() -> DateResult {
    let dt = date_current();
    match format_datetime(&dt) {
        Some(s) => DateResult::Str(s),
        None => DateResult::Str(String::new()),
    }
}

// ----------------------------------------------------------------------
// The arithmetic helpers + the 6 arithmetic functions.
// ----------------------------------------------------------------------

/// `DAYS_PER_EPOCH` / `YEARS_PER_EPOCH` (date.c:157-158): a 400-year Gregorian
/// epoch. Used by `_exsltDateAdd` to fold whole epochs into the year carry.
const DAYS_PER_EPOCH: i64 = 400 * 365 + 100 - 4 + 1; // 146097
const YEARS_PER_EPOCH: i64 = 400;

/// `_exsltDateCastYMToDays` (date.c:1426-1442): the total number of days from
/// year 1 to `dt`'s (year, month) start. Negative years are shifted (the C's
/// `year <= 0` branch uses `year - 1` and subtracts 1). Plain i64 arithmetic:
/// the C has no guard here, but its only caller bounds the year by
/// `LONG_MAX / 731` (date.c:1716), so `year * 365` stays inside the
/// platform's `long` (2937734 on Windows, 12617472006641280 on Linux).
fn cast_ym_to_days(dt: &DateVal) -> i64 {
    if dt.year <= 0 {
        ((dt.year - 1) * 365)
            + ((dt.year / 4) - (dt.year / 100) + (dt.year / 400))
            + day_in_year(0, dt.mon, dt.year)
            - 1
    } else {
        ((dt.year - 1) * 365)
            + (((dt.year - 1) / 4) - ((dt.year - 1) / 100) + ((dt.year - 1) / 400))
            + day_in_year(0, dt.mon, dt.year)
    }
}

/// `TIME_TO_NUMBER` (date.c:1452-1454): the seconds in `dt`'s time portion.
fn time_to_number(dt: &DateVal) -> f64 {
    ((dt.hour as i64 * SECS_PER_HOUR) + (dt.min as i64 * SECS_PER_MIN)) as f64 + dt.sec
}

/// `_exsltDateTruncateDate` (date.c:1466-1489): zero the fields `type` does not
/// keep (bitmask test, same constants as the C), then set the type.
fn truncate_date(dt: &mut DateVal, typ: u8) {
    if (typ & XS_TIME) != XS_TIME {
        dt.hour = 0;
        dt.min = 0;
        dt.sec = 0.0;
    }
    if (typ & XS_GDAY) != XS_GDAY {
        dt.day = 1;
    }
    if (typ & XS_GMONTH) != XS_GMONTH {
        dt.mon = 1;
    }
    if (typ & XS_GYEAR) != XS_GYEAR {
        dt.year = 0;
    }
    dt.typ = typ;
}

/// `_exsltDateAdd` (date.c:1531-1662): `dt + dur`, returning the new date/time
/// (or `None` where the C returns NULL — the year leaves the platform's
/// `YEAR_MIN..=YEAR_MAX`, see the guards below). `dt` must be
/// XS_GYEAR..XS_DATETIME (the caller checks).
fn date_add(dt: &DateVal, dur: &DurVal) -> Option<DateVal> {
    let mut ret = create_date(dt.typ);

    // month (date.c:1550-1560)
    let mut temp = dt.mon as i64 + dur.mon % 12;
    let mut carry = dur.mon / 12;
    if temp < 1 {
        temp += 12;
        carry -= 1;
    } else if temp > 12 {
        temp -= 12;
        carry += 1;
    }
    ret.mon = temp as u8;

    // year (date.c:1568-1575) — fold whole epochs in, then the overflow guard
    // against the platform's `YEAR_MAX`/`YEAR_MIN` (32-bit on Windows,
    // 64-bit on Linux).
    carry += (dur.day / DAYS_PER_EPOCH) * YEARS_PER_EPOCH;
    if (carry > 0 && dt.year > YEAR_MAX - carry) || (carry < 0 && dt.year < YEAR_MIN - carry) {
        return None;
    }
    ret.year = dt.year + carry;

    // time zone (date.c:1578-1579)
    ret.tzo = dt.tzo;
    ret.tz_flag = dt.tz_flag;

    // seconds (date.c:1582-1584). `sum` is always >= 0 (dt.sec in [0,60),
    // dur.sec in [0,86400)), so the truncated remainder and the Euclidean one
    // agree; `sum - trunc(sum/60)*60` is exact fmod for this range.
    let sum = dt.sec + dur.sec;
    let sec_carry = (sum / 60.0) as i64;
    ret.sec = sum - sec_carry as f64 * 60.0;

    // minute (date.c:1587-1593)
    temp = dt.min as i64 + sec_carry % 60;
    carry = sec_carry / 60;
    if temp >= 60 {
        temp -= 60;
        carry += 1;
    }
    ret.min = temp as u8;

    // hours (date.c:1596-1602)
    temp = dt.hour as i64 + carry % 24;
    carry /= 24;
    if temp >= 24 {
        temp -= 24;
        carry += 1;
    }
    ret.hour = temp as u8;

    // days (date.c:1605-1645): clamp dt.day into the target month, add the
    // duration's days + the hour carry, then normalise month by month.
    let max0 = max_day_in_month(ret.year, ret.mon);
    let dt_day = dt.day as i64;
    let mut temp = if dt_day > max0 {
        max0
    } else if dt_day < 1 {
        1
    } else {
        dt_day
    };
    temp += dur.day % DAYS_PER_EPOCH + carry;
    loop {
        if temp < 1 {
            if ret.mon > 1 {
                ret.mon -= 1;
            } else {
                // date.c:1620 — the year seam is the C's `YEAR_MIN` check.
                if ret.year == YEAR_MIN {
                    return None;
                }
                ret.mon = 12;
                ret.year -= 1;
            }
            temp += max_day_in_month(ret.year, ret.mon);
        } else if temp > max_day_in_month(ret.year, ret.mon) {
            temp -= max_day_in_month(ret.year, ret.mon);
            if ret.mon < 12 {
                ret.mon += 1;
            } else {
                // date.c:1634 — the year seam is the C's `YEAR_MAX` check.
                if ret.year == YEAR_MAX {
                    return None;
                }
                ret.mon = 1;
                ret.year += 1;
            }
        } else {
            break;
        }
    }
    ret.day = temp as u8;

    // adjust the type to the date values (date.c:1650-1659)
    if ret.typ != XS_DATETIME {
        if ret.hour != 0 || ret.min != 0 || ret.sec != 0.0 {
            ret.typ = XS_DATETIME;
        } else if ret.typ != XS_DATE {
            if ret.day != 1 {
                ret.typ = XS_DATE;
            } else if ret.typ != XS_GYEARMONTH && ret.mon != 1 {
                ret.typ = XS_GYEARMONTH;
            }
        }
    }

    Some(ret)
}

/// `_exsltDateDifference` (date.c:1677-1734): `y - x` as a duration. `flag`
/// forces the day-based computation even for xs:gYear / xs:gYearMonth. The
/// operand with the most specific type is truncated to the least specific one.
/// `None` mirrors the C's NULL: a bad type, or a year past the platform's
/// `LONG_MAX / 24` (months) / `LONG_MAX / 731` (days).
fn date_difference(x: &DateVal, y: &DateVal, flag: bool) -> Option<DurVal> {
    if x.typ < XS_GYEAR || x.typ > XS_DATETIME || y.typ < XS_GYEAR || y.typ > XS_DATETIME {
        return None;
    }
    let mut x = x.clone();
    let mut y = y.clone();
    if x.typ != y.typ {
        if x.typ < y.typ {
            truncate_date(&mut y, x.typ);
        } else {
            truncate_date(&mut x, y.typ);
        }
    }

    let mut ret = create_duration();
    if (x.typ == XS_GYEAR || x.typ == XS_GYEARMONTH) && !flag {
        // month difference (date.c:1706-1712). `LONG_MAX / 24` / `LONG_MIN / 24`
        // (C truncates toward zero) bound the years so `(y-x)*12` stays inside
        // the platform's `long` — 89478485 on Windows (32-bit),
        // 384307168202282325 on Linux (64-bit).
        if x.year >= LONG_MAX / 24
            || x.year <= LONG_MIN / 24
            || y.year >= LONG_MAX / 24
            || y.year <= LONG_MIN / 24
        {
            return None;
        }
        ret.mon = (y.year - x.year) * 12 + (y.mon as i64 - x.mon as i64);
    } else {
        // day/second difference (date.c:1716-1730). `LONG_MAX / 731` /
        // `LONG_MIN / 731` — the bound that keeps `_exsltDateCastYMToDays`
        // (year * 365) inside the platform's `long`: 2937734 on Windows
        // (32-bit), 12617472006641280 on Linux (64-bit).
        if x.year > LONG_MAX / 731
            || x.year < LONG_MIN / 731
            || y.year > LONG_MAX / 731
            || y.year < LONG_MIN / 731
        {
            return None;
        }
        ret.sec = time_to_number(&y) - time_to_number(&x);
        ret.sec += (x.tzo - y.tzo) as f64 * SECS_PER_MIN as f64;
        let carry = (ret.sec / SECS_PER_DAY as f64).floor() as i64;
        ret.sec -= carry as f64 * SECS_PER_DAY as f64;
        ret.day = cast_ym_to_days(&y) - cast_ym_to_days(&x);
        ret.day += y.day as i64 - x.day as i64;
        ret.day += carry;
    }
    Some(ret)
}

/// `_exsltDateAddDurCalc` (date.c:1748-1791): `ret = x + y`, catering for
/// negative values; `false` where the C returns 0 (the month/day sum leaves the
/// platform's `long`, or an indeterminate mix of signs).
fn add_dur_calc(ret: &mut DurVal, x: &DurVal, y: &DurVal) -> bool {
    // date.c:1752-1763: the month/day guards are the platform's
    // `LONG_MAX`/`LONG_MIN` — note the C's asymmetric `<`/`<=` arms.
    if (x.mon > 0 && y.mon > LONG_MAX - x.mon) || (x.mon < 0 && y.mon <= LONG_MIN - x.mon) {
        return false;
    }
    ret.mon = x.mon + y.mon;
    if (x.day > 0 && y.day > LONG_MAX - x.day) || (x.day < 0 && y.day <= LONG_MIN - x.day) {
        return false;
    }
    ret.day = x.day + y.day;
    ret.sec = x.sec + y.sec;
    if ret.sec >= SECS_PER_DAY as f64 {
        // date.c:1770 — a second carry that would push the day past `LONG_MAX`.
        if ret.day == LONG_MAX {
            return false;
        }
        ret.sec -= SECS_PER_DAY as f64;
        ret.day += 1;
    }
    // indeterminate? (date.c:1782-1789)
    if ret.day >= 0 {
        if ((ret.day > 0) || (ret.sec > 0.0)) && ret.mon < 0 {
            return false;
        }
    } else if ret.mon > 0 {
        return false;
    }
    true
}

/// `_exsltDateAddDuration` (date.c:1803-1819).
fn add_duration_vals(x: &DurVal, y: &DurVal) -> Option<DurVal> {
    let mut ret = create_duration();
    if add_dur_calc(&mut ret, x, y) {
        Some(ret)
    } else {
        None
    }
}

/// Whether a date or time says its time zone: `Z` or `+hh:mm`. libexslt adds a `Z` to every
/// result with a time (date.c:1312).
pub fn has_zone(date: &str) -> bool {
    let date = date.trim_end().as_bytes();
    date.ends_with(b"Z") || matches!(date, [.., b'+' | b'-', _, _, b':', _, _])
}

/// `exsltDateAdd` (date.c:2729-2764) via `exsltDateAddFunction` (:3615-3642):
/// `date + duration`, formatted. Empty string on any failure.
pub fn add(x: &str, y: &str) -> DateResult {
    let dt = match parse_date(x) {
        Some(d) => d,
        None => return DateResult::Str(String::new()),
    };
    if dt.typ < XS_GYEAR || dt.typ > XS_DATETIME {
        return DateResult::Str(String::new());
    }
    let dur = match parse_duration(y) {
        Some(d) => d,
        None => return DateResult::Str(String::new()),
    };
    let res = match date_add(&dt, &dur) {
        Some(r) => r,
        None => return DateResult::Str(String::new()),
    };
    match format(&res) {
        Some(mut s) => {
            if safexslt_xpath::mode::fixed() && !has_zone(x) && s.ends_with('Z') {
                s.pop();
            }
            DateResult::Str(s)
        }
        None => DateResult::Str(String::new()),
    }
}

/// `exsltDateAddDuration` (date.c:2788-2818) via `exsltDateAddDurationFunction`
/// (:3652-3679): `duration + duration`, formatted. Empty string on failure.
pub fn add_duration(x: &str, y: &str) -> DateResult {
    let xv = match parse_duration(x) {
        Some(d) => d,
        None => return DateResult::Str(String::new()),
    };
    let yv = match parse_duration(y) {
        Some(d) => d,
        None => return DateResult::Str(String::new()),
    };
    let res = match add_duration_vals(&xv, &yv) {
        Some(r) => r,
        None => return DateResult::Str(String::new()),
    };
    match format_duration(&res) {
        Some(s) => DateResult::Str(s),
        None => DateResult::Str(String::new()),
    }
}

/// `exsltDateDifference` (date.c:3039-3077) via `exsltDateDifferenceFunction`
/// (:3689-3716): `y - x` as a duration (flag=0), formatted. Empty on failure.
pub fn difference(x: &str, y: &str) -> DateResult {
    let xv = match parse_date(x) {
        Some(d) => d,
        None => return DateResult::Str(String::new()),
    };
    let yv = match parse_date(y) {
        Some(d) => d,
        None => return DateResult::Str(String::new()),
    };
    if xv.typ < XS_GYEAR || xv.typ > XS_DATETIME || yv.typ < XS_GYEAR || yv.typ > XS_DATETIME {
        return DateResult::Str(String::new());
    }
    let dur = match date_difference(&xv, &yv, false) {
        Some(d) => d,
        None => return DateResult::Str(String::new()),
    };
    match format_duration(&dur) {
        Some(s) => DateResult::Str(s),
        None => DateResult::Str(String::new()),
    }
}

/// `exsltDateSeconds` (date.c:2950-2999) — the raw seconds value. A DURATION
/// argument needs `mon == 0`; a DATE argument is the difference from the epoch
/// `1970-01-01T00:00:00Z` (flag=1). No argument → the current time. NAN on
/// anything else. `seconds`/`duration` both build on this.
pub fn seconds_value(arg: Option<&str>) -> f64 {
    let (dt, dur) = match arg {
        None => (Some(date_current()), None),
        Some(s) => {
            let dt = parse_date(s);
            let dur = if dt.is_none() {
                parse_duration(s)
            } else {
                None
            };
            (dt, dur)
        }
    };
    if let Some(dt) = &dt {
        if dt.typ >= XS_GYEAR {
            let mut y = create_date(XS_DATETIME);
            y.year = 1970;
            y.mon = 1;
            y.day = 1;
            y.tz_flag = true;
            if let Some(diff) = date_difference(&y, dt, true) {
                return diff.day as f64 * SECS_PER_DAY as f64 + diff.sec;
            }
            return f64::NAN;
        }
    }
    if let Some(dur) = &dur {
        if dur.mon == 0 {
            return dur.day as f64 * SECS_PER_DAY as f64 + dur.sec;
        }
    }
    f64::NAN
}

/// `exsltDateSeconds` (date.c:2950-2999) via `exsltDateSecondsFunction`
/// (:3582-3605): a NUMBER.
pub fn seconds(arg: Option<&str>) -> DateResult {
    DateResult::Num(seconds_value(arg))
}

/// `exsltDateDuration` (date.c:3100-3129) via `exsltDateDurationFunction`
/// (:3726-3753): given the seconds (already computed by the caller), format a
/// duration. NAN seconds, or a day count outside the platform's `long` range
/// (date.c:3115; PROBED on Windows: 2147483647 days → the empty string), give
/// the empty string.
pub fn duration(secs: f64) -> DateResult {
    if secs.is_nan() {
        return DateResult::Str(String::new());
    }
    let days = (secs / SECS_PER_DAY as f64).floor();
    if days <= LONG_MIN as f64 || days >= LONG_MAX as f64 {
        return DateResult::Str(String::new());
    }
    let mut dur = create_duration();
    dur.day = days as i64;
    dur.sec = secs - days * SECS_PER_DAY as f64;
    match format_duration(&dur) {
        Some(s) => DateResult::Str(s),
        None => DateResult::Str(String::new()),
    }
}

/// `exsltDateSumFunction` (date.c:2840-2919): add a NODE-SET's string values as
/// durations (each via `date:add-duration` semantics). The caller has already
/// popped the node-set and collected the string values in document order; an
/// empty set is handled by the caller (empty string). Empty string when any
/// value fails to parse or the running sum becomes indeterminate.
pub fn sum(strs: &[String]) -> DateResult {
    let mut total = create_duration();
    for s in strs {
        let x = match parse_duration(s) {
            Some(d) => d,
            None => return DateResult::Str(String::new()),
        };
        // The C calls `_exsltDateAddDurCalc(total, total, x)` — ret and x are
        // the SAME object, reading each field's old value before writing it.
        // Cloning `total` for `x` reproduces that (the fields are independent).
        let prev = total.clone();
        if !add_dur_calc(&mut total, &prev, &x) {
            return DateResult::Str(String::new());
        }
    }
    match format_duration(&total) {
        Some(s) => DateResult::Str(s),
        None => DateResult::Str(String::new()),
    }
}

#[cfg(test)]
mod tests;
