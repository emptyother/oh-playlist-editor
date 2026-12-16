<!--
SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
SPDX-License-Identifier: GPL-3.0-or-later
-->

# Architecture

## Overview

```
QML / Kirigami (UI)            crates/app/qml: windows, table, dialogs, settings
        ▲ properties, signals, invokables
app (Rust + CXX-Qt 0.10)       crates/app/src: Document (a QAbstractListModel with
                               open/save/edit/undo/selection), background workers
C++ shim                       crates/app/cpp: main.cpp (KAboutData, KLocalizedContext),
                               App : AbstractKirigamiApplication (actions, shortcuts)
        ▲ plain Rust API
oh_playlist_editor_core        crates/core: model · formats · paths · metadata ·
(no Qt)                        history · validate · relink · search · view ·
                               listdiff · scan · io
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
  their configurable shortcuts, plus the KIO and KService calls behind "Show
  in Folder" and "Open With". It contains no logic.
- **Build:** CMake on top, following KDE's pattern for Rust apps. It finds
  KF6/Qt, imports the Rust staticlib through cxx-qt-cmake (Corrosion), links
  the executable and installs the `.desktop` file, metainfo and icon via ECM.
  The `cxx-kde-frameworks` crate is deliberately not used: it is only
  available as a git dependency, and its own docs say it is subject to change.

## Core model

`crates/core` has no Qt dependency; everything in it is tested with plain
`cargo test`. Modules:

- `model`: `Playlist` (optional name, preserved header/trailer lines, entries)
  and `Entry`: a stable `EntryId`, a `Location`, a `PathMode`, `EntryInfo`
  (what the playlist file says: `#EXTINF` duration and text, XSPF fields),
  optional `TrackMeta` (what the tags say) and preserved lines/elements.
  `Location` is one of:
  - `Local(PathBuf)`: absolute and lexically normalised.
  - `Url(String)`: e.g. streams, kept untouched and never "missing".
  - `Foreign(String)`: e.g. `C:\Music\x.mp3`, which can't be resolved on
    Linux, is shown as missing and can be relinked.
- `paths`: parsing path lines, `file://` URIs and XSPF URI references;
  lexical normalisation; relative paths; rendering for a target folder; the
  mount table from `/proc/self/mountinfo`.
- `encoding`: BOM/UTF-8/Windows-1252 detection and encoding.
- `formats`: one reader and writer per format, all pure functions from bytes
  to `Playlist` and back. Paths are rendered only when writing, relative to
  the target file's folder, which is why "Save As" to another folder
  recomputes relative paths. Writing returns hints (relative path impossible,
  non-UTF-8 path, encoding fallback) for the UI to show.
- `metadata`: tag reading with lofty (read-only, no cover art).
- `history`: commands `Insert`, `Remove`, `Reorder`, `Replace` (entries
  before/after, used for path mode, relink and refresh metadata) and
  `Rename`. A bulk operation such as smart relink is one `Replace` command
  covering every changed entry, so it is undone in one step. The history
  keeps the "saved" position, so the modified flag is simply
  `current != saved`, also after undo.
- `document`: `Document` ties together the playlist, its path, format,
  source encoding and history. Every edit is a method on it, and each
  returns a `Change` (inserted/removed/updated indices) for the UI model.
- `io`: atomic save (temporary file in the same folder, fsync, rename, fsync
  of the folder, original permissions kept, symlinks written through).
- `validate`: per-entry status (ok, missing, not a file, unreadable, remote,
  unresolvable). Files are only opened for reading. `StatusCache` (M3)
  remembers the status per entry and location, so an entry counts as
  unchecked again when it is relinked or an undo moves it back; it does no
  I/O itself, so the app can check files on a worker thread.
- `relink` (M3): `PrefixChange` finds the folder change between a missing
  entry's old location and the file the user located, by comparing path
  components from the end (case and Unicode normalisation ignored, Windows
  paths included). `smart_relink` applies it to other missing entries whose
  new file exists.
