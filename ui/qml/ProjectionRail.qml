// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import org.kde.layershell as LayerShell

// Bar beside a projected application window: back to the user interface,
// back in the application, the other messengers beside a messenger, clock.
Window {
    id: rail
    width: Theme.px(120)
    color: Theme.rail
    visible: true
    LayerShell.Window.scope: "linauto-projection"
    LayerShell.Window.layer: LayerShell.Window.LayerTop
    LayerShell.Window.anchors: LayerShell.Window.AnchorLeft | LayerShell.Window.AnchorTop | LayerShell.Window.AnchorBottom
    LayerShell.Window.exclusionZone: width
    LayerShell.Window.keyboardInteractivity: LayerShell.Window.KeyboardInteractivityNone

    // Shows a messenger: the user interface for SMS and applications with
    // templates, another window for a projected one.
    signal openMessenger(string id)

    component RailButton: Rectangle {
        id: button
        property string icon
        property bool mask: true
        signal activated()
        Layout.alignment: Qt.AlignHCenter
        implicitWidth: Theme.px(96)
        implicitHeight: Theme.px(96)
        radius: Theme.px(22)
        opacity: enabled ? 1 : 0.4
        color: tap.pressed ? Theme.accent : "transparent"
        CarIcon {
            anchors.centerIn: parent
            source: button.icon
            size: button.mask ? 44 : 60
            isMask: button.mask
            color: Theme.railText
        }
        TapHandler {
            gesturePolicy: TapHandler.ReleaseWithinBounds
            id: tap
            enabled: button.enabled
            onTapped: button.activated()
        }
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.topMargin: Theme.px(14)
        anchors.bottomMargin: Theme.px(14)
        spacing: Theme.px(6)
        RailButton {
            icon: "go-home"
            onActivated: car.showHome()
        }
        RailButton {
            icon: "go-previous"
            enabled: car.backAvailable
            onActivated: car.back()
        }
        Repeater {
            model: messengers.has(car.activeApp) ? messengers.list.filter(m => m.id !== car.activeApp) : []
            delegate: RailButton {
                required property var modelData
                icon: modelData.icon
                mask: modelData.kind === "sms"
                onActivated: rail.openMessenger(modelData.id)
            }
        }
        Item { Layout.fillHeight: true }
        Text {
            textFormat: Text.PlainText
            id: clock
            Layout.alignment: Qt.AlignHCenter
            color: Theme.railText
            font.pixelSize: Theme.px(30)
            font.weight: Font.Bold
            text: new Date().toLocaleTimeString(Qt.locale(settings.localeName), Locale.ShortFormat)
            Timer {
                interval: 15000
                running: true
                repeat: true
                onTriggered: clock.text = new Date().toLocaleTimeString(Qt.locale(settings.localeName), Locale.ShortFormat)
            }
        }
    }
}
