// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// A tile of a template grid: image, title, one line, badge.
Rectangle {
    id: tile
    property var rowData: ({})
    signal tapped()
    readonly property var trailing: rowData.trailing || ({})
    implicitHeight: Theme.px(300)
    radius: Theme.px(26)
    color: tileTap.pressed ? Theme.chip : Theme.surface2
    opacity: rowData.enabled === false ? 0.45 : 1

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: Theme.px(18)
        spacing: Theme.px(10)
        AppImage {
            Layout.alignment: Qt.AlignHCenter
            image: tile.rowData.image || ({})
            icon: tile.rowData.icon || ""
            size: 170
        }
        Text {
            Layout.fillWidth: true
            text: tile.rowData.title || ""
            textFormat: Text.PlainText
            color: Theme.text
            font.pixelSize: Theme.px(25)
            font.weight: Font.DemiBold
            horizontalAlignment: Text.AlignHCenter
            elide: Text.ElideRight
            maximumLineCount: 1
        }
        Text {
            Layout.fillWidth: true
            visible: text !== ""
            text: (tile.rowData.text || [])[0] || (tile.trailing.kind === "badge" ? tile.trailing.value : "")
            textFormat: Text.PlainText
            color: Theme.muted
            font.pixelSize: Theme.px(21)
            font.italic: !!tile.rowData.reduced
            horizontalAlignment: Text.AlignHCenter
            elide: Text.ElideRight
            maximumLineCount: 1
        }
    }
    Rectangle {
        visible: tile.trailing.kind === "count" && tile.trailing.value > 0
        anchors.top: parent.top
        anchors.right: parent.right
        anchors.margins: Theme.px(12)
        radius: height / 2
        color: Theme.accent
        implicitHeight: Theme.px(36)
        implicitWidth: Math.max(implicitHeight, countText.implicitWidth + Theme.px(20))
        Text {
            textFormat: Text.PlainText
            id: countText
            anchors.centerIn: parent
            text: String(tile.trailing.value || "")
            color: Theme.accentText
            font.pixelSize: Theme.px(20)
            font.weight: Font.Bold
        }
    }
    Rectangle {
        visible: tile.trailing.kind === "progress" && tile.trailing.value > 0
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.margins: Theme.px(16)
        height: Theme.px(6)
        radius: height / 2
        color: Theme.line
        Rectangle {
            width: parent.width * (tile.trailing.value || 0)
            height: parent.height
            radius: height / 2
            color: Theme.accent
        }
    }
    TapHandler {
        id: tileTap
        gesturePolicy: TapHandler.ReleaseWithinBounds
        enabled: tile.rowData.enabled !== false
        onTapped: tile.tapped()
    }
}
