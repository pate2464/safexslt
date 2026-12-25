//! The duration machinery of the EXSLT dates-and-times module — the port of
//! libexslt's `date.c` duration side: the `exsltDateDurVal` mirror, the
//! duration parse and format (`exsltDateParseDuration`,
//! `exsltDateFormatDuration`), the calendar helpers the arithmetic needs
//! (`_exsltDateCastYMToDays`, `_exsltDateTruncateDate`, `TIME_TO_NUMBER`), the
//! date+duration and duration arithmetic (`_exsltDateAdd`,
//! `_exsltDateDifference`, `_exsltDateAddDurCalc`, `_exsltDateAddDuration`), and
//! the six functions that use them — `date:add`, `date:add-duration`,
//! `date:difference`, `date:duration`, `date:seconds`, `date:sum`.
//!
//! [`crate::date`] holds the date value, the date parse and the nineteen
//! non-duration functions; this sibling exists because `date.rs` is at the
//! 2,000-line ceiling. The duration value never leaves the crate, so its layout
//! is unobservable: plain Rust fields, not the C's `long`/`double` block.
//!
//! WHAT IS IMPORTED AND WHY: the same libxml2 data/value helpers the date module
//! uses (`xmlXPathPopString`, `xmlFree`, `xmlXPathCastStringToNumber`,
//! `xmlXPathCastNodeToString`, `xmlXPathPopNodeSet`, `xmlXPathFreeNodeSet`,
//! `xmlFreeNodeList`) — none of the banned XPath-eval / parse / serialize roads.
//! The formatters (`fmt_long`, `fmt_nanoseconds`, `format_any`) live in
//! [`crate::date_fmt`]; the value, the date parse and the callback helpers in
//! [`crate::date`].
//!
//! The imports link through raw-dylib against `libxslt.dll`/`libxml2.dll` on
//! Windows and through `-lxslt`/`-lxml2` elsewhere, like the rest of the crate.

use core::ffi::{CStr, c_char, c_int, c_long, c_void};

use crate::date::{
    DAYS_PER_EPOCH, ExsltDateVal, HOURS_PER_DAY, MINS_PER_DAY, SECS_PER_DAY, SECS_PER_HOUR,
    SECS_PER_MIN, XS_DATE, XS_DATETIME, XS_GDAY, XS_GMONTH, XS_GYEAR, XS_GYEARMONTH, XS_TIME,
    YEAR_MAX, YEAR_MIN, YEARS_PER_EPOCH, arity_error, check_error, create_date, current_date,
    day_in_year, max_day_in_month, parse_input, pop_arg, return_empty_string, return_number,
    return_string, xmlFree, xmlXPathPopString,
};
use crate::date_fmt::{dup, fmt_long, fmt_nanoseconds, format_any};
use crate::layout::{XmlNodeSet, XmlXPathParserContext};

// ---------------------------------------------------------------------------
// The libxml2 imports this module adds (the host's libxml2 — the data-exchange
// surface). The names the gate allows: `xml*`, and none of the banned XPath-eval
// / parse / serialize roads. Each matches the signature the math/sets/strings/
// dynamic modules already declare for the same symbol.
// ---------------------------------------------------------------------------
#[cfg_attr(windows, link(name = "libxml2", kind = "raw-dylib"))]
#[cfg_attr(not(windows), link(name = "xml2"))]
unsafe extern "C" {
    /// `xmlXPathCastNodeToString` (xpath.c:5693-5712): a node's string value —
    /// a fresh string the caller frees (NULL on allocation failure). `date:sum`
    /// reads each node-set member's string.
    pub(super) fn xmlXPathCastNodeToString(node: *mut c_void) -> *mut c_char;

    /// `xmlFreeNodeList` (tree.h): free a node and its siblings/children — the
    /// `date:sum` road frees the delayed result-tree node list it took off the
    /// popped value.
    pub(super) fn xmlFreeNodeList(node: *mut c_void);

    /// `xmlXPathCastStringToNumber` (xpath.c:5839-5857): a string as a number.
    /// `date:duration` converts its argument.
    pub(super) fn xmlXPathCastStringToNumber(val: *const c_char) -> f64;

    /// `xmlXPathPopNodeSet` (xpath.c:2978-3002): pop the top value as a
    /// node-set; the popped object is freed and the node-set handed back is the
    /// caller's to free. Opaque (`*mut c_void`), the shape the other modules use.
    pub(super) fn xmlXPathPopNodeSet(ctxt: *mut XmlXPathParserContext) -> *mut c_void;

    /// `xmlXPathFreeNodeSet` (xpath.h): free a node-set.
    pub(super) fn xmlXPathFreeNodeSet(ns: *mut c_void);
}

// ---------------------------------------------------------------------------
// The duration value (date.c:97-102). INTERNAL — created, mutated and freed
// inside the crate, never handed to the host, so plain fields carry the C's
// values. `mon` also stores years (twelve per year); `sec` also stores minutes
// and hours, normalised to `0 <= sec < SECS_PER_DAY`.
// ---------------------------------------------------------------------------
#[derive(Clone, Copy)]
pub(super) struct ExsltDateDurVal {
    pub(super) mon: c_long,
    pub(super) day: c_long,
    pub(super) sec: f64,
}

/// `exsltDateCreateDuration` (date.c:643-657): a zeroed duration.
fn create_duration() -> ExsltDateDurVal {
    ExsltDateDurVal {
        mon: 0,
        day: 0,
        sec: 0.0,
    }
}

// ---------------------------------------------------------------------------
// The duration parse (date.c:949-1108). The cursor is an index into a
// NUL-terminated byte buffer; a reader answers 0 past the end (the C reads the
// NUL terminator and stops there).
// ---------------------------------------------------------------------------

/// Reads byte `p` of a NUL-terminated buffer, answering 0 past the end.
fn ch(b: &[u8], p: usize) -> u8 {
    if p < b.len() { b[p] } else { 0 }
}

