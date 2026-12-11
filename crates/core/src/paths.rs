// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! Path logic: turning the path text of a playlist into [`Location`]s and
//! back.
//!
//! Reading resolves every local path to an absolute, *lexically* normalised
//! path (no file system access, symlinks are not resolved) and remembers
//! whether it was written relative or absolute. Writing renders each path
//! relative to the folder of the file being written, so "Save As" into
//! another folder recomputes relative paths automatically.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, percent_encode};

use crate::model::{Location, PathMode};

/// Bytes left unencoded in `file://` URIs and XSPF locations: unreserved
/// characters and the path separator.
const PATH_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'/')
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// A location parsed from a playlist, with the path mode it was written in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedLocation {
    pub location: Location,
    pub path_mode: PathMode,
}

impl ParsedLocation {
    fn new(location: Location, path_mode: PathMode) -> Self {
        Self {
            location,
            path_mode,
        }
    }
}

/// Parses a path line of an M3U or PLS playlist.
///
/// Accepts relative and absolute paths, `file://` URIs (percent-encoded),
/// other URLs (kept as [`Location::Url`]) and Windows paths: backslashes are
/// turned into slashes, while drive-letter and UNC paths cannot be resolved
/// here and become [`Location::Foreign`]. Relative paths are resolved
/// against `base_dir`, the folder of the playlist file. Returns `None` for an
/// empty line.
pub fn parse_location(raw: &str, base_dir: &Path) -> Option<ParsedLocation> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some(parsed) = parse_scheme_or_foreign(raw) {
        return Some(parsed);
    }
    Some(resolve_path(Path::new(&raw.replace('\\', "/")), base_dir))
}

/// Parses an XSPF `<location>`, which is a URI reference: a `file://` URI,
/// another URL, or a percent-encoded path relative to the playlist.
pub fn parse_uri_reference(raw: &str, base_dir: &Path) -> Option<ParsedLocation> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some(parsed) = parse_scheme_or_foreign(raw) {
        return Some(parsed);
    }
    let bytes: Vec<u8> = percent_decode_str(raw).collect();
    Some(resolve_path(
        Path::new(&OsString::from_vec(bytes)),
        base_dir,
    ))
}

/// Handles the cases shared by plain paths and URI references: `file:`
/// URIs, other URLs and Windows paths.
fn parse_scheme_or_foreign(raw: &str) -> Option<ParsedLocation> {
    if has_prefix_ignore_case(raw, "file:") {
        return Some(match parse_file_uri(raw) {
            Some(path) => ParsedLocation::new(Location::Local(path), PathMode::Absolute),
            // Remote host or a Windows drive: nothing we can resolve here.
            None => ParsedLocation::new(Location::Foreign(raw.to_owned()), PathMode::Absolute),
        });
    }
    if is_url(raw) {
        return Some(ParsedLocation::new(
            Location::Url(raw.to_owned()),
            PathMode::Absolute,
        ));
    }
    if is_windows_absolute(raw) {
        return Some(ParsedLocation::new(
            Location::Foreign(raw.to_owned()),
            PathMode::Absolute,
        ));
    }
    None
}

fn resolve_path(path: &Path, base_dir: &Path) -> ParsedLocation {
    if path.is_absolute() {
        ParsedLocation::new(Location::Local(normalize(path)), PathMode::Absolute)
    } else {
        ParsedLocation::new(
            Location::Local(normalize(&base_dir.join(path))),
            PathMode::Relative,
        )
    }
}

