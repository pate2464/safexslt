//! Unit tests of `exslt_date.rs`.

use super::*;

/// Compare two `DateResult`s, treating `NaN` as equal to `NaN` (since
/// `f64::NAN != f64::NAN` would make a plain `assert_eq!` fail even when
/// both sides are the expected NaN).
fn assert_result_eq(a: DateResult, b: DateResult) {
    match (a, b) {
        (DateResult::Num(x), DateResult::Num(y)) => {
            if x.is_nan() && y.is_nan() {
                return;
            }
            assert_eq!(x, y);
        }
        (x, y) => assert_eq!(x, y),
    }
}

#[test]
fn parse_date_full_datetime() {
    let dt = parse_date("2000-01-01T12:30:45").unwrap();
    assert_eq!(dt.typ, XS_DATETIME);
    assert_eq!(dt.year, 2000);
    assert_eq!(dt.mon, 1);
    assert_eq!(dt.day, 1);
    assert_eq!(dt.hour, 12);
    assert_eq!(dt.min, 30);
    assert_eq!(dt.sec, 45.0);
    assert!(!dt.tz_flag);
    assert_eq!(dt.tzo, 0);
}

#[test]
fn parse_date_with_zulu() {
    let dt = parse_date("2000-01-01T12:30:45Z").unwrap();
    assert_eq!(dt.typ, XS_DATETIME);
    assert!(dt.tz_flag);
    assert_eq!(dt.tzo, 0);
}

#[test]
fn parse_date_with_offset() {
    let dt = parse_date("2000-01-01T12:30:45+05:30").unwrap();
    assert_eq!(dt.typ, XS_DATETIME);
    assert_eq!(dt.tzo, 330);
    assert!(!dt.tz_flag); // the C sets tz_flag only for 'Z'
}

#[test]
fn parse_date_negative_offset() {
    let dt = parse_date("2000-01-01T12:30:45-08:00").unwrap();
    assert_eq!(dt.tzo, -480);
}

#[test]
fn parse_date_no_timezone() {
    let dt = parse_date("2000-01-01").unwrap();
    assert_eq!(dt.typ, XS_DATE);
    assert_eq!(dt.year, 2000);
    assert!(!dt.tz_flag);
    assert_eq!(dt.tzo, 0);
}

#[test]
fn parse_date_gyearmonth() {
    let dt = parse_date("2000-01").unwrap();
    assert_eq!(dt.typ, XS_GYEARMONTH);
}

#[test]
fn parse_date_gyear() {
    let dt = parse_date("2000").unwrap();
    assert_eq!(dt.typ, XS_GYEAR);
}

#[test]
fn parse_date_gmonth() {
    let dt = parse_date("--01--").unwrap();
    assert_eq!(dt.typ, XS_GMONTH);
    assert_eq!(dt.mon, 1);
}

#[test]
fn parse_date_gday() {
    let dt = parse_date("---11").unwrap();
    assert_eq!(dt.typ, XS_GDAY);
    assert_eq!(dt.day, 11);
}

#[test]
fn parse_date_gmonthday() {
    let dt = parse_date("--01-11").unwrap();
    assert_eq!(dt.typ, XS_GMONTHDAY);
    assert_eq!(dt.mon, 1);
    assert_eq!(dt.day, 11);
}

#[test]
fn parse_date_time_only() {
    let dt = parse_date("12:30:45").unwrap();
    assert_eq!(dt.typ, XS_TIME);
    assert_eq!(dt.hour, 12);
}

#[test]
fn parse_date_negative_year_continuous() {
    // "-0005" → internal year -4 (no year 0), displayed as -5.
    let dt = parse_date("-0005-02-29").unwrap();
    assert_eq!(dt.year, -4);
    assert_eq!(dt.mon, 2);
    assert_eq!(dt.day, 29);
    assert!(is_leap(dt.year));
}

#[test]
fn parse_date_rejects_bad() {
    assert!(parse_date("not-a-date").is_none());
    assert!(parse_date("2000-02-30").is_none()); // Feb 30
    assert!(parse_date("2000-13-01").is_none()); // month 13
    assert!(parse_date("").is_none());
    assert!(parse_date("2000-01-01T25:00:00").is_none()); // hour 25
}

#[test]
fn parse_duration_basic() {
    let d = parse_duration("P1Y2M3D").unwrap();
    assert_eq!(d.mon, 14); // 1 year (12) + 2 months
    assert_eq!(d.day, 3);
    assert_eq!(d.sec, 0.0);
}

#[test]
fn parse_duration_time() {
    let d = parse_duration("PT1H30M").unwrap();
    assert_eq!(d.day, 0);
    assert_eq!(d.sec, 5400.0);
}

#[test]
fn parse_duration_with_t_separator() {
    let d = parse_duration("P1DT2H3M4S").unwrap();
    assert_eq!(d.day, 1);
    assert_eq!(d.sec, 7384.0);
}

#[test]
fn parse_duration_negative() {
    let d = parse_duration("-P1D").unwrap();
    assert_eq!(d.day, -1);
}

