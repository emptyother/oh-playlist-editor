// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami
import io.github.emptyother.oh_playlist_editor

// The playlist as a table. A ListView rather than Kirigami Addons'
// ListTableView, which creates every row up front: this one only creates
// the visible rows, and supports keyboard selection, dragging rows to move
// them and dropping files from Dolphin.
//
// Selection lives in the Document (per entry), so it follows rows when
// they move. `anchorRow` is the start of Shift selections.
Item {
    id: table

    required property Document document
    /// Keys of hidden columns.
    property var hiddenColumns: []
    /// Column widths in pixels by key; columns not listed use their default.
    property var columnWidths: ({})

    /// Files were dropped from outside, to be inserted before `row` (-1 for
    /// the end).
    signal urlsDropped(var urls, int row)
    /// The user changed `hiddenColumns` or `columnWidths`.
    signal columnLayoutEdited
    signal contextMenuRequested
    /// Double-click or Return on a row.
    signal rowActivated(int row)

    property int anchorRow: 0
    readonly property alias count: list.count
    readonly property alias currentRow: list.currentIndex
    readonly property real rowHeight: Kirigami.Units.gridUnit + Kirigami.Units.smallSpacing * 2

    // `sort` is a Document.Column value, or -1 if the column can't be sorted.
    readonly property var columns: [
        { key: "status", title: "", menuTitle: i18nc("@item:inmenu column", "File Status"), width: 1.5, align: Text.AlignHCenter, sort: Document.StatusColumn, hideable: true },
        { key: "number", title: i18nc("@title:column track position", "#"), menuTitle: i18nc("@item:inmenu column", "Position"), width: 3, align: Text.AlignRight, sort: -1, hideable: true },
        { key: "artist", title: i18nc("@title:column", "Artist"), menuTitle: i18nc("@item:inmenu column", "Artist"), width: 10, align: Text.AlignLeft, sort: Document.ArtistColumn, hideable: true },
        { key: "title", title: i18nc("@title:column", "Title"), menuTitle: i18nc("@item:inmenu column", "Title"), width: 12, align: Text.AlignLeft, sort: Document.TitleColumn, hideable: false },
        { key: "album", title: i18nc("@title:column", "Album"), menuTitle: i18nc("@item:inmenu column", "Album"), width: 10, align: Text.AlignLeft, sort: Document.AlbumColumn, hideable: true },
        { key: "duration", title: i18nc("@title:column", "Duration"), menuTitle: i18nc("@item:inmenu column", "Duration"), width: 4, align: Text.AlignRight, sort: Document.DurationColumn, hideable: true },
        { key: "path", title: i18nc("@title:column", "Path"), menuTitle: i18nc("@item:inmenu column", "Path"), width: 12, align: Text.AlignLeft, sort: Document.PathColumn, hideable: true }
    ]
    readonly property var shownColumns: columns.filter(column => !hiddenColumns.includes(column.key))
    readonly property real minimumColumnWidth: Kirigami.Units.gridUnit * 2

    // Pixel widths of the shown columns; the last one takes the free space.
    readonly property var widths: {
        const result = shownColumns.map(column => columnWidths[column.key] ?? column.width * Kirigami.Units.gridUnit);
        if (result.length > 0) {
            const others = result.slice(0, -1).reduce((sum, width) => sum + width, 0);
            result[result.length - 1] = Math.max(result[result.length - 1], list.width - others);
        }
        return result;
    }
    readonly property real totalWidth: widths.reduce((sum, width) => sum + width, 0)

    // The column of the last sort, shown in the header while that sort is
    // the most recent edit.
    property int sortedColumn: -1
    property bool sortDescending: false
    readonly property bool sortShown: document.undoKind === Document.SortTracks

    /// Whether a `Document.FileStatus` means the file cannot be used.
    function isMissing(status: int): bool {
        return status === Document.Missing || status === Document.NotAFile || status === Document.Unreadable || status === Document.Unresolvable;
    }

    /// Tooltip of the status column.
    function statusText(status: int, outsideLibrary: bool, relativeImpossible: bool): string {
        const notes = [];
        switch (status) {
        case Document.Missing:
            notes.push(i18nc("@info:tooltip", "The file does not exist."));
            break;
        case Document.NotAFile:
            notes.push(i18nc("@info:tooltip", "This is a folder, not a file."));
            break;
        case Document.Unreadable:
            notes.push(i18nc("@info:tooltip", "The file cannot be read."));
            break;
        case Document.Unresolvable:
            notes.push(i18nc("@info:tooltip", "This path is from another system (such as Windows) and cannot be found here."));
            break;
        case Document.Remote:
            notes.push(i18nc("@info:tooltip", "A web address; it is not checked."));
            break;
        }
        if (outsideLibrary) {
            notes.push(i18nc("@info:tooltip", "Outside the music folder: Navidrome will skip this track."));
        }
        if (relativeImpossible) {
            notes.push(i18nc("@info:tooltip", "On another drive than the playlist, so it is saved with an absolute path."));
        }
        return notes.join("\n");
    }

    function statusIcon(status: int, outsideLibrary: bool, relativeImpossible: bool): string {
        if (isMissing(status)) {
            return "dialog-error";
        }
        if (outsideLibrary || relativeImpossible) {
            return "dialog-warning";
        }
        return status === Document.Remote ? "globe" : "";
    }

    function formatDuration(seconds: int): string {
        if (seconds < 0) {
            return "";
        }
        const hours = Math.floor(seconds / 3600);
        const minutes = Math.floor(seconds % 3600 / 60);
        const rest = String(seconds % 60).padStart(2, "0");
        return hours > 0 ? `${hours}:${String(minutes).padStart(2, "0")}:${rest}` : `${minutes}:${rest}`;
    }

    function sortBy(column: int) {
        sortDescending = sortShown && sortedColumn === column ? !sortDescending : false;
        sortedColumn = column;
        document.sortByColumn(column, sortDescending);
    }

    function setColumnHidden(key: string, hidden: bool) {
        const others = hiddenColumns.filter(other => other !== key);
        hiddenColumns = hidden ? others.concat([key]) : others;
        columnLayoutEdited();
    }

    function setColumnWidth(key: string, width: real) {
        const widths = Object.assign({}, columnWidths);
        widths[key] = Math.round(width);
        columnWidths = widths;
    }

    /// Makes `row` the current row and scrolls to it.
    function showRow(row: int) {
        if (row >= 0 && row < list.count) {
            list.currentIndex = row;
            list.positionViewAtIndex(row, ListView.Contain);
        }
    }

    function focusTable() {
        list.forceActiveFocus();
    }

    /// The row a drop at `y` (in this item) goes before.
    function dropRow(y: real): int {
        const contentY = y + list.contentY;
        const row = list.indexAt(list.contentX + 1, contentY);
        if (row < 0) {
            return contentY < list.originY + list.headerItem.height ? 0 : list.count;
        }
        const item = list.itemAtIndex(row);
        return item && contentY > item.y + item.height / 2 ? row + 1 : row;
    }

    QQC2.ScrollView {
        id: scrollView
        anchors.fill: parent

        ListView {
            id: list

            model: table.document
            clip: true
            focus: true
            activeFocusOnTab: true
            keyNavigationEnabled: false
            boundsBehavior: Flickable.StopAtBounds
            contentWidth: table.totalWidth
            flickableDirection: Flickable.AutoFlickIfNeeded
            reuseItems: true
            currentIndex: -1
            headerPositioning: ListView.OverlayHeader

            Accessible.role: Accessible.Table
            Accessible.name: i18nc("@info:whatsthis", "Playlist")

            header: Rectangle {
                id: header
                z: 2
                width: Math.max(list.width, table.totalWidth)
                height: table.rowHeight
                Kirigami.Theme.colorSet: Kirigami.Theme.Header
                Kirigami.Theme.inherit: false
                color: Kirigami.Theme.backgroundColor

                Row {
                    Repeater {
                        model: table.shownColumns

                        delegate: Item {
                            id: headerCell
                            required property var modelData
                            required property int index
                            readonly property bool sorted: table.sortShown && modelData.sort === table.sortedColumn

                            width: table.widths[index] ?? 0
                            height: header.height

                            QQC2.Label {
                                anchors.fill: parent
                                anchors.rightMargin: sortIcon.visible ? sortIcon.width + Kirigami.Units.smallSpacing : 0
                                leftPadding: Kirigami.Units.smallSpacing
                                rightPadding: Kirigami.Units.smallSpacing
                                text: headerCell.modelData.title
                                font.weight: Font.DemiBold
                                elide: Text.ElideRight
                                horizontalAlignment: headerCell.modelData.align
                                verticalAlignment: Text.AlignVCenter
                            }

                            Kirigami.Icon {
                                id: sortIcon
                                visible: headerCell.sorted
                                anchors.right: parent.right
                                anchors.rightMargin: Kirigami.Units.smallSpacing
                                anchors.verticalCenter: parent.verticalCenter
                                implicitWidth: Kirigami.Units.iconSizes.small
                                implicitHeight: Kirigami.Units.iconSizes.small
                                source: table.sortDescending ? "view-sort-descending" : "view-sort-ascending"
                            }

                            MouseArea {
                                anchors.fill: parent
                                acceptedButtons: Qt.LeftButton | Qt.RightButton
                                hoverEnabled: true
                                cursorShape: headerCell.modelData.sort >= 0 ? Qt.PointingHandCursor : Qt.ArrowCursor
                                QQC2.ToolTip.visible: containsMouse && headerCell.modelData.sort >= 0
                                QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                                QQC2.ToolTip.text: i18nc("@info:tooltip", "Click to sort the playlist by this column")
                                onClicked: mouse => {
                                    if (mouse.button === Qt.RightButton) {
                                        columnMenu.popup();
                                    } else if (headerCell.modelData.sort >= 0) {
                                        table.sortBy(headerCell.modelData.sort);
                                    }
                                }
                            }

                            Kirigami.Separator {
                                anchors.right: parent.right
                                anchors.verticalCenter: parent.verticalCenter
                                height: parent.height * 0.6
                            }

                            // Resize handle; the last column fills the rest.
                            MouseArea {
                                visible: headerCell.index < table.shownColumns.length - 1
                                width: Kirigami.Units.smallSpacing * 2
                                height: parent.height
                                anchors.right: parent.right
                                anchors.rightMargin: -width / 2
                                cursorShape: Qt.SplitHCursor
                                property real startX
                                property real startWidth
                                onPressed: mouse => {
                                    startX = mapToItem(table, mouse.x, 0).x;
                                    startWidth = table.widths[headerCell.index];
                                }
                                onPositionChanged: mouse => {
                                    const x = mapToItem(table, mouse.x, 0).x;
                                    table.setColumnWidth(headerCell.modelData.key, Math.max(table.minimumColumnWidth, startWidth + x - startX));
                                }
                                onReleased: table.columnLayoutEdited()
                            }
                        }
                    }
                }

                Kirigami.Separator {
                    anchors.bottom: parent.bottom
                    width: parent.width
                }
            }

            delegate: Rectangle {
                id: rowItem

                required property int index
                required property int number
                required property string artist
                required property string title
                required property string album
                required property int duration
                required property string path
                required property bool selected
                required property int status
                required property bool outsideLibrary
                required property bool relativeImpossible
                readonly property bool current: ListView.isCurrentItem
                readonly property bool missing: table.isMissing(status)

                width: Math.max(list.width, table.totalWidth)
                height: table.rowHeight
                color: selected ? Kirigami.Theme.highlightColor : (index % 2 === 1 ? Kirigami.Theme.alternateBackgroundColor : Kirigami.Theme.backgroundColor)

                function value(key: string): string {
                    switch (key) {
                    case "number":
                        return String(number);
                    case "duration":
                        return table.formatDuration(duration);
                    case "status":
                        return "";
                    default:
                        return rowItem[key];
                    }
                }

                Rectangle {
                    anchors.fill: parent
                    visible: mouseArea.containsMouse && !rowItem.selected
                    color: Kirigami.Theme.hoverColor
                    opacity: 0.2
                }

                // Keyboard focus marker.
                Rectangle {
                    anchors.fill: parent
                    visible: rowItem.current && list.activeFocus
                    color: "transparent"
                    border.width: 1
                    border.color: Kirigami.Theme.focusColor
                }

                Row {
                    Repeater {
                        model: table.shownColumns

                        delegate: QQC2.Label {
                            id: cell
                            required property var modelData
                            required property int index
                            readonly property bool numeric: modelData.key === "number" || modelData.key === "duration"
                            readonly property bool statusCell: modelData.key === "status"
                            // The row's MouseArea is on top, so hover is
                            // worked out from its position.
                            readonly property bool hovered: mouseArea.containsMouse && mouseArea.mouseX >= x && mouseArea.mouseX < x + width
                            readonly property string toolTip: statusCell ? table.statusText(rowItem.status, rowItem.outsideLibrary, rowItem.relativeImpossible) : (truncated ? text : "")

                            width: table.widths[index] ?? 0
                            height: rowItem.height
                            leftPadding: Kirigami.Units.smallSpacing
                            rightPadding: Kirigami.Units.smallSpacing
                            text: rowItem.value(modelData.key)
                            textFormat: Text.PlainText
                            elide: modelData.key === "path" ? Text.ElideMiddle : Text.ElideRight
                            horizontalAlignment: modelData.align
                            verticalAlignment: Text.AlignVCenter
                            font.features: numeric ? { "tnum": 1 } : {}
                            color: {
                                if (rowItem.selected) {
                                    return Kirigami.Theme.highlightedTextColor;
                                }
                                if (rowItem.missing && modelData.key !== "number") {
                                    return Kirigami.Theme.negativeTextColor;
                                }
                                return modelData.key === "number" ? Kirigami.Theme.disabledTextColor : Kirigami.Theme.textColor;
                            }

                            Kirigami.Icon {
                                visible: cell.statusCell && source !== ""
                                anchors.centerIn: parent
                                implicitWidth: Kirigami.Units.iconSizes.small
                                implicitHeight: Kirigami.Units.iconSizes.small
                                source: cell.statusCell ? table.statusIcon(rowItem.status, rowItem.outsideLibrary, rowItem.relativeImpossible) : ""
                            }

                            QQC2.ToolTip.visible: hovered && toolTip !== ""
                            QQC2.ToolTip.delay: Kirigami.Units.toolTipDelay
                            QQC2.ToolTip.text: toolTip
                        }
                    }
                }

                MouseArea {
                    id: mouseArea
                    anchors.fill: parent
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    hoverEnabled: true
                    drag.target: table.document.filtered ? null : dragProxy
                    drag.axis: Drag.YAxis

                    // A press on a selected row might start a drag of the
                    // whole selection, so "select only this row" waits for
                    // the release.
                    property bool selectOnRelease: false
                    readonly property bool dragging: drag.active

                    onDraggingChanged: {
                        if (dragging) {
                            selectOnRelease = false;
                            dragProxy.Drag.active = true;
                        } else if (dragProxy.Drag.active) {
                            dragProxy.Drag.drop();
                            dragProxy.Drag.active = false;
                        }
                    }

                    onPressed: mouse => {
                        list.forceActiveFocus();
                        list.currentIndex = rowItem.index;
                        const position = mapToItem(table, mouse.x, mouse.y);
                        dragProxy.x = position.x;
                        dragProxy.y = position.y;

                        const doc = table.document;
                        if (mouse.button === Qt.RightButton) {
                            if (!rowItem.selected) {
                                doc.selectOnly(rowItem.index);
                                table.anchorRow = rowItem.index;
                            }
                            return;
                        }
                        if (mouse.modifiers & Qt.ShiftModifier) {
                            doc.selectRange(table.anchorRow, rowItem.index, mouse.modifiers & Qt.ControlModifier);
                            return;
                        }
                        table.anchorRow = rowItem.index;
                        if (mouse.modifiers & Qt.ControlModifier) {
                            doc.toggleSelected(rowItem.index);
                        } else if (rowItem.selected) {
                            selectOnRelease = true;
                        } else {
                            doc.selectOnly(rowItem.index);
                        }
                    }
                    onReleased: {
                        if (selectOnRelease) {
                            table.document.selectOnly(rowItem.index);
                        }
                        selectOnRelease = false;
                    }
                    onClicked: mouse => {
                        if (mouse.button === Qt.RightButton) {
                            table.contextMenuRequested();
                        }
                    }
                    onDoubleClicked: mouse => {
                        if (mouse.button === Qt.LeftButton) {
                            table.rowActivated(rowItem.index);
                        }
                    }
                }
            }

            Keys.onPressed: event => {
                if (event.modifiers & Qt.AltModifier) {
                    return;
                }
                const doc = table.document;
                const shift = event.modifiers & Qt.ShiftModifier;
                const control = event.modifiers & Qt.ControlModifier;
                const page = Math.max(1, Math.floor(list.height / table.rowHeight) - 2);
                let row = Math.max(list.currentIndex, 0);
                switch (event.key) {
                case Qt.Key_Up:
                    row = list.currentIndex < 0 ? 0 : Math.max(0, row - 1);
                    break;
                case Qt.Key_Down:
                    row = list.currentIndex < 0 ? 0 : Math.min(list.count - 1, row + 1);
                    break;
                case Qt.Key_PageUp:
                    row = Math.max(0, row - page);
                    break;
                case Qt.Key_PageDown:
                    row = Math.min(list.count - 1, row + page);
                    break;
                case Qt.Key_Home:
                    row = 0;
                    break;
                case Qt.Key_End:
                    row = list.count - 1;
                    break;
                case Qt.Key_Space:
                    if (list.currentIndex >= 0) {
                        if (control) {
                            doc.toggleSelected(list.currentIndex);
                        } else {
                            doc.selectOnly(list.currentIndex);
                        }
                        table.anchorRow = list.currentIndex;
                    }
                    event.accepted = true;
                    return;
                case Qt.Key_Return:
                case Qt.Key_Enter:
                    if (list.currentIndex >= 0) {
                        table.rowActivated(list.currentIndex);
                    }
                    event.accepted = true;
                    return;
                case Qt.Key_Menu:
                    table.contextMenuRequested();
                    event.accepted = true;
                    return;
                default:
                    return;
                }
                event.accepted = true;
                if (list.count === 0) {
                    return;
                }
                table.showRow(row);
                if (shift) {
                    doc.selectRange(table.anchorRow, row, control);
                } else if (!control) {
                    doc.selectOnly(row);
                    table.anchorRow = row;
                }
            }
        }
    }

    // What is dragged when rows are moved. The row's MouseArea moves it with
    // the pointer; the DropArea below receives it.
    Item {
        id: dragProxy
        width: 1
        height: 1
        Drag.keys: ["application/x-oh-playlist-editor-rows"]
        Drag.hotSpot.x: 0
        Drag.hotSpot.y: 0

        QQC2.Label {
            visible: dragProxy.Drag.active
            x: Kirigami.Units.gridUnit
            y: -height / 2
            padding: Kirigami.Units.smallSpacing
            text: i18ncp("@info drag label", "%1 track", "%1 tracks", table.document.selectionCount)
            color: Kirigami.Theme.highlightedTextColor
            background: Rectangle {
                color: Kirigami.Theme.highlightColor
                radius: Kirigami.Units.cornerRadius
            }
        }
    }

    DropArea {
        id: dropArea
        anchors.fill: parent
        keys: ["text/uri-list", "application/x-oh-playlist-editor-rows"]

        // Insertion point while dragging, or -1.
        property int row: -1
        readonly property bool internal: drag.source === dragProxy

        function update(y: real) {
            row = table.document.filtered ? -1 : table.dropRow(y);
            scrollTimer.direction = y < table.rowHeight * 2 ? -1 : (y > height - table.rowHeight * 1.5 ? 1 : 0);
        }

        onEntered: drag => {
            if (!internal && !drag.hasUrls) {
                drag.accepted = false;
                return;
            }
            drag.accept(internal ? Qt.MoveAction : Qt.CopyAction);
            update(drag.y);
        }
        onPositionChanged: drag => update(drag.y)
        onExited: {
            row = -1;
            scrollTimer.direction = 0;
        }
        onDropped: drop => {
            const target = row;
            row = -1;
            scrollTimer.direction = 0;
            if (drop.source === dragProxy) {
                table.document.moveSelected(target);
                drop.accept(Qt.MoveAction);
            } else if (drop.hasUrls) {
                table.urlsDropped(drop.urls, target);
                drop.accept(Qt.CopyAction);
            }
        }

        // Insertion marker.
        Rectangle {
            visible: dropArea.containsDrag && dropArea.row >= 0
            width: parent.width
            height: 2
            color: Kirigami.Theme.highlightColor
            y: {
                if (dropArea.row < 0 || list.count === 0) {
                    return table.rowHeight;
                }
                const item = list.itemAtIndex(Math.min(dropArea.row, list.count - 1));
                if (!item) {
                    return -height;
                }
                const top = dropArea.row < list.count ? item.y : item.y + item.height;
                return top - list.contentY - height / 2;
            }
        }

        // Scrolls while dragging near the top or bottom edge.
        Timer {
            id: scrollTimer
            property int direction: 0
            interval: 30
            repeat: true
            running: direction !== 0 && dropArea.containsDrag
            onTriggered: {
                const step = table.rowHeight / 2 * direction;
                const top = list.originY;
                const bottom = list.originY + list.contentHeight - list.height;
                list.contentY = Math.max(top, Math.min(bottom, list.contentY + step));
            }
        }
    }

    QQC2.Menu {
        id: columnMenu

        Instantiator {
            model: table.columns
            delegate: QQC2.MenuItem {
                required property var modelData
                text: modelData.menuTitle
                checkable: true
                checked: !table.hiddenColumns.includes(modelData.key)
                enabled: modelData.hideable
                onToggled: table.setColumnHidden(modelData.key, !checked)
            }
            onObjectAdded: (index, object) => columnMenu.insertItem(index, object)
            onObjectRemoved: (index, object) => columnMenu.removeItem(object)
        }
    }
}
