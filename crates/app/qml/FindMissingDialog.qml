// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import io.github.emptyother.oh_playlist_editor

// Results of "Find Missing Files": one row per missing track that has
// candidates. A track with one candidate is ticked; a track with several is
// only relinked after the user picks one.
Kirigami.Dialog {
    id: dialog

    /// `choices[i]` is the chosen candidate of result `i`, or -1.
    signal relinkChosen(var choices)

    /// Parsed `Document.searchFinished` results.
    property var results: []
    property var choices: []
    /// Number of missing tracks searched for.
    property int searched: 0
    readonly property int chosenCount: choices.filter(choice => choice >= 0).length

    function show(found: var, searchedCount: int) {
        results = found;
        choices = found.map(result => result.candidates.length === 1 ? 0 : -1);
        searched = searchedCount;
        open();
    }

    function setChoice(index: int, choice: int) {
        const next = choices.slice();
        next[index] = choice;
        choices = next;
    }

    function kindText(kind: int): string {
        switch (kind) {
        case Document.SameFileName:
            return i18nc("@info how a file was found", "same file name");
        case Document.SameNameOtherFormat:
            return i18nc("@info how a file was found", "same name, other format");
        case Document.SameTags:
            return i18nc("@info how a file was found", "same artist and title");
        }
        return "";
    }

    title: i18nc("@title:dialog", "Found Missing Tracks")
    preferredWidth: Kirigami.Units.gridUnit * 44
    padding: 0
    standardButtons: Kirigami.Dialog.Cancel
    customFooterActions: [
        Kirigami.Action {
            text: i18ncp("@action:button", "Relink %1 Track", "Relink %1 Tracks", dialog.chosenCount)
            icon.name: "document-open-folder"
            enabled: dialog.chosenCount > 0
            onTriggered: {
                dialog.relinkChosen(dialog.choices);
                dialog.close();
            }
        }
    ]

    ListView {
        id: list
        implicitHeight: contentHeight
        model: dialog.results
        clip: true

        header: QQC2.Label {
            width: ListView.view.width
            padding: Kirigami.Units.largeSpacing
            wrapMode: Text.Wrap
            text: {
                const summary = i18ncp("@info", "Found files for %1 of %2 missing tracks.", "Found files for %1 of %2 missing tracks.", dialog.results.length, dialog.searched);
                const several = dialog.results.some(result => result.candidates.length > 1);
                return several ? summary + " " + i18nc("@info", "Tracks with more than one possible file are relinked only after you choose one.") : summary;
            }
        }

        delegate: ColumnLayout {
            id: item

            required property var modelData
            required property int index
            readonly property int choice: dialog.choices[index] ?? -1
            readonly property bool several: modelData.candidates.length > 1

            width: ListView.view.width
            spacing: 0

            Kirigami.Separator {
                Layout.fillWidth: true
            }

            RowLayout {
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.largeSpacing
                spacing: Kirigami.Units.largeSpacing

                QQC2.CheckBox {
                    checked: item.choice >= 0
                    enabled: !item.several || combo.currentIndex >= 0
                    onToggled: dialog.setChoice(item.index, checked ? Math.max(combo.currentIndex, 0) : -1)
                    Accessible.name: i18nc("@action:button", "Relink %1", item.modelData.title)
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: Kirigami.Units.smallSpacing

                    QQC2.Label {
                        Layout.fillWidth: true
                        text: item.modelData.artist === "" ? item.modelData.title : i18nc("@info %1 artist, %2 title", "%1 – %2", item.modelData.artist, item.modelData.title)
                        textFormat: Text.PlainText
                        font.weight: Font.DemiBold
                        elide: Text.ElideRight
                    }
                    QQC2.Label {
                        Layout.fillWidth: true
                        text: i18nc("@info %1 is the old path", "Was: %1", item.modelData.old)
                        textFormat: Text.PlainText
                        elide: Text.ElideMiddle
                        color: Kirigami.Theme.disabledTextColor
                    }
                    QQC2.Label {
                        Layout.fillWidth: true
                        visible: !item.several
                        text: i18nc("@info %1 is a path, %2 how it was found", "Now: %1 (%2)", item.modelData.candidates[0].shown, dialog.kindText(item.modelData.candidates[0].kind))
                        textFormat: Text.PlainText
                        elide: Text.ElideMiddle
                    }
                    QQC2.ComboBox {
                        id: combo
                        Layout.fillWidth: true
                        visible: item.several
                        model: item.modelData.candidates.map(candidate => i18nc("@item:inlistbox %1 is a path, %2 how it was found", "%1 (%2)", candidate.shown, dialog.kindText(candidate.kind)))
                        currentIndex: -1
                        displayText: currentIndex < 0 ? i18ncp("@item:inlistbox", "Choose from %1 file…", "Choose from %1 files…", count) : currentText
                        onActivated: index => dialog.setChoice(item.index, index)
                    }
                }
            }
        }
    }
}
