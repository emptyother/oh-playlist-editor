// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! M3U and M3U8, plain and extended.
//!
//! Reading keeps comments and unknown directives: lines before the first
//! entry are header lines, except entry-level directives such as `#EXTGRP`;
//! all other lines are attached to the entry that follows them, and lines
//! after the last entry are the trailer. Writing always produces extended
//! M3U with an `#EXTINF` line per entry.

use std::fmt::Write as _;
use std::path::Path;
use std::time::Duration;

use super::{WriteContext, lines, one_line, seconds_or_unknown};
use crate::model::Playlist;
use crate::paths;

/// Directives that describe the entry following them, so they are attached
/// to it even before the first entry.
const ENTRY_DIRECTIVES: &[&str] = &[
    "#EXTGRP:",
    "#EXTALB:",
    "#EXTART:",
    "#EXTGENRE:",
    "#EXTVLCOPT:",
    "#EXTBYT:",
    "#EXTBIN:",
    "#EXTIMG:",
    "#KODIPROP:",
];

/// A parsed `#EXTINF` line.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ExtInf {
    duration: Option<Duration>,
    attributes: Option<String>,
    display: Option<String>,
    /// The line as read, kept in case no entry follows it.
    raw: String,
}

pub(super) fn parse(text: &str, base_dir: &Path) -> Playlist {
    let mut playlist = Playlist::new();
    let mut pending: Vec<String> = Vec::new();
    let mut extinf: Option<ExtInf> = None;
    let mut seen_entry = false;

    for line in lines(text) {
        if line.starts_with('#') {
            if line.eq_ignore_ascii_case("#EXTM3U") {
                continue;
            }
            if let Some(name) = strip_prefix_ignore_case(line, "#PLAYLIST:") {
                playlist.name = Some(name.trim().to_owned()).filter(|name| !name.is_empty());
                continue;
            }
            if let Some(info) = strip_prefix_ignore_case(line, "#EXTINF:") {
                // Two #EXTINF in a row: keep the earlier one verbatim.
                if let Some(previous) = extinf.replace(parse_extinf(info, line)) {
                    pending.push(previous.raw);
                }
                continue;
            }
            if seen_entry || is_entry_directive(line) {
                pending.push(line.to_owned());
            } else {
                playlist.preserved.m3u_header.push(line.to_owned());
            }
            continue;
        }

        let Some(parsed) = paths::parse_location(line, base_dir) else {
            continue;
        };
        let mut entry = playlist.new_entry(parsed.location, parsed.path_mode);
        if let Some(extinf) = extinf.take() {
            entry.info.duration = extinf.duration;
            entry.info.display = extinf.display;
            entry.preserved.extinf_attributes = extinf.attributes;
        }
        entry.preserved.m3u_lines = std::mem::take(&mut pending);
        playlist.push(entry);
        seen_entry = true;
    }

    if let Some(extinf) = extinf {
        pending.push(extinf.raw);
    }
    playlist.preserved.m3u_trailer = pending;
    playlist
}

pub(super) fn write(playlist: &Playlist, context: &mut WriteContext<'_>) -> String {
    let mut out = String::from("#EXTM3U\n");
    if let Some(name) = &playlist.name {
        let _ = writeln!(out, "#PLAYLIST:{}", one_line(name));
    }
    for line in &playlist.preserved.m3u_header {
        let _ = writeln!(out, "{line}");
    }
    for entry in playlist.entries() {
        for line in &entry.preserved.m3u_lines {
            let _ = writeln!(out, "{line}");
        }
        let attributes = entry.preserved.extinf_attributes.as_deref().unwrap_or("");
        let _ = writeln!(
            out,
            "#EXTINF:{}{attributes},{}",
            seconds_or_unknown(entry),
            one_line(&entry.display_text())
        );
        let _ = writeln!(out, "{}", context.path_text(entry));
    }
    for line in &playlist.preserved.m3u_trailer {
        let _ = writeln!(out, "{line}");
    }
    out
}

fn is_entry_directive(line: &str) -> bool {
    ENTRY_DIRECTIVES
        .iter()
        .any(|directive| strip_prefix_ignore_case(line, directive).is_some())
}

fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// Parses what follows `#EXTINF:`: `<duration>[ attributes],<display>`.
/// The comma that ends the attributes is the first one outside double
/// quotes (attribute values such as `tvg-name="a, b"` may contain commas).
fn parse_extinf(info: &str, raw: &str) -> ExtInf {
    let mut in_quotes = false;
    let comma = info.char_indices().find_map(|(index, c)| match c {
        '"' => {
            in_quotes = !in_quotes;
            None
        }
        ',' if !in_quotes => Some(index),
        _ => None,
    });
    let (head, display) = match comma {
        Some(index) => (&info[..index], &info[index + 1..]),
        None => (info, ""),
    };
    let head = head.trim_start();
    let (duration_text, attributes) = match head.find(char::is_whitespace) {
        Some(index) => (&head[..index], &head[index..]),
        None => (head, ""),
    };
    let duration = duration_text
        .parse::<f64>()
        .ok()
        .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
        .map(Duration::from_secs_f64);
    ExtInf {
        duration,
        attributes: (!attributes.trim().is_empty()).then(|| attributes.trim_end().to_owned()),
        display: Some(display.trim().to_owned()).filter(|display| !display.is_empty()),
        raw: raw.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Location, PathMode};
    use crate::paths::MountTable;
    use std::path::PathBuf;

    const BASE: &str = "/home/tom/Musikk/Lister";

    fn parse_text(text: &str) -> Playlist {
        parse(text, Path::new(BASE))
    }

    fn write_text(playlist: &Playlist, target_dir: &str) -> String {
        let mounts = MountTable::single_root();
        let mut context = WriteContext {
            target_dir: Path::new(target_dir),
            mounts: &mounts,
            hints: Vec::new(),
        };
        write(playlist, &mut context)
    }

    #[test]
    fn extinf_with_attributes_and_commas_in_quotes() {
        let extinf = parse_extinf(r#"-1 tvg-id="x" tvg-name="a, b",Radio, Live"#, "raw");
        assert_eq!(extinf.duration, None);
        assert_eq!(
            extinf.attributes.as_deref(),
            Some(r#" tvg-id="x" tvg-name="a, b""#)
        );
        assert_eq!(extinf.display.as_deref(), Some("Radio, Live"));

        let extinf = parse_extinf("215.4,Band - Song", "raw");
        assert_eq!(extinf.duration, Some(Duration::from_secs_f64(215.4)));
        assert_eq!(extinf.attributes, None);
        assert_eq!(extinf.display.as_deref(), Some("Band - Song"));
    }

    #[test]
    fn extended_m3u_with_header_attached_lines_and_trailer() {
        let text = "\
#EXTM3U
#PLAYLIST:Kveldsmusikk
# Laget for hånd
#EXTALBUMARTURL:cover.jpg
#EXTGRP:Rolig
#EXTINF:215,Band - Første
../Band/01 Første.flac

# Andre spor
#EXTINF:-1,
../Band/02 Andre.flac
# slutt
";
        let playlist = parse_text(text);
        assert_eq!(playlist.name.as_deref(), Some("Kveldsmusikk"));
        assert_eq!(
            playlist.preserved.m3u_header,
            ["# Laget for hånd", "#EXTALBUMARTURL:cover.jpg"]
        );
        assert_eq!(playlist.preserved.m3u_trailer, ["# slutt"]);

        let [first, second] = playlist.entries() else {
            panic!("two entries")
        };
        assert_eq!(
            first.location,
            Location::Local(PathBuf::from("/home/tom/Musikk/Band/01 Første.flac"))
        );
        assert_eq!(first.path_mode, PathMode::Relative);
        assert_eq!(first.info.duration, Some(Duration::from_secs(215)));
        assert_eq!(first.info.display.as_deref(), Some("Band - Første"));
        assert_eq!(first.preserved.m3u_lines, ["#EXTGRP:Rolig"]);
        assert_eq!(second.preserved.m3u_lines, ["# Andre spor"]);
        assert_eq!(second.info.duration, None);
        assert_eq!(second.info.display, None);

        let expected = "\
#EXTM3U
#PLAYLIST:Kveldsmusikk
# Laget for hånd
#EXTALBUMARTURL:cover.jpg
#EXTGRP:Rolig
#EXTINF:215,Band - Første
../Band/01 Første.flac
# Andre spor
#EXTINF:-1,02 Andre
../Band/02 Andre.flac
# slutt
";
        assert_eq!(write_text(&playlist, BASE), expected);
    }

    #[test]
    fn plain_m3u_with_crlf_gets_extinf_on_write() {
        let playlist = parse_text("Spor 1.mp3\r\nUndermappe\\Spor 2.mp3\r\n");
        assert_eq!(playlist.len(), 2);
        assert_eq!(
            write_text(&playlist, BASE),
            "#EXTM3U\n#EXTINF:-1,Spor 1\nSpor 1.mp3\n#EXTINF:-1,Spor 2\nUndermappe/Spor 2.mp3\n"
        );
    }

    #[test]
    fn dangling_extinf_is_kept_in_trailer() {
        let playlist = parse_text("#EXTM3U\na.mp3\n#EXTINF:10,Lost\n");
        assert_eq!(playlist.preserved.m3u_trailer, ["#EXTINF:10,Lost"]);
    }

    #[test]
    fn urls_and_foreign_paths_are_written_verbatim() {
        let playlist =
            parse_text("#EXTINF:-1,Radio\nhttp://radio.example/stream\nC:\\Music\\a.mp3\n");
        let written = write_text(&playlist, BASE);
        assert!(written.contains("\nhttp://radio.example/stream\n"));
        assert!(written.contains("\nC:\\Music\\a.mp3\n"));
    }
}
