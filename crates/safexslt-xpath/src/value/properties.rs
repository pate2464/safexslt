//! What must hold for every number, tried on many random ones. The seeds are fixed, so a failure can be repeated.

use super::{format_number, parse_number};

/// How many numbers every test tries.
const TRIES: u64 = 50_000;

/// A small generator (SplitMix64), so that the tests need no crate for it.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, end: u64) -> u64 {
        self.next() % end
    }

    /// A number of any size, from any bits, that is neither infinite nor NaN.
    fn any_number(&mut self) -> f64 {
        loop {
            let number = f64::from_bits(self.next());
            if number.is_finite() {
                return number;
            }
        }
    }

    /// A number as documents have them: up to nine digits in front of the point and up to nine behind it.
    fn plain_number(&mut self) -> f64 {
        let digits = self.below(10) as i32;
        let whole = 10u64.pow(self.below(10) as u32);
        let number = self.below(whole) as f64;
        number + self.below(1_000_000_000) as f64 / 1e9 / 10f64.powi(digits)
    }
}

fn close(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= a.abs() * 2e-14
}

#[test]
fn a_number_survives_the_way_through_its_text() {
    let mut random = Random(1);
    for _ in 0..TRIES {
        for number in [random.any_number(), random.plain_number()] {
            // Smaller ones have fewer digits, and 10 to the power of their exponent is no number any more.
            if number != 0.0 && number.abs() < 1e-290 {
                continue;
            }
            let text = format_number(number);
            let back = parse_number(&text);
            // The largest numbers are rounded up to infinity.
            assert!(
                close(number, back) || number.abs() > 1.797e308,
                "{number:e} {text} {back:e}"
            );
        }
    }
}

#[test]
fn whole_numbers_are_written_with_all_digits() {
    let mut random = Random(2);
    for _ in 0..TRIES {
        let number = random.next() as i32 >> random.below(32);
        assert_eq!(format_number(number.into()), number.to_string());
        assert_eq!(parse_number(&number.to_string()), f64::from(number));
    }
}

#[test]
fn the_text_of_a_number_has_one_shape() {
    let mut random = Random(3);
    for _ in 0..TRIES {
        for number in [random.any_number(), random.plain_number()] {
            let text = format_number(number);
            if number != 0.0 {
                let other = format_number(-number);
                assert_eq!(
                    text.trim_start_matches('-'),
                    other.trim_start_matches('-'),
                    "{number:e}"
                );
                assert_ne!(text.starts_with('-'), other.starts_with('-'), "{number:e}");
            }
            let plain = text.trim_start_matches('-');
            let (digits, exponent) = plain.split_once('e').unwrap_or((plain, "+00"));
            let (whole, fraction) = digits.split_once('.').unwrap_or((digits, "1"));
            let all_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
            assert!(all_digits(whole) && all_digits(fraction), "{text}");
            assert!(whole == "0" || !whole.starts_with('0'), "{text}");
            assert!(!fraction.ends_with('0'), "{text}");
            assert!(
                exponent.starts_with(['+', '-'])
                    && exponent.len() >= 3
                    && all_digits(&exponent[1..]),
                "{text}"
            );
        }
    }
}

#[test]
fn a_decimal_text_is_read_as_the_nearest_number_or_next_to_it() {
    let mut random = Random(4);
    for _ in 0..TRIES {
        let size = random.below(16) as u32 + 1;
        let whole = random.below(10u64.pow(size));
        let width = random.below(18) as usize + 1;
        let fraction = random.below(10u64.pow(width as u32));
        let text = format!("{whole}.{fraction:0width$}");
        let exact: f64 = text.parse().unwrap();
        let number = parse_number(&text);
        assert!((number - exact).abs() <= exact * 1e-15, "{text} {number:e}");
        assert_eq!(parse_number(&format!(" \t-{text}\n")), -number, "{text}");
        assert!(parse_number(&format!("+{text}")).is_nan(), "{text}");
        assert!(parse_number(&format!("{text}x")).is_nan(), "{text}");
    }
}

#[test]
fn any_text_can_be_asked_for_its_number() {
    const PIECES: [&str; 12] = [
        "0", "7", "99", ".", "-", "+", "e", "E", " ", "\n", "x", "\u{e9}",
    ];
    let mut random = Random(5);
    for _ in 0..TRIES {
        let text: String = (0..random.below(9))
            .map(|_| PIECES[random.below(12) as usize])
            .collect();
        let number = parse_number(&text);
        // Blanks around it change nothing.
        let wider = parse_number(&format!("\r {text}\t "));
        assert!(
            number == wider || (number.is_nan() && wider.is_nan()),
            "{text:?}"
        );
    }
}
