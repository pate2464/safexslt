//! XPath 1.0 value model and type conversions.
//!
//! Faithful port of libxml2 **2.11.9**'s `xpath.c` value objects and cast routines (`xpath.c`;
//! `third_party` is 2.16 — VERSION SPLIT lesson). libxml2 represents a value as `xmlXPathObject`
//! with a type tag (XPATH_BOOLEAN / XPATH_NUMBER / XPATH_STRING / XPATH_NODESET / XPATH_XSLT_TREE);
//! we use [`Value`] — the RTF tag maps to [`Value::Rtf`]: casts and comparisons treat it as a
//! node-set, but the operations that require a plain XPATH_NODESET (axis-step basis, filter, union,
//! apply-templates/for-each select) reject it, exactly like libxml2. The conversions follow the C
//! code exactly:
//!
//! * [`format_number`] — `xmlXPathFormatNumber` (:3099) via `xmlXPathCastNumberToString` (:5666,
//!   buffer 99 — the only caller, so the buffersize guards never truncate). **DBL_DIG is 15**, the
//!   value `<limits.h>` provides: the source's `#ifndef DBL_DIG → 16` fallback never fires. Oracle
//!   probes confirm: `1.0000000000000005` → `"1"` (fp=15), `9007199254740992` →
//!   `"9.00719925474099e+15"` (fraction_place=14).
//! * [`parse_number`] — `xmlXPathStringEvalNumber` (:9957) via
//!   `xmlXPathCastStringToNumber` (:5847).
//! * [`Value::as_boolean`] / [`Value::as_number`] / [`Value::as_string`] —
//!   `xmlXPathCastToBoolean` (:6019) / `xmlXPathCastToNumber` (:5905) /
//!   `xmlXPathCastToString` (:5736). The node-set arms need the tree
//!   (`xmlNodeGetContent` of the first node in document order), so they take a
//!   [`StringValue`] resolver the evaluator supplies.
//!
//! Node-set ordering: libxml2's `xmlXPathCastNodeSetToString` (:5717) SORTS the
//! set (`xmlXPathNodeSetSort`) when it has more than one node and takes
//! `nodeTab[0]`. Document-order sorting is an concern (it needs
//! `xmlXPathCmpNodes`); callers of [`Value::as_string`] / [`Value::as_number`]
//! must pass document-order-sorted node-sets.

use crate::ast::Expr;
use crate::mode::fixed;

/// Identifier of one document (tree). libxml2 uses the `xmlDocPtr` itself; we
/// use a small integer. [`PRIMARY_DOC`] is the input document (the stylesheet's
/// main tree); result-tree fragments ([`crate::eval::TreeRegistry`]), parsed
/// `document()` results and `exsl:node-set` fragments get
/// sequential ids from 1.
pub type DocId = u32;

/// The input document's id. Every other tree has a different id.
pub const PRIMARY_DOC: DocId = 0;

/// Node handle: a node index **plus the document it lives in** (libxml2's
/// `xmlNodePtr` carries its own doc — `node->doc`). Struct equality is libxml2's
/// pointer identity (same doc AND same node), so node-set dedup keeps
/// same-index-different-doc entries. The evaluator fills these with
/// safexslt arena `NodeId`s (an alias of this type); nothing in this module
/// interprets the index.
///
/// `ns_owner` carries libxml2's `ns->next` for XPath namespace nodes:
/// `xmlXPathNodeSetDupNs` (xpath.c:2604-2637) duplicates every namespace node
/// placed in a node-set and points the duplicate's `next` at the COLLECTING
/// element — the context node of the namespace-axis step (:9810/:9815). Two
/// consumers read that host: libxslt's generate-id() (functions.c:765
/// `cur = (xmlNodePtr) ns->next`) and the parent/ancestor axes
/// (xpath.c:6399-6406, :6511-6519). Because it participates in the derived
/// equality, two duplicates of the same declaration under different collecting
/// elements are distinct handles — exactly libxml2's two separate mallocs —
/// and namespace dedup keys on (declaration, owner) like libxml2's
/// (next, prefix) (:2774-2780, :2906-2915).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeRef {
    /// The document this node belongs to.
    pub doc: DocId,
    /// The node's index in that document's arena.
    pub node: u32,
    /// A namespace node's collecting element (libxml2 `ns->next`); None for
    /// every other node kind and for a namespace reference that never passed
    /// through the namespace axis.
    pub ns_owner: Option<OwnerNumber>,
}

/// The number of an element in its document. An `Option` of it takes no extra room, which makes a [`NodeRef`] a quarter
/// smaller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OwnerNumber(std::num::NonZeroU32);

