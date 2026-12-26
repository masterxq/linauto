// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Centred note for empty lists.
ColumnLayout {
    id: note
    property string text
    property string icon
    spacing: Theme.px(16)
    CarIcon {
        Layout.alignment: Qt.AlignHCenter
        source: parent.icon
        visible: parent.icon !== ""
        size: 72
        color: Theme.muted
    }
    Text {
        textFormat: Text.PlainText
        Layout.alignment: Qt.AlignHCenter
        Layout.preferredWidth: Math.min(implicitWidth, Theme.px(620), note.parent ? note.parent.width : Infinity)
        text: parent.text
        color: Theme.muted
        font.pixelSize: Theme.px(26)
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
    }
}