#[test]
fn parse_duration_rejects_bad() {
    assert!(parse_duration("P").is_none());
    assert!(parse_duration("1D").is_none());
    assert!(parse_duration("P1X").is_none());
    assert!(parse_duration("").is_none());
}

#[test]
fn format_date_roundtrip() {
    let dt = parse_date("2000-01-01").unwrap();
    assert_eq!(format_date(&dt).unwrap(), "2000-01-01");
}

#[test]
fn format_datetime_roundtrip() {
    let dt = parse_date("2000-01-01T12:30:45Z").unwrap();
    assert_eq!(format_datetime(&dt).unwrap(), "2000-01-01T12:30:45Z");
}

#[test]
fn format_gyear_pads_and_signs() {
    let mut s = String::new();
    format_gyear(&mut s, 1);
    assert_eq!(s, "0001");
    let mut s = String::new();
    format_gyear(&mut s, -4);
    assert_eq!(s, "-0005");
    let mut s = String::new();
    format_gyear(&mut s, 9990001);
    assert_eq!(s, "9990001");
}

#[test]
fn year_adjusts_for_missing_year_zero() {
    assert_result_eq(year(Some("-0005-02-29")), DateResult::Num(-5.0));
    assert_result_eq(year(Some("2000-01-01")), DateResult::Num(2000.0));
    assert_result_eq(year(Some("---11")), DateResult::Num(f64::NAN));
}

#[test]
fn leap_year_returns_boolean() {
    assert_eq!(leap_year(Some("2000-01-01")), DateResult::Bool(true));
    assert_eq!(leap_year(Some("1900-01-01")), DateResult::Bool(false));
    assert_result_eq(leap_year(Some("---11")), DateResult::Num(f64::NAN));
}

#[test]
fn month_name_maps() {
    assert_eq!(
        month_name(Some("2000-02-15")),
        DateResult::Str("February".into())
    );
    assert_eq!(
        month_abbreviation(Some("2000-02-15")),
        DateResult::Str("Feb".into())
    );
    assert_eq!(month_name(Some("---11")), DateResult::Str(String::new()));
}

#[test]
fn day_name_maps() {
    // 2000-01-01 was a Saturday.
    assert_eq!(
        day_name(Some("2000-01-01")),
        DateResult::Str("Saturday".into())
    );
    assert_eq!(
        day_abbreviation(Some("2000-01-01")),
        DateResult::Str("Sat".into())
    );
    assert_eq!(day_in_week_fn(Some("2000-01-01")), DateResult::Num(7.0));
}

#[test]
fn day_in_year_and_week() {
    assert_eq!(day_in_year_fn(Some("2000-01-01")), DateResult::Num(1.0));
    assert_eq!(day_in_year_fn(Some("2000-12-31")), DateResult::Num(366.0));
    assert_eq!(day_in_month(Some("---11")), DateResult::Num(11.0));
    assert_eq!(day_in_month(Some("2000-01-01")), DateResult::Num(1.0));
}

#[test]
fn week_in_year_iso() {
    // 2004-01-01 is week 1 (a Thursday); 1999-01-02 is week 53.
    assert_result_eq(week_in_year(Some("2004-01-01")), DateResult::Num(1.0));
    assert_result_eq(week_in_year(Some("1999-01-02")), DateResult::Num(53.0));
    assert_result_eq(week_in_year(Some("---11")), DateResult::Num(f64::NAN));
}

#[test]
fn time_fields_need_datetime_or_time() {
    assert_result_eq(
        hour_in_day(Some("2000-01-01T12:30:45")),
        DateResult::Num(12.0),
    );
    assert_result_eq(hour_in_day(Some("2000-01-01")), DateResult::Num(f64::NAN));
    assert_result_eq(second_in_minute(Some("12:30:45")), DateResult::Num(45.0));
}

#[test]
fn date_and_time_format() {
    assert_eq!(
        date(Some("2000-01-01T12:30:45")),
        DateResult::Str("2000-01-01".into())
    );
    assert_eq!(
        time(Some("2000-01-01T12:30:45")),
        DateResult::Str("12:30:45".into())
    );
    assert_eq!(date(Some("---11")), DateResult::Str(String::new()));
    assert_eq!(time(Some("---11")), DateResult::Str(String::new()));
}

#[test]
fn format_duration_p0d() {
    assert_eq!(format_duration(&create_duration()).unwrap(), "P0D");
}

// --- The arithmetic helpers + the 6 arithmetic functions. Values
// are the oracle-verified corpus cases (add/difference/add-duration/seconds/
// duration/sum .1/.2), hand-traced against date.c. ---

#[test]
fn cast_ym_to_days_epoch_and_1970() {
    // 1970-01-01 is day 719162 from year 1 (0001-01-00).
    let mut d = create_date(XS_DATE);
    d.year = 1970;
    d.mon = 1;
    assert_eq!(cast_ym_to_days(&d), 719162);
    // 2001-01-01: 31 years later, 8 leap years → 719162 + 11323 = 730485.
    d.year = 2001;
    assert_eq!(cast_ym_to_days(&d), 730485);
    // internal year 0 (displayed -1... actually 0 is the "BC1" slot): the
    // `year <= 0` branch. year 1 → 0.
    d.year = 1;
    assert_eq!(cast_ym_to_days(&d), 0);
}

