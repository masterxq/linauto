// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.layershell as LayerShell

// Home screen behind all application windows: applications to start.
Window {
    id: home
    required property CarColors colors
    color: colors.background
    visible: true
    LayerShell.Window.scope: "linauto-home"
    LayerShell.Window.layer: LayerShell.Window.LayerBackground
    LayerShell.Window.anchors: LayerShell.Window.AnchorLeft | LayerShell.Window.AnchorRight | LayerShell.Window.AnchorTop | LayerShell.Window.AnchorBottom
    LayerShell.Window.exclusionZone: -1
    LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityNone

    ColumnLayout {
        // Leave room for the rail, which overlaps the home screen.
        anchors.fill: parent
        anchors.leftMargin: Kirigami.Units.gridUnit * 5 + Kirigami.Units.largeSpacing
        anchors.margins: Kirigami.Units.largeSpacing
        spacing: Kirigami.Units.largeSpacing

        Text {
            Layout.fillWidth: true
            text: session.connected ? session.carName : ""
            color: home.colors.text
            font.pixelSize: Kirigami.Units.gridUnit * 1.4
            elide: Text.ElideRight
        }
        Text {
            Layout.fillWidth: true
            visible: session.restricted
            text: qsTr("Some functions are limited while driving")
            color: home.colors.text
            font.pixelSize: Kirigami.Units.gridUnit
        }

        GridView {
            id: grid
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            model: apps
            cellWidth: Kirigami.Units.gridUnit * 8
            cellHeight: Kirigami.Units.gridUnit * 8
            delegate: Item {
                id: tile
                required property int index
                required property string name
                required property string iconName
                width: grid.cellWidth
                height: grid.cellHeight
                Rectangle {
                    anchors.fill: parent
                    anchors.margins: Kirigami.Units.smallSpacing
                    radius: Kirigami.Units.cornerRadius * 2
                    color: tileTap.pressed ? home.colors.accent : home.colors.surface
                }
                ColumnLayout {
                    anchors.centerIn: parent
                    width: parent.width - Kirigami.Units.largeSpacing * 2
                    Kirigami.Icon {
                        Layout.alignment: Qt.AlignHCenter
                        Layout.preferredWidth: Kirigami.Units.iconSizes.large
                        Layout.preferredHeight: Kirigami.Units.iconSizes.large
                        source: tile.iconName
                    }
                    Text {
                        Layout.fillWidth: true
                        horizontalAlignment: Text.AlignHCenter
                        text: tile.name
                        color: home.colors.text
                        elide: Text.ElideRight
                    }
                }
                TapHandler {
                    id: tileTap
                    onTapped: apps.launch(tile.index)
                }
            }
        }
        Text {
            visible: grid.count === 0
            text: qsTr("No applications are enabled for the car")
            color: home.colors.text
        }
    }
}
