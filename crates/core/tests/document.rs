// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! Document tests: open, edit, undo/redo, save and "Save As".

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use oh_playlist_editor_core::Error;
use oh_playlist_editor_core::document::{Document, NewEntry, SaveOptions};
use oh_playlist_editor_core::formats::{Format, M3uEncoding, WriteHint};
use oh_playlist_editor_core::history::{Change, EditKind};
use oh_playlist_editor_core::model::{EntryId, Location, PathMode, TrackMeta};
use oh_playlist_editor_core::paths::{MountTable, RenderHint, to_file_uri};
use oh_playlist_editor_core::validate::{self, EntryStatus};
use tempfile::TempDir;

/// A temporary music library: `music/` with three (empty) tracks and an
/// empty `lists/` folder.
struct Library {
    dir: TempDir,
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        for file in ["music/a.mp3", "music/Sub Dir/b æøå.flac", "music/c.ogg"] {
            let path = dir.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"").unwrap();
        }
        fs::create_dir_all(dir.path().join("lists")).unwrap();
        Self { dir }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
    }

    fn new_entry(&self, relative: &str) -> NewEntry {
        NewEntry {
            location: Location::Local(self.path(relative)),
            path_mode: PathMode::Relative,
            meta: None,
        }
    }
}

fn utf8_options(mounts: &MountTable) -> SaveOptions<'_> {
    SaveOptions {
        m3u_encoding: M3uEncoding::Utf8,
        mounts,
    }
}

fn order(document: &Document) -> Vec<EntryId> {
    document
        .playlist()
        .entries()
        .iter()
        .map(|entry| entry.id())
        .collect()
}

fn names(document: &Document) -> Vec<String> {
    document
        .playlist()
        .entries()
        .iter()
        .map(|entry| entry.display_text())
        .collect()
}

#[test]
fn save_as_into_another_folder_recomputes_relative_paths() {
    let library = Library::new();
    let original = library.path("lists/x.m3u8");
    let absolute_c = library.path("music/c.ogg");
    fs::write(
        &original,
        format!(
            "#EXTM3U\n#EXTINF:1,A\n../music/a.mp3\n#EXTINF:2,B\n../music/Sub Dir/b æøå.flac\n#EXTINF:3,C\n{}\n",
            absolute_c.display()
        ),
    )
    .unwrap();
    let mut document = Document::open(&original).unwrap();
    let before: Vec<Location> = document
        .playlist()
        .entries()
        .iter()
        .map(|e| e.location.clone())
        .collect();

    let target = library.path("other/deeper/y.m3u8");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    let mounts = MountTable::single_root();
    let hints = document
        .save_as(&target, Format::M3u8, &utf8_options(&mounts))
        .unwrap();
    assert!(hints.is_empty());
    assert_eq!(document.path(), Some(target.as_path()));
    assert!(!document.is_modified());

    let text = fs::read_to_string(&target).unwrap();
    assert_eq!(
        text,
        format!(
            "#EXTM3U\n#EXTINF:1,A\n../../music/a.mp3\n#EXTINF:2,B\n../../music/Sub Dir/b æøå.flac\n#EXTINF:3,C\n{}\n",
            absolute_c.display()
        )
    );
    let reopened = Document::open(&target).unwrap();
    let after: Vec<Location> = reopened
        .playlist()
        .entries()
        .iter()
        .map(|e| e.location.clone())
        .collect();
    assert_eq!(after, before);
}

#[test]
fn relative_entry_on_another_mount_is_written_absolute_with_a_hint() {
    let library = Library::new();
    let mut document = Document::new();
    let (ids, _) = document.insert(0, vec![library.new_entry("music/a.mp3")]);
    // Pretend music/ is a separate file system (another disk).
    let mounts = MountTable::from_mount_points([library.path("music")]);
    let target = library.path("lists/x.m3u8");
    let hints = document
        .save_as(&target, Format::M3u8, &utf8_options(&mounts))
        .unwrap();
    assert_eq!(
        hints,
        [WriteHint::Path {
            entry: ids[0],
            hint: RenderHint::RelativeImpossible
        }]
    );
    let text = fs::read_to_string(&target).unwrap();
    assert!(text.ends_with(&format!("{}\n", library.path("music/a.mp3").display())));
    // The entry still asks for a relative path; only the output differs.
    assert_eq!(
        document.playlist().entries()[0].path_mode,
        PathMode::Relative
    );
}

