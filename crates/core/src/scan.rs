// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! Expanding dropped files and folders into a list of audio files.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::metadata::is_audio_file;
use crate::model::TrackMeta;
use crate::paths::normalize;
use crate::view::natural_cmp;

/// An audio file found by [`scan`], with its tags if they could be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedFile {
    pub path: PathBuf,
    pub meta: Option<TrackMeta>,
}

/// Turns dropped paths into audio files, in this order:
///
/// - The inputs keep their order. Files that are not audio files (by
///   extension) are skipped.
/// - A folder is expanded recursively: first its own audio files, sorted by
///   disc and track number (from the tags) and then by name, then its
///   subfolders, sorted by name. Hidden files and folders are skipped.
///
/// `read_tags` is called once for every audio file. Paths are made absolute
/// lexically; symlinks are followed, but each folder is visited only once.
pub fn scan(
    inputs: &[PathBuf],
    read_tags: impl Fn(&Path) -> Option<TrackMeta>,
) -> Vec<ScannedFile> {
    let mut scanner = Scanner {
        read_tags,
        visited: HashSet::new(),
        found: Vec::new(),
    };
    for input in inputs {
        let path = normalize(&std::path::absolute(input).unwrap_or_else(|_| input.clone()));
        match fs::metadata(&path) {
            Ok(metadata) if metadata.is_dir() => scanner.folder(&path, &metadata),
            Ok(_) if is_audio_file(&path) => scanner.file(path),
            _ => {}
        }
    }
    scanner.found
}

/// Every audio file below `root`, for searching (unsorted; hidden files and
/// folders skipped, symlinked folders visited once). Stops early, returning
/// what was found so far, when `cancelled` returns true.
pub fn audio_files_below(root: &Path, cancelled: &dyn Fn() -> bool) -> Vec<PathBuf> {
    let mut visited = HashSet::new();
    let mut pending = vec![root.to_path_buf()];
    let mut found = Vec::new();
    while let Some(dir) = pending.pop() {
        if cancelled() {
            break;
        }
        let Ok(metadata) = fs::metadata(&dir) else {
            continue;
        };
        if !visited.insert((metadata.dev(), metadata.ino())) {
            continue;
        }
        let Ok(read_dir) = fs::read_dir(&dir) else {
            continue;
        };
        for item in read_dir.flatten() {
            let name = item.file_name();
            if name.as_encoded_bytes().starts_with(b".") {
                continue;
            }
            let path = dir.join(&name);
            match fs::metadata(&path) {
                Ok(metadata) if metadata.is_dir() => pending.push(path),
                Ok(_) if is_audio_file(&path) => found.push(path),
                _ => {}
            }
        }
    }
    found
}

struct Scanner<F> {
    read_tags: F,
    /// (device, inode) of folders already scanned, against symlink loops.
    visited: HashSet<(u64, u64)>,
    found: Vec<ScannedFile>,
}

impl<F: Fn(&Path) -> Option<TrackMeta>> Scanner<F> {
    fn file(&mut self, path: PathBuf) {
        let meta = (self.read_tags)(&path);
        self.found.push(ScannedFile { path, meta });
    }

    fn folder(&mut self, dir: &Path, metadata: &fs::Metadata) {
        if !self.visited.insert((metadata.dev(), metadata.ino())) {
            return;
        }
        let Ok(read_dir) = fs::read_dir(dir) else {
            return;
        };
        let mut files = Vec::new();
        let mut folders = Vec::new();
        for item in read_dir.flatten() {
            let name = item.file_name();
            if name.as_encoded_bytes().starts_with(b".") {
                continue;
            }
            let path = dir.join(&name);
            match fs::metadata(&path) {
                Ok(metadata) if metadata.is_dir() => folders.push((path, metadata)),
                Ok(_) if is_audio_file(&path) => {
                    let meta = (self.read_tags)(&path);
                    files.push(ScannedFile { path, meta });
                }
                _ => {}
            }
        }
        files.sort_by(compare_tracks);
        self.found.extend(files);
        folders.sort_by(|(a, _), (b, _)| compare_names(a, b));
        for (path, metadata) in folders {
            self.folder(&path, &metadata);
        }
    }
}

