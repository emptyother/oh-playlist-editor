// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! "Find missing": looking for missing entries in a music folder.
//!
//! For each missing entry, in this order, until something is found:
//!
//! 1. Files with the same name (case and Unicode normalisation ignored).
//! 2. Files with the same name without extension (the file was converted,
//!    e.g. from MP3 to FLAC).
//! 3. Files whose tags have the same artist and title, and whose duration
//!    is within [`DURATION_TOLERANCE`] of the entry's (when both are known).
//!
//! Tags are only read when some entry is left after steps 1 and 2. The
//! result lists candidates; the user confirms them, and an entry with more
//! than one candidate is never relinked without a choice.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::model::{Entry, EntryId, Location, TrackMeta};
use crate::relink::{components, fold};
use crate::view::natural_cmp;

/// How far the durations of a tag match may differ.
pub const DURATION_TOLERANCE: Duration = Duration::from_secs(3);

/// Folded artist and title.
type TagKey = (String, String);

/// How a candidate was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchKind {
    FileName,
    NameWithoutExtension,
    Tags,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub path: PathBuf,
    pub kind: MatchKind,
}

/// What is known about a missing entry, taken from it before searching (so
/// the search can run on another thread).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    pub id: EntryId,
    pub location: Location,
    artist: Option<String>,
    title: Option<String>,
    duration: Option<Duration>,
}

impl Wanted {
    pub fn new(entry: &Entry) -> Self {
        Wanted {
            id: entry.id(),
            location: entry.location.clone(),
            artist: entry.artist(),
            title: entry.known_title(),
            duration: entry.duration(),
        }
    }

    /// The (folded) components of the old location, file name last.
    fn parts(&self) -> Vec<String> {
        components(&self.location)
            .map(|(_, parts)| parts.iter().map(|part| fold(part)).collect())
            .unwrap_or_default()
    }

    fn tag_key(&self) -> Option<TagKey> {
        Some((fold(self.artist.as_deref()?), fold(self.title.as_deref()?)))
    }
}

/// Candidates for one missing entry, best first: the candidate that shares
/// the most folder names (from the end) with the old location comes first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub id: EntryId,
    /// The location the entry had when the search started.
    pub location: Location,
    pub candidates: Vec<Candidate>,
}

/// Searches `files` (from [`crate::scan::audio_files_below`]) for the
/// wanted entries. Entries without candidates are left out of the result.
/// `read_tags` is called at most once per file, and only if needed.
pub fn find_missing(
    wanted: &[Wanted],
    files: &[PathBuf],
    mut read_tags: impl FnMut(&Path) -> Option<TrackMeta>,
    cancelled: &dyn Fn() -> bool,
) -> Vec<Found> {
    let mut by_name: HashMap<String, Vec<&Path>> = HashMap::new();
    let mut by_stem: HashMap<String, Vec<&Path>> = HashMap::new();
    for file in files {
        if let Some(name) = file.file_name() {
            by_name
                .entry(fold(&name.to_string_lossy()))
                .or_default()
                .push(file);
        }
        if let Some(stem) = file.file_stem() {
            by_stem
                .entry(fold(&stem.to_string_lossy()))
                .or_default()
                .push(file);
        }
    }

    let mut results: Vec<(usize, Vec<Candidate>)> = Vec::new();
    let mut left: Vec<usize> = Vec::new();
    for (index, item) in wanted.iter().enumerate() {
        let parts = item.parts();
        let Some(name) = parts.last() else {
            continue;
        };
        let stem = match name.rsplit_once('.') {
            Some((stem, _)) if !stem.is_empty() => stem,
            _ => name.as_str(),
        };
        let candidates = match (by_name.get(name), by_stem.get(stem)) {
            (Some(paths), _) => candidates(paths, MatchKind::FileName),
            (None, Some(paths)) => candidates(paths, MatchKind::NameWithoutExtension),
            (None, None) => {
                left.push(index);
                continue;
            }
        };
        results.push((index, candidates));
    }

    let tag_searches: Vec<usize> = left
        .into_iter()
        .filter(|&index| wanted[index].tag_key().is_some())
        .collect();
    if !tag_searches.is_empty() {
        let mut by_tags: HashMap<TagKey, Vec<(&Path, Option<Duration>)>> = HashMap::new();
        for file in files {
            if cancelled() {
                return Vec::new();
            }
            let Some(meta) = read_tags(file) else {
                continue;
            };
            if let (Some(artist), Some(title)) = (&meta.artist, &meta.title) {
                by_tags
                    .entry((fold(artist), fold(title)))
                    .or_default()
                    .push((file, meta.duration));
            }
        }
        for index in tag_searches {
            let item = &wanted[index];
            let Some(found) = item.tag_key().and_then(|key| by_tags.get(&key)) else {
                continue;
            };
            let paths: Vec<&Path> = found
                .iter()
                .filter(|(_, duration)| match (item.duration, duration) {
                    (Some(wanted), Some(found)) => wanted.abs_diff(*found) <= DURATION_TOLERANCE,
                    _ => true,
                })
                .map(|(path, _)| *path)
                .collect();
            if !paths.is_empty() {
                results.push((index, candidates(&paths, MatchKind::Tags)));
            }
        }
    }

    results.sort_by_key(|(index, _)| *index);
    results
        .into_iter()
        .map(|(index, mut candidates)| {
            let parts = wanted[index].parts();
            candidates.sort_by(|a, b| {
                shared_tail(&parts, &b.path)
                    .cmp(&shared_tail(&parts, &a.path))
                    .then_with(|| natural_cmp(&a.path.to_string_lossy(), &b.path.to_string_lossy()))
            });
            Found {
                id: wanted[index].id,
                location: wanted[index].location.clone(),
                candidates,
            }
        })
        .collect()
}

