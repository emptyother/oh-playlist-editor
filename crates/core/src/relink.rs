// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! Smart relink: after the user located one missing file, apply the same
//! folder change to the other missing entries.
//!
//! The change is found by comparing the old and the new path from the end:
//! the common tail (at least the file name) stays, the rest is the prefix
//! that changed. `/media/old/Music/Band/a.mp3` located at
//! `/home/tom/Musikk/Band/a.mp3` gives `/media/old/Music` →
//! `/home/tom/Musikk`. Paths from Windows (`C:\Music\Band\a.mp3`) work the
//! same way.

use std::path::{Component, Path, PathBuf};

use unicode_normalization::UnicodeNormalization;

use crate::model::{Entry, EntryId, Location};

/// A folder change: entries under `old` now live under `new`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrefixChange {
    /// Whether `old` is a foreign (Windows) path.
    foreign: bool,
    /// Components of the old prefix, as written.
    old: Vec<String>,
    new: PathBuf,
}

impl PrefixChange {
    /// The folder change between where an entry pointed and where its file
    /// was found. `None` if the file name differs (renamed rather than
    /// moved), if nothing changed, or for URLs.
    pub fn between(old: &Location, new: &Path) -> Option<Self> {
        let (foreign, old_parts) = components(old)?;
        let new_parts = path_components(new);
        let common = old_parts
            .iter()
            .rev()
            .zip(new_parts.iter().rev())
            .take_while(|(a, b)| fold(a) == fold(b))
            .count();
        if common == 0 {
            return None;
        }
        let old_prefix = old_parts[..old_parts.len() - common].to_vec();
        let new_prefix: PathBuf = new_parts[..new_parts.len() - common].iter().collect();
        if !foreign && old_prefix.iter().collect::<PathBuf>() == new_prefix {
            return None;
        }
        Some(PrefixChange {
            foreign,
            old: old_prefix,
            new: new_prefix,
        })
    }

    /// The old prefix, for showing to the user.
    pub fn old_prefix(&self) -> String {
        if self.foreign {
            self.old.join("\\")
        } else {
            self.old
                .iter()
                .collect::<PathBuf>()
                .to_string_lossy()
                .into_owned()
        }
    }

    /// The new prefix.
    pub fn new_prefix(&self) -> &Path {
        &self.new
    }

    /// Where `location` is now, if it lies under the old prefix.
    pub fn apply(&self, location: &Location) -> Option<PathBuf> {
        let (foreign, parts) = components(location)?;
        if foreign != self.foreign
            || parts.len() <= self.old.len()
            || !parts.iter().zip(&self.old).all(|(a, b)| fold(a) == fold(b))
        {
            return None;
        }
        let mut path = self.new.clone();
        path.extend(&parts[self.old.len()..]);
        Some(path)
    }
}

/// The entries that the change relinks: those `needs_relink` selects whose
/// new path `exists`. `except` (the entry the user located) is skipped.
pub fn smart_relink(
    change: &PrefixChange,
    entries: &[Entry],
    except: EntryId,
    needs_relink: impl Fn(&Entry) -> bool,
    exists: impl Fn(&Path) -> bool,
) -> Vec<(EntryId, PathBuf)> {
    entries
        .iter()
        .filter(|entry| entry.id() != except && needs_relink(entry))
        .filter_map(|entry| {
            let path = change.apply(&entry.location)?;
            exists(&path).then_some((entry.id(), path))
        })
        .collect()
}

/// Folds text for comparing names: Unicode NFC (macOS writes NFD) and
/// lowercase, like Navidrome's matching.
pub fn fold(text: &str) -> String {
    text.nfc().collect::<String>().to_lowercase()
}

/// The components of a location: `(foreign, components)`. Local paths start
/// with "/"; foreign paths are split at `\` and `/`. URLs have none.
pub(crate) fn components(location: &Location) -> Option<(bool, Vec<String>)> {
    match location {
        Location::Local(path) => Some((false, path_components(path))),
        Location::Foreign(raw) => Some((
            true,
            raw.split(['\\', '/'])
                .filter(|part| !part.is_empty())
                .map(str::to_owned)
                .collect(),
        )),
        Location::Url(_) => None,
    }
}

