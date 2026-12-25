//! `=`, `!=`, `<` and their relatives, for every pair of types (xpath.c).

use super::*;

impl<'a> Evaluator<'a> {
    /// [23] Equality (`xmlXPathEqualValues` :7146 / `xmlXPathNotEqualValues`
    /// :7233); `neq` is true for `!=`. When either operand is a node-set or an
    /// RTF (:7173-7174 / :7260-7261) the comparison has exists-semantics and
    /// the node-set is swapped into the first position (:7176); otherwise the
    /// scalar table [`Evaluator::equal_values_common`] applies and `!=`
    /// negates it (:7310).
    pub(super) fn values_eq(&self, mut a: Value, mut b: Value, neq: bool) -> bool {
        let a_nodes = matches!(a, Value::Nodes(_) | Value::Rtf(_));
        let b_nodes = matches!(b, Value::Nodes(_) | Value::Rtf(_));
        if a_nodes || b_nodes {
            if !a_nodes {
                std::mem::swap(&mut a, &mut b);
            }
            let ns = match a {
                Value::Nodes(ns) | Value::Rtf(ns) => ns,
                _ => unreachable!("node-set swapped into the first position"),
            };
            return match b {
                Value::Nodes(ns2) | Value::Rtf(ns2) => self.equal_node_sets(&ns, &ns2, neq),
                // :7188 — a non-empty node-set equals `true` and the empty one
                // equals `false`; `!=` negates.
                Value::Bool(v) => (!ns.is_empty() == v) ^ neq,
                Value::Number(f) => self.equal_node_set_float(&ns, f, neq),
                Value::Str(s) => self.equal_node_set_string(&ns, &s, neq),
                // :7207 / :7294 — `TODO`, `ret` stays 0, and the node-set
                // branch does NOT negate for `!=` (only the scalar table at
                // :7310 does), so BOTH `=` and `!=` answer false here.
                Value::External(_) => false,
            };
        }
        // :7310 — `!=` negates the scalar table result: common ^ neq.
        self.equal_values_common(&a, &b) ^ neq
    }

    /// [`Self::values_eq`] with a string that isn't in a [`Value`].
    pub(super) fn value_eq_text(&self, value: &Value, text: &str, neq: bool) -> bool {
        match value {
            Value::Nodes(ns) | Value::Rtf(ns) => self.equal_node_set_string(ns, text, neq),
            Value::Bool(b) => (*b != text.is_empty()) ^ neq,
            Value::Number(n) => (*n == parse_number(text)) ^ neq,
            Value::Str(s) => (s == text) ^ neq,
            Value::External(_) => neq,
        }
    }