#[test]
fn undo_and_redo_track_the_saved_state() {
    let library = Library::new();
    let mounts = MountTable::single_root();
    let mut document = Document::new();
    assert!(!document.is_modified());

    let (ids, change) = document.insert(
        0,
        vec![
            library.new_entry("music/a.mp3"),
            library.new_entry("music/Sub Dir/b æøå.flac"),
            library.new_entry("music/c.ogg"),
        ],
    );
    assert_eq!(change, Change::Inserted(vec![0, 1, 2]));
    assert!(document.is_modified());

    document
        .save_as(
            &library.path("lists/x.m3u8"),
            Format::M3u8,
            &utf8_options(&mounts),
        )
        .unwrap();
    assert!(!document.is_modified());

    assert_eq!(document.remove(&[ids[1]]), Some(Change::Removed(vec![1])));
    assert!(document.is_modified());
    assert_eq!(document.history().next_undo(), Some((EditKind::Remove, 1)));

    assert_eq!(document.undo(), Some(Change::Inserted(vec![1])));
    assert!(!document.is_modified(), "undo back to the saved state");
    assert_eq!(order(&document), ids);

    assert_eq!(document.redo(), Some(Change::Removed(vec![1])));
    assert!(document.is_modified());
    document.undo();

    assert_eq!(document.move_to(&[ids[2]], 0), Some(Change::Reordered));
    assert_eq!(order(&document), [ids[2], ids[0], ids[1]]);
    assert_eq!(
        document.history().next_redo(),
        None,
        "a new edit discards redo"
    );
    document.undo();
    assert_eq!(order(&document), ids);
    assert!(!document.is_modified());
}

#[test]
fn saved_state_becomes_unreachable_after_branching() {
    let library = Library::new();
    let mounts = MountTable::single_root();
    let mut document = Document::new();
    document.insert(0, vec![library.new_entry("music/a.mp3")]);
    document
        .save_as(
            &library.path("lists/x.m3u8"),
            Format::M3u8,
            &utf8_options(&mounts),
        )
        .unwrap();
    document.undo();
    assert!(document.is_modified());
    document.insert(0, vec![library.new_entry("music/c.ogg")]);
    document.undo();
    assert!(
        document.is_modified(),
        "the saved state was discarded with the redo stack"
    );
}

#[test]
fn move_to_places_the_block_before_the_given_index() {
    let library = Library::new();
    let mut document = Document::new();
    let (ids, _) = document.insert(
        0,
        (0..5)
            .map(|i| library.new_entry(&format!("music/{i}.mp3")))
            .collect(),
    );
    let [a, b, c, d, e] = ids[..] else {
        unreachable!()
    };

    document.move_to(&[d, b], 0);
    assert_eq!(order(&document), [b, d, a, c, e]);
    document.move_to(&[b], 5);
    assert_eq!(order(&document), [d, a, c, e, b]);
    document.move_to(&[d], 3);
    assert_eq!(order(&document), [a, c, d, e, b]);
    assert_eq!(
        document.move_to(&[a], 0),
        None,
        "no-op moves are not recorded"
    );
}

#[test]
fn path_mode_relink_refresh_and_rename_are_undoable() {
    let library = Library::new();
    let mounts = MountTable::single_root();
    let target = library.path("lists/x.m3u8");
    let mut document = Document::new();
    let (ids, _) = document.insert(0, vec![library.new_entry("music/a.mp3")]);
    let save_text = |document: &mut Document| {
        document
            .save_as(&target, Format::M3u8, &utf8_options(&mounts))
            .unwrap();
        fs::read_to_string(&target).unwrap()
    };

    assert!(save_text(&mut document).ends_with("\n../music/a.mp3\n"));

    document.set_path_mode(&ids, PathMode::Absolute).unwrap();
    assert!(
        save_text(&mut document)
            .ends_with(&format!("\n{}\n", library.path("music/a.mp3").display()))
    );
    document.undo();

    document
        .relink(&[(ids[0], Location::Local(library.path("music/c.ogg")))])
        .unwrap();
    assert!(save_text(&mut document).ends_with("\n../music/c.ogg\n"));

    let meta = TrackMeta {
        artist: Some("Æsj Band".into()),
        title: Some("Blå bær".into()),
        duration: Some(Duration::from_millis(61_600)),
        ..TrackMeta::default()
    };
    document.refresh_metadata(&[(ids[0], meta)]).unwrap();
    document.rename(Some("  Kveld  ".into())).unwrap();
    assert_eq!(
        save_text(&mut document),
        "#EXTM3U\n#PLAYLIST:Kveld\n#EXTINF:62,Æsj Band - Blå bær\n../music/c.ogg\n"
    );
    assert_eq!(document.rename(Some(" ".into())).map(|_| ()), Some(()));
    assert_eq!(document.playlist().name, None);

    document.undo(); // rename to nothing
    document.undo(); // rename
    document.undo(); // refresh
    document.undo(); // relink
    assert_eq!(
        save_text(&mut document),
        "#EXTM3U\n#EXTINF:-1,a\n../music/a.mp3\n"
    );
}

