// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! Undo/redo history (command pattern).
//!
//! Every edit of a [`crate::document::Document`] is recorded as a command
//! that can be applied and reverted. The history remembers its position at
//! the last save, so the document is modified exactly when the current
//! position differs from it, also after undoing back to the saved state.

use crate::model::{Entry, EntryId, Playlist};

/// What an edit did, so the UI can label it ("Undo Remove").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditKind {
    Add,
    Remove,
    Move,
    Sort,
    Relink,
    ChangePathMode,
    RefreshMetadata,
    Rename,
}

/// An entry of the undo history: the kind of edit, how many entries it
/// touched, and the command itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub kind: EditKind,
    pub count: usize,
    pub(crate) command: Command,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Command {
    Insert {
        index: usize,
        entries: Vec<Entry>,
    },
    Remove {
        removed: Vec<(usize, Entry)>,
    },
    Reorder {
        before: Vec<EntryId>,
        after: Vec<EntryId>,
    },
    Replace {
        before: Vec<Entry>,
        after: Vec<Entry>,
    },
    Rename {
        before: Option<String>,
        after: Option<String>,
    },
}

/// How the entry list changed, so the UI can update its model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// Entries now at these indices (ascending) were inserted.
    Inserted(Vec<usize>),
    /// Entries at these indices (ascending, before the change) were removed.
    Removed(Vec<usize>),
    /// The order changed; the set of entries did not.
    Reordered,
    /// Entries at these indices were changed in place.
    Updated(Vec<usize>),
    /// The playlist name changed.
    Renamed,
}

impl Command {
    pub(crate) fn apply(&self, playlist: &mut Playlist) -> Change {
        match self {
            Command::Insert { index, entries } => {
                let start = (*index).min(playlist.len());
                playlist.insert_at(start, entries.clone());
                Change::Inserted((start..start + entries.len()).collect())
            }
            Command::Remove { removed } => {
                let ids: Vec<EntryId> = removed.iter().map(|(_, entry)| entry.id()).collect();
                let indices = playlist
                    .remove_ids(&ids)
                    .into_iter()
                    .map(|(index, _)| index)
                    .collect();
                Change::Removed(indices)
            }
            Command::Reorder { after, .. } => {
                playlist.set_order(after);
                Change::Reordered
            }
            Command::Replace { after, .. } => replace_all(playlist, after),
            Command::Rename { after, .. } => {
                playlist.name.clone_from(after);
                Change::Renamed
            }
        }
    }

    pub(crate) fn revert(&self, playlist: &mut Playlist) -> Change {
        match self {
            Command::Insert { entries, .. } => {
                let ids: Vec<EntryId> = entries.iter().map(Entry::id).collect();
                let indices = playlist
                    .remove_ids(&ids)
                    .into_iter()
                    .map(|(index, _)| index)
                    .collect();
                Change::Removed(indices)
            }
            Command::Remove { removed } => {
                playlist.restore(removed.clone());
                Change::Inserted(removed.iter().map(|(index, _)| *index).collect())
            }
            Command::Reorder { before, .. } => {
                playlist.set_order(before);
                Change::Reordered
            }
            Command::Replace { before, .. } => replace_all(playlist, before),
            Command::Rename { before, .. } => {
                playlist.name.clone_from(before);
                Change::Renamed
            }
        }
    }
}

fn replace_all(playlist: &mut Playlist, entries: &[Entry]) -> Change {
    let mut indices: Vec<usize> = entries
        .iter()
        .filter_map(|entry| {
            let index = playlist.index_of(entry.id())?;
            playlist.replace(entry.clone());
            Some(index)
        })
        .collect();
    indices.sort_unstable();
    Change::Updated(indices)
}

/// The undo and redo stacks plus the saved position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct History {
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    /// Length of the undo stack when the document was last saved (or
    /// opened); `None` if that state can no longer be reached.
    saved_at: Option<usize>,
}

impl Default for History {
    fn default() -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            saved_at: Some(0),
        }
    }
}

impl History {
    /// Applies an edit to the playlist and records it.
    pub(crate) fn apply(&mut self, playlist: &mut Playlist, edit: Edit) -> Change {
        let change = edit.command.apply(playlist);
        if self.saved_at.is_some_and(|saved| saved > self.undo.len()) {
            // The saved state was in the redo stack, which is discarded now.
            self.saved_at = None;
        }
        self.redo.clear();
        self.undo.push(edit);
        change
    }

    pub(crate) fn undo(&mut self, playlist: &mut Playlist) -> Option<Change> {
        let edit = self.undo.pop()?;
        let change = edit.command.revert(playlist);
        self.redo.push(edit);
        Some(change)
    }

    pub(crate) fn redo(&mut self, playlist: &mut Playlist) -> Option<Change> {
        let edit = self.redo.pop()?;
        let change = edit.command.apply(playlist);
        self.undo.push(edit);
        Some(change)
    }

    /// The edit that undo would revert: its kind and entry count.
    pub fn next_undo(&self) -> Option<(EditKind, usize)> {
        self.undo.last().map(|edit| (edit.kind, edit.count))
    }

    /// The edit that redo would apply again.
    pub fn next_redo(&self) -> Option<(EditKind, usize)> {
        self.redo.last().map(|edit| (edit.kind, edit.count))
    }

    pub fn is_modified(&self) -> bool {
        self.saved_at != Some(self.undo.len())
    }

    pub(crate) fn mark_saved(&mut self) {
        self.saved_at = Some(self.undo.len());
    }
}
