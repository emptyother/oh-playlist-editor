// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

import QtQuick
import org.kde.kirigami as Kirigami
import org.kde.coreaddons as Core
import org.kde.kirigamiaddons.statefulapp as StatefulApp
import io.github.emptyother.oh_playlist_editor

// `application` (our AbstractKirigamiApplication subclass from cpp/app.h) is
// set by main.cpp through QQmlApplicationEngine::setInitialProperties().
StatefulApp.StatefulWindow {
    id: root

    windowName: "Main"
    minimumWidth: Kirigami.Units.gridUnit * 30
    minimumHeight: Kirigami.Units.gridUnit * 20

    title: {
        const name = playlist.fileName === "" ? i18nc("@title:window", "Untitled") : playlist.fileName;
        const marked = playlist.modified ? i18nc("@title:window %1 is a file name", "%1 [modified]", name) : name;
        return i18nc("@title:window %1 is the playlist, %2 the application name", "%1 — %2", marked, Core.AboutData.displayName);
    }

    Document {
        id: playlist
    }

    globalDrawer: Kirigami.GlobalDrawer {
        isMenu: true
        actions: [
            Kirigami.Action {
                fromQAction: root.application.action("options_configure_keybinding")
            },
            Kirigami.Action {
                fromQAction: root.application.action("open_about_page")
            },
            Kirigami.Action {
                fromQAction: root.application.action("file_quit")
            }
        ]
    }

    pageStack.initialPage: Kirigami.Page {
        title: i18nc("@title", "Playlist")

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.gridUnit * 4
            icon.name: "view-media-playlist"
            text: i18nc("@info:placeholder", "No playlist open")
        }
    }
}