#[test]
fn truncate_date_keeps_only_the_type_fields() {
    let mut d = parse_date("2000-05-06T07:08:09").unwrap();
    truncate_date(&mut d, XS_GYEAR);
    assert_eq!(d.typ, XS_GYEAR);
    assert_eq!(d.year, 2000);
    assert_eq!(d.mon, 1);
    assert_eq!(d.day, 1);
    assert_eq!(d.hour, 0);
    assert_eq!(d.min, 0);
    assert_eq!(d.sec, 0.0);
    // truncate to XS_DATE keeps year/mon/day, zeroes the time.
    let mut d = parse_date("2000-05-06T07:08:09").unwrap();
    truncate_date(&mut d, XS_DATE);
    assert_eq!(d.typ, XS_DATE);
    assert_eq!((d.mon, d.day, d.hour), (5, 6, 0));
}

#[test]
fn date_add_basic_and_month_carry() {
    let dt = parse_date("2000-01-01").unwrap();
    let dur = parse_duration("P1D").unwrap();
    let r = date_add(&dt, &dur).unwrap();
    assert_eq!(format_date(&r).unwrap(), "2000-01-02");
    // 2000-01-31 + P1D → 2000-02-01 (month carry).
    let dt = parse_date("2000-01-31").unwrap();
    let dur = parse_duration("P1D").unwrap();
    let r = date_add(&dt, &dur).unwrap();
    assert_eq!(format_date(&r).unwrap(), "2000-02-01");
    // 2000-03-01 + -P1D → 2000-02-29 (leap-year borrow).
    let dt = parse_date("2000-03-01").unwrap();
    let dur = parse_duration("-P1D").unwrap();
    let r = date_add(&dt, &dur).unwrap();
    assert_eq!(format_date(&r).unwrap(), "2000-02-29");
}

#[test]
fn date_add_seconds_carry_into_minutes_and_hours() {
    // 2000-01-01T01:01:00Z + PT60S → 01:02:00.
    let dt = parse_date("2000-01-01T01:01:00Z").unwrap();
    let dur = parse_duration("PT60S").unwrap();
    let r = date_add(&dt, &dur).unwrap();
    assert_eq!(format_datetime(&r).unwrap(), "2000-01-01T01:02:00Z");
    // 2000-01-01T00:00:00Z + -PT59S → 1999-12-31T23:59:01Z.
    let dt = parse_date("2000-01-01T00:00:00Z").unwrap();
    let dur = parse_duration("-PT59S").unwrap();
    let r = date_add(&dt, &dur).unwrap();
    assert_eq!(format_datetime(&r).unwrap(), "1999-12-31T23:59:01Z");
}

#[test]
fn date_add_year_boundary_no_year_zero() {
    // -0001-12-31T23:59:59 + PT1S → 0001-01-01T00:00:00Z (internal year 0
    // is the BC1/AD1 seam).
    let dt = parse_date("-0001-12-31T23:59:59").unwrap();
    let dur = parse_duration("PT1S").unwrap();
    let r = date_add(&dt, &dur).unwrap();
    assert_eq!(format_datetime(&r).unwrap(), "0001-01-01T00:00:00Z");
    // 0001-01-01T00:00:00 + -PT1S → -0001-12-31T23:59:59Z.
    let dt = parse_date("0001-01-01T00:00:00").unwrap();
    let dur = parse_duration("-PT1S").unwrap();
    let r = date_add(&dt, &dur).unwrap();
    assert_eq!(format_datetime(&r).unwrap(), "-0001-12-31T23:59:59Z");
}

#[test]
fn date_difference_basic_and_month_branch() {
    // gYear month branch: 2000 - 1999 → -P1Y (y - x).
    let x = parse_date("2000").unwrap();
    let y = parse_date("1999").unwrap();
    let d = date_difference(&x, &y, false).unwrap();
    assert_eq!(format_duration(&d).unwrap(), "-P1Y");
    // date branch: 1999-12-31 - 2000-01-01 → P1D.
    let x = parse_date("1999-12-31").unwrap();
    let y = parse_date("2000-01-01").unwrap();
    let d = date_difference(&x, &y, false).unwrap();
    assert_eq!(format_duration(&d).unwrap(), "P1D");
    // truncation: 1999 - 2000-01 → P1Y (y truncated to gYear).
    let x = parse_date("1999").unwrap();
    let y = parse_date("2000-01").unwrap();
    let d = date_difference(&x, &y, false).unwrap();
    assert_eq!(format_duration(&d).unwrap(), "P1Y");
}

#[test]
fn date_difference_negative_year() {
    // -0002-01-05 - 0001-01-04 → P730D (internal year -1 for -0002).
    let x = parse_date("-0002-01-05").unwrap();
    let y = parse_date("0001-01-04").unwrap();
    let d = date_difference(&x, &y, false).unwrap();
    assert_eq!(format_duration(&d).unwrap(), "P730D");
}

