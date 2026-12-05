// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Templates "list", "media-browse" and "search": sections of rows or tiles,
// header and floating actions, pages fetched while scrolling. On wide
// displays rows with a preview show it beside the list.
Item {
    id: list
    property var view
    readonly property var c: view.content
    readonly property bool grid: c.layout === "grid"
    readonly property bool search: c.type === "search"
    readonly property var sections: c.sections || []
    readonly property var entries: {
        const out = [];
        for (const s of sections) {
            if (s.title)
                out.push({ header: true, title: s.title });
            for (const r of s.rows)
                out.push({ header: false, row: r });
        }
        return out;
    }
    readonly property int rowCount: {
        let n = 0;
        for (const s of sections)
            n += s.rows.length;
        return n;
    }
    readonly property bool hasPreview: {
        for (const s of sections)
            for (const r of s.rows)
                if (r.preview)
                    return true;
        return false;
    }
    readonly property bool split: !grid && hasPreview && width > Theme.px(1300)
    property string selectedId: ""
    property string previewPath: ""
    property var previewScreen: null

    function tap(row) {
        if (split && row.preview) {
            select(row);
            return;
        }
        view.tapRow(row);
    }
    function select(row) {
        selectedId = row.id;
        if (row.preview === previewPath)
            return;
        closePreview();
        previewPath = row.preview;
        previewScreen = carApps.open(view.screen.appId, row.preview);
    }
    function closePreview() {
        if (previewScreen)
            carApps.close(previewScreen);
        previewScreen = null;
        previewPath = "";
    }
    function more() {
        if (c.paged && !c.paged.end)
            view.screen.loadMore();
    }
    onSplitChanged: if (!split) { closePreview(); selectedId = ""; }
    Component.onDestruction: closePreview()
    Connections {
        target: carApps
        function onReset() { list.previewScreen = null; list.previewPath = ""; }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: Theme.px(16)

        // Search field: opens the text input of the host.
        Rectangle {
            Layout.fillWidth: true
            visible: list.search
            implicitHeight: Theme.px(88)
            radius: height / 2
            color: fieldTap.pressed ? Theme.chip : Theme.surface
            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: Theme.px(30)
                anchors.rightMargin: Theme.px(30)
                spacing: Theme.px(16)
                CarIcon { source: "search"; size: 36; color: Theme.muted }
                Text {
                    Layout.fillWidth: true
                    text: list.c.query || list.c.hint || i18nc("@info:placeholder", "Search")
                    textFormat: Text.PlainText
                    color: list.c.query ? Theme.text : Theme.muted
                    font.pixelSize: Theme.px(28)
                    elide: Text.ElideRight
                }
            }
            TapHandler {
                id: fieldTap
                gesturePolicy: TapHandler.ReleaseWithinBounds
                onTapped: list.view.action(list.view.screen, { id: "", title: list.c.hint || list.c.title,
                                                               input: { field: list.c.field, prompt: list.c.hint || list.c.title, confirm: false } }, "")
            }
        }

        // Header actions, unless the container shows them.
        RowLayout {
            Layout.alignment: Qt.AlignRight
            visible: !list.view.actionsOutside && (list.c.actions || []).length > 0
            spacing: Theme.px(14)
            Repeater {
                model: list.c.actions || []
                delegate: CarButton {
                    required property var modelData
                    icon: modelData.icon
                    text: modelData.title
                    style: modelData.style === "primary" ? "primary" : modelData.style === "destructive" ? "bad" : "normal"
                    enabled: modelData.enabled
                    onClicked: list.view.action(list.view.screen, modelData, "")
                }
            }
        }

        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: Theme.px(24)

            Card {
                Layout.preferredWidth: list.split ? Theme.px(720) : -1
                Layout.fillWidth: !list.split
                Layout.fillHeight: true
                padding: 14

                ListView {
                    id: rows
                    anchors.fill: parent
                    visible: !list.grid
                    clip: true
                    model: list.grid ? [] : list.entries
                    onAtYEndChanged: if (atYEnd && count > 0) list.more()
                    delegate: Item {
                        id: entry
                        required property var modelData
                        required property int index
                        width: ListView.view.width
                        height: modelData.header ? headerText.implicitHeight : rowItem.implicitHeight
                        Text {
                            id: headerText
                            visible: entry.modelData.header
                            width: parent.width
                            topPadding: Theme.px(12)
                            bottomPadding: Theme.px(8)
                            leftPadding: Theme.px(14)
                            text: entry.modelData.title || ""
                            textFormat: Text.PlainText
                            color: Theme.muted
                            font.pixelSize: Theme.px(22)
                            font.weight: Font.DemiBold
                        }
                        TemplateRow {
                            id: rowItem
                            visible: !entry.modelData.header
                            width: parent.width
                            rowData: entry.modelData.row || ({})
                            separator: entry.index > 0 && !list.entries[entry.index - 1].header
                            selected: list.split && entry.modelData.row !== undefined && entry.modelData.row.id === list.selectedId
                            busy: list.view.screen.busyAction !== "" && entry.modelData.row !== undefined && list.view.screen.busyAction === entry.modelData.row.action
                            onTapped: list.tap(entry.modelData.row)
                            onAction: a => list.view.action(list.view.screen, a, entry.modelData.row.id)
                        }
                    }
                    footer: Item {
                        width: ListView.view ? ListView.view.width : 0
                        height: hiddenNote.visible ? hiddenNote.implicitHeight : 0
                        Text {
                            textFormat: Text.PlainText
                            id: hiddenNote
                            width: parent.width
                            visible: (list.c.hidden || 0) > 0
                            padding: Theme.px(14)
                            text: i18ncp("@info", "%1 entry hidden by the visibility setting", "%1 entries hidden by the visibility setting", list.c.hidden || 0)
                            color: Theme.muted
                            font.pixelSize: Theme.px(22)
                            font.italic: true
                            wrapMode: Text.Wrap
                        }
                    }
                }

                Flickable {
                    id: tiles
                    anchors.fill: parent
                    visible: list.grid
                    clip: true
                    contentHeight: tileColumn.implicitHeight
                    onAtYEndChanged: if (atYEnd && list.rowCount > 0) list.more()
                    readonly property int columns: Math.max(2, Math.floor(width / Theme.px(260)))
                    ColumnLayout {
                        id: tileColumn
                        width: tiles.width
                        spacing: Theme.px(14)
                        Repeater {
                            model: list.grid ? list.sections : []
                            delegate: ColumnLayout {
                                id: section
                                required property var modelData
                                Layout.fillWidth: true
                                spacing: Theme.px(10)
                                Text {
                                    visible: !!section.modelData.title
                                    leftPadding: Theme.px(10)
                                    text: section.modelData.title || ""
                                    textFormat: Text.PlainText
                                    color: Theme.muted
                                    font.pixelSize: Theme.px(22)
                                    font.weight: Font.DemiBold
                                }
                                GridLayout {
                                    Layout.fillWidth: true
                                    columns: tiles.columns
                                    rowSpacing: Theme.px(16)
                                    columnSpacing: Theme.px(16)
                                    Repeater {
                                        model: section.modelData.rows
                                        delegate: TemplateTile {
                                            required property var modelData
                                            Layout.fillWidth: true
                                            Layout.preferredWidth: 1
                                            rowData: modelData
                                            onTapped: list.tap(modelData)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                EmptyNote {
                    anchors.centerIn: parent
                    visible: list.rowCount === 0
                    icon: (list.c.hidden || 0) > 0 ? "view-hidden" : (list.search ? "search" : "view-list-details")
                    text: (list.c.hidden || 0) > 0 ? i18nc("@info", "Content hidden")
                                                   : (list.c.empty || (list.search && !list.c.query ? "" : i18nc("@info", "Nothing here")))
                }
            }

            Card {
                visible: list.split
                Layout.fillWidth: true
                Layout.fillHeight: true
                // Loaded by URL: a template view contains lists.
                Loader {
                    id: preview
                    anchors.fill: parent
                    visible: list.previewScreen !== null
                    active: list.split
                    source: "TemplateView.qml"
                    onLoaded: {
                        item.embedded = true;
                        item.result.connect((s, r) => list.view.result(s, r));
                        item.action.connect((s, a, row) => list.view.action(s, a, row));
                        item.pushPath.connect(path => list.view.pushPath(path));
                    }
                    Binding { target: preview.item; property: "screen"; value: list.previewScreen; when: preview.item !== null }
                    Binding { target: preview.item; property: "shown"; value: list.split && list.view.shown && list.previewScreen !== null; when: preview.item !== null }
                }
                EmptyNote {
                    anchors.centerIn: parent
                    visible: list.previewScreen === null
                    icon: "view-list-details"
                    text: i18nc("@info", "Nothing chosen")
                }
            }
        }
    }

    // Floating actions
    Row {
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.margins: Theme.px(24)
        spacing: Theme.px(16)
        Repeater {
            model: list.c.floating || []
            delegate: CarButton {
                required property var modelData
                style: "primary"
                icon: modelData.icon
                text: modelData.title
                enabled: modelData.enabled
                onClicked: list.view.action(list.view.screen, modelData, "")
            }
        }
    }
}