/// `exsltDateParseDuration` (date.c:949-1108): parse an `xs:duration` string.
/// Answers `None` on any error (the C's `goto error`). The designators run
/// `Y M D H M S` in order; a `T` may precede the time items (`H M S`), and a
/// fraction is only legal on the seconds.
fn parse_duration(b: &[u8]) -> Option<ExsltDateDurVal> {
    if b.is_empty() {
        return None;
    }
    let mut p = 0usize;
    let mut isneg = 0;
    if ch(b, p) == b'-' {
        isneg = 1;
        p += 1;
    }
    // The duration must start with 'P' (after the sign).
    if ch(b, p) != b'P' {
        return None;
    }
    p += 1;
    if ch(b, p) == 0 {
        return None;
    }

    let mut dur = create_duration();
    let mut seq = 0u32;
    // The C's function-scope accumulators (date.c:956-957): `secs` survives
    // across the components, `sec_frac` the seconds' fraction.
    let mut total_secs: c_long = 0;
    let mut sec_frac = 0.0f64;
    let desig = *b"YMDHMS";

    while ch(b, p) != 0 {
        let mut num: c_long = 0;
        let mut has_digits = false;
        let mut has_frac = false;

        if seq >= desig.len() as u32 {
            return None;
        }

        // The T designator must be present for the time items.
        if ch(b, p) == b'T' {
            if seq > 3 {
                return None;
            }
            p += 1;
            seq = 3;
        } else if seq == 3 {
            return None;
        }

        // The integral part.
        while ch(b, p).is_ascii_digit() {
            let digit = (ch(b, p) - b'0') as c_long;
            if num > c_long::MAX / 10 {
                return None;
            }
            num *= 10;
            if num > c_long::MAX - digit {
                return None;
            }
            num += digit;
            has_digits = true;
            p += 1;
        }

        if ch(b, p) == b'.' {
            // The fractional part — the C accumulates into a function-scope
            // `sec_frac` (date.c:957), so it survives across the components.
            let mut mult = 1.0f64;
            p += 1;
            has_frac = true;
            while ch(b, p).is_ascii_digit() {
                mult /= 10.0;
                sec_frac += (ch(b, p) - b'0') as f64 * mult;
                has_digits = true;
                p += 1;
            }
        }

        // Advance to the designator for this position.
        while ch(b, p) != desig[seq as usize] {
            seq += 1;
            if seq == 3 || seq == desig.len() as u32 {
                return None;
            }
        }
        p += 1;

        if !has_digits || (has_frac && seq != 5) {
            return None;
        }

        match seq {
            0 => {
                // Year: stored as months.
                if num > c_long::MAX / 12 {
                    return None;
                }
                dur.mon = num * 12;
            }
            1 => {
                // Month.
                if dur.mon > c_long::MAX - num {
                    return None;
                }
                dur.mon += num;
            }
            2 => {
                // Day.
                dur.day = num;
            }
            3 => {
                // Hour — the C ASSIGNS `secs` here (date.c:1059), not adds; the
                // first time component always finds it zero, so it is the same.
                let days = num / HOURS_PER_DAY;
                if dur.day > c_long::MAX - days {
                    return None;
                }
                dur.day += days;
                total_secs = (num % HOURS_PER_DAY) * SECS_PER_HOUR;
            }
            4 => {
                // Minute.
                let days = num / MINS_PER_DAY;
                if dur.day > c_long::MAX - days {
                    return None;
                }
                dur.day += days;
                total_secs += (num % MINS_PER_DAY) * SECS_PER_MIN;
            }
            _ => {
                // Second.
                let days = num / SECS_PER_DAY;
                if dur.day > c_long::MAX - days {
                    return None;
                }
                dur.day += days;
                total_secs += num % SECS_PER_DAY;
            }
        }
        seq += 1;
    }

    let days = total_secs / SECS_PER_DAY;
    if dur.day > c_long::MAX - days {
        return None;
    }
    dur.day += days;
    dur.sec = (total_secs % SECS_PER_DAY) as f64 + sec_frac;

    if isneg != 0 {
        dur.mon = -dur.mon;
        dur.day = -dur.day;
        if dur.sec != 0.0 {
            dur.sec = (SECS_PER_DAY as f64) - dur.sec;
            dur.day -= 1;
        }
    }

    Some(dur)
}

/// Parses a duration argument string; the C's `exsltDateParseDuration` on the
/// popped value. The pointer is non-NULL (the caller checked).
fn parse_duration_input(dateTime: *const c_char) -> Option<ExsltDateDurVal> {
    // SAFETY: the caller checked the pointer is non-NULL; it is a live
    // NUL-terminated C string — the value `xmlXPathPopString` answered.
    let cstr = unsafe { core::ffi::CStr::from_ptr(dateTime) };
    parse_duration(cstr.to_bytes_with_nul())
}

// ---------------------------------------------------------------------------
// The duration format (date.c:1154-1253). The C builds into a 100-byte stack
// buffer bounded by `end` and hands `xmlStrdup` the NUL-terminated result; the
// outputs are far shorter than 99 bytes, so the bound never truncates and the
// port builds a `Vec` (as the other formatters do).
// ---------------------------------------------------------------------------