/// Disc, then track number (files without one last), then name.
fn compare_tracks(a: &ScannedFile, b: &ScannedFile) -> Ordering {
    let key = |file: &ScannedFile| {
        let meta = file.meta.as_ref();
        (
            meta.and_then(|meta| meta.disc_number).unwrap_or(0),
            meta.and_then(|meta| meta.track_number).unwrap_or(u32::MAX),
        )
    };
    key(a)
        .cmp(&key(b))
        .then_with(|| compare_names(&a.path, &b.path))
}

fn compare_names(a: &Path, b: &Path) -> Ordering {
    let name = |path: &Path| {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    natural_cmp(&name(a), &name(b)).then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(dir: &Path, relative: &str) -> PathBuf {
        let path = dir.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"").unwrap();
        path
    }

    /// Fake tags: a file named "t<N> ..." has track number N.
    fn fake_tags(path: &Path) -> Option<TrackMeta> {
        let name = path.file_name()?.to_str()?;
        let number = name.strip_prefix('t')?.split(' ').next()?.parse().ok()?;
        Some(TrackMeta {
            track_number: Some(number),
            ..TrackMeta::default()
        })
    }

    fn names(found: &[ScannedFile], root: &Path) -> Vec<String> {
        found
            .iter()
            .map(|file| {
                file.path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }

    #[test]
    fn folders_expand_in_track_then_name_order() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for file in [
            "Band/Album 10/t1 Intro.mp3",
            "Band/Album 2/t10 Ten.flac",
            "Band/Album 2/t2 Two.flac",
            "Band/Album 2/Bonus.ogg",
            "Band/Album 2/cover.jpg",
            "Band/Album 2/.hidden.mp3",
            "Band/Loose 2.mp3",
            "Band/Loose 10.mp3",
            "Single.opus",
        ] {
            touch(root, file);
        }
        let inputs = [
            root.join("Single.opus"),
            root.join("Band"),
            root.join("Band/Album 2/cover.jpg"),
        ];
        let found = scan(&inputs, fake_tags);
        assert_eq!(
            names(&found, root),
            [
                "Single.opus",
                "Band/Loose 2.mp3",
                "Band/Loose 10.mp3",
                "Band/Album 2/t2 Two.flac",
                "Band/Album 2/t10 Ten.flac",
                "Band/Album 2/Bonus.ogg",
                "Band/Album 10/t1 Intro.mp3",
            ]
        );
        assert_eq!(found[3].meta.as_ref().unwrap().track_number, Some(2));
    }

    #[test]
    fn symlink_loops_are_visited_once() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        touch(root, "a/x.mp3");
        std::os::unix::fs::symlink(root.join("a"), root.join("a/loop")).unwrap();
        let found = scan(&[root.join("a")], |_| None);
        assert_eq!(names(&found, root), ["a/x.mp3"]);
    }

    #[test]
    fn audio_files_below_finds_nested_audio_once() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        touch(root, "A/1.mp3");
        touch(root, "A/B/2.flac");
        touch(root, "A/cover.jpg");
        touch(root, ".hidden/3.mp3");
        std::os::unix::fs::symlink(root.join("A"), root.join("A/B/loop")).unwrap();
        let mut found = audio_files_below(root, &|| false);
        found.sort();
        assert_eq!(found, [root.join("A/1.mp3"), root.join("A/B/2.flac")]);
        assert!(audio_files_below(root, &|| true).is_empty());
    }

    #[test]
    fn missing_inputs_are_skipped() {
        assert!(scan(&[PathBuf::from("/nonexistent/x.mp3")], |_| None).is_empty());
    }
}
