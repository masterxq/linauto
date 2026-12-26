// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Template "pane": lines of label and value, an image, up to two buttons.
Card {
    id: pane
    property var view
    readonly property var c: view.content
    readonly property bool compact: view.overMap
    readonly property real contentHeight: main.implicitHeight + 2 * Theme.px(padding)
    padding: compact ? 16 : 26

    RowLayout {
        anchors.fill: parent
        spacing: Theme.px(36)
        ColumnLayout {
            id: main
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: Theme.px(18)
            Text {
                Layout.fillWidth: true
                visible: text !== ""
                text: pane.c.subtitle || ""
                textFormat: Text.PlainText
                color: Theme.muted
                font.pixelSize: Theme.px(26)
                elide: Text.ElideRight
            }
            Repeater {
                model: pane.c.rows || []
                delegate: GridLayout {
                    required property var modelData
                    Layout.fillWidth: true
                    columns: pane.compact ? 2 : 1
                    rowSpacing: Theme.px(2)
                    columnSpacing: Theme.px(20)
                    Text {
                        Layout.fillWidth: true
                        text: modelData.title
                        textFormat: Text.PlainText
                        color: Theme.muted
                        font.pixelSize: Theme.px(pane.compact ? 28 : 22)
                        elide: Text.ElideRight
                    }
                    Text {
                        Layout.fillWidth: !pane.compact
                        font.weight: pane.compact ? Font.DemiBold : Font.Normal
                        text: modelData.text
                        textFormat: Text.PlainText
                        color: Theme.text
                        font.pixelSize: Theme.px(29)
                        elide: Text.ElideRight
                    }
                }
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
