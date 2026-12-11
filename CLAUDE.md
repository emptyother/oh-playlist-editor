<!--
SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
SPDX-License-Identifier: GPL-3.0-or-later
-->

# CLAUDE.md

Plaister (project name: oh-playlist-editor) is a KDE desktop app that edits
music playlist files (M3U/M3U8, PLS, XSPF) in place. Rust + CXX-Qt + Kirigami.

- Specification: `Prompt.md`. Design, decisions and milestones:
  `docs/ARCHITECTURE.md`. Terms: `docs/GLOSSARY.md`. Build details:
  `docs/BUILDING.md`.
- Target platform: Kubuntu 26.04 only (Qt 6.10, KF6 6.24, Kirigami Addons 1.11).

## Commands

```bash
cmake -B build -G Ninja -DCMAKE_BUILD_TYPE=Debug   # configure (once)
cmake --build build                                 # build app (runs cargo)
./build/bin/oh-playlist-editor                      # run
cargo test --workspace --locked                     # all Rust tests
cargo test -p oh_playlist_editor_core               # core tests only (no Qt needed)
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all                                     # format (CI runs --check)
reuse lint                                          # licensing headers
cargo deny check                                    # dependency licenses/advisories
packaging/appimage/build-appimage.sh                # AppImage into build-appimage/
packaging/appimage/smoke-test.sh build-appimage/*.AppImage  # start it headless
```

All of the above must pass before a milestone commit: zero warnings (Rust,
C++, QML), clippy clean, fmt clean, `reuse lint` clean.

## Layout

- `crates/core` (`oh_playlist_editor_core`): all logic. No Qt, `#![forbid(unsafe_code)]`.
- `crates/app` (`oh_playlist_editor_app`, staticlib): CXX-Qt QObjects in
  `src/`, QML in `qml/`, thin C++ shim in `cpp/` (only `main.cpp` and the
  `AbstractKirigamiApplication` subclass). Keep it thin.
- `CMakeLists.txt`: builds the shim, links the Rust staticlib through
  cxx-qt-cmake (Corrosion), installs data files.
- `fixtures/`: test playlists and tagged audio files for core's integration
  tests; regenerate audio with `fixtures/generate.sh` (ffmpeg).
- `data/`: `.desktop`, AppStream metainfo, icon. `packaging/`: build
  dependency list and AppImage script. `.github/workflows/`: CI and release.

## Conventions

- Every source file starts with SPDX headers: copyright text
  `2026 Tom André "emptyother" Vibeto` and license `GPL-3.0-or-later`
  (`CC0-1.0` for data/config files); copy them from an existing file.
  Files that cannot carry a header are listed in `REUSE.toml`.
- Dependencies must be GPL-3.0-compatible; `deny.toml` holds the allow-list.
- The UI is English only, and no translations are shipped. Still wrap every
  user-facing QML string in `i18n()`/`i18nc()` with a context. `main.cpp`
  pins the language to en_US.
- No user-facing text in Rust: core returns enums and error types, and QML/app
  turns them into strings.
- CXX-Qt is pinned to 0.10 (crates in `Cargo.toml`, `GIT_TAG` in
  `CMakeLists.txt`). Read the CXX-Qt book for that version before writing
  bridge code; the API changes between minor releases. Bridge blocks use
  `#[auto_cxx_name]` (snake_case in Rust, camelCase in C++/QML).
- Workspace package names use underscores: cxx-qt-build exports by
  `CARGO_PKG_NAME`, and CMake/Corrosion target names must match it.
- Paths are normalised lexically, never with `fs::canonicalize` (it resolves
  symlinks and breaks relative paths).
- Every edit to a playlist goes through the undo history in core.
- Never write to audio files; open them read-only.
- Commit at the end of each milestone, with a message that names the
  milestone. Code, comments, commit messages and docs are in English.