/// Parses a local `file:` URI (`file:///p`, `file://localhost/p`, `file:/p`)
/// into a normalised absolute path. Returns `None` for other hosts and for
/// Windows drive paths (`file:///C:/...`).
pub fn parse_file_uri(uri: &str) -> Option<PathBuf> {
    if !has_prefix_ignore_case(uri, "file:") {
        return None;
    }
    let rest = &uri["file:".len()..];
    let path = match rest.strip_prefix("//") {
        Some(after) => {
            let slash = after.find('/')?;
            let host = &after[..slash];
            if !(host.is_empty() || host.eq_ignore_ascii_case("localhost")) {
                return None;
            }
            &after[slash..]
        }
        None => rest,
    };
    if !path.starts_with('/') {
        return None;
    }
    let bytes = path.as_bytes();
    if bytes.len() >= 3 && bytes[1].is_ascii_alphabetic() && bytes[2] == b':' {
        return None;
    }
    let decoded: Vec<u8> = percent_decode_str(path).collect();
    Some(normalize(Path::new(&OsString::from_vec(decoded))))
}

/// Renders an absolute path as a `file://` URI, percent-encoding everything
/// but unreserved characters and `/` (non-ASCII bytes included).
pub fn to_file_uri(path: &Path) -> String {
    format!(
        "file://{}",
        percent_encode(path.as_os_str().as_bytes(), PATH_ENCODE_SET)
    )
}

/// Percent-encodes a (relative) path for use as a URI reference.
pub fn to_uri_reference(path: &Path) -> String {
    percent_encode(path.as_os_str().as_bytes(), PATH_ENCODE_SET).to_string()
}

fn has_prefix_ignore_case(text: &str, prefix: &str) -> bool {
    text.len() >= prefix.len()
        && text.is_char_boundary(prefix.len())
        && text[..prefix.len()].eq_ignore_ascii_case(prefix)
}

/// `scheme://...` with a scheme of at least two characters (so a Windows
/// drive letter is never taken for a scheme).
fn is_url(raw: &str) -> bool {
    let Some(end) = raw.find("://") else {
        return false;
    };
    let scheme = &raw[..end];
    let mut chars = scheme.chars();
    scheme.len() >= 2
        && chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// `C:\...`, `C:/...`, `C:...` (drive-relative) or `\\server\share`.
fn is_windows_absolute(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
        || raw.starts_with("\\\\")
}

/// Normalises a path lexically: removes `.` and empty components and
/// resolves `..` against the preceding component. Does not touch the file
/// system, so symlinks are kept as the user sees them. `..` at the root is
/// dropped; leading `..` of a relative path is kept.
pub fn normalize(path: &Path) -> PathBuf {
    let mut absolute = false;
    let mut parts: Vec<&OsStr> = Vec::new();
    for component in path.components() {
        match component {
            Component::Prefix(_) => {}
            Component::RootDir => {
                absolute = true;
                parts.clear();
            }
            Component::CurDir => {}
            Component::ParentDir => match parts.last() {
                Some(last) if *last != OsStr::new("..") => {
                    parts.pop();
                }
                _ if absolute => {}
                _ => parts.push(OsStr::new("..")),
            },
            Component::Normal(name) => parts.push(name),
        }
    }
    let mut out = if absolute {
        PathBuf::from("/")
    } else {
        PathBuf::new()
    };
    out.extend(parts);
    if out.as_os_str().is_empty() {
        out.push(".");
    }
    out
}

/// The relative path from directory `from_dir` to `to`. Both must be
/// absolute and normalised.
pub fn relative_path(from_dir: &Path, to: &Path) -> PathBuf {
    let from: Vec<Component> = from_dir.components().collect();
    let to_components: Vec<Component> = to.components().collect();
    let common = from
        .iter()
        .zip(&to_components)
        .take_while(|(a, b)| a == b)
        .count();
    let mut out = PathBuf::new();
    for _ in common..from.len() {
        out.push("..");
    }
    out.extend(&to_components[common..]);
    if out.as_os_str().is_empty() {
        out.push(".");
    }
    out
}

/// Why a path was not written the way its entry asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderHint {
    /// The entry is relative, but the playlist and the track are on
    /// different mount points; written as an absolute path instead.
    RelativeImpossible,
    /// The path is not valid UTF-8 and was written lossily.
    NotUtf8,
}

