// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// An account to choose, the number of its unread messages on the corner.
Rectangle {
    id: chip
    // {id, title, icon, count}
    property var account: ({})
    property bool on: false
    // Opens the other accounts.
    property bool opens: false
    property bool counted: true
    property bool large: false
    property color rest: Theme.surface2
    property real maximumWidth: Infinity
    readonly property real side: Theme.px(large ? 34 : 24)
    signal tapped()
    implicitHeight: Theme.px(large ? 92 : 72)
    implicitWidth: Math.min(maximumWidth, line.implicitWidth + 2 * side)
    radius: height / 2
    color: on ? Theme.accent : chipTap.pressed ? Theme.chip : rest
    RowLayout {
        id: line
        anchors.centerIn: parent
        width: Math.min(implicitWidth, chip.width - 2 * chip.side)
        spacing: Theme.px(10)
        CarIcon { visible: !!chip.account.icon; source: chip.account.icon || ""; size: chip.large ? 36 : 30; color: chip.on ? Theme.accentText : Theme.text }
        Text {
            Layout.fillWidth: true
            textFormat: Text.PlainText
            text: chip.account.title || ""
            color: chip.on ? Theme.accentText : Theme.text
            font.pixelSize: Theme.px(chip.large ? 30 : 26)
            font.weight: chip.on ? Font.DemiBold : Font.Normal
            elide: Text.ElideRight
        }
        CarIcon { visible: chip.opens; source: "go-down"; size: 26; color: chip.on ? Theme.accentText : Theme.text }
    }
    UnreadBadge {
        count: chip.counted ? chip.account.count || 0 : 0
        anchors.top: parent.top
        anchors.right: parent.right
        anchors.topMargin: -Theme.px(6)
        anchors.rightMargin: Theme.px(chip.large ? 4 : 0)
    }
    TapHandler { id: chipTap; gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: chip.tapped() }
}
