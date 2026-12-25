//! C `printf` formatting for the variadic functions a host calls.
//!
//! `xsltTransformError` and the default message handlers take a C format and its
//! arguments (xsltutils.c:574-584, :750-784). Our library has no C runtime of its own
//! to hand them to, so the conversions of the C standard are done here, into bytes:
//! a host's text need not be UTF-8.

use core::ffi::{CStr, VaList, c_char, c_int, c_long, c_uint, c_ulong, c_void};

/// One conversion specification: `%[flags][width][.precision][length]type`.
#[derive(Default)]
struct Spec {
    left: bool,
    plus: bool,
    space: bool,
    alternate: bool,
    zero: bool,
    width: usize,
    precision: Option<usize>,
    length: Length,
}

/// The size of an integer argument.
#[derive(Default, Clone, Copy, PartialEq)]
enum Length {
    Char,
    Short,
    #[default]
    Int,
    Long,
    /// `long long`, `size_t`, `intmax_t` and `ptrdiff_t`: 64 bits on every system we build for.
    Wide,
}

/// The longest field a format may ask for; a larger one is a broken format, not a wish.
const MAX_FIELD: usize = 1 << 20;

/// Format `fmt` with the arguments in `args`, like `vsprintf`.
///
/// `%n` consumes its argument and writes nothing; an unknown conversion is copied.
///
/// # Safety
///
/// `fmt` is a live C string and `args` holds what its conversions name, as for `vprintf`.
pub(crate) unsafe fn format(fmt: *const c_char, args: &mut VaList<'_>) -> Vec<u8> {
    let mut out = Vec::new();
    if fmt.is_null() {
        return out;
    }
    // SAFETY: the caller's contract.
    let fmt = unsafe { CStr::from_ptr(fmt) }.to_bytes();
    let mut at = 0;
    while at < fmt.len() {
        if fmt[at] != b'%' {
            out.push(fmt[at]);
            at += 1;
            continue;
        }
        let start = at;
        at += 1;
        // SAFETY: a `*` field takes an int, which the caller's contract promises.
        let spec = unsafe { parse_spec(fmt, &mut at, args) };
        let Some(&kind) = fmt.get(at) else {
            out.extend_from_slice(&fmt[start..]);
            break;
        };
        at += 1;
        // SAFETY: each arm reads the argument type its conversion names (the contract).
        unsafe {
            match kind {
                b'%' => out.push(b'%'),
                b'd' | b'i' => {
                    let value = next_signed(args, spec.length);
                    integer(&mut out, &spec, value.unsigned_abs(), value < 0, 10, false);
                }
                b'u' | b'x' | b'X' | b'o' => {
                    let value = next_unsigned(args, spec.length);
                    let radix = match kind {
                        b'u' => 10,
                        b'o' => 8,
                        _ => 16,
                    };
                    let spec = Spec {
                        plus: false,
                        space: false,
                        ..spec
                    };
                    integer(&mut out, &spec, value, false, radix, kind == b'X');
                }
                b'c' => {
                    let value = args.next_arg::<c_int>();
                    pad(&mut out, &spec, b"", &[value as u8], false);
                }
                b's' => {
                    let ptr = args.next_arg::<*const c_char>();
                    pad(&mut out, &spec, b"", string(ptr, spec.precision), false);
                }
                b'p' => {
                    let ptr = args.next_arg::<*const c_void>() as usize;
                    let text = if cfg!(windows) {
                        format!("{ptr:016X}")
                    } else if ptr == 0 {
                        "(nil)".to_string()
                    } else {
                        format!("{ptr:#x}")
                    };
                    pad(&mut out, &spec, b"", text.as_bytes(), false);
                }
                b'f' | b'F' | b'e' | b'E' | b'g' | b'G' => {
                    let value = args.next_arg::<f64>();
                    float(&mut out, &spec, value, kind);
                }
                b'n' => {
                    // Writing through a pointer from a format is how such formats get abused.
                    let _ = args.next_arg::<*mut c_void>();
                }
                _ => out.extend_from_slice(&fmt[start..at]),
            }
        }
    }
    out
}

