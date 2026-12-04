// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// The functions of the car user interface, and applications whose window
// is projected (fallback).
Item {
    id: page
    signal showSection(string name)

    readonly property int columns: Math.max(3, Math.floor(width / Theme.px(280)))

    component Tile: Rectangle {
        id: tile
        property string title
        property string icon
        property color colour
        property string kind
        signal activated()
        implicitHeight: Theme.px(230)
        radius: Theme.px(26)
        color: tileTap.pressed ? Theme.chip : Theme.surface
        ColumnLayout {
            anchors.centerIn: parent
            width: parent.width - Theme.px(20)
            spacing: Theme.px(14)
            Rectangle {
                Layout.alignment: Qt.AlignHCenter
                implicitWidth: Theme.px(110)
                implicitHeight: Theme.px(110)
                radius: Theme.px(28)
                color: tile.colour
                CarIcon { anchors.centerIn: parent; source: tile.icon; size: 58; color: "white"; isMask: tile.kind !== "projection" }
            }
            Text {
                Layout.fillWidth: true
                text: tile.title
                color: Theme.text
                font.pixelSize: Theme.px(26)
                font.weight: Font.DemiBold
                horizontalAlignment: Text.AlignHCenter
                elide: Text.ElideRight
            }
        }
        TapHandler { id: tileTap; gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: tile.activated() }
    }

    Flickable {
        anchors.fill: parent
        contentHeight: column.implicitHeight
        clip: true
        ColumnLayout {
            id: column
            width: parent.width
            spacing: Theme.px(14)
            GridLayout {
                Layout.fillWidth: true
                columns: page.columns
                rowSpacing: Theme.px(22)
                columnSpacing: Theme.px(22)
                Repeater {
                    model: [
                        { key: "phone", title: i18nc("@title section", "Phone"), icon: "call-start", colour: "#27ae60" },
                        { key: "messages", title: i18nc("@title section", "Messages"), icon: "mail-message", colour: "#3498db" },
                        { key: "media", title: i18nc("@title section", "Media"), icon: "view-media-track", colour: "#e67e22" },
                        { key: "settings", title: i18nc("@title section", "Settings"), icon: "configure", colour: "#34495e" }
                    ]
                    delegate: Tile {
                        required property var modelData
                        Layout.fillWidth: true
                        Layout.preferredWidth: 1
                        title: modelData.title
                        icon: modelData.icon
                        colour: modelData.colour
                        onActivated: page.showSection(modelData.key)
                    }
                }
            }
            Text {
                Layout.topMargin: Theme.px(10)
                Layout.leftMargin: Theme.px(4)
                visible: apps.count > 0
                text: i18nc("@title", "Applications on the phone (projected)")
                color: Theme.muted
                font.pixelSize: Theme.px(22)
            }
            GridLayout {
                Layout.fillWidth: true
                columns: page.columns
                rowSpacing: Theme.px(22)
                columnSpacing: Theme.px(22)
                Repeater {
                    model: apps
                    delegate: Tile {
                        required property int index
                        required property string name
                        required property string iconName
                        Layout.fillWidth: true
                        Layout.preferredWidth: 1
                        kind: "projection"
                        title: name
                        icon: iconName
                        colour: Theme.surface2
                        onActivated: apps.launch(index)
                    }
                }
            }
        }
    }
}