#[test]
fn date_difference_time_with_timezone() {
    // 2016-04-28T17:59:30+02:00 - 2016-04-28T17:59:30+04:00 → -PT2H.
    let x = parse_date("2016-04-28T17:59:30+02:00").unwrap();
    let y = parse_date("2016-04-28T17:59:30+04:00").unwrap();
    let d = date_difference(&x, &y, false).unwrap();
    assert_eq!(format_duration(&d).unwrap(), "-PT2H");
}

#[test]
fn add_dur_calc_and_indeterminate() {
    // P1Y + -P1Y → P0D.
    let a = parse_duration("P1Y").unwrap();
    let b = parse_duration("-P1Y").unwrap();
    let r = add_duration_vals(&a, &b).unwrap();
    assert_eq!(format_duration(&r).unwrap(), "P0D");
    // P1M + -P1D is indeterminate (mon>0 with day<0) → None.
    let a = parse_duration("P1M").unwrap();
    let b = parse_duration("-P1D").unwrap();
    assert!(add_duration_vals(&a, &b).is_none());
    // ... but P1M + P1D + -P1D is fine (switching order).
    let a = parse_duration("P1M").unwrap();
    let c = parse_duration("P1D").unwrap();
    let b = parse_duration("-P1D").unwrap();
    let mut t = create_duration();
    let zero = create_duration();
    assert!(add_dur_calc(&mut t, &zero, &a));
    let prev = t.clone();
    assert!(add_dur_calc(&mut t, &prev, &c));
    let prev = t.clone();
    assert!(add_dur_calc(&mut t, &prev, &b));
    assert_eq!(format_duration(&t).unwrap(), "P1M");
}

#[test]
fn add_function_formats() {
    assert_eq!(
        add("2000-01-01", "P1D"),
        DateResult::Str("2000-01-02".into())
    );
    assert_eq!(
        add("2000-01-01T01:01:00Z", "PT86400S"),
        DateResult::Str("2000-01-02T01:01:00Z".into())
    );
    // an incomplete date (gMonth) is rejected → empty.
    assert_eq!(add("--10-29", "PT60S"), DateResult::Str(String::new()));
    // a non-duration second argument → empty.
    assert_eq!(
        add("2000-01-01T01:01:00Z", "2000-01-01T01:01:00Z"),
        DateResult::Str(String::new())
    );
}

#[test]
fn add_duration_function_formats() {
    assert_eq!(
        add_duration("P10Y", "P45M"),
        DateResult::Str("P13Y9M".into())
    );
    assert_eq!(
        add_duration("P30D", "PT24H"),
        DateResult::Str("P31D".into())
    );
    // a non-duration argument → empty.
    assert_eq!(add_duration("2001", "-P1Y"), DateResult::Str(String::new()));
}

#[test]
fn difference_function_formats() {
    assert_eq!(difference("2000", "1999"), DateResult::Str("-P1Y".into()));
    assert_eq!(
        difference("1999-12-31", "2000-01-01"),
        DateResult::Str("P1D".into())
    );
    // an incomplete date → empty.
    assert_eq!(
        difference("2000-01-01T05:00:03", "---01"),
        DateResult::Str(String::new())
    );
}

#[test]
fn duration_function_formats() {
    assert_eq!(duration(60.0), DateResult::Str("PT1M".into()));
    assert_eq!(duration(86400.0), DateResult::Str("P1D".into()));
    assert_eq!(duration(86400.5), DateResult::Str("P1DT0.5S".into()));
    assert_eq!(duration(-60.0), DateResult::Str("-PT1M".into()));
    assert_eq!(duration(0.5), DateResult::Str("PT0.5S".into()));
    // NaN seconds → empty.
    assert_eq!(duration(f64::NAN), DateResult::Str(String::new()));
}

#[test]
fn seconds_function_values() {
    assert_result_eq(seconds(Some("PT10M")), DateResult::Num(600.0));
    assert_result_eq(seconds(Some("-P10D")), DateResult::Num(-864000.0));
    assert_result_eq(seconds(Some("2001")), DateResult::Num(978307200.0));
    assert_result_eq(seconds(Some("1970-01-01T00:00:01")), DateResult::Num(1.0));
    assert_result_eq(seconds(Some("1969-12-31T23:59:59")), DateResult::Num(-1.0));
    // a duration with months → NAN; a time-only string → NAN.
    assert_result_eq(
        seconds(Some("P0Y0M31DT10H10M10.09S")),
        DateResult::Num(2715010.09),
    );
    assert_result_eq(seconds(Some("P10H")), DateResult::Num(f64::NAN));
    assert_result_eq(seconds(Some("10:31:07")), DateResult::Num(f64::NAN));
}