/// Read flags, width, precision and length; `at` ends on the conversion letter.
///
/// # Safety
///
/// `args` holds an int for every `*`.
unsafe fn parse_spec(fmt: &[u8], at: &mut usize, args: &mut VaList<'_>) -> Spec {
    let mut spec = Spec::default();
    while let Some(&flag) = fmt.get(*at) {
        match flag {
            b'-' => spec.left = true,
            b'+' => spec.plus = true,
            b' ' => spec.space = true,
            b'#' => spec.alternate = true,
            b'0' => spec.zero = true,
            _ => break,
        }
        *at += 1;
    }
    // SAFETY: the caller's contract.
    let width = unsafe { number(fmt, at, args) };
    // A negative `*` width means the `-` flag.
    spec.left |= width < 0;
    spec.width = (width.unsigned_abs() as usize).min(MAX_FIELD);
    if fmt.get(*at) == Some(&b'.') {
        *at += 1;
        // SAFETY: the caller's contract. A negative precision counts as none given.
        let precision = unsafe { number(fmt, at, args) };
        spec.precision = usize::try_from(precision).ok().map(|p| p.min(MAX_FIELD));
    }
    while let Some(&letter) = fmt.get(*at) {
        spec.length = match (letter, spec.length) {
            (b'h', Length::Short) => Length::Char,
            (b'h', _) => Length::Short,
            (b'l', Length::Long) => Length::Wide,
            (b'l', _) => Length::Long,
            (b'z' | b'j' | b't' | b'q', _) => Length::Wide,
            _ => break,
        };
        *at += 1;
    }
    spec
}

/// A decimal number in the format, or the int argument a `*` stands for.
///
/// # Safety
///
/// `args` holds an int when the format has a `*` here.
unsafe fn number(fmt: &[u8], at: &mut usize, args: &mut VaList<'_>) -> c_int {
    if fmt.get(*at) == Some(&b'*') {
        *at += 1;
        // SAFETY: the caller's contract.
        return unsafe { args.next_arg::<c_int>() };
    }
    let mut value: c_int = 0;
    while let Some(digit) = fmt.get(*at).filter(|b| b.is_ascii_digit()) {
        value = value
            .saturating_mul(10)
            .saturating_add(c_int::from(digit - b'0'));
        *at += 1;
    }
    value
}

/// The next signed integer argument, cut to the size its length names.
///
/// # Safety
///
/// `args` holds an integer of that length.
unsafe fn next_signed(args: &mut VaList<'_>, length: Length) -> i64 {
    // SAFETY: the caller's contract; char and short arrive promoted to int.
    unsafe {
        match length {
            Length::Char => i64::from(args.next_arg::<c_int>() as i8),
            Length::Short => i64::from(args.next_arg::<c_int>() as i16),
            Length::Int => i64::from(args.next_arg::<c_int>()),
            #[allow(clippy::useless_conversion)] // `long` has 32 bits on Windows only
            Length::Long => i64::from(args.next_arg::<c_long>()),
            Length::Wide => args.next_arg::<i64>(),
        }
    }
}

/// The next unsigned integer argument, cut to the size its length names.
///
/// # Safety
///
/// `args` holds an integer of that length.
unsafe fn next_unsigned(args: &mut VaList<'_>, length: Length) -> u64 {
    // SAFETY: the caller's contract; char and short arrive promoted to int.
    unsafe {
        match length {
            Length::Char => u64::from(args.next_arg::<c_uint>() as u8),
            Length::Short => u64::from(args.next_arg::<c_uint>() as u16),
            Length::Int => u64::from(args.next_arg::<c_uint>()),
            #[allow(clippy::useless_conversion)] // `long` has 32 bits on Windows only
            Length::Long => u64::from(args.next_arg::<c_ulong>()),
            Length::Wide => args.next_arg::<u64>(),
        }
    }
}

