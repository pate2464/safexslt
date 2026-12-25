//! The order of a list under several `xsl:sort` keys (xsltutils.c:1286-1414).

use std::cmp::Ordering;

use super::sort::{HostSortKey, sort_key_cmp};

/// The keys of one `xsl:sort`, by the original place of the node. `None` is a failed key.
type Keys = Vec<Option<HostSortKey>>;

/// Sorts `len` nodes and returns their original places in the new order.
///
/// `keys(level, order)` evaluates one `xsl:sort` for the nodes in that order, the first of
/// them at position 1. The original computes a deeper level at the first tie, when Shell's
/// sort has already moved nodes, and `position()` in that `xsl:sort` sees the moved list
/// (xsltutils.c:1341-1351). So its very steps are repeated here; in the fixed mode every
/// level sees the unsorted list.
pub fn sorted_order<E>(
    len: usize,
    desc: &[bool],
    mut keys: impl FnMut(usize, &[usize]) -> Result<Keys, E>,
) -> Result<Vec<usize>, E> {
    let unsorted: Vec<usize> = (0..len).collect();
    let mut order = unsorted.clone();
    let mut levels = vec![keys(0, &unsorted)?];
    let fixed = crate::is_fixed();
    // With one level, all roads lead to the same order.
    if fixed || desc.len() == 1 {
        for level in 1..desc.len() {
            levels.push(keys(level, &unsorted)?);
        }
        order.sort_by(|&a, &b| {
            let ties = levels.iter().zip(desc);
            ties.map(|(keys, &desc)| key_order(&keys[a], &keys[b], desc))
                .find(|o| o.is_ne())
                .unwrap_or_else(|| a.cmp(&b))
        });
        return Ok(order);
    }
    let mut gap = len / 2;
    while gap > 0 {
        for i in gap..len {
            if levels[0][order[i]].is_none() {
                continue;
            }
            let mut right = i;
            while right >= gap {
                let (a, b) = (order[right - gap], order[right]);
                let mut found = Ordering::Equal;
                for (level, &desc) in desc.iter().enumerate() {
                    if level == levels.len() {
                        let moved = keys(level, &order)?;
                        let mut by_place: Keys = vec![None; len];
                        for (key, &place) in moved.into_iter().zip(&order) {
                            by_place[place] = key;
                        }
                        levels.push(by_place);
                    }
                    found = key_order(&levels[level][a], &levels[level][b], desc);
                    if found.is_ne() {
                        break;
                    }
                }
                // The original place decides last, and `order` doesn't turn it around.
                if found.then_with(|| a.cmp(&b)).is_le() {
                    break;
                }
                order.swap(right - gap, right);
                right -= gap;
            }
        }
        gap /= 2;
    }
    Ok(order)
}

/// Compares two keys of one level. A failed key is the greatest, in both directions
/// (xsltutils.c:1299-1300, :1352-1358).
fn key_order(a: &Option<HostSortKey>, b: &Option<HostSortKey>, desc: bool) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) if desc => sort_key_cmp(a, b).reverse(),
        (Some(a), Some(b)) => sort_key_cmp(a, b),
        _ => a.is_none().cmp(&b.is_none()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two levels over the first keys `first`; the second one is the position.
    fn by_position(first: &[f64], desc: bool) -> Vec<usize> {
        let keys = |level: usize, order: &[usize]| {
            let number = |(at, &place): (usize, &usize)| match level {
                0 => first[place],
                _ => at as f64,
            };
            let keys = order.iter().enumerate().map(number);
            Ok::<_, ()>(keys.map(|n| Some(HostSortKey::Num(n))).collect())
        };
        sorted_order(first.len(), &[false, desc], keys).unwrap()
    }

    #[test]
    fn a_second_level_sees_the_half_sorted_list() {
        let first = [3.0, 1.0, 1.0, 1.0];
        assert_eq!(by_position(&first, false), [2, 1, 3, 0]);
        let _mode = crate::Mode::Fixed.enter();
        assert_eq!(by_position(&first, false), [1, 2, 3, 0]);
        assert_eq!(by_position(&first, true), [3, 2, 1, 0]);
    }

    #[test]
    fn a_level_without_ties_is_not_computed() {
        let keys = |level: usize, order: &[usize]| match level {
            0 => Ok(order
                .iter()
                .map(|&p| Some(HostSortKey::Num(-(p as f64))))
                .collect()),
            _ => Err(()),
        };
        assert_eq!(sorted_order(3, &[false, false], keys), Ok(vec![2, 1, 0]));
    }

    #[test]
    fn failed_keys_come_last_in_both_directions() {
        let keys = |_: usize, _: &[usize]| {
            Ok::<_, ()>(vec![
                None,
                Some(HostSortKey::Num(1.0)),
                Some(HostSortKey::Num(2.0)),
            ])
        };
        assert_eq!(sorted_order(3, &[false], keys), Ok(vec![1, 2, 0]));
        assert_eq!(sorted_order(3, &[true], keys), Ok(vec![2, 1, 0]));
    }

    /// The comparator's NULL arms: a NULL key is GREATEST at its level and the
    /// `desc` flip touches the COMPARE arm only (xsltutils.c:1299-1300/1352-1358).
    #[test]
    fn the_comparator_puts_null_keys_last() {
        assert_eq!(key_order(&None, &None, false), Ordering::Equal);
        assert_eq!(key_order(&None, &None, true), Ordering::Equal);
        assert_eq!(key_order(&None, &some_str("a"), false), Ordering::Greater);
        // desc does NOT flip the NULL arm.
        assert_eq!(key_order(&None, &some_str("a"), true), Ordering::Greater);
        assert_eq!(key_order(&some_str("a"), &None, false), Ordering::Less);
        assert_eq!(key_order(&some_str("a"), &None, true), Ordering::Less);
        // Numbers: NaN is SMALLER, NaN==NaN ties.
        let nan = f64::NAN;
        assert_eq!(
            key_order(&some_num(nan), &some_num(1.0), false),
            Ordering::Less
        );
        assert_eq!(
            key_order(&some_num(nan), &some_num(nan), false),
            Ordering::Equal
        );
        assert_eq!(
            key_order(&some_num(1.0), &some_num(nan), false),
            Ordering::Greater
        );
        // desc flips the compare arm only.
        assert_eq!(
            key_order(&some_num(1.0), &some_num(2.0), true),
            Ordering::Greater
        );
        assert_eq!(
            key_order(&some_str("a"), &some_str("b"), true),
            Ordering::Greater
        );
    }

    fn some_str(s: &str) -> Option<HostSortKey> {
        Some(HostSortKey::Str(s.to_string()))
    }

    fn some_num(v: f64) -> Option<HostSortKey> {
        Some(HostSortKey::Num(v))
    }
}
