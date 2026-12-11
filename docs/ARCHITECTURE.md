<!--
SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
SPDX-License-Identifier: GPL-3.0-or-later
-->

# Architecture

## Overview

```
QML / Kirigami (UI)            crates/app/qml: windows, table, dialogs, settings
        ▲ properties, signals, invokables
app (Rust + CXX-Qt 0.10)       crates/app/src: PlaylistModel (QAbstractListModel),
                               Document (open/save/undo/status), background workers
C++ shim                       crates/app/cpp: main.cpp (KAboutData, KLocalizedContext),
                               App : AbstractKirigamiApplication (actions, shortcuts)
        ▲ plain Rust API
oh_playlist_editor_core        crates/core: model · formats · paths · metadata ·
(no Qt)                        history · validate · relink · search · io
```

- **Core** holds all logic and has no Qt dependency, so all of it is tested
  with `cargo test`. It never produces user-facing text. It returns enums and
  error types, and the UI turns them into (English) strings.
- **App** adapts core to Qt. The QObjects are defined in Rust with CXX-Qt and
  registered in the QML module `io.github.emptyother.oh_playlist_editor`
  (built by `crates/app/build.rs`). Slow work (reading tags, validation,
  searching) runs on background threads, which post results to the Qt thread.
- **C++ shim:** the few KDE Frameworks APIs without Rust bindings are used
  here, directly in C++. These are KAboutData, the KI18n QML context and
  Kirigami Addons' `AbstractKirigamiApplication`, which holds the actions and
  their configurable shortcuts. It contains no logic.
- **Build:** CMake on top, following KDE's pattern for Rust apps. It finds
  KF6/Qt, imports the Rust staticlib through cxx-qt-cmake (Corrosion), links
  the executable and installs the `.desktop` file, metainfo and icon via ECM.
  The `cxx-kde-frameworks` crate is deliberately not used: it is only
  available as a git dependency, and its own docs say it is subject to change.

## Core model (planned for M1)

- `Playlist`: header lines (everything before the first entry), entries,
  optional name (`#PLAYLIST:`), source format, source encoding and file path.
- `Entry`: stable id, `Location`, path mode (relative/absolute), the original
  `#EXTINF` (if any), metadata read from tags (if any) and the comment/unknown
  directive lines attached to it. Those lines move and are deleted together
  with the entry.
- `Location`:
  - `Local(PathBuf)`: absolute and lexically normalised.
  - `Url(String)`: e.g. streams, kept untouched and never "missing".
  - `Foreign(String)`: e.g. `C:\Music\x.mp3`, which can't be resolved on
    Linux, is shown as missing and can be relinked.
- Paths are rendered only when saving, relative to the target file's folder.
  This is why "Save As" to another folder recomputes relative paths.
- `history`: every edit is a command with apply/revert. Bulk operations (e.g.
  smart relink) are one compound command. The history keeps a "clean" index,
  so the modified flag is simply `current != clean`, also after undo.
- `io`: atomic save (temporary file in the same folder, fsync, rename,
  original permissions kept). Implemented in Rust so it is testable without Qt.

## Decisions

Made while refining `Prompt.md` (December 2026):

| Topic | Decision |
|---|---|
| Names | Project, repo, crates, binary, config: `oh-playlist-editor`. User-visible name: **Plaister**. App ID: `io.github.emptyother.oh_playlist_editor` (underscores: hyphens are discouraged in D-Bus/AppStream IDs). |
| Platform | Kubuntu 26.04 only. CI builds in an `ubuntu:26.04` container. |
| Language | English UI only, no translations shipped. Strings still go through `i18nc()`. If translations are ever added, a language override setting is required. |
| Save of PLS/XSPF | Ctrl+S writes back in the format the file was opened in. |
| Path mode | Each entry keeps the mode it had in the file. The global setting (default: relative) applies to new entries, and there is a command to make all entries relative or absolute. |
| Relative impossible | When playlist and track are on different mount points (from `/proc/self/mountinfo`). The entry stays absolute and a hint is shown. |
| Column sort | Reorders the playlist (undoable). The filter is view-only, and drag-reorder is disabled while a filter is active. |
| `#EXTINF` text | Tags overwrite it only on "Refresh metadata" and for newly added files, so open + save does not rewrite every line. |
| `.m3u` encoding | Setting: UTF-8 (default) or "keep original". If the text can't be represented in the original encoding: warn and save as UTF-8. |
| Documents | One playlist per window. |
| C++ | Allowed only as the thin shim described above. |
| Metadata fields | Artist, title, album, track number, duration, plus disc number, album artist and year. The extra fields are for display and sorting only and are never written to M3U. |
| Scale | Playlists up to ~2000 entries, a library of ~3700 tracks, no network drives. No tag cache is needed. |

