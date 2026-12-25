// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick

// Battery of the phone, standing, drawn like the icons of the reception:
// a plain shape, full from below, the rest of it dimmed. Red when low, with
// a bolt while charging.
Item {
    id: battery
    property int level: 0
    property bool charging: false
    property color color: Theme.railText
    /// What it stands on, for the bolt cut out of it.
    property color ground: Theme.rail
    property real size: 20
    readonly property bool low: level <= 15 && !charging
    readonly property color fill: low ? Theme.bad : color
    implicitHeight: Theme.px(size)
    implicitWidth: Math.round(implicitHeight * 0.6)

    component Shape: Item {
        property color color
        width: battery.width
        height: battery.height
        Rectangle {
            id: pole
            x: Math.round(parent.width * 0.28)
            width: parent.width - 2 * x
            height: Math.max(1, Math.round(parent.height * 0.12))
            color: parent.color
        }
        Rectangle {
            y: pole.height
            width: parent.width
            height: parent.height - y
            radius: Math.max(1, Math.round(parent.width * 0.1))
            color: parent.color
        }
    }
    Shape { color: battery.fill; opacity: 0.35 }
    Item {
        anchors.bottom: parent.bottom
        width: parent.width
        // The pole counts only when it is full.
        height: battery.level >= 98 ? parent.height : Math.max(Theme.px(3), Math.round(parent.height * 0.88 * battery.level / 100))
        clip: true
        Shape { anchors.bottom: parent.bottom; color: battery.fill }
    }
    CarIcon {
        visible: battery.charging
        anchors.centerIn: parent
        anchors.verticalCenterOffset: Math.round(battery.height * 0.06)
        source: "qrc:/linauto/icons/bolt.svg"
        size: battery.size * 0.72
        color: battery.ground
    }
}