    /// The scalar equality table (`xmlXPathEqualValuesCommon` :6940) — reached
    /// only when neither operand is a node-set. The C number arms hand-check
    /// NaN and Infinity (:7043); that logic is exactly IEEE 754 `==` on f64
    /// (NaN ≠ anything incl. NaN, +Inf = +Inf, -0 = 0 — oracle B12-B14), so
    /// Rust's `==` reproduces it. The node-set arms are unreachable here.
    pub(super) fn equal_values_common(&self, a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Bool(x), Value::Bool(y)) => x == y,
            (Value::Bool(x), Value::Number(y)) => *x == number_to_boolean(*y),
            (Value::Bool(x), Value::Str(y)) => *x == !y.is_empty(),
            (Value::Number(x), Value::Bool(y)) => *y == number_to_boolean(*x),
            (Value::Number(x), Value::Number(y)) => x == y,
            (Value::Number(x), Value::Str(y)) => *x == parse_number(y),
            (Value::Str(x), Value::Bool(y)) => *y == !x.is_empty(),
            (Value::Str(x), Value::Str(y)) => x == y,
            (Value::Str(x), Value::Number(y)) => parse_number(x) == *y,
            _ => false,
        }
    }

    /// Node-sets vs node-sets (`xmlXPathEqualNodeSets` :6836): exists-semantics
    /// over string-values; an empty set is false for BOTH `=` and `!=` (:6861 —
    /// oracle C16/E5/E6). libxml2's shared-node pointer check (:6866) and hash
    /// shortcut (:6884) are optimizations only — a shared node has equal
    /// string-values, so the pairwise check finds it too.
    pub(super) fn equal_node_sets(&self, ns1: &[NodeRef], ns2: &[NodeRef], neq: bool) -> bool {
        if ns1.is_empty() || ns2.is_empty() {
            return false;
        }
        ns1.iter().any(|&n1| {
            let v1 = self.tree.string_value(n1);
            ns2.iter().any(|&n2| {
                let equal = n1 == n2
                    || v1 == self.tree.string_value(n2)
                        && self.seen_start(n1, &v1) == self.seen_start(n2, &v1);
                equal != neq
            })
        })
    }

    /// The first two bytes of a node whose string-value is `value`, as `xmlXPathNodeValHash` finds them
    /// (:6314). libxml2 compares them first, and two values with different ones are never equal.
    ///
    /// They are wrong for a document: only its root element counts (:6323-6328), or its first node
    /// when it has none. So a variable with `a<b>b</b>` is not equal to `ab`. A document
    /// that was read as HTML has none at all (:6379).
    fn seen_start(&self, node: NodeRef, value: &str) -> [u8; 2] {
        if self.tree.kind(node) != Kind::Root || crate::mode::fixed() {
            return start(value);
        }
        if self.tree.is_in_html(node) {
            return [0; 2];
        }
        let children = self.tree.children(node);
        let is_element = |n: &&NodeRef| self.tree.kind(**n) == Kind::Element;
        match children.iter().find(is_element).or(children.first()) {
            Some(&n) if self.tree.kind(n) != Kind::EntityRef => start(&self.tree.string_value(n)),
            _ => [0; 2],
        }
    }

    /// Node-set vs string (`xmlXPathEqualNodeSetString` :6715): exists-semantics;
    /// an empty set is false for both `=` and `!=` (:6734 — oracle C15/C16).
    pub(super) fn equal_node_set_string(&self, ns: &[NodeRef], s: &str, neq: bool) -> bool {
        ns.iter()
            .any(|&n| (self.tree.string_value(n) == s && self.seen_start(n, s) == start(s)) != neq)
    }

    /// Node-set vs number (`xmlXPathEqualNodeSetFloat` :6774): each node's
    /// string-value → number (`xmlXPathNumberFunction` on the node string); a
    /// NaN node makes `!=` true (:6806 — `v != f` already gives that) and never
    /// makes `=` true (oracle C25/C26).
    pub(super) fn equal_node_set_float(&self, ns: &[NodeRef], f: f64, neq: bool) -> bool {
        ns.iter().any(|&n| {
            let v = parse_number(&self.tree.string_value(n));
            if neq { v != f } else { v == f }
        })
    }

    /// [24] Relational (`xmlXPathCompareValues` :7336). Both node-sets (an RTF
    /// counts, :7351-7362): exists-semantics over per-node numbers
    /// ([`Evaluator::compare_node_sets`]). One node-set: dispatch on the other's
    /// type ([`Evaluator::compare_node_set_value`]) — NOTE the swap at :7382:
    /// when the node-set is the RIGHT operand libxml2 calls with `!inf`, so the
    /// operator is REVERSED (`2 > //a` ⟺ some node < 2; oracle E1-E4).
    /// Scalar-vs-scalar converts both to numbers and compares per IEEE 754
    /// (the C NaN/Inf hand-checks at :7400 are exactly Rust's operators —
    /// oracle B15-B18).
    pub(super) fn values_cmp(&self, mut a: Value, mut b: Value, op: RelOp) -> bool {
        let a_nodes = matches!(a, Value::Nodes(_) | Value::Rtf(_));
        let b_nodes = matches!(b, Value::Nodes(_) | Value::Rtf(_));
        if a_nodes && b_nodes {
            let ns1 = match a {
                Value::Nodes(ns1) | Value::Rtf(ns1) => ns1,
                _ => unreachable!("checked above"),
            };
            let ns2 = match b {
                Value::Nodes(ns2) | Value::Rtf(ns2) => ns2,
                _ => unreachable!("checked above"),
            };
            return self.compare_node_sets(&ns1, &ns2, op);
        }
        if a_nodes || b_nodes {
            let mut rev = op;
            if !a_nodes {
                std::mem::swap(&mut a, &mut b);
                rev = reverse_op(op);
            }
            let ns = match a {
                Value::Nodes(ns) | Value::Rtf(ns) => ns,
                _ => unreachable!("node-set swapped into the first position"),
            };
            return self.compare_node_set_value(&ns, &b, rev);
        }
        let va = self.cast_to_number(&mut a);
        let vb = self.cast_to_number(&mut b);
        cmp_f64(va, vb, op)
    }

    /// Both node-sets (`xmlXPathCompareNodeSets` :6573): exists a pair whose
    /// per-node numbers (`xmlXPathCastNodeToNumber` :5860 — string-value
    /// parsed) satisfy the comparison. An empty set is false (:6601). libxml2
    /// skips NaN-converted nodes (:6626/:6631) — equivalent, since
    /// [`cmp_f64`] is false for NaN anyway.
    pub(super) fn compare_node_sets(&self, ns1: &[NodeRef], ns2: &[NodeRef], op: RelOp) -> bool {
        if ns1.is_empty() || ns2.is_empty() {
            return false;
        }
        ns1.iter().any(|&n1| {
            let v1 = parse_number(&self.tree.string_value(n1));
            ns2.iter()
                .any(|&n2| cmp_f64(v1, parse_number(&self.tree.string_value(n2)), op))
        })
    }

    /// Node-set vs scalar (`xmlXPathCompareNodeSetValue` :6669), with `op`
    /// already reversed when the node-set is the right operand. NUMBER (:6457)
    /// and STRING (:6512) compare each node's string-value converted to a
    /// number against the scalar (also converted — the recursive
    /// `xmlXPathCompareValues` casts both); an empty set is false (no node
    /// matches — oracle C17). BOOLEAN compares number(node-set non-empty)
    /// against number(bool) — so an EMPTY set still compares 0 against the
    /// bool (oracle C18/C19: `//zz >= false()` → true, `//zz > false()` →
    /// false).
    pub(super) fn compare_node_set_value(&self, ns: &[NodeRef], val: &Value, op: RelOp) -> bool {
        match val {
            Value::Number(f) => ns
                .iter()
                .any(|&n| cmp_f64(parse_number(&self.tree.string_value(n)), *f, op)),
            Value::Str(s) => {
                let f = parse_number(s);
                ns.iter()
                    .any(|&n| cmp_f64(parse_number(&self.tree.string_value(n)), f, op))
            }
            Value::Bool(b) => cmp_f64(
                if ns.is_empty() { 0.0 } else { 1.0 },
                if *b { 1.0 } else { 0.0 },
                op,
            ),
            Value::Nodes(_) | Value::Rtf(_) => {
                unreachable!("caller keeps the node-set in the first position")
            }
            // :6693-6699 — XPATH_USERS falls to the C's `default:`, which raises
            // `XPATH_INVALID_TYPE` AND returns 0. We answer 0 only: the shape
            // (a node-set compared RELATIONALLY with a `saxon:expression`
            // result) is corpus-unreachable and recording it would change this
            // function's signature for nothing.
            Value::External(_) => false,
        }
    }

    /// Convert an operand to a number the way libxml2's numeric operators and
    /// scalar comparisons do (`xmlXPathCastToNumber` :5905 via
    /// `xmlXPathNumberFunction` :9500). For a node-set the conversion goes
    /// through `xmlXPathCastNodeSetToString` (:5717), which SORTS the set into
    /// document order when it has more than one node and takes the first
    /// node's string-value; operator operands are sorted at no other site, so
    /// the sort happens here (oracle A20: `//b/preceding-sibling::a + 0` uses
    /// the document-order first node, not the traversal-order first). An empty
    /// set → NaN (`parse_number("")`).
    pub(super) fn cast_to_number(&self, value: &mut Value) -> f64 {
        if let Value::Nodes(ns) | Value::Rtf(ns) = value {
            if ns.len() > 1 {
                self.sort(ns);
            }
        }
        value.as_number(&|n: NodeRef| self.tree.string_value(n))
    }
}