impl OwnerNumber {
    const fn new(node: u32) -> OwnerNumber {
        // A document never has so many nodes that the addition saturates.
        OwnerNumber(std::num::NonZeroU32::MIN.saturating_add(node))
    }

    /// The number of the element.
    pub const fn node(self) -> u32 {
        self.0.get() - 1
    }
}

/// A map whose keys are numbers that nobody can choose: nodes, documents, addresses.
pub type NumberMap<K, V> = std::collections::HashMap<K, V, NodeHash>;
/// A set of such numbers.
pub type NumberSet<K> = std::collections::HashSet<K, NodeHash>;
/// A map whose keys are nodes.
pub type NodeMap<V> = std::collections::HashMap<NodeRef, V, NodeHash>;
/// A set of nodes.
pub type NodeHashSet = std::collections::HashSet<NodeRef, NodeHash>;
/// Hashes the numbers in a [`NodeRef`].
pub type NodeHash = std::hash::BuildHasherDefault<NodeHasher>;

/// A hasher for small numbers. The standard one protects against chosen keys, which costs more than the lookup itself;
/// nobody chooses the numbers of nodes: they count up.
#[derive(Default)]
pub struct NodeHasher(u64);

impl std::hash::Hasher for NodeHasher {
    fn finish(&self) -> u64 {
        // The product spreads upwards, and a table reads the lowest bits too.
        self.0 ^ (self.0 >> 32)
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(u64::from(byte));
        }
    }

    fn write_u32(&mut self, number: u32) {
        self.write_u64(u64::from(number));
    }

    fn write_u64(&mut self, number: u64) {
        self.0 = (self.0.rotate_left(5) ^ number).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }

    fn write_usize(&mut self, number: usize) {
        self.write_u64(number as u64);
    }

    fn write_isize(&mut self, number: isize) {
        self.write_u64(number as u64);
    }
}

impl NodeRef {
    /// A handle for the node `node` of document `doc`.
    pub const fn new(doc: DocId, node: u32) -> Self {
        NodeRef {
            doc,
            node,
            ns_owner: None,
        }
    }

    /// A handle in the primary (input) document — the single-tree case, where
    /// the doc id is implicit.
    pub const fn primary(node: u32) -> Self {
        NodeRef {
            doc: PRIMARY_DOC,
            node,
            ns_owner: None,
        }
    }

    /// This handle with libxml2's `ns->next` set to `owner` (same document —
    /// the collecting element of a namespace-axis step). The owner is recorded
    /// at COLLECTION time, so a node-set keeps the host it was collected
    /// under even if the same declaration is later collected under another
    /// element (libxml2's per-set duplicates).
    pub const fn with_ns_owner(self, owner: NodeRef) -> Self {
        NodeRef {
            doc: self.doc,
            node: self.node,
            ns_owner: Some(OwnerNumber::new(owner.node)),
        }
    }
}

/// One XPath value (spec sections 4.2/4.3; libxml2 `xmlXPathObject` type tags).
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// XPATH_BOOLEAN.
    Bool(bool),
    /// XPATH_NUMBER (f64, may be NaN / ±Infinity).
    Number(f64),
    /// XPATH_STRING.
    Str(String),
    /// XPATH_NODESET. Callers must keep it in document order (see module doc).
    Nodes(Vec<NodeRef>),
    /// XPATH_XSLT_TREE: a result tree fragment — a node-set holding a
    /// fragment's container root node (ALWAYS exactly one node). Tagged so the
    /// operations that require a plain XPATH_NODESET reject it like libxml2
    /// does; every other operation treats it as [`Value::Nodes`].
    Rtf(Vec<NodeRef>),
    /// XPATH_USERS: an object an extension module hands back with no
    /// libxml2 meaning of its own — libexslt's `saxon:expression` stores a
    /// COMPILED XPath expression here (saxon.c:78-118 → `xmlXPathReturnExternal`
    /// at :117).
    /// libxml2 2.11.9's own operations on it are `TODO` stubs: the number cast
    /// is NaN (:5930-5937), the string cast "" (:5761-5768 and :5808-5815), the
    /// boolean cast false (:6044-6051) and every comparison answers 0 (:6981,
    /// :7042, :7107, :7120, :7207, :7294). Only `exslt:object-type` names it
    /// ("external", libexslt/common.c:91-92) and `saxon:eval` consumes it
    /// (:3022 — `xmlXPathPopExternal` type-checks XPATH_USERS).
    External(Box<Expr>),
}

