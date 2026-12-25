//! Tests: compare.

use super::*;

#[test]
fn scalar_comparisons() {
    // oracle B1-B6, B19, B22-B24
    let t = doc_tree();
    assert_eq!(run_str(&t, "1 < 2", &no_ns()), "true");
    assert_eq!(run_str(&t, "2 <= 2", &no_ns()), "true");
    assert_eq!(run_str(&t, "3 > 4", &no_ns()), "false");
    assert_eq!(run_str(&t, "4 >= 4", &no_ns()), "true");
    // string operands compare NUMERICALLY (both cast to numbers)
    assert_eq!(run_str(&t, "'5' < '3'", &no_ns()), "false");
    assert_eq!(run_str(&t, "'a' < 'b'", &no_ns()), "false");
    // left-associative: (1 < 2) = true = 1, then 1 > 1 → false
    assert_eq!(run_str(&t, "1 < 2 > 1", &no_ns()), "false");
    assert_eq!(run_str(&t, "'a' = 'a'", &no_ns()), "true");
    assert_eq!(run_str(&t, "'a' != 'b'", &no_ns()), "true");
    assert_eq!(run_str(&t, "2 = '2.0'", &no_ns()), "true");
}

#[test]
fn nan_and_infinity_comparisons() {
    // oracle B12-B18: NaN ≠ anything; +Inf = +Inf; Inf orders as IEEE
    let t = doc_tree();
    assert_eq!(run_str(&t, "0 div 0 = 0 div 0", &no_ns()), "false");
    assert_eq!(run_str(&t, "1 div 0 = 1 div 0", &no_ns()), "true");
    assert_eq!(run_str(&t, "1 div 0 != -1 div 0", &no_ns()), "true");
    assert_eq!(run_str(&t, "1 div 0 > 0", &no_ns()), "true");
    assert_eq!(run_str(&t, "-1 div 0 < 0", &no_ns()), "true");
    assert_eq!(run_str(&t, "0 div 0 < 1", &no_ns()), "false");
    assert_eq!(run_str(&t, "0 div 0 >= 0", &no_ns()), "false");
}

#[test]
fn boolean_operand_comparisons() {
    // oracle B9-B11, B20, B21 (true()/false() written as operator booleans)
    let t = doc_tree();
    assert_eq!(run_str(&t, "(1 = 1) = 1", &no_ns()), "true");
    assert_eq!(run_str(&t, "(1 = 1) = 'true'", &no_ns()), "true");
    assert_eq!(run_str(&t, "(1 != 1) = ''", &no_ns()), "true");
    assert_eq!(run_str(&t, "'x' = (1 = 1)", &no_ns()), "true");
    assert_eq!(run_str(&t, "(1 = 1) != (1 != 1)", &no_ns()), "true");
}

#[test]
fn node_set_equality() {
    // oracle C1-C8, C20-C24, E7, E8, E10, E11
    let t = doc_tree();
    assert_eq!(run_str(&t, "//a = //b", &no_ns()), "false");
    assert_eq!(run_str(&t, "//a = //a", &no_ns()), "true");
    assert_eq!(run_str(&t, "//a != //b", &no_ns()), "true");
    assert_eq!(run_str(&t, "//a = '2'", &no_ns()), "true");
    assert_eq!(run_str(&t, "//a = '9'", &no_ns()), "false");
    assert_eq!(run_str(&t, "//a != '9'", &no_ns()), "true");
    assert_eq!(run_str(&t, "//a != '1'", &no_ns()), "true");
    assert_eq!(run_str(&t, "//a = 2", &no_ns()), "true");
    assert_eq!(run_str(&t, "//a = (1 = 1)", &no_ns()), "true");
    assert_eq!(run_str(&t, "//a != (1 = 1)", &no_ns()), "false");
    assert_eq!(run_str(&t, "'2' = //a", &no_ns()), "true");
    assert_eq!(run_str(&t, "2 != //a", &no_ns()), "true");
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    let a = b.el(r, "a");
    b.txt(a, "x");
    let t2 = b.tree();
    assert_eq!(run_str(&t2, "1 = //a", &no_ns()), "false");
    assert_eq!(run_str(&t2, "1 != //a", &no_ns()), "true");
}

