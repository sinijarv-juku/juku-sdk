//! Sorting with one copy of the code for every type: std's sort is built
//! anew, inlined, for each type and order, and its copies were a tenth of
//! the assembler's code and a quarter of the language server's.

use std::cmp::Ordering;

/// Sorts `v`, equal elements in their order: a merge sort of indices,
/// with the order given as a function.
pub fn sort_by<T>(v: &mut Vec<T>, order: impl Fn(&T, &T) -> Ordering) {
    let perm = permutation(v.len(), &|i, j| order(&v[i], &v[j]));
    let mut slots: Vec<Option<T>> = v.drain(..).map(Some).collect();
    v.extend(perm.into_iter().filter_map(|i| slots[i].take()));
}

/// Sorts `v` in its order; see [`sort_by`].
pub fn sort<T: Ord>(v: &mut Vec<T>) {
    sort_by(v, T::cmp);
}

/// Sorts `v` by `key`; see [`sort_by`].
pub fn sort_by_key<T, K: Ord>(v: &mut Vec<T>, key: impl Fn(&T) -> K) {
    sort_by(v, |a, b| key(a).cmp(&key(b)));
}

/// The indices 0..n in the order `order` gives them, equal ones as they
/// were: a merge sort from runs of one up.
fn permutation(n: usize, order: &dyn Fn(usize, usize) -> Ordering) -> Vec<usize> {
    let mut a: Vec<usize> = (0..n).collect();
    let mut b = vec![0; n];
    let mut width = 1;
    while width < n {
        for start in (0..n).step_by(2 * width) {
            let (mid, end) = ((start + width).min(n), (start + 2 * width).min(n));
            let (mut i, mut j) = (start, mid);
            for slot in &mut b[start..end] {
                if j >= end || (i < mid && order(a[i], a[j]) != Ordering::Greater) {
                    *slot = a[i];
                    i += 1;
                } else {
                    *slot = a[j];
                    j += 1;
                }
            }
        }
        std::mem::swap(&mut a, &mut b);
        width *= 2;
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorting() {
        let mut v: Vec<(u8, char)> = vec![(3, 'a'), (1, 'b'), (2, 'c'), (1, 'd'), (3, 'e'), (0, 'f'), (2, 'g')];
        sort_by_key(&mut v, |p| p.0);
        assert_eq!(v, [(0, 'f'), (1, 'b'), (1, 'd'), (2, 'c'), (2, 'g'), (3, 'a'), (3, 'e')], "equal ones in their order");
        for n in 0..40 {
            let mut w: Vec<u32> = (0..n).map(|i| (i * 7919 + 13) % 23).collect();
            let mut want = w.clone();
            want.sort();
            sort(&mut w);
            assert_eq!(w, want);
        }
    }
}