fn path_components(path: &Path) -> Vec<String> {
    path.components()
        .map(|component| match component {
            Component::RootDir => "/".to_owned(),
            other => other.as_os_str().to_string_lossy().into_owned(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{PathMode, Playlist};

    fn local(path: &str) -> Location {
        Location::Local(PathBuf::from(path))
    }

    #[test]
    fn change_is_the_part_before_the_common_tail() {
        let change = PrefixChange::between(
            &local("/media/old/Music/Band/Album/01.mp3"),
            Path::new("/home/tom/Musikk/Band/Album/01.mp3"),
        )
        .unwrap();
        assert_eq!(change.old_prefix(), "/media/old/Music");
        assert_eq!(change.new_prefix(), Path::new("/home/tom/Musikk"));
        assert_eq!(
            change.apply(&local("/media/old/Music/Other/x.flac")),
            Some(PathBuf::from("/home/tom/Musikk/Other/x.flac"))
        );
        assert_eq!(change.apply(&local("/media/old/Elsewhere/x.flac")), None);
        assert_eq!(change.apply(&local("/media/old/Music")), None);
    }

    #[test]
    fn renamed_files_and_unchanged_paths_give_no_change() {
        assert_eq!(
            PrefixChange::between(&local("/a/b/x.mp3"), Path::new("/c/b/y.mp3")),
            None
        );
        assert_eq!(
            PrefixChange::between(&local("/a/b/x.mp3"), Path::new("/a/b/x.mp3")),
            None
        );
        assert_eq!(
            PrefixChange::between(&Location::Url("http://x/a.mp3".into()), Path::new("/a.mp3")),
            None
        );
    }

    #[test]
    fn names_compare_case_and_normalisation_insensitively() {
        // "Blå" in NFD (a + combining ring), upper case "BAND".
        let change = PrefixChange::between(
            &local("/old/BAND/Bla\u{30A}.mp3"),
            Path::new("/new/Band/Blå.mp3"),
        )
        .unwrap();
        assert_eq!(change.old_prefix(), "/old");
        assert_eq!(change.new_prefix(), Path::new("/new"));
    }

    #[test]
    fn windows_paths_move_to_local_folders() {
        let old = Location::Foreign(r"C:\Users\Tom\Music\Band\a.mp3".into());
        let change = PrefixChange::between(&old, Path::new("/home/tom/Musikk/Band/a.mp3")).unwrap();
        assert_eq!(change.old_prefix(), r"C:\Users\Tom\Music");
        assert_eq!(
            change.apply(&Location::Foreign(
                r"c:\users\tom\music\Other\b.flac".into()
            )),
            Some(PathBuf::from("/home/tom/Musikk/Other/b.flac"))
        );
        assert_eq!(
            change.apply(&local("/Users/Tom/Music/Other/b.flac")),
            None,
            "not foreign"
        );
    }

    #[test]
    fn smart_relink_takes_only_entries_whose_new_file_exists() {
        let mut playlist = Playlist::new();
        let mut ids = Vec::new();
        for path in [
            "/old/A/1.mp3",
            "/old/A/2.mp3",
            "/old/B/3.mp3",
            "/elsewhere/4.mp3",
        ] {
            let entry = playlist.new_entry(local(path), PathMode::Relative);
            ids.push(entry.id());
            playlist.push(entry);
        }
        let change =
            PrefixChange::between(&local("/old/A/1.mp3"), Path::new("/new/A/1.mp3")).unwrap();
        let found = smart_relink(
            &change,
            playlist.entries(),
            ids[0],
            |_| true,
            |path| path != Path::new("/new/B/3.mp3"),
        );
        assert_eq!(found, [(ids[1], PathBuf::from("/new/A/2.mp3"))]);
    }
}
