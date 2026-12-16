// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtCore
import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Dialogs
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.coreaddons as Core
import org.kde.kirigamiaddons.settings as KirigamiSettings
import org.kde.kirigamiaddons.statefulapp as StatefulApp
import io.github.emptyother.oh_playlist_editor

// `application` (our AbstractKirigamiApplication subclass from cpp/app.h)
// and `initialUrl` are set by main.cpp through setInitialProperties().
//
// The QActions in `application` carry text, icon and shortcut; this file
// connects them to the Document (see Component.onCompleted).
StatefulApp.StatefulWindow {
    id: root

    /// File given on the command line; empty if none.
    property url initialUrl
    /// Set once the user agreed to close despite unsaved changes.
    property bool closeConfirmed: false

    readonly property string displayName: document.fileName === "" ? i18nc("@title:window", "Untitled") : document.fileName

    windowName: "Main"
    // One page: a plain toolbar, chosen up front so Kirigami does not build
    // and replace another header style at startup.
    pageStack.globalToolBar.style: Kirigami.ApplicationHeaderStyle.ToolBar
    minimumWidth: Kirigami.Units.gridUnit * 30
    minimumHeight: Kirigami.Units.gridUnit * 20

    title: {
        const marked = document.modified ? i18nc("@title:window %1 is a file name", "%1 [modified]", displayName) : displayName;
        return i18nc("@title:window %1 is the playlist, %2 the application name", "%1 — %2", marked, Core.AboutData.displayName);
    }

    onClosing: close => {
        if (document.modified && !closeConfirmed) {
            close.accepted = false;
            confirmDiscard(() => {
                closeConfirmed = true;
                root.close();
            });
        }
    }

    Document {
        id: document

        musicFolder: preferences.musicFolder
        relativePaths: preferences.relativePaths
        keepEncoding: preferences.keepEncoding

        onOperationFailed: (failure, path, detail) => {
            const name = path === "" ? root.displayName : path;
            let text;
            if (failure === Document.OpenFailed) {
                text = detail === "" ? i18nc("@info", "Could not open %1.", name) : i18nc("@info %1 is a file, %2 the reason", "Could not open %1: %2", name, detail);
            } else if (failure === Document.SearchFailed) {
                text = i18nc("@info %1 is a folder", "The folder %1 does not exist.", decodeURIComponent(name.replace(/^file:\/\//, "")));
            } else {
                text = detail === "" ? i18nc("@info", "Could not save %1.", name) : i18nc("@info %1 is a file, %2 the reason", "Could not save %1: %2", name, detail);
            }
            root.showMessage(Kirigami.MessageType.Error, text);
        }

        onSaved: (relativeImpossible, notUtf8, encodingFallback) => {
            const notes = [];
            if (relativeImpossible > 0) {
                notes.push(i18ncp("@info", "%1 track is on another drive, so it was saved with an absolute path.", "%1 tracks are on another drive, so they were saved with absolute paths.", relativeImpossible));
            }
            if (notUtf8 > 0) {
                notes.push(i18ncp("@info", "%1 track has a file name that is not valid UTF-8; players may not find it.", "%1 tracks have file names that are not valid UTF-8; players may not find them.", notUtf8));
            }
            if (encodingFallback) {
                notes.push(i18nc("@info", "The playlist could not be saved in its original encoding and was saved as UTF-8."));
            }
            if (notes.length > 0) {
                root.showMessage(Kirigami.MessageType.Warning, notes.join(" "));
            } else {
                message.visible = false;
                root.showPassiveNotification(i18nc("@info", "Saved %1", root.displayName));
            }
        }

        onRowsAdded: (first, last) => {
            if (first >= 0) {
                table.showRow(last);
                table.showRow(first);
                table.anchorRow = first;
            }
        }

        onPlaylistNameChanged: {
            if (!nameField.activeFocus) {
                nameField.text = playlistName;
            }
        }

        onMissingCountChanged: {
            if (missingCount === 0) {
                missingOnly = false;
            }
        }

        onRelinkOffered: (count, from, to) => {
            relinkPrompt.count = count;
            relinkPrompt.from = from;
            relinkPrompt.to = to;
            relinkPrompt.answered = false;
            relinkPrompt.open();
        }

        onSearchFinished: (results, searched) => {
            const found = JSON.parse(results);
            if (found.length > 0) {
                findDialog.show(found, searched);
            } else if (searched === 0) {
                root.showMessage(Kirigami.MessageType.Information, i18nc("@info", "No tracks are missing."));
            } else {
                root.showMessage(Kirigami.MessageType.Information, i18ncp("@info %2 is a folder", "The missing track was not found in %2.", "None of the %1 missing tracks were found in %2.", searched, root.pathOf(preferences.musicFolder)));
            }
        }
    }

    // UI state that is not a preference: recent files and the table layout.
    // Stored as JSON text: QSettings writes JS arrays and objects as binary
    // variants, and an empty list as an invalid value.
    Settings {
        id: settings
        location: StandardPaths.writableLocation(StandardPaths.GenericStateLocation) + "/oh-playlist-editor.ini"
        property string recentFiles: "[]"
        property string hiddenColumns: "[]"
        property string columnWidths: "{}"
        /// Where the music folder was kept before it became a preference;
        /// moved over once (see Component.onCompleted).
        property string musicFolder: ""
    }

    // Preferences (the settings window).
    Settings {
        id: preferences
        location: StandardPaths.writableLocation(StandardPaths.GenericConfigLocation) + "/oh-playlist-editor.ini"
        /// Path mode of added tracks.
        property bool relativePaths: true
        /// Save .m3u files in their original encoding instead of UTF-8.
        property bool keepEncoding: false
        /// URL of the folder "Find Missing Files" searches, taken to be
        /// Navidrome's library.
        property string musicFolder: ""
    }

    KirigamiSettings.ConfigurationView {
        id: configurationView
        window: root
        modules: [
            KirigamiSettings.ConfigurationModule {
                moduleId: "general"
                text: i18nc("@action:button settings page", "General")
                icon.name: "configure"
                page: () => Qt.createComponent("io.github.emptyother.oh_playlist_editor", "GeneralSettingsPage")
                initialProperties: () => ({
                        preferences: preferences
                    })
            },
            KirigamiSettings.ShortcutsConfigurationModule {
                application: root.application
            }
        ]
    }

    readonly property var recentFiles: parseJson(settings.recentFiles, []).filter(url => typeof url === "string")

    function parseJson(text: string, fallback: var): var {
        try {
            const value = JSON.parse(text);
            return value !== null && typeof value === typeof fallback && Array.isArray(value) === Array.isArray(fallback) ? value : fallback;
        } catch (error) {
            return fallback;
        }
    }

    // ---- Operations ----

    /// The QAction called `name` (as a plain object: QAction is no QML type).
    function action(name: string): var {
        return root.application.action(name);
    }

    function showMessage(type: int, text: string) {
        message.type = type;
        message.text = text;
        message.visible = true;
    }

    /// Runs `then` unless there are unsaved changes and the user cancels.
    function confirmDiscard(then: var) {
        if (!document.modified) {
            then();
            return;
        }
        savePrompt.pending = then;
        savePrompt.open();
    }

    /// Saves (asking for a file name if untitled), then runs `then`.
    function saveThen(then: var) {
        if (document.fileUrl.toString() === "") {
            saveDialog.afterSave = then;
            saveDialog.open();
        } else if (document.save() && then) {
            then();
        }
    }

    function openUrl(url: url) {
        if (document.open(url)) {
            addRecent(document.fileUrl);
            message.visible = false;
            table.anchorRow = 0;
        } else {
            removeRecent(url);
        }
    }

    function addRecent(url: url) {
        const text = url.toString();
        settings.recentFiles = JSON.stringify([text].concat(recentFiles.filter(other => other !== text)).slice(0, 10));
    }

    function removeRecent(url: url) {
        const text = url.toString();
        settings.recentFiles = JSON.stringify(recentFiles.filter(other => other !== text));
    }

    function fileNameOf(url: string): string {
        return decodeURIComponent(url.substring(url.lastIndexOf("/") + 1));
    }

    /// The local path of a file URL, for showing.
    function pathOf(url: string): string {
        return decodeURIComponent(url.replace(/^file:\/\//, ""));
    }

    /// Asks for the file of `row` and relinks it.
    function locate(row: int) {
        if (row < 0) {
            return;
        }
        locateDialog.row = row;
        locateDialog.currentFolder = document.locateFolder(row);
        locateDialog.open();
    }

    function folderOf(url: url): url {
        const text = url.toString();
        return text.substring(0, text.lastIndexOf("/"));
    }

    /// Label of an edit for Undo/Redo ("Remove 3 Tracks").
    function editLabel(kind: int, count: int): string {
        switch (kind) {
        case Document.AddTracks:
            return i18ncp("@action undo label", "Add %1 Track", "Add %1 Tracks", count);
        case Document.RemoveTracks:
            return i18ncp("@action undo label", "Remove %1 Track", "Remove %1 Tracks", count);
        case Document.MoveTracks:
            return i18nc("@action undo label", "Move Tracks");
        case Document.SortTracks:
            return i18nc("@action undo label", "Sort");
        case Document.RelinkTracks:
            return i18ncp("@action undo label", "Relink %1 Track", "Relink %1 Tracks", count);
        case Document.ChangePathMode:
            return i18nc("@action undo label", "Change Path Mode");
        case Document.RefreshMetadata:
            return i18nc("@action undo label", "Refresh Metadata");
        case Document.RenamePlaylist:
            return i18nc("@action undo label", "Rename Playlist");
        }
        return "";
    }

    function addDroppedUrls(urls: var, row: int) {
        if (urls.length === 1 && document.isPlaylistUrl(urls[0])) {
            const url = urls[0];
            confirmDiscard(() => openUrl(url));
        } else {
            document.addUrls(urls, row);
        }
    }

    Component.onCompleted: {
        const handlers = {
            "file_new": () => confirmDiscard(() => {
                document.newDocument();
                message.visible = false;
            }),
            "file_open": () => confirmDiscard(() => openDialog.open()),
            "file_save": () => saveThen(null),
            "file_save_as": () => {
                saveDialog.afterSave = null;
                saveDialog.open();
            },
            "file_quit": () => root.close(),
            "edit_undo": () => document.undo(),
            "edit_redo": () => document.redo(),
            "edit_select_all": () => document.selectAll(),
            "edit_find": () => filterField.forceActiveFocus(),
            "edit_add_files": () => addFilesDialog.open(),
            "edit_add_folder": () => addFolderDialog.open(),
            "edit_remove_tracks": () => document.removeSelected(),
            "edit_move_up": () => document.shiftSelected(true),
            "edit_move_down": () => document.shiftSelected(false),
            "edit_refresh_metadata": () => document.refreshSelectedMetadata(),
            "edit_locate": () => locate(table.currentRow),
            "edit_find_missing": () => findFolderDialog.open(),
            "edit_make_relative": () => document.setSelectedPathMode(true),
            "edit_make_absolute": () => document.setSelectedPathMode(false),
            "view_check_files": () => document.checkFiles(),
            "options_configure": () => configurationView.open()
        };
        for (const name in handlers) {
            action(name).triggered.connect(handlers[name]);
        }
        if (preferences.musicFolder === "" && settings.musicFolder !== "") {
            preferences.musicFolder = settings.musicFolder;
        }
        settings.musicFolder = "";
        if (initialUrl.toString() !== "") {
            openUrl(initialUrl);
        }
        table.focusTable();
    }

    // Enabled state and texts of the QActions (also used by the command bar).
    Binding {
        target: root.action("file_save")
        property: "enabled"
        value: document.modified
    }
    Binding {
        target: root.action("edit_undo")
        property: "enabled"
        value: document.undoKind >= 0
    }
    Binding {
        target: root.action("edit_undo")
        property: "text"
        value: document.undoKind < 0 ? i18nc("@action", "Undo") : i18nc("@action %1 is an edit such as 'Remove 2 Tracks'", "Undo %1", root.editLabel(document.undoKind, document.undoCount))
    }
    Binding {
        target: root.action("edit_redo")
        property: "enabled"
        value: document.redoKind >= 0
    }
    Binding {
        target: root.action("edit_redo")
        property: "text"
        value: document.redoKind < 0 ? i18nc("@action", "Redo") : i18nc("@action %1 is an edit such as 'Remove 2 Tracks'", "Redo %1", root.editLabel(document.redoKind, document.redoCount))
    }
    Binding {
        target: root.action("edit_select_all")
        property: "enabled"
        value: table.count > 0
    }
    Binding {
        target: root.action("edit_remove_tracks")
        property: "enabled"
        value: document.selectionCount > 0
    }
    Binding {
        target: root.action("edit_move_up")
        property: "enabled"
        value: document.selectionCount > 0 && !document.filtered
    }
    Binding {
        target: root.action("edit_move_down")
        property: "enabled"
        value: document.selectionCount > 0 && !document.filtered
    }
    Binding {
        target: root.action("edit_refresh_metadata")
        property: "enabled"
        value: document.selectionCount > 0 && !document.busy
    }
    Binding {
        target: root.action("edit_locate")
        property: "enabled"
        value: document.selectionCount === 1 && table.currentRow >= 0
    }
    Binding {
        target: root.action("edit_find_missing")
        property: "enabled"
        value: document.missingCount > 0 && !document.searching
    }
    Binding {
        target: root.action("edit_make_relative")
        property: "enabled"
        value: document.selectionCount > 0
    }
    Binding {
        target: root.action("edit_make_absolute")
        property: "enabled"
        value: document.selectionCount > 0
    }
    Binding {
        target: root.action("view_check_files")
        property: "enabled"
        value: document.trackCount > 0
    }

    // ---- Dialogs ----

    readonly property var playlistFilters: [i18nc("@item:inlistbox file filter", "Playlists (*.m3u *.m3u8 *.pls *.xspf)"), i18nc("@item:inlistbox file filter", "All files (*)")]

    FileDialog {
        id: openDialog
        title: i18nc("@title:window", "Open Playlist")
        fileMode: FileDialog.OpenFile
        nameFilters: root.playlistFilters
        currentFolder: document.fileUrl.toString() !== "" ? root.folderOf(document.fileUrl) : StandardPaths.writableLocation(StandardPaths.MusicLocation)
        onAccepted: root.openUrl(selectedFile)
    }

    FileDialog {
        id: saveDialog
        property var afterSave: null
        title: i18nc("@title:window", "Save Playlist As")
        fileMode: FileDialog.SaveFile
        defaultSuffix: "m3u8"
        nameFilters: [i18nc("@item:inlistbox file filter", "M3U8 playlist (*.m3u8)"), i18nc("@item:inlistbox file filter", "M3U playlist (*.m3u)"), i18nc("@item:inlistbox file filter", "PLS playlist (*.pls)"), i18nc("@item:inlistbox file filter", "XSPF playlist (*.xspf)")]
        currentFolder: document.fileUrl.toString() !== "" ? root.folderOf(document.fileUrl) : StandardPaths.writableLocation(StandardPaths.MusicLocation)
        onAccepted: {
            const then = afterSave;
            afterSave = null;
            if (document.saveAs(selectedFile)) {
                root.addRecent(document.fileUrl);
                if (then) {
                    then();
                }
            }
        }
        onRejected: afterSave = null
    }

    FileDialog {
        id: addFilesDialog
        title: i18nc("@title:window", "Add Files")
        fileMode: FileDialog.OpenFiles
        nameFilters: [i18nc("@item:inlistbox file filter", "Audio files (*.aac *.aif *.aiff *.ape *.dsf *.flac *.m4a *.m4b *.mp3 *.mp4 *.mpc *.oga *.ogg *.opus *.spx *.wav *.wma *.wv)"), i18nc("@item:inlistbox file filter", "All files (*)")]
        currentFolder: StandardPaths.writableLocation(StandardPaths.MusicLocation)
        onAccepted: document.addUrls(selectedFiles, -1)
    }

    FolderDialog {
        id: addFolderDialog
        title: i18nc("@title:window", "Add Folder")
        currentFolder: StandardPaths.writableLocation(StandardPaths.MusicLocation)
        onAccepted: document.addUrls([selectedFolder], -1)
    }

    FileDialog {
        id: locateDialog
        property int row: -1
        title: i18nc("@title:window", "Locate File")
        fileMode: FileDialog.OpenFile
        nameFilters: addFilesDialog.nameFilters
        onAccepted: document.locate(row, selectedFile)
    }

    FolderDialog {
        id: findFolderDialog
        title: i18nc("@title:window", "Find Missing Files In")
        currentFolder: preferences.musicFolder !== "" ? preferences.musicFolder : StandardPaths.writableLocation(StandardPaths.MusicLocation)
        onAccepted: {
            preferences.musicFolder = selectedFolder.toString();
            message.visible = false;
            document.findMissing(selectedFolder);
        }
    }

    // After "Locate…": also relink other missing tracks from the same folder?
    Kirigami.PromptDialog {
        id: relinkPrompt
        property bool answered: false
        property int count: 0
        property string from
        property string to
        title: i18nc("@title:dialog", "Relink Other Tracks?")
        subtitle: i18ncp("@info %2 and %3 are folders", "%1 other missing track was in %2 and is now in %3. Relink it too?", "%1 other missing tracks were in %2 and are now in %3. Relink them too?", count, from, to)
        standardButtons: Kirigami.Dialog.NoButton
        customFooterActions: [
            Kirigami.Action {
                text: i18ncp("@action:button", "Relink %1 More", "Relink %1 More", relinkPrompt.count)
                icon.name: "document-open-folder"
                onTriggered: relinkPrompt.answer(true)
            },
            Kirigami.Action {
                text: i18nc("@action:button", "Only This Track")
                onTriggered: relinkPrompt.answer(false)
            }
        ]

        function answer(alsoOthers: bool) {
            answered = true;
            document.finishLocate(alsoOthers);
            close();
        }

        // Closing it in another way (Escape) relinks only the located track.
        onClosed: {
            if (!answered) {
                answer(false);
            }
        }
    }

    FindMissingDialog {
        id: findDialog
        onRelinkChosen: choices => document.relinkFound(choices)
    }

    Kirigami.PromptDialog {
        id: savePrompt
        property var pending: null
        title: i18nc("@title:dialog", "Save Changes?")
        subtitle: i18nc("@info %1 is a file name", "“%1” has unsaved changes. Save them before closing it?", root.displayName)
        standardButtons: Kirigami.Dialog.Save | Kirigami.Dialog.Discard | Kirigami.Dialog.Cancel
        onAccepted: {
            const then = pending;
            pending = null;
            root.saveThen(then);
        }
        onDiscarded: {
            const then = pending;
            pending = null;
            close();
            then();
        }
        onRejected: pending = null
    }

    // ---- Window ----

    Instantiator {
        id: recentActions
        model: root.recentFiles
        delegate: Kirigami.Action {
            required property string modelData
            text: root.fileNameOf(modelData)
            tooltip: decodeURIComponent(modelData.replace(/^file:\/\//, ""))
            onTriggered: {
                const url = modelData;
                root.confirmDiscard(() => root.openUrl(url));
            }
        }
        onObjectAdded: openRecentAction.children = Array.from({ length: count }, (_, index) => objectAt(index)).filter(object => object)
        onObjectRemoved: openRecentAction.children = Array.from({ length: count }, (_, index) => objectAt(index)).filter(object => object)
    }

    globalDrawer: Kirigami.GlobalDrawer {
        isMenu: true
        actions: [
            Kirigami.Action {
                fromQAction: root.action("file_new")
            },
            Kirigami.Action {
                fromQAction: root.action("file_open")
            },
            Kirigami.Action {
                id: openRecentAction
                text: i18nc("@action", "Open Recent")
                icon.name: "document-open-recent"
                enabled: root.recentFiles.length > 0
            },
            Kirigami.Action {
                fromQAction: root.action("file_save")
            },
            Kirigami.Action {
                fromQAction: root.action("file_save_as")
            },
            Kirigami.Action {
                separator: true
            },
            Kirigami.Action {
                fromQAction: root.action("options_configure")
            },
            Kirigami.Action {
                fromQAction: root.action("options_configure_keybinding")
            },
            Kirigami.Action {
                fromQAction: root.action("open_about_page")
            },
            Kirigami.Action {
                fromQAction: root.action("file_quit")
            }
        ]
    }

    pageStack.initialPage: Kirigami.Page {
        id: page
        title: root.displayName
        globalToolBarStyle: Kirigami.ApplicationHeaderStyle.ToolBar
        padding: 0

        // Kirigami reloads the page header a few times while the page is set
        // up; actions present then make it log "Object or context destroyed
        // during incubation" for buttons it was still creating. So the
        // actions are handed over once the page is in place.
        property bool toolBarReady: false
        Component.onCompleted: Qt.callLater(() => toolBarReady = true)

        readonly property list<Kirigami.Action> toolBarActions: [
            Kirigami.Action {
                fromQAction: root.action("file_open")
                displayHint: Kirigami.DisplayHint.KeepVisible
            },
            Kirigami.Action {
                fromQAction: root.action("file_save")
                displayHint: Kirigami.DisplayHint.KeepVisible
            },
            Kirigami.Action {
                fromQAction: root.action("edit_undo")
                displayHint: Kirigami.DisplayHint.IconOnly
            },
            Kirigami.Action {
                fromQAction: root.action("edit_redo")
                displayHint: Kirigami.DisplayHint.IconOnly
            },
            Kirigami.Action {
                fromQAction: root.action("edit_add_files")
            },
            Kirigami.Action {
                fromQAction: root.action("edit_add_folder")
            },
            Kirigami.Action {
                fromQAction: root.action("edit_remove_tracks")
            },
            Kirigami.Action {
                fromQAction: root.action("edit_move_up")
                displayHint: Kirigami.DisplayHint.IconOnly
            },
            Kirigami.Action {
                fromQAction: root.action("edit_move_down")
                displayHint: Kirigami.DisplayHint.IconOnly
            },
            Kirigami.Action {
                fromQAction: root.action("edit_find_missing")
            },
            Kirigami.Action {
                fromQAction: root.action("edit_locate")
                displayHint: Kirigami.DisplayHint.AlwaysHide
            },
            Kirigami.Action {
                fromQAction: root.action("edit_refresh_metadata")
                displayHint: Kirigami.DisplayHint.AlwaysHide
            },
            Kirigami.Action {
                fromQAction: root.action("edit_make_relative")
                displayHint: Kirigami.DisplayHint.AlwaysHide
            },
            Kirigami.Action {
                fromQAction: root.action("edit_make_absolute")
                displayHint: Kirigami.DisplayHint.AlwaysHide
            },
            Kirigami.Action {
                fromQAction: root.action("view_check_files")
                displayHint: Kirigami.DisplayHint.AlwaysHide
            }
        ]

        actions: toolBarReady ? toolBarActions : []

        ColumnLayout {
            anchors.fill: parent
            spacing: 0

            Kirigami.InlineMessage {
                id: message
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.smallSpacing
                showCloseButton: true
                visible: false
            }

            RowLayout {
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.smallSpacing
                spacing: Kirigami.Units.smallSpacing

                QQC2.Label {
                    text: i18nc("@label:textbox", "Name:")
                }
                QQC2.TextField {
                    id: nameField
                    Layout.preferredWidth: Kirigami.Units.gridUnit * 16
                    placeholderText: i18nc("@info:placeholder", "Playlist name (optional)")
                    QQC2.ToolTip.text: i18nc("@info:tooltip", "Saved as #PLAYLIST: in M3U files and as the title in XSPF. Navidrome shows it as the playlist name.")
                    QQC2.ToolTip.visible: hovered
                    QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                    onEditingFinished: document.rename(text)
                }
                Item {
                    Layout.fillWidth: true
                }
                Kirigami.SearchField {
                    id: filterField
                    Layout.preferredWidth: Kirigami.Units.gridUnit * 14
                    placeholderText: i18nc("@info:placeholder", "Filter…")
                    onTextChanged: document.filterText = text
                    Keys.onEscapePressed: {
                        clear();
                        table.focusTable();
                    }
                    Keys.onDownPressed: table.focusTable()
                }
            }

            Kirigami.Separator {
                Layout.fillWidth: true
            }

            PlaylistTable {
                id: table
                Layout.fillWidth: true
                Layout.fillHeight: true
                document: document
                hiddenColumns: root.parseJson(settings.hiddenColumns, []).filter(key => typeof key === "string")
                columnWidths: root.parseJson(settings.columnWidths, {})

                onColumnLayoutEdited: {
                    settings.hiddenColumns = JSON.stringify(hiddenColumns);
                    settings.columnWidths = JSON.stringify(columnWidths);
                }
                onUrlsDropped: (urls, row) => root.addDroppedUrls(urls, row)
                onContextMenuRequested: rowMenu.popupFor(table.currentRow)
                onRowActivated: row => {
                    if (document.isMissing(row)) {
                        root.locate(row);
                    }
                }

                Kirigami.PlaceholderMessage {
                    anchors.centerIn: parent
                    width: parent.width - Kirigami.Units.gridUnit * 4
                    visible: table.count === 0 && !document.busy
                    icon.name: document.filtered ? "edit-none" : "view-media-playlist"
                    text: {
                        if (document.missingOnly && document.filterText === "") {
                            return i18nc("@info:placeholder", "No missing tracks");
                        }
                        if (document.filtered) {
                            return i18nc("@info:placeholder", "No tracks match the filter");
                        }
                        return document.fileUrl.toString() === "" ? i18nc("@info:placeholder", "No playlist open") : i18nc("@info:placeholder", "This playlist is empty");
                    }
                    explanation: document.filtered ? "" : i18nc("@info:placeholder", "Drop audio files or folders here, or open a playlist.")
                    helpfulAction: document.filtered ? null : openAction
                    Kirigami.Action {
                        id: openAction
                        fromQAction: root.action("file_open")
                    }
                }
            }
        }

        footer: QQC2.ToolBar {
            position: QQC2.ToolBar.Footer

            RowLayout {
                anchors.fill: parent
                spacing: Kirigami.Units.largeSpacing

                QQC2.Label {
                    text: i18ncp("@info:status", "%1 track", "%1 tracks", document.trackCount)
                }
                QQC2.Label {
                    visible: document.trackCount > 0
                    text: {
                        const total = table.formatDuration(document.totalSeconds);
                        return document.unknownDurations === 0 ? i18nc("@info:status %1 is a duration", "Total %1", total) : i18ncp("@info:status %2 is a duration", "Total %2 (%1 track without duration)", "Total %2 (%1 tracks without duration)", document.unknownDurations, total);
                    }
                }
                QQC2.Label {
                    visible: document.filtered
                    text: i18ncp("@info:status", "%1 shown", "%1 shown", table.count)
                }
                QQC2.Label {
                    visible: document.selectionCount > 0
                    text: i18ncp("@info:status", "%1 selected", "%1 selected", document.selectionCount)
                }
                QQC2.ToolButton {
                    visible: document.missingCount > 0
                    icon.name: "dialog-error"
                    text: i18ncp("@action:button", "%1 missing", "%1 missing", document.missingCount)
                    checkable: true
                    checked: document.missingOnly
                    onToggled: document.missingOnly = checked
                    QQC2.ToolTip.text: i18nc("@info:tooltip", "Show only tracks whose file is missing")
                    QQC2.ToolTip.visible: hovered
                    QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                }
                Item {
                    Layout.fillWidth: true
                }
                QQC2.BusyIndicator {
                    visible: document.busy
                    running: visible
                    Layout.preferredHeight: Kirigami.Units.iconSizes.small
                    Layout.preferredWidth: Kirigami.Units.iconSizes.small
                }
                QQC2.Label {
                    visible: document.busy
                    text: document.searching ? i18nc("@info:status", "Searching for missing files…") : i18nc("@info:status", "Reading tags…")
                }
                QQC2.ToolButton {
                    visible: document.searching
                    icon.name: "dialog-cancel"
                    text: i18nc("@action:button", "Stop")
                    onClicked: document.cancelSearch()
                }
            }
        }
    }

    // Starting the file manager or an application failed (KIO's message).
    Connections {
        target: root.application
        function onLaunchFailed(text: string) {
            root.showMessage(Kirigami.MessageType.Error, text);
        }
    }

    QQC2.Menu {
        id: rowMenu

        /// What "Show in Folder" and "Open With" act on, checked when the
        /// menu opens (Document.revealUrl and friends). Empty: disabled.
        property url revealUrl
        property bool revealSelects: false
        property url openUrl
        /// Applications for `openUrl` (App.applicationsFor).
        property var applications: []

        function popupFor(row: int) {
            revealUrl = document.revealUrl(row);
            revealSelects = document.revealSelects(row);
            openUrl = document.openWithUrl(row);
            applications = openUrl.toString() === "" ? [] : root.application.applicationsFor(openUrl);
            popup();
        }

        QQC2.MenuItem {
            action: Kirigami.Action {
                fromQAction: root.action("edit_remove_tracks")
            }
        }
        QQC2.MenuItem {
            action: Kirigami.Action {
                fromQAction: root.action("edit_move_up")
            }
        }
        QQC2.MenuItem {
            action: Kirigami.Action {
                fromQAction: root.action("edit_move_down")
            }
        }
        QQC2.MenuSeparator {}
        QQC2.MenuItem {
            action: Kirigami.Action {
                fromQAction: root.action("edit_locate")
            }
        }
        QQC2.MenuItem {
            action: Kirigami.Action {
                fromQAction: root.action("edit_refresh_metadata")
            }
        }
        QQC2.MenuItem {
            icon.name: "document-open-folder"
            text: i18nc("@action:inmenu", "Show in Folder")
            enabled: rowMenu.revealUrl.toString() !== ""
            onTriggered: root.application.showInFileManager(rowMenu.revealUrl, rowMenu.revealSelects)
        }
        QQC2.Menu {
            id: openWithMenu

            title: i18nc("@title:menu", "Open With")
            icon.name: "system-run"
            enabled: rowMenu.applications.length > 0

            Instantiator {
                model: rowMenu.applications
                delegate: QQC2.MenuItem {
                    required property var modelData
                    text: modelData.name
                    // A desktop file's Icon= is an icon name or a file path.
                    icon.name: modelData.icon.startsWith("/") ? "" : modelData.icon
                    icon.source: modelData.icon.startsWith("/") ? "file://" + modelData.icon : ""
                    onTriggered: root.application.openWith(modelData.id, rowMenu.openUrl)
                }
                onObjectAdded: (index, object) => openWithMenu.insertItem(index, object)
                onObjectRemoved: (index, object) => openWithMenu.removeItem(object)
            }
        }
        QQC2.MenuSeparator {}
        QQC2.MenuItem {
            action: Kirigami.Action {
                fromQAction: root.action("edit_make_relative")
            }
        }
        QQC2.MenuItem {
            action: Kirigami.Action {
                fromQAction: root.action("edit_make_absolute")
            }
        }
    }
}
