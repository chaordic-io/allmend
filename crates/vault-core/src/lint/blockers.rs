// SPDX-License-Identifier: AGPL-3.0-or-later
//! `unknown-blocker` and `blocker-cycle` (R-3.1.70): a `@blocked-by` id no task has, and the
//! tasks whose blockers lead back to them, on open tasks only: a done or cancelled task's
//! blockers affect nothing (R-3.2.34), so they neither warn nor make a cycle (review question
//! Q6, docs/decisions/2026-12-21-the-owner-answers-the-21-open-review-questions.md). Cycles are found with an iterative Tarjan over the
//! resolved edges, linear in tasks plus edges and without recursion, so no chain of blockers,
//! however long or looped, can overflow or loop.

use std::collections::HashMap;

use super::{Code, Diagnostic, diag};
use crate::ids::TaskId;
use crate::model::{KnownKey, TaskStatus};
use crate::ops::NoteSet;

/// A task: its note's position in the set and its position in the note.
type Node = (usize, usize);

pub(super) fn lint_blockers(set: &NoteSet<'_>, out: &mut Vec<Diagnostic>) {
    let all = set.notes();
    let mut nodes: Vec<Node> = Vec::new();
    let mut index_of: HashMap<Node, usize> = HashMap::new();
    let mut edges: Vec<Vec<usize>> = Vec::new();
    let mut node = |at: Node, nodes: &mut Vec<Node>, edges: &mut Vec<Vec<usize>>| {
        *index_of.entry(at).or_insert_with(|| {
            nodes.push(at);
            edges.push(Vec::new());
            nodes.len() - 1
        })
    };
    for (ni, n) in all.iter().enumerate() {
        for (ti, t) in n.tasks.iter().enumerate() {
            let values = t.blocked_by();
            // A closed task has no edges, so every task on a cycle is open.
            if values.is_empty() || t.status != TaskStatus::Open {
                continue;
            }
            let from = node((ni, ti), &mut nodes, &mut edges);
            for v in values {
                // An invalid id is `invalid-token-value` already (R-3.1.55).
                let Ok(id) = TaskId::parse(v) else { continue };
                if let Some(at) = set.find_task_at(&id) {
                    let to = node(at, &mut nodes, &mut edges);
                    edges[from].push(to);
                    continue;
                }
                let span = t
                    .tokens_with(KnownKey::BlockedBy.as_str())
                    .find(|k| k.value.as_deref().map(str::trim) == Some(v))
                    .map_or(t.location.line_span, |k| k.span);
                out.push(diag(
                    Code::UnknownBlocker,
                    n.path.as_str(),
                    Some(n),
                    Some(span),
                    format!("no task has the id `{v}`, so it blocks nothing"),
                ));
            }
        }
    }
    for i in in_cycles(&edges) {
        let (ni, ti) = nodes[i];
        let n = all[ni];
        out.push(diag(
            Code::BlockerCycle,
            n.path.as_str(),
            Some(n),
            Some(n.tasks[ti].location.line_span),
            "the task's blockers lead back to it, so none of them can be finished first".to_owned(),
        ));
    }
}

/// The nodes on a cycle: those in a strongly connected component of two or more, or with an
/// edge to themselves. Tarjan's algorithm with an explicit stack.
pub(super) fn in_cycles(edges: &[Vec<usize>]) -> Vec<usize> {
    const UNSEEN: usize = usize::MAX;
    let n = edges.len();
    let mut index = vec![UNSEEN; n];
    let mut low = vec![0; n];
    let mut on_stack = vec![false; n];
    let mut stack: Vec<usize> = Vec::new();
    let mut next = 0;
    let mut out = Vec::new();
    for root in 0..n {
        if index[root] != UNSEEN {
            continue;
        }
        // (node, next edge to look at)
        let mut work: Vec<(usize, usize)> = vec![(root, 0)];
        index[root] = next;
        low[root] = next;
        next += 1;
        stack.push(root);
        on_stack[root] = true;
        while let Some(&mut (v, ref mut e)) = work.last_mut() {
            if let Some(&w) = edges[v].get(*e) {
                *e += 1;
                if index[w] == UNSEEN {
                    index[w] = next;
                    low[w] = next;
                    next += 1;
                    stack.push(w);
                    on_stack[w] = true;
                    work.push((w, 0));
                } else if on_stack[w] {
                    low[v] = low[v].min(index[w]);
                }
                continue;
            }
            work.pop();
            if let Some(&(parent, _)) = work.last() {
                low[parent] = low[parent].min(low[v]);
            }
            if low[v] == index[v] {
                let mut component = Vec::new();
                while let Some(w) = stack.pop() {
                    on_stack[w] = false;
                    component.push(w);
                    if w == v {
                        break;
                    }
                }
                if component.len() > 1 || edges[v].contains(&v) {
                    out.extend(component);
                }
            }
        }
    }
    out.sort_unstable();
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::in_cycles;
    use proptest::prelude::*;

    #[test]
    fn r_3_1_70_cycles_are_found_without_recursion() {
        // R-3.1.70: a two-cycle, a self-loop, a chain into a cycle (not itself on it), and a
        // chain of 200 000 links, which a recursive search would overflow on.
        assert_eq!(in_cycles(&[vec![1], vec![0]]), [0, 1]);
        assert_eq!(in_cycles(&[vec![0]]), [0]);
        assert_eq!(in_cycles(&[vec![1], vec![2], vec![1]]), [1, 2]);
        assert_eq!(in_cycles(&[vec![1], vec![2], vec![]]), [0usize; 0]);
        let n = 200_000;
        let mut chain: Vec<Vec<usize>> = (0..n).map(|i| vec![i + 1]).collect();
        chain[n - 1] = vec![];
        assert_eq!(in_cycles(&chain), [0usize; 0]);
        chain[n - 1] = vec![0];
        assert_eq!(in_cycles(&chain).len(), n);
    }

    /// Whether `to` can be reached from `from` in one or more steps.
    fn reaches(edges: &[Vec<usize>], from: usize, to: usize) -> bool {
        let mut seen = vec![false; edges.len()];
        let mut todo = edges[from].clone();
        while let Some(v) = todo.pop() {
            if v == to {
                return true;
            }
            if !std::mem::replace(&mut seen[v], true) {
                todo.extend(&edges[v]);
            }
        }
        false
    }

    proptest! {
        #[test]
        fn r_3_1_70_a_node_is_on_a_cycle_exactly_when_it_reaches_itself(
            edges in (1usize..12).prop_flat_map(|n| {
                prop::collection::vec(prop::collection::vec(0..n, 0..3), n)
            })
        ) {
            // R-3.1.70
            let found = in_cycles(&edges);
            let expected: Vec<usize> =
                (0..edges.len()).filter(|&v| reaches(&edges, v, v)).collect();
            prop_assert_eq!(found, expected);
        }
    }
}
