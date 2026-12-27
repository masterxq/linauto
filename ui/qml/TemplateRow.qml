// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts

// A row of a template list: image or icon, title, two lines, time and the
// trailing element (switch, radio, badge, count, progress), up to two
// actions.
Item {
    id: row
    property var rowData: ({})
    property bool selected: false
    property bool separator: true
    property bool busy: false
    signal tapped()
    // In a list along a line through the icons (layout "route").
    property bool route: false
    property bool routeFirst: false
    property bool routeLast: false
    // Its handle moves it; positions are those in dragArea. The knob calls
    // the functions instead.
    property bool movable: false
    property bool lifted: false
    property Item dragArea: null
    property var knobLift: null
    property var knobTurn: null
    property var knobDrop: null
    signal lift(real y)
    signal drag(real y)
    signal drop()
    signal cancel()
    // Takes the height of new texts at once, not with the next picture.
    function fit() { content.ensurePolished() }
    signal action(var action)

    readonly property var trailing: rowData.trailing || ({})
    readonly property var texts: rowData.text || []
    implicitHeight: Math.max(Theme.px(104), content.implicitHeight + Theme.px(20))
    opacity: rowData.enabled === false ? 0.45 : 1

    Rectangle {
        anchors.fill: parent
        radius: Theme.px(20)
        color: tap.pressed || row.lifted ? Theme.chip : row.selected ? Theme.surface2 : "transparent"
    }
    Rectangle {
        visible: row.separator
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.leftMargin: Theme.px(14)
        anchors.rightMargin: Theme.px(14)
        height: 1
        color: Theme.line
    }
    // The way from the row before to the next one.
    component Way: Rectangle {
        x: content.x + symbol.x + (symbol.width - width) / 2
        width: Theme.px(4)
        color: Theme.muted
        opacity: 0.55
    }
    Way {
        visible: row.route && !row.routeFirst && !row.lifted
        height: Math.max(0, (row.height - symbol.height) / 2 - Theme.px(7))
    }
    Way {
        visible: row.route && !row.routeLast && !row.lifted
        y: row.height - height
        height: Math.max(0, (row.height - symbol.height) / 2 - Theme.px(7))
    }
    TapHandler {
        id: tap
        gesturePolicy: TapHandler.ReleaseWithinBounds
        // A stop without a screen of its own does nothing.
        enabled: row.rowData.enabled !== false && (!row.route || !!row.rowData.push || !!row.rowData.action)
        onTapped: row.tapped()
    }
    RowLayout {
        id: content
        anchors.fill: parent
        anchors.leftMargin: Theme.px(14)
        anchors.rightMargin: Theme.px(14)
        spacing: Theme.px(22)
        CarIcon {
            id: symbol
            visible: row.route
            source: row.route ? row.rowData.icon || "mark-location" : ""
            size: 42
            color: row.rowData.role === "start" ? Theme.accent : row.rowData.role === "stop" ? Theme.good : row.rowData.role === "end" ? Theme.bad : Theme.muted
        }
        AppImage {
            visible: !row.route && (hasImage || icon !== "")
            image: row.rowData.image || ({})
            icon: row.rowData.icon || ""
            size: 76
        }
        ColumnLayout {
            Layout.fillWidth: true
            spacing: Theme.px(4)
            Text {
                Layout.fillWidth: true
                visible: !row.route || text !== ""
                text: row.rowData.title || ""
                textFormat: Text.PlainText
                color: Theme.text
                font.pixelSize: Theme.px(29)
                font.weight: Font.DemiBold
                elide: Text.ElideRight
                maximumLineCount: 1
            }
            Repeater {
                model: row.texts
                delegate: Text {
                    required property string modelData
                    Layout.fillWidth: true
                    text: modelData
                    textFormat: Text.PlainText
                    color: Theme.muted
                    font.pixelSize: Theme.px(24)
                    font.italic: !!row.rowData.reduced
                    elide: Text.ElideRight
                    maximumLineCount: 1
                }
            }
            Rectangle {
                Layout.fillWidth: true
                Layout.topMargin: Theme.px(6)
                visible: row.trailing.kind === "progress" && row.trailing.value > 0
                implicitHeight: Theme.px(6)
                radius: height / 2
                color: Theme.line
                Rectangle {
                    width: parent.width * (row.trailing.value || 0)
                    height: parent.height
                    radius: height / 2
                    color: Theme.accent
                }
            }
        }
        SimIcon { sim: row.rowData.sim }
        Text {
            visible: !!row.rowData.time
            text: row.rowData.time || ""
            textFormat: Text.PlainText
            color: Theme.muted
            font.pixelSize: Theme.px(22)
        }
        QQC2.BusyIndicator {
            visible: row.busy
            running: visible
            implicitWidth: Theme.px(48)
            implicitHeight: Theme.px(48)
        }
        // Count or badge
        Rectangle {
            visible: row.trailing.kind === "count" && row.trailing.value > 0 || row.trailing.kind === "badge" && row.trailing.value !== ""
            radius: Theme.px(16)
            color: row.trailing.kind === "count" ? Theme.accent : Theme.chip
            implicitHeight: Theme.px(36)
            implicitWidth: Math.max(Theme.px(36), trailingText.implicitWidth + Theme.px(22))
            Text {
                id: trailingText
                anchors.centerIn: parent
                text: row.trailing.value !== undefined ? String(row.trailing.value) : ""
                textFormat: Text.PlainText
                color: row.trailing.kind === "count" ? Theme.accentText : Theme.muted
                font.pixelSize: Theme.px(20)
                font.weight: Font.Bold
            }
        }
        Text {
            visible: row.trailing.kind === "value"
            Layout.maximumWidth: row.width * 0.45
            text: row.trailing.kind === "value" ? row.trailing.value : ""
            textFormat: Text.PlainText
            color: Theme.muted
            font.pixelSize: Theme.px(26)
            elide: Text.ElideRight
        }
        // Switch
        Rectangle {
            visible: row.trailing.kind === "toggle"
            implicitWidth: Theme.px(92)
            implicitHeight: Theme.px(52)
            radius: height / 2
            color: row.trailing.value ? Theme.accent : Theme.line
            Rectangle {
                x: row.trailing.value ? parent.width - width - Theme.px(6) : Theme.px(6)
                anchors.verticalCenter: parent.verticalCenter
                width: Theme.px(40)
                height: width
                radius: width / 2
                color: Theme.night ? Theme.text : "white"
            }
        }
        // Radio
        Rectangle {
            visible: row.trailing.kind === "radio"
            implicitWidth: Theme.px(44)
            implicitHeight: Theme.px(44)
            radius: width / 2
            color: "transparent"
            border.width: Theme.px(4)
            border.color: row.trailing.value ? Theme.accent : Theme.muted
            Rectangle {
                anchors.centerIn: parent
                visible: !!row.trailing.value
                width: parent.width / 2
                height: width
                radius: width / 2
                color: Theme.accent
            }
        }
        CarIcon {
            visible: !!row.rowData.push && (!row.trailing.kind || row.trailing.kind === "value")
            source: "go-next"
            size: 32
            color: Theme.muted
        }
        // Three lines to take the row by.
        Item {
            visible: row.movable
            Layout.rightMargin: -Theme.px(14)
            implicitWidth: Theme.px(80)
            implicitHeight: Theme.px(80)
            Column {
                anchors.centerIn: parent
                spacing: Theme.px(5)
                Repeater {
                    model: 3
                    delegate: Rectangle { width: Theme.px(28); height: Math.max(1, Theme.px(3)); radius: height / 2; color: row.lifted ? Theme.text : Theme.muted }
                }
            }
            MouseArea {
                // As high as the row: between two handles the list would scroll.
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                height: row.height
                preventStealing: true
                // For the knob: pressed, turned, pressed again.
                readonly property bool knobMoves: true
                function knobLift() { return row.knobLift() }
                function knobTurn(step) { row.knobTurn(step) }
                function knobDrop() { row.knobDrop() }
                property real radius: Theme.px(20)
                function at(mouse) { return mapToItem(row.dragArea, mouse.x, mouse.y).y }
                onPressed: mouse => row.lift(at(mouse))
                onPositionChanged: mouse => row.drag(at(mouse))
                onReleased: row.drop()
                onCanceled: row.cancel()
            }
        }
        Repeater {
            model: row.rowData.actions || []
            delegate: Rectangle {
                id: button
                required property var modelData
                // Without an icon as wide as its words.
                implicitWidth: modelData.icon !== "" ? Theme.px(80) : Math.max(Theme.px(80), Math.min(words.implicitWidth + Theme.px(44), row.width * 0.45))
                implicitHeight: Theme.px(80)
                radius: Theme.px(20)
                opacity: modelData.enabled ? 1 : 0.4
                color: actionTap.pressed ? Theme.chip : row.route && modelData.icon !== "" ? "transparent" : Theme.surface2
                CarIcon {
                    anchors.centerIn: parent
                    visible: modelData.icon !== ""
                    source: modelData.icon
                    size: 36
                    color: modelData.style === "destructive" && !row.route ? Theme.bad : Theme.text
                }
                Text {
                    id: words
                    anchors.centerIn: parent
                    visible: modelData.icon === ""
                    width: parent.width - Theme.px(8)
                    text: modelData.title
                    textFormat: Text.PlainText
                    color: Theme.text
                    font.pixelSize: Theme.px(26)
                    elide: Text.ElideRight
                    horizontalAlignment: Text.AlignHCenter
                }
                TapHandler {
                    id: actionTap
                    gesturePolicy: TapHandler.ReleaseWithinBounds
                    enabled: modelData.enabled
                    onTapped: row.action(modelData)
                }
            }
        }
    }
}
