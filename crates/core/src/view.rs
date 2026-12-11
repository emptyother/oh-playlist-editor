// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the table shows: one row per entry, the filter, and the orders
//! produced by sorting and by moving rows up or down.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use crate::model::{Entry, EntryId, Location};
use crate::paths::{MountTable, RenderHint, render_path};
use crate::validate::EntryStatus;

/// The displayed values of one entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowView {
    pub id: EntryId,
    /// 1-based position in the playlist (also when the view is filtered).
    pub number: usize,
    pub artist: String,
    pub title: String,
    pub album: String,
    pub duration: Option<Duration>,
    /// The path as it will be written: relative or absolute following the
    /// entry's path mode, or the URL / foreign path as is. Absolute for
    /// local files while the playlist has no file yet.
    pub path: String,
    /// `None` until the file has been checked.
    pub status: Option<EntryStatus>,
    /// A local file outside the music folder (Navidrome would skip it).
    pub outside_library: bool,
    /// Relative path mode, but the file is on another mount point, so it
    /// will be written as an absolute path.
    pub relative_impossible: bool,
}

/// What rows are computed against.
#[derive(Debug, Clone, Copy)]
pub struct ViewContext<'a> {
    /// Folder of the playlist file, if it has one.
    pub base_dir: Option<&'a Path>,
    pub mounts: &'a MountTable,
    /// The music folder, if the user chose one.
    pub music_root: Option<&'a Path>,
}

impl RowView {
    pub fn new(
        entry: &Entry,
        number: usize,
        context: &ViewContext<'_>,
        status: Option<EntryStatus>,
    ) -> Self {
        let mut relative_impossible = false;
        let path = match (&entry.location, context.base_dir) {
            (Location::Local(path), Some(dir)) => {
                let rendered = render_path(path, entry.path_mode, dir, context.mounts);
                relative_impossible = rendered.hint == Some(RenderHint::RelativeImpossible);
                rendered.text
            }
            (Location::Local(path), None) => path.to_string_lossy().into_owned(),
            (Location::Url(text) | Location::Foreign(text), _) => text.clone(),
        };
        let outside_library = match (&entry.location, context.music_root) {
            (Location::Local(path), Some(root)) => !path.starts_with(root),
            _ => false,
        };
        RowView {
            id: entry.id(),
            number,
            artist: entry.artist().unwrap_or_default(),
            title: entry.title(),
            album: entry.album().unwrap_or_default(),
            duration: entry.duration(),
            path,
            status,
            outside_library,
            relative_impossible,
        }
    }

    /// Whether the file is known to be missing (or unusable).
    pub fn is_missing(&self) -> bool {
        self.status.is_some_and(EntryStatus::is_problem)
    }

    /// Whether the row shows a warning (but works).
    pub fn has_warning(&self) -> bool {
        self.outside_library || self.relative_impossible
    }
}

/// Rows for every entry of a playlist, in playlist order. `status_of` gives
/// each entry's file status (see [`crate::validate::StatusCache`]).
pub fn rows(
    entries: &[Entry],
    context: &ViewContext<'_>,
    mut status_of: impl FnMut(&Entry) -> Option<EntryStatus>,
) -> Vec<RowView> {
    entries
        .iter()
        .enumerate()
        .map(|(index, entry)| RowView::new(entry, index + 1, context, status_of(entry)))
        .collect()
}

/// The filter above the table: every word must occur (case-insensitively)
/// in the artist, title, album or path of a row; optionally only rows whose
/// file is missing are shown.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Filter {
    terms: Vec<String>,
    missing_only: bool,
}

impl Filter {
    pub fn new(text: &str, missing_only: bool) -> Self {
        Filter {
            terms: text.split_whitespace().map(str::to_lowercase).collect(),
            missing_only,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty() && !self.missing_only
    }

    pub fn matches(&self, row: &RowView) -> bool {
        if self.missing_only && !row.is_missing() {
            return false;
        }
        if self.terms.is_empty() {
            return true;
        }
        let fields =
            [&row.artist, &row.title, &row.album, &row.path].map(|text| text.to_lowercase());
        self.terms
            .iter()
            .all(|term| fields.iter().any(|field| field.contains(term.as_str())))
    }
}

/// A column the playlist can be sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortColumn {
    /// Missing files first, then warnings, then URLs, then the rest.
    Status,
    Artist,
    Title,
    Album,
    Duration,
    Path,
}

