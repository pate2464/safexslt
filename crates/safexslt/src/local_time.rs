//! How far the clock on the wall is from UTC. The standard library doesn't know it.

use chrono::{Local, Offset, TimeZone};

/// The seconds to add to UTC at `secs` (since 1970) for the time zone of the user.
pub(crate) fn offset(secs: i64) -> i64 {
    if let Some(tz) = std::env::var_os("TZ") {
        let tz = tz.to_string_lossy();
        if cfg!(windows) {
            if !tz.is_empty() {
                return tz_offset(tz.as_bytes(), secs);
            }
        } else if !names_a_zone(&tz) {
            return 0;
        }
    }
    let local = Local.timestamp_opt(secs, 0).single();
    local.map_or(0, |local| local.offset().fix().local_minus_utc().into())
}

/// Whether the C library of Linux finds something in this `TZ`. If not it takes UTC, where `chrono` would take the
/// zone of the system.
fn names_a_zone(tz: &str) -> bool {
    let name = tz.strip_prefix(':').unwrap_or(tz);
    if name.is_empty() {
        return false;
    }
    let folder = std::path::Path::new("/usr/share/zoneinfo");
    // A rule such as `EST5EDT` has a number in it.
    folder.join(name).is_file() || name.bytes().any(|b| b.is_ascii_digit())
}

/// What the C runtime of Windows reads in the variable `TZ`: three characters of a name, the hours to add to get
/// UTC, and maybe minutes and seconds. Anything after them means daylight saving time by the rules of the USA.
/// So `EST5EDT` works and `Europe/Rome` is UTC, with an hour more in summer.
fn tz_offset(tz: &[u8], secs: i64) -> i64 {
    let mut rest = tz.get(3..).unwrap_or_default();
    let negative = rest.first() == Some(&b'-');
    if negative {
        rest = &rest[1..];
    }
    // `atol` skips blanks in front of the number, but the reader stops there.
    let spaces = rest.iter().take_while(|b| b.is_ascii_whitespace()).count();
    let mut west = number(rest[spaces..].strip_prefix(b"+").unwrap_or(&rest[spaces..])) * 3600;
    let digit = |b: &u8| *b == b'+' || b.is_ascii_digit();
    rest = &rest[rest.iter().take_while(|b| digit(b)).count()..];
    for unit in [60, 1] {
        let Some(part) = rest.strip_prefix(b":") else {
            break;
        };
        west += number(part) * unit;
        rest = &part[part.iter().take_while(|b| b.is_ascii_digit()).count()..];
    }
    let standard = if negative { west } else { -west };
    let summer = !rest.is_empty() && us_summer(secs + standard);
    standard + if summer { 3600 } else { 0 }
}

/// The digits at the start of `text`.
fn number(text: &[u8]) -> i64 {
    let digits = text.iter().take_while(|b| b.is_ascii_digit()).take(9);
    digits.fold(0, |n, b| n * 10 + i64::from(b - b'0'))
}

/// Whether it is summer time in the USA at this standard time: from the second Sunday in March to the first one in
/// November, both at two o'clock (three in summer time).
fn us_summer(local: i64) -> bool {
    use chrono::{DateTime, Datelike, NaiveDate, Weekday};
    let Some(now) = DateTime::from_timestamp(local, 0) else {
        return false;
    };
    let sunday = |month, nth, hour| {
        let day = NaiveDate::from_weekday_of_month_opt(now.year(), month, Weekday::Sun, nth)?;
        Some(day.and_hms_opt(hour, 0, 0)?.and_utc())
    };
    // The end is given in summer time, an hour later than the standard time that `now` is.
    match (sunday(3, 2, 2), sunday(11, 1, 1)) {
        (Some(start), Some(end)) => start <= now && now < end,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-25 and 2026-07-01, noon in UTC.
    const WINTER: i64 = 1_798_200_000;
    const SUMMER: i64 = 1_782_907_200;

    #[test]
    fn the_variable_of_the_c_runtime() {
        let hours = |tz: &str| tz_offset(tz.as_bytes(), WINTER) as f64 / 3600.0;
        assert_eq!(hours("UTC0"), 0.0);
        assert_eq!(hours("EST5EDT"), -5.0);
        assert_eq!(hours("CET-1CEST"), 1.0);
        assert_eq!(hours("IST-5:30"), 5.5);
        assert_eq!(hours("NST3:30NDT"), -3.5);
        assert_eq!(hours("ABC+3"), -3.0);
        assert_eq!(hours("ABC 5"), -5.0);
        assert_eq!(hours("Europe/Rome"), 0.0);
        assert_eq!(hours("AB"), 0.0);
        assert_eq!(tz_offset(b"ABC12:15:30DEF", WINTER), -44_130);
    }

    #[test]
    fn a_second_name_means_summer_time() {
        assert_eq!(tz_offset(b"EST5EDT", SUMMER), -4 * 3600);
        assert_eq!(tz_offset(b"EST5", SUMMER), -5 * 3600);
        assert_eq!(tz_offset(b"Europe/Rome", SUMMER), 3600);
    }

    #[test]
    fn summer_time_starts_and_ends_at_two() {
        // 2026-03-08 and 2026-11-01, in standard time.
        let start = 1_772_935_200;
        let end = 1_793_494_800;
        assert_eq!([start - 1, start].map(us_summer), [false, true]);
        assert_eq!([end - 1, end].map(us_summer), [true, false]);
    }

    #[test]
    fn a_zone_that_nobody_knows() {
        assert!(!names_a_zone(""));
        assert!(!names_a_zone(":"));
        assert!(!names_a_zone("No/Such_Zone"));
        assert!(names_a_zone("<+03>-3"));
    }

    #[test]
    fn the_offset_is_less_than_a_day() {
        assert!(offset(WINTER).abs() < 86_400);
    }
}
