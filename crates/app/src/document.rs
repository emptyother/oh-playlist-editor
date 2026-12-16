// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `Document` QObject: the open playlist as seen from QML.
//!
//! It is a list model with one row per shown entry, plus properties and
//! invokables for the window (file name, modified flag, counts, open, save,
//! edits, undo, selection). All playlist logic lives in
//! `oh_playlist_editor_core`; this file adapts it to Qt:
//!
//! - It keeps its own copy of the shown rows. After every change it asks
//!   core for the new rows and replays the difference with the model
//!   notifications Qt requires (`listdiff`), so views keep their scroll
//!   position and selections follow moved rows.
//! - The selection is kept here, per entry, so it follows rows through
//!   moves, sorting and filtering, and a range selection is one change
//!   notification instead of one per row.
//! - Tags are read, files checked and missing files searched for on worker
//!   threads, which hand their results back to the Qt thread.
//! - No user-facing text: failures and edit kinds are enums (`qenum`) that
//!   QML turns into text.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QList, QModelIndex, QString, QUrl, QVariant,
};
use oh_playlist_editor_core::document::{Document as CoreDocument, NewEntry, SaveOptions};
use oh_playlist_editor_core::formats::{self, Format, M3uEncoding, WriteHint};
use oh_playlist_editor_core::history::EditKind;
use oh_playlist_editor_core::listdiff::{self, Plan, RowOp};
use oh_playlist_editor_core::metadata::read_track_meta;
use oh_playlist_editor_core::model::{Entry, EntryId, Location, PathMode, TrackMeta};
use oh_playlist_editor_core::paths::{self, MountTable, RenderHint};
use oh_playlist_editor_core::relink::{self, PrefixChange};
use oh_playlist_editor_core::scan::{self, ScannedFile};
use oh_playlist_editor_core::search::{self, Found, MatchKind, Wanted};
use oh_playlist_editor_core::validate::{self, EntryStatus, FileActions, Reveal, StatusCache};
use oh_playlist_editor_core::view::{self, Filter, RowView, SortColumn, ViewContext};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qurl.h");
        type QUrl = cxx_qt_lib::QUrl;
        include!("cxx-qt-lib/qlist.h");
        type QList_i32 = cxx_qt_lib::QList<i32>;
        type QList_QUrl = cxx_qt_lib::QList<cxx_qt_lib::QUrl>;
        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;

        include!(<QtCore/QAbstractListModel>);
        type QAbstractListModel;
    }

    /// The kind of edit that undo or redo would affect.
    #[qenum(Document)]
    enum Edit {
        AddTracks,
        RemoveTracks,
        MoveTracks,
        SortTracks,
        RelinkTracks,
        ChangePathMode,
        RefreshMetadata,
        RenamePlaylist,
    }

    /// Columns the playlist can be sorted by.
    #[qenum(Document)]
    enum Column {
        StatusColumn,
        ArtistColumn,
        TitleColumn,
        AlbumColumn,
        DurationColumn,
        PathColumn,
    }

    /// What failed, for `operationFailed`.
    #[qenum(Document)]
    enum Failure {
        OpenFailed,
        SaveFailed,
        /// The folder to search in does not exist.
        SearchFailed,
    }

    /// The state of a row's file (the `status` role).
    #[qenum(Document)]
    enum FileStatus {
        /// Not checked yet.
        Unchecked,
        Found,
        Missing,
        NotAFile,
        Unreadable,
        /// A URL, which is not checked.
        Remote,
        /// A path that cannot exist here (e.g. `C:\...`).
        Unresolvable,
    }

    /// How "Find missing" found a candidate.
    #[qenum(Document)]
    enum MatchKind {
        SameFileName,
        SameNameOtherFormat,
        SameTags,
    }

    #[auto_cxx_name]
    extern "RustQt" {
        /// The open playlist, as a list model of its (shown) entries.
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        /// File URL of the playlist; empty while untitled.
        #[qproperty(QUrl, file_url, READ, NOTIFY)]
        /// File name for the window title; empty while untitled.
        #[qproperty(QString, file_name, READ, NOTIFY)]
        #[qproperty(bool, modified, READ, NOTIFY)]
        /// `#PLAYLIST:` / XSPF title; empty if none.
        #[qproperty(QString, playlist_name, READ, NOTIFY)]
        /// Entries in the playlist (not only the shown ones).
        #[qproperty(i32, track_count, READ, NOTIFY)]
        /// Sum of the known durations, in seconds.
        #[qproperty(i32, total_seconds, READ, NOTIFY)]
        /// Entries whose duration is not known.
        #[qproperty(i32, unknown_durations, READ, NOTIFY)]
        /// `Edit` value of the next undo, or -1.
        #[qproperty(i32, undo_kind, READ, NOTIFY)]
        #[qproperty(i32, undo_count, READ, NOTIFY)]
        /// `Edit` value of the next redo, or -1.
        #[qproperty(i32, redo_kind, READ, NOTIFY)]
        #[qproperty(i32, redo_count, READ, NOTIFY)]
        /// Text filter; only matching rows are shown.
        #[qproperty(QString, filter_text, READ, WRITE = set_filter_text, NOTIFY)]
        /// Whether a filter hides rows (moving rows is disabled then).
        #[qproperty(bool, filtered, READ, NOTIFY)]
        /// Whether tags are being read or files added in the background.
        #[qproperty(bool, busy, READ, NOTIFY)]
        /// Number of selected (shown) rows.
        #[qproperty(i32, selection_count, READ, NOTIFY)]
        /// Entries whose file is missing (or unusable).
        #[qproperty(i32, missing_count, READ, NOTIFY)]
        /// Show only rows whose file is missing.
        #[qproperty(bool, missing_only, READ, WRITE = set_missing_only, NOTIFY)]
        /// The music folder (Navidrome's library); files outside it get a
        /// warning. Empty: no warning.
        #[qproperty(QUrl, music_folder, READ, WRITE = set_music_folder, NOTIFY)]
        /// Whether "Find missing" is running.
        #[qproperty(bool, searching, READ, NOTIFY)]
        /// Preference: path mode of added tracks (relative by default).
        #[qproperty(bool, relative_paths, READ, WRITE, NOTIFY)]
        /// Preference: save `.m3u` files in the encoding they were read in
        /// (Windows-1252) instead of UTF-8.
        #[qproperty(bool, keep_encoding, READ, WRITE, NOTIFY)]
        type Document = super::DocumentRust;

        /// Opening or saving failed (`failure` is a `Failure` value).
        /// `detail` is the system's error message.
        #[qsignal]
        fn operation_failed(self: Pin<&mut Document>, failure: i32, path: QString, detail: QString);

        /// The playlist was saved. Counts of entries written differently than
        /// asked (absolute because relative was impossible, or with a path
        /// that is not valid UTF-8), and whether the original encoding could
        /// not be kept.
        #[qsignal]
        fn saved(
            self: Pin<&mut Document>,
            relative_impossible: i32,
            not_utf8: i32,
            encoding_fallback: bool,
        );

        /// Files added by `addUrls` are now rows `first..=last` and selected
        /// (-1 if none of them is shown).
        #[qsignal]
        fn rows_added(self: Pin<&mut Document>, first: i32, last: i32);

        /// After `locate`: `count` other missing entries were under `from`
        /// and exist under `to`. Answer with `finishLocate`.
        #[qsignal]
        fn relink_offered(self: Pin<&mut Document>, count: i32, from: QString, to: QString);

        /// "Find missing" is done. `results` is a JSON array with one object
        /// per entry that has candidates: `title`, `artist`, `old` (the
        /// missing path) and `candidates` (objects with `path`, `shown`
        /// (relative to the folder) and `kind` (a `MatchKind` value)), best
        /// first. `searched` is the number of missing entries searched for.
        #[qsignal]
        fn search_finished(self: Pin<&mut Document>, results: QString, searched: i32);

        #[qinvokable]
        fn new_document(self: Pin<&mut Document>);
        #[qinvokable]
        fn open(self: Pin<&mut Document>, url: &QUrl) -> bool;
        #[qinvokable]
        fn save(self: Pin<&mut Document>) -> bool;
        /// Saves under a new name; the format follows the extension (M3U8
        /// if it has none).
        #[qinvokable]
        fn save_as(self: Pin<&mut Document>, url: &QUrl) -> bool;
        #[qinvokable]
        fn is_playlist_url(self: &Document, url: &QUrl) -> bool;

        #[qinvokable]
        fn undo(self: Pin<&mut Document>);
        #[qinvokable]
        fn redo(self: Pin<&mut Document>);

        /// Selects only this row.
        #[qinvokable]
        fn select_only(self: Pin<&mut Document>, row: i32);
        #[qinvokable]
        fn toggle_selected(self: Pin<&mut Document>, row: i32);
        /// Selects rows `from..=to` (either order), keeping other selected
        /// rows if `keep` is set.
        #[qinvokable]
        fn select_range(self: Pin<&mut Document>, from: i32, to: i32, keep: bool);
        #[qinvokable]
        fn select_all(self: Pin<&mut Document>);
        #[qinvokable]
        fn clear_selection(self: Pin<&mut Document>);
        #[qinvokable]
        fn is_selected(self: &Document, row: i32) -> bool;
        /// Whether the file of `row` is missing (or unusable).
        #[qinvokable]
        fn is_missing(self: &Document, row: i32) -> bool;
        /// "Show in Folder" for `row`, checked now: the file (or folder) to
        /// select, or just the folder if the file is gone (see
        /// `revealSelects`). Empty if there is nothing to show.
        #[qinvokable]
        fn reveal_url(self: &Document, row: i32) -> QUrl;
        /// Whether `revealUrl(row)` is an item to select in its folder,
        /// rather than the folder to open.
        #[qinvokable]
        fn reveal_selects(self: &Document, row: i32) -> bool;
        /// "Open With" for `row`, checked now: the file, or empty if it is
        /// not a readable file.
        #[qinvokable]
        fn open_with_url(self: &Document, row: i32) -> QUrl;

        /// Adds audio files and folders (recursively) before `row`, or at
        /// the end if `row` is -1 or a filter is active. Runs in the
        /// background; `rowsAdded` follows.
        #[qinvokable]
        fn add_urls(self: Pin<&mut Document>, urls: &QList_QUrl, row: i32);
        #[qinvokable]
        fn remove_selected(self: Pin<&mut Document>);
        /// Moves the selected rows as a block to before `row` (or the end).
        #[qinvokable]
        fn move_selected(self: Pin<&mut Document>, row: i32);
        /// Moves each selected row one step up or down.
        #[qinvokable]
        fn shift_selected(self: Pin<&mut Document>, up: bool);
        /// Sorts the playlist itself (an undoable edit) by a `Column`.
        #[qinvokable]
        fn sort_by_column(self: Pin<&mut Document>, column: i32, descending: bool);
        /// Re-reads the tags of the selected rows' files and replaces their
        /// titles and durations. Runs in the background.
        #[qinvokable]
        fn refresh_selected_metadata(self: Pin<&mut Document>);
        #[qinvokable]
        fn rename(self: Pin<&mut Document>, name: &QString);
        /// Makes the selected entries' paths relative (or absolute).
        #[qinvokable]
        fn set_selected_path_mode(self: Pin<&mut Document>, relative: bool);

        /// Checks every file again (F5).
        #[qinvokable]
        fn check_files(self: Pin<&mut Document>);
        /// A folder to start looking for the file of `row` in: the nearest
        /// folder of its old path that still exists.
        #[qinvokable]
        fn locate_folder(self: &Document, row: i32) -> QUrl;
        /// Points `row` at the file `url`. If other missing entries lie under
        /// the same old folder and exist under the new one, `relinkOffered`
        /// is emitted first and nothing changes until `finishLocate`.
        #[qinvokable]
        fn locate(self: Pin<&mut Document>, row: i32, url: &QUrl);
        /// Completes `locate`, relinking the other entries too if asked. One
        /// undo step either way.
        #[qinvokable]
        fn finish_locate(self: Pin<&mut Document>, also_others: bool);
        /// Searches `folder` for the missing entries in the background;
        /// `searchFinished` follows.
        #[qinvokable]
        fn find_missing(self: Pin<&mut Document>, folder: &QUrl);
        #[qinvokable]
        fn cancel_search(self: Pin<&mut Document>);
        /// Relinks entries found by the last search: `choices[i]` is the
        /// chosen candidate of result `i`, or -1 to leave it. Entries that
        /// changed since the search are left alone.
        #[qinvokable]
        fn relink_found(self: Pin<&mut Document>, choices: &QList_i32);

        /// Setter of the `filterText` property.
        fn set_filter_text(self: Pin<&mut Document>, text: QString);
        /// Setter of the `missingOnly` property.
        fn set_missing_only(self: Pin<&mut Document>, missing_only: bool);
        /// Setter of the `musicFolder` property.
        fn set_music_folder(self: Pin<&mut Document>, folder: QUrl);
    }

    // QAbstractItemModel API used by the model.
    unsafe extern "RustQt" {
        #[inherit]
        #[cxx_name = "beginInsertRows"]
        fn begin_insert_rows(self: Pin<&mut Document>, parent: &QModelIndex, first: i32, last: i32);
        #[inherit]
        #[cxx_name = "endInsertRows"]
        fn end_insert_rows(self: Pin<&mut Document>);
        #[inherit]
        #[cxx_name = "beginRemoveRows"]
        fn begin_remove_rows(self: Pin<&mut Document>, parent: &QModelIndex, first: i32, last: i32);
        #[inherit]
        #[cxx_name = "endRemoveRows"]
        fn end_remove_rows(self: Pin<&mut Document>);
        #[inherit]
        #[cxx_name = "beginMoveRows"]
        fn begin_move_rows(
            self: Pin<&mut Document>,
            source_parent: &QModelIndex,
            source_first: i32,
            source_last: i32,
            destination_parent: &QModelIndex,
            destination_child: i32,
        ) -> bool;
        #[inherit]
        #[cxx_name = "endMoveRows"]
        fn end_move_rows(self: Pin<&mut Document>);
        #[inherit]
        #[cxx_name = "beginResetModel"]
        fn begin_reset_model(self: Pin<&mut Document>);
        #[inherit]
        #[cxx_name = "endResetModel"]
        fn end_reset_model(self: Pin<&mut Document>);
        #[inherit]
        fn index(self: &Document, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;
        #[inherit]
        #[qsignal]
        #[cxx_name = "dataChanged"]
        fn data_changed(
            self: Pin<&mut Document>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );

        #[cxx_override]
        fn data(self: &Document, index: &QModelIndex, role: i32) -> QVariant;
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &Document) -> QHash_i32_QByteArray;
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &Document, parent: &QModelIndex) -> i32;
    }

    impl cxx_qt::Threading for Document {}
}

