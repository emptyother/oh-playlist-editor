// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! Qt/Kirigami front-end of Plaister.
//!
//! This crate only adapts [`oh_playlist_editor_core`] to Qt: it defines the
//! QObjects that QML talks to (via CXX-Qt) and ships the QML files as a QML
//! module. Logic belongs in the core crate.

pub mod document;
