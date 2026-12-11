// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! Core library of Plaister (oh-playlist-editor).
//!
//! Everything that is not user interface lives here: the playlist model,
//! format parsers and writers, path logic, metadata reading, relinking,
//! searching and the undo/redo history. This crate has no Qt dependency, so
//! all of it can be tested with plain `cargo test`.
//!
//! User-facing text never originates here: functions return typed values
//! (enums, error types) and the UI layer turns them into translated strings.

#![forbid(unsafe_code)]
