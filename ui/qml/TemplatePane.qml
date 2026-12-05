// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Template "pane": lines of label and value, an image, up to two buttons.
Card {
    id: pane
    property var view
    readonly property var c: view.content

    RowLayout {
        anchors.fill: parent
        spacing: Theme.px(36)
        ColumnLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: Theme.px(18)
            Repeater {
                model: pane.c.rows || []
                delegate: ColumnLayout {
                    required property var modelData
                    Layout.fillWidth: true
                    spacing: Theme.px(2)
                    Text {
                        Layout.fillWidth: true
                        text: modelData.title
                        textFormat: Text.PlainText
                        color: Theme.muted
                        font.pixelSize: Theme.px(22)
                        elide: Text.ElideRight
                    }
                    Text {
                        Layout.fillWidth: true
                        text: modelData.text
                        textFormat: Text.PlainText
                        color: Theme.text
                        font.pixelSize: Theme.px(29)
                        elide: Text.ElideRight
                    }
                }
            }
            EmptyNote {
                Layout.fillWidth: true
                visible: !!pane.c.reduced
                icon: "view-hidden"
                text: i18nc("@info", "Content hidden")
            }
            Item { Layout.fillHeight: true }
            RowLayout {
                spacing: Theme.px(16)
                Repeater {
                    model: pane.c.actions || []
                    delegate: CarButton {
                        required property var modelData
                        icon: modelData.icon
                        text: modelData.title
                        style: modelData.style === "primary" ? "primary" : modelData.style === "destructive" ? "bad" : "normal"
                        enabled: modelData.enabled
                        onClicked: pane.view.action(pane.view.screen, modelData, "")
                    }
                }
            }
        }
        AppImage {
            Layout.alignment: Qt.AlignTop
            visible: !!(pane.c.image && pane.c.image.source)
            image: pane.c.image || ({})
            size: 300
        }
    }
}