#[test]
fn sum_function_adds_durations() {
    assert_eq!(
        sum(&[
            "PT20M".to_string(),
            "PT20M".to_string(),
            "PT20M".to_string()
        ]),
        DateResult::Str("PT1H".into())
    );
    assert_eq!(
        sum(&[
            "PT01S".to_string(),
            "PT02S".to_string(),
            "PT04S".to_string(),
            "PT8S".to_string(),
            "PT16S".to_string(),
            "PT32S".to_string()
        ]),
        DateResult::Str("PT1M3S".into())
    );
    // an indeterminate mix → empty.
    assert_eq!(
        sum(&["P1M".to_string(), "-P1D".to_string()]),
        DateResult::Str(String::new())
    );
    // an unparseable value → empty.
    assert_eq!(
        sum(&["2004-09-20".to_string()]),
        DateResult::Str(String::new())
    );
}

// --------------------------------------------------------------
// The MALFORMED `SOURCE_DATE_EPOCH` parse (date.c:702). Every expected value below was PROBED
// against the real xsltproc: the shapes the judge HONOURS print the parsed UTC date, the ones it
// REJECTS print today's clock.
// --------------------------------------------------------------

#[test]
fn epoch_strtol_plain_and_junk() {
    assert_eq!(source_epoch_strtol(b"1234567890"), Some(1234567890));
    // strtol STOPS at the first non-digit: the trailing junk is dropped.
    assert_eq!(source_epoch_strtol(b"1234567890abc"), Some(1234567890));
    assert_eq!(source_epoch_strtol(b"123.9"), Some(123));
    assert_eq!(source_epoch_strtol(b"1e3"), Some(1));
    assert_eq!(source_epoch_strtol(b"0x10"), Some(0));
    // no digit at all → 0, NOT an error (the judge prints 1970-01-01).
    assert_eq!(source_epoch_strtol(b"abc"), Some(0));
    assert_eq!(source_epoch_strtol(b""), Some(0));
    assert_eq!(source_epoch_strtol(b"-"), Some(0));
    assert_eq!(source_epoch_strtol(b"+"), Some(0));
    assert_eq!(source_epoch_strtol(b"--1"), Some(0));
    assert_eq!(source_epoch_strtol(b"0000001234567890"), Some(1234567890));
}

#[test]
fn epoch_strtol_whitespace_and_sign() {
    // The C's isspace set: ' ', \t, \n, \v, \f, \r.
    assert_eq!(source_epoch_strtol(b"  1234567890  "), Some(1234567890));
    assert_eq!(source_epoch_strtol(b"\t42"), Some(42));
    assert_eq!(source_epoch_strtol(b"\n\r\x0B\x0C 7"), Some(7));
    // At most ONE sign, and it must come before the digits.
    assert_eq!(source_epoch_strtol(b"+1234567890"), Some(1234567890));
    assert_eq!(source_epoch_strtol(b"-1234567890"), Some(-1234567890));
    assert_eq!(source_epoch_strtol(b" -1"), Some(-1));
    assert_eq!(source_epoch_strtol(b"1-2"), Some(1));
}

#[test]
fn epoch_strtol_bounds_follow_the_platform_long() {
    // Windows: the oracle's `long` is 32-bit, so 2^31-1 is honoured and
    // 2^31 falls back to the clock (errno = ERANGE → date.c:703).
    // Linux: LP64 `strtol` honours the whole i64 range.
    assert_eq!(source_epoch_strtol(b"2147483647"), Some(2147483647));
    assert_eq!(source_epoch_strtol(b"-2147483648"), Some(-2147483648));
    // Past i64 the C overflows too → ERANGE.
    assert_eq!(source_epoch_strtol(b"99999999999999999999"), None);
    if cfg!(windows) {
        assert_eq!(source_epoch_strtol(b"2147483648"), None);
        assert_eq!(source_epoch_strtol(b"4294967296"), None);
        assert_eq!(source_epoch_strtol(b"-2147483649"), None);
        assert_eq!(source_epoch_strtol(b"9223372036854775807"), None);
        // MSVC sets ERANGE here too (the value is below LONG_MIN), so
        // date.c:703 abandons the override — the same road as a 64-bit
        // REJECT.
        assert_eq!(source_epoch_strtol(b"-9223372036854775808"), None);
    } else {
        assert_eq!(source_epoch_strtol(b"2147483648"), Some(2147483648));
        assert_eq!(source_epoch_strtol(b"4294967296"), Some(4294967296));
        assert_eq!(source_epoch_strtol(b"-2147483649"), Some(-2147483649));
        assert_eq!(
            source_epoch_strtol(b"9223372036854775807"),
            Some(9223372036854775807)
        );
        assert_eq!(source_epoch_strtol(b"9223372036854775808"), None);
        // glibc's strtol keeps the sign asymmetry: the magnitude 2^63 IS
        // LONG_MIN, errno 0 — not ERANGE.
        assert_eq!(
            source_epoch_strtol(b"-9223372036854775808"),
            Some(-9223372036854775808)
        );
    }
}

// ------------------------------------------------------------------
// The EXTREME-VALUE overflow bounds are the platform's `long` — 32-bit on Windows, 64-bit on Linux.
// Every assertion below is PINNED by the real xsltproc of that platform: the Windows side through
// our probes (56 shapes), the Linux side through the difftest case `own/exslt-date-extremes` (its
// judge is the LP64 build).
// ------------------------------------------------------------------

