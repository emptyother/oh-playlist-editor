#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Builds Plaister as an AppImage with linuxdeploy and linuxdeploy-plugin-qt.
# Meant for Ubuntu 26.04 (the CI container or a Kubuntu 26.04 desktop) with
# the packages from packaging/ubuntu-build-deps.txt installed.
#
# Usage: packaging/appimage/build-appimage.sh [BUILD_DIR]   (default: build-appimage)
#
# Environment:
#   CMAKE_ARGS           extra arguments for the CMake configure step
#   LINUXDEPLOY_VERSION  linuxdeploy release tag to download
#   PLUGIN_QT_VERSION    linuxdeploy-plugin-qt release tag to download

set -euo pipefail

ROOT_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
BUILD_DIR=$(realpath -m "${1:-$ROOT_DIR/build-appimage}")
APPDIR="$BUILD_DIR/AppDir"
TOOLS_DIR="$BUILD_DIR/tools"
APP_ID=io.github.emptyother.oh_playlist_editor

# Pinned tool releases (their "continuous" builds change under our feet).
LINUXDEPLOY_VERSION=${LINUXDEPLOY_VERSION:-1-alpha-20251107-1}
PLUGIN_QT_VERSION=${PLUGIN_QT_VERSION:-1-alpha-20250213-1}

VERSION=$(sed -n 's/^version = "\([0-9][0-9.]*\)"$/\1/p' "$ROOT_DIR/Cargo.toml" | head -n1)
QT_PLUGINS=$(qtpaths6 --query QT_INSTALL_PLUGINS)

echo "==> Building Plaister $VERSION in $BUILD_DIR"
# shellcheck disable=SC2086 # CMAKE_ARGS is a list of arguments on purpose
cmake -S "$ROOT_DIR" -B "$BUILD_DIR/cmake" -G Ninja \
    -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX=/usr ${CMAKE_ARGS:-}
cmake --build "$BUILD_DIR/cmake"
rm -rf "$APPDIR"
DESTDIR="$APPDIR" cmake --install "$BUILD_DIR/cmake"

echo "==> Adding plugins that are loaded by name at runtime"
# Qt and Kirigami load these by name, so neither linuxdeploy nor
# qmlimportscanner can discover them.
copy_plugin() { # $1: path relative to the Qt plugin directory
    install -D -m 0644 "$QT_PLUGINS/$1" "$APPDIR/usr/plugins/$1"
}
copy_plugin kf6/kirigami/platform/org.kde.desktop.so    # Kirigami desktop integration
copy_plugin kiconthemes6/iconengines/KIconEnginePlugin.so # KDE icon engine (recolouring)
copy_plugin styles/breeze6.so                           # Breeze QStyle behind org.kde.desktop
# Native Wayland: without a shell integration the wayland platform plugin
# fails to load and Qt silently falls back to XWayland.
copy_plugin wayland-shell-integration/libxdg-shell.so
copy_plugin wayland-decoration-client/libbradient.so # used if the compositor has no server-side decorations
for plugin in "$QT_PLUGINS"/wayland-graphics-integration-client/*.so; do # EGL/dmabuf buffers
    copy_plugin "wayland-graphics-integration-client/$(basename "$plugin")"
done
# Native (KDE) file dialogs through the XDG desktop portal: the host's
# Plasma platform theme can't be bundled without KIO's widgets and most of KDE.
copy_plugin platformthemes/libqxdgdesktopportal.so
mkdir -p "$APPDIR/apprun-hooks"
cat >"$APPDIR/apprun-hooks/oh-playlist-editor-hook.sh" <<'HOOK'
# Use the portal platform theme (bundled) instead of KDE's (not bundled), so
# file dialogs are the desktop's own. A theme the user chose is kept, and
# without a session bus there is no portal to ask, so nothing is changed.
if [ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ] || [ -S "${XDG_RUNTIME_DIR:-/nonexistent}/bus" ]; then
    case "${QT_QPA_PLATFORMTHEME:-}" in
        "" | kde | KDE)
            # main.cpp puts the old value back once Qt has read it, so
            # applications started from Plaister ("Open With") get theirs.
            export PLAISTER_HOST_PLATFORMTHEME="${QT_QPA_PLATFORMTHEME:-}"
            export QT_QPA_PLATFORMTHEME=xdgdesktopportal
            ;;
    esac
fi
HOOK

echo "==> Fetching linuxdeploy $LINUXDEPLOY_VERSION and plugin-qt $PLUGIN_QT_VERSION"
mkdir -p "$TOOLS_DIR"
fetch_tool() { # $1: GitHub repo, $2: release tag, $3: asset name
    local target="$TOOLS_DIR/$3"
    if [[ ! -x "$target" ]]; then
        curl -fsSL --retry 3 -o "$target.part" "https://github.com/$1/releases/download/$2/$3"
        chmod +x "$target.part"
        mv "$target.part" "$target"
    fi
}
fetch_tool linuxdeploy/linuxdeploy "$LINUXDEPLOY_VERSION" linuxdeploy-x86_64.AppImage
fetch_tool linuxdeploy/linuxdeploy-plugin-qt "$PLUGIN_QT_VERSION" linuxdeploy-plugin-qt-x86_64.AppImage

echo "==> Bundling"
export APPIMAGE_EXTRACT_AND_RUN=1 # containers have no FUSE
QMAKE=$(command -v qmake6)
export QMAKE
# qmlimportscanner reads these QML files to find the QML modules to bundle.
export QML_SOURCES_PATHS="$ROOT_DIR/crates/app/qml:$ROOT_DIR/packaging/appimage/qml"
# offscreen: lets smoke-test.sh (and CI) start the AppImage without a display.
export EXTRA_PLATFORM_PLUGINS="libqwayland.so;libqoffscreen.so"
export EXTRA_QT_MODULES="svg"
export LINUXDEPLOY_OUTPUT_VERSION="$VERSION"
export PATH="$TOOLS_DIR:$PATH" # linuxdeploy looks up its plugins on PATH

# Pull in the libraries needed by the plugins copied by hand above.
deps_only_args=()
for dir in "$APPDIR"/usr/plugins/*/; do
    deps_only_args+=(--deploy-deps-only "$dir")
done

cd "$BUILD_DIR"
rm -f ./*.AppImage
linuxdeploy-x86_64.AppImage \
    --appdir "$APPDIR" \
    --executable "$APPDIR/usr/bin/oh-playlist-editor" \
    --desktop-file "$APPDIR/usr/share/applications/$APP_ID.desktop" \
    --icon-file "$APPDIR/usr/share/icons/hicolor/scalable/apps/$APP_ID.svg" \
    "${deps_only_args[@]}" \
    --plugin qt \
    --output appimage

echo "==> Done:"
ls -l "$BUILD_DIR"/*.AppImage
