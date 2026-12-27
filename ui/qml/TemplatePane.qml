// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Template "pane": lines of label and value, an image, up to two buttons.
Card {
    id: pane
    property var view
    readonly property var c: view.content
    readonly property bool compact: view.overMap
    readonly property bool quiet: view.quiet
    readonly property real contentHeight: main.implicitHeight + 2 * Theme.px(padding)
    padding: compact ? 16 : 26

    RowLayout {
        anchors.fill: parent
        spacing: Theme.px(36)
        ColumnLayout {
            id: main
            Layout.fillWidth: true
            Layout.fillHeight: !pane.quiet
            Layout.alignment: Qt.AlignTop
            Layout.preferredHeight: pane.quiet ? Math.min(implicitHeight, parent.height) : implicitHeight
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
            // The buttons stay in view, however many lines there are.
            Flickable {
                Layout.fillWidth: true
                Layout.fillHeight: pane.quiet
                Layout.preferredHeight: lines.implicitHeight
                Layout.maximumHeight: lines.implicitHeight
                implicitHeight: lines.implicitHeight
                contentHeight: lines.implicitHeight
                interactive: contentHeight > height
                clip: interactive
                visible: (pane.c.rows || []).length > 0
                ColumnLayout {
                    id: lines
                    width: parent.width
                    spacing: Theme.px(pane.quiet ? 11 : 18)
                    Repeater {
                        model: pane.c.rows || []
                        delegate: GridLayout {
                            required property var modelData
                            required property int index
                            Layout.fillWidth: true
                            columns: pane.compact ? 2 : 1
                            rowSpacing: Theme.px(2)
                            columnSpacing: Theme.px(20)
                            Rectangle {
                                visible: pane.quiet && index > 0
                                Layout.columnSpan: 2
                                Layout.fillWidth: true
                                Layout.bottomMargin: Theme.px(9)
                                implicitHeight: 1
                                color: Theme.line
                            }
                            Text {
                                Layout.fillWidth: !pane.quiet
                                Layout.preferredWidth: pane.quiet ? Theme.px(190) : -1
                                text: modelData.title
                                textFormat: Text.PlainText
                                color: Theme.muted
                                font.pixelSize: Theme.px(pane.compact ? 28 : 22)
                                elide: Text.ElideRight
                            }
                            Text {
                                Layout.fillWidth: !pane.compact || pane.quiet
                                font.weight: pane.compact && !pane.quiet ? Font.DemiBold : Font.Normal
                                text: modelData.text
                                textFormat: Text.PlainText
                                color: Theme.text
                                font.pixelSize: Theme.px(29)
                                elide: Text.ElideRight
                            }
                        }
                    }
                }
            }
            Item { Layout.fillHeight: true; visible: !pane.quiet }
            RowLayout {
                uniformCellSizes: pane.quiet
                spacing: Theme.px(16)
                Repeater {
                    model: pane.c.actions || []
                    delegate: CarButton {
                        required property var modelData
                        Layout.fillWidth: pane.quiet
                        size: pane.quiet ? 80 : 88
                        icon: modelData.icon
                        text: modelData.title
                        style: pane.quiet ? "normal" : modelData.style === "primary" ? "primary" : modelData.style === "destructive" ? "bad" : "normal"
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
