// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sequence diff (Myers, linear space) and the diff3 chunking on top of it (R-3.4.10).
//!
//! Both work on sequences of interned atom ids (`u32`), so the same code merges lines, task
//! atoms and the words of a title, and lets the format layer match an edited note's lines to the
//! old ones to keep their line endings (R-3.1.4, R-3.3.43). Only equality of ids matters here;
//! what an id stands for is decided by the caller. It is a crate module of its own, below both
//! `format` and `merge`, so neither depends on the other for it.

use std::ops::Range;

/// The pairs `(i, j)` with `a[i] == b[j]` of a longest common subsequence, in increasing order.
pub(crate) fn matches(a: &[u32], b: &[u32]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    lcs(a, b, 0, 0, &mut out);
    out
}

/// [`matches`] over two sequences of lines (or any items) compared by `key`: equal keys, equal
/// atoms. The one place lines are interned for the diff, so every caller compares the way its
/// key says and no other.
pub(crate) fn line_matches<T, K>(a: &[T], b: &[T], key: impl Fn(&T) -> K) -> Vec<(usize, usize)>
where
    K: Eq + std::hash::Hash,
{
    let mut table: std::collections::HashMap<K, u32> = std::collections::HashMap::new();
    let mut intern = |items: &[T]| -> Vec<u32> {
        items
            .iter()
            .map(|item| {
                let next = u32::try_from(table.len()).unwrap_or(u32::MAX);
                *table.entry(key(item)).or_insert(next)
            })
            .collect()
    };
    let ia = intern(a);
    let ib = intern(b);
    matches(&ia, &ib)
}

/// Appends the matches of `a` against `b`, both offset by `(ao, bo)` in the caller's
/// coordinates.
fn lcs(a: &[u32], b: &[u32], ao: usize, bo: usize, out: &mut Vec<(usize, usize)>) {
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    out.extend((0..prefix).map(|i| (ao + i, bo + i)));
    let (a, b) = (&a[prefix..], &b[prefix..]);
    let (ao, bo) = (ao + prefix, bo + prefix);
    let suffix = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (am, bm) = (&a[..a.len() - suffix], &b[..b.len() - suffix]);
    if !am.is_empty()
        && !bm.is_empty()
        && let Some((x, y)) = bisect(am, bm)
    {
        lcs(&am[..x], &bm[..y], ao, bo, out);
        lcs(&am[x..], &bm[y..], ao + x, bo + y, out);
    }
    let (sa, sb) = (ao + am.len(), bo + bm.len());
    out.extend((0..suffix).map(|i| (sa + i, sb + i)));
}

/// Finds the middle snake of `a` against `b` (Myers 1986, as in diff-match-patch's
/// `bisect`) and returns the point to split both at, or `None` when they share nothing. Both
/// are non-empty and differ in their first and last elements.
#[allow(clippy::cast_possible_wrap, clippy::cast_sign_loss)] // lengths of in-memory slices fit in isize
fn bisect(a: &[u32], b: &[u32]) -> Option<(usize, usize)> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let max_d = (n + m + 1) / 2;
    let offset = max_d;
    let len = 2 * max_d + 2;
    let mut v1 = vec![-1isize; len as usize];
    let mut v2 = vec![-1isize; len as usize];
    v1[(offset + 1) as usize] = 0;
    v2[(offset + 1) as usize] = 0;
    let delta = n - m;
    let front = delta % 2 != 0;
    let (mut k1start, mut k1end, mut k2start, mut k2end) = (0isize, 0isize, 0isize, 0isize);
    let at = |s: &[u32], i: isize| s[i as usize];
    for d in 0..max_d {
        let mut k1 = -d + k1start;
        while k1 <= d - k1end {
            let k1o = (offset + k1) as usize;
            let mut x1 = if k1 == -d || (k1 != d && v1[k1o - 1] < v1[k1o + 1]) {
                v1[k1o + 1]
            } else {
                v1[k1o - 1] + 1
            };
            let mut y1 = x1 - k1;
            while x1 < n && y1 < m && at(a, x1) == at(b, y1) {
                x1 += 1;
                y1 += 1;
            }
            v1[k1o] = x1;
            if x1 > n {
                k1end += 2;
            } else if y1 > m {
                k1start += 2;
            } else if front {
                let k2o = offset + delta - k1;
                if k2o >= 0 && k2o < len && v2[k2o as usize] != -1 {
                    let x2 = n - v2[k2o as usize];
                    if x1 >= x2 {
                        return Some((x1 as usize, y1 as usize));
                    }
                }
            }
            k1 += 2;
        }
        let mut k2 = -d + k2start;
        while k2 <= d - k2end {
            let k2o = (offset + k2) as usize;
            let mut x2 = if k2 == -d || (k2 != d && v2[k2o - 1] < v2[k2o + 1]) {
                v2[k2o + 1]
            } else {
                v2[k2o - 1] + 1
            };
            let mut y2 = x2 - k2;
            while x2 < n && y2 < m && at(a, n - x2 - 1) == at(b, m - y2 - 1) {
                x2 += 1;
                y2 += 1;
            }
            v2[k2o] = x2;
            if x2 > n {
                k2end += 2;
            } else if y2 > m {
                k2start += 2;
            } else if !front {
                let k1o = offset + delta - k2;
                if k1o >= 0 && k1o < len && v1[k1o as usize] != -1 {
                    let x1 = v1[k1o as usize];
                    let y1 = offset + x1 - k1o;
                    if x1 >= n - x2 {
                        return Some((x1 as usize, y1 as usize));
                    }
                }
            }
            k2 += 2;
        }
    }
    None
}

