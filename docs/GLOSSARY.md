<!--
SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
SPDX-License-Identifier: GPL-3.0-or-later
-->

# Glossary

**Playlist**
: A file that lists tracks: M3U/M3U8, PLS or XSPF. Plaister edits the file
  itself instead of importing it into a library database.

**Entry**
: One item in a playlist. It is usually a track, and it carries a
  *location*, a *path mode*, optional metadata and any *attached lines*.

**Location**
: Where an entry points. *Local* is an absolute path on this machine. *URL*
  is a non-file URL such as a stream, kept untouched. *Foreign* is a path
  that can't be resolved here, such as `C:\Music\a.mp3` from Windows.

**Resolved path / rendered path**
: Entries are stored as *resolved* absolute paths. The *rendered* path is the
  text written to the file. It is computed only when saving, relative to the
  folder of the file being written.

**Path mode**
: Per entry: *relative* (to the playlist file's folder) or *absolute*. New
  entries get the global default (relative).

**Lexical normalisation**
: Cleaning a path (`.`, `..`, duplicate slashes) without asking the file
  system. Unlike `canonicalize`, it does not resolve symlinks, so relative
  paths stay the way the user sees the folders.

**Mount point**
: The root of a mounted file system. A relative path is considered
  impossible when the playlist and the track are on different mount points.

**NFC / NFD**
: Two Unicode forms of the same text. "å" can be stored as one character
  (NFC, usual on Linux) or as "a" plus a combining ring (NFD, typical of
  macOS). File names that look identical can differ byte for byte.

**Extended M3U**
: M3U with the `#EXTM3U` header and `#EXTINF` lines. Plaister always writes
  extended M3U.

**`#EXTINF`**
: `#EXTINF:<seconds>,<Artist> - <Title>`: duration and display title for the
  entry that follows it. Many players show it. Navidrome ignores it.

**Directive**
: A line starting with `#EXT` (or `#PLAYLIST:` etc.). Unknown directives are
  preserved.

**Header lines / attached lines**
: Comment and unknown-directive lines before the first entry are *header
  lines* and stay at the top. Lines between entries are *attached* to the
  entry that follows them, and move or disappear together with it.

**Encoding detection**
: When reading `.m3u`: valid UTF-8 is taken as UTF-8, and anything else as
  Windows-1252 (a superset of Latin-1). `.m3u8` is always UTF-8.

**Atomic save**
: Writing to a temporary file in the same folder and renaming it over the
  original. A crash never leaves a half-written playlist.

**Missing track**
: A local entry whose file does not exist or is not a readable file.
  Validation runs on open, on save and on F5.

**Locate**
: Picking the new location of one missing track by hand.

**Smart relink**
: After a Locate, Plaister works out which folder prefix changed (old prefix
  → new prefix) by comparing the old and new paths from the end. It then
  offers to apply the same change to other missing tracks with that prefix.

**Find missing**
: Searching a *music root* folder for missing tracks. It tries the file name
  first, then the name without extension, then tags (artist + title, with
  the duration within ±3 s). Candidates are always confirmed by the user when
  there is more than one.

**Music root**
: The top folder of the music library. It is used by Find missing and for
  the warning about entries outside the library (which Navidrome would drop).

**Command / undo history**
: Every edit is a command that can be applied and reverted. The history
  keeps a *clean index*, the position at the last save. The document is
  modified exactly when the current position differs from it.

**Document**
: The QObject that represents the open playlist to QML (file name, modified
  flag, counts, open/save/undo).

**C++ shim**
: The small amount of C++ in `crates/app/cpp/`. It is only there where a KDE
  API exists only for C++.

**QML module**
: `io.github.emptyother.oh_playlist_editor`: the QML files and Rust QObjects,
  compiled into the binary.

**StatefulApp**
: Kirigami Addons' framework for actions with configurable shortcuts, a
  command bar, a shortcut editor and an About page.

**AppDir / AppImage**
: The AppDir is the folder tree that the AppImage is made from. The AppImage
  is a single executable file containing the app and the libraries it needs.

**App ID**
: `io.github.emptyother.oh_playlist_editor`. It names the `.desktop` file,
  the metainfo and the icon, and is the Wayland app id.

**Synced playlist (Navidrome)**
: A playlist that Navidrome imported from a file in the library. Navidrome
  re-imports it when the file changes, and it is read-only inside Navidrome.
