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
    // Rows along a line, which the user may put in another order.
    readonly property bool route: c.layout === "route"
    readonly property real contentHeight: route ? rows.contentHeight + 2 * Theme.px(14) : 0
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
    // Rows that can change places.
    property int movables: 0
    // Under a finger or on the move, what would shift the lines waits.
    readonly property bool held: finger.active || rows.moving || long.moving || moving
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
        // The new order stays until the application has answered.
        if (settling && shownScreen === view.screen) {
            waiting = true;
            return;
        }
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
            settling = false;
            lines.clear();
            places.clear();
        }
        places.showPlaces(total);
        if (total > 0) {
            if (!same)
                long.positionViewAtBeginning();
            return;
        }
        movables = lines.movables(view.screen);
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

    // A row on its way to another place: by its handle, or with the knob.
    // from and to are lines, shift is how far the row is from its place.
    property bool moving: false
    property bool settling: false
    property bool dropping: false
    property int from: -1
    property int to: -1
    property int first: -1
    property int last: -1
    property real shift: 0
    property real grabbed: 0
    property real pointer: 0
    property real liftedHeight: 0
    function lift(index, y) {
        if (moving || settling)
            return;
        const range = lines.range(index);
        first = range.first;
        last = range.last;
        from = to = index;
        shift = 0;
        liftedHeight = rows.itemAtIndex(index).height;
        pointer = y;
        grabbed = y + rows.contentY;
        moving = true;
    }
    function drag(y) {
        if (!moving || dropping)
            return;
        pointer = y;
        follow();
    }
    function follow() {
        const top = rows.itemAtIndex(first), bottom = rows.itemAtIndex(last), item = rows.itemAtIndex(from);
        if (!top || !bottom || !item)
            return;
        shift = Math.max(top.y - item.y, Math.min(bottom.y + bottom.height - item.y - item.height, pointer + rows.contentY - grabbed));
        // Where its middle is over another row it takes its place.
        const middle = item.y + shift + item.height / 2;
        let at = from;
        for (let i = first; i <= last; ++i) {
            const other = rows.itemAtIndex(i);
            if (i < from && middle < other.y + other.height) { at = i; break; }
            if (i > from && middle > other.y) at = i;
        }
        to = at;
    }
    // Into the place the others have made.
    function drop() {
        if (!moving || dropping)
            return;
        const item = rows.itemAtIndex(from), target = rows.itemAtIndex(to);
        slide.to = !item || !target ? 0 : to > from ? target.y + target.height - item.height - item.y : target.y - item.y;
        dropping = true;
        slide.restart();
    }
    NumberAnimation {
        id: slide
        target: list
        property: "shift"
        duration: 120
        easing.type: Easing.OutCubic
        onFinished: list.place(list.from, list.to)
    }
    function place(was, now) {
        const id = lines.row(was);
        if (was !== now) {
            settling = true;
            lines.move(was, now);
        }
        shift = 0;
        from = to = -1;
        moving = dropping = false;
        if (was !== now)
            view.screen.move(c.move, id, lines.row(now + 1));
    }
    // With the knob it goes line by line.
    property int knobFrom: -1
    function knobLift(index) {
        if (moving || settling)
            return false;
        const range = lines.range(index);
        first = range.first;
        last = range.last;
        knobFrom = from = to = index;
        moving = true;
        return true;
    }
    function knobTurn(step) {
        const next = Math.max(first, Math.min(last, from + step));
        lines.move(from, next);
        from = to = next;
        rows.positionViewAtIndex(next, ListView.Contain);
    }
    function knobDrop() {
        const was = knobFrom, now = from;
        knobFrom = from = to = -1;
        moving = false;
        if (was === now || was < 0)
            return;
        settling = true;
        view.screen.move(c.move, lines.row(now), lines.row(now + 1));
    }
    onMovingChanged: if (!moving && waiting && !held) update()
    // Near the edge of a longer list it scrolls on.
    FrameAnimation {
        running: list.moving && !list.dropping && list.knobFrom < 0 && rows.contentHeight > rows.height
        onTriggered: {
            const edge = Theme.px(70);
            const by = list.pointer < edge ? list.pointer - edge : Math.max(0, list.pointer - rows.height + edge);
            if (by === 0)
                return;
            const end = Math.max(rows.originY, rows.originY + rows.contentHeight - rows.height);
            rows.contentY = Math.max(rows.originY, Math.min(end, rows.contentY + Math.max(-edge, Math.min(edge, by)) * 8 * frameTime));
            list.follow();
        }
    }
    Connections {
        target: list.view ? list.view.screen : null
        ignoreUnknownSignals: true
        function onMoveDone() {
            list.settling = false;
            list.update();
        }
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

        SearchField {
            Layout.fillWidth: true
            visible: list.search && !list.view.fieldOutside
            view: list.view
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
                    reuseItems: !list.route
                    // A way is short, and every row of it can be a target.
                    cacheBuffer: list.route ? 20000 : 320
                    interactive: !list.moving
                    delegate: Item {
                        id: line
                        readonly property bool lifted: list.moving && index === list.from
                        z: lifted ? 1 : 0
                        transform: Translate {
                            y: line.lifted ? list.shift : line.aside
                        }
                        // Room for the row on its way.
                        property real aside: !list.moving || line.lifted ? 0
                                             : line.index > list.from && line.index <= list.to ? -list.liftedHeight
                                             : line.index < list.from && line.index >= list.to ? list.liftedHeight : 0
                        Behavior on aside { enabled: list.moving; NumberAnimation { duration: 120; easing.type: Easing.OutCubic } }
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
                            separator: !!line.entry.separator && !list.route
                            route: list.route
                            routeFirst: line.index === 0
                            routeLast: line.index === rows.count - 1
                            lifted: line.lifted
                            movable: list.c.move !== "" && !!rowData.movable && list.movables > 1
                            onLift: y => list.lift(line.index, y)
                            onDrag: y => list.drag(y)
                            onDrop: list.drop()
                            knobLift: () => list.knobLift(line.index)
                            knobTurn: step => list.knobTurn(step)
                            knobDrop: () => list.knobDrop()
                            dragArea: rows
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