/// `exsltDateFormatDuration` (date.c:1154-1253): format a duration. A zero
/// duration answers the static `P0D`; a negative day borrows a day from the
/// seconds when there are any.
pub(super) fn format_duration(dur: &ExsltDateDurVal) -> Option<*mut c_char> {
    if dur.sec == 0.0 && dur.day == 0 && dur.mon == 0 {
        return Some(dup(c"P0D".to_bytes()));
    }

    let mut secs = dur.sec;
    let mut days = dur.day;
    let mut months = dur.mon;
    let mut buf: Vec<u8> = Vec::new();

    if days < 0 {
        if secs != 0.0 {
            secs = (SECS_PER_DAY as f64) - secs;
            days += 1;
        }
        days = -days;
        buf.push(b'-');
    }
    if months < 0 {
        months = -months;
        buf.push(b'-');
    }
    buf.push(b'P');

    if months >= 12 {
        let years = months / 12;
        months -= years * 12;
        fmt_long(&mut buf, years);
        buf.push(b'Y');
    }
    if months != 0 {
        fmt_long(&mut buf, months);
        buf.push(b'M');
    }
    if days != 0 {
        fmt_long(&mut buf, days);
        buf.push(b'D');
    }

    let tmp = secs.floor();
    let mut int_secs = tmp as c_long;
    // Round to nearest to avoid issues with floating point precision.
    let mut nsecs = ((secs - tmp) * 1_000_000_000.0 + 0.5).floor() as c_long;
    if nsecs >= 1_000_000_000 {
        nsecs -= 1_000_000_000;
        int_secs += 1;
    }

    if int_secs > 0 || nsecs > 0 {
        buf.push(b'T');
        if int_secs >= SECS_PER_HOUR {
            let hours = int_secs / SECS_PER_HOUR;
            int_secs -= hours * SECS_PER_HOUR;
            fmt_long(&mut buf, hours);
            buf.push(b'H');
        }
        if int_secs >= SECS_PER_MIN {
            let mins = int_secs / SECS_PER_MIN;
            int_secs -= mins * SECS_PER_MIN;
            fmt_long(&mut buf, mins);
            buf.push(b'M');
        }
        if int_secs > 0 || nsecs > 0 {
            fmt_long(&mut buf, int_secs);
            fmt_nanoseconds(&mut buf, nsecs);
            buf.push(b'S');
        }
    }

    Some(dup(&buf))
}

// ---------------------------------------------------------------------------
// The calendar helpers (date.c:1425-1489).
// ---------------------------------------------------------------------------

/// `TIME_TO_NUMBER` (date.c:1452-1454): the seconds in the time portion.
fn time_to_number(dt: &ExsltDateVal) -> f64 {
    ((dt.hour as c_long) * SECS_PER_HOUR + (dt.min as c_long) * SECS_PER_MIN) as f64 + dt.sec
}

/// `_exsltDateCastYMToDays` (date.c:1425-1442): the year and month of `dt` as a
/// total day count — the years since (or before) 1 AD plus the leap years.
/// Negative years need their own branch (the C's).
fn cast_ym_to_days(dt: &ExsltDateVal) -> c_long {
    if dt.year <= 0 {
        (dt.year - 1) * 365
            + (dt.year / 4 - dt.year / 100 + dt.year / 400)
            + day_in_year(0, dt.mon, dt.year)
            - 1
    } else {
        (dt.year - 1) * 365
            + ((dt.year - 1) / 4 - (dt.year - 1) / 100 + (dt.year - 1) / 400)
            + day_in_year(0, dt.mon, dt.year)
    }
}

/// `_exsltDateTruncateDate` (date.c:1465-1489): set `dt` to the truncated
/// `type` — zero the time when the type has none, pin day/month/year to 1/1/0
/// when the type drops them.
fn truncate_date(dt: &mut ExsltDateVal, type_: c_int) {
    if (type_ & XS_TIME) != XS_TIME {
        dt.hour = 0;
        dt.min = 0;
        dt.sec = 0.0;
    }
    if (type_ & XS_GDAY) != XS_GDAY {
        dt.day = 1;
    }
    if (type_ & XS_GMONTH) != XS_GMONTH {
        dt.mon = 1;
    }
    if (type_ & XS_GYEAR) != XS_GYEAR {
        dt.year = 0;
    }
    dt.type_ = type_;
}

// ---------------------------------------------------------------------------
// The arithmetic (date.c:1530-1819).
// ---------------------------------------------------------------------------