/// String-value resolver: `xmlNodeGetContent` for one node. The evaluator wires
/// this to the tree; unit tests use a fake map. Unused for scalar conversions.
pub type StringValue<'a> = &'a dyn Fn(NodeRef) -> String;

impl Value {
    /// `xmlXPathCastToBoolean` (:6019): bool as-is; number true iff not NaN and
    /// not zero (`xmlXPathCastNumberToBoolean` :5974 — `-0.0 == 0.0` is true,
    /// so -0 is false; Infinity is true); string non-empty; node-set or RTF
    /// (:6032) non-empty.
    pub fn as_boolean(&self) -> bool {
        match self {
            Value::Bool(b) => *b,
            Value::Number(n) => number_to_boolean(*n),
            Value::Str(s) => !s.is_empty(),
            Value::Nodes(ns) | Value::Rtf(ns) => !ns.is_empty(),
            // :6044-6051 — `TODO; ret = 0;`.
            Value::External(_) => false,
        }
    }

    /// `xmlXPathCastToNumber` (:5905): bool → 1/0 (`xmlXPathCastBooleanToNumber`
    /// :5832); number as-is; string → [`parse_number`]; node-set or RTF (:5918)
    /// → parse the string-value of its first node (empty set →
    /// `parse_number("")` = NaN).
    pub fn as_number(&self, sv: StringValue) -> f64 {
        match self {
            Value::Bool(b) => {
                if *b {
                    1.0
                } else {
                    0.0
                }
            }
            Value::Number(n) => *n,
            Value::Str(s) => parse_number(s),
            Value::Nodes(ns) | Value::Rtf(ns) => match ns.first() {
                Some(&n) => parse_number(&sv(n)),
                None => f64::NAN,
            },
            // :5930-5937 — `TODO; ret = xmlXPathNAN;`.
            Value::External(_) => f64::NAN,
        }
    }

    /// `xmlXPathCastToString` (:5736): bool → "true"/"false"; number →
    /// [`format_number`]; string as-is; node-set or RTF (:5749) → the
    /// string-value of its first node, "" when empty
    /// (`xmlXPathCastNodeSetToString` :5717).
    pub fn as_string(&self, sv: StringValue) -> String {
        match self {
            Value::Bool(b) => bool_to_string(*b).to_owned(),
            Value::Number(n) => format_number(*n),
            Value::Str(s) => s.clone(),
            Value::Nodes(ns) | Value::Rtf(ns) => match ns.first() {
                Some(&n) => sv(n),
                None => String::new(),
            },
            // :5761-5768 — `TODO; ret = xmlStrdup("")`.
            Value::External(_) => String::new(),
        }
    }
}

/// `xmlXPathCastBooleanToString` (:5648).
pub fn bool_to_string(b: bool) -> &'static str {
    if b { "true" } else { "false" }
}

/// `xmlXPathCastNumberToBoolean` (:5974): NaN and ±0 are false, everything
/// else (including ±Infinity) is true.
pub fn number_to_boolean(n: f64) -> bool {
    !(n.is_nan() || n == 0.0)
}

/// DBL_DIG as `<limits.h>` provides it on every platform libxml2 builds on
/// (the `#ifndef` fallback of 16 at :3075 never fires). Oracle-probed.
const DBL_DIG: i32 = 15;
/// UPPER_DOUBLE (:3082): above this (exclusive) → scientific notation.
const UPPER_DOUBLE: f64 = 1e9;
/// LOWER_DOUBLE (:3083): below this (exclusive) → scientific notation.
const LOWER_DOUBLE: f64 = 1e-5;

