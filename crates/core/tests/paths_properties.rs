// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! Property tests for path parsing and rendering.

use std::path::PathBuf;

use oh_playlist_editor_core::model::PathMode;
use oh_playlist_editor_core::paths::{
    MountTable, normalize, parse_file_uri, parse_location, parse_uri_reference, render_path,
    render_uri, to_file_uri,
};
use proptest::collection::vec;
use proptest::prelude::*;

/// A file or folder name as found in music libraries: letters (including
/// æøå), digits, spaces, dots, dashes, parentheses. Leading and trailing
/// whitespace is excluded, as path lines are trimmed when read.
fn name() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9æøåÆØÅéü_()-]([a-zA-Z0-9 æøåÆØÅéü._()&'-]{0,10}[a-zA-Z0-9æøåÆØÅéü_()-])?"
}

/// Any name without `/` or NUL (and not `.` or `..`), for URI encoding.
fn any_name() -> impl Strategy<Value = String> {
    "[^/\u{0}]{1,10}".prop_filter("not a dot component", |name| name != "." && name != "..")
}

fn dir(names: &[String]) -> PathBuf {
    let mut path = PathBuf::from("/");
    path.extend(names);
    path
}

proptest! {
    /// Reading a relative path and writing it back from the same folder
    /// points at the same file.
    #[test]
    fn relative_paths_survive_read_and_write(base in vec(name(), 1..4), up in 0usize..4, rest in vec(name(), 1..4)) {
        let base_dir = dir(&base);
        let text = format!("{}{}", "../".repeat(up.min(base.len())), rest.join("/"));
        let parsed = parse_location(&text, &base_dir).unwrap();
        prop_assert_eq!(parsed.path_mode, PathMode::Relative);
        let target = parsed.location.local_path().unwrap().to_path_buf();

        let rendered = render_path(&target, PathMode::Relative, &base_dir, &MountTable::single_root());
        prop_assert_eq!(rendered.hint, None);
        let reparsed = parse_location(&rendered.text, &base_dir).unwrap();
        prop_assert_eq!(reparsed.location.local_path(), Some(target.as_path()));
    }

    /// "Save As" into another folder: the path written relative to the new
    /// folder resolves to the same file from there.
    #[test]
    fn save_as_elsewhere_keeps_the_target(file in vec(name(), 1..5), other in vec(name(), 0..4)) {
        let target = dir(&file);
        let other_dir = dir(&other);
        for mode in [PathMode::Relative, PathMode::Absolute] {
            let mounts = MountTable::single_root();
            let rendered = render_path(&target, mode, &other_dir, &mounts);
            let reparsed = parse_location(&rendered.text, &other_dir).unwrap();
            prop_assert_eq!(reparsed.location.local_path(), Some(target.as_path()));
            prop_assert_eq!(reparsed.path_mode, mode);

            let uri = render_uri(&target, mode, &other_dir, &mounts);
            let reparsed = parse_uri_reference(&uri.text, &other_dir).unwrap();
            prop_assert_eq!(reparsed.location.local_path(), Some(target.as_path()));
        }
    }

    /// Any absolute path survives a round trip through a `file://` URI.
    #[test]
    fn file_uris_round_trip(names in vec(any_name(), 1..5)) {
        let path = dir(&names);
        prop_assert_eq!(parse_file_uri(&to_file_uri(&path)), Some(normalize(&path)));
    }
}
