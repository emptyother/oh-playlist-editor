// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! Turning "the rows were A, now they are B" into row operations.
//!
//! A Qt item model must announce every change before making it, one
//! contiguous block at a time (`beginRemoveRows`, `beginMoveRows`, ...).
//! Core edits change the playlist in one step, so the app keeps its own
//! copy of the displayed rows and replays the difference with the
//! operations planned here. Views then keep their scroll position, and
//! selections follow moved rows.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

/// One step that turns the old list into the new one. Indices refer to the
/// list as it is when the step is applied; `first..=last` are inclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowOp {
    Remove {
        first: usize,
        last: usize,
    },
    /// Take the row at `from` out, then put it at `to` (an index into the
    /// list after the removal). `from != to`.
    Move {
        from: usize,
        to: usize,
    },
    /// Rows `first..=last` of the new list are new.
    Insert {
        first: usize,
        last: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// Apply these in order. Removals come first (from the end), then
    /// moves, then insertions (from the start).
    Ops(Vec<RowOp>),
    /// More than `max_moves` rows would move (e.g. after sorting): a reset
    /// is cheaper.
    Reset,
}

/// Plans the operations from `old` to `new`. Items are unique within each
/// list. The number of moves is minimal: rows on a longest increasing
/// subsequence stay where they are.
pub fn plan<T: Copy + Eq + Hash>(old: &[T], new: &[T], max_moves: usize) -> Plan {
    let old_set: HashSet<T> = old.iter().copied().collect();
    let new_set: HashSet<T> = new.iter().copied().collect();
    let mut ops = Vec::new();

    // Removals, from the end so earlier indices stay valid.
    let mut current: Vec<T> = old.to_vec();
    let mut index = old.len();
    while index > 0 {
        index -= 1;
        if new_set.contains(&old[index]) {
            continue;
        }
        let last = index;
        while index > 0 && !new_set.contains(&old[index - 1]) {
            index -= 1;
        }
        ops.push(RowOp::Remove { first: index, last });
        current.drain(index..=last);
    }

    // Moves: everything off the longest increasing subsequence moves once,
    // to just after the item that precedes it in the target order.
    let target: Vec<T> = new
        .iter()
        .copied()
        .filter(|item| old_set.contains(item))
        .collect();
    let position: HashMap<T, usize> = current
        .iter()
        .enumerate()
        .map(|(i, item)| (*item, i))
        .collect();
    let sequence: Vec<usize> = target.iter().map(|item| position[item]).collect();
    let staying: HashSet<T> = longest_increasing_subsequence(&sequence)
        .into_iter()
        .map(|k| target[k])
        .collect();
    if target.len() - staying.len() > max_moves {
        return Plan::Reset;
    }
    for (k, item) in target.iter().enumerate() {
        if staying.contains(item) {
            continue;
        }
        let from = index_of(&current, item);
        current.remove(from);
        let to = match k {
            0 => 0,
            _ => index_of(&current, &target[k - 1]) + 1,
        };
        current.insert(to, *item);
        if from != to {
            ops.push(RowOp::Move { from, to });
        }
    }
    debug_assert!(current == target);

    // Insertions, from the start: everything before them is in place.
    let mut index = 0;
    while index < new.len() {
        if !old_set.contains(&new[index]) {
            let first = index;
            while index + 1 < new.len() && !old_set.contains(&new[index + 1]) {
                index += 1;
            }
            ops.push(RowOp::Insert { first, last: index });
        }
        index += 1;
    }
    Plan::Ops(ops)
}

fn index_of<T: Eq>(list: &[T], item: &T) -> usize {
    list.iter()
        .position(|x| x == item)
        .expect("item is in the list")
}

/// Indices (into `values`) of a longest strictly increasing subsequence,
/// in O(n log n).
fn longest_increasing_subsequence(values: &[usize]) -> Vec<usize> {
    // tails[len - 1]: index of the smallest tail of an increasing run of
    // length `len`; previous[i]: index before i in its run.
    let mut tails: Vec<usize> = Vec::new();
    let mut previous: Vec<Option<usize>> = vec![None; values.len()];
    for (i, &value) in values.iter().enumerate() {
        let length = tails.partition_point(|&t| values[t] < value);
        previous[i] = length.checked_sub(1).map(|l| tails[l]);
        if length == tails.len() {
            tails.push(i);
        } else {
            tails[length] = i;
        }
    }
    let mut result = Vec::with_capacity(tails.len());
    let mut cursor = tails.last().copied();
    while let Some(i) = cursor {
        result.push(i);
        cursor = previous[i];
    }
    result.reverse();
    result
}

/// Applies a plan's operations to a list (what the app does to its rows,
/// with model notifications around each step). `new` supplies inserted
/// items.
pub fn apply<T: Copy>(list: &mut Vec<T>, ops: &[RowOp], new: &[T]) {
    for op in ops {
        match *op {
            RowOp::Remove { first, last } => {
                list.drain(first..=last);
            }
            RowOp::Move { from, to } => {
                let item = list.remove(from);
                list.insert(to, item);
            }
            RowOp::Insert { first, last } => {
                list.splice(first..first, new[first..=last].iter().copied());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ops(old: &[u32], new: &[u32]) -> Vec<RowOp> {
        match plan(old, new, usize::MAX) {
            Plan::Ops(ops) => {
                let mut list = old.to_vec();
                apply(&mut list, &ops, new);
                assert_eq!(list, new);
                ops
            }
            Plan::Reset => panic!("unexpected reset"),
        }
    }

    #[test]
    fn removal_and_insertion_ranges() {
        assert_eq!(
            ops(&[1, 2, 3, 4, 5], &[1, 4]),
            [
                RowOp::Remove { first: 4, last: 4 },
                RowOp::Remove { first: 1, last: 2 }
            ]
        );
        assert_eq!(
            ops(&[1, 4], &[1, 2, 3, 4, 5]),
            [
                RowOp::Insert { first: 1, last: 2 },
                RowOp::Insert { first: 4, last: 4 }
            ]
        );
        assert_eq!(ops(&[1, 2, 3], &[1, 2, 3]), []);
    }

    #[test]
    fn moving_one_row_is_one_move() {
        assert_eq!(
            ops(&[1, 2, 3, 4, 5], &[2, 3, 4, 5, 1]),
            [RowOp::Move { from: 0, to: 4 }]
        );
        assert_eq!(
            ops(&[1, 2, 3, 4, 5], &[5, 1, 2, 3, 4]),
            [RowOp::Move { from: 4, to: 0 }]
        );
        assert_eq!(ops(&[1, 2, 3, 4, 5], &[1, 4, 2, 3, 5]).len(), 1);
    }

    #[test]
    fn block_move_of_scattered_rows() {
        // Rows 2 and 4 dragged to the end: two moves.
        assert_eq!(ops(&[1, 2, 3, 4, 5, 6], &[1, 3, 5, 6, 2, 4]).len(), 2);
    }

    #[test]
    fn many_moves_become_a_reset() {
        let old: Vec<u32> = (0..100).collect();
        let new: Vec<u32> = (0..100).rev().collect();
        assert_eq!(plan(&old, &new, 50), Plan::Reset);
        assert!(matches!(plan(&old, &new, 99), Plan::Ops(_)));
    }

    #[test]
    fn longest_increasing_subsequence_examples() {
        assert_eq!(longest_increasing_subsequence(&[]), Vec::<usize>::new());
        assert_eq!(longest_increasing_subsequence(&[3, 1, 2]), [1, 2]);
        assert_eq!(longest_increasing_subsequence(&[0, 4, 1, 2, 3]).len(), 4);
    }
}