/// Number → string, exact port of `xmlXPathFormatNumber` (:3099) through
/// `xmlXPathCastNumberToString` (:5666). All oracle-probed cases below were asked of the real one
/// (`<xsl:value-of select="…"/>` on the real libxslt). The C `buffersize` guards never truncate at
/// the caller's 99.
pub fn format_number(number: f64) -> String {
    if number.is_infinite() {
        // :3101-3109 — buffersize > sizeof("Infinity") always holds at 99.
        return if number > 0.0 {
            "Infinity".to_owned()
        } else {
            "-Infinity".to_owned()
        };
    }
    if number.is_nan() {
        return "NaN".to_owned();
    }
    if number == 0.0 {
        // :3114-3116 — `number == 0` is true for -0.0: the sign is omitted.
        return "0".to_owned();
    }
    if number > f64::from(i32::MIN)
        && number < f64::from(i32::MAX)
        && number == f64::from(number as i32)
    {
        // :3117-3138 — integer path, STRICT bounds (probed: 2147483647 and
        // -2147483648 are NOT integers here; 2147483646 / -2147483647 are).
        return (number as i32).to_string();
    }

    let absolute_value = number.abs();
    if fixed() && !(LOWER_DOUBLE..=UPPER_DOUBLE).contains(&absolute_value) {
        return without_exponent(number);
    }
    // :3163-3165 — `absolute_value != 0.0` is redundant (number == 0 returned).
    // `after_fraction` is C's `work + size` at the strip step: the index of
    // 'e' in the scientific case, the string length in the regular case.
    let (mut work, after_fraction) =
        if absolute_value > UPPER_DOUBLE || absolute_value < LOWER_DOUBLE {
            // Scientific notation (:3166-3172): C `snprintf(work, _, "%21.14e")`
            // then `size` is rewound to the index of 'e'. Rust's `{:.14e}` rounds
            // identically (half-to-even, oracle-probed tie case) but prints the
            // exponent without sign/zero-padding — restore C's `e±XX` form.
            let s = format!("{:.14e}", number);
            let (mantissa, exp) = s
                .split_once('e')
                .expect("Rust scientific format has an exponent");
            let e: i32 = exp.parse().expect("exponent parses as i32");
            let work = format!(
                "{}e{}{:02}",
                mantissa,
                if e < 0 { '-' } else { '+' },
                e.abs()
            )
            .into_bytes();
            let after_fraction = work
                .iter()
                .position(|&b| b == b'e')
                .expect("mantissa has no 'e'");
            (work, after_fraction)
        } else {
            // Regular notation (:3174-3187). The C `else` branch (absolute_value
            // == 0.0 → fraction_place = 1) is dead: number == 0 returned above.
            // (int)log10 truncates toward zero, like Rust's `as i32`.
            let integer_place = absolute_value.log10() as i32;
            let fraction_place = if integer_place > 0 {
                DBL_DIG - integer_place - 1
            } else {
                DBL_DIG - integer_place
            };
            let work = format!("{:.*}", fraction_place as usize, number).into_bytes();
            let after_fraction = work.len();
            (work, after_fraction)
        };
    // :3189-3193 — the leading-space strip is a no-op here: Rust's format!
    // never pads (C pads to width 21, then strips).
    strip_fraction_zeros(&mut work, after_fraction);
    String::from_utf8(work).expect("format_number output is ASCII")
}

/// A number that libxml2 writes with an exponent, in decimal (XPath 4.2). A whole number has all digits that tell it apart
/// from the next one, and zeros behind them. Others have 15 digits, as with the exponent, or all that stand before the point.
fn without_exponent(number: f64) -> String {
    if number.fract() == 0.0 {
        return number.to_string();
    }
    let whole_digits = number.abs().trunc().to_string().len();
    let digits = whole_digits.max(DBL_DIG as usize);
    let rounded = format!("{number:.*e}", digits - 1).parse::<f64>();
    rounded.unwrap_or(number).to_string()
}

/// Port of :3195-3202 — remove fractional trailing zeroes and shift the
/// `"e±XX"` suffix (scientific case: `after_fraction` points at 'e'; regular
/// case: it points at the NUL, so the shift degenerates to truncation at
/// `ptr`). `work` carries no NUL sentinel; C's `work[size] == 0` read at
/// `ptr == len` (NUL != '.', ptr++, copy writes NUL) is a string no-op.
fn strip_fraction_zeros(work: &mut Vec<u8>, after_fraction: usize) {
    let mut ptr = after_fraction;
    while ptr > 0 && work[ptr - 1] == b'0' {
        ptr -= 1;
    }
    // After the loop, `ptr` is one past the last non-'0' char — exactly where
    // C's `ptr` lands after `if (*ptr != '.') ptr++` (C's ptr sits AT the last
    // non-'0' char). Exception: when that char IS '.', C stops AT it (no ++),
    // so step back one and the '.' is dropped together with the zeroes.
    if ptr > 0 && work[ptr - 1] == b'.' {
        ptr -= 1;
    }
    let mut i = ptr;
    let mut j = after_fraction;
    while j < work.len() {
        work[i] = work[j];
        i += 1;
        j += 1;
    }
    work.truncate(i);
}

/// The nearest number to a text of blanks, an optional minus sign, a number and blanks; NaN for every other one
/// (XPath 4.4). Unlike libxml2 it knows no exponents.
fn parse_decimal(s: &str) -> f64 {
    let s = s.trim_matches([' ', '\t', '\n', '\r']);
    let digits = s.strip_prefix('-').unwrap_or(s);
    if digits.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        // This refuses the empty text, a single point and two of them.
        s.parse().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}

/// MAX_FRAC (:9938): at most 20 fraction digits are accumulated (after the
/// leading-zero count).
const MAX_FRAC: usize = 20;

