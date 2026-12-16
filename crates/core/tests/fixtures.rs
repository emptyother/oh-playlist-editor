// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests against the files in `fixtures/` (see fixtures/README.md).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use oh_playlist_editor_core::encoding::{self, SourceEncoding, TextEncoding};
use oh_playlist_editor_core::formats::{self, Format, Loaded, M3uEncoding, WriteOptions};
use oh_playlist_editor_core::metadata::read_track_meta;
use oh_playlist_editor_core::model::Location;
use oh_playlist_editor_core::paths::{self, MountTable};
use oh_playlist_editor_core::validate::{self, EntryStatus};

fn fixtures() -> PathBuf {
    paths::normalize(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures"))
}

fn playlist_path(name: &str) -> PathBuf {
    fixtures().join("playlists").join(name)
}

fn load(name: &str) -> (Vec<u8>, Loaded) {
    let path = playlist_path(name);
    let bytes = fs::read(&path).unwrap();
    let loaded = formats::read(&bytes, &path).unwrap();
    (bytes, loaded)
}

fn write_back(loaded: &Loaded, path: &Path, m3u_encoding: M3uEncoding) -> Vec<u8> {
    let options = WriteOptions {
        format: loaded.format,
        m3u_encoding,
        source_encoding: loaded.encoding,
        mounts: &MountTable::single_root(),
    };
    formats::write(&loaded.playlist, path, &options).bytes
}

#[test]
fn canonical_playlists_round_trip_byte_for_byte() {
    for name in ["extended.m3u8", "sample.pls", "sample.xspf"] {
        let (original, loaded) = load(name);
        let written = write_back(&loaded, &playlist_path(name), M3uEncoding::Utf8);
        assert_eq!(
            String::from_utf8(written).unwrap(),
            String::from_utf8(original).unwrap(),
            "{name}"
        );
    }
}

#[test]
fn windows_1252_m3u_is_detected_resolved_and_written_back() {
    let (original, loaded) = load("windows-1252.m3u");
    assert_eq!(loaded.format, Format::M3u);
    assert_eq!(loaded.encoding, SourceEncoding::Windows1252);

    let entries = loaded.playlist.entries();
    assert_eq!(entries.len(), 2);
    assert_eq!(
        entries[0].info.display.as_deref(),
        Some("Æsj Band - Blå bær")
    );
    for entry in entries {
        assert_eq!(
            validate::check(&entry.location),
            EntryStatus::Ok,
            "{:?}",
            entry.location
        );
    }

    // Written back: LF line endings and forward slashes, in the original
    // encoding when asked, else UTF-8.
    let expected = encoding::decode(&original)
        .text
        .replace("\r\n", "\n")
        .replace('\\', "/");
    let path = playlist_path("windows-1252.m3u");
    assert_eq!(
        write_back(&loaded, &path, M3uEncoding::KeepOriginal),
        encoding::encode(&expected, TextEncoding::Windows1252).unwrap()
    );
    assert_eq!(
        String::from_utf8(write_back(&loaded, &path, M3uEncoding::Utf8)).unwrap(),
        expected
    );
}

#[test]
fn validation_of_the_extended_fixture() {
    let (_, loaded) = load("extended.m3u8");
    let statuses: Vec<EntryStatus> = validate::check_playlist(&loaded.playlist)
        .into_iter()
        .map(|(_, status)| status)
        .collect();
    use EntryStatus::*;
    assert_eq!(
        statuses,
        [Ok, Ok, Ok, Ok, Ok, Remote, Missing, Unresolvable]
    );
    let missing = statuses.iter().filter(|status| status.is_problem()).count();
    assert_eq!(missing, 2);
}

#[test]
fn pls_and_xspf_point_at_the_same_files_as_m3u() {
    let (_, m3u) = load("extended.m3u8");
    let (_, pls) = load("sample.pls");
    let (_, xspf) = load("sample.xspf");
    let m3u_locations: Vec<&Location> =
        m3u.playlist.entries().iter().map(|e| &e.location).collect();
    assert_eq!(&pls.playlist.entries()[0].location, m3u_locations[0]);
    assert_eq!(&pls.playlist.entries()[1].location, m3u_locations[2]);
    assert_eq!(&xspf.playlist.entries()[0].location, m3u_locations[0]);
    assert_eq!(&xspf.playlist.entries()[1].location, m3u_locations[4]);
}

#[test]
fn converting_between_formats_keeps_titles_and_durations() {
    let (_, xspf) = load("sample.xspf");
    let target = playlist_path("converted.m3u8");
    let options = WriteOptions {
        format: Format::M3u8,
        m3u_encoding: M3uEncoding::Utf8,
        source_encoding: xspf.encoding,
        mounts: &MountTable::single_root(),
    };
    let text = String::from_utf8(formats::write(&xspf.playlist, &target, &options).bytes).unwrap();
    assert_eq!(
        text,
        "#EXTM3U\n#PLAYLIST:Fixture – æøå\n\
         #EXTINF:1,Æsj Band - Blå bær\n../music/Æsj Band/Første album/01 - Blå bær.mp3\n\
         #EXTINF:1,Other Artist - Disc Two\n../music/Other Artist/Disc Two.m4a\n"
    );
}

struct ExpectedTags {
    file: &'static str,
    artist: &'static str,
    title: &'static str,
    album: Option<&'static str>,
    album_artist: Option<&'static str>,
    track: Option<u32>,
    disc: Option<u32>,
    year: Option<u16>,
}

#[test]
fn tags_are_read_from_every_audio_format() {
    let cases = [
        ExpectedTags {
            file: "Æsj Band/Første album/01 - Blå bær.mp3",
            artist: "Æsj Band",
            title: "Blå bær",
            album: Some("Første album"),
            album_artist: Some("Æsj Band"),
            track: Some(1),
            disc: Some(1),
            year: Some(2024),
        },
        ExpectedTags {
            file: "Æsj Band/Første album/02 - Søt ørret.flac",
            artist: "Æsj Band",
            title: "Søt ørret",
            album: Some("Første album"),
            album_artist: Some("Æsj Band"),
            track: Some(2),
            disc: Some(1),
            year: Some(2024),
        },
        ExpectedTags {
            file: "Other Artist/Single.ogg",
            artist: "Other Artist",
            title: "Single",
            album: None,
            album_artist: None,
            track: None,
            disc: None,
            year: Some(2019),
        },
        ExpectedTags {
            file: "Other Artist/Space Song.opus",
            artist: "Other Artist",
            title: "Space Song",
            album: None,
            album_artist: None,
            track: None,
            disc: None,
            year: None,
        },
        // Invalid TDRC: the date is dropped, the other tags are kept.
        ExpectedTags {
            file: "Other Artist/Bad Date.mp3",
            artist: "Other Artist",
            title: "Bad Date",
            album: Some("Broken Tags"),
            album_artist: None,
            track: None,
            disc: None,
            year: None,
        },
        ExpectedTags {
            file: "Other Artist/Disc Two.m4a",
            artist: "Other Artist",
            title: "Disc Two",
            album: Some("Double"),
            album_artist: None,
            track: Some(3),
            disc: Some(2),
            year: None,
        },
    ];
    for case in cases {
        let path = fixtures().join("music").join(case.file);
        let meta = read_track_meta(&path).unwrap_or_else(|error| panic!("{}: {error}", case.file));
        assert_eq!(meta.artist.as_deref(), Some(case.artist), "{}", case.file);
        assert_eq!(meta.title.as_deref(), Some(case.title), "{}", case.file);
        assert_eq!(meta.album.as_deref(), case.album, "{}", case.file);
        assert_eq!(
            meta.album_artist.as_deref(),
            case.album_artist,
            "{}",
            case.file
        );
        assert_eq!(meta.track_number, case.track, "{}", case.file);
        assert_eq!(meta.disc_number, case.disc, "{}", case.file);
        assert_eq!(meta.year, case.year, "{}", case.file);
        let duration = meta.duration.unwrap_or_default();
        assert!(
            (Duration::from_millis(900)..=Duration::from_millis(1200)).contains(&duration),
            "{}: duration {duration:?}",
            case.file
        );
    }
}
