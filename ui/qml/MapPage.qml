// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts

// The map of the navigation application over the whole height, with what
// the user interface draws on it: the next manoeuvre, the rest of the trip,
// the buttons of the application, and its other screens in a panel at the
// driver's side. A list with details beside it takes the whole page.
Item {
    id: page
    signal input(var target)
    signal notice(string text)
    signal showMedia()

    readonly property alias appId: screens.appId
    readonly property bool canGoBack: screens.stack.length > 1
    readonly property bool showsPlayer: true
    readonly property var root: screens.stack.length > 0 ? screens.stack[0] : null
    readonly property var c: root ? root.content : ({})
    readonly property var topScreen: screens.topScreen
    readonly property bool panel: screens.stack.length > 1
    // Settings and the like.
    readonly property bool full: {
        if (!panel || topScreen.type !== "list")
            return false;
        for (const s of topScreen.content.sections || [])
            for (const r of s.rows)
                if (r.preview)
                    return true;
        return false;
    }
    readonly property real gap: Theme.px(24)
    // Where the map is seen, and the part of it nothing covers.
    readonly property Item hole: full ? null : mapArea
    readonly property Item free: freeArea

    function open() {
        if (carMap.app !== "" && screens.appId !== carMap.app)
            screens.open(carMap.app, []);
    }
    // A screen above the map: an object that was tapped, or the search.
    function show(path) {
        open();
        screens.pop(screens.stack.length);
        screens.push(path);
    }
    function search() {
        open();
        if (c.search)
            run(c.search);
    }
    function back() { return screens.back() }
    function run(action) { screens.runAction(root, action, "") }
    onVisibleChanged: if (visible) open()
    Component.onCompleted: {
        open();
        for (const i of [turn, trip, speed, buttons, searchButton, music, panelBox, alert, note, attribution])
            mapSurface.addControl(i);
    }
    Connections {
        target: carMap
        function onChanged() { page.open() }
    }

    Item { id: mapArea; anchors.fill: parent }
    Item {
        id: freeArea
        anchors.fill: parent
        anchors.leftMargin: page.panel ? panelBox.x + panelBox.width : 0
        anchors.topMargin: !page.panel && turn.visible && page.width < Theme.px(1300) ? turn.y + turn.height : 0
        anchors.rightMargin: buttons.visible ? page.width - buttons.x : 0
        anchors.bottomMargin: !page.panel && (trip.visible || music.visible) && page.width < Theme.px(1300) ? page.height - trip.y : 0
    }

    // Before the application has drawn.
    ColumnLayout {
        anchors.centerIn: parent
        visible: !carMap.ready && !page.full
        spacing: Theme.px(20)
        QQC2.BusyIndicator {
            Layout.alignment: Qt.AlignHCenter
            running: visible
            implicitWidth: Theme.px(88)
            implicitHeight: Theme.px(88)
        }
        Text {
            textFormat: Text.PlainText
            text: i18nc("@info", "The map is starting")
            color: Theme.muted
            font.pixelSize: Theme.px(28)
        }
    }

    TurnCard {
        id: turn
        x: page.gap
        y: page.gap
        width: Math.min(Theme.px(600), page.width - 2 * page.gap - searchButton.width - page.gap)
    }
    Rectangle {
        id: note
        visible: !!page.c.note && !page.full
        anchors.horizontalCenter: parent.horizontalCenter
        y: page.gap
        x: page.gap
        width: noteText.implicitWidth + Theme.px(44)
        height: Theme.px(60)
        radius: height / 2
        color: Theme.surface
        Text {
            id: noteText
            anchors.centerIn: parent
            text: page.c.note || ""
            textFormat: Text.PlainText
            color: Theme.text
            font.pixelSize: Theme.px(26)
        }
    }
    TripCard {
        id: trip
        x: page.gap
        y: page.height - height - page.gap
        opacity: page.panel ? 0 : 1
        visible: carMap.guided && seconds > 0 && !page.panel
        stop: page.c.stop || null
        onStopped: page.run(stop)
    }
    SpeedCard {
        id: speed
        x: page.gap
        y: (trip.visible ? trip.y : page.height) - height - Theme.px(16)
        opacity: page.panel ? 0 : 1
        visible: !page.panel && carMap.guided && (known || limit !== null)
    }

    component MapButton: Rectangle {
        id: button
        property var action: ({})
        implicitWidth: Theme.px(88)
        implicitHeight: Theme.px(88)
        radius: width / 2
        color: action.style === "primary" ? Theme.accent : buttonTap.pressed ? Theme.chip : Theme.surface
        opacity: action.enabled === false ? 0.5 : 1
        border.width: 1
        border.color: Theme.line
        CarIcon {
            anchors.centerIn: parent
            source: button.action.icon || ""
            size: 42
            color: button.action.style === "primary" ? Theme.accentText : Theme.text
        }
        TapHandler {
            id: buttonTap
            enabled: button.action.enabled !== false
            gesturePolicy: TapHandler.ReleaseWithinBounds
            onTapped: button.action.zoom ? carMap.zoom(button.action.zoom) : page.run(button.action)
        }
    }
    MapButton {
        id: searchButton
        visible: !!page.c.search && !page.full
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.margins: page.gap
        action: page.c.search || ({})
    }
    Column {
        id: buttons
        visible: !page.full && (page.c.buttons || []).length > 0
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.margins: page.gap
        spacing: Theme.px(14)
        MapButton { visible: settings.zoomButtons; action: ({ icon: "zoom-in", zoom: 1 }) }
        MapButton { visible: settings.zoomButtons; action: ({ icon: "zoom-out", zoom: -1 }) }
        Repeater {
            model: page.c.buttons || []
            delegate: MapButton {
                required property var modelData
                action: modelData
            }
        }
    }
    // What is playing, where there is room beside the trip.
    Rectangle {
        id: music
        visible: media.available && !page.full && page.width - (page.panel ? panelBox.x + panelBox.width : trip.x + trip.width) - buttons.width > Theme.px(660)
        anchors.right: buttons.left
        anchors.rightMargin: page.gap
        anchors.verticalCenter: trip.verticalCenter
        width: Theme.px(560)
        height: Theme.px(88)
        radius: Theme.px(24)
        color: Theme.surface
        TapHandler { gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: page.showMedia() }
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: Theme.px(12)
            anchors.rightMargin: Theme.px(12)
            spacing: Theme.px(14)
            Cover { source: media.artUrl; size: 64 }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 0
                Text {
                    textFormat: Text.PlainText
                    Layout.fillWidth: true
                    text: media.title || media.identity
                    color: Theme.text
                    font.pixelSize: Theme.px(26)
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                }
                Text {
                    textFormat: Text.PlainText
                    Layout.fillWidth: true
                    text: media.artist || media.identity
                    color: Theme.muted
                    font.pixelSize: Theme.px(22)
                    elide: Text.ElideRight
                }
            }
            CarButton { round: true; size: 68; icon: media.playing || media.starting ? "media-playback-pause" : "media-playback-start"; onClicked: media.playPause() }
            CarButton { round: true; size: 68; icon: "media-skip-forward"; enabled: media.canNext; onClicked: media.next() }
        }
    }
    Text {
        id: attribution
        textFormat: Text.PlainText
        visible: text !== "" && !page.full && carMap.ready
        anchors.right: buttons.visible ? buttons.left : parent.right
        anchors.rightMargin: page.gap
        anchors.bottom: parent.bottom
        anchors.bottomMargin: Theme.px(3)
        text: page.c.attribution || ""
        color: Theme.muted
        style: Text.Outline
        styleColor: Theme.surface
        font.pixelSize: Theme.px(17)
    }

    // A question of the application that needs an answer soon; gone by
    // itself with the next state of the map.
    Rectangle {
        id: alert
        readonly property var a: page.c.alert || ({})
        visible: !!a.title && !page.full
        anchors.right: buttons.left
        anchors.rightMargin: page.gap
        y: page.gap
        width: Math.min(Theme.px(460), page.width - buttons.width - 3 * page.gap)
        height: alertColumn.implicitHeight + Theme.px(32)
        radius: Theme.px(26)
        color: Theme.surface
        ColumnLayout {
            id: alertColumn
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: Theme.px(16)
            spacing: Theme.px(4)
            RowLayout {
                Layout.leftMargin: Theme.px(8)
                spacing: Theme.px(8)
                CarIcon { source: alert.a.icon || ""; visible: source !== ""; size: 34; color: Theme.good }
                Text {
                    Layout.fillWidth: true
                    text: alert.a.title || ""
                    textFormat: Text.PlainText
                    color: Theme.text
                    font.pixelSize: Theme.px(34)
                    font.weight: Font.Bold
                    elide: Text.ElideRight
                }
            }
            Text {
                Layout.fillWidth: true
                Layout.leftMargin: Theme.px(8)
                visible: text !== ""
                text: alert.a.text || ""
                textFormat: Text.PlainText
                color: Theme.muted
                font.pixelSize: Theme.px(26)
                wrapMode: Text.Wrap
                maximumLineCount: 2
                elide: Text.ElideRight
            }
            RowLayout {
                Layout.topMargin: Theme.px(8)
                spacing: Theme.px(12)
                uniformCellSizes: true
                Repeater {
                    model: alert.a.actions || []
                    delegate: CarButton {
                        required property var modelData
                        Layout.fillWidth: true
                        text: modelData.title
                        icon: modelData.icon
                        size: 76
                        style: modelData.style === "primary" ? "primary" : "normal"
                        onClicked: page.run(modelData)
                    }
                }
            }
        }
    }

    // The other screens of the application.
    Rectangle {
        id: panelBox
        visible: page.panel
        x: page.full ? 0 : page.gap
        y: page.full ? 0 : turn.visible ? turn.y + turn.height + Theme.px(16) : page.gap
        width: page.full ? page.width : Math.min(Theme.px(760), page.width * 0.62)
        // A pane is as high as what it says.
        height: Math.min(page.height - y - (page.full ? 0 : page.gap), paneHeight > 0 && !page.full ? paneHeight : page.height)
        readonly property real paneHeight: page.topScreen && page.topScreen.type === "pane" && screens.topView ? screens.topView.contentHeight + head.height + Theme.px(56) : 0
        radius: page.full ? 0 : Theme.px(28)
        color: page.full ? Theme.bg : Theme.surface
        // Touches beside its elements do not reach the map.
        RowLayout {
            id: head
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: Theme.px(page.full ? 16 : 14)
            spacing: Theme.px(14)
            CarButton { size: 80; icon: "go-previous"; implicitWidth: Theme.px(80); onClicked: page.back() }
            Text {
                Layout.fillWidth: true
                text: screens.title
                textFormat: Text.PlainText
                color: Theme.text
                font.pixelSize: Theme.px(34)
                font.weight: Font.DemiBold
                elide: Text.ElideRight
            }
            Repeater {
                model: screens.headerActions
                delegate: CarButton {
                    required property var modelData
                    size: 80
                    icon: modelData.icon
                    text: modelData.icon ? "" : modelData.title
                    style: modelData.style === "primary" ? "primary" : "normal"
                    enabled: modelData.enabled
                    onClicked: screens.runHeaderAction(modelData)
                }
            }
        }
        CarAppPage {
            id: screens
            overMap: !page.full
            anchors.fill: parent
            anchors.topMargin: head.height + Theme.px(24)
            anchors.leftMargin: Theme.px(page.full ? 32 : 6)
            anchors.rightMargin: Theme.px(page.full ? 28 : 6)
            anchors.bottomMargin: Theme.px(page.full ? 24 : 6)
            onInput: target => page.input(target)
            onNotice: text => page.notice(text)
            onLeave: {}
        }
    }
}