/// The order of the entries after sorting `rows` by `column`. The sort is
/// stable, so entries that compare equal keep their order (sorting by album
/// keeps the tracks of an album in playlist order). Empty values and unknown
/// durations go last in both directions.
pub fn sorted_order(rows: &[RowView], column: SortColumn, descending: bool) -> Vec<EntryId> {
    let mut sorted: Vec<&RowView> = rows.iter().collect();
    sorted.sort_by(|a, b| {
        let (ordering, a_empty, b_empty) = match column {
            SortColumn::Status => (status_rank(a).cmp(&status_rank(b)), false, false),
            SortColumn::Duration => (
                a.duration.cmp(&b.duration),
                a.duration.is_none(),
                b.duration.is_none(),
            ),
            _ => {
                let (a, b) = (text_of(a, column), text_of(b, column));
                (natural_cmp(a, b), a.is_empty(), b.is_empty())
            }
        };
        match (a_empty, b_empty) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) if descending => ordering.reverse(),
            (false, false) => ordering,
        }
    });
    sorted.into_iter().map(|row| row.id).collect()
}

fn status_rank(row: &RowView) -> u8 {
    if row.is_missing() {
        0
    } else if row.has_warning() {
        1
    } else if row.status == Some(EntryStatus::Remote) {
        2
    } else {
        3
    }
}

fn text_of(row: &RowView, column: SortColumn) -> &str {
    match column {
        SortColumn::Artist => &row.artist,
        SortColumn::Title => &row.title,
        SortColumn::Album => &row.album,
        SortColumn::Path => &row.path,
        SortColumn::Duration | SortColumn::Status => "",
    }
}

/// The order after moving every selected entry one step up (or down). An
/// entry that is blocked by another selected entry at the edge stays put,
/// so gaps between selected entries are kept.
pub fn shifted_order(order: &[EntryId], selected: &[EntryId], up: bool) -> Vec<EntryId> {
    let selected: HashSet<EntryId> = selected.iter().copied().collect();
    let mut order = order.to_vec();
    if up {
        for index in 1..order.len() {
            if selected.contains(&order[index]) && !selected.contains(&order[index - 1]) {
                order.swap(index, index - 1);
            }
        }
    } else {
        for index in (0..order.len().saturating_sub(1)).rev() {
            if selected.contains(&order[index]) && !selected.contains(&order[index + 1]) {
                order.swap(index, index + 1);
            }
        }
    }
    order
}

/// Compares text the way people expect file and track names to be sorted:
/// case-insensitively, with runs of digits compared by value ("2" < "10").
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a, b);
    loop {
        match (a.chars().next(), b.chars().next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let (a_digits, a_rest) = split_digits(a);
                let (b_digits, b_rest) = split_digits(b);
                let ordering = compare_numbers(a_digits, b_digits);
                if ordering != Ordering::Equal {
                    return ordering;
                }
                (a, b) = (a_rest, b_rest);
            }
            (Some(x), Some(y)) => {
                let ordering = x.to_lowercase().cmp(y.to_lowercase());
                if ordering != Ordering::Equal {
                    return ordering;
                }
                (a, b) = (&a[x.len_utf8()..], &b[y.len_utf8()..]);
            }
        }
    }
}

fn split_digits(text: &str) -> (&str, &str) {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    text.split_at(end)
}

