// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! An open playlist: the model, its file, and the undo history.
//!
//! All edits go through [`Document`] methods, which record them in the
//! history, so every edit can be undone.

use std::path::{Path, PathBuf};

use crate::encoding::SourceEncoding;
use crate::error::{Error, Result};
use crate::formats::{self, Format, M3uEncoding, WriteHint, WriteOptions};
use crate::history::{Change, Command, Edit, EditKind, History};
use crate::io;
use crate::model::{Entry, EntryId, EntryInfo, Location, PathMode, Playlist, TrackMeta};
use crate::paths::MountTable;

/// A new entry to add.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewEntry {
    pub location: Location,
    pub path_mode: PathMode,
    /// Tags of the file, if already read. New entries take their playlist
    /// info (`#EXTINF` text etc.) from the tags.
    pub meta: Option<TrackMeta>,
}

/// Settings that affect how a document is saved.
#[derive(Debug, Clone, Copy)]
pub struct SaveOptions<'a> {
    pub m3u_encoding: M3uEncoding,
    pub mounts: &'a MountTable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    playlist: Playlist,
    history: History,
    path: Option<PathBuf>,
    format: Format,
    encoding: SourceEncoding,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    /// A new, empty, untitled playlist (saved as M3U8 by default).
    pub fn new() -> Self {
        Self {
            playlist: Playlist::new(),
            history: History::default(),
            path: None,
            format: Format::M3u8,
            encoding: SourceEncoding::Utf8,
        }
    }

    /// Opens a playlist file.
    pub fn open(path: &Path) -> Result<Self> {
        let bytes = io::read_file(path)?;
        let loaded = formats::read(&bytes, path)?;
        Ok(Self {
            playlist: loaded.playlist,
            history: History::default(),
            path: Some(std::path::absolute(path).map_err(|source| Error::io(path, source))?),
            format: loaded.format,
            encoding: loaded.encoding,
        })
    }

    pub fn playlist(&self) -> &Playlist {
        &self.playlist
    }

    /// The file this document was opened from or last saved to.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn format(&self) -> Format {
        self.format
    }

    /// The encoding of the file on disk.
    pub fn source_encoding(&self) -> SourceEncoding {
        self.encoding
    }

    pub fn history(&self) -> &History {
        &self.history
    }

    /// Whether there are changes since the document was opened or saved.
    pub fn is_modified(&self) -> bool {
        self.history.is_modified()
    }

    pub fn undo(&mut self) -> Option<Change> {
        self.history.undo(&mut self.playlist)
    }

    pub fn redo(&mut self) -> Option<Change> {
        self.history.redo(&mut self.playlist)
    }

    /// Saves to the current file in the current format.
    pub fn save(&mut self, options: &SaveOptions<'_>) -> Result<Vec<WriteHint>> {
        let path = self.path.clone().ok_or(Error::Untitled)?;
        self.save_as(&path, self.format, options)
    }

    /// Saves to `path` in `format`. Relative paths are computed for the
    /// folder of `path`, so saving into another folder keeps them working.
    /// The document then refers to the new file.
    pub fn save_as(
        &mut self,
        path: &Path,
        format: Format,
        options: &SaveOptions<'_>,
    ) -> Result<Vec<WriteHint>> {
        let path = std::path::absolute(path).map_err(|source| Error::io(path, source))?;
        let written = formats::write(
            &self.playlist,
            &path,
            &WriteOptions {
                format,
                m3u_encoding: options.m3u_encoding,
                source_encoding: self.encoding,
                mounts: options.mounts,
            },
        );
        io::write_atomic(&path, &written.bytes)?;

        let kept_windows_1252 = options.m3u_encoding == M3uEncoding::KeepOriginal
            && self.encoding == SourceEncoding::Windows1252
            && matches!(format, Format::M3u | Format::Pls)
            && !written.hints.contains(&WriteHint::EncodingFallback);
        self.encoding = if kept_windows_1252 {
            SourceEncoding::Windows1252
        } else {
            SourceEncoding::Utf8
        };
        self.path = Some(path);
        self.format = format;
        self.history.mark_saved();
        Ok(written.hints)
    }

    // ---- Edits (all undoable) ----

    /// Inserts new entries before `index` (clamped to the end). Returns the
    /// ids of the new entries.
    pub fn insert(&mut self, index: usize, new_entries: Vec<NewEntry>) -> (Vec<EntryId>, Change) {
        let entries: Vec<Entry> = new_entries
            .into_iter()
            .map(|new| {
                let mut entry = self.playlist.new_entry(new.location, new.path_mode);
                if let Some(meta) = new.meta {
                    entry.info = EntryInfo::from_meta(&meta);
                    entry.meta = Some(meta);
                }
                entry
            })
            .collect();
        let ids = entries.iter().map(Entry::id).collect();
        let count = entries.len();
        let change = self.apply(EditKind::Add, count, Command::Insert { index, entries });
        (ids, change)
    }

    /// Removes entries. Returns `None` if none of the ids exist.
    pub fn remove(&mut self, ids: &[EntryId]) -> Option<Change> {
        let removed: Vec<(usize, Entry)> = self
            .playlist
            .entries()
            .iter()
            .enumerate()
            .filter(|(_, entry)| ids.contains(&entry.id()))
            .map(|(index, entry)| (index, entry.clone()))
            .collect();
        if removed.is_empty() {
            return None;
        }
        let count = removed.len();
        Some(self.apply(EditKind::Remove, count, Command::Remove { removed }))
    }

    /// Moves entries as a block (keeping their relative order) so that they
    /// end up before the entry currently at `index` (or at the end).
    /// Returns `None` if nothing would change.
    pub fn move_to(&mut self, ids: &[EntryId], index: usize) -> Option<Change> {
        let before = self.playlist.order();
        let index = index.min(before.len());
        let moved: Vec<EntryId> = before
            .iter()
            .copied()
            .filter(|id| ids.contains(id))
            .collect();
        if moved.is_empty() {
            return None;
        }
        let insert_at = before[..index]
            .iter()
            .filter(|id| !ids.contains(id))
            .count();
        let mut after: Vec<EntryId> = before
            .iter()
            .copied()
            .filter(|id| !ids.contains(id))
            .collect();
        after.splice(insert_at..insert_at, moved.iter().copied());
        self.reorder(after, EditKind::Move)
    }

    /// Puts the entries in a new order (a permutation of the current ids),
    /// e.g. after sorting. Returns `None` if the order is unchanged.
    pub fn reorder(&mut self, order: Vec<EntryId>, kind: EditKind) -> Option<Change> {
        let before = self.playlist.order();
        let mut sorted_before = before.clone();
        let mut sorted_after = order.clone();
        sorted_before.sort_unstable();
        sorted_after.sort_unstable();
        if before == order || sorted_before != sorted_after {
            return None;
        }
        let count = before.len();
        Some(self.apply(
            kind,
            count,
            Command::Reorder {
                before,
                after: order,
            },
        ))
    }

    /// Sets the path mode of entries. Returns `None` if nothing changes.
    pub fn set_path_mode(&mut self, ids: &[EntryId], mode: PathMode) -> Option<Change> {
        self.update(EditKind::ChangePathMode, ids, |entry| {
            if entry.path_mode == mode || !matches!(entry.location, Location::Local(_)) {
                return false;
            }
            entry.path_mode = mode;
            true
        })
    }

    /// Points entries at new locations (relinking). Tags read from the old
    /// file are dropped (undo brings them back); the playlist's own text
    /// stays.
    pub fn relink(&mut self, changes: &[(EntryId, Location)]) -> Option<Change> {
        let ids: Vec<EntryId> = changes.iter().map(|(id, _)| *id).collect();
        self.update(EditKind::Relink, &ids, |entry| {
            let Some((_, location)) = changes.iter().find(|(id, _)| *id == entry.id()) else {
                return false;
            };
            if entry.location == *location {
                return false;
            }
            entry.location = location.clone();
            entry.meta = None;
            true
        })
    }

    /// "Refresh metadata from file": stores freshly read tags and replaces
    /// the entries' playlist info (`#EXTINF` text etc.) with them.
    pub fn refresh_metadata(&mut self, tags: &[(EntryId, TrackMeta)]) -> Option<Change> {
        let ids: Vec<EntryId> = tags.iter().map(|(id, _)| *id).collect();
        self.update(EditKind::RefreshMetadata, &ids, |entry| {
            let Some((_, meta)) = tags.iter().find(|(id, _)| *id == entry.id()) else {
                return false;
            };
            let info = EntryInfo::from_meta(meta);
            if entry.info == info && entry.meta.as_ref() == Some(meta) {
                return false;
            }
            entry.info = info;
            entry.meta = Some(meta.clone());
            true
        })
    }

    /// Sets the playlist name (M3U `#PLAYLIST:`, XSPF `<title>`).
    pub fn rename(&mut self, name: Option<String>) -> Option<Change> {
        let name = name
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty());
        if name == self.playlist.name {
            return None;
        }
        let before = self.playlist.name.clone();
        Some(self.apply(
            EditKind::Rename,
            1,
            Command::Rename {
                before,
                after: name,
            },
        ))
    }

    /// Stores tags read in the background after opening, without recording
    /// an edit: it does not change what the user sees as the playlist's
    /// content. (Entries without `#EXTINF` text take their display text
    /// from these tags when saved.)
    pub fn attach_meta(&mut self, id: EntryId, meta: TrackMeta) -> Option<usize> {
        let index = self.playlist.index_of(id)?;
        let mut entry = self.playlist.entries()[index].clone();
        entry.meta = Some(meta);
        self.playlist.replace(entry);
        Some(index)
    }

    // ---- Internals ----

    fn apply(&mut self, kind: EditKind, count: usize, command: Command) -> Change {
        self.history.apply(
            &mut self.playlist,
            Edit {
                kind,
                count,
                command,
            },
        )
    }

    /// Records an in-place change of the given entries, made by `change`,
    /// which returns whether it changed the entry.
    fn update(
        &mut self,
        kind: EditKind,
        ids: &[EntryId],
        mut change: impl FnMut(&mut Entry) -> bool,
    ) -> Option<Change> {
        let mut before = Vec::new();
        let mut after = Vec::new();
        for entry in self.playlist.entries() {
            if !ids.contains(&entry.id()) {
                continue;
            }
            let mut changed = entry.clone();
            if change(&mut changed) {
                before.push(entry.clone());
                after.push(changed);
            }
        }
        if after.is_empty() {
            return None;
        }
        let count = after.len();
        Some(self.apply(kind, count, Command::Replace { before, after }))
    }
}
