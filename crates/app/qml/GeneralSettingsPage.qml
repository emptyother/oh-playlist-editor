// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtCore
import QtQuick
import QtQuick.Dialogs
import org.kde.kirigamiaddons.formcard as FormCard

// The "General" page of the settings window. `preferences` is the Settings
// object in Main.qml; changes apply at once.
FormCard.FormCardPage {
    id: page

    required property var preferences

    title: i18nc("@title:window", "General")

    FormCard.FormHeader {
        title: i18nc("@title:group", "Paths of Added Tracks")
    }
    FormCard.FormCard {
        FormCard.FormRadioDelegate {
            text: i18nc("@option:radio", "Relative to the playlist (recommended)")
            description: i18nc("@info", "For example ../Artist/Album/01 Song.flac. The playlist keeps working when the music and playlists move together, and Navidrome can read it.")
            checked: page.preferences.relativePaths
            onToggled: {
                if (checked) {
                    page.preferences.relativePaths = true;
                }
            }
        }
        FormCard.FormDelegateSeparator {}
        FormCard.FormRadioDelegate {
            text: i18nc("@option:radio", "Absolute")
            description: i18nc("@info", "For example /home/user/Music/Artist/Album/01 Song.flac.")
            checked: !page.preferences.relativePaths
            onToggled: {
                if (checked) {
                    page.preferences.relativePaths = false;
                }
            }
        }
    }
    FormCard.FormSectionText {
        text: i18nc("@info", "Tracks already in a playlist keep the kind of path they have. To change them, select them and use Make Path Relative or Make Path Absolute.")
    }

    FormCard.FormHeader {
        title: i18nc("@title:group", "M3U Files")
    }
    FormCard.FormCard {
        FormCard.FormSwitchDelegate {
            text: i18nc("@option:check", "Keep the original encoding")
            description: i18nc("@info", "Older .m3u files are often in Windows-1252. When this is off, they are saved as UTF-8, which Navidrome and most players expect. .m3u8 files are always UTF-8.")
            checked: page.preferences.keepEncoding
            onToggled: page.preferences.keepEncoding = checked
        }
    }

    FormCard.FormHeader {
        title: i18nc("@title:group", "Music Folder")
    }
    FormCard.FormCard {
        FormCard.FormButtonDelegate {
            icon.name: "folder-music"
            text: page.preferences.musicFolder === "" ? i18nc("@action:button", "Choose…") : decodeURIComponent(page.preferences.musicFolder.replace(/^file:\/\//, ""))
            description: page.preferences.musicFolder === "" ? i18nc("@info", "No folder chosen") : i18nc("@info", "Click to choose another folder")
            onClicked: folderDialog.open()
        }
        FormCard.FormDelegateSeparator {
            visible: clearButton.visible
        }
        FormCard.FormButtonDelegate {
            id: clearButton
            visible: page.preferences.musicFolder !== ""
            icon.name: "edit-clear"
            text: i18nc("@action:button", "Forget the Music Folder")
            onClicked: page.preferences.musicFolder = ""
        }
    }
    FormCard.FormSectionText {
        text: i18nc("@info", "Find Missing Files searches this folder. Tracks outside it are marked with a warning, because Navidrome only plays files from its music folder.")
    }

    FolderDialog {
        id: folderDialog
        title: i18nc("@title:window", "Choose the Music Folder")
        currentFolder: page.preferences.musicFolder !== "" ? page.preferences.musicFolder : StandardPaths.writableLocation(StandardPaths.MusicLocation)
        onAccepted: page.preferences.musicFolder = selectedFolder.toString()
    }
}