use qobject::{Column, Edit, Failure, FileStatus};

/// Sets a read-only property's field and emits its change signal if the
/// value differs. (CXX-Qt generates setters only for writable properties.)
macro_rules! update {
    ($object:ident, $field:ident, $signal:ident, $value:expr) => {{
        let value = $value;
        if $object.$field != value {
            $object.as_mut().rust_mut().$field = value;
            $object.as_mut().$signal();
        }
    }};
}

/// Above this many moved rows (e.g. after sorting), the model is reset
/// instead of announcing each move.
const MAX_MOVES: usize = 200;

/// How often worker threads hand tags to the Qt thread while reading.
const TAG_BATCH_INTERVAL: Duration = Duration::from_millis(250);

// Model roles (Qt::UserRole + n). The names are what QML delegates use.
const ROLE_NUMBER: i32 = 0x100;
const ROLE_ARTIST: i32 = 0x101;
const ROLE_TITLE: i32 = 0x102;
const ROLE_ALBUM: i32 = 0x103;
const ROLE_DURATION: i32 = 0x104;
const ROLE_PATH: i32 = 0x105;
const ROLE_SELECTED: i32 = 0x106;
const ROLE_STATUS: i32 = 0x107;
const ROLE_OUTSIDE_LIBRARY: i32 = 0x108;
const ROLE_RELATIVE_IMPOSSIBLE: i32 = 0x109;

