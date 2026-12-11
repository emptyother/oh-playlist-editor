// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `Document` QObject: the open playlist as seen from QML.
//!
//! In this first milestone it only carries the state the window title needs.
//! It grows into the façade over the core playlist model (open, save, undo,
//! status counts) in later milestones.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        /// The currently open playlist.
        #[qobject]
        #[qml_element]
        #[qproperty(QString, file_name)]
        #[qproperty(bool, modified)]
        type Document = super::DocumentRust;
    }
}

use cxx_qt_lib::QString;

/// Rust-side state of the [`qobject::Document`] QObject.
///
/// `file_name` is empty for a new, never saved playlist; QML shows a
/// translated "Untitled" in that case, so no user-facing text lives here.
#[derive(Default)]
pub struct DocumentRust {
    file_name: QString,
    modified: bool,
}