/// Compares two runs of ASCII digits by value, without overflow.
fn compare_numbers(a: &str, b: &str) -> Ordering {
    let (a_trimmed, b_trimmed) = (a.trim_start_matches('0'), b.trim_start_matches('0'));
    a_trimmed
        .len()
        .cmp(&b_trimmed.len())
        .then_with(|| a_trimmed.cmp(b_trimmed))
        // "01" after "1", so the order is total and stable.
        .then_with(|| a.len().cmp(&b.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{PathMode, Playlist, TrackMeta};
    use std::path::PathBuf;

    fn row(id: u64, artist: &str, title: &str, seconds: Option<u64>) -> RowView {
        RowView {
            id: EntryId::for_tests(id),
            number: usize::try_from(id).unwrap(),
            artist: artist.into(),
            title: title.into(),
            album: String::new(),
            duration: seconds.map(Duration::from_secs),
            path: format!("{title}.mp3"),
            status: Some(EntryStatus::Ok),
            outside_library: false,
            relative_impossible: false,
        }
    }

    fn ids(values: &[u64]) -> Vec<EntryId> {
        values.iter().map(|&id| EntryId::for_tests(id)).collect()
    }

    #[test]
    fn natural_order() {
        let mut names = vec![
            "Track 10", "track 2", "Track 1", "Track 01", "a", "B", "Æ", "10", "9",
        ];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            names,
            [
                "9", "10", "a", "B", "Track 1", "Track 01", "track 2", "Track 10", "Æ"
            ]
        );
        assert_eq!(
            natural_cmp("x99999999999999999999999", "x100000000000000000000000"),
            Ordering::Less
        );
    }

    #[test]
    fn rows_show_relative_paths_for_saved_playlists() {
        let mut playlist = Playlist::new();
        let mut entry = playlist.new_entry(
            Location::Local(PathBuf::from("/m/Band/a.mp3")),
            PathMode::Relative,
        );
        entry.meta = Some(TrackMeta {
            artist: Some("Band".into()),
            title: Some("Song".into()),
            ..TrackMeta::default()
        });
        playlist.push(entry);
        let url = playlist.new_entry(Location::Url("http://radio/x".into()), PathMode::Relative);
        playlist.push(url);

        let mounts = MountTable::single_root();
        let mut context = ViewContext {
            base_dir: Some(Path::new("/m/lists")),
            mounts: &mounts,
            music_root: None,
        };
        let saved = rows(playlist.entries(), &context, |_| Some(EntryStatus::Ok));
        assert_eq!(saved[0].path, "../Band/a.mp3");
        assert!(!saved[0].outside_library && !saved[0].relative_impossible);
        assert_eq!(
            (saved[0].artist.as_str(), saved[0].title.as_str()),
            ("Band", "Song")
        );
        assert_eq!(saved[1].path, "http://radio/x");
        assert_eq!(saved[1].number, 2);

        context.base_dir = None;
        let untitled = rows(playlist.entries(), &context, |_| Some(EntryStatus::Ok));
        assert_eq!(untitled[0].path, "/m/Band/a.mp3");
    }

    #[test]
    fn rows_flag_files_outside_the_music_folder_and_on_other_mounts() {
        let mut playlist = Playlist::new();
        for path in ["/music/a.mp3", "/other/b.mp3"] {
            let entry =
                playlist.new_entry(Location::Local(PathBuf::from(path)), PathMode::Relative);
            playlist.push(entry);
        }
        let mounts = MountTable::from_mount_points([PathBuf::from("/other")]);
        let context = ViewContext {
            base_dir: Some(Path::new("/music/lists")),
            mounts: &mounts,
            music_root: Some(Path::new("/music")),
        };
        let rows = rows(playlist.entries(), &context, |_| Some(EntryStatus::Ok));
        assert!(!rows[0].outside_library && !rows[0].relative_impossible);
        assert!(rows[1].outside_library && rows[1].relative_impossible);
        assert_eq!(rows[1].path, "/other/b.mp3");
    }

    #[test]
    fn filter_needs_every_word_somewhere() {
        let row = row(1, "Æsj Band", "Blå bær", None);
        assert!(Filter::new("", false).matches(&row));
        assert!(Filter::new("æsj BLÅ", false).matches(&row));
        assert!(Filter::new("bær.mp3", false).matches(&row));
        assert!(!Filter::new("æsj grønn", false).matches(&row));
        assert!(Filter::new("  ", false).is_empty());
    }

    #[test]
    fn missing_only_filter() {
        let mut missing = row(1, "A", "x", None);
        missing.status = Some(EntryStatus::Missing);
        let present = row(2, "A", "y", None);
        let filter = Filter::new("", true);
        assert!(!filter.is_empty());
        assert!(filter.matches(&missing) && !filter.matches(&present));
        assert!(!Filter::new("y", true).matches(&missing));
    }

    #[test]
    fn sorting_is_stable_and_puts_empty_values_last() {
        let rows = [
            row(1, "b", "x", Some(30)),
            row(2, "", "y", None),
            row(3, "a", "z", Some(10)),
            row(4, "b", "w", Some(20)),
        ];
        assert_eq!(
            sorted_order(&rows, SortColumn::Artist, false),
            ids(&[3, 1, 4, 2])
        );
        assert_eq!(
            sorted_order(&rows, SortColumn::Artist, true),
            ids(&[1, 4, 3, 2])
        );
        assert_eq!(
            sorted_order(&rows, SortColumn::Duration, false),
            ids(&[3, 4, 1, 2])
        );
        assert_eq!(
            sorted_order(&rows, SortColumn::Duration, true),
            ids(&[1, 4, 3, 2])
        );
    }

    #[test]
    fn sorting_by_status_puts_problems_first() {
        let mut rows = [
            row(1, "a", "ok", None),
            row(2, "a", "url", None),
            row(3, "a", "warn", None),
            row(4, "a", "gone", None),
        ];
        rows[1].status = Some(EntryStatus::Remote);
        rows[2].outside_library = true;
        rows[3].status = Some(EntryStatus::Unresolvable);
        assert_eq!(
            sorted_order(&rows, SortColumn::Status, false),
            ids(&[4, 3, 2, 1])
        );
    }

    #[test]
    fn shifting_keeps_gaps_and_stops_at_the_edges() {
        let order = ids(&[1, 2, 3, 4, 5]);
        assert_eq!(
            shifted_order(&order, &ids(&[2, 4]), true),
            ids(&[2, 1, 4, 3, 5])
        );
        assert_eq!(
            shifted_order(&order, &ids(&[1, 2, 4]), true),
            ids(&[1, 2, 4, 3, 5])
        );
        assert_eq!(
            shifted_order(&order, &ids(&[2, 4]), false),
            ids(&[1, 3, 2, 5, 4])
        );
        assert_eq!(shifted_order(&order, &ids(&[4, 5]), false), order);
    }
}