/// The text written for a path, plus a hint if it differs from what the
/// entry's path mode asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    pub text: String,
    pub hint: Option<RenderHint>,
}

/// Chooses between the relative and the absolute form of `path` for a
/// playlist in `target_dir`, following `mode` and the mount table.
fn choose_form(
    path: &Path,
    mode: PathMode,
    target_dir: &Path,
    mounts: &MountTable,
) -> (PathBuf, Option<RenderHint>) {
    match mode {
        PathMode::Absolute => (path.to_path_buf(), None),
        PathMode::Relative if mounts.same_mount(target_dir, path) => {
            (relative_path(target_dir, path), None)
        }
        PathMode::Relative => (path.to_path_buf(), Some(RenderHint::RelativeImpossible)),
    }
}

/// Renders a local path as written in M3U and PLS files.
pub fn render_path(
    path: &Path,
    mode: PathMode,
    target_dir: &Path,
    mounts: &MountTable,
) -> Rendered {
    let (form, mut hint) = choose_form(path, mode, target_dir, mounts);
    let text = match form.to_str() {
        Some(text) => text.to_owned(),
        None => {
            hint = hint.or(Some(RenderHint::NotUtf8));
            form.to_string_lossy().into_owned()
        }
    };
    Rendered { text, hint }
}

/// Renders a local path as an XSPF `<location>`: a `file://` URI when
/// absolute, a percent-encoded relative reference otherwise.
pub fn render_uri(path: &Path, mode: PathMode, target_dir: &Path, mounts: &MountTable) -> Rendered {
    let (form, hint) = choose_form(path, mode, target_dir, mounts);
    let text = if form.is_absolute() {
        to_file_uri(&form)
    } else {
        to_uri_reference(&form)
    };
    Rendered { text, hint }
}

/// The mount points of the system, used to decide whether a relative path
/// between two locations makes sense.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MountTable {
    /// Sorted with the deepest mount points first.
    mount_points: Vec<PathBuf>,
}

impl MountTable {
    /// Reads `/proc/self/mountinfo`. Falls back to a single root mount if it
    /// cannot be read.
    pub fn from_system() -> Self {
        std::fs::read_to_string("/proc/self/mountinfo")
            .map(|text| Self::parse_mountinfo(&text))
            .unwrap_or_else(|_| Self::single_root())
    }

    /// A table where everything is on one file system.
    pub fn single_root() -> Self {
        Self::from_mount_points([PathBuf::from("/")])
    }

    pub fn from_mount_points(points: impl IntoIterator<Item = PathBuf>) -> Self {
        let mut mount_points: Vec<PathBuf> = points.into_iter().map(|p| normalize(&p)).collect();
        if !mount_points.iter().any(|p| p == Path::new("/")) {
            mount_points.push(PathBuf::from("/"));
        }
        mount_points.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
        mount_points.dedup();
        Self { mount_points }
    }

    /// Parses the format of `/proc/self/mountinfo` (the mount point is the
    /// fifth field, with spaces etc. escaped as octal `\040`).
    pub fn parse_mountinfo(text: &str) -> Self {
        Self::from_mount_points(
            text.lines()
                .filter_map(|line| line.split(' ').nth(4))
                .map(|field| PathBuf::from(OsString::from_vec(unescape_octal(field)))),
        )
    }

    /// The mount point that contains `path`.
    pub fn mount_point_of(&self, path: &Path) -> &Path {
        self.mount_points
            .iter()
            .find(|mount| path.starts_with(mount))
            .map_or(Path::new("/"), PathBuf::as_path)
    }

    pub fn same_mount(&self, a: &Path, b: &Path) -> bool {
        self.mount_point_of(a) == self.mount_point_of(b)
    }
}