/// The bytes of a `%s` argument: at most `precision`, which need no closing NUL then.
///
/// # Safety
///
/// `ptr` is NULL, a live C string, or `precision` readable bytes.
unsafe fn string<'a>(ptr: *const c_char, precision: Option<usize>) -> &'a [u8] {
    if ptr.is_null() {
        // glibc, macOS and Windows all print this for a NULL string.
        let text = b"(null)";
        return &text[..precision.unwrap_or(text.len()).min(text.len())];
    }
    // SAFETY: the caller's contract; the scan stops at the precision or the NUL.
    unsafe {
        let mut len = 0;
        while precision.is_none_or(|p| len < p) && *ptr.add(len) != 0 {
            len += 1;
        }
        core::slice::from_raw_parts(ptr.cast::<u8>(), len)
    }
}

/// The sign character a signed conversion puts in front.
fn sign(spec: &Spec, negative: bool) -> &'static [u8] {
    match (negative, spec.plus, spec.space) {
        (true, _, _) => b"-",
        (_, true, _) => b"+",
        (_, _, true) => b" ",
        _ => b"",
    }
}

/// Write an integer conversion.
fn integer(out: &mut Vec<u8>, spec: &Spec, value: u64, negative: bool, radix: u32, upper: bool) {
    let mut digits = match radix {
        8 => format!("{value:o}"),
        16 if upper => format!("{value:X}"),
        16 => format!("{value:x}"),
        _ => value.to_string(),
    };
    if spec.precision == Some(0) && value == 0 {
        digits.clear();
    }
    let wanted = spec.precision.unwrap_or(0);
    if digits.len() < wanted {
        digits.insert_str(0, &"0".repeat(wanted - digits.len()));
    }
    let mut prefix = sign(spec, negative);
    if spec.alternate {
        match radix {
            16 if value != 0 => prefix = if upper { b"0X" } else { b"0x" },
            8 if !digits.starts_with('0') => digits.insert(0, '0'),
            _ => {}
        }
    }
    // A precision switches the 0 flag off.
    pad(
        out,
        spec,
        prefix,
        digits.as_bytes(),
        spec.precision.is_none(),
    );
}

/// Write a floating-point conversion.
fn float(out: &mut Vec<u8>, spec: &Spec, value: f64, kind: u8) {
    let upper = kind.is_ascii_uppercase();
    let prefix = sign(spec, value.is_sign_negative() && !value.is_nan());
    let magnitude = value.abs();
    let precision = spec.precision.unwrap_or(6);
    let mut text = if !magnitude.is_finite() {
        if magnitude.is_nan() { "nan" } else { "inf" }.to_string()
    } else {
        match kind.to_ascii_lowercase() {
            b'f' => fixed(magnitude, precision, spec.alternate),
            b'e' => exponent(magnitude, precision, spec.alternate).0,
            _ => general(magnitude, precision.max(1), spec.alternate),
        }
    };
    if upper {
        text.make_ascii_uppercase();
    }
    pad(out, spec, prefix, text.as_bytes(), magnitude.is_finite());
}

/// `%f`: a fixed number of decimals.
fn fixed(value: f64, precision: usize, point: bool) -> String {
    let mut text = format!("{value:.precision$}");
    if precision == 0 && point {
        text.push('.');
    }
    text
}

/// `%e`: one digit, the decimals, and an exponent of two digits or more; also that exponent.
fn exponent(value: f64, precision: usize, point: bool) -> (String, i32) {
    let text = format!("{value:.precision$e}");
    let (digits, power) = text.split_once('e').unwrap_or((&text, "0"));
    let power: i32 = power.parse().unwrap_or(0);
    let dot = if precision == 0 && point { "." } else { "" };
    let sign = if power < 0 { '-' } else { '+' };
    (format!("{digits}{dot}e{sign}{:02}", power.abs()), power)
}

/// `%g`: whichever of the two is shorter, without trailing zeros.
fn general(value: f64, digits: usize, keep_zeros: bool) -> String {
    // The rounded exponent decides: 999999.5 has six digits and an exponent of 6.
    let (scientific, power) = exponent(value, digits - 1, keep_zeros);
    let scientific_wins = power < -4 || power >= digits as i32;
    let text = if scientific_wins {
        scientific
    } else {
        let decimals = (digits as i32 - 1 - power).max(0) as usize;
        fixed(value, decimals, keep_zeros)
    };
    if keep_zeros {
        return text;
    }
    let (mantissa, tail) = match text.find('e') {
        Some(at) => text.split_at(at),
        None => (text.as_str(), ""),
    };
    if !mantissa.contains('.') {
        return text;
    }
    let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
    format!("{mantissa}{tail}")
}

