// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// The functions of the car user interface, applications with car templates,
// and applications whose window is projected (fallback).
Item {
    id: page
    signal showSection(string name)
    signal openApp(string appId)

    readonly property int columns: Math.max(3, Math.floor(width / Theme.px(280)))

    component Tile: Rectangle {
        id: tile
        property string title
        property string icon
        property color colour
        property string kind
        property string note
        signal activated()
        implicitHeight: Theme.px(230)
        Layout.maximumWidth: (page.width - Theme.px(22) * (page.columns - 1)) / page.columns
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
                CarIcon { anchors.centerIn: parent; source: tile.icon; size: 58; color: "white"; isMask: tile.kind === "" }
            }
            Text {
                textFormat: Text.PlainText
                Layout.fillWidth: true
                text: tile.title
                color: Theme.text
                font.pixelSize: Theme.px(26)
                font.weight: Font.DemiBold
                horizontalAlignment: Text.AlignHCenter
                elide: Text.ElideRight
            }
            Text {
                textFormat: Text.PlainText
                Layout.fillWidth: true
                visible: tile.note !== ""
                text: tile.note
                color: Theme.muted
                font.pixelSize: Theme.px(20)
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
                        { key: "messenger", title: i18nc("@title section", "Messages"), icon: "mail-message", colour: "#3498db" },
                        { key: "media", title: i18nc("@title section", "Media"), icon: "view-media-track", colour: "#e67e22" },
                        { key: "settings", title: i18nc("@title section", "Settings"), icon: "configure", colour: "#34495e" }
                    ].filter(s => s.key !== "messenger" || messengers.list.length > 0)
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
                textFormat: Text.PlainText
                Layout.topMargin: Theme.px(10)
                Layout.leftMargin: Theme.px(4)
                visible: carApps.count > 0
                text: i18nc("@title", "Applications")
                color: Theme.muted
                font.pixelSize: Theme.px(22)
            }
            GridLayout {
                Layout.fillWidth: true
                columns: page.columns
                rowSpacing: Theme.px(22)
                columnSpacing: Theme.px(22)
                Repeater {
                    model: carApps
                    delegate: Tile {
                        required property string appId
                        required property string name
                        required property string iconName
                        required property bool compatible
                        Layout.fillWidth: true
                        Layout.preferredWidth: 1
                        kind: "template"
                        title: name
                        icon: iconName
                        colour: Theme.surface2
                        note: compatible ? "" : i18nc("@info", "Needs another version")
                        onActivated: page.openApp(appId)
                    }
                }
            }
            Text {
                textFormat: Text.PlainText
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
