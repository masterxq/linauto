// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import QtQuick.Window

// Safe mode: the car user interface ended unexpectedly several times. No
// data sources of other programs; the compositor starts the full user
// interface again later, or when this one quits ("Try again").
Window {
    id: win
    visible: false
    color: Theme.bg
    title: "linauto"

    readonly property var margins: layerShell ? car.pictureMargins : ({ left: 0, top: 0, right: 0, bottom: 0 })

    Binding { target: Theme; property: "u"; value: Math.max(0.3, screen.height / 720) }
    Binding { target: Theme; property: "night"; value: settings.theme === 2 || (settings.theme === 0 && session.nightMode) }

    Item {
        id: screen
        x: win.margins.left
        y: win.margins.top
        width: win.width - win.margins.left - win.margins.right
        height: win.height - win.margins.top - win.margins.bottom
        focus: true

        ColumnLayout {
            anchors.centerIn: parent
            width: Math.min(parent.width - Theme.px(80), Theme.px(1100))
            spacing: Theme.px(24)

            CarIcon {
                Layout.alignment: Qt.AlignHCenter
                source: "dialog-warning"
                size: 96
                color: Theme.muted
            }
            Text {
                Layout.fillWidth: true
                textFormat: Text.PlainText
                text: i18nc("@title safe mode of the car user interface", "The car display had a problem")
                color: Theme.text
                font.pixelSize: Theme.px(40)
                font.weight: Font.DemiBold
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
            }
            Text {
                Layout.fillWidth: true
                textFormat: Text.PlainText
                text: i18nc("@info safe mode of the car user interface",
                            "It stopped unexpectedly several times. For now it shows no messages, calls or media; sound keeps playing. It tries again by itself.")
                color: Theme.muted
                font.pixelSize: Theme.px(28)
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
            }
            CarButton {
                Layout.alignment: Qt.AlignHCenter
                Layout.topMargin: Theme.px(16)
                style: "primary"
                icon: "view-refresh"
                text: i18nc("@action:button safe mode of the car user interface", "Try again")
                onClicked: Qt.quit()
            }
        }
    }
}