/// A shown row, converted to Qt types once.
#[derive(Clone, PartialEq)]
struct Row {
    id: EntryId,
    number: i32,
    artist: QString,
    title: QString,
    album: QString,
    /// Seconds, or -1 if unknown.
    duration: i32,
    path: QString,
    selected: bool,
    /// `FileStatus` value.
    status: i32,
    outside_library: bool,
    relative_impossible: bool,
}

impl Row {
    fn new(row: &RowView, selected: bool) -> Self {
        Row {
            id: row.id,
            number: to_i32(row.number),
            artist: QString::from(row.artist.as_str()),
            title: QString::from(row.title.as_str()),
            album: QString::from(row.album.as_str()),
            duration: row.duration.map_or(-1, seconds),
            path: QString::from(row.path.as_str()),
            selected,
            status: status_value(row.status),
            outside_library: row.outside_library,
            relative_impossible: row.relative_impossible,
        }
    }
}

/// A `locate` waiting for `finishLocate`.
struct PendingLocate {
    id: EntryId,
    /// The entry's location when `locate` was called.
    location: Location,
    path: PathBuf,
    others: Vec<(EntryId, PathBuf)>,
}

/// The last "Find missing" result, for `relinkFound`.
struct LastSearch {
    found: Vec<Found>,
}

/// Rust-side state of the [`qobject::Document`] QObject.
pub struct DocumentRust {
    document: CoreDocument,
    mounts: MountTable,
    filter: Filter,
    /// The rows the model currently shows.
    rows: Vec<Row>,
    /// Selected entries. Kept by entry, so the selection follows rows that
    /// move, and rows come back selected when an undo restores them.
    selected: HashSet<EntryId>,
    /// Increases when another playlist is opened, so results of background
    /// work for the previous one are dropped. Shared with worker threads so
    /// they can stop early.
    generation: Arc<AtomicU64>,
    /// Background jobs running.
    jobs: usize,
    /// File status per entry, filled by worker threads.
    status: StatusCache,
    /// Whether a status check runs, and whether all files should be
    /// checked again when it is done.
    checking: bool,
    check_all_pending: bool,
    music_root: Option<PathBuf>,
    pending_locate: Option<PendingLocate>,
    last_search: Option<LastSearch>,
    /// Set to stop the running search.
    search_cancelled: Option<Arc<AtomicBool>>,

    file_url: QUrl,
    file_name: QString,
    modified: bool,
    playlist_name: QString,
    track_count: i32,
    total_seconds: i32,
    unknown_durations: i32,
    undo_kind: i32,
    undo_count: i32,
    redo_kind: i32,
    redo_count: i32,
    filter_text: QString,
    filtered: bool,
    busy: bool,
    selection_count: i32,
    missing_count: i32,
    missing_only: bool,
    music_folder: QUrl,
    searching: bool,
    relative_paths: bool,
    keep_encoding: bool,
}

impl Default for DocumentRust {
    fn default() -> Self {
        Self {
            document: CoreDocument::new(),
            mounts: MountTable::from_system(),
            filter: Filter::default(),
            rows: Vec::new(),
            selected: HashSet::new(),
            generation: Arc::new(AtomicU64::new(0)),
            jobs: 0,
            status: StatusCache::default(),
            checking: false,
            check_all_pending: false,
            music_root: None,
            pending_locate: None,
            last_search: None,
            search_cancelled: None,
            file_url: QUrl::default(),
            file_name: QString::default(),
            modified: false,
            playlist_name: QString::default(),
            track_count: 0,
            total_seconds: 0,
            unknown_durations: 0,
            undo_kind: -1,
            undo_count: 0,
            redo_kind: -1,
            redo_count: 0,
            filter_text: QString::default(),
            filtered: false,
            busy: false,
            selection_count: 0,
            missing_count: 0,
            missing_only: false,
            music_folder: QUrl::default(),
            searching: false,
            relative_paths: true,
            keep_encoding: false,
        }
    }
}

// ---- Files ----

impl qobject::Document {
    fn new_document(self: Pin<&mut Self>) {
        self.replace_document(CoreDocument::new());
    }

    fn open(mut self: Pin<&mut Self>, url: &QUrl) -> bool {
        let Some(path) = local_path(url) else {
            self.operation_failed(
                Failure::OpenFailed.repr,
                url.to_qstring(),
                QString::default(),
            );
            return false;
        };
        match CoreDocument::open(&path) {
            Ok(document) => {
                self.as_mut().replace_document(document);
                self.read_missing_tags();
                true
            }
            Err(error) => {
                let detail = QString::from(error.to_string().as_str());
                self.operation_failed(Failure::OpenFailed.repr, path_qstring(&path), detail);
                false
            }
        }
    }