- `search` (M3): "Find missing" over the audio files below a folder: same
  file name, else same name without extension, else same artist and title
  in the tags with the duration within ±3 s. Tags are read only if some
  entry is still unmatched. Candidates are ranked by how many folder names
  they share with the old path.
- `view` (M2): what the table shows per entry (`RowView`: artist, title,
  album, duration, the path as it will be written), the text filter, sorting
  (stable, natural order, empty values last) and "move up/down".
- `listdiff` (M2): turns "the rows were A, now B" into removals, moves and
  insertions for the Qt model, with the fewest moves (rows on a longest
  increasing subsequence stay). Many moves (sorting) become a reset.
- `scan` (M2): expands dropped files and folders into audio files: folders
  recursively, files by disc and track number, then name; subfolders by
  name; hidden files skipped; symlink loops visited once.

Tests: unit tests next to the code; integration tests in
`crates/core/tests/` use the playlists and tagged audio files in
`fixtures/` (generated by `fixtures/generate.sh`) and proptest for path
round trips.

## App and window (M2, M3)

- **`Document` QObject** (`crates/app/src/document.rs`): one object is both
  the list model of the table and the window's view of the open playlist
  (properties for the title bar and status bar, invokables for every
  action). Undo kinds, sort columns and failures are `qenum`s; QML turns
  them into text.
- **Row sync:** the model keeps its own copy of the shown rows. After every
  change it computes the new rows from core and replays the difference with
  `listdiff`, so `beginRemoveRows`/`beginMoveRows`/`beginInsertRows` are
  always announced before the rows change. Views keep their scroll position,
  and moved rows stay selected.
- **Selection** is kept in `Document`, per entry, not in a QML
  `ItemSelectionModel`: it follows rows through moves, sorting and filtering,
  a range selection is a single change notification, and actions (remove,
  move, refresh) work on it directly. Rows the filter hides leave the
  selection, so actions never touch rows you cannot see.
- **Background work:** reading tags after opening, scanning dropped folders
  and "Refresh metadata" run on threads and hand results to the Qt thread
  (`cxx_qt::Threading`). Opening another playlist increases a generation
  counter, so stale results are dropped and the tag reader stops early.
  Tags attached after opening are not an edit: they only fill in titles and
  durations the file did not have.
- **Actions:** the C++ shim registers the QActions (KDE standard actions plus
  Add Files/Folder, Remove, Move Up/Down, Refresh Metadata). QML connects
  their `triggered` signals to `Document` and binds their `enabled` state and
  Undo/Redo texts, which also keeps the command bar (Ctrl+Alt+I) right.