/// A piece of a 3-way comparison (R-3.4.10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Chunk {
    /// One element present in all three, aligned: indices into base, local and remote.
    Stable(usize, usize, usize),
    /// A stretch between two stable elements where at least one side differs from the base.
    Unstable {
        /// The base's elements.
        base: Range<usize>,
        /// The local side's elements.
        local: Range<usize>,
        /// The remote side's elements.
        remote: Range<usize>,
    },
}

/// Splits three sequences into stable elements (matched in both diffs against the base) and
/// the unstable stretches between them.
pub(crate) fn diff3(base: &[u32], local: &[u32], remote: &[u32]) -> Vec<Chunk> {
    let mut to_local = vec![None; base.len()];
    for (i, j) in matches(base, local) {
        to_local[i] = Some(j);
    }
    let mut to_remote = vec![None; base.len()];
    for (i, k) in matches(base, remote) {
        to_remote[i] = Some(k);
    }
    let mut chunks = Vec::new();
    // The first element of each sequence not yet in a chunk.
    let (mut at_b, mut at_l, mut at_r) = (0, 0, 0);
    loop {
        let next = (at_b..base.len()).find_map(|x| Some((x, to_local[x]?, to_remote[x]?)));
        let Some((sync_b, sync_l, sync_r)) = next else {
            if at_b < base.len() || at_l < local.len() || at_r < remote.len() {
                chunks.push(Chunk::Unstable {
                    base: at_b..base.len(),
                    local: at_l..local.len(),
                    remote: at_r..remote.len(),
                });
            }
            return chunks;
        };
        if sync_b > at_b || sync_l > at_l || sync_r > at_r {
            chunks.push(Chunk::Unstable {
                base: at_b..sync_b,
                local: at_l..sync_l,
                remote: at_r..sync_r,
            });
        }
        chunks.push(Chunk::Stable(sync_b, sync_l, sync_r));
        (at_b, at_l, at_r) = (sync_b + 1, sync_l + 1, sync_r + 1);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn lcs_len(a: &[u32], b: &[u32]) -> usize {
        let mut t = vec![vec![0usize; b.len() + 1]; a.len() + 1];
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                t[i][j] = if a[i] == b[j] {
                    t[i + 1][j + 1] + 1
                } else {
                    t[i + 1][j].max(t[i][j + 1])
                };
            }
        }
        t[0][0]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]

        #[test]
        fn matches_are_a_longest_common_subsequence(
            a in proptest::collection::vec(0u32..4, 0..24),
            b in proptest::collection::vec(0u32..4, 0..24),
        ) {
            let m = matches(&a, &b);
            for w in m.windows(2) {
                prop_assert!(w[0].0 < w[1].0 && w[0].1 < w[1].1);
            }
            for &(i, j) in &m {
                prop_assert_eq!(a[i], b[j]);
            }
            prop_assert_eq!(m.len(), lcs_len(&a, &b));
        }

        #[test]
        fn diff3_chunks_cover_every_element_once(
            base in proptest::collection::vec(0u32..5, 0..16),
            local in proptest::collection::vec(0u32..5, 0..16),
            remote in proptest::collection::vec(0u32..5, 0..16),
        ) {
            let (mut i, mut j, mut k) = (0, 0, 0);
            for c in diff3(&base, &local, &remote) {
                match c {
                    Chunk::Stable(x, y, z) => {
                        prop_assert_eq!((x, y, z), (i, j, k));
                        prop_assert!(base[x] == local[y] && base[x] == remote[z]);
                        (i, j, k) = (x + 1, y + 1, z + 1);
                    }
                    Chunk::Unstable { base: b, local: l, remote: r } => {
                        prop_assert_eq!((b.start, l.start, r.start), (i, j, k));
                        (i, j, k) = (b.end, l.end, r.end);
                    }
                }
            }
            prop_assert_eq!((i, j, k), (base.len(), local.len(), remote.len()));
        }
    }

    #[test]
    fn diff3_finds_disjoint_changes() {
        let c = diff3(&[1, 2, 3, 4, 5], &[1, 9, 3, 4, 5], &[1, 2, 3, 4, 8]);
        assert_eq!(
            c,
            vec![
                Chunk::Stable(0, 0, 0),
                Chunk::Unstable {
                    base: 1..2,
                    local: 1..2,
                    remote: 1..2
                },
                Chunk::Stable(2, 2, 2),
                Chunk::Stable(3, 3, 3),
                Chunk::Unstable {
                    base: 4..5,
                    local: 4..5,
                    remote: 4..5
                },
            ]
        );
        assert_eq!(matches(&[1, 2], &[3, 4]), vec![]);
        assert_eq!(diff3(&[], &[], &[]), vec![]);
    }
}