    fn save(self: Pin<&mut Self>) -> bool {
        match self.document.path().map(Path::to_path_buf) {
            Some(path) => {
                let format = self.document.format();
                self.save_to(&path, format)
            }
            None => false,
        }
    }

    fn save_as(self: Pin<&mut Self>, url: &QUrl) -> bool {
        let Some(path) = local_path(url) else {
            self.operation_failed(
                Failure::SaveFailed.repr,
                url.to_qstring(),
                QString::default(),
            );
            return false;
        };
        let format = Format::from_path(&path).unwrap_or(Format::M3u8);
        self.save_to(&path, format)
    }

    fn is_playlist_url(&self, url: &QUrl) -> bool {
        local_path(url).is_some_and(|path| Format::from_path(&path).is_some())
    }
}

// ---- Edits ----

impl qobject::Document {
    fn undo(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().document.undo();
        self.sync();
    }

    fn redo(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().document.redo();
        self.sync();
    }

    fn add_urls(mut self: Pin<&mut Self>, urls: &QList<QUrl>, row: i32) {
        let inputs: Vec<PathBuf> = urls.iter().filter_map(local_path).collect();
        if inputs.is_empty() {
            return;
        }
        let len = self.document.playlist().len();
        let index = match usize::try_from(row) {
            Ok(row) if !self.filtered => row.min(len),
            _ => len,
        };
        let generation = self.generation.load(Ordering::SeqCst);
        let qt_thread = self.qt_thread();
        self.as_mut().job_started();
        std::thread::spawn(move || {
            let found = scan::scan(&inputs, |path| read_track_meta(path).ok());
            let _ = qt_thread.queue(move |mut document| {
                document.as_mut().insert_scanned(generation, index, found);
                document.job_finished();
            });
        });
    }

    fn remove_selected(mut self: Pin<&mut Self>) {
        let ids = self.selected_ids();
        if self.as_mut().rust_mut().document.remove(&ids).is_some() {
            self.sync();
        }
    }

    fn move_selected(mut self: Pin<&mut Self>, row: i32) {
        if self.filtered {
            return;
        }
        let ids = self.selected_ids();
        let index = usize::try_from(row).unwrap_or(usize::MAX);
        if self
            .as_mut()
            .rust_mut()
            .document
            .move_to(&ids, index)
            .is_some()
        {
            self.sync();
        }
    }

    fn shift_selected(mut self: Pin<&mut Self>, up: bool) {
        if self.filtered {
            return;
        }
        let ids = self.selected_ids();
        let order = view::shifted_order(&self.document.playlist().order(), &ids, up);
        if self
            .as_mut()
            .rust_mut()
            .document
            .reorder(order, EditKind::Move)
            .is_some()
        {
            self.sync();
        }
    }

    fn sort_by_column(mut self: Pin<&mut Self>, column: i32, descending: bool) {
        let column = match (Column { repr: column }) {
            Column::StatusColumn => SortColumn::Status,
            Column::ArtistColumn => SortColumn::Artist,
            Column::TitleColumn => SortColumn::Title,
            Column::AlbumColumn => SortColumn::Album,
            Column::DurationColumn => SortColumn::Duration,
            Column::PathColumn => SortColumn::Path,
            _ => return,
        };
        let order = view::sorted_order(&self.all_rows(), column, descending);
        if self
            .as_mut()
            .rust_mut()
            .document
            .reorder(order, EditKind::Sort)
            .is_some()
        {
            self.sync();
        }
    }

    fn refresh_selected_metadata(mut self: Pin<&mut Self>) {
        let files: Vec<(EntryId, PathBuf)> = self
            .selected_ids()
            .into_iter()
            .filter_map(|id| {
                let entry = self.document.playlist().entry(id)?;
                Some((id, entry.location.local_path()?.to_path_buf()))
            })
            .collect();
        if files.is_empty() {
            return;
        }
        let generation = self.generation.load(Ordering::SeqCst);
        let qt_thread = self.qt_thread();
        self.as_mut().job_started();
        std::thread::spawn(move || {
            let tags: Vec<(EntryId, TrackMeta)> = files
                .into_iter()
                .filter_map(|(id, path)| Some((id, read_track_meta(&path).ok()?)))
                .collect();
            let _ = qt_thread.queue(move |mut document| {
                if document.generation.load(Ordering::SeqCst) == generation
                    && document
                        .as_mut()
                        .rust_mut()
                        .document
                        .refresh_metadata(&tags)
                        .is_some()
                {
                    document.as_mut().sync();
                }
                document.job_finished();
            });
        });
    }

    fn rename(mut self: Pin<&mut Self>, name: &QString) {
        let name = String::from(name);
        if self
            .as_mut()
            .rust_mut()
            .document
            .rename(Some(name))
            .is_some()
        {
            self.sync();
        }
    }

    fn set_filter_text(mut self: Pin<&mut Self>, text: QString) {
        if text == self.filter_text {
            return;
        }
        let filter = Filter::new(&String::from(&text), self.missing_only);
        self.as_mut().rust_mut().filter_text = text;
        self.as_mut().filter_text_changed();
        self.apply_filter(filter);
    }

    fn set_missing_only(mut self: Pin<&mut Self>, missing_only: bool) {
        if missing_only == self.missing_only {
            return;
        }
        let filter = Filter::new(&String::from(&self.filter_text), missing_only);
        self.as_mut().rust_mut().missing_only = missing_only;
        self.as_mut().missing_only_changed();
        self.apply_filter(filter);
    }

    fn set_selected_path_mode(mut self: Pin<&mut Self>, relative: bool) {
        let ids = self.selected_ids();
        let mode = if relative {
            PathMode::Relative
        } else {
            PathMode::Absolute
        };
        if self
            .as_mut()
            .rust_mut()
            .document
            .set_path_mode(&ids, mode)
            .is_some()
        {
            self.sync();
        }
    }
}

// ---- Missing files ----

impl qobject::Document {
    fn check_files(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().check_all_pending = true;
        self.check_statuses();
    }

    fn set_music_folder(mut self: Pin<&mut Self>, folder: QUrl) {
        if folder == self.music_folder {
            return;
        }
        let root = local_path(&folder);
        let mut rust = self.as_mut().rust_mut();
        rust.music_root = root;
        rust.music_folder = folder;
        self.as_mut().music_folder_changed();
        self.sync();
    }

    fn locate_folder(&self, row: i32) -> QUrl {
        let entry = self
            .ids_of_rows(row, row)
            .first()
            .and_then(|id| self.document.playlist().entry(*id));
        let old_folder = entry
            .and_then(|entry| entry.location.local_path())
            .and_then(|path| path.ancestors().skip(1).find(|folder| folder.is_dir()))
            .filter(|folder| folder.parent().is_some());
        let folder = old_folder
            .map(Path::to_path_buf)
            .or_else(|| self.music_root.clone())
            .or_else(|| self.document.path().map(formats::playlist_dir));
        folder.map_or_else(QUrl::default, |folder| file_url(&folder))
    }

