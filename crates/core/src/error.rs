// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! Error type of the core library.
//!
//! The `Display` texts are for logs and developers. The UI matches on the
//! variants and shows its own (translatable) text.

use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Reading or writing a file failed.
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// An XSPF file is not well-formed XML.
    #[error("{path}: invalid XSPF: {message}")]
    InvalidXspf { path: PathBuf, message: String },
    /// Tags could not be read from an audio file.
    #[error("{path}: cannot read tags: {message}")]
    Metadata { path: PathBuf, message: String },
    /// "Save" on a document that has never been saved; use "Save As".
    #[error("the playlist has no file yet")]
    Untitled,
}

impl Error {
    pub(crate) fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Error::Io {
            path: path.into(),
            source,
        }
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
