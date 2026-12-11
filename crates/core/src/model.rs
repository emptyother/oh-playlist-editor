// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! The in-memory playlist model.
//!
//! Entries store *resolved* locations (absolute paths for local files) plus a
//! per-entry [`PathMode`]. Paths are only rendered back to text when a
//! playlist is written, relative to the folder of the file being written; see
//! [`crate::paths`].

use std::path::{Path, PathBuf};
use std::time::Duration;

/// Identifies an entry within one playlist. Stable across edits, undo and
/// redo; never reused for another entry of the same playlist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EntryId(u64);

impl EntryId {
    /// The raw number, e.g. for use as a key in the UI layer.
    pub fn get(self) -> u64 {
        self.0
    }

    #[cfg(test)]
    pub(crate) fn for_tests(id: u64) -> Self {
        EntryId(id)
    }
}

/// Where an entry points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    /// A file on this machine: an absolute, lexically normalised path.
    Local(PathBuf),
    /// A non-file URL (e.g. a stream). Written back untouched; never "missing".
    Url(String),
    /// A path that cannot be resolved on this system, such as
    /// `C:\Music\a.mp3` from a Windows playlist. Kept verbatim; shown as
    /// missing so it can be relinked.
    Foreign(String),
}

impl Location {
    /// The local path, if this is a local file.
    pub fn local_path(&self) -> Option<&Path> {
        match self {
            Location::Local(path) => Some(path),
            Location::Url(_) | Location::Foreign(_) => None,
        }
    }
}

/// How an entry's path is written: relative to the playlist file's folder,
/// or absolute.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PathMode {
    #[default]
    Relative,
    Absolute,
}

/// What the playlist file itself says about an entry, as opposed to the tags
/// in the audio file ([`TrackMeta`]).
///
/// M3U `#EXTINF` and PLS `TitleN` only carry a free-form display text
/// (conventionally "Artist - Title"); XSPF has separate fields.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EntryInfo {
    pub duration: Option<Duration>,
    /// Display text from `#EXTINF` or PLS `TitleN`.
    pub display: Option<String>,
    /// XSPF `<creator>`.
    pub artist: Option<String>,
    /// XSPF `<title>`.
    pub title: Option<String>,
    /// XSPF `<album>`.
    pub album: Option<String>,
    /// XSPF `<trackNum>`.
    pub track_number: Option<u32>,
}

impl EntryInfo {
    /// Info as written for a track with the given tags: display text
    /// "Artist - Title" (or just the title), plus the separate fields.
    pub fn from_meta(meta: &TrackMeta) -> Self {
        let display = match (&meta.artist, &meta.title) {
            (Some(artist), Some(title)) => Some(format!("{artist} - {title}")),
            (None, Some(title)) => Some(title.clone()),
            (Some(_), None) | (None, None) => None,
        };
        EntryInfo {
            duration: meta.duration,
            display,
            artist: meta.artist.clone(),
            title: meta.title.clone(),
            album: meta.album.clone(),
            track_number: meta.track_number,
        }
    }

    /// Artist and title, from the separate fields or else by splitting the
    /// display text at its first `" - "`.
    pub fn artist_and_title(&self) -> (Option<String>, Option<String>) {
        if self.artist.is_some() || self.title.is_some() {
            return (self.artist.clone(), self.title.clone());
        }
        match &self.display {
            Some(display) => match display.split_once(" - ") {
                Some((artist, title)) => (Some(artist.to_owned()), Some(title.to_owned())),
                None => (None, Some(display.clone())),
            },
            None => (None, None),
        }
    }
}

/// Tags read from an audio file. Never written back to the audio file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrackMeta {
    pub artist: Option<String>,
    pub title: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub year: Option<u16>,
    pub duration: Option<Duration>,
}

/// Format-specific data of an entry that the model does not interpret but
/// writes back when saving in the same kind of format.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EntryPreserved {
    /// M3U comment and unknown directive lines that preceded the entry.
    pub m3u_lines: Vec<String>,
    /// M3U `#EXTINF` attributes between the duration and the comma, verbatim
    /// with leading whitespace (e.g. ` tvg-id="x"`).
    pub extinf_attributes: Option<String>,
    /// Raw XML of `<track>` children the model does not know.
    pub xspf_elements: Vec<String>,
}

/// One item of a playlist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    id: EntryId,
    pub location: Location,
    pub path_mode: PathMode,
    /// What the playlist file says about the entry.
    pub info: EntryInfo,
    /// Tags read from the audio file, if they have been read.
    pub meta: Option<TrackMeta>,
    pub preserved: EntryPreserved,
}

impl Entry {
    pub fn id(&self) -> EntryId {
        self.id
    }