#[test]
fn node_set_relational() {
    // oracle C9-C14, C11, E1-E4 — a node-set on the RIGHT swaps the
    // operands and REVERSES the operator (:7382)
    let t = doc_tree();
    assert_eq!(run_str(&t, "//a < 2", &no_ns()), "true");
    assert_eq!(run_str(&t, "//a >= 2", &no_ns()), "true");
    // node-set vs string: numeric (string-value parsed, string parsed)
    assert_eq!(run_str(&t, "//a < '2'", &no_ns()), "true");
    // node-set vs boolean: number(non-empty) vs number(bool)
    assert_eq!(run_str(&t, "//a >= (1 != 1)", &no_ns()), "true");
    assert_eq!(run_str(&t, "//a < (1 != 1)", &no_ns()), "false");
    assert_eq!(run_str(&t, "//a > (1 != 1)", &no_ns()), "true");
    // scalar left, node-set right: 2 > //a ⟺ some node < 2 → true
    assert_eq!(run_str(&t, "2 > //a", &no_ns()), "true");
    assert_eq!(run_str(&t, "2 < //a", &no_ns()), "false");
    assert_eq!(run_str(&t, "2 <= //a", &no_ns()), "true");
    assert_eq!(run_str(&t, "2 >= //a", &no_ns()), "true");
    // both node-sets: exists a pair (per-node numbers)
    assert_eq!(run_str(&t, "//a < //b", &no_ns()), "true");
    assert_eq!(run_str(&t, "//a > //b", &no_ns()), "false");
    assert_eq!(run_str(&t, "//b > //a", &no_ns()), "true");
}

#[test]
fn empty_node_set_comparisons() {
    // oracle C15-C19, C22, E5, E6 — an empty set is false for = and !=
    // against string/number/node-set, but the BOOLEAN arm still compares
    // 0 against the bool (C18/C19)
    let t = doc_tree();
    assert_eq!(run_str(&t, "//zz = '2'", &no_ns()), "false");
    assert_eq!(run_str(&t, "//zz != '2'", &no_ns()), "false");
    assert_eq!(run_str(&t, "//zz < 2", &no_ns()), "false");
    assert_eq!(run_str(&t, "//zz >= (1 != 1)", &no_ns()), "true");
    assert_eq!(run_str(&t, "//zz > (1 != 1)", &no_ns()), "false");
    assert_eq!(run_str(&t, "//zz = (1 != 1)", &no_ns()), "true");
    assert_eq!(run_str(&t, "//zz = //a", &no_ns()), "false");
    assert_eq!(run_str(&t, "//zz != //a", &no_ns()), "false");
}

// ---- XPATH_USERS (Value::External) ---------------------------

#[test]
fn external_values_compare_as_the_todo_stubs() {
    // 2.11.9 :6981-7120 (the scalar table) and :7207/:7294 (the node-set
    // branch) — every comparison with XPATH_USERS answers 0. NOTE the
    // asymmetry: the node-set branch does NOT negate for `!=` (only
    // `xmlXPathEqualValues`'s caller does, :7310), so a node-set vs an
    // external object is false for BOTH `=` and `!=`.
    let mut b = B::new();
    let r = b.el(ROOT, "r");
    b.el(r, "a");
    let t = b.tree();
    let pfx = no_ns();
    let e = Evaluator::new(&t, &pfx);
    let ext = Value::External(Box::new(parse(".").unwrap()));
    let ns = Value::Nodes(vec![NodeRef::primary(1)]);
    assert!(!e.values_eq(ext.clone(), ext.clone(), false));
    assert!(!e.values_eq(ext.clone(), Value::Number(1.0), false));
    // scalar table → `!=` negates (:7310)
    assert!(e.values_eq(ext.clone(), Value::Bool(true), true));
    assert!(!e.values_eq(ext.clone(), Value::Bool(false), false));
    assert!(e.values_eq(ext.clone(), Value::Bool(false), true));
    // node-set branch → no negation
    assert!(!e.values_eq(ns.clone(), ext.clone(), false));
    assert!(!e.values_eq(ns.clone(), ext.clone(), true));
    assert!(!e.values_eq(ext.clone(), ns.clone(), false));
    // relational: both cast to numbers, and NaN compares false with
    // everything (`xmlXPathCompareValues` has no XPATH_USERS case).
    assert!(!e.values_cmp(ext.clone(), Value::Number(1.0), RelOp::Lt));
    assert!(!e.values_cmp(ns.clone(), ext.clone(), RelOp::Lt));
}