/// Write `prefix` and `body` in the field's width.
fn pad(out: &mut Vec<u8>, spec: &Spec, prefix: &[u8], body: &[u8], zeros_allowed: bool) {
    let missing = spec.width.saturating_sub(prefix.len() + body.len());
    let fill = |out: &mut Vec<u8>, byte: u8| out.resize(out.len() + missing, byte);
    if spec.left {
        out.extend_from_slice(prefix);
        out.extend_from_slice(body);
        fill(out, b' ');
    } else if spec.zero && zeros_allowed {
        out.extend_from_slice(prefix);
        fill(out, b'0');
        out.extend_from_slice(body);
    } else {
        fill(out, b' ');
        out.extend_from_slice(prefix);
        out.extend_from_slice(body);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Format through a real variadic call.
    unsafe extern "C" fn render(fmt: *const c_char, out: *mut String, mut args: ...) {
        // SAFETY: every test below passes the arguments its format names.
        unsafe { *out = String::from_utf8_lossy(&format(fmt, &mut args)).into_owned() }
    }

    macro_rules! check {
        ($want:expr, $fmt:expr $(, $arg:expr)*) => {{
            let mut got = String::new();
            // SAFETY: the arguments match the format.
            unsafe { render($fmt.as_ptr(), &raw mut got $(, $arg)*) };
            assert_eq!(got, $want);
        }};
    }

    #[test]
    fn strings_and_characters() {
        let s = c"abc".as_ptr();
        check!("abc|  abc|abc  |ab|%", c"%s|%5s|%-5s|%.2s|%%", s, s, s, s);
        check!(
            "   ab|ab   |x",
            c"%*s|%*s|%c",
            5,
            c"ab".as_ptr(),
            -5,
            c"ab".as_ptr(),
            c_int::from(b'x')
        );
        let null = core::ptr::null::<c_char>();
        check!("(null)|(nu", c"%s|%.3s", null, null);
    }

    #[test]
    fn a_precision_reads_no_further_than_it_says() {
        // No closing NUL behind these two bytes.
        let raw = *b"ok";
        check!("ok", c"%.2s", raw.as_ptr());
    }

    #[test]
    fn integers() {
        check!("-7|   42|42   |-0042", c"%d|%5d|%-5d|%05d", -7, 42, 42, -42);
        check!("+42| 42|007|", c"%+d|% d|%.3d|%.0d", 42, 42, 7, 0);
        check!(
            "ff|FF|0xff|010|0",
            c"%x|%X|%#x|%#o|%#x",
            255,
            255,
            255,
            8,
            0
        );
        check!("  007", c"%05.3d", 7);
        check!("4464|44", c"%hd|%hhd", 70000, 300);
        check!(
            "-9223372036854775808 18446744073709551615",
            c"%lld %zu",
            i64::MIN,
            u64::MAX
        );
        check!("-5 5", c"%ld %lu", -5 as c_long, 5 as c_ulong);
    }

    #[test]
    fn floating_point() {
        check!(
            "1.500000|2.35|-0001.50|2",
            c"%f|%.2f|%08.2f|%.0f",
            1.5,
            2.345,
            -1.5,
            2.5
        );
        check!("1.234568e+04|1.20E-04", c"%e|%.2E", 12345.678, 0.00012);
        check!(
            "0.0001|100000|1e+06|1e-05|0|1e+06",
            c"%g|%g|%g|%g|%g|%g",
            0.0001,
            100000.0,
            1e6,
            1e-5,
            0.0,
            999999.5
        );
        check!(
            "  inf|nan|-inf",
            c"%05f|%g|%f",
            f64::INFINITY,
            f64::NAN,
            f64::NEG_INFINITY
        );
    }

    #[test]
    fn odd_formats_do_no_harm() {
        let mut target: c_int = 77;
        check!("ab", c"a%nb", &raw mut target);
        assert_eq!(target, 77);
        check!("100%", c"100%");
        check!("%y", c"%y");
        check!("5%", c"%d%", 5);
    }
}
