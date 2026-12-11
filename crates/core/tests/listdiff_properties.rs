// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! Property tests for the row operations replayed on the Qt model.

use oh_playlist_editor_core::listdiff::{Plan, RowOp, apply, plan};
use proptest::prelude::*;
use proptest::sample::subsequence;

/// An old list of unique items, and a new list made by removing some of
/// them, shuffling the rest and inserting fresh items anywhere.
fn old_and_new() -> impl Strategy<Value = (Vec<u32>, Vec<u32>)> {
    (0usize..40).prop_flat_map(|len| {
        let old: Vec<u32> = (0..u32::try_from(len).unwrap()).collect();
        (
            Just(old.clone()),
            subsequence(old, 0..=len),
            proptest::collection::vec((any::<prop::sample::Index>(), 1000u32..1010), 0..8),
        )
            .prop_flat_map(|(old, kept, inserts)| {
                (Just(old), Just(kept).prop_shuffle(), Just(inserts))
            })
            .prop_map(|(old, mut new, inserts)| {
                for (index, item) in inserts {
                    if !new.contains(&item) {
                        let at = index.index(new.len() + 1);
                        new.insert(at, item);
                    }
                }
                (old, new)
            })
    })
}

proptest! {
    #[test]
    fn replaying_the_plan_gives_the_new_list((old, new) in old_and_new()) {
        let Plan::Ops(ops) = plan(&old, &new, usize::MAX) else {
            panic!("no reset without a limit");
        };
        // Check every step stays in bounds, as Qt requires.
        let mut list = old.clone();
        for op in &ops {
            match *op {
                RowOp::Remove { first, last } => prop_assert!(first <= last && last < list.len()),
                RowOp::Move { from, to } => prop_assert!(from != to && from < list.len() && to < list.len()),
                RowOp::Insert { first, last } => prop_assert!(first <= last && first <= list.len()),
            }
            apply(&mut list, std::slice::from_ref(op), &new);
        }
        prop_assert_eq!(list, new);
    }

    #[test]
    fn a_single_moved_row_is_a_single_move(len in 2usize..30, from in any::<prop::sample::Index>(), to in any::<prop::sample::Index>()) {
        let old: Vec<u32> = (0..u32::try_from(len).unwrap()).collect();
        let mut new = old.clone();
        let item = new.remove(from.index(len));
        new.insert(to.index(len), item);
        let Plan::Ops(ops) = plan(&old, &new, usize::MAX) else { panic!() };
        prop_assert!(ops.len() <= 1);
    }
}
