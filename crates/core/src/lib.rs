// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! Core library of Plaister (oh-playlist-editor).
//!
//! Everything that is not user interface lives here: the playlist model,
//! format parsers and writers, path logic, metadata reading, validation and
//! the undo/redo history. This crate has no Qt dependency, so all of it can
//! be tested with plain `cargo test`.
//!
//! User-facing text never originates here: functions return typed values
//! (enums, error types) and the UI layer turns them into strings.
//!
//! The usual entry point is [`document::Document`]: open a file, edit it
//! through methods that record undo history, and save it.

#![forbid(unsafe_code)]

pub mod document;
pub mod encoding;
pub mod error;
pub mod formats;
pub mod history;
pub mod io;
pub mod listdiff;
pub mod metadata;
pub mod model;
pub mod paths;
pub mod relink;
pub mod scan;
pub mod search;
pub mod validate;
pub mod view;

pub use error::{Error, Result};