/// Decodes the `\ooo` octal escapes used in `/proc/self/mountinfo`.
fn unescape_octal(field: &str) -> Vec<u8> {
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let escaped = (bytes[i] == b'\\')
            .then(|| bytes.get(i + 1..i + 4))
            .flatten()
            .filter(|digits| digits.iter().all(|b| (b'0'..=b'7').contains(b)))
            .and_then(|digits| {
                let value = digits
                    .iter()
                    .fold(0u16, |acc, b| acc * 8 + u16::from(b - b'0'));
                u8::try_from(value).ok()
            });
        match escaped {
            Some(byte) => {
                out.push(byte);
                i += 4;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    fn local(location: &ParsedLocation) -> &Path {
        location.location.local_path().expect("local path")
    }

    const BASE: &str = "/home/tom/Musikk/Spillelister";

    #[test]
    fn normalize_resolves_dots_lexically() {
        assert_eq!(normalize(&p("/a/./b/../c//d/")), p("/a/c/d"));
        assert_eq!(normalize(&p("/../a")), p("/a"));
        assert_eq!(normalize(&p("../a/../../b")), p("../../b"));
        assert_eq!(normalize(&p("a/..")), p("."));
    }

    #[test]
    fn relative_paths_resolve_against_the_playlist_folder() {
        let parsed = parse_location("../Band/Album/01 Spor.flac", Path::new(BASE)).unwrap();
        assert_eq!(
            local(&parsed),
            p("/home/tom/Musikk/Band/Album/01 Spor.flac")
        );
        assert_eq!(parsed.path_mode, PathMode::Relative);
    }

    #[test]
    fn absolute_paths_stay_absolute() {
        let parsed = parse_location("/mnt/nas/musikk/æøå/Sang.mp3", Path::new(BASE)).unwrap();
        assert_eq!(local(&parsed), p("/mnt/nas/musikk/æøå/Sang.mp3"));
        assert_eq!(parsed.path_mode, PathMode::Absolute);
    }

    #[test]
    fn backslashes_become_slashes() {
        let parsed = parse_location(r"..\Band\Album\01 Spor.flac", Path::new(BASE)).unwrap();
        assert_eq!(
            local(&parsed),
            p("/home/tom/Musikk/Band/Album/01 Spor.flac")
        );
    }

    #[test]
    fn file_uris_are_percent_decoded() {
        let parsed = parse_location(
            "file:///home/tom/Musikk/Bl%C3%A5%20b%C3%A6r/S%C3%B8t.ogg",
            Path::new(BASE),
        )
        .unwrap();
        assert_eq!(local(&parsed), p("/home/tom/Musikk/Blå bær/Søt.ogg"));
        assert_eq!(parsed.path_mode, PathMode::Absolute);
        for uri in [
            "file://localhost/a/b.mp3",
            "FILE:///a/b.mp3",
            "file:/a/b.mp3",
        ] {
            assert_eq!(parse_file_uri(uri), Some(p("/a/b.mp3")), "{uri}");
        }
    }

    #[test]
    fn unresolvable_locations_are_foreign_or_urls() {
        let base = Path::new(BASE);
        let cases = [
            (
                r"C:\Music\a.mp3",
                Location::Foreign(r"C:\Music\a.mp3".into()),
            ),
            ("D:/Music/a.mp3", Location::Foreign("D:/Music/a.mp3".into())),
            (
                r"\\server\share\a.mp3",
                Location::Foreign(r"\\server\share\a.mp3".into()),
            ),
            (
                "file:///C:/Music/a.mp3",
                Location::Foreign("file:///C:/Music/a.mp3".into()),
            ),
            (
                "file://nas/music/a.mp3",
                Location::Foreign("file://nas/music/a.mp3".into()),
            ),
            (
                "http://radio.example/stream",
                Location::Url("http://radio.example/stream".into()),
            ),
        ];
        for (raw, expected) in cases {
            assert_eq!(
                parse_location(raw, base).unwrap().location,
                expected,
                "{raw}"
            );
        }
        assert_eq!(parse_location("   ", base), None);
    }

    #[test]
    fn xspf_references_are_percent_decoded() {
        let parsed = parse_uri_reference("../Band/Sm%C3%A5%20ting.flac", Path::new(BASE)).unwrap();
        assert_eq!(local(&parsed), p("/home/tom/Musikk/Band/Små ting.flac"));
        assert_eq!(parsed.path_mode, PathMode::Relative);
    }

    #[test]
    fn file_uri_round_trip() {
        let path = p("/home/tom/Blå bær/100% #1?.mp3");
        let uri = to_file_uri(&path);
        assert_eq!(
            uri,
            "file:///home/tom/Bl%C3%A5%20b%C3%A6r/100%25%20%231%3F.mp3"
        );
        assert_eq!(parse_file_uri(&uri), Some(path));
    }

    #[test]
    fn relative_path_walks_up_and_down() {
        assert_eq!(
            relative_path(&p("/m/lists"), &p("/m/Band/a.mp3")),
            p("../Band/a.mp3")
        );
        assert_eq!(relative_path(&p("/m"), &p("/m/a.mp3")), p("a.mp3"));
        assert_eq!(
            relative_path(&p("/a/b/c"), &p("/x/y.mp3")),
            p("../../../x/y.mp3")
        );
    }

    #[test]
    fn render_uses_relative_form_only_within_one_mount() {
        let mounts = MountTable::from_mount_points([p("/"), p("/media/usb")]);
        let target = p("/home/tom/Musikk");
        let same = render_path(
            &p("/home/tom/Musikk/a b.mp3"),
            PathMode::Relative,
            &target,
            &mounts,
        );
        assert_eq!(
            same,
            Rendered {
                text: "a b.mp3".into(),
                hint: None
            }
        );
        let other = render_path(&p("/media/usb/a.mp3"), PathMode::Relative, &target, &mounts);
        assert_eq!(
            other,
            Rendered {
                text: "/media/usb/a.mp3".into(),
                hint: Some(RenderHint::RelativeImpossible)
            }
        );
        let absolute = render_path(
            &p("/home/tom/Musikk/a.mp3"),
            PathMode::Absolute,
            &target,
            &mounts,
        );
        assert_eq!(absolute.text, "/home/tom/Musikk/a.mp3");
    }

    #[test]
    fn render_flags_non_utf8_paths() {
        let path = PathBuf::from(OsString::from_vec(b"/m/caf\xe9.mp3".to_vec()));
        let rendered = render_path(
            &path,
            PathMode::Absolute,
            Path::new("/m"),
            &MountTable::single_root(),
        );
        assert_eq!(rendered.hint, Some(RenderHint::NotUtf8));
        assert_eq!(
            render_uri(
                &path,
                PathMode::Absolute,
                Path::new("/m"),
                &MountTable::single_root()
            )
            .text,
            "file:///m/caf%E9.mp3"
        );
    }

    #[test]
    fn mountinfo_parsing_unescapes_and_finds_deepest_mount() {
        let text = "\
22 1 8:2 / / rw,relatime shared:1 - ext4 /dev/sda2 rw
40 22 8:17 / /media/tom/My\\040Disk rw,nosuid shared:2 - vfat /dev/sdb1 rw
41 22 0:5 / /home rw shared:3 - btrfs /dev/sda3 rw
";
        let mounts = MountTable::parse_mountinfo(text);
        assert_eq!(
            mounts.mount_point_of(Path::new("/media/tom/My Disk/a.mp3")),
            Path::new("/media/tom/My Disk")
        );
        assert_eq!(
            mounts.mount_point_of(Path::new("/home/tom/a.mp3")),
            Path::new("/home")
        );
        assert_eq!(mounts.mount_point_of(Path::new("/usr/a")), Path::new("/"));
        assert!(!mounts.same_mount(Path::new("/home/tom"), Path::new("/media/tom/My Disk/x")));
    }
}
