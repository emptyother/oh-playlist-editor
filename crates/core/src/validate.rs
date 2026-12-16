// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! Checking whether the files of a playlist exist.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::model::{Entry, EntryId, Location, Playlist};

/// The state of an entry's location.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryStatus {
    /// A readable file.
    Ok,
    /// Nothing exists at the path.
    Missing,
    /// Something exists at the path, but it is not a file (e.g. a folder).
    NotAFile,
    /// The file exists but cannot be opened for reading.
    Unreadable,
    /// A URL, which is not checked.
    Remote,
    /// A path that cannot be resolved on this system ([`Location::Foreign`]).
    Unresolvable,
}

impl EntryStatus {
    /// Whether the entry needs the user's attention (shown as missing).
    pub fn is_problem(self) -> bool {
        matches!(
            self,
            EntryStatus::Missing
                | EntryStatus::NotAFile
                | EntryStatus::Unreadable
                | EntryStatus::Unresolvable
        )
    }
}

/// Checks one location. Files are opened read-only, never modified.
pub fn check(location: &Location) -> EntryStatus {
    match location {
        Location::Local(path) => check_path(path),
        Location::Url(_) => EntryStatus::Remote,
        Location::Foreign(_) => EntryStatus::Unresolvable,
    }
}

fn check_path(path: &Path) -> EntryStatus {
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => match File::open(path) {
            Ok(_) => EntryStatus::Ok,
            Err(_) => EntryStatus::Unreadable,
        },
        Ok(_) => EntryStatus::NotAFile,
        Err(error) if error.kind() == ErrorKind::PermissionDenied => EntryStatus::Unreadable,
        Err(_) => EntryStatus::Missing,
    }
}

/// What "Show in Folder" shows for an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reveal {
    /// Something exists at the path: show its folder with it selected.
    Item(PathBuf),
    /// Nothing exists at the path, but its folder does: show the folder
    /// without selecting anything.
    Folder(PathBuf),
}

/// What the row menu can do with an entry's file. Found with
/// [`file_actions`], which looks at the file system when the menu opens, so
/// it does not depend on a status that may be stale.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileActions {
    /// "Show in Folder"; `None` (disabled) if neither the path nor its
    /// folder exists, or for URLs and foreign paths.
    pub reveal: Option<Reveal>,
    /// "Open With": the file, if it is a readable file.
    pub open: Option<PathBuf>,
}

/// Finds what "Show in Folder" and "Open With" can do for `location`. Only
/// looks at metadata and opens files read-only.
pub fn file_actions(location: &Location) -> FileActions {
    let Location::Local(path) = location else {
        return FileActions::default();
    };
    match check_path(path) {
        EntryStatus::Ok => FileActions {
            reveal: Some(Reveal::Item(path.clone())),
            open: Some(path.clone()),
        },
        EntryStatus::NotAFile | EntryStatus::Unreadable => FileActions {
            reveal: Some(Reveal::Item(path.clone())),
            open: None,
        },
        _ => FileActions {
            reveal: path
                .parent()
                .filter(|folder| folder.is_dir())
                .map(|folder| Reveal::Folder(folder.to_path_buf())),
            open: None,
        },
    }
}

/// Remembers the status found for each entry, so that showing the playlist
/// does not touch the file system again and again. Checking happens
/// elsewhere (on a worker thread, with [`check`]); an entry whose location
/// changed since (relinking, undo) counts as unchecked again, and
/// [`StatusCache::clear`] forgets everything ("Check Files Again", saving).
#[derive(Debug, Clone, Default)]
pub struct StatusCache {
    checked: HashMap<EntryId, (Location, EntryStatus)>,
}

impl StatusCache {
    /// The entry's status, if known. URLs and foreign paths are known
    /// without checking.
    pub fn get(&self, entry: &Entry) -> Option<EntryStatus> {
        match &entry.location {
            Location::Url(_) => Some(EntryStatus::Remote),
            Location::Foreign(_) => Some(EntryStatus::Unresolvable),
            Location::Local(_) => match self.checked.get(&entry.id()) {
                Some((location, status)) if *location == entry.location => Some(*status),
                _ => None,
            },
        }
    }