/// String → number, exact port of `xmlXPathStringEvalNumber` (:9957) through
/// `xmlXPathCastStringToNumber` (:5847). IS_BLANK = space/tab/LF/CR. Only '-'
/// is accepted as a sign (probed: `number("+12")` → NaN); a numeric PREFIX is
/// enough but the remainder must be blanks (probed: `"5.x"`, `"1 2"`, `"0x10"`
/// → NaN); `"1e"`/`"1e+"/"1e-"` → 1.0 (exponent 0); the exponent accumulator
/// stops growing at 1e6 (probed: `"1e9999999"` → Infinity, `"0e999999999"` →
/// NaN because 0 × Infinity = NaN). Reads past the end yield 0 (NUL) like C,
/// so an embedded NUL terminates the scan exactly as libxml2 does.
pub fn parse_number(s: &str) -> f64 {
    if fixed() {
        return parse_decimal(s);
    }
    let b = s.as_bytes();
    let at = |i: usize| -> u8 { if i < b.len() { b[i] } else { 0 } };
    let mut cur = 0;
    while is_blank_byte(at(cur)) {
        cur += 1;
    }
    let mut isneg = false;
    if at(cur) == b'-' {
        isneg = true;
        cur += 1;
    }
    let c = at(cur);
    if c != b'.' && !c.is_ascii_digit() {
        return f64::NAN;
    }
    let mut ret = 0.0;
    let mut ok = false;
    while at(cur).is_ascii_digit() {
        // :9984-9991 — two roundings (ret*10, then + digit), like the C GCC
        // branch; matches MSVC's non-contracted evaluation in the oracle.
        ret *= 10.0;
        ret += (at(cur) - b'0') as f64;
        ok = true;
        cur += 1;
    }
    if at(cur) == b'.' {
        cur += 1;
        if !at(cur).is_ascii_digit() && !ok {
            // :10006-10008 — ".x" is NaN; "5.x" passes this check but dies on
            // the trailing-garbage check below.
            return f64::NAN;
        }
        let mut frac = 0usize;
        while at(cur) == b'0' {
            frac += 1;
            cur += 1;
        }
        let max = frac + MAX_FRAC;
        let mut fraction = 0.0;
        while at(cur).is_ascii_digit() && frac < max {
            fraction = fraction * 10.0 + (at(cur) - b'0') as f64;
            frac += 1;
            cur += 1;
        }
        ret += fraction / 10f64.powf(frac as f64);
        while at(cur).is_ascii_digit() {
            cur += 1;
        }
    }
    let mut exponent: i64 = 0;
    let mut exponent_negative = false;
    if at(cur) == b'e' || at(cur) == b'E' {
        cur += 1;
        if at(cur) == b'-' {
            exponent_negative = true;
            cur += 1;
        } else if at(cur) == b'+' {
            cur += 1;
        }
        while at(cur).is_ascii_digit() {
            if exponent < 1_000_000 {
                exponent = exponent * 10 + (at(cur) - b'0') as i64;
            }
            cur += 1;
        }
    }
    while is_blank_byte(at(cur)) {
        cur += 1;
    }
    if at(cur) != 0 {
        return f64::NAN;
    }
    if isneg {
        ret = -ret;
    }
    if exponent_negative {
        exponent = -exponent;
    }
    // :10043 — the multiply runs even without an exponent (pow(10, 0) = 1.0,
    // exact); it is what turns "0e999999999" into 0 × Infinity = NaN.
    ret * 10f64.powf(exponent as f64)
}

/// IS_BLANK_CH (chvalid.h): space, tab, LF, CR — ASCII-only bytes.
fn is_blank_byte(c: u8) -> bool {
    c == b' ' || (0x09..=0x0a).contains(&c) || c == b'\r'
}