    fn locate(mut self: Pin<&mut Self>, row: i32, url: &QUrl) {
        let (Some(&id), Some(path)) = (self.ids_of_rows(row, row).first(), local_path(url)) else {
            return;
        };
        let Some(entry) = self.document.playlist().entry(id) else {
            return;
        };
        let change = PrefixChange::between(&entry.location, &path);
        let others = change.as_ref().map_or_else(Vec::new, |change| {
            relink::smart_relink(
                change,
                self.document.playlist().entries(),
                id,
                |entry| self.status.get(entry).is_some_and(EntryStatus::is_problem),
                Path::is_file,
            )
        });
        let count = to_i32(others.len());
        let location = entry.location.clone();
        self.as_mut().rust_mut().pending_locate = Some(PendingLocate {
            id,
            location,
            path,
            others,
        });
        match change {
            Some(change) if count > 0 => {
                let from = QString::from(change.old_prefix().as_str());
                let to = path_qstring(change.new_prefix());
                self.relink_offered(count, from, to);
            }
            _ => self.finish_locate(false),
        }
    }

    fn finish_locate(mut self: Pin<&mut Self>, also_others: bool) {
        let Some(pending) = self.as_mut().rust_mut().pending_locate.take() else {
            return;
        };
        let unchanged = self
            .document
            .playlist()
            .entry(pending.id)
            .is_some_and(|entry| entry.location == pending.location);
        if !unchanged {
            return;
        }
        let mut changes = vec![(pending.id, pending.path)];
        if also_others {
            changes.extend(pending.others);
        }
        self.relink_to(changes);
    }

    fn find_missing(mut self: Pin<&mut Self>, folder: &QUrl) {
        let Some(root) = local_path(folder).filter(|root| root.is_dir()) else {
            self.operation_failed(
                Failure::SearchFailed.repr,
                folder.to_qstring(),
                QString::default(),
            );
            return;
        };
        self.as_mut().cancel_search();
        let wanted: Vec<Wanted> = self
            .document
            .playlist()
            .entries()
            .iter()
            .filter(|entry| self.status.get(entry).is_some_and(EntryStatus::is_problem))
            .map(Wanted::new)
            .collect();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.as_mut().rust_mut().search_cancelled = Some(Arc::clone(&cancelled));
        update!(self, searching, searching_changed, true);
        let generation = self.generation.load(Ordering::SeqCst);
        let current = Arc::clone(&self.generation);
        let qt_thread = self.qt_thread();
        self.as_mut().job_started();
        std::thread::spawn(move || {
            let stop =
                || cancelled.load(Ordering::SeqCst) || current.load(Ordering::SeqCst) != generation;
            let found = if wanted.is_empty() {
                Vec::new()
            } else {
                let files = scan::audio_files_below(&root, &stop);
                search::find_missing(&wanted, &files, |path| read_track_meta(path).ok(), &stop)
            };
            let stopped = stop();
            let searched = to_i32(wanted.len());
            let _ = qt_thread.queue(move |mut document| {
                document.as_mut().job_finished();
                if stopped {
                    return;
                }
                document.as_mut().rust_mut().search_cancelled = None;
                update!(document, searching, searching_changed, false);
                let results = document.search_results_json(&found, &root);
                document.as_mut().rust_mut().last_search = Some(LastSearch { found });
                document.search_finished(QString::from(results.as_str()), searched);
            });
        });
    }

    fn cancel_search(mut self: Pin<&mut Self>) {
        if let Some(cancelled) = self.as_mut().rust_mut().search_cancelled.take() {
            cancelled.store(true, Ordering::SeqCst);
        }
        update!(self, searching, searching_changed, false);
    }

    fn relink_found(mut self: Pin<&mut Self>, choices: &QList<i32>) {
        let Some(search) = self.as_mut().rust_mut().last_search.take() else {
            return;
        };
        let changes: Vec<(EntryId, PathBuf)> = search
            .found
            .into_iter()
            .zip(choices.iter())
            .filter_map(|(found, &choice)| {
                let candidate = found.candidates.get(usize::try_from(choice).ok()?)?;
                let entry = self.document.playlist().entry(found.id)?;
                (entry.location == found.location).then(|| (found.id, candidate.path.clone()))
            })
            .collect();
        self.relink_to(changes);
    }
}

// ---- Selection ----

impl qobject::Document {
    fn select_only(mut self: Pin<&mut Self>, row: i32) {
        let ids = self.ids_of_rows(row, row);
        self.as_mut().rust_mut().selected = ids.into_iter().collect();
        self.sync();
    }

    fn toggle_selected(mut self: Pin<&mut Self>, row: i32) {
        for id in self.ids_of_rows(row, row) {
            let mut rust = self.as_mut().rust_mut();
            if !rust.selected.remove(&id) {
                rust.selected.insert(id);
            }
        }
        self.sync();
    }

    fn select_range(mut self: Pin<&mut Self>, from: i32, to: i32, keep: bool) {
        let ids = self.ids_of_rows(from.min(to), from.max(to));
        let mut rust = self.as_mut().rust_mut();
        if !keep {
            rust.selected.clear();
        }
        rust.selected.extend(ids);
        self.sync();
    }

    /// Selects exactly the shown rows.
    fn select_all(mut self: Pin<&mut Self>) {
        let ids: HashSet<EntryId> = self.rows.iter().map(|row| row.id).collect();
        self.as_mut().rust_mut().selected = ids;
        self.sync();
    }

    fn clear_selection(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().selected.clear();
        self.sync();
    }

    fn is_selected(&self, row: i32) -> bool {
        usize::try_from(row)
            .ok()
            .and_then(|row| self.rows.get(row))
            .is_some_and(|row| row.selected)
    }

    fn is_missing(&self, row: i32) -> bool {
        self.ids_of_rows(row, row)
            .first()
            .and_then(|id| self.document.playlist().entry(*id))
            .is_some_and(|entry| self.status.get(entry).is_some_and(EntryStatus::is_problem))
    }

    /// What "Show in Folder" and "Open With" can do for `row` now.
    fn file_actions_of(&self, row: i32) -> FileActions {
        self.ids_of_rows(row, row)
            .first()
            .and_then(|id| self.document.playlist().entry(*id))
            .map(|entry| validate::file_actions(&entry.location))
            .unwrap_or_default()
    }

    fn reveal_url(&self, row: i32) -> QUrl {
        match self.file_actions_of(row).reveal {
            Some(Reveal::Item(path) | Reveal::Folder(path)) => file_url(&path),
            None => QUrl::default(),
        }
    }

    fn reveal_selects(&self, row: i32) -> bool {
        matches!(self.file_actions_of(row).reveal, Some(Reveal::Item(_)))
    }

    fn open_with_url(&self, row: i32) -> QUrl {
        self.file_actions_of(row)
            .open
            .map_or_else(QUrl::default, |path| file_url(&path))
    }
}

