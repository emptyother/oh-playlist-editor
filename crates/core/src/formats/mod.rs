// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reading and writing playlist files: M3U/M3U8, PLS and XSPF.

mod m3u;
mod pls;
mod xspf;

use std::path::{Path, PathBuf};

use crate::encoding::{self, SourceEncoding, TextEncoding};
use crate::error::{Error, Result};
use crate::model::{Entry, EntryId, Location, Playlist};
use crate::paths::{self, MountTable, RenderHint};

/// A playlist file format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    /// `.m3u`: encoding detected on read; UTF-8 (or the original encoding)
    /// on write.
    M3u,
    /// `.m3u8`: always UTF-8.
    M3u8,
    Pls,
    Xspf,
}

impl Format {
    /// The format belonging to a file extension (case-insensitive).
    pub fn from_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "m3u" => Some(Format::M3u),
            "m3u8" => Some(Format::M3u8),
            "pls" => Some(Format::Pls),
            "xspf" => Some(Format::Xspf),
            _ => None,
        }
    }

    /// Guesses the format from the content, for files without a known
    /// extension.
    pub fn sniff(text: &str) -> Self {
        let start = text.trim_start();
        let lower: String = start
            .chars()
            .take(16)
            .collect::<String>()
            .to_ascii_lowercase();
        if lower.starts_with("[playlist]") {
            Format::Pls
        } else if lower.starts_with("<?xml") || lower.starts_with("<playlist") {
            Format::Xspf
        } else {
            Format::M3u
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Format::M3u => "m3u",
            Format::M3u8 => "m3u8",
            Format::Pls => "pls",
            Format::Xspf => "xspf",
        }
    }
}

/// A playlist read from a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    pub playlist: Playlist,
    pub format: Format,
    pub encoding: SourceEncoding,
}

/// The folder that relative paths of a playlist file at `path` refer to:
/// its parent folder, absolute and normalised.
pub fn playlist_dir(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    paths::normalize(absolute.parent().unwrap_or(Path::new("/")))
}

/// Parses playlist file contents. `path` is where the file lives: it
/// decides the format (by extension, else by content) and the folder that
/// relative paths are resolved against. The file system is not accessed.
pub fn read(bytes: &[u8], path: &Path) -> Result<Loaded> {
    let decoded = encoding::decode(bytes);
    let format = Format::from_path(path).unwrap_or_else(|| Format::sniff(&decoded.text));
    let base_dir = playlist_dir(path);
    let playlist = match format {
        Format::M3u | Format::M3u8 => m3u::parse(&decoded.text, &base_dir),
        Format::Pls => pls::parse(&decoded.text, &base_dir),
        Format::Xspf => {
            xspf::parse(&decoded.text, &base_dir).map_err(|message| Error::InvalidXspf {
                path: path.to_path_buf(),
                message,
            })?
        }
    };
    Ok(Loaded {
        playlist,
        format,
        encoding: decoded.encoding,
    })
}

/// Encoding for `.m3u` and `.pls` files (`.m3u8` and XSPF are always UTF-8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum M3uEncoding {
    #[default]
    Utf8,
    /// Write Windows-1252 again if the file was read as Windows-1252.
    KeepOriginal,
}

#[derive(Debug, Clone, Copy)]
pub struct WriteOptions<'a> {
    pub format: Format,
    pub m3u_encoding: M3uEncoding,
    /// The encoding the playlist was read in (for [`M3uEncoding::KeepOriginal`]).
    pub source_encoding: SourceEncoding,
    pub mounts: &'a MountTable,
}

/// Something the user should know about a written file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteHint {
    /// An entry's path was written differently than its path mode asked.
    Path { entry: EntryId, hint: RenderHint },
    /// The text could not be represented in the original encoding; the file
    /// was written as UTF-8 instead.
    EncodingFallback,
}

/// The bytes of a written playlist file, plus hints for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub bytes: Vec<u8>,
    pub hints: Vec<WriteHint>,
}

