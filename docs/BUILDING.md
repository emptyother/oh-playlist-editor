<!--
SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
SPDX-License-Identifier: GPL-3.0-or-later
-->

# Building Plaister

Plaister targets **Kubuntu 26.04** (Qt 6.10, KDE Frameworks 6.24, Kirigami
Addons 1.11). Other distributions with the same or newer versions should
work, but nobody tests them.

## Dependencies

All system packages are listed in `packaging/ubuntu-build-deps.txt`, which is
also what CI installs:

```bash
sudo apt install $(grep -v '^#' packaging/ubuntu-build-deps.txt)
rustup default stable
```

Rust comes from `rustup`, so local builds and CI use the same stable
toolchain, including `clippy` and `rustfmt`.

The first CMake configure downloads
[cxx-qt-cmake](https://github.com/KDAB/cxx-qt-cmake) and
[Corrosion](https://github.com/corrosion-rs/corrosion) with `FetchContent`,
and Cargo downloads crates, so it needs network access.

## Build and run

```bash
cmake -B build -G Ninja -DCMAKE_BUILD_TYPE=Debug
cmake --build build
./build/bin/oh-playlist-editor
```

CMake drives the whole build. It runs Cargo for the Rust workspace through
cxx-qt-cmake/Corrosion, compiles the small C++ shim in `crates/app/cpp/`, and
links everything into `build/bin/oh-playlist-editor`. The QML files are
compiled into the binary as a Qt resource, so there is nothing to install for
a development run.

To install system-wide (e.g. to test the `.desktop` file and icon):

```bash
cmake -B build -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX=/usr/local
cmake --build build && sudo cmake --install build
```

## Checks

These are the checks CI runs. They must all pass, with no warnings:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
reuse lint
cargo deny check   # needs: cargo install --locked cargo-deny
desktop-file-validate data/*.desktop
appstreamcli validate --no-net data/*.metainfo.xml
```

`cargo test -p oh_playlist_editor_core` runs only the core tests, which need
no Qt at all.

## AppImage

```bash
packaging/appimage/build-appimage.sh                       # output in build-appimage/
packaging/appimage/smoke-test.sh build-appimage/*.AppImage # starts it without a display
```

The script builds a Release configuration and installs it into an AppDir. It
then downloads pinned releases of
[linuxdeploy](https://github.com/linuxdeploy/linuxdeploy) and
[linuxdeploy-plugin-qt](https://github.com/linuxdeploy/linuxdeploy-plugin-qt)
and bundles Qt, KDE Frameworks and the QML modules. A few plugins are loaded
by name at runtime, so no dependency scan can find them. The script copies
those itself:

- the Kirigami desktop platform plugin
- the KDE icon engine
- the Breeze style
- the Wayland shell integration (`xdg-shell`). Without it Qt silently falls
  back to XWayland.
- the XDG desktop portal platform theme (`libqxdgdesktopportal.so`, from
  `qt6-xdgdesktopportal-platformtheme`). An AppRun hook selects it when a
  D-Bus session bus is there and the user chose no other theme, so file
  dialogs come from the desktop's portal (KDE's own dialogs on Plasma).
  Without a bus there is no portal, and the theme would only print errors.
  The host's Plasma platform theme can't be bundled without KIO's widget
  libraries and much of KDE. `main.cpp` puts the old `QT_QPA_PLATFORMTHEME`
  back once Qt has read it, so applications started with "Open With" do not
  inherit the portal theme.

KIO (`KIOGui`) and KService are linked for "Show in Folder" and "Open
With", so linuxdeploy bundles them like any other library. The file manager
is started through its D-Bus interface (`org.freedesktop.FileManager1`),
which runs it with the session's environment, not the AppImage's.

`packaging/appimage/qml/ExtraImports.qml` lists QML modules that are only
loaded by name, so they get bundled too.

The AppImage also contains Qt's `offscreen` platform plugin. That lets
`smoke-test.sh` start it without a display and check that it keeps running
and prints no errors. The test gives it a bare environment (no session bus,
display or desktop variables), so a local run checks the same as CI, which
runs this test on every build.

The AppImage is built on Ubuntu 26.04, so it needs a distribution with the
same or a newer glibc.

## Continuous integration and releases

- `.github/workflows/ci.yml` runs on every push to `main` and on every pull
  request. It runs the checks above inside an `ubuntu:26.04` container and
  uploads the AppImage as a workflow artifact.
- `.github/workflows/release.yml` runs when a tag `v<version>` is pushed. The
  tag must match the version in `Cargo.toml`. The workflow reuses the CI build
  and publishes the AppImage as a GitHub release. Tags with a suffix (such as
  `v0.2.0-rc1`) become pre-releases.

To release:

1. Bump `version` in `[workspace.package]` in `Cargo.toml`. CMake reads it
   from there. Add a `<release>` entry to `data/*.metainfo.xml`.
2. Commit, then `git tag v0.2.0 && git push origin v0.2.0`.

## Troubleshooting

- **`warning: ... Neither mold, lld, nor gold linkers were found`** during
  the Cargo build: install `lld`. cxx-qt-build wants a linker other than GNU
  ld.bfd, and Ubuntu 26.04 no longer ships gold.
- **`ERROR: Missing qml module: QtQuick.Controls.Windows`** (also `macOS`,
  `iOS`, `FluentWinUI3`, `io.github.emptyother.oh_playlist_editor`) in the
  AppImage log: harmless, and the build continues. Those are styles for other
  platforms, and our own module is compiled into the binary as a resource.
- **`qt.qpa.services: Failed to register with host portal ... App info not
  found`** when running on Wayland: harmless. Qt registers the app ID with
  the XDG desktop portal, and this fails while
  `io.github.emptyother.oh_playlist_editor.desktop` is not installed on the
  system (a development build, or an AppImage that is not integrated into
  the desktop).
- **`fatal: no such branch: 'main'` / `No such remote 'origin'`** during CMake
  configure: harmless. ECM's `KDECMakeSettings` asks git for the upstream
  remote to look up KDE translations. The messages disappear once the branch
  tracks a remote.