#[cfg(test)]
mod properties;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::mode::Mode;

    #[test]
    fn the_owner_of_a_namespace_takes_no_extra_room() {
        let ns = NodeRef::new(3, 7).with_ns_owner(NodeRef::new(3, 0));
        assert_eq!(ns.ns_owner.map(OwnerNumber::node), Some(0));
        assert_eq!(std::mem::size_of::<NodeRef>(), 12);
    }

    #[test]
    fn corrected_numbers_have_no_exponent() {
        let _mode = Mode::Fixed.enter();
        for (number, text) in [
            (1e21, "1000000000000000000000"),
            (-1e21, "-1000000000000000000000"),
            (1e-7, "0.0000001"),
            (2_147_483_648.0, "2147483648"),
            (9_007_199_254_740_991.0, "9007199254740991"),
            (1e10 / 7.0, "1428571428.57143"),
            (1_234_567_890_123_457.5, "1234567890123458"),
            (0.1 + 0.2, "0.3"),
            (-0.0, "0"),
            (f64::NEG_INFINITY, "-Infinity"),
        ] {
            assert_eq!(format_number(number), text);
        }
        assert_eq!(format_number(5e-324).len(), 326);
        assert_eq!(format_number(f64::MAX).len(), 309);
    }

    #[test]
    fn corrected_texts_with_an_exponent_are_no_numbers() {
        let _mode = Mode::Fixed.enter();
        for text in [
            "1e3", "1E3", "1e", ".", "", "-", "- 1", "+1", "1.2.3", "inf", "nan", "\u{a0}1",
        ] {
            assert!(parse_number(text).is_nan(), "{text}");
        }
        assert_eq!(parse_number(" -5.25\r\n"), -5.25);
        assert_eq!(parse_number("5."), 5.0);
        assert_eq!(parse_number(".5"), 0.5);
        assert!(parse_number("0.49999999999999994") < 0.5);
    }
    use std::collections::BTreeMap;

    /// Every case below is an ORACLE-PROBED output: the XPath expression and its `<xsl:value-of>`
    /// serialization. Inputs are the same doubles the oracle's parser produced.
    #[test]
    fn format_number_matches_oracle() {
        let cases: &[(f64, &str)] = &[
            (0.0, "0"),
            (-0.0, "0"), // sign omitted (probed '-0' → '0'; '0 * -1' → '0')
            (1.0, "1"),
            (-1.0, "-1"),
            (2.0, "2"),
            (-2.0, "-2"),
            (42.0, "42"),
            (100.0, "100"),
            // integer path, STRICT INT_MIN/INT_MAX bounds
            (2147483647.0, "2.147483647e+09"),
            (2147483648.0, "2.147483648e+09"),
            (-2147483648.0, "-2.147483648e+09"),
            (2147483649.0, "2.147483649e+09"),
            (-2147483649.0, "-2.147483649e+09"),
            (2147483646.0, "2147483646"),
            (-2147483647.0, "-2147483647"),
            (1500000000.0, "1500000000"),
            (1e9, "1000000000"),
            // regular notation (DBL_DIG=15 → fp = 14 - ip, or 15 - ip)
            (999999999.5, "999999999.5"),
            (100000000.0000001, "100000000"),
            (2147483645.5, "2.1474836455e+09"),
            (1234567.890123, "1234567.890123"),
            (12345678.90123, "12345678.90123"),
            (123456.789012, "123456.789012"),
            (0.0000123456789, "0.0000123456789"),
            (0.000123, "0.000123"),
            (0.001, "0.001"),
            (0.5, "0.5"),
            (1.5, "1.5"),
            (-1.5, "-1.5"),
            (0.1, "0.1"),
            (0.25, "0.25"),
            (0.3, "0.3"),
            (0.9, "0.9"),
            (0.99, "0.99"),
            (0.05, "0.05"),
            (10.0, "10"),
            (1.23456789012345, "1.23456789012345"),
            (std::f64::consts::PI, "3.141592653589793"),
            (std::f64::consts::E, "2.718281828459045"),
            (2.675, "2.675"),
            (1.005, "1.005"),
            (1.00000011920929, "1.00000011920929"),
            (1.0000000000000005, "1"), // fp=15 rounds the 2-ulp value to 1
            (0.30000000000000004, "0.3"),
            // rounding tie at fp=15 → half-to-even (probed)
            (1.0000152587890625, "1.000015258789062"),
            (0.0000152587890625, "0.0000152587890625"),
            // scientific notation (> 1e9 or < 1e-5), fraction stripped
            (1e10, "1e+10"),
            (1e11, "1e+11"),
            (123456789012.0, "1.23456789012e+11"),
            (1e15, "1e+15"),
            (1e16, "1e+16"),
            (1.0000000000000004e16, "1e+16"),
            (9007199254740992.0, "9.00719925474099e+15"),
            (9007199254740993.0, "9.00719925474099e+15"), // literal parses to 2^53
            (999999999999999.0, "9.99999999999999e+14"),
            (1500000000.5, "1.5000000005e+09"),
            (1e100, "1e+100"),
            (1e22, "1e+22"),
            (1e23, "1e+23"),
            (1e308, "1e+308"),
            (9.99999e-6, "9.99999e-06"),
            (1e-6, "1e-06"),
            (1e-5, "0.00001"), // boundary: NOT < 1e-5 → regular
            (0.00001, "0.00001"),
            (1e-10, "1e-10"),
            (1e-308, "1e-308"),
            // specials (probed '1 div 0', '0 div 0', '-1e309')
            (f64::INFINITY, "Infinity"),
            (f64::NEG_INFINITY, "-Infinity"),
            (f64::NAN, "NaN"),
            (-5.0, "-5"),
        ];
        for &(input, expected) in cases {
            assert_eq!(format_number(input), expected, "format_number({input})");
        }
    }

    #[test]
    fn parse_number_exact_values() {
        assert_eq!(parse_number("12"), 12.0);
        assert_eq!(parse_number("  12  "), 12.0);
        assert_eq!(parse_number("-12"), -12.0);
        assert_eq!(parse_number(".5"), 0.5);
        assert_eq!(parse_number("5."), 5.0);
        assert_eq!(parse_number("1e"), 1.0);
        assert_eq!(parse_number("1e+"), 1.0);
        assert_eq!(parse_number("1e-"), 1.0);
        assert_eq!(parse_number("1e2"), 100.0);
        assert_eq!(parse_number("1E2"), 100.0);
        assert_eq!(parse_number("1e+2"), 100.0);
        assert_eq!(parse_number("  -3.5e2  "), -350.0);
    }

    #[test]
    fn parse_number_nan_cases() {
        for s in [
            "+12",
            "5.x",
            "abc",
            "",
            " ",
            "1,5",
            "0x10",
            "1 2",
            "0e999999999",
        ] {
            assert!(
                parse_number(s).is_nan(),
                "parse_number({s:?}) should be NaN"
            );
        }
    }

    #[test]
    fn parse_number_signed_zero_and_overflow() {
        // "-0" → -0.0 (sign kept through the final multiply)
        assert_eq!(parse_number("-0").to_bits(), (-0.0f64).to_bits());
        // exponent capped at 1e6 → pow overflows to Infinity
        assert_eq!(parse_number("1e9999999"), f64::INFINITY);
        assert_eq!(format_number(parse_number("-1e9999999")), "-Infinity");
        // 0 × Infinity = NaN (probed 'number("0e999999999")' → NaN)
        assert!(parse_number("0e999999999").is_nan());
        // pow(10, -400) underflows to 0 → ±0
        assert_eq!(format_number(parse_number("-1e-400")), "0");
        assert_eq!(format_number(parse_number("1e-400")), "0");
    }

    #[test]
    fn parse_number_max_frac_and_accumulation() {
        // 24 leading zeros + 20 accumulated digits → 1e-25 (MAX_FRAC=20)
        assert_eq!(
            format_number(parse_number("0.0000000000000000000000001")),
            "1e-25"
        );
        // fraction capped at 20 digits: 5 + 12345678901234567890/1e20
        assert_eq!(
            format_number(parse_number("5.12345678901234567890")),
            "5.123456789012346"
        );
        // 30-digit integer accumulation (no overflow at 1e29)
        assert_eq!(
            format_number(parse_number("123456789012345678901234567890")),
            "1.23456789012346e+29"
        );
        assert_eq!(
            format_number(parse_number("1.7976931348623157e308")),
            "1.79769313486232e+308"
        );
        assert_eq!(
            format_number(parse_number("2.2250738585072011e-308")),
            "2.2250738585072e-308"
        );
        // subnormal literal: pow(10, -324) underflows to 0 → 0
        assert_eq!(format_number(parse_number("4.9406564584124654e-324")), "0");
    }

    #[test]
    fn boolean_conversions() {
        assert_eq!(bool_to_string(true), "true");
        assert_eq!(bool_to_string(false), "false");
        assert!(number_to_boolean(1.0));
        assert!(number_to_boolean(-1.0));
        assert!(number_to_boolean(f64::INFINITY));
        assert!(!number_to_boolean(0.0));
        assert!(!number_to_boolean(-0.0));
        assert!(!number_to_boolean(f64::NAN));
        // probed: string(true()) → 'true', string(number("abc")) → 'NaN'
        let sv = |_| String::new();
        assert_eq!(Value::Bool(true).as_string(&sv), "true");
        assert_eq!(Value::Number(f64::NAN).as_string(&sv), "NaN");
        assert!(!Value::Str(String::new()).as_boolean());
        assert!(Value::Str(" ".to_owned()).as_boolean());
        assert!(!Value::Nodes(vec![]).as_boolean());
        assert!(Value::Nodes(vec![NodeRef::primary(7)]).as_boolean());
    }

    #[test]
    fn node_ref_identity_and_order() {
        // Struct equality = libxml2 pointer identity (doc AND index).
        assert_eq!(NodeRef::new(3, 7), NodeRef::new(3, 7));
        assert_ne!(NodeRef::new(3, 7), NodeRef::new(4, 7));
        assert_ne!(NodeRef::new(3, 7), NodeRef::new(3, 8));
        assert_eq!(NodeRef::primary(7), NodeRef::new(PRIMARY_DOC, 7));
        // Ord: (doc, node) lexicographic — used for BTreeMap tables and sorting.
        assert!(NodeRef::new(0, 9) < NodeRef::new(1, 0));
        assert!(NodeRef::new(1, 0) < NodeRef::new(1, 1));
        // ns_owner participates in identity — two duplicates of the
        // same declaration under different collecting elements are distinct
        // handles (libxml2's separate mallocs, xpath.c:2615).
        let dup_a = NodeRef::new(3, 7).with_ns_owner(NodeRef::new(3, 8));
        let dup_b = NodeRef::new(3, 7).with_ns_owner(NodeRef::new(3, 9));
        assert_ne!(dup_a, dup_b);
        assert_eq!(dup_a, NodeRef::new(3, 7).with_ns_owner(NodeRef::new(3, 8)));
        assert_ne!(dup_a, NodeRef::new(3, 7));
    }

    #[test]
    fn number_conversions() {
        let sv = |_| String::new();
        assert_eq!(Value::Bool(true).as_number(&sv), 1.0);
        assert_eq!(Value::Bool(false).as_number(&sv), 0.0);
        assert_eq!(Value::Number(-2.5).as_number(&sv), -2.5);
        assert_eq!(Value::Str("12".to_owned()).as_number(&sv), 12.0);
        assert!(Value::Str("abc".to_owned()).as_number(&sv).is_nan());
        // empty node-set → parse("") → NaN (xmlXPathCastNodeSetToNumber :5884)
        assert!(Value::Nodes(vec![]).as_number(&sv).is_nan());
        let mut map = BTreeMap::new();
        map.insert(NodeRef::primary(1), "42".to_owned());
        map.insert(NodeRef::primary(2), "7".to_owned());
        let sv = |n: NodeRef| map[&n].clone();
        assert_eq!(
            Value::Nodes(vec![NodeRef::primary(1), NodeRef::primary(2)]).as_number(&sv),
            42.0
        );
    }

    #[test]
    fn string_conversions() {
        let sv = |_| String::new();
        assert_eq!(Value::Number(1.5).as_string(&sv), "1.5");
        assert_eq!(Value::Str("x".to_owned()).as_string(&sv), "x");
        assert_eq!(Value::Nodes(vec![]).as_string(&sv), "");
        let mut map = BTreeMap::new();
        map.insert(NodeRef::primary(5), "hello".to_owned());
        let sv = |n: NodeRef| map[&n].clone();
        assert_eq!(
            Value::Nodes(vec![NodeRef::primary(5)]).as_string(&sv),
            "hello"
        );
    }

    #[test]
    fn rtf_casts_like_a_node_set() {
        // Value::Rtf (XPATH_XSLT_TREE) casts exactly like a node-set —
        // CastToBoolean :6032, CastToNumber :5918 and CastToString :5749 all
        // take NODESET || XSLT_TREE.
        assert!(Value::Rtf(vec![NodeRef::new(3, 0)]).as_boolean());
        assert!(!Value::Rtf(vec![]).as_boolean());
        let mut map = BTreeMap::new();
        map.insert(NodeRef::new(3, 0), "42".to_owned());
        let sv = |n: NodeRef| map[&n].clone();
        assert_eq!(Value::Rtf(vec![NodeRef::new(3, 0)]).as_number(&sv), 42.0);
        assert_eq!(Value::Rtf(vec![NodeRef::new(3, 0)]).as_string(&sv), "42");
        assert!(Value::Rtf(vec![]).as_number(&sv).is_nan());
        assert_eq!(Value::Rtf(vec![]).as_string(&sv), "");
    }

    #[test]
    fn external_casts_are_the_todo_stubs() {
        // XPATH_USERS (libexslt's `saxon:expression` result). Every
        // 2.11.9 cast of it is a TODO stub — boolean false (:6044-6051), number
        // NaN (:5930-5937), string "" (:5761-5768) — so `saxon:expression('x') + 1`
        // is NaN and `string(saxon:expression('x'))` is empty.
        let v = Value::External(Box::new(crate::parser::parse(".").unwrap()));
        let sv = |_: NodeRef| "ignored".to_owned();
        assert!(!v.as_boolean());
        assert!(v.as_number(&sv).is_nan());
        assert_eq!(v.as_string(&sv), "");
    }
}