- **File status** (M3): after every change, entries whose status is not
  known are checked on a worker thread and the rows updated; on F5 ("Check
  Files Again") and after saving, all files are checked again while the old
  statuses stay shown. Missing rows have an error icon and red text, the
  status bar shows the count as a toggle that shows only missing rows, and
  the status column also warns about files outside the music folder or on
  another drive than the playlist.
- **Relinking** (M3): "Locate File…" (also double-click or Return on a
  missing row) asks for the file. If other missing entries share the
  changed folder and exist in the new one, a prompt offers to relink them
  too; either way it is one undo step. "Find Missing Files…" asks for the
  music folder (remembered), searches on a worker thread (with a Stop
  button) and shows the candidates in `FindMissingDialog.qml`, where
  entries with one candidate are ticked and entries with several need a
  choice. Relinked entries get their tags read again; tags are attached
  only while the entry still points at the file they came from.
- **Table** (`crates/app/qml/PlaylistTable.qml`): a ListView with a custom
  header (click to sort, drag to resize, right-click to show/hide columns),
  keyboard and mouse selection, dragging rows to move them and dropping
  files from Dolphin. Column layout and recent files are kept in
  `~/.local/state/oh-playlist-editor.ini` as JSON text.
- **Show in Folder and Open With** (row menu): when the menu opens,
  `Document` asks core's `validate::file_actions` what exists now. If the
  file exists, it is selected in the file manager (`KIO::highlightInFileManager`,
  i.e. `FileManager1.ShowItems`). If only its folder exists, the folder is
  opened (`FileManager1.ShowFolders`). If neither exists, the entry is
  disabled, and so it is for URLs and Windows paths. "Open With" lists the
  applications registered for the file's MIME type (`KApplicationTrader`) and
  starts one with `KIO::ApplicationLauncherJob`; it is disabled unless the
  file is readable. The calls are in `App` (C++ shim), which has no Rust
  bindings to them.
- **Preferences** (M4): a Kirigami Addons `ConfigurationView` (the Settings
  window, opened by "Configure Plaister…") with a General page
  (`GeneralSettingsPage.qml`: path mode of added tracks, keeping the `.m3u`
  encoding, the music folder) and the keyboard shortcuts. They are kept in
  `~/.config/oh-playlist-editor.ini` and bound to `Document` properties, so
  changes apply at once. Shortcuts stay in KConfig's
  `~/.config/oh-playlist-editorrc`, which Kirigami Addons manages.

## Decisions

Made while refining the original specification (December 2026):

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
| Table (M2 spike) | A ListView-based table instead of Kirigami Addons' `ListTableView`: that one lays out every row up front (about 12 000 items for 2000 tracks) and has no keyboard selection, drag-to-reorder or file drops. |
| Quit | Kirigami Addons' built-in Quit calls `QCoreApplication::exit()`, which skips the window's close handling and the "Save changes?" prompt. The app replaces it with a Quit action that closes the window. |
| Adding files | Dropped or added files go before the drop position (at the end while a filter is active) and become the selection. Dropping a single playlist file opens it instead. |
| Relinking and path mode | A relinked entry keeps its path mode, like every other edit: an absolute entry stays absolute. "Make Path Relative" on the selection changes that, as its own undo step. |
| Music folder | Chosen in "Find Missing Files…" or in the settings, and kept with the preferences (moved over from the state file where M3 kept it). Until one is chosen, there is no Navidrome warning. |
| File dialogs in the AppImage (M4) | Qt's XDG desktop portal platform theme is bundled and selected by an AppRun hook when a D-Bus session bus is there, so the dialogs are the desktop's own. Without a portal Qt falls back to its own dialogs. |
| MIME types (M4) | `audio/x-mpegurl`, `application/vnd.apple.mpegurl`, `audio/x-scpls` and `application/xspf+xml`, so file managers offer Plaister for all four formats. |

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
- **M1 – Core** *(done)*:
  - Model, path logic, M3U/M3U8 (encoding detection, attached comments,
    `#EXTINF` fallback, `#PLAYLIST:`), PLS and XSPF.
  - Tag reading (lofty), undo history, atomic save, validation.
  - Tests for every reader and writer (round trips), path conversion
    (relative/absolute, Save As to another folder, `file://`, backslashes,
    æøå, spaces, NFD) and encoding detection, plus fixtures.
- **M2 – Main window** *(done)*:
  - Starts with a spike of the table (Kirigami Addons `tableview` or a
    ListView-based table): ListView-based, see Decisions.
  - Model bridge; New/Open/Open Recent/Save/Save As (all four formats in the
    dialogs, moved here from M4); opening files from the command line; drag
    and drop from Dolphin; a playlist name field (`#PLAYLIST:`).
  - Delete, reorder, sort, filter, and showing/hiding columns.
  - Status bar, modified indicator and save prompt on close.
  - Undo/redo, actions and shortcuts, metadata read in the background.
- **M3 – Validation and relinking** *(done)*:
  - Missing-file status (icon and colour), F5 and the missing count.
  - Locate…, smart relink and Find missing (file name → name without
    extension → tags ±3 s) with a dialog to confirm candidates.
  - Make relative/absolute, the mount-point hint and the Navidrome warning.
- **M4 – Polish and release** *(done; the release tag is pushed separately)*:
  - Native KDE file dialogs in the AppImage (bundle the XDG desktop portal
    platform theme).
  - Preferences page (path mode, encoding, music root).
  - MIME types in the `.desktop` file (including
    `application/vnd.apple.mpegurl`).
  - Release notes in the metainfo, and the first tagged release.