/// `_exsltDateAdd` (date.c:1530-1662): a new date/time from `dt` and `dur`.
/// `dt` is `XS_DATETIME`, `XS_DATE`, `XS_GYEARMONTH` or `XS_GYEAR`. Answers
/// `None` on the C's NULL (year overflow, or the day walk leaves the year
/// range).
pub(super) fn add(dt: &ExsltDateVal, dur: &ExsltDateDurVal) -> Option<ExsltDateVal> {
    let mut ret = create_date(dt.type_);

    // month
    let mut temp = dt.mon as c_long + dur.mon % 12;
    let mut carry = dur.mon / 12;
    if temp < 1 {
        temp += 12;
        carry -= 1;
    } else if temp > 12 {
        temp -= 12;
        carry += 1;
    }
    ret.mon = temp as c_int;

    // year (may be modified later) — add epochs from dur->day now to avoid
    // overflow later and to speed up pathological cases.
    carry += (dur.day / DAYS_PER_EPOCH) * YEARS_PER_EPOCH;
    if (carry > 0 && dt.year > YEAR_MAX - carry) || (carry < 0 && dt.year < YEAR_MIN - carry) {
        return None;
    }
    ret.year = dt.year + carry;

    // time zone
    ret.tzo = dt.tzo;
    ret.tz_flag = dt.tz_flag;

    // seconds — the C's `fmod(sum, 60.0)`: `sum` is always non-negative here
    // (dt.sec in [0,60), dur.sec in [0,86400)), so the quotient is truncated
    // toward zero and `sum - carry*60` is the remainder exactly.
    let sum = dt.sec + dur.sec;
    let carry_secs = sum / 60.0;
    ret.sec = sum - carry_secs.trunc() * 60.0;
    carry = carry_secs.trunc() as c_long;

    // minute
    let mut temp = dt.min as c_long + carry % 60;
    carry /= 60;
    if temp >= 60 {
        temp -= 60;
        carry += 1;
    }
    ret.min = temp as c_int;

    // hours
    let mut temp = dt.hour as c_long + carry % 24;
    carry /= 24;
    if temp >= 24 {
        temp -= 24;
        carry += 1;
    }
    ret.hour = temp as c_int;

    // days — clamp to the target month's length first.
    let mut temp = if dt.day as c_long > max_day_in_month(ret.year, ret.mon) {
        max_day_in_month(ret.year, ret.mon)
    } else if (dt.day as c_long) < 1 {
        1
    } else {
        dt.day as c_long
    };
    temp += dur.day % DAYS_PER_EPOCH + carry;

    loop {
        if temp < 1 {
            if ret.mon > 1 {
                ret.mon -= 1;
            } else {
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
    ret.day = temp as c_int;

    // adjust the date/time type to the date values
    if ret.type_ != XS_DATETIME {
        if ret.hour != 0 || ret.min != 0 || ret.sec != 0.0 {
            ret.type_ = XS_DATETIME;
        } else if ret.type_ != XS_DATE {
            if ret.day != 1 {
                ret.type_ = XS_DATE;
            } else if (ret.type_ != XS_GYEARMONTH) && (ret.mon != 1) {
                ret.type_ = XS_GYEARMONTH;
            }
        }
    }

    Some(ret)
}

/// `_exsltDateDifference` (date.c:1676-1734): the difference between `x` and
/// `y` as a duration (y - x). The operand with the most specific format is
/// truncated to the least specific one — the port MUTATES that operand, as the
/// C does. Answers `None` on a type outside the gYear..dateTime range or a
/// year-overflow guard.
pub(super) fn difference(
    x: &mut ExsltDateVal,
    y: &mut ExsltDateVal,
    flag: c_int,
) -> Option<ExsltDateDurVal> {
    if (x.type_ < XS_GYEAR || x.type_ > XS_DATETIME)
        || (y.type_ < XS_GYEAR || y.type_ > XS_DATETIME)
    {
        return None;
    }

    // the operand with the most specific format is converted to the least
    // specific format's type.
    if x.type_ != y.type_ {
        if x.type_ < y.type_ {
            truncate_date(y, x.type_);
        } else {
            truncate_date(x, y.type_);
        }
    }

    let mut ret = create_duration();

    if (x.type_ == XS_GYEAR || x.type_ == XS_GYEARMONTH) && flag == 0 {
        // compute the difference in months
        if x.year >= c_long::MAX / 24
            || x.year <= c_long::MIN / 24
            || y.year >= c_long::MAX / 24
            || y.year <= c_long::MIN / 24
        {
            return None;
        }
        ret.mon = (y.year - x.year) * 12 + (y.mon - x.mon) as c_long;
    } else {
        if x.year > c_long::MAX / 731
            || x.year < c_long::MIN / 731
            || y.year > c_long::MAX / 731
            || y.year < c_long::MIN / 731
        {
            return None;
        }

        ret.sec = time_to_number(y) - time_to_number(x);
        ret.sec += (x.tzo - y.tzo) as f64 * (SECS_PER_MIN as f64);
        let carry = (ret.sec / (SECS_PER_DAY as f64)).floor() as c_long;
        ret.sec -= carry as f64 * (SECS_PER_DAY as f64);

        ret.day = cast_ym_to_days(y) - cast_ym_to_days(x);
        ret.day += (y.day - x.day) as c_long;
        ret.day += carry;
    }

    Some(ret)
}

/// `_exsltDateAddDurCalc` (date.c:1747-1791): add two durations, catering for
/// negative values; the sum lands in `ret`. `x` and `y` are passed by value so
/// `sum` may call it with `ret` aliased to `x` (the C's `total, total, x`), as
/// the guard makes the addition safe. Answers `false` on overflow or an
/// indeterminate result (subtracting days from months/years).
pub(super) fn add_dur_calc(
    ret: &mut ExsltDateDurVal,
    x: ExsltDateDurVal,
    y: ExsltDateDurVal,
) -> bool {
    // months — the guard rules out the overflow the plain sum would hit.
    if (x.mon > 0 && y.mon > c_long::MAX - x.mon) || (x.mon < 0 && y.mon <= c_long::MIN - x.mon) {
        return false;
    }
    ret.mon = x.mon + y.mon;

    // days
    if (x.day > 0 && y.day > c_long::MAX - x.day) || (x.day < 0 && y.day <= c_long::MIN - x.day) {
        return false;
    }
    ret.day = x.day + y.day;

    // seconds
    ret.sec = x.sec + y.sec;
    if ret.sec >= SECS_PER_DAY as f64 {
        if ret.day == c_long::MAX {
            return false;
        }
        ret.sec -= SECS_PER_DAY as f64;
        ret.day += 1;
    }

    // are the results indeterminate? i.e. how do you subtract days from
    // months or years?
    if ret.day >= 0 {
        if ((ret.day > 0) || (ret.sec > 0.0)) && (ret.mon < 0) {
            return false;
        }
    } else if ret.mon > 0 {
        return false;
    }
    true
}

/// `_exsltDateAddDuration` (date.c:1802-1819): a new duration from `x` and `y`.
pub(super) fn add_duration(x: &ExsltDateDurVal, y: &ExsltDateDurVal) -> Option<ExsltDateDurVal> {
    let mut ret = create_duration();
    if add_dur_calc(&mut ret, *x, *y) {
        Some(ret)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// The EXSLT functions (date.c:2728-3129). Each answers `None` for the C's NULL;
// the callback turns that into the empty string.
// ---------------------------------------------------------------------------

/// `exsltDateAdd` (date.c:2728-2764): a date plus a duration, formatted.
fn date_add(xstr: *const c_char, ystr: *const c_char) -> Option<*mut c_char> {
    if xstr.is_null() || ystr.is_null() {
        return None;
    }
    let dt = parse_input(xstr)?;
    if dt.type_ < XS_GYEAR || dt.type_ > XS_DATETIME {
        return None;
    }
    let dur = parse_duration_input(ystr)?;
    let res = add(&dt, &dur)?;
    let text = format_any(&res)?;
    // The result has a time zone only if the date has one; `exsltDateFormatDateTime` always writes one.
    if safexslt_xpath::mode::fixed() && res.type_ == XS_DATETIME {
        // SAFETY: both are NUL-terminated strings that live here: the function's argument, and our own copy.
        unsafe {
            let date = CStr::from_ptr(xstr).to_string_lossy();
            let end = CStr::from_ptr(text).to_bytes().len();
            if end > 0
                && !safexslt::exslt_date::has_zone(&date)
                && *text.add(end - 1) == b'Z' as c_char
            {
                *text.add(end - 1) = 0;
            }
        }
    }
    Some(text)
}

/// `exsltDateAddDuration` (date.c:2787-2818): two durations added, formatted.
fn date_add_duration(xstr: *const c_char, ystr: *const c_char) -> Option<*mut c_char> {
    if xstr.is_null() || ystr.is_null() {
        return None;
    }
    let x = parse_duration_input(xstr)?;
    let y = parse_duration_input(ystr)?;
    let res = add_duration(&x, &y)?;
    format_duration(&res)
}

/// `exsltDateSeconds` (date.c:2949-2999): the seconds a string (or the current
/// date) stands for — the difference to the 1970-01-01 epoch for a date, the
/// raw second count for a duration without months/years. Answers NaN when the
/// string is neither.
fn date_seconds(dateTime: *const c_char) -> f64 {
    // The C's if/else-if: a NULL argument uses the current date (and never a
    // duration); a string is parsed as a date, falling back to a duration only
    // when the date parse fails (date.c:2960-2964).
    let dt: Option<ExsltDateVal> = if dateTime.is_null() {
        current_date()
    } else {
        parse_input(dateTime)
    };
    let dur: Option<ExsltDateDurVal> = if dateTime.is_null() || dt.is_some() {
        None
    } else {
        parse_duration_input(dateTime)
    };
    if dt.is_none() && dur.is_none() && !dateTime.is_null() {
        return f64::NAN;
    }

    let mut result = f64::NAN;
    if let Some(mut d) = dt {
        if d.type_ >= XS_GYEAR {
            // the difference between the given (or current) date and the epoch.
            let mut y = create_date(XS_DATETIME);
            y.year = 1970;
            y.mon = 1;
            y.day = 1;
            y.tz_flag = 1;
            if let Some(diff) = difference(&mut y, &mut d, 1) {
                result = diff.day as f64 * (SECS_PER_DAY as f64) + diff.sec;
            }
        }
    } else if let Some(u) = dur {
        if u.mon == 0 {
            result = u.day as f64 * (SECS_PER_DAY as f64) + u.sec;
        }
    }

    result
}

/// `exsltDateDifference` (date.c:3038-3077): the difference between two dates,
/// formatted.
fn date_difference(xstr: *const c_char, ystr: *const c_char) -> Option<*mut c_char> {
    if xstr.is_null() || ystr.is_null() {
        return None;
    }
    let mut x = parse_input(xstr)?;
    let mut y = parse_input(ystr)?;
    if (x.type_ < XS_GYEAR || x.type_ > XS_DATETIME)
        || (y.type_ < XS_GYEAR || y.type_ > XS_DATETIME)
    {
        return None;
    }
    let dur = difference(&mut x, &mut y, 0)?;
    format_duration(&dur)
}

/// `exsltDateDuration` (date.c:3099-3129): a number of seconds as a duration
/// string. NaN answers `None` (the empty string); the days range guard matches
/// the C's `<= LONG_MIN || >= LONG_MAX`.
fn date_duration(number: *const c_char) -> Option<*mut c_char> {
    let secs = if number.is_null() {
        date_seconds(number)
    } else {
        // SAFETY: `number` is a live NUL-terminated C string (the caller checked).
        unsafe { xmlXPathCastStringToNumber(number) }
    };
    if secs.is_nan() {
        return None;
    }
    let days = (secs / (SECS_PER_DAY as f64)).floor();
    if days <= c_long::MIN as f64 || days >= c_long::MAX as f64 {
        return None;
    }
    let mut dur = create_duration();
    dur.day = days as c_long;
    dur.sec = secs - days * (SECS_PER_DAY as f64);
    format_duration(&dur)
}

// ---------------------------------------------------------------------------
// The six callbacks (date.c:3581-3753). `sum` (date.c:2839-2919) is the only
// one that reads the value stack itself.
// ---------------------------------------------------------------------------

/// The shared body of the two-string callbacks (date.c:3614-3716): arity 2,
/// pop ystr then xstr (freeing ystr when the second pop fails), run `f`, free
/// both, push the string or the empty string.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
unsafe fn two_string_callback(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
    f: impl FnOnce(*const c_char, *const c_char) -> Option<*mut c_char>,
) {
    // SAFETY: the caller's contract — `ctxt` is a live context; every step is
    // the C's own (date.c:3619-3641 and its twins).
    unsafe {
        if nargs != 2 {
            arity_error(ctxt);
            return;
        }
        let ystr = xmlXPathPopString(ctxt);
        if check_error(ctxt) {
            return;
        }
        let xstr = xmlXPathPopString(ctxt);
        if check_error(ctxt) {
            xmlFree(ystr.cast::<c_void>());
            return;
        }
        let ret = f(xstr.cast::<c_char>(), ystr.cast::<c_char>());
        xmlFree(ystr.cast::<c_void>());
        xmlFree(xstr.cast::<c_void>());
        match ret {
            Some(r) => return_string(ctxt, r),
            None => return_empty_string(ctxt),
        }
    }
}

/// `date:add` (date.c:3614-3642).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
pub(super) unsafe extern "C" fn exslt_date_add_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — [`two_string_callback`] is the C's shape.
    unsafe { two_string_callback(ctxt, nargs, date_add) }
}

/// `date:add-duration` (date.c:3651-3679).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
pub(super) unsafe extern "C" fn exslt_date_add_duration_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — [`two_string_callback`] is the C's shape.
    unsafe { two_string_callback(ctxt, nargs, date_add_duration) }
}

/// `date:difference` (date.c:3688-3716).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
pub(super) unsafe extern "C" fn exslt_date_difference_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — [`two_string_callback`] is the C's shape.
    unsafe { two_string_callback(ctxt, nargs, date_difference) }
}

/// `date:duration` (date.c:3725-3753): the optional argument pops a string;
/// the arity range is 0..=1 (a negative count is impossible from the engine).
///
/// # Safety
///
/// `ctxt` must be a live parser context.
pub(super) unsafe extern "C" fn exslt_date_duration_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — [`pop_arg`] is the C's own shape.
    unsafe {
        let number = match pop_arg(ctxt, nargs) {
            Some(n) => n,
            None => return,
        };
        let ret = date_duration(number.cast::<c_char>());
        if !number.is_null() {
            xmlFree(number.cast::<c_void>());
        }
        match ret {
            Some(r) => return_string(ctxt, r),
            None => return_empty_string(ctxt),
        }
    }
}

/// `date:seconds` (date.c:3581-3605): the optional argument pops a string;
/// the arity range is 0..=1.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
pub(super) unsafe extern "C" fn exslt_date_seconds_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — [`pop_arg`] is the C's own shape.
    unsafe {
        let str = match pop_arg(ctxt, nargs) {
            Some(s) => s,
            None => return,
        };
        let ret = date_seconds(str.cast::<c_char>());
        if !str.is_null() {
            xmlFree(str.cast::<c_void>());
        }
        return_number(ctxt, ret);
    }
}