fn candidates(paths: &[&Path], kind: MatchKind) -> Vec<Candidate> {
    paths
        .iter()
        .map(|path| Candidate {
            path: path.to_path_buf(),
            kind,
        })
        .collect()
}

/// How many folder names, from the end and not counting the file name,
/// `path` shares with the old location's (folded) components.
fn shared_tail(old_parts: &[String], path: &Path) -> usize {
    let old_folders = old_parts.iter().rev().skip(1);
    let folders = path
        .parent()
        .into_iter()
        .flat_map(|parent| parent.components().rev())
        .map(|component| fold(&component.as_os_str().to_string_lossy()));
    old_folders
        .zip(folders)
        .take_while(|(a, b)| *a == b)
        .count()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::model::{EntryInfo, PathMode, Playlist};

    fn wanted(playlist: &mut Playlist, location: Location, info: EntryInfo) -> Wanted {
        let mut entry = playlist.new_entry(location, PathMode::Relative);
        entry.info = info;
        Wanted::new(&entry)
    }

    fn local(path: &str) -> Location {
        Location::Local(PathBuf::from(path))
    }

    fn paths(found: &Found) -> Vec<(&Path, MatchKind)> {
        found
            .candidates
            .iter()
            .map(|candidate| (candidate.path.as_path(), candidate.kind))
            .collect()
    }

    fn files(list: &[&str]) -> Vec<PathBuf> {
        list.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn file_names_match_first_and_best_folder_match_comes_first() {
        let mut playlist = Playlist::new();
        let items = [wanted(
            &mut playlist,
            local("/old/Band/Album/01 Song.mp3"),
            EntryInfo::default(),
        )];
        let library = files(&[
            "/m/Other/Album/01 song.MP3",
            "/m/Band/Album/01 Song.mp3",
            "/m/Band/Album/01 Song.flac",
        ]);
        let found = find_missing(&items, &library, |_| panic!("no tags needed"), &|| false);
        assert_eq!(
            paths(&found[0]),
            [
                (Path::new("/m/Band/Album/01 Song.mp3"), MatchKind::FileName),
                (Path::new("/m/Other/Album/01 song.MP3"), MatchKind::FileName),
            ]
        );
    }

    #[test]
    fn converted_files_match_by_name_without_extension() {
        let mut playlist = Playlist::new();
        let items = [wanted(
            &mut playlist,
            Location::Foreign(r"D:\Music\Blå\Sang.wma".into()),
            EntryInfo::default(),
        )];
        let library = files(&["/m/Blå/Sang.flac", "/m/Blå/Sang.flac.txt"]);
        let found = find_missing(&items, &library, |_| None, &|| false);
        assert_eq!(
            paths(&found[0]),
            [(
                Path::new("/m/Blå/Sang.flac"),
                MatchKind::NameWithoutExtension
            )]
        );
    }

    #[test]
    fn tags_match_artist_title_and_duration() {
        let mut playlist = Playlist::new();
        let info = |display: &str, seconds: u64| EntryInfo {
            display: Some(display.into()),
            duration: Some(Duration::from_secs(seconds)),
            ..EntryInfo::default()
        };
        let items = [
            wanted(&mut playlist, local("/old/x.mp3"), info("Band - Song", 200)),
            wanted(&mut playlist, local("/old/y.mp3"), info("Band - Song", 230)),
            wanted(&mut playlist, local("/old/z.mp3"), EntryInfo::default()),
        ];
        let library = files(&["/m/a.flac", "/m/b.flac"]);
        let reads = Cell::new(0);
        let found = find_missing(
            &items,
            &library,
            |path| {
                reads.set(reads.get() + 1);
                Some(TrackMeta {
                    artist: Some("BAND".into()),
                    title: Some("song".into()),
                    duration: Some(Duration::from_secs(if path.ends_with("a.flac") {
                        202
                    } else {
                        300
                    })),
                    ..TrackMeta::default()
                })
            },
            &|| false,
        );
        assert_eq!(reads.get(), 2, "each file read once");
        assert_eq!(found.len(), 1, "only the first entry is within 3 s");
        assert_eq!(found[0].id, items[0].id);
        assert_eq!(
            paths(&found[0]),
            [(Path::new("/m/a.flac"), MatchKind::Tags)]
        );
    }

    #[test]
    fn cancelling_returns_nothing() {
        let mut playlist = Playlist::new();
        let info = EntryInfo {
            display: Some("Band - Song".into()),
            ..EntryInfo::default()
        };
        let items = [wanted(&mut playlist, local("/old/x.mp3"), info)];
        let found = find_missing(&items, &files(&["/m/a.flac"]), |_| None, &|| true);
        assert!(found.is_empty());
    }
}
