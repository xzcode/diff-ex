//! Merge two owned ordered indexes in one pass without cloning a union of keys.
use std::{cmp::Ordering, collections::BTreeMap};
pub fn pairs<K: Ord, V>(
    left: BTreeMap<K, V>,
    right: BTreeMap<K, V>,
) -> impl Iterator<Item = (K, Option<V>, Option<V>)> {
    let mut a = left.into_iter().peekable();
    let mut b = right.into_iter().peekable();
    std::iter::from_fn(move || {
        let order = match (a.peek(), b.peek()) {
            (Some((l, _)), Some((r, _))) => l.cmp(r),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => return None,
        };
        Some(match order {
            Ordering::Less => {
                let (k, v) = a.next().unwrap();
                (k, Some(v), None)
            }
            Ordering::Greater => {
                let (k, v) = b.next().unwrap();
                (k, None, Some(v))
            }
            Ordering::Equal => {
                let (k, v) = a.next().unwrap();
                let (_, w) = b.next().unwrap();
                (k, Some(v), Some(w))
            }
        })
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordered_union_matches_all_and_neither_without_copying() {
        let a = BTreeMap::from([(1, "a"), (3, "b"), (5, "c")]);
        let b = BTreeMap::from([(2, "d"), (3, "e"), (6, "f")]);
        assert_eq!(
            pairs(a, b).collect::<Vec<_>>(),
            vec![
                (1, Some("a"), None),
                (2, None, Some("d")),
                (3, Some("b"), Some("e")),
                (5, Some("c"), None),
                (6, None, Some("f"))
            ]
        );
        assert_eq!(
            pairs(BTreeMap::<i32, i32>::new(), BTreeMap::new()).count(),
            0
        );
    }
    #[test]
    fn large_disjoint_and_matching_indexes_are_complete() {
        let a: BTreeMap<_, _> = (0..100_000).map(|i| (i, i)).collect();
        let b: BTreeMap<_, _> = (50_000..150_000).map(|i| (i, i)).collect();
        let (mut n, mut both) = (0, 0);
        for (k, l, r) in pairs(a, b) {
            assert_eq!(k, n);
            if l.is_some() && r.is_some() {
                both += 1;
            }
            n += 1;
        }
        assert_eq!((n, both), (150_000, 50_000));
    }
}
