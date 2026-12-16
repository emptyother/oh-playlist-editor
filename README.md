<!--
SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
SPDX-License-Identifier: GPL-3.0-or-later
-->

# Plaister

A KDE desktop app for editing music playlist files **in place**.

Most Linux music players import playlists into their own database. Plaister
edits the actual `.m3u`/`.m3u8` files (and opens PLS and XSPF too), so the
playlists you keep next to your music stay the source of truth. This also
holds for servers that read them from disk, such as Navidrome.

![Plaister showing a playlist with one missing track](docs/images/main-window.png)

Features:

- Read and write M3U/M3U8 with relative or absolute paths, per entry. Paths
  are recomputed on "Save As" to another folder.
- Drag and drop tracks and folders from Dolphin, reorder, sort, filter, and
  undo/redo everything.
- Shows missing files, and offers "Locate…", smart relinking of moved
  folders and "Find missing" by file name or tags.
- Reads tags (artist, title, album, track, duration) but never modifies your
  audio files.

**Status:** version 0.2.0. Opening, editing (add by drag and drop, remove,
move, sort, filter, undo/redo), saving, finding and relinking missing files
and the preferences work. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Building

Plaister targets Kubuntu 26.04. In short:

```bash
sudo apt install $(grep -v '^#' packaging/ubuntu-build-deps.txt)
rustup default stable
cmake -B build -G Ninja && cmake --build build
./build/bin/oh-playlist-editor
```

See [docs/BUILDING.md](docs/BUILDING.md) for details, tests and the AppImage.

## License

GPL-3.0-or-later. The project follows the [REUSE](https://reuse.software/)
specification; license texts are in [LICENSES/](LICENSES/).