    /// The entries whose status is not known, with the location to check.
    pub fn unchecked(&self, entries: &[Entry]) -> Vec<(EntryId, Location)> {
        entries
            .iter()
            .filter(|entry| self.get(entry).is_none())
            .map(|entry| (entry.id(), entry.location.clone()))
            .collect()
    }

    /// Records the result of checking `location` for entry `id`.
    pub fn insert(&mut self, id: EntryId, location: Location, status: EntryStatus) {
        self.checked.insert(id, (location, status));
    }

    pub fn clear(&mut self) {
        self.checked.clear();
    }
}

/// Checks every entry of a playlist.
pub fn check_playlist(playlist: &Playlist) -> Vec<(EntryId, EntryStatus)> {
    playlist
        .entries()
        .iter()
        .map(|entry| (entry.id(), check(&entry.location)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Sang æøå.mp3");
        fs::write(&file, b"x").unwrap();

        assert_eq!(check(&Location::Local(file)), EntryStatus::Ok);
        assert_eq!(
            check(&Location::Local(dir.path().join("nope.mp3"))),
            EntryStatus::Missing
        );
        assert_eq!(
            check(&Location::Local(dir.path().to_path_buf())),
            EntryStatus::NotAFile
        );
        assert_eq!(
            check(&Location::Url("http://x".into())),
            EntryStatus::Remote
        );
        assert_eq!(
            check(&Location::Foreign(r"C:\a.mp3".into())),
            EntryStatus::Unresolvable
        );
        assert!(EntryStatus::Unresolvable.is_problem());
        assert!(!EntryStatus::Remote.is_problem());
    }

    #[test]
    fn cache_forgets_moved_entries_and_knows_urls() {
        let mut playlist = Playlist::new();
        let mode = crate::model::PathMode::Relative;
        let mut entry = playlist.new_entry(Location::Local("/a.mp3".into()), mode);
        let url = playlist.new_entry(Location::Url("http://x".into()), mode);
        let mut cache = StatusCache::default();
        assert_eq!(cache.get(&entry), None);
        assert_eq!(cache.get(&url), Some(EntryStatus::Remote));
        let entries = [entry.clone(), url.clone()];
        assert_eq!(
            cache.unchecked(&entries),
            [(entry.id(), entry.location.clone())]
        );

        cache.insert(entry.id(), entry.location.clone(), EntryStatus::Missing);
        assert_eq!(cache.get(&entry), Some(EntryStatus::Missing));
        assert!(cache.unchecked(&entries).is_empty());

        entry.location = Location::Local("/b.mp3".into());
        assert_eq!(cache.get(&entry), None, "moved since");
        cache.insert(entry.id(), entry.location.clone(), EntryStatus::Ok);
        cache.clear();
        assert_eq!(cache.get(&entry), None);
    }

    #[test]
    fn file_actions_follow_what_exists() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Sang æøå.mp3");
        fs::write(&file, b"x").unwrap();

        assert_eq!(
            file_actions(&Location::Local(file.clone())),
            FileActions {
                reveal: Some(Reveal::Item(file)),
                open: Some(dir.path().join("Sang æøå.mp3")),
            }
        );
        // Missing file in a folder that exists: the folder, nothing to open.
        assert_eq!(
            file_actions(&Location::Local(dir.path().join("nope.mp3"))),
            FileActions {
                reveal: Some(Reveal::Folder(dir.path().to_path_buf())),
                open: None,
            }
        );
        // A folder where a file should be: shown selected, not opened.
        assert_eq!(
            file_actions(&Location::Local(dir.path().to_path_buf())),
            FileActions {
                reveal: Some(Reveal::Item(dir.path().to_path_buf())),
                open: None,
            }
        );
        // The folder is gone too.
        let gone = dir.path().join("gone").join("a.mp3");
        assert_eq!(file_actions(&Location::Local(gone)), FileActions::default());
        // URLs and Windows paths: both disabled.
        assert_eq!(
            file_actions(&Location::Url("http://x/a.mp3".into())),
            FileActions::default()
        );
        assert_eq!(
            file_actions(&Location::Foreign(r"C:\Music\a.mp3".into())),
            FileActions::default()
        );
    }
}
