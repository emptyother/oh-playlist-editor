# Project: KDE playlist editor (working name: "Plaister")

## Goal

A native KDE desktop app for editing music playlist files **in place**. Most
Linux music players import playlists into their own database; this app edits the
actual files. Primary formats are M3U/M3U8 with **relative paths**. Personal
tool first, but keep it clean enough to publish later.

## Tech stack

- Rust (stable, edition 2021 or newer) for all logic.
- UI: Kirigami (KDE Frameworks 6) + QML, bridged to Rust with CXX-Qt. CXX-Qt's
  API has changed between releases: pin a version and check its current
  docs/examples before writing bridge code. Follow KDE's Rust + Kirigami
  guidance.
- Kirigami Addons for standard pieces (About page, settings pages) where useful.
- `lofty` crate for reading audio metadata (MP3, FLAC, Ogg Vorbis, Opus,
  M4A/AAC).
- Write the playlist parsers/writers ourselves (formats are simple); `quick-xml`
  for XSPF is fine.
- Check which system dev packages are installed (Qt 6, KF6/Kirigami, CMake if
  needed) and tell me what's missing with exact package names. Do not run sudo
  yourself.

## Architecture

- Cargo workspace:
  - `core` crate: playlist model, parsers/writers, path logic, metadata reading,
    relink/search logic, undo/redo (command pattern). No Qt dependency.
  - `app` crate: CXX-Qt bridge + QML/Kirigami UI. Keep it thin; all logic lives
    in `core`.
- Internally store each entry as a resolved absolute path + metadata + a
  per-entry path mode (relative/absolute). Paths are rendered only on save.
- Expose the playlist to QML as a QAbstractListModel/TableModel via CXX-Qt.
- Undo/redo for every edit, implemented in `core`.

## Formats

- Read and write: M3U, M3U8 (plain and extended `#EXTM3U` / `#EXTINF`).
- Open and "Save As": PLS and XSPF as well. Default save format is M3U8.
- Reading must accept: relative paths, absolute paths, `file://` URIs
  (percent-encoded), and Windows-style paths with backslashes.
- Writing rules:
  - UTF-8 without BOM, LF line endings, forward slashes only.
  - `.m3u`: detect encoding on read (UTF-8, fall back to Latin-1/CP1252); write
    UTF-8 by default (configurable).
  - Write `#EXTINF:<seconds>,<Artist> - <Title>` for every entry.
  - Preserve unknown `#EXT…` directives and comments where feasible.
- Save atomically (QSaveFile). Never touch audio files.

## Paths

- Global setting: default path mode for new entries and saving (Relative, the
  default, or Absolute).
- Relative paths are relative to the playlist file's directory. **On "Save As"
  to a different directory, recompute all relative paths.**
- Context menu on one or more selected tracks: "Make path relative" / "Make path
  absolute".
- If a relative path is impossible (e.g. other drive/mount with no common root),
  keep it absolute and show a hint.

## Track validation and relinking

- Mark missing files clearly (icon + color) and show the missing count in the
  status bar.
- Re-validate on open, on save, and on demand (F5).
- Context menu "Locate file…" opens a file dialog to pick the new location.
- Smart relink: after one track is relocated, offer to apply the same directory
  change (old prefix to new prefix) to all other missing tracks that share the
  prefix.
- "Find missing…": search a chosen music root folder for missing tracks by
  filename, then fall back to matching tags (artist + title + duration ± a few
  seconds). Show candidates for me to confirm; never relink silently when there
  are multiple matches.

## Metadata

- Drag-and-drop files and folders from Dolphin (folders are added recursively,
  sorted sensibly by path/track number). Read tags with TagLib: artist, title,
  album, track number, duration.
- Context menu on selected tracks: "Refresh metadata from file".
- The app only _reads_ audio tags. Editing audio file tags is out of scope.

## UI

- Main window with a table: #, status, artist, title, album, duration, path
  (columns can be shown/hidden; state remembered).
- Multi-select, drag to reorder, Delete key removes, sort by column, find/filter
  bar.
- Total track count and total duration in the status bar; modified indicator in
  the title bar; prompt to save on close.
- Standard KDE actions: New, Open, Open Recent, Save, Save As, Undo/Redo,
  Preferences, keyboard shortcuts.
- Open file from command line argument; ship a .desktop file registering the app
  for audio/x-mpegurl, audio/mpegurl, audio/x-scpls, application/xspf+xml.
- All user-facing strings through KI18n (English source strings).

## Out of scope

Audio playback, audio tag editing, streaming/IPTV features, online services.

## Testing

- `cargo test` unit tests in `core` for every parser/writer including
  round-trips, path conversion (relative/absolute, Save As to another directory,
  `file://` URIs, backslashes, non-ASCII names like æøå, spaces), encoding
  detection.
- Fixtures folder with sample playlists and a few tiny generated audio files.
- `cargo clippy -- -D warnings` and `cargo fmt` must pass.

## How to work

1. First, propose the architecture, folder layout and a milestone plan. **Wait
   for my approval before writing code.**
2. Create a CLAUDE.md in the repo with build/test commands and conventions. Also
   create a docs/GLOSSARY.md for key terms and concepts.
3. Suggested milestones:
   - M1: core library + M3U/M3U8 read/write + path logic + tests
   - M2: main window, table, drag-and-drop, metadata, undo/redo, save
   - M3: validation, Locate, smart relink, Find missing
   - M4: PLS/XSPF, preferences, .desktop/MIME, polish
4. Commit at the end of each milestone with a clear message. Keep the build
   warning-free.
5. Make the final application a AppImage for easy distribution, with a automated
   build using github actions and release workflow.
6. Create a README.md with a basic description of the project. Create a docs/
   folder for build instructions and additional documentation.

## License

GPL-3.0-or-later. Use SPDX headers in all source files and follow REUSE
(LICENSES/ folder). Only use dependencies with GPL-compatible licenses.