// ---- QAbstractListModel ----

impl qobject::Document {
    fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let Some(row) = usize::try_from(index.row())
            .ok()
            .and_then(|row| self.rows.get(row))
        else {
            return QVariant::default();
        };
        match role {
            ROLE_NUMBER => QVariant::from(&row.number),
            ROLE_ARTIST => QVariant::from(&row.artist),
            ROLE_TITLE => QVariant::from(&row.title),
            ROLE_ALBUM => QVariant::from(&row.album),
            ROLE_DURATION => QVariant::from(&row.duration),
            ROLE_PATH => QVariant::from(&row.path),
            ROLE_SELECTED => QVariant::from(&row.selected),
            ROLE_STATUS => QVariant::from(&row.status),
            ROLE_OUTSIDE_LIBRARY => QVariant::from(&row.outside_library),
            ROLE_RELATIVE_IMPOSSIBLE => QVariant::from(&row.relative_impossible),
            _ => QVariant::default(),
        }
    }

    fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut roles = QHash::default();
        for (role, name) in [
            (ROLE_NUMBER, "number"),
            (ROLE_ARTIST, "artist"),
            (ROLE_TITLE, "title"),
            (ROLE_ALBUM, "album"),
            (ROLE_DURATION, "duration"),
            (ROLE_PATH, "path"),
            (ROLE_SELECTED, "selected"),
            (ROLE_STATUS, "status"),
            (ROLE_OUTSIDE_LIBRARY, "outsideLibrary"),
            (ROLE_RELATIVE_IMPOSSIBLE, "relativeImpossible"),
        ] {
            roles.insert(role, QByteArray::from(name));
        }
        roles
    }

    fn row_count(&self, parent: &QModelIndex) -> i32 {
        if parent.is_valid() {
            0
        } else {
            to_i32(self.rows.len())
        }
    }
}

// ---- Internals ----

