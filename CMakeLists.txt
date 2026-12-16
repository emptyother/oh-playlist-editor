# SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
# SPDX-License-Identifier: GPL-3.0-or-later

cmake_minimum_required(VERSION 3.24)

# Single source of truth for the version: [workspace.package] in Cargo.toml.
file(STRINGS "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml" _ohpe_version_line
     REGEX "^version = \"[0-9]+\\.[0-9]+\\.[0-9]+\"" LIMIT_COUNT 1)
string(REGEX REPLACE "^version = \"([0-9.]+)\"" "\\1" OHPE_VERSION "${_ohpe_version_line}")

project(oh-playlist-editor VERSION ${OHPE_VERSION} LANGUAGES CXX)

set(QT_MIN_VERSION "6.8.0")
set(KF_MIN_VERSION "6.12.0")
set(KIRIGAMI_ADDONS_MIN_VERSION "1.11.0")

find_package(ECM ${KF_MIN_VERSION} REQUIRED NO_MODULE)
set(CMAKE_MODULE_PATH ${ECM_MODULE_PATH})

include(KDEInstallDirs)
include(KDECMakeSettings)
include(KDECompilerSettings NO_POLICY_SCOPE)
include(ECMFindQmlModule)
include(FeatureSummary)

find_package(Qt6 ${QT_MIN_VERSION} REQUIRED COMPONENTS Core DBus Gui Qml Quick QuickControls2 Widgets)
# Config: KirigamiAddonsStatefulApp links KF6::ConfigGui but its CMake
# config does not find it itself.
# KIO and Service: "Show in Folder" and "Open With" in the row menu.
find_package(KF6 ${KF_MIN_VERSION} REQUIRED COMPONENTS Config CoreAddons I18n KIO QQC2DesktopStyle Service)
find_package(KF6KirigamiAddons ${KIRIGAMI_ADDONS_MIN_VERSION} REQUIRED)

# QML modules only needed at runtime: fail early with a clear message.
ecm_find_qmlmodule(org.kde.kirigami REQUIRED)
ecm_find_qmlmodule(org.kde.coreaddons REQUIRED)
ecm_find_qmlmodule(org.kde.kirigamiaddons.statefulapp REQUIRED)
ecm_find_qmlmodule(org.kde.kirigamiaddons.formcard REQUIRED)
ecm_find_qmlmodule(QtQuick.Dialogs REQUIRED)
ecm_find_qmlmodule(QtCore REQUIRED)

# CXX-Qt's CMake integration (wraps Corrosion). Keep GIT_TAG on the same
# version as the cxx-qt crates in Cargo.toml.
include(FetchContent)
FetchContent_Declare(
    CxxQt
    GIT_REPOSITORY https://github.com/KDAB/cxx-qt-cmake.git
    GIT_TAG 0.10.0
    GIT_SHALLOW TRUE
)
FetchContent_MakeAvailable(CxxQt)

# Builds the Rust workspace member `oh_playlist_editor_app` (a staticlib) with
# Cargo; --locked keeps CMake builds on the versions in Cargo.lock.
cxx_qt_import_crate(
    MANIFEST_PATH Cargo.toml
    CRATES oh_playlist_editor_app
    LOCKED
    QT_MODULES Qt::Core Qt::Gui Qt::Qml Qt::Quick Qt::QuickControls2
)
cxx_qt_import_qml_module(oh_playlist_editor_qml
    URI "io.github.emptyother.oh_playlist_editor"
    SOURCE_CRATE oh_playlist_editor_app
)

add_executable(oh-playlist-editor
    crates/app/cpp/main.cpp
    crates/app/cpp/app.cpp
    crates/app/cpp/app.h
)
target_compile_definitions(oh-playlist-editor PRIVATE OHPE_VERSION="${PROJECT_VERSION}")
target_link_libraries(oh-playlist-editor PRIVATE
    oh_playlist_editor_qml
    Qt::Widgets
    Qt::DBus
    Qt::Quick
    Qt::Qml
    KF6::ConfigGui
    KF6::CoreAddons
    KF6::I18n
    KF6::I18nQml
    KF6::KIOGui
    KF6::Service
    KirigamiAddonsStatefulApp
    KirigamiApp
)

install(TARGETS oh-playlist-editor ${KDE_INSTALL_TARGETS_DEFAULT_ARGS})
install(PROGRAMS data/io.github.emptyother.oh_playlist_editor.desktop DESTINATION ${KDE_INSTALL_APPDIR})
install(FILES data/io.github.emptyother.oh_playlist_editor.metainfo.xml DESTINATION ${KDE_INSTALL_METAINFODIR})
install(FILES data/io.github.emptyother.oh_playlist_editor.svg DESTINATION ${KDE_INSTALL_FULL_ICONDIR}/hicolor/scalable/apps)

feature_summary(WHAT ALL INCLUDE_QUIET_PACKAGES FATAL_ON_MISSING_REQUIRED_PACKAGES)