/// `exsltDateDuration` (date.c:3115): the day count is bounded by the
/// platform's `long` — 32-bit on Windows, 64-bit on Linux — so a seconds
/// value producing days past LONG_MAX gives NULL.
#[test]
fn duration_bounds_follow_the_platform_long() {
    assert_eq!(
        duration(2147483646.0 * 86400.0),
        DateResult::Str("P2147483646D".into())
    );
    // The literal "4.6E18" does NOT reach duration() as the double 4.6e18:
    // libxml2 accumulates the mantissa in a double and applies the exponent
    // as `ret *= pow(10.0, exponent)` (xpath.c:10116-10136), so
    // double(4.6) * 1e18 double-rounds DOWN to 4.6e18 - 512 =
    // 4599999999999999488. The engine's number parser produces exactly that
    // (the difftest case pins the whole literal path against the judge), so
    // the test derives the input the same way instead of the naive literal.
    let huge = safexslt_xpath::value::parse_number("4.6E18");
    if cfg!(windows) {
        assert_eq!(
            duration(2147483647.0 * 86400.0),
            DateResult::Str(String::new())
        );
        assert_eq!(
            duration(2147483648.0 * 86400.0),
            DateResult::Str(String::new())
        );
        assert_eq!(duration(huge), DateResult::Str(String::new()));
        assert_eq!(
            duration(-2147483648.0 * 86400.0),
            DateResult::Str(String::new())
        );
    } else {
        // The Linux judge (LP64 `long`) answers every one of these; the
        // difftest case `own/exslt-date-extremes` pins each line against it.
        assert_eq!(
            duration(2147483647.0 * 86400.0),
            DateResult::Str("P2147483647D".into())
        );
        assert_eq!(
            duration(2147483648.0 * 86400.0),
            DateResult::Str("P2147483648D".into())
        );
        assert_eq!(
            duration(huge),
            DateResult::Str("P53240740740740DT17H38M8S".into())
        );
        assert_eq!(
            duration(-2147483648.0 * 86400.0),
            DateResult::Str("-P2147483648D".into())
        );
    }
}

/// `_exsltDateParseDuration` (date.c:1001-1086): the digit loop and every
/// accumulation are bounded by the platform's `LONG_MAX`.
#[test]
fn parse_duration_bounds_follow_the_platform_long() {
    // 10 digits up to 32-bit LONG_MAX parse on BOTH platforms, and so do the
    // years that fit in 32-bit months (178956970 * 12 = 2147483640).
    assert_eq!(
        parse_duration("P2147483647D").map(|d| d.day),
        Some(2147483647)
    );
    assert_eq!(
        parse_duration("P178956970Y").map(|d| d.mon),
        Some(2147483640)
    );
    if cfg!(windows) {
        // The next digit trips `num > LONG_MAX / 10` (date.c:1001), and the
        // year trips `num > LONG_MAX / 12` (date.c:1039).
        assert_eq!(parse_duration("P2147483648D"), None);
        assert_eq!(parse_duration("P100000000000D"), None);
        assert_eq!(parse_duration("P999999999999999999D"), None);
        assert_eq!(parse_duration("P178956971Y"), None);
        // seconds fold into days: `dur->day > LONG_MAX - days` (date.c:1072).
        assert_eq!(parse_duration("PT100000000000S"), None);
    } else {
        // LP64 `long`: the judge answers all of these; the difftest case
        // `own/exslt-date-extremes` pins each line.
        assert_eq!(
            parse_duration("P2147483648D").map(|d| d.day),
            Some(2147483648)
        );
        assert_eq!(
            parse_duration("P100000000000D").map(|d| d.day),
            Some(100000000000)
        );
        assert_eq!(
            parse_duration("P999999999999999999D").map(|d| d.day),
            Some(999999999999999999)
        );
        assert_eq!(
            parse_duration("P178956971Y").map(|d| d.mon),
            Some(2147483652)
        );
        // seconds fold into days: 100000000000 s = 1157407 days + 35200 s.
        let d = parse_duration("PT100000000000S").unwrap();
        assert_eq!(d.day, 1157407);
        assert_eq!(d.sec, 35200.0);
        // the digit guard's exact boundary: LONG_MAX itself parses (the
        // guard compares BEFORE the multiply, date.c:1001-1006), one more
        // digit trips it.
        assert_eq!(
            parse_duration("P9223372036854775807D").map(|d| d.day),
            Some(i64::MAX)
        );
        assert_eq!(parse_duration("P92233720368547758070D"), None);
    }
}

