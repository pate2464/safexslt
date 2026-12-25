//! The formatters of the dates-and-times module — the port of libexslt's
//! output side (date.c:245-271, 308-315, 414-424, 568-584, 1110-1144,
//! 1255-1412). [`crate::date`] holds the value, the parse side and the EXSLT
//! functions; the formatters answer the same strings the C's
//! `exsltDateFormatDateTime`/`DateFormatDate`/`DateFormatTime` build.
//!
//! The C builds into a 100-byte stack buffer bounded by `end` and hands
//! `xmlStrdup` the NUL-terminated result; the outputs are far shorter than
//! 99 bytes, so the bound never truncates and the port builds a `Vec` instead.

use core::ffi::{c_char, c_int, c_long};

// The value and its bound checks are the date module's internal layout
// (date.c:82-149); the formatters read the fields and validate before
// building the string. The type constants drive `format_any`'s dispatch
// (date.c:67-77).
use crate::date::{
    ExsltDateVal, XS_DATE, XS_DATETIME, XS_GYEAR, XS_GYEARMONTH, XS_TIME, valid_datetime,
    valid_time,
};

use crate::date::xmlStrdup;

/// `xmlStrdup` of a NUL-terminated byte slice (the C's `*cur = 0; xmlStrdup(buf)`).
/// The duration formatter (`date_dur.rs`) shares it for its `P0D` answer.
pub(super) fn dup(buf: &[u8]) -> *mut c_char {
    let mut nul = buf.to_vec();
    nul.push(0);
    // SAFETY: `nul` is a live NUL-terminated byte buffer for the whole call;
    // `xmlStrdup` copies it and the caller owns the result.
    unsafe { xmlStrdup(nul.as_ptr().cast::<c_char>()) }
}