/// The first two bytes of a text, with zeros where it ends.
fn start(text: &str) -> [u8; 2] {
    let mut bytes = text.bytes();
    [(); 2].map(|()| bytes.next().unwrap_or(0))
}

/// The relational operator with `<`↔`>` and `<=`↔`>=` exchanged — what
/// libxml2's `!inf` produces when it swaps the operands so the node-set is
/// first (`xmlXPathCompareValues` :7382).
pub(super) fn reverse_op(op: RelOp) -> RelOp {
    match op {
        RelOp::Lt => RelOp::Gt,
        RelOp::Le => RelOp::Ge,
        RelOp::Gt => RelOp::Lt,
        RelOp::Ge => RelOp::Le,
    }
}

/// The IEEE 754 comparison. libxml2 hand-checks NaN and Infinity
/// (`xmlXPathCompareValues` :7400, `xmlXPathEqualValuesCommon` :7043); that
/// logic is exactly what Rust's f64 comparison operators implement (NaN
/// comparisons false, ±Inf ordered per IEEE, -0 = 0) — oracle-probed B12-B18.
pub(super) fn cmp_f64(a: f64, b: f64, op: RelOp) -> bool {
    match op {
        RelOp::Lt => a < b,
        RelOp::Le => a <= b,
        RelOp::Gt => a > b,
        RelOp::Ge => a >= b,
    }
}