    /// Duration from the playlist file, else from the tags.
    pub fn duration(&self) -> Option<Duration> {
        self.info
            .duration
            .or_else(|| self.meta.as_ref().and_then(|meta| meta.duration))
    }

    /// The text written as `#EXTINF` display / PLS title: the playlist's own
    /// text, else "Artist - Title" from the tags, else the file name without
    /// extension (or the URL / foreign path).
    pub fn display_text(&self) -> String {
        if let Some(display) = &self.info.display {
            return display.clone();
        }
        let from_fields = EntryInfo {
            display: None,
            ..self.info.clone()
        };
        if let (artist, Some(title)) = from_fields.artist_and_title() {
            return match artist {
                Some(artist) => format!("{artist} - {title}"),
                None => title,
            };
        }
        if let Some(display) = self
            .meta
            .as_ref()
            .and_then(|meta| EntryInfo::from_meta(meta).display)
        {
            return display;
        }
        self.fallback_name()
    }

    /// The artist shown in the table: from the playlist file, else the tags.
    pub fn artist(&self) -> Option<String> {
        self.info
            .artist_and_title()
            .0
            .or_else(|| self.meta.as_ref()?.artist.clone())
    }

    /// The title shown in the table: from the playlist file, else the tags,
    /// else the file name without extension (or the URL / foreign path).
    pub fn title(&self) -> String {
        self.known_title().unwrap_or_else(|| self.fallback_name())
    }

    /// The title from the playlist file or the tags, if there is one.
    pub fn known_title(&self) -> Option<String> {
        self.info
            .artist_and_title()
            .1
            .or_else(|| self.meta.as_ref()?.title.clone())
    }

    /// The album shown in the table: from the playlist file, else the tags.
    pub fn album(&self) -> Option<String> {
        self.info
            .album
            .clone()
            .or_else(|| self.meta.as_ref()?.album.clone())
    }

    /// A name for entries that have no title at all.
    fn fallback_name(&self) -> String {
        match &self.location {
            Location::Local(path) => path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default(),
            Location::Url(url) => url.clone(),
            Location::Foreign(raw) => raw.clone(),
        }
    }
}

/// Playlist-level data that the model does not interpret but writes back.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlaylistPreserved {
    /// M3U comment and directive lines before the first entry (except
    /// `#EXTM3U` and `#PLAYLIST:`, which are handled by the writer).
    pub m3u_header: Vec<String>,
    /// M3U comment and directive lines after the last entry.
    pub m3u_trailer: Vec<String>,
    /// Raw XML of `<playlist>` children the model does not know.
    pub xspf_elements: Vec<String>,
}

/// A playlist: an ordered list of entries plus playlist-level data.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Playlist {
    /// Playlist name: M3U `#PLAYLIST:`, XSPF `<title>`.
    pub name: Option<String>,
    pub preserved: PlaylistPreserved,
    entries: Vec<Entry>,
    next_id: u64,
}

impl Playlist {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entry(&self, id: EntryId) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    pub fn index_of(&self, id: EntryId) -> Option<usize> {
        self.entries.iter().position(|entry| entry.id == id)
    }

    /// Creates an entry with a fresh id, without adding it. Add it with
    /// [`Playlist::push`] or through a [`crate::document::Document`] edit.
    pub fn new_entry(&mut self, location: Location, path_mode: PathMode) -> Entry {
        let id = EntryId(self.next_id);
        self.next_id += 1;
        Entry {
            id,
            location,
            path_mode,
            info: EntryInfo::default(),
            meta: None,
            preserved: EntryPreserved::default(),
        }
    }

    /// Appends an entry created by [`Playlist::new_entry`] on this playlist.
    /// Used while building a playlist (parsers, tests); edits of an open
    /// document go through [`crate::document::Document`] so they can be
    /// undone.
    pub fn push(&mut self, entry: Entry) {
        debug_assert!(entry.id.0 < self.next_id, "entry from another playlist");
        self.entries.push(entry);
    }

    /// Total duration of the entries whose duration is known, and the number
    /// of entries whose duration is unknown.
    pub fn total_duration(&self) -> (Duration, usize) {
        self.entries
            .iter()
            .fold((Duration::ZERO, 0), |(sum, unknown), entry| {
                match entry.duration() {
                    Some(duration) => (sum + duration, unknown),
                    None => (sum, unknown + 1),
                }
            })
    }

    // ---- Mutations used by the undo history (crate-internal) ----

    pub(crate) fn insert_at(&mut self, index: usize, entries: Vec<Entry>) {
        let index = index.min(self.entries.len());
        self.entries.splice(index..index, entries);
    }

