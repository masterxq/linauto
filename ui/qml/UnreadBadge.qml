// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick

// The red number: what is unread behind a way to it (a place, an
// application, an account).
Rectangle {
    id: badge
    property int count: 0
    visible: count > 0
    implicitHeight: Theme.px(30)
    implicitWidth: Math.max(implicitHeight, number.implicitWidth + Theme.px(16))
    radius: height / 2
    color: Theme.bad
    Text {
        id: number
        textFormat: Text.PlainText
        anchors.centerIn: parent
        text: badge.count > 99 ? "99+" : badge.count
        color: "white"
        font.pixelSize: Theme.px(20)
        font.weight: Font.Bold
    }
}