impl qobject::Document {
    /// Switches to another playlist: drops pending background results and
    /// the selection, and resets the model.
    fn replace_document(mut self: Pin<&mut Self>, document: CoreDocument) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.as_mut().cancel_search();
        self.as_mut().begin_reset_model();
        {
            let mut rust = self.as_mut().rust_mut();
            rust.document = document;
            rust.selected.clear();
            rust.status.clear();
            rust.pending_locate = None;
            rust.last_search = None;
        }
        let rows = self.shown_rows();
        self.as_mut().rust_mut().rows = rows;
        self.as_mut().end_reset_model();
        self.as_mut().update_properties();
        self.check_statuses();
    }

    /// Hides the rows `filter` rejects. Hidden rows leave the selection:
    /// actions work on what is selected, and that should always be visible.
    fn apply_filter(mut self: Pin<&mut Self>, filter: Filter) {
        let shown: HashSet<EntryId> = self
            .all_rows()
            .iter()
            .filter(|row| filter.matches(row))
            .map(|row| row.id)
            .collect();
        let mut rust = self.as_mut().rust_mut();
        rust.selected.retain(|id| shown.contains(id));
        rust.filter = filter;
        self.sync();
    }

    /// Points entries at new files (one undo step), then reads their tags.
    fn relink_to(mut self: Pin<&mut Self>, changes: Vec<(EntryId, PathBuf)>) {
        let locations: Vec<(EntryId, Location)> = changes
            .iter()
            .map(|(id, path)| (*id, Location::Local(path.clone())))
            .collect();
        if self
            .as_mut()
            .rust_mut()
            .document
            .relink(&locations)
            .is_some()
        {
            self.as_mut().sync();
            self.read_tags_of(changes);
        }
    }

    /// Starts checking the files whose status is not known (or all files,
    /// after `checkFiles` or saving) on a worker thread, unless a check runs
    /// already; it starts the next one when it is done.
    fn check_statuses(mut self: Pin<&mut Self>) {
        if self.checking {
            return;
        }
        let entries = self.document.playlist().entries();
        let files: Vec<(EntryId, Location)> = if self.check_all_pending {
            entries
                .iter()
                .filter(|entry| matches!(entry.location, Location::Local(_)))
                .map(|entry| (entry.id(), entry.location.clone()))
                .collect()
        } else {
            self.status.unchecked(entries)
        };
        self.as_mut().rust_mut().check_all_pending = false;
        if files.is_empty() {
            return;
        }
        self.as_mut().rust_mut().checking = true;
        let generation = self.generation.load(Ordering::SeqCst);
        let qt_thread = self.qt_thread();
        std::thread::spawn(move || {
            let checked: Vec<(EntryId, Location, EntryStatus)> = files
                .into_iter()
                .map(|(id, location)| {
                    let status = validate::check(&location);
                    (id, location, status)
                })
                .collect();
            let _ = qt_thread.queue(move |mut document| {
                document.as_mut().rust_mut().checking = false;
                if document.generation.load(Ordering::SeqCst) == generation {
                    let mut rust = document.as_mut().rust_mut();
                    for (id, location, status) in checked {
                        rust.status.insert(id, location, status);
                    }
                    document.as_mut().sync();
                } else {
                    document.as_mut().check_statuses();
                }
            });
        });
    }

    /// The JSON text of `searchFinished`.
    fn search_results_json(&self, found: &[Found], root: &Path) -> String {
        let playlist = self.document.playlist();
        let results: Vec<serde_json::Value> = found
            .iter()
            .filter_map(|found| {
                let entry = playlist.entry(found.id)?;
                let candidates: Vec<serde_json::Value> = found
                    .candidates
                    .iter()
                    .map(|candidate| {
                        let shown = candidate.path.strip_prefix(root).unwrap_or(&candidate.path);
                        serde_json::json!({
                            "path": candidate.path.to_string_lossy(),
                            "shown": shown.to_string_lossy(),
                            "kind": match_value(candidate.kind),
                        })
                    })
                    .collect();
                Some(serde_json::json!({
                    "title": entry.title(),
                    "artist": entry.artist().unwrap_or_default(),
                    "old": location_text(&found.location),
                    "candidates": candidates,
                }))
            })
            .collect();
        serde_json::Value::Array(results).to_string()
    }

    fn save_to(mut self: Pin<&mut Self>, path: &Path, format: Format) -> bool {
        let mounts = self.mounts.clone();
        let options = SaveOptions {
            m3u_encoding: if self.keep_encoding {
                M3uEncoding::KeepOriginal
            } else {
                M3uEncoding::Utf8
            },
            mounts: &mounts,
        };
        let result = self
            .as_mut()
            .rust_mut()
            .document
            .save_as(path, format, &options);
        match result {
            Ok(hints) => {
                // Saving checks every file again.
                self.as_mut().rust_mut().check_all_pending = true;
                self.as_mut().sync();
                let count = |wanted: RenderHint| {
                    let matching = hints.iter().filter(
                        |hint| matches!(hint, WriteHint::Path { hint, .. } if *hint == wanted),
                    );
                    to_i32(matching.count())
                };
                let fallback = hints.contains(&WriteHint::EncodingFallback);
                self.saved(
                    count(RenderHint::RelativeImpossible),
                    count(RenderHint::NotUtf8),
                    fallback,
                );
                true
            }
            Err(error) => {
                let detail = QString::from(error.to_string().as_str());
                self.operation_failed(Failure::SaveFailed.repr, path_qstring(path), detail);
                false
            }
        }
    }

    /// Reads tags of local entries that have none yet, in the background.
    fn read_missing_tags(self: Pin<&mut Self>) {
        let files: Vec<(EntryId, PathBuf)> = self
            .document
            .playlist()
            .entries()
            .iter()
            .filter(|entry| entry.meta.is_none())
            .filter_map(|entry| Some((entry.id(), entry.location.local_path()?.to_path_buf())))
            .collect();
        self.read_tags_of(files);
    }

    /// Reads the tags of `files` in the background, handing them over in
    /// batches. Tags are attached only while the entry still points at the
    /// file they were read from (an undo may have moved it back).
    fn read_tags_of(mut self: Pin<&mut Self>, files: Vec<(EntryId, PathBuf)>) {
        if files.is_empty() {
            return;
        }
        let generation = self.generation.load(Ordering::SeqCst);
        let current = Arc::clone(&self.generation);
        let qt_thread = self.qt_thread();
        self.as_mut().job_started();
        std::thread::spawn(move || {
            let mut batch = Vec::new();
            let mut last_handover = Instant::now();
            for (id, path) in files {
                if current.load(Ordering::SeqCst) != generation {
                    break;
                }
                if let Ok(meta) = read_track_meta(&path) {
                    batch.push((id, path, meta));
                }
                if last_handover.elapsed() >= TAG_BATCH_INTERVAL && !batch.is_empty() {
                    let tags = std::mem::take(&mut batch);
                    if qt_thread
                        .queue(move |document| document.attach_tags(generation, tags))
                        .is_err()
                    {
                        return; // The QObject is gone.
                    }
                    last_handover = Instant::now();
                }
            }
            let _ = qt_thread.queue(move |mut document| {
                document.as_mut().attach_tags(generation, batch);
                document.job_finished();
            });
        });
    }

    fn attach_tags(
        mut self: Pin<&mut Self>,
        generation: u64,
        tags: Vec<(EntryId, PathBuf, TrackMeta)>,
    ) {
        if self.generation.load(Ordering::SeqCst) != generation || tags.is_empty() {
            return;
        }
        for (id, path, meta) in tags {
            let still_there = self
                .document
                .playlist()
                .entry(id)
                .is_some_and(|entry| entry.location.local_path() == Some(path.as_path()));
            if still_there {
                self.as_mut().rust_mut().document.attach_meta(id, meta);
            }
        }
        self.sync();
    }

    fn insert_scanned(
        mut self: Pin<&mut Self>,
        generation: u64,
        index: usize,
        found: Vec<ScannedFile>,
    ) {
        if self.generation.load(Ordering::SeqCst) != generation || found.is_empty() {
            return;
        }
        let path_mode = if self.relative_paths {
            PathMode::Relative
        } else {
            PathMode::Absolute
        };
        let entries = found
            .into_iter()
            .map(|file| NewEntry {
                location: Location::Local(file.path),
                path_mode,
                meta: file.meta,
            })
            .collect();
        let (ids, _) = self.as_mut().rust_mut().document.insert(index, entries);
        self.as_mut().rust_mut().selected = ids.iter().copied().collect();
        self.as_mut().sync();
        let shown: Vec<usize> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.selected)
            .map(|(index, _)| index)
            .collect();
        let first = shown.first().map_or(-1, |&row| to_i32(row));
        let last = shown.last().map_or(-1, |&row| to_i32(row));
        self.rows_added(first, last);
    }

    /// Brings the model and properties in line with the core document.
    fn sync(mut self: Pin<&mut Self>) {
        let new_rows = self.shown_rows();
        let old_ids: Vec<EntryId> = self.rows.iter().map(|row| row.id).collect();
        let new_ids: Vec<EntryId> = new_rows.iter().map(|row| row.id).collect();
        let root = QModelIndex::default();
        match listdiff::plan(&old_ids, &new_ids, MAX_MOVES) {
            Plan::Reset => {
                self.as_mut().begin_reset_model();
                self.as_mut().rust_mut().rows = new_rows;
                self.as_mut().end_reset_model();
            }
            Plan::Ops(ops) => {
                for op in ops {
                    match op {
                        RowOp::Remove { first, last } => {
                            self.as_mut()
                                .begin_remove_rows(&root, to_i32(first), to_i32(last));
                            self.as_mut().rust_mut().rows.drain(first..=last);
                            self.as_mut().end_remove_rows();
                        }
                        RowOp::Move { from, to } => {
                            // Qt's destination is the row the moved row ends up
                            // before, counted before the move.
                            let destination = if to > from { to + 1 } else { to };
                            self.as_mut().begin_move_rows(
                                &root,
                                to_i32(from),
                                to_i32(from),
                                &root,
                                to_i32(destination),
                            );
                            let mut rust = self.as_mut().rust_mut();
                            let row = rust.rows.remove(from);
                            rust.rows.insert(to, row);
                            self.as_mut().end_move_rows();
                        }
                        RowOp::Insert { first, last } => {
                            self.as_mut()
                                .begin_insert_rows(&root, to_i32(first), to_i32(last));
                            let inserted = new_rows[first..=last].iter().cloned();
                            self.as_mut().rust_mut().rows.splice(first..first, inserted);
                            self.as_mut().end_insert_rows();
                        }
                    }
                }
                // Same entries in the same order now; announce changed values.
                let changed: Vec<usize> = (0..new_rows.len())
                    .filter(|&index| self.rows[index] != new_rows[index])
                    .collect();
                self.as_mut().rust_mut().rows = new_rows;
                for (first, last) in ranges(&changed) {
                    let top_left = self.index(to_i32(first), 0, &root);
                    let bottom_right = self.index(to_i32(last), 0, &root);
                    self.as_mut()
                        .data_changed(&top_left, &bottom_right, &QList::default());
                }
            }
        }
        self.as_mut().update_properties();
        self.check_statuses();
    }

    fn update_properties(mut self: Pin<&mut Self>) {
        let document = &self.document;
        let path = document.path().map(Path::to_path_buf);
        let file_url = path.as_deref().map_or_else(QUrl::default, file_url);
        let file_name = path
            .as_deref()
            .and_then(Path::file_name)
            .map_or_else(QString::default, |name| {
                QString::from(name.to_string_lossy().as_ref())
            });
        let modified = document.is_modified();
        let playlist_name = QString::from(document.playlist().name.as_deref().unwrap_or_default());
        let track_count = to_i32(document.playlist().len());
        let (total, unknown) = document.playlist().total_duration();
        let edit = |next: Option<(EditKind, usize)>| {
            next.map_or((-1, 0), |(kind, count)| (edit_value(kind), to_i32(count)))
        };
        let (undo_kind, undo_count) = edit(document.history().next_undo());
        let (redo_kind, redo_count) = edit(document.history().next_redo());
        let filtered = !self.filter.is_empty();
        let busy = self.jobs > 0;
        let selection_count = to_i32(self.rows.iter().filter(|row| row.selected).count());
        let missing_count = document
            .playlist()
            .entries()
            .iter()
            .filter(|entry| self.status.get(entry).is_some_and(EntryStatus::is_problem))
            .count();

        update!(self, file_url, file_url_changed, file_url);
        update!(self, file_name, file_name_changed, file_name);
        update!(self, modified, modified_changed, modified);
        update!(self, playlist_name, playlist_name_changed, playlist_name);
        update!(self, track_count, track_count_changed, track_count);
        update!(self, total_seconds, total_seconds_changed, seconds(total));
        update!(
            self,
            unknown_durations,
            unknown_durations_changed,
            to_i32(unknown)
        );
        update!(self, undo_kind, undo_kind_changed, undo_kind);
        update!(self, undo_count, undo_count_changed, undo_count);
        update!(self, redo_kind, redo_kind_changed, redo_kind);
        update!(self, redo_count, redo_count_changed, redo_count);
        update!(self, filtered, filtered_changed, filtered);
        update!(self, busy, busy_changed, busy);
        update!(
            self,
            selection_count,
            selection_count_changed,
            selection_count
        );
        update!(
            self,
            missing_count,
            missing_count_changed,
            to_i32(missing_count)
        );
    }

    fn job_started(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().jobs += 1;
        update!(self, busy, busy_changed, true);
    }

    fn job_finished(mut self: Pin<&mut Self>) {
        let jobs = self.jobs.saturating_sub(1);
        self.as_mut().rust_mut().jobs = jobs;
        update!(self, busy, busy_changed, jobs > 0);
    }

    /// Rows for every entry, unfiltered.
    fn all_rows(&self) -> Vec<RowView> {
        let base_dir = self.document.path().map(formats::playlist_dir);
        let context = ViewContext {
            base_dir: base_dir.as_deref(),
            mounts: &self.mounts,
            music_root: self.music_root.as_deref(),
        };
        view::rows(
            self.document.playlist().entries(),
            &context,
            |entry: &Entry| self.status.get(entry),
        )
    }

    /// The rows to show: all rows that pass the filter.
    fn shown_rows(&self) -> Vec<Row> {
        self.all_rows()
            .iter()
            .filter(|row| self.filter.matches(row))
            .map(|row| Row::new(row, self.selected.contains(&row.id)))
            .collect()
    }

    /// Entry ids of the shown rows `first..=last` (clamped).
    fn ids_of_rows(&self, first: i32, last: i32) -> Vec<EntryId> {
        let (Ok(first), Ok(last)) = (usize::try_from(first), usize::try_from(last)) else {
            return Vec::new();
        };
        let last = last.min(self.rows.len().saturating_sub(1));
        self.rows
            .get(first..=last)
            .map(|rows| rows.iter().map(|row| row.id).collect())
            .unwrap_or_default()
    }

    /// Entry ids of the selected shown rows, in playlist order.
    fn selected_ids(&self) -> Vec<EntryId> {
        self.rows
            .iter()
            .filter(|row| row.selected)
            .map(|row| row.id)
            .collect()
    }
}

