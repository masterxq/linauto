// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import org.linauto.ui

// Templates "list", "media-browse" and "search": sections of rows or tiles,
// header and floating actions, pages fetched while scrolling. On wide
// displays rows with a preview show it beside the list.
Item {
    id: list
    property var view
    readonly property var c: view.content
    readonly property bool grid: c.layout === "grid"
    readonly property bool search: c.type === "search"
    // A list with an index: the rows are fetched by position as they come
    // into view, and letters jump in it.
    readonly property bool indexed: !!(c.paged && c.paged.index && c.paged.index.length > 0)
    readonly property bool split: !grid && !!view.screen && !!view.screen.previews && width > Theme.px(1300)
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

    // The lines follow the content. Its screen and what was asked for (the
    // search, the account) stay the same: the first line that can be seen
    // keeps its place, whatever comes or goes above it.
    property var shownScreen: null
    property string shownFor: ""
    // Under a finger or on the move, what would shift the lines waits.
    readonly property bool held: finger.active || rows.moving || long.moving
    property bool waiting: false
    // Two displays ahead: more rows are there before the end is reached.
    readonly property bool nearEnd: rows.contentY + 3 * rows.height > rows.originY + rows.contentHeight
    onNearEndChanged: if (nearEnd && rows.count > 0) more()
    onHeldChanged: if (!held && waiting) update()
    onCChanged: update()
    Component.onCompleted: update()
    function update() {
        // On the way out the screen or its content is gone already.
        if (!view || !view.screen || !view.hasContent)
            return;
        // Straight from the content: what is bound to it follows later.
        const c = view.content;
        if (c.type !== "list" && c.type !== "search")
            return;
        const columns = c.layout === "grid" ? rows.tilesInLine : 0;
        const total = c.paged && c.paged.index && c.paged.index.length > 0 ? c.paged.total : 0;
        const asked = JSON.stringify([c.query || "", c.accounts ? c.accounts.current : "", columns > 0, total > 0]);
        const same = shownScreen === view.screen && shownFor === asked;
        const still = same && held;
        waiting = still && places.rowCount() > total;
        if (waiting)
            return;
        shownScreen = view.screen;
        shownFor = asked;
        if (!same) {
            lines.clear();
            places.clear();
        }
        places.showPlaces(total);
        if (total > 0) {
            if (!same)
                long.positionViewAtBeginning();
            return;
        }
        if (still) {
            waiting = !lines.update(view.screen, columns, true);
            if (nearEnd && rows.count > 0)
                more();
            return;
        }
        const seen = same && rows.contentY > rows.originY ? linesSeen() : [];
        lines.update(view.screen, columns, false);
        settle();
        if (seen.length > 0)
            keepPlace(seen);
        else
            rows.positionViewAtBeginning();
        if (nearEnd && rows.count > 0)
            more();
    }
    function linesSeen() {
        const out = [];
        for (let i = Math.max(0, rows.indexAt(1, rows.contentY)); i < rows.count; ++i) {
            const item = rows.itemAtIndex(i);
            if (!item || item.y >= rows.contentY + rows.height)
                break;
            out.push({ key: lines.key(i), y: item.y - rows.contentY, index: i });
        }
        return out;
    }
    // Layouts learn their height only with the next picture.
    function settle() {
        rows.forceLayout();
        for (const item of rows.contentItem.children)
            if (item.fit)
                item.fit();
        rows.forceLayout();
    }
    function keepPlace(seen) {
        const s = seen.find(line => lines.indexOf(line.key) >= 0);
        if (!s) {
            rows.positionViewAtIndex(Math.min(seen[0].index, rows.count - 1), ListView.Beginning);
            return;
        }
        const i = lines.indexOf(s.key);
        if (!rows.itemAtIndex(i)) {
            rows.positionViewAtIndex(i, ListView.Beginning);
            settle();
        }
        const item = rows.itemAtIndex(i);
        if (item)
            rows.contentY = item.y - s.y;
        settle();
        if (rows.contentY < rows.originY)
            rows.positionViewAtBeginning();
        else if (rows.contentY > rows.originY + rows.contentHeight - rows.height)
            rows.positionViewAtEnd();
    }
    readonly property var accounts: c.accounts ? c.accounts.entries : []
    property bool choosing: false
    function choose(id) {
        choosing = false;
        closePreview();
        selectedId = "";
        view.screen.chooseAccount(id);
    }
    // Back closes the open choice first.
    function back() {
        const open = choosing;
        choosing = false;
        return open;
    }
    onAccountsChanged: if (accounts.length === 0) choosing = false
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
            color: fieldTap.pressed ? Theme.chip : list.view.overMap ? Theme.surface2 : Theme.surface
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
                                                               input: { field: list.c.field, prompt: list.c.hint || list.c.title, confirm: false, typing: list.c.typing || "" } }, "")
            }
        }

        // Searches without typing.
        RowLayout {
            Layout.fillWidth: true
            visible: list.search && (list.c.shortcuts || []).length > 0
            spacing: Theme.px(12)
            uniformCellSizes: true
            Repeater {
                model: list.c.shortcuts || []
                delegate: Rectangle {
                    id: shortcut
                    required property var modelData
                    Layout.fillWidth: true
                    implicitHeight: Theme.px(116)
                    radius: Theme.px(20)
                    color: shortcutTap.pressed ? Theme.chip : list.view.overMap ? Theme.surface2 : Theme.surface
                    ColumnLayout {
                        anchors.centerIn: parent
                        width: parent.width - Theme.px(8)
                        spacing: Theme.px(8)
                        CarIcon { Layout.alignment: Qt.AlignHCenter; source: shortcut.modelData.icon; visible: source !== ""; size: 42; color: Theme.accent }
                        Text {
                            Layout.fillWidth: true
                            text: shortcut.modelData.title
                            textFormat: Text.PlainText
                            color: Theme.text
                            font.pixelSize: Theme.px(24)
                            horizontalAlignment: Text.AlignHCenter
                            elide: Text.ElideRight
                        }
                    }
                    TapHandler {
                        id: shortcutTap
                        gesturePolicy: TapHandler.ReleaseWithinBounds
                        onTapped: list.view.action(list.view.screen, shortcut.modelData, "")
                    }
                }
            }
        }

        AccountBar {
            Layout.fillWidth: true
            visible: list.accounts.length > 0
            // Its number would stick out from behind the open choice.
            opacity: list.choosing ? 0 : 1
            accounts: list.accounts
            current: list.c.accounts ? list.c.accounts.current : ""
            onChosen: id => list.choose(id)
            onOpened: list.choosing = true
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
                    visible: !list.indexed
                    clip: true
                    model: TemplateRows { id: lines }
                    // Tiles in a line of the grid.
                    readonly property int tilesInLine: Math.max(2, Math.floor(width / Theme.px(260)))
                    onTilesInLineChanged: list.update()
                    reuseItems: true
                    delegate: Item {
                        id: line
                        required property var entry
                        required property int index
                        readonly property var tiles: entry.tiles || []
                        width: ListView.view.width
                        height: entry.header ? headerText.implicitHeight : entry.tiles ? Theme.px(316) : rowItem.implicitHeight
                        function fit() { rowItem.fit() }
                        Text {
                            id: headerText
                            visible: line.entry.header
                            width: parent.width
                            topPadding: list.grid ? 0 : Theme.px(12)
                            bottomPadding: Theme.px(8)
                            leftPadding: Theme.px(14)
                            text: line.entry.title || ""
                            textFormat: Text.PlainText
                            color: Theme.muted
                            font.pixelSize: Theme.px(22)
                            font.weight: Font.DemiBold
                        }
                        TemplateRow {
                            id: rowItem
                            visible: line.entry.row !== undefined
                            width: parent.width
                            rowData: line.entry.row || ({})
                            separator: !!line.entry.separator
                            selected: list.split && visible && rowData.id === list.selectedId
                            busy: list.view.screen.busyAction !== "" && visible && list.view.screen.busyAction === rowData.action
                            onTapped: list.tap(rowData)
                            onAction: a => list.view.action(list.view.screen, a, rowData.id)
                        }
                        Row {
                            id: tileRow
                            visible: line.tiles.length > 0
                            width: parent.width
                            spacing: Theme.px(16)
                            readonly property int columns: line.entry.columns || 1
                            Repeater {
                                model: line.tiles.length
                                delegate: TemplateTile {
                                    required property int index
                                    width: (tileRow.width - (tileRow.columns - 1) * tileRow.spacing) / tileRow.columns
                                    height: implicitHeight
                                    rowData: line.tiles[index] || ({})
                                    onTapped: list.tap(rowData)
                                }
                            }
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

                RowLayout {
                    anchors.fill: parent
                    visible: list.indexed
                    spacing: Theme.px(16)
                    GridView {
                        id: long
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        clip: true
                        readonly property int columns: list.grid ? Math.max(2, Math.floor(width / Theme.px(260))) : 1
                        cellWidth: Math.floor(width / columns)
                        cellHeight: list.grid ? Theme.px(316) : Theme.px(104)
                        cacheBuffer: height
                        reuseItems: true
                        model: TemplateRows { id: places }
                        delegate: Item {
                            id: cell
                            required property int index
                            property var rowData: ({})
                            function load() {
                                const row = list.view.screen.item(index);
                                // The same again: a tap on it goes on.
                                if (JSON.stringify(row) !== JSON.stringify(rowData))
                                    rowData = row;
                            }
                            onIndexChanged: load()
                            Component.onCompleted: load()
                            Connections {
                                target: list.view.screen
                                function onItemsChanged(first, count) {
                                    if (cell.index >= first && cell.index < first + count)
                                        cell.load();
                                }
                            }
                            width: GridView.view.cellWidth
                            height: GridView.view.cellHeight
                            TemplateTile {
                                visible: list.grid
                                anchors.fill: parent
                                anchors.margins: Theme.px(8)
                                rowData: cell.rowData
                                onTapped: if (cell.rowData.id) list.tap(cell.rowData)
                            }
                            TemplateRow {
                                visible: !list.grid
                                anchors.fill: parent
                                rowData: cell.rowData
                                separator: cell.index > 0
                                onTapped: if (cell.rowData.id) list.tap(cell.rowData)
                                onAction: a => list.view.action(list.view.screen, a, cell.rowData.id)
                            }
                        }
                    }
                    LetterBar {
                        Layout.fillHeight: true
                        letters: list.indexed ? list.c.paged.index : []
                        first: Math.max(0, long.indexAt(long.width / long.columns / 2, long.contentY + long.cellHeight * 0.6))
                        onJump: offset => long.positionViewAtIndex(offset, GridView.Beginning)
                    }
                }

                EmptyNote {
                    anchors.centerIn: parent
                    visible: rows.count === 0 && !list.indexed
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

    // Sees every finger first and takes none.
    Item {
        anchors.fill: parent
        z: 20
        PointHandler { id: finger }
    }

    AccountList {
        anchors.fill: parent
        z: 10
        visible: list.choosing
        accounts: list.accounts
        current: list.c.accounts ? list.c.accounts.current : ""
        onChosen: id => list.choose(id)
        onClosed: list.choosing = false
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