## Compatibility target: Navidrome (and Symfonium through it)

Checked in Navidrome's source (`core/playlists/parse_m3u.go`, `import.go`,
December 2026):

- Only `.m3u`, `.m3u8` and `.nsp` are imported, not PLS or XSPF.
- `#EXTINF` and every other `#` line are ignored, except `#PLAYLIST:` (the
  playlist name) and `#EXTALBUMARTURL:` (the playlist image). Navidrome takes
  metadata from its own library scan.
- Relative paths are resolved against the playlist file's folder. Absolute
  paths are used as they are, so they break if Navidrome sees the music under
  another path, as in Docker. `file://` URIs are decoded. Backslashes are not
  converted.
- Matching tolerates NFC/NFD and ASCII case differences. The file must lie
  inside a Navidrome library and have an audio extension. Unmatched entries
  are dropped with a log line.
- The file must be UTF-8 (there is no encoding detection).
- Playlists imported by the scanner are "synced": they are re-imported when
  the file changes, and are read-only in Navidrome and its clients.

Consequences for Plaister:

- Relative paths are the default.
- M3U8 is always written as UTF-8.
- There is a "Playlist name" field, written as `#PLAYLIST:`.
- `#EXTALBUMARTURL` is preserved.
- An entry outside the configured music root gets a warning.

## Milestones

Each milestone ends with a commit, and the build must be warning-free.

- **M0 – Skeleton** *(done)*:
  - Cargo workspace and CMake.
  - CXX-Qt bridge and C++ shim: a Kirigami window with About page, command
    bar and shortcut editor.
  - CI: fmt, clippy, tests, REUSE, cargo-deny, desktop/AppStream validation
    and the AppImage.
  - Release workflow and documentation.
- **M1 – Core**:
  - Model, path logic, M3U/M3U8 (encoding detection, attached comments,
    `#EXTINF` fallback, `#PLAYLIST:`), PLS and XSPF.
  - Tag reading (lofty), undo history, atomic save, validation.
  - Tests for every reader and writer (round trips), path conversion
    (relative/absolute, Save As to another folder, `file://`, backslashes,
    æøå, spaces, NFD) and encoding detection, plus fixtures.
- **M2 – Main window**:
  - Starts with a spike of the table (Kirigami Addons `tableview` or a
    ListView-based table).
  - Model bridge; New/Open/Open Recent/Save/Save As; opening files from the
    command line; drag and drop from Dolphin.
  - Delete, reorder, sort, filter, and showing/hiding columns.
  - Status bar, modified indicator and save prompt on close.
  - Undo/redo, actions and shortcuts, metadata read in the background.
- **M3 – Validation and relinking**:
  - Missing-file status (icon and colour), F5 and the missing count.
  - Locate…, smart relink and Find missing (file name → name without
    extension → tags ±3 s) with a dialog to confirm candidates.
  - Make relative/absolute, the mount-point hint and the Navidrome warning.
- **M4 – Polish and release**:
  - PLS/XSPF in the file dialogs.
  - Preferences page (path mode, encoding, music root).
  - MIME types in the `.desktop` file (including
    `application/vnd.apple.mpegurl`).
  - Release notes in the metainfo, and the first tagged release.