/// `exsltFormatGYear` (date.c:245-271): a signed year, at least four digits.
fn fmt_g_year(out: &mut Vec<u8>, yr: c_long) {
    if yr <= 0 {
        out.push(b'-');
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
    while let Some(d) = tmp.pop() {
        out.push(d);
    }
}

/// `exsltFormat2Digits` (date.c:308-315).
fn fmt_2_digits(out: &mut Vec<u8>, num: c_int) {
    out.push(b'0' + ((num / 10) % 10) as u8);
    out.push(b'0' + (num % 10) as u8);
}

/// `exsltFormatTwoDigits` (date.c:1255-1263): like `fmt_2_digits` but a signed
/// input, and it writes NOTHING outside 0..=99.
fn fmt_two_digits(out: &mut Vec<u8>, num: c_int) {
    if !(0..100).contains(&num) {
        return;
    }
    out.push(b'0' + (num / 10) as u8);
    out.push(b'0' + (num % 10) as u8);
}

/// `exsltFormatLong` (date.c:1110-1126): a `long` in decimal, the digits built
/// backwards then reversed. The C bounds the writes by `end` (the 100-byte
/// buffer); the duration formatter's output is far shorter, so the bound never
/// truncates and the port appends to the `Vec` (as the other formatters do).
/// The callers pass a non-negative `num` (the duration formatter takes the
/// absolute value first), so `num % 10` is never negative.
pub(super) fn fmt_long(out: &mut Vec<u8>, num: c_long) {
    let mut buf: Vec<u8> = Vec::new();
    let mut n = num;
    while buf.len() < 20 {
        buf.push(b'0' + (n % 10) as u8);
        n /= 10;
        if n == 0 {
            break;
        }
    }
    for d in buf.iter().rev() {
        out.push(*d);
    }
}

/// `exsltFormatYearMonthDay` (date.c:414-424).
fn fmt_year_month_day(out: &mut Vec<u8>, dt: &ExsltDateVal) {
    fmt_g_year(out, dt.year);
    out.push(b'-');
    fmt_2_digits(out, dt.mon);
    out.push(b'-');
    fmt_2_digits(out, dt.day);
}

/// `exsltFormatTimeZone` (date.c:568-584): `Z` when the offset is 0, else
/// `±hh:mm`.
fn fmt_time_zone(out: &mut Vec<u8>, tzo: c_int) {
    if tzo == 0 {
        out.push(b'Z');
    } else {
        let a = if tzo < 0 { -tzo } else { tzo };
        out.push(if tzo < 0 { b'-' } else { b'+' });
        fmt_2_digits(out, (a / 60) as c_int);
        out.push(b':');
        fmt_2_digits(out, (a % 60) as c_int);
    }
}

/// `exsltFormatNanoseconds` (date.c:1128-1144): `.nnnnnnnnn` after the seconds.
/// The duration formatter (`date_dur.rs`) shares it.
pub(super) fn fmt_nanoseconds(out: &mut Vec<u8>, nsecs: c_long) {
    if nsecs <= 0 {
        return;
    }
    out.push(b'.');
    let mut p10: c_long = 100_000_000;
    let mut n = nsecs;
    while n > 0 {
        let digit = n / p10;
        out.push(b'0' + digit as u8);
        n -= digit * p10;
        p10 /= 10;
    }
}

/// `exsltFormatTime` (date.c:1265-1289): `hh:mm:ss[.nnnnnnnnn]`.
fn fmt_time(out: &mut Vec<u8>, dt: &ExsltDateVal) {
    fmt_two_digits(out, dt.hour);
    out.push(b':');
    fmt_two_digits(out, dt.min);
    out.push(b':');
    let tmp = dt.sec.floor();
    let int_secs = tmp as c_long;
    // Round to nearest, but do not carry over so seconds stay below 60.
    let mut nsecs = ((dt.sec - tmp) * 1_000_000_000.0 + 0.5).floor() as c_long;
    if nsecs > 999_999_999 {
        nsecs = 999_999_999;
    }
    fmt_two_digits(out, int_secs as c_int);
    fmt_nanoseconds(out, nsecs);
}

/// `exsltDateFormatDateTime` (date.c:1299-1315).
pub(super) fn format_date_time(dt: &ExsltDateVal) -> Option<*mut c_char> {
    if !valid_datetime(dt) {
        return None;
    }
    let mut buf: Vec<u8> = Vec::new();
    fmt_year_month_day(&mut buf, dt);
    buf.push(b'T');
    fmt_time(&mut buf, dt);
    fmt_time_zone(&mut buf, dt.tzo);
    Some(dup(&buf))
}

/// `exsltDateFormatDate` (date.c:1325-1340) — the C validates with
/// `VALID_DATETIME`, not `VALID_DATE`; reproduced verbatim.
pub(super) fn format_date(dt: &ExsltDateVal) -> Option<*mut c_char> {
    if !valid_datetime(dt) {
        return None;
    }
    let mut buf: Vec<u8> = Vec::new();
    fmt_year_month_day(&mut buf, dt);
    if dt.tz_flag != 0 || dt.tzo != 0 {
        fmt_time_zone(&mut buf, dt.tzo);
    }
    Some(dup(&buf))
}

/// `exsltDateFormatTime` (date.c:1350-1365).
pub(super) fn format_time(dt: &ExsltDateVal) -> Option<*mut c_char> {
    if !valid_time(dt) {
        return None;
    }
    let mut buf: Vec<u8> = Vec::new();
    fmt_time(&mut buf, dt);
    if dt.tz_flag != 0 || dt.tzo != 0 {
        fmt_time_zone(&mut buf, dt.tzo);
    }
    Some(dup(&buf))
}

/// `exsltDateFormat` (date.c:1377-1412): format `dt` in the format its type
/// names. `xs:dateTime`/`xs:date`/`xs:time` go to their own formatter; a
/// `xs:gYear`-family type builds the year (and month, for `xs:gYearMonth`) with
/// the time zone when it is set. `xs:gMonth`/`xs:gDay` have no routine and
/// answer NULL (the C's comment: no routines output them). Only the duration
/// machinery (`date:add`) calls this.
pub(super) fn format_any(dt: &ExsltDateVal) -> Option<*mut c_char> {
    match dt.type_ {
        XS_DATETIME => return format_date_time(dt),
        XS_DATE => return format_date(dt),
        XS_TIME => return format_time(dt),
        _ => {}
    }
    if dt.type_ & XS_GYEAR != 0 {
        let mut buf: Vec<u8> = Vec::new();
        fmt_g_year(&mut buf, dt.year);
        if dt.type_ == XS_GYEARMONTH {
            buf.push(b'-');
            fmt_2_digits(&mut buf, dt.mon);
        }
        if dt.tz_flag != 0 || dt.tzo != 0 {
            fmt_time_zone(&mut buf, dt.tzo);
        }
        return Some(dup(&buf));
    }
    None
}