/// `_exsltDateAdd` (date.c:1569): the carry guard is `YEAR_MAX - carry` /
/// `YEAR_MIN - carry`, and the day loop stops AT those years (:1620, :1634) —
/// both against the platform's `YEAR_MAX`/`YEAR_MIN`.
#[test]
fn date_add_year_bounds_follow_the_platform_long() {
    // 2147483639 is the largest year the parse accepts on BOTH platforms.
    let dt = parse_date("2147483639-01-01").unwrap();
    // +8 years lands exactly on YEAR_MAX on both platforms.
    assert_eq!(
        date_add(&dt, &parse_duration("P8Y").unwrap()).map(|d| (d.year, d.mon, d.day)),
        Some((2147483647, 1, 1))
    );
    // the day loop: 2952 days lands on 2147483647-12-31 on both.
    let dt = parse_date("2147483639-12-01").unwrap();
    assert_eq!(
        date_add(&dt, &parse_duration("P2952D").unwrap()).map(|d| (d.year, d.mon, d.day)),
        Some((2147483647, 12, 31))
    );
    if cfg!(windows) {
        // +100 years trips `dt.year > YEAR_MAX - carry`.
        let dt = parse_date("2147483639-01-01").unwrap();
        assert_eq!(date_add(&dt, &parse_duration("P100Y").unwrap()), None);
        // one more day would have to cross the YEAR_MAX seam → NULL.
        let dt = parse_date("2147483639-12-01").unwrap();
        assert_eq!(date_add(&dt, &parse_duration("P2953D").unwrap()), None);
        // the negative seam: YEAR_MIN = -2147483647. The C's sign goes
        // BEFORE the 'P', date.c:962-968, so "-P100Y" and not "P-100Y".
        let dt = parse_date("-2147483639-01-01").unwrap();
        assert_eq!(date_add(&dt, &parse_duration("-P100Y").unwrap()), None);
        let dt = parse_date("-2147483638-01-01").unwrap();
        // 1000 days stops short (internal year -2147483640; the formatter
        // prints -(y)+1 for y <= 0, date.c:251-255 → "-2147483641").
        assert_eq!(
            date_add(&dt, &parse_duration("-P1000D").unwrap()).map(|d| d.year),
            Some(-2147483640)
        );
        // 3500 walks the loop onto YEAR_MIN, where date.c:1620 returns NULL.
        assert_eq!(date_add(&dt, &parse_duration("-P3500D").unwrap()), None);
    } else {
        // LP64: the seams move to ±2^63-scale years, so every shape the
        // 32-bit side rejected now answers — the judge pins each line via
        // `own/exslt-date-extremes`. Parse "-N" stores -N+1 (continuous,
        // date.c:222-224), and the formatter prints -(y)+1 for y <= 0
        // (date.c:251-255), so the judge's "-2147483739-01-01" is internal
        // year -2147483738.
        let dt = parse_date("2147483639-01-01").unwrap();
        assert_eq!(
            date_add(&dt, &parse_duration("P100Y").unwrap()).map(|d| (d.year, d.mon, d.day)),
            Some((2147483739, 1, 1))
        );
        let dt = parse_date("2147483639-12-01").unwrap();
        assert_eq!(
            date_add(&dt, &parse_duration("P2953D").unwrap()).map(|d| (d.year, d.mon, d.day)),
            Some((2147483648, 1, 1))
        );
        let dt = parse_date("-2147483639-01-01").unwrap();
        assert_eq!(
            date_add(&dt, &parse_duration("-P100Y").unwrap()).map(|d| (d.year, d.mon, d.day)),
            Some((-2147483738, 1, 1))
        );
        assert_eq!(
            date_add(&dt, &parse_duration("-P8Y").unwrap()).map(|d| (d.year, d.mon, d.day)),
            Some((-2147483646, 1, 1))
        );
        let dt = parse_date("-2147483638-01-01").unwrap();
        assert_eq!(
            date_add(&dt, &parse_duration("-P1000D").unwrap()).map(|d| (d.year, d.mon, d.day)),
            Some((-2147483640, 4, 6))
        );
        assert_eq!(
            date_add(&dt, &parse_duration("-P3500D").unwrap()).map(|d| (d.year, d.mon, d.day)),
            Some((-2147483647, 6, 2))
        );
    }
}

/// `_exsltDateAddDurCalc` (date.c:1752-1776): the month/day guards and the
/// `ret->day == LONG_MAX` check on a seconds carry — both against the
/// platform's `long`.
#[test]
fn add_dur_calc_bounds_follow_the_platform_long() {
    assert!(add_dur_calc(
        &mut create_duration(),
        &parse_duration("P2147483646D").unwrap(),
        &parse_duration("P1D").unwrap()
    ));
    assert!(add_dur_calc(
        &mut create_duration(),
        &parse_duration("P2147483645DT50000S").unwrap(),
        &parse_duration("P1DT50000S").unwrap()
    ));
    if cfg!(windows) {
        // the day sum would land exactly on LONG_MAX → the day guard rejects.
        assert!(!add_dur_calc(
            &mut create_duration(),
            &parse_duration("P2147483647D").unwrap(),
            &parse_duration("P1D").unwrap()
        ));
        // the day sum lands exactly on LONG_MAX and a seconds carry would
        // push it past → the C's `ret->day == LONG_MAX` returns 0.
        assert!(!add_dur_calc(
            &mut create_duration(),
            &parse_duration("P2147483646DT50000S").unwrap(),
            &parse_duration("P1DT50000S").unwrap()
        ));
    } else {
        // LP64: the guards move to i64::MAX, so both 32-bit rejections now
        // answer — the judge pins them via `own/exslt-date-extremes`
        // (adddur-over / adddur-sc).
        let mut ret = create_duration();
        assert!(add_dur_calc(
            &mut ret,
            &parse_duration("P2147483647D").unwrap(),
            &parse_duration("P1D").unwrap()
        ));
        assert_eq!(ret.day, 2147483648);
        let mut ret = create_duration();
        assert!(add_dur_calc(
            &mut ret,
            &parse_duration("P2147483646DT50000S").unwrap(),
            &parse_duration("P1DT50000S").unwrap()
        ));
        // the seconds carry pushes the day to 2147483648, nowhere near
        // i64::MAX, and 100000 s - 86400 s = 13600 s = 3H46M40S.
        assert_eq!((ret.day, ret.sec), (2147483648, 13600.0));
    }
}

