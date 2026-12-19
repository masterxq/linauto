// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Asked once when there are several messengers: which one the messages
// place of the rail opens from now on.
Item {
    id: page
    signal chosen(string id)
    readonly property string title: i18nc("@title section", "Messages")

    ColumnLayout {
        anchors.fill: parent
        spacing: Theme.px(22)
        Text {
            textFormat: Text.PlainText
            Layout.fillWidth: true
            text: i18nc("@info", "What should this place open from now on? You can change it in the settings.")
            color: Theme.muted
            font.pixelSize: Theme.px(28)
            wrapMode: Text.Wrap
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: Theme.px(22)
            Repeater {
                model: messengers.list
                delegate: Rectangle {
                    id: tile
                    required property var modelData
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    Layout.preferredWidth: 1
                    Layout.maximumWidth: Theme.px(420)
                    Layout.maximumHeight: Theme.px(360)
                    radius: Theme.px(28)
                    color: tileTap.pressed ? Theme.chip : Theme.surface
                    ColumnLayout {
                        anchors.centerIn: parent
                        width: parent.width - Theme.px(24)
                        spacing: Theme.px(16)
                        CarIcon {
                            Layout.alignment: Qt.AlignHCenter
                            source: tile.modelData.icon
                            size: 110
                            isMask: tile.modelData.kind === "sms"
                        }
                        Text {
                            textFormat: Text.PlainText
                            Layout.fillWidth: true
                            text: tile.modelData.name
                            color: Theme.text
                            font.pixelSize: Theme.px(32)
                            font.weight: Font.DemiBold
                            horizontalAlignment: Text.AlignHCenter
                            elide: Text.ElideRight
                        }
                        Text {
                            textFormat: Text.PlainText
                            Layout.fillWidth: true
                            visible: tile.modelData.unread > 0
                            text: i18ncp("@info", "%1 new", "%1 new", tile.modelData.unread)
                            color: Theme.muted
                            font.pixelSize: Theme.px(24)
                            horizontalAlignment: Text.AlignHCenter
                        }
                    }
                    TapHandler {
                        id: tileTap
                        gesturePolicy: TapHandler.ReleaseWithinBounds
                        onTapped: {
                            messengers.choose(tile.modelData.id);
                            page.chosen(tile.modelData.id);
                        }
                    }
                }
            }
            Item { Layout.fillWidth: true }
        }
    }
}
