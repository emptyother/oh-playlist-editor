// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! Checking whether the files of a playlist exist.

use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::Path;

use crate::model::{EntryId, Location, Playlist};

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
}