/// `_exsltDateDifference` (date.c:1706, :1716): `LONG_MAX / 24` for the
/// month branch and `LONG_MAX / 731` for the day branch, compared against
/// the YEAR itself (C truncates toward zero, so the negative bounds mirror).
#[test]
fn date_difference_bounds_follow_the_platform_long() {
    // day branch: 2937734 is the last accepted year on BOTH platforms.
    assert_eq!(
        difference("2937734-01-01", "2000-01-01"),
        DateResult::Str("-P1072254826D".into())
    );
    // month branch: 89478484 is accepted on both.
    assert_eq!(
        difference("89478484", "2000"),
        DateResult::Str("-P89476484Y".into())
    );
    if cfg!(windows) {
        assert_eq!(LONG_MAX / 24, 89478485);
        assert_eq!(LONG_MIN / 24, -89478485);
        assert_eq!(LONG_MAX / 731, 2937734);
        assert_eq!(LONG_MIN / 731, -2937734);
        assert_eq!(
            difference("2937735-01-01", "2000-01-01"),
            DateResult::Str(String::new())
        );
        assert_eq!(
            difference("89478485-01-01", "2000-01-01"),
            DateResult::Str(String::new())
        );
        assert_eq!(
            difference("-89478485-01-01", "2000-01-01"),
            DateResult::Str(String::new())
        );
        // month branch (xs:gYear / xs:gYearMonth): 89478485 is rejected.
        assert_eq!(
            difference("89478485", "2000"),
            DateResult::Str(String::new())
        );
        assert_eq!(
            difference("89478485-01", "2000-01"),
            DateResult::Str(String::new())
        );
    } else {
        assert_eq!(LONG_MAX / 24, 384307168202282325);
        assert_eq!(LONG_MIN / 24, -384307168202282325);
        assert_eq!(LONG_MAX / 731, 12617472006641280);
        assert_eq!(LONG_MIN / 731, -12617472006641280);
        // The years the 32-bit side rejected now answer — the judge pins
        // each line via `own/exslt-date-extremes`.
        assert_eq!(
            difference("2937735-01-01", "2000-01-01"),
            DateResult::Str("-P1072255191D".into())
        );
        assert_eq!(
            difference("89478485-01-01", "2000-01-01"),
            DateResult::Str("-P32680615074D".into())
        );
        assert_eq!(
            difference("-89478485-01-01", "2000-01-01"),
            DateResult::Str("P32682075678D".into())
        );
        assert_eq!(
            difference("89478485", "2000"),
            DateResult::Str("-P89476485Y".into())
        );
        assert_eq!(
            difference("89478485-01", "2000-01"),
            DateResult::Str("-P89476485Y".into())
        );
    }
}

/// `_exsltDateParseGYear` (date.c:206-212): `dt->year >= YEAR_MAX / 10` is
/// checked BEFORE each digit, so the platform's `YEAR_MAX` bounds the year.
#[test]
fn parse_gyear_bound_follows_the_platform_long() {
    assert_eq!(
        parse_date("1234567890-01-01").map(|d| d.year),
        Some(1234567890)
    );
    assert_eq!(
        parse_date("2147483639-01-01").map(|d| d.year),
        Some(2147483639)
    );
    if cfg!(windows) {
        assert_eq!(YEAR_MAX / 10, 214748364);
        // the guard trips as soon as the running year reaches 214748364, so
        // "2147483647" (10 digits) is REJECTED even though it fits in a `long`.
        assert_eq!(parse_date("2147483647-01-01"), None);
        assert_eq!(parse_date("12345678901-01-01"), None);
    } else {
        assert_eq!(YEAR_MAX / 10, 922337203685477580);
        // 11-digit years parse; the guard only trips at 922337203685477580,
        // so 19-digit years below 9223372036854775799 parse (the judge pins
        // "12345678901-01-01" via `own/exslt-date-extremes`).
        assert_eq!(
            parse_date("12345678901-01-01").map(|d| d.year),
            Some(12345678901)
        );
        assert_eq!(
            parse_date("9223372036854775799-01-01").map(|d| d.year),
            Some(9223372036854775799)
        );
        // one digit more: the running year hits the guard before the last
        // digit → rejected.
        assert_eq!(parse_date("9223372036854775800-01-01"), None);
        assert_eq!(parse_date("12345678901234567890-01-01"), None);
    }
}
