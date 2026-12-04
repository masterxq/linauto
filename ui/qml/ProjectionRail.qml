// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.layershell as LayerShell

// Vertical bar at the driver side: home, back, clock.
Window {
    id: rail
    required property CarColors colors
    width: Kirigami.Units.gridUnit * 5
    color: colors.rail
    visible: true
    LayerShell.Window.scope: "linauto-rail"
    LayerShell.Window.layer: LayerShell.Window.LayerTop
    LayerShell.Window.anchors: LayerShell.Window.AnchorLeft | LayerShell.Window.AnchorTop | LayerShell.Window.AnchorBottom
    LayerShell.Window.exclusionZone: width
    LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityNone

    component RailButton: Item {
        id: button
        property string iconName
        signal activated()
        Layout.fillWidth: true
        Layout.preferredHeight: width
        Rectangle {
            anchors.fill: parent
            anchors.margins: Kirigami.Units.smallSpacing
            radius: Kirigami.Units.cornerRadius
            color: tap.pressed ? rail.colors.accent : "transparent"
        }
        Kirigami.Icon {
            anchors.centerIn: parent
            width: Kirigami.Units.iconSizes.medium
            height: width
            source: button.iconName
            color: rail.colors.railText
            isMask: true
        }
        TapHandler {
            id: tap
            enabled: button.enabled
            onTapped: button.activated()
        }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0
        RailButton {
            iconName: "go-home"
            onActivated: car.showHome()
        }
        RailButton {
            iconName: "go-previous"
            enabled: car.backAvailable
            opacity: enabled ? 1 : 0.4
            onActivated: car.back()
        }
        Item { Layout.fillHeight: true }
        Text {
            id: clock
            Layout.alignment: Qt.AlignHCenter
            Layout.bottomMargin: Kirigami.Units.largeSpacing
            color: rail.colors.railText
            font.pixelSize: Kirigami.Units.gridUnit * 1.2
            font.bold: true
            text: Qt.formatTime(new Date(), "hh:mm")
            Timer {
                interval: 10000
                running: true
                repeat: true
                onTriggered: clock.text = Qt.formatTime(new Date(), "hh:mm")
            }
        }
    }
}