/// `date:sum` (date.c:2839-2919): the node-set members' strings are durations,
/// added together. The popped value's `user` (a result-tree node list) is taken
/// off and freed at the end — the C delays the free past the pop.
///
/// # Safety
///
/// `ctxt` must be a live parser context.
pub(super) unsafe extern "C" fn exslt_date_sum_function(
    ctxt: *mut XmlXPathParserContext,
    nargs: c_int,
) {
    // SAFETY: the caller's contract — `ctxt` is a live context; every step is
    // the C's own (date.c:2849-2918).
    unsafe {
        if nargs != 1 {
            arity_error(ctxt);
            return;
        }

        // We need to delay the freeing of value->user.
        let mut user: *mut c_void = core::ptr::null_mut();
        let value = (*ctxt).value;
        if !value.is_null() && (*value).boolval != 0 {
            user = (*value).user;
            (*value).boolval = 0;
            (*value).user = core::ptr::null_mut();
        }

        let ns = xmlXPathPopNodeSet(ctxt);
        if check_error(ctxt) {
            return;
        }
        let set = ns.cast::<XmlNodeSet>();
        if ns.is_null() || (*set).nodeNr == 0 {
            return_empty_string(ctxt);
            if !ns.is_null() {
                xmlXPathFreeNodeSet(ns);
            }
            return;
        }

        let mut total = create_duration();
        let node_nr = (*set).nodeNr as usize;
        let node_tab = (*set).nodeTab;
        for i in 0..node_nr {
            let node = *node_tab.add(i);
            let tmp = xmlXPathCastNodeToString(node);
            if tmp.is_null() {
                // The C returns WITHOUT pushing (date.c:2881-2885) — kept.
                xmlXPathFreeNodeSet(ns);
                return;
            }
            let x = match parse_duration_input(tmp.cast::<c_char>()) {
                Some(x) => x,
                None => {
                    xmlFree(tmp.cast::<c_void>());
                    xmlXPathFreeNodeSet(ns);
                    return_empty_string(ctxt);
                    return;
                }
            };
            let cur = total;
            let ok = add_dur_calc(&mut total, cur, x);
            xmlFree(tmp.cast::<c_void>());
            if !ok {
                xmlXPathFreeNodeSet(ns);
                return_empty_string(ctxt);
                return;
            }
        }

        let ret = format_duration(&total);
        xmlXPathFreeNodeSet(ns);
        if !user.is_null() {
            xmlFreeNodeList(user);
        }
        match ret {
            Some(r) => return_string(ctxt, r),
            None => return_empty_string(ctxt),
        }
    }
}