/// The `Edit` qenum value of an edit kind.
fn edit_value(kind: EditKind) -> i32 {
    let edit = match kind {
        EditKind::Add => Edit::AddTracks,
        EditKind::Remove => Edit::RemoveTracks,
        EditKind::Move => Edit::MoveTracks,
        EditKind::Sort => Edit::SortTracks,
        EditKind::Relink => Edit::RelinkTracks,
        EditKind::ChangePathMode => Edit::ChangePathMode,
        EditKind::RefreshMetadata => Edit::RefreshMetadata,
        EditKind::Rename => Edit::RenamePlaylist,
    };
    edit.repr
}

/// The `FileStatus` qenum value of a file status.
fn status_value(status: Option<EntryStatus>) -> i32 {
    let status = match status {
        None => FileStatus::Unchecked,
        Some(EntryStatus::Ok) => FileStatus::Found,
        Some(EntryStatus::Missing) => FileStatus::Missing,
        Some(EntryStatus::NotAFile) => FileStatus::NotAFile,
        Some(EntryStatus::Unreadable) => FileStatus::Unreadable,
        Some(EntryStatus::Remote) => FileStatus::Remote,
        Some(EntryStatus::Unresolvable) => FileStatus::Unresolvable,
    };
    status.repr
}

/// The `MatchKind` qenum value of a match kind.
fn match_value(kind: MatchKind) -> i32 {
    let kind = match kind {
        MatchKind::FileName => qobject::MatchKind::SameFileName,
        MatchKind::NameWithoutExtension => qobject::MatchKind::SameNameOtherFormat,
        MatchKind::Tags => qobject::MatchKind::SameTags,
    };
    kind.repr
}

/// A location as the user knows it: the absolute path, the URL or the
/// foreign path as written.
fn location_text(location: &Location) -> String {
    match location {
        Location::Local(path) => path.to_string_lossy().into_owned(),
        Location::Url(text) | Location::Foreign(text) => text.clone(),
    }
}

/// Contiguous ranges of ascending indices.
fn ranges(indices: &[usize]) -> Vec<(usize, usize)> {
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for &index in indices {
        match ranges.last_mut() {
            Some((_, last)) if *last + 1 == index => *last = index,
            _ => ranges.push((index, index)),
        }
    }
    ranges
}

/// The local file of a `file://` URL.
fn local_path(url: &QUrl) -> Option<PathBuf> {
    let path = PathBuf::from(String::from(&url.to_local_file()?));
    (!path.as_os_str().is_empty()).then(|| paths::normalize(&path))
}

/// The `file://` URL of a local path.
fn file_url(path: &Path) -> QUrl {
    QUrl::from(paths::to_file_uri(path).as_str())
}

fn path_qstring(path: &Path) -> QString {
    QString::from(path.to_string_lossy().as_ref())
}

/// Whole seconds, rounded, saturating at `i32::MAX`.
fn seconds(duration: Duration) -> i32 {
    let rounded = (duration.as_millis() + 500) / 1000;
    i32::try_from(rounded).unwrap_or(i32::MAX)
}

fn to_i32(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_group_neighbours() {
        assert_eq!(ranges(&[]), []);
        assert_eq!(ranges(&[1, 2, 3, 5, 7, 8]), [(1, 3), (5, 5), (7, 8)]);
    }

    #[test]
    fn seconds_round_to_nearest() {
        assert_eq!(seconds(Duration::from_millis(1499)), 1);
        assert_eq!(seconds(Duration::from_millis(1500)), 2);
        assert_eq!(seconds(Duration::from_secs(u64::MAX)), i32::MAX);
    }
}