/// Renders a playlist for a file at `target`. Paths are rendered relative
/// to the folder of `target`. Does not touch the file system.
pub fn write(playlist: &Playlist, target: &Path, options: &WriteOptions<'_>) -> Written {
    let target_dir = playlist_dir(target);
    let mut context = WriteContext {
        target_dir: &target_dir,
        mounts: options.mounts,
        hints: Vec::new(),
    };
    let text = match options.format {
        Format::M3u | Format::M3u8 => m3u::write(playlist, &mut context),
        Format::Pls => pls::write(playlist, &mut context),
        Format::Xspf => xspf::write(playlist, &mut context),
    };
    let mut hints = context.hints;
    let keep_windows_1252 = matches!(options.format, Format::M3u | Format::Pls)
        && options.m3u_encoding == M3uEncoding::KeepOriginal
        && options.source_encoding == SourceEncoding::Windows1252;
    let bytes = if keep_windows_1252 {
        encoding::encode(&text, TextEncoding::Windows1252).unwrap_or_else(|| {
            hints.push(WriteHint::EncodingFallback);
            text.into_bytes()
        })
    } else {
        text.into_bytes()
    };
    Written { bytes, hints }
}

/// Shared state of the format writers.
struct WriteContext<'a> {
    target_dir: &'a Path,
    mounts: &'a MountTable,
    hints: Vec<WriteHint>,
}

impl WriteContext<'_> {
    /// The path text of an entry for M3U/PLS.
    fn path_text(&mut self, entry: &Entry) -> String {
        match &entry.location {
            Location::Local(path) => {
                let rendered =
                    paths::render_path(path, entry.path_mode, self.target_dir, self.mounts);
                self.note(entry, rendered.hint);
                rendered.text
            }
            Location::Url(text) | Location::Foreign(text) => text.clone(),
        }
    }

    /// The location of an entry for XSPF.
    fn uri_text(&mut self, entry: &Entry) -> String {
        match &entry.location {
            Location::Local(path) => {
                let rendered =
                    paths::render_uri(path, entry.path_mode, self.target_dir, self.mounts);
                self.note(entry, rendered.hint);
                rendered.text
            }
            Location::Url(text) | Location::Foreign(text) => text.clone(),
        }
    }

    fn note(&mut self, entry: &Entry, hint: Option<RenderHint>) {
        if let Some(hint) = hint {
            self.hints.push(WriteHint::Path {
                entry: entry.id(),
                hint,
            });
        }
    }
}

/// Splits text into lines on `\n`, `\r\n` or `\r`, trimmed, skipping empty
/// lines.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split(['\n', '\r'])
        .map(str::trim)
        .filter(|line| !line.is_empty())
}

/// Makes text safe for a single line of a line-based format.
fn one_line(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}

/// Rounds a duration to whole seconds for M3U/PLS; -1 means unknown.
fn seconds_or_unknown(entry: &Entry) -> i64 {
    entry.duration().map_or(-1, |duration| {
        i64::try_from((duration.as_millis() + 500) / 1000).unwrap_or(i64::MAX)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_from_extension_and_content() {
        assert_eq!(
            Format::from_path(Path::new("/a/List.M3U8")),
            Some(Format::M3u8)
        );
        assert_eq!(
            Format::from_path(Path::new("/a/list.xspf")),
            Some(Format::Xspf)
        );
        assert_eq!(Format::from_path(Path::new("/a/list.txt")), None);
        assert_eq!(Format::sniff("\n[Playlist]\nFile1=a.mp3"), Format::Pls);
        assert_eq!(
            Format::sniff("<?xml version=\"1.0\"?><playlist/>"),
            Format::Xspf
        );
        assert_eq!(Format::sniff("#EXTM3U\n"), Format::M3u);
    }

    #[test]
    fn playlist_dir_is_absolute_parent() {
        assert_eq!(
            playlist_dir(Path::new("/m/lists/../x.m3u")),
            PathBuf::from("/m")
        );
    }
}
