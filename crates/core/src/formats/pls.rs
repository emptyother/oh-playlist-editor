// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! PLS: an INI-style format with `FileN`, `TitleN` and `LengthN` keys.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::time::Duration;

use super::{WriteContext, lines, one_line, seconds_or_unknown};
use crate::model::Playlist;
use crate::paths;

#[derive(Default)]
struct Item {
    file: Option<String>,
    title: Option<String>,
    length: Option<i64>,
}

pub(super) fn parse(text: &str, base_dir: &Path) -> Playlist {
    let mut items: BTreeMap<u32, Item> = BTreeMap::new();
    for line in lines(text) {
        if line.starts_with([';', '#', '[']) {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim();
        let digits = key.trim_start_matches(|c: char| c.is_ascii_alphabetic());
        let Ok(number) = digits.parse::<u32>() else {
            continue;
        };
        let item = items.entry(number).or_default();
        match &key[..key.len() - digits.len()] {
            "file" => item.file = Some(value.to_owned()),
            "title" => item.title = Some(value.to_owned()).filter(|title| !title.is_empty()),
            "length" => item.length = value.parse().ok(),
            _ => {}
        }
    }

    let mut playlist = Playlist::new();
    for item in items.into_values() {
        let Some(parsed) = item
            .file
            .as_deref()
            .and_then(|file| paths::parse_location(file, base_dir))
        else {
            continue;
        };
        let mut entry = playlist.new_entry(parsed.location, parsed.path_mode);
        entry.info.display = item.title;
        entry.info.duration = item
            .length
            .and_then(|seconds| u64::try_from(seconds).ok())
            .map(Duration::from_secs);
        playlist.push(entry);
    }
    playlist
}

pub(super) fn write(playlist: &Playlist, context: &mut WriteContext<'_>) -> String {
    let mut out = String::from("[playlist]\n");
    for (index, entry) in playlist.entries().iter().enumerate() {
        let number = index + 1;
        let _ = writeln!(out, "File{number}={}", context.path_text(entry));
        let _ = writeln!(out, "Title{number}={}", one_line(&entry.display_text()));
        let _ = writeln!(out, "Length{number}={}", seconds_or_unknown(entry));
    }
    let _ = writeln!(out, "NumberOfEntries={}", playlist.len());
    out.push_str("Version=2\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Location, PathMode};
    use crate::paths::MountTable;
    use std::path::PathBuf;

    #[test]
    fn parses_entries_in_number_order_case_insensitively() {
        let text = "\
[playlist]
NumberOfEntries=3
file2=http://radio.example/stream
Title2=Radio
Length2=-1
File1=..\\Band\\Sang.mp3
Title1=Band - Sang
Length1=180
Title3=No file
Version=2
";
        let playlist = parse(text, Path::new("/m/lists"));
        let [first, second] = playlist.entries() else {
            panic!("two entries")
        };
        assert_eq!(
            first.location,
            Location::Local(PathBuf::from("/m/Band/Sang.mp3"))
        );
        assert_eq!(first.path_mode, PathMode::Relative);
        assert_eq!(first.info.display.as_deref(), Some("Band - Sang"));
        assert_eq!(first.info.duration, Some(Duration::from_secs(180)));
        assert_eq!(
            second.location,
            Location::Url("http://radio.example/stream".into())
        );
        assert_eq!(second.info.duration, None);
    }

    #[test]
    fn writes_numbered_keys() {
        let playlist = parse(
            "[playlist]\nFile1=a b.mp3\nTitle1=A B\nLength1=61\n",
            Path::new("/m"),
        );
        let mounts = MountTable::single_root();
        let mut context = WriteContext {
            target_dir: Path::new("/m"),
            mounts: &mounts,
            hints: Vec::new(),
        };
        assert_eq!(
            write(&playlist, &mut context),
            "[playlist]\nFile1=a b.mp3\nTitle1=A B\nLength1=61\nNumberOfEntries=1\nVersion=2\n"
        );
    }
}