#[test]
fn relinking_drops_tags_of_the_old_file_until_undone() {
    let library = Library::new();
    let mut document = Document::new();
    let mut entry = library.new_entry("music/a.mp3");
    entry.meta = Some(TrackMeta {
        title: Some("Old".into()),
        ..TrackMeta::default()
    });
    let (ids, _) = document.insert(0, vec![entry]);
    let meta = |document: &Document| document.playlist().entries()[0].meta.clone();
    assert!(meta(&document).is_some());

    document
        .relink(&[(ids[0], Location::Local(library.path("music/b.mp3")))])
        .unwrap();
    assert_eq!(meta(&document), None);
    // The playlist's own text (taken from the tags when added) stays.
    assert_eq!(document.playlist().entries()[0].title(), "Old");
    document.undo();
    assert_eq!(
        meta(&document).and_then(|meta| meta.title),
        Some("Old".into())
    );
}

#[test]
fn new_entries_take_their_info_from_tags() {
    let library = Library::new();
    let mut document = Document::new();
    let mut entry = library.new_entry("music/a.mp3");
    entry.meta = Some(TrackMeta {
        artist: Some("Band".into()),
        title: Some("Song".into()),
        ..TrackMeta::default()
    });
    document.insert(0, vec![entry]);
    assert_eq!(names(&document), ["Band - Song"]);
    assert_eq!(
        document.playlist().entries()[0].info.display.as_deref(),
        Some("Band - Song")
    );
}

#[test]
fn tags_attached_after_open_fill_in_missing_extinf_without_modifying() {
    let library = Library::new();
    let path = library.path("lists/plain.m3u");
    fs::write(&path, "../music/a.mp3\n").unwrap();
    let mut document = Document::open(&path).unwrap();
    let id = document.playlist().entries()[0].id();
    document.attach_meta(
        id,
        TrackMeta {
            artist: Some("Band".into()),
            title: Some("Song".into()),
            duration: Some(Duration::from_secs(100)),
            ..TrackMeta::default()
        },
    );
    assert!(!document.is_modified());
    let mounts = MountTable::single_root();
    document.save(&utf8_options(&mounts)).unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "#EXTM3U\n#EXTINF:100,Band - Song\n../music/a.mp3\n"
    );
}

#[test]
fn file_uris_absolute_paths_and_nfd_names() {
    let library = Library::new();
    let nfc = library.path("music/Blå bær.mp3");
    // "Blå" with a combining ring above, as macOS writes it.
    let nfd = library.path("music/Bla\u{30A} bær.mp3");
    fs::write(&nfc, b"").unwrap();
    fs::write(&nfd, b"").unwrap();
    let path = library.path("lists/uris.m3u8");
    fs::write(&path, format!("{}\n{}\n", to_file_uri(&nfc), nfd.display())).unwrap();

    let mut document = Document::open(&path).unwrap();
    let entries = document.playlist().entries();
    assert_eq!(entries[0].location, Location::Local(nfc.clone()));
    assert_eq!(entries[1].location, Location::Local(nfd.clone()));
    for (_, status) in validate::check_playlist(document.playlist()) {
        assert_eq!(status, EntryStatus::Ok);
    }

    // file:// URIs are written back as plain absolute paths; names are
    // written byte for byte (no Unicode normalisation).
    let mounts = MountTable::single_root();
    document.save(&utf8_options(&mounts)).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains(&format!("\n{}\n", nfc.display())));
    assert!(text.contains(&format!("\n{}\n", nfd.display())));
}

#[test]
fn saving_an_untitled_document_needs_save_as() {
    let mounts = MountTable::single_root();
    let result = Document::new().save(&utf8_options(&mounts));
    assert!(matches!(result, Err(Error::Untitled)));
}

#[test]
fn opening_a_missing_file_is_an_io_error() {
    let result = Document::open(Path::new("/nonexistent/x.m3u8"));
    assert!(matches!(result, Err(Error::Io { .. })));
}
