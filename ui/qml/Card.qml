// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Rounded surface with an optional heading.
Rectangle {
    id: card
    property string title
    property string icon
    default property alias content: body.data
    property real padding: 26
    color: Theme.surface
    radius: Theme.px(28)

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: Theme.px(card.padding)
        spacing: Theme.px(14)
        RowLayout {
            visible: card.title !== ""
            spacing: Theme.px(12)
            CarIcon { source: card.icon; size: 28; color: Theme.muted; visible: card.icon !== "" }
            Text {
                textFormat: Text.PlainText
                Layout.fillWidth: true
                text: card.title
                color: Theme.muted
                font.pixelSize: Theme.px(26)
                font.weight: Font.DemiBold
                elide: Text.ElideRight
            }
        }
        Item {
            id: body
            Layout.fillWidth: true
            Layout.fillHeight: true
        }
    }
}
