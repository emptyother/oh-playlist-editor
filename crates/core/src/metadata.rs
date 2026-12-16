// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reading tags from audio files with `lofty`.
//!
//! Read-only: audio files are only ever opened for reading.

use std::path::Path;
use std::time::Duration;

use lofty::config::{ParseOptions, ParsingMode};
use lofty::prelude::{Accessor, AudioFile, ItemKey, TaggedFileExt};
use lofty::probe::Probe;

use crate::error::{Error, Result};
use crate::model::TrackMeta;

/// File extensions treated as audio when adding files and folders.
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "aac", "aif", "aiff", "ape", "dsf", "flac", "m4a", "m4b", "mp3", "mp4", "mpc", "oga", "ogg",
    "opus", "spx", "wav", "wma", "wv",
];

/// Whether a path has an audio file extension (case-insensitive).
pub fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            AUDIO_EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

/// Reads artist, title, album, album artist, track and disc number, year and
/// duration. The format is detected from the content, not the extension.
/// Cover art is skipped.
pub fn read_track_meta(path: &Path) -> Result<TrackMeta> {
    let error = |message: String| Error::Metadata {
        path: path.to_path_buf(),
        message,
    };
    let tagged_file = Probe::open(path)
        .map_err(|e| error(e.to_string()))?
        // Relaxed: we only read, so a malformed item (such as an ID3v2.4
        // date written as "18.06.2025") is skipped instead of failing the
        // whole file.
        .options(
            ParseOptions::new()
                .read_cover_art(false)
                .parsing_mode(ParsingMode::Relaxed),
        )
        .guess_file_type()
        .map_err(|e| error(e.to_string()))?
        .read()
        .map_err(|e| error(e.to_string()))?;

    let duration = tagged_file.properties().duration();
    let mut meta = TrackMeta {
        duration: (duration > Duration::ZERO).then_some(duration),
        ..TrackMeta::default()
    };
    if let Some(tag) = tagged_file
        .primary_tag()
        .or_else(|| tagged_file.first_tag())
    {
        meta.artist = clean(tag.artist().as_deref());
        meta.title = clean(tag.title().as_deref());
        meta.album = clean(tag.album().as_deref());
        meta.album_artist = clean(tag.get_string(ItemKey::AlbumArtist));
        meta.track_number = tag.track();
        meta.disc_number = tag.disk();
        meta.year = tag.date().map(|date| date.year);
    }
    Ok(meta)
}

fn clean(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_extensions_are_case_insensitive() {
        assert!(is_audio_file(Path::new("/m/Song.FLAC")));
        assert!(is_audio_file(Path::new("/m/a.opus")));
        assert!(!is_audio_file(Path::new("/m/cover.jpg")));
        assert!(!is_audio_file(Path::new("/m/flac")));
    }

    #[test]
    fn missing_file_is_a_metadata_error() {
        let result = read_track_meta(Path::new("/nonexistent/x.mp3"));
        assert!(matches!(result, Err(Error::Metadata { .. })));
    }
}