// ---------------------------------------------------------------------------
// The tests. Every one is Windows-only: the test imports keep the Windows
// raw-dylib form and the end-to-end test's loader picks the REAL libxslt.dll
// from PATH (the gate puts third_party/capi/bin there).
// ---------------------------------------------------------------------------

#[cfg(all(test, windows))]
use crate::common::{
    xmlDocSetRootElement, xmlFreeDoc, xmlNewDoc, xmlNewNode, xsltApplyStylesheet,
    xsltFreeStylesheet, xsltInitGlobals, xsltParseStylesheetFile, xsltSaveResultToString,
};

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::date::parse_date;

    // ---- the duration parse (pure) ----

    #[test]
    fn the_duration_parse_reads_the_components() {
        let d = parse_duration(b"P1Y2M3D\0").expect("a valid duration");
        assert_eq!(d.mon, 14);
        assert_eq!(d.day, 3);
        assert_eq!(d.sec, 0.0);

        let t = parse_duration(b"PT5H6M7S\0").expect("a valid time duration");
        assert_eq!(t.mon, 0);
        assert_eq!(t.day, 0);
        assert_eq!(t.sec, 5.0 * 3600.0 + 6.0 * 60.0 + 7.0);

        let big = parse_duration(b"P1Y2M3DT4H5M6S\0").expect("date and time");
        assert_eq!(big.mon, 14);
        assert_eq!(big.day, 3);
        assert_eq!(big.sec, 4.0 * 3600.0 + 5.0 * 60.0 + 6.0);
    }

    #[test]
    fn the_duration_parse_normalises_the_time_carry() {
        // 25 hours -> 1 day, 1 hour.
        let d = parse_duration(b"PT25H\0").expect("25 hours");
        assert_eq!(d.day, 1);
        assert_eq!(d.sec, 3600.0);
        // 90 minutes -> 1 hour, 30 minutes.
        let m = parse_duration(b"PT90M\0").expect("90 minutes");
        assert_eq!(m.day, 0);
        assert_eq!(m.sec, 5400.0);
        // 90061 seconds -> 1 day, 1 hour, 1 minute, 1 second.
        let s = parse_duration(b"PT90061S\0").expect("90061 seconds");
        assert_eq!(s.day, 1);
        assert_eq!(s.sec, 3661.0);
    }

    #[test]
    fn the_duration_parse_reads_a_fraction() {
        let d = parse_duration(b"PT1.5S\0").expect("a fraction");
        assert_eq!(d.sec, 1.5);
        let f = parse_duration(b"P1DT0.25S\0").expect("a fraction with a day");
        assert_eq!(f.day, 1);
        assert_eq!(f.sec, 0.25);
    }

    #[test]
    fn the_duration_parse_negates() {
        let d = parse_duration(b"-P1D\0").expect("a negative duration");
        assert_eq!(d.mon, 0);
        assert_eq!(d.day, -1);
        assert_eq!(d.sec, 0.0);
        // A negative duration with seconds borrows a day.
        let s = parse_duration(b"-PT1S\0").expect("a negative second");
        assert_eq!(s.day, -1);
        assert_eq!(s.sec, 86399.0);
    }

    #[test]
    fn the_duration_parse_rejects_bad_input() {
        assert!(parse_duration(b"P\0").is_none());
        assert!(parse_duration(b"1D\0").is_none());
        assert!(parse_duration(b"P1X\0").is_none());
        assert!(parse_duration(b"PT\0").is_none());
        assert!(parse_duration(b"P1.5Y\0").is_none());
        assert!(parse_duration(b"P1Y1Y\0").is_none());
        assert!(parse_duration(b"\0").is_none());
    }

    // ---- the duration format (pure) ----

    #[test]
    fn the_duration_format_reads_the_components() {
        let d = ExsltDateDurVal {
            mon: 14,
            day: 3,
            sec: 0.0,
        };
        let s = format_duration(&d).expect("a duration");
        // SAFETY: `s` is a fresh NUL-terminated string from xmlStrdup.
        assert_eq!(
            unsafe { core::ffi::CStr::from_ptr(s) }.to_str().unwrap(),
            "P1Y2M3D"
        );
        // SAFETY: `s` is a fresh string from xmlStrdup; the free releases it.
        unsafe { xmlFree(s.cast::<c_void>()) };

        let z = ExsltDateDurVal {
            mon: 0,
            day: 0,
            sec: 0.0,
        };
        let s = format_duration(&z).expect("a zero duration");
        // SAFETY: `s` is a fresh NUL-terminated string from xmlStrdup.
        assert_eq!(
            unsafe { core::ffi::CStr::from_ptr(s) }.to_str().unwrap(),
            "P0D"
        );
        // SAFETY: `s` is a fresh string from xmlStrdup; the free releases it.
        unsafe { xmlFree(s.cast::<c_void>()) };
    }

    #[test]
    fn the_duration_format_carries_the_time() {
        let d = ExsltDateDurVal {
            mon: 0,
            day: 0,
            sec: 3661.5,
        };
        let s = format_duration(&d).expect("a time duration");
        // SAFETY: `s` is a fresh NUL-terminated string from xmlStrdup.
        assert_eq!(
            unsafe { core::ffi::CStr::from_ptr(s) }.to_str().unwrap(),
            "PT1H1M1.5S"
        );
        // SAFETY: `s` is a fresh string from xmlStrdup; the free releases it.
        unsafe { xmlFree(s.cast::<c_void>()) };
    }

    // ---- the calendar helpers (pure) ----

    #[test]
    fn the_cast_ym_to_days_counts_the_years() {
        // 2024-01-01: 2023*365 + (505 - 20 + 5) leap days + DAY_IN_YEAR = 738885.
        let dt = parse_date(b"2024-01\0").expect("gYearMonth");
        assert_eq!(cast_ym_to_days(&dt), 738885);
        // 1970-01-01: 1969*365 + (492 - 19 + 4) + DAY_IN_YEAR = 719162.
        let dt = parse_date(b"1970-01\0").expect("gYearMonth");
        assert_eq!(cast_ym_to_days(&dt), 719162);
    }

    #[test]
    fn the_time_to_number_counts_the_seconds() {
        let dt = parse_date(b"10:20:30\0").expect("xs:time");
        assert_eq!(time_to_number(&dt), 10.0 * 3600.0 + 20.0 * 60.0 + 30.0);
    }

    // ---- the arithmetic (pure) ----

    #[test]
    fn the_add_moves_a_date_forward() {
        let dt = parse_date(b"2024-01-31\0").expect("xs:date");
        let dur = parse_duration(b"P1M\0").expect("P1M");
        let res = add(&dt, &dur).expect("the sum");
        assert_eq!(res.type_, XS_DATE);
        assert_eq!(res.year, 2024);
        assert_eq!(res.mon, 2);
        assert_eq!(res.day, 29);
    }

    #[test]
    fn the_add_carries_the_time() {
        let dt = parse_date(b"2024-01-31T23:00:00\0").expect("xs:dateTime");
        let dur = parse_duration(b"PT2H\0").expect("PT2H");
        let res = add(&dt, &dur).expect("the sum");
        assert_eq!(res.type_, XS_DATETIME);
        assert_eq!(res.year, 2024);
        assert_eq!(res.mon, 2);
        assert_eq!(res.day, 1);
        assert_eq!(res.hour, 1);
    }

    #[test]
    fn the_difference_reads_months_and_days() {
        let mut x = parse_date(b"2024-01-31\0").expect("xs:date");
        let mut y = parse_date(b"2024-02-02\0").expect("xs:date");
        let d = difference(&mut x, &mut y, 0).expect("the difference");
        assert_eq!(d.mon, 0);
        assert_eq!(d.day, 2);
        assert_eq!(d.sec, 0.0);

        let mut x = parse_date(b"2024-01\0").expect("gYearMonth");
        let mut y = parse_date(b"2024-03\0").expect("gYearMonth");
        let d = difference(&mut x, &mut y, 0).expect("the month difference");
        assert_eq!(d.mon, 2);
        assert_eq!(d.day, 0);
    }

    #[test]
    fn the_add_dur_calc_sums_and_rejects_indeterminate() {
        let x = parse_duration(b"P1DT12H\0").expect("P1DT12H");
        let y = parse_duration(b"P0DT12H\0").expect("PT12H");
        let mut total = create_duration();
        assert!(add_dur_calc(&mut total, x, y));
        assert_eq!(total.day, 2);
        assert_eq!(total.sec, 0.0);

        // P1M + -P1D is indeterminate.
        let x = parse_duration(b"P1M\0").expect("P1M");
        let y = parse_duration(b"-P1D\0").expect("-P1D");
        let mut total = create_duration();
        assert!(!add_dur_calc(&mut total, x, y));
    }

    #[test]
    fn the_add_duration_sums_two_durations() {
        let x = parse_duration(b"P1D\0").expect("P1D");
        let y = parse_duration(b"PT5H\0").expect("PT5H");
        let res = add_duration(&x, &y).expect("the sum");
        let s = format_duration(&res).expect("a duration");
        // SAFETY: `s` is a fresh NUL-terminated string from xmlStrdup.
        assert_eq!(
            unsafe { core::ffi::CStr::from_ptr(s) }.to_str().unwrap(),
            "P1DT5H"
        );
        // SAFETY: `s` is a fresh string from xmlStrdup; the free releases it.
        unsafe { xmlFree(s.cast::<c_void>()) };
    }

    // ---- the EXSLT functions (pure, reading the C strings back) ----

    #[test]
    fn the_seconds_function_counts_a_duration() {
        // SAFETY: the literals are static NUL-terminated C strings.
        assert_eq!(date_seconds(c"PT1M".as_ptr()), 60.0);
        assert_eq!(date_seconds(c"P1DT12H".as_ptr()), 129600.0);
        assert!(date_seconds(c"not-a-duration".as_ptr()).is_nan());
    }

    #[test]
    fn the_duration_function_formats_a_number() {
        // SAFETY: the literals are static NUL-terminated C strings.
        let s = date_duration(c"90".as_ptr()).expect("a duration");
        // SAFETY: `s` is a fresh NUL-terminated string from xmlStrdup.
        assert_eq!(
            unsafe { core::ffi::CStr::from_ptr(s) }.to_str().unwrap(),
            "PT1M30S"
        );
        // SAFETY: `s` is a fresh string from xmlStrdup; the free releases it.
        unsafe { xmlFree(s.cast::<c_void>()) };
        assert!(date_duration(c"not-a-number".as_ptr()).is_none());
    }

    #[test]
    fn the_difference_function_formats_two_dates() {
        // SAFETY: the literals are static NUL-terminated C strings.
        let s =
            date_difference(c"2024-01-31".as_ptr(), c"2024-02-02".as_ptr()).expect("a duration");
        // SAFETY: `s` is a fresh NUL-terminated string from xmlStrdup.
        assert_eq!(
            unsafe { core::ffi::CStr::from_ptr(s) }.to_str().unwrap(),
            "P2D"
        );
        // SAFETY: `s` is a fresh string from xmlStrdup; the free releases it.
        unsafe { xmlFree(s.cast::<c_void>()) };
    }

    #[test]
    fn the_add_function_formats_a_date_plus_a_duration() {
        // SAFETY: the literals are static NUL-terminated C strings.
        let s = date_add(c"2024-01-31".as_ptr(), c"P1M".as_ptr()).expect("a date");
        // SAFETY: `s` is a fresh NUL-terminated string from xmlStrdup.
        assert_eq!(
            unsafe { core::ffi::CStr::from_ptr(s) }.to_str().unwrap(),
            "2024-02-29"
        );
        // SAFETY: `s` is a fresh string from xmlStrdup; the free releases it.
        unsafe { xmlFree(s.cast::<c_void>()) };
    }

    // ---- the end-to-end transform through the real libxslt.dll ----

    /// The stylesheet the end-to-end test transforms — one whose output the
    /// real xsltproc answered.
    const STYLE_XSL: &str = "<?xml version=\"1.0\"?>\n\
<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\" xmlns:d=\"http://exslt.org/dates-and-times\">\n\
<xsl:output method=\"xml\"/>\n\
<xsl:template match=\"/\">\n\
<o>\n\
<a><xsl:value-of select=\"d:add('2024-01-31', 'P1M')\"/></a>\n\
<b><xsl:value-of select=\"d:add-duration('P1D', 'PT5H')\"/></b>\n\
<c><xsl:value-of select=\"d:difference('2024-01-31', '2024-02-02')\"/></c>\n\
<e><xsl:value-of select=\"d:duration(90)\"/></e>\n\
<f><xsl:value-of select=\"d:seconds('PT1M')\"/></f>\n\
<g><xsl:value-of select=\"d:seconds('P1DT12H')\"/></g>\n\
</o>\n\
</xsl:template>\n\
</xsl:stylesheet>\n";

    /// The real xsltproc's stdout bytes for [`STYLE_XSL`] over `<r/>` (recorded 2026-12-23).
    const EXPECTED: &[u8] = b"<?xml version=\"1.0\"?>\n\
<o xmlns:d=\"http://exslt.org/dates-and-times\"><a>2024-02-29</a><b>P1DT5H</b><c>P2D</c><e>PT1M30S</e><f>60</f><g>129600</g></o>\n";

    #[test]
    fn the_duration_functions_transform_end_to_end() {
        // Serializes against the other registry-touching tests (see the lock).
        let _guard = crate::exslt_reg_lock();
        unsafe {
            xsltInitGlobals();
            crate::date::register_date();

            // The stylesheet path must carry FORWARD slashes: libxslt resolves
            // hrefs as URIs, and a backslash path fails to load. The URI is a
            // CString: a Rust String's buffer is NOT NUL-terminated.
            let path = std::env::temp_dir().join(format!(
                "safexslt-exslt-date-dur-{}.xsl",
                std::process::id()
            ));
            std::fs::write(&path, STYLE_XSL).unwrap();
            let uri = std::ffi::CString::new(path.to_str().unwrap().replace('\\', "/")).unwrap();
            let style = xsltParseStylesheetFile(uri.as_ptr().cast::<c_char>());
            assert!(!style.is_null(), "the stylesheet did not parse");

            // The input: <r/> — the stylesheet answers from fixed strings, so
            // the input document carries nothing.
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
