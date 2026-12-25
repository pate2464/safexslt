//! What must hold for every number and every pattern of `format-number()`, tried on many random ones. The seeds are fixed,
//! so a failure can be repeated.

use crate::compile::DecimalFormat;
use crate::numbers::format_number_conversion;

/// How many patterns every test tries.
const TRIES: u64 = 20_000;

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

    fn number(&mut self) -> f64 {
        let whole = 10u64.pow(self.below(10) as u32);
        self.below(whole) as f64 + self.below(1_000_000) as f64 / 1e6
    }

    /// Text without a meaning in a pattern, with characters of one to four bytes.
    fn words(&mut self) -> String {
        const PIECES: [&str; 8] = [
            "a",
            " ",
            "(",
            "$",
            "\u{a3}",
            "\u{20ac}",
            "\u{3000}",
            "\u{1f600}",
        ];
        (0..self.below(4))
            .map(|_| PIECES[self.below(8) as usize])
            .collect()
    }
}

fn format(pattern: &str, number: f64) -> String {
    format_number_conversion(&DecimalFormat::default(), pattern, number)
}

#[test]
fn text_around_the_number_is_kept() {
    let mut random = Random(1);
    for _ in 0..TRIES {
        let [before, after, minus, end] = [(); 4].map(|()| random.words());
        let number = random.number() + 1.0;
        let bare = format("#,##0.00", number);
        let positive = format!("{before}#,##0.00{after}");
        assert_eq!(format(&positive, number), format!("{before}{bare}{after}"));
        assert_eq!(
            format(&positive, -number),
            format!("-{before}{bare}{after}")
        );
        let both = format!("{positive};{minus}#{end}");
        assert_eq!(format(&both, number), format!("{before}{bare}{after}"));
        assert_eq!(
            format(&both, -number),
            format!("{minus}{bare}{end}"),
            "{both}"
        );
    }
}

#[test]
fn digits_and_groups_are_as_the_pattern_says() {
    let mut random = Random(2);
    for _ in 0..TRIES {
        let (least, most, group) = (
            random.below(7) as usize,
            random.below(4) as usize,
            random.below(4) as usize + 1,
        );
        let whole = random.below(6) as usize + 1;
        let pattern = format!(
            "#,{}.{}{}",
            "0".repeat(group),
            "0".repeat(least),
            "#".repeat(most)
        );
        let number = random.number();
        let text = format(&pattern, number);
        let (left, right) = text.split_once('.').unwrap_or((&text, ""));
        assert!(
            (least..=least + most).contains(&right.len()),
            "{pattern} {text}"
        );
        let groups: Vec<&str> = left.split(',').collect();
        assert!(
            groups[1..].iter().all(|g| g.len() == group),
            "{pattern} {text}"
        );
        assert!((1..=group).contains(&groups[0].len()), "{pattern} {text}");
        let back: f64 = text.replace(',', "").trim_end_matches('.').parse().unwrap();
        let step = 0.1f64.powi((least + most) as i32);
        assert!(
            (back - number).abs() <= step * 0.5 + number * 1e-14,
            "{pattern} {number} {text}"
        );
        // Leading zeros fill the number up.
        let filled = format(&"0".repeat(whole), number);
        assert_eq!(filled, format!("{:0whole$}", (number + 0.5).floor()));
    }
}

#[test]
fn percent_and_permille_multiply() {
    let mut random = Random(3);
    for _ in 0..TRIES {
        let number = random.below(1_000_000) as f64;
        assert_eq!(format("0%", number), format!("{}%", number * 100.0));
        assert_eq!(
            format("0\u{2030}", -number - 1.0),
            format!("-{}\u{2030}", (number + 1.0) * 1000.0)
        );
    }
}

#[test]
fn any_pattern_gives_an_answer() {
    const PIECES: [&str; 14] = [
        "#",
        "0",
        "0",
        "#",
        ",",
        ".",
        ";",
        "%",
        "\u{2030}",
        "-",
        "'",
        "x",
        "\u{a4}",
        "\u{1f600}",
    ];
    let mut random = Random(4);
    for _ in 0..TRIES {
        let pattern: String = (0..random.below(12))
            .map(|_| PIECES[random.below(14) as usize])
            .collect();
        let bits = f64::from_bits(random.next());
        let numbers = [random.number(), -random.number(), bits];
        // Most of the patterns are wrong, which is reported each time.
        crate::stderr::capture(|| numbers.map(|number| format(&pattern, number)));
        let special = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];
        let (texts, _) = crate::stderr::capture(|| special.map(|number| format(&pattern, number)));
        assert_eq!(texts, ["NaN", "Infinity", "-Infinity"]);
    }
}
