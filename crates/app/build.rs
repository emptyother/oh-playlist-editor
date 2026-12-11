// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

use cxx_qt_build::{CxxQtBuilder, QmlModule};

/// QML module URI. Must match the URI used in `cpp/main.cpp` and
/// `cxx_qt_import_qml_module()` in the top-level CMakeLists.txt.
const QML_URI: &str = "io.github.emptyother.oh_playlist_editor";

fn main() {
    CxxQtBuilder::new_qml_module(QmlModule::new(QML_URI).qml_files([
        "qml/Main.qml",
        "qml/PlaylistTable.qml",
        "qml/FindMissingDialog.qml",
        "qml/GeneralSettingsPage.qml",
    ]))
    .qt_module("Quick")
    .files(["src/document.rs"])
    .build();
}