    /// Removes the entries with the given ids; returns them with the index
    /// each had, in ascending index order.
    pub(crate) fn remove_ids(&mut self, ids: &[EntryId]) -> Vec<(usize, Entry)> {
        let mut removed = Vec::new();
        let mut kept = Vec::with_capacity(self.entries.len());
        for (index, entry) in std::mem::take(&mut self.entries).into_iter().enumerate() {
            if ids.contains(&entry.id) {
                removed.push((index, entry));
            } else {
                kept.push(entry);
            }
        }
        self.entries = kept;
        removed
    }

    /// Re-inserts entries removed by [`Playlist::remove_ids`].
    pub(crate) fn restore(&mut self, removed: Vec<(usize, Entry)>) {
        for (index, entry) in removed {
            let index = index.min(self.entries.len());
            self.entries.insert(index, entry);
        }
    }

    /// Current order of entry ids.
    pub fn order(&self) -> Vec<EntryId> {
        self.entries.iter().map(|entry| entry.id).collect()
    }

    /// Puts the entries in the given order. `order` must be a permutation of
    /// the current ids.
    pub(crate) fn set_order(&mut self, order: &[EntryId]) {
        debug_assert_eq!(order.len(), self.entries.len());
        let mut entries = std::mem::take(&mut self.entries);
        self.entries = order
            .iter()
            .filter_map(|id| {
                let pos = entries.iter().position(|entry| entry.id == *id)?;
                Some(entries.swap_remove(pos))
            })
            .collect();
        // Anything not named in `order` (should not happen) is kept at the end.
        self.entries.append(&mut entries);
    }

    /// Replaces the entry with the same id; returns the previous version.
    pub(crate) fn replace(&mut self, entry: Entry) -> Option<Entry> {
        let slot = self.entries.iter_mut().find(|e| e.id == entry.id)?;
        Some(std::mem::replace(slot, entry))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(path: &str) -> Location {
        Location::Local(PathBuf::from(path))
    }

    #[test]
    fn display_text_falls_back_from_info_to_tags_to_file_name() {
        let mut playlist = Playlist::new();
        let mut entry = playlist.new_entry(local("/music/Band/01 Song.flac"), PathMode::Relative);
        assert_eq!(entry.display_text(), "01 Song");

        entry.meta = Some(TrackMeta {
            artist: Some("Band".into()),
            title: Some("Song".into()),
            ..TrackMeta::default()
        });
        assert_eq!(entry.display_text(), "Band - Song");

        entry.info.title = Some("XSPF Title".into());
        assert_eq!(entry.display_text(), "XSPF Title");

        entry.info.display = Some("From EXTINF".into());
        assert_eq!(entry.display_text(), "From EXTINF");
    }

    #[test]
    fn artist_and_title_splits_display_at_first_separator() {
        let info = EntryInfo {
            display: Some("Kaizers Orchestra - Kontroll på kontinentet - Live".into()),
            ..EntryInfo::default()
        };
        assert_eq!(
            info.artist_and_title(),
            (
                Some("Kaizers Orchestra".into()),
                Some("Kontroll på kontinentet - Live".into())
            )
        );
    }

    #[test]
    fn remove_and_restore_keeps_positions() {
        let mut playlist = Playlist::new();
        let ids: Vec<_> = (0..5)
            .map(|i| {
                let entry = playlist.new_entry(local(&format!("/m/{i}.mp3")), PathMode::Relative);
                let id = entry.id();
                playlist.push(entry);
                id
            })
            .collect();
        let before = playlist.clone();
        let removed = playlist.remove_ids(&[ids[1], ids[3]]);
        assert_eq!(playlist.order(), vec![ids[0], ids[2], ids[4]]);
        playlist.restore(removed);
        assert_eq!(playlist, before);
    }

    #[test]
    fn set_order_applies_a_permutation() {
        let mut playlist = Playlist::new();
        for i in 0..3 {
            let entry = playlist.new_entry(local(&format!("/m/{i}.mp3")), PathMode::Relative);
            playlist.push(entry);
        }
        let mut order = playlist.order();
        order.reverse();
        playlist.set_order(&order);
        assert_eq!(playlist.order(), order);
    }

    #[test]
    fn total_duration_counts_unknown_entries() {
        let mut playlist = Playlist::new();
        let mut a = playlist.new_entry(local("/m/a.mp3"), PathMode::Relative);
        a.info.duration = Some(Duration::from_secs(90));
        let b = playlist.new_entry(local("/m/b.mp3"), PathMode::Relative);
        playlist.push(a);
        playlist.push(b);
        assert_eq!(playlist.total_duration(), (Duration::from_secs(90), 1));
    }
}
