// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Technical details: the way of the picture from the user interface to the
// car, step by step, and what the connection and the car report.
ColumnLayout {
    id: page
    Binding { target: diagnostics; property: "active"; value: page.visible && host.active }
    Component.onDestruction: diagnostics.active = false
    spacing: Theme.px(20)

    // The models are counts: new values change the texts, the
    // items stay.

    // The way of the picture; a step on a slower way than the hardware is
    // marked.
    Card {
        Layout.fillWidth: true
        implicitHeight: Theme.px(270)
        title: i18nc("@title", "Way of the picture")
        icon: "video-television"
        RowLayout {
            anchors.fill: parent
            spacing: Theme.px(8)
            Repeater {
                model: diagnostics.steps.length
                delegate: RowLayout {
                    id: step
                    required property int index
                    readonly property var entry: diagnostics.steps[index] || ({})
                    Layout.fillWidth: true
                    Layout.preferredWidth: 1
                    Layout.fillHeight: true
                    spacing: Theme.px(8)
                    CarIcon { visible: step.index > 0; source: "go-next"; size: 26; color: Theme.muted }
                    Rectangle {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        radius: Theme.px(18)
                        color: Theme.surface2
                        border.width: step.entry.slow ? Theme.px(3) : 0
                        border.color: Theme.bad
                        ColumnLayout {
                            anchors.fill: parent
                            anchors.margins: Theme.px(14)
                            spacing: Theme.px(2)
                            Text { Layout.fillWidth: true; textFormat: Text.PlainText; text: step.entry.name || ""; color: Theme.muted; font.pixelSize: Theme.px(21); font.weight: Font.DemiBold; elide: Text.ElideRight }
                            Text { Layout.fillWidth: true; textFormat: Text.PlainText; text: step.entry.value || ""; color: Theme.text; font.pixelSize: Theme.px(27); font.weight: Font.Bold; elide: Text.ElideRight }
                            Text { Layout.fillWidth: true; Layout.fillHeight: true; textFormat: Text.PlainText; text: step.entry.detail || ""; color: Theme.muted; font.pixelSize: Theme.px(20); wrapMode: Text.Wrap; elide: Text.ElideRight }
                        }
                    }
                }
            }
        }
    }
    RowLayout {
        Layout.fillWidth: true
        Layout.fillHeight: true
        spacing: Theme.px(20)
        Repeater {
            model: diagnostics.groups.length
            delegate: Card {
                id: group
                required property int index
                readonly property var entry: diagnostics.groups[index] || ({})
                readonly property var values: entry.lines || []
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredWidth: 1
                title: entry.name || ""
                icon: entry.icon === "car" ? "qrc:/linauto/icons/car.svg" : entry.icon || ""
                Flickable {
                    anchors.fill: parent
                    clip: true
                    contentHeight: lines.implicitHeight
                    interactive: contentHeight > height
                    ColumnLayout {
                        id: lines
                        width: parent.width
                        spacing: Theme.px(8)
                        Repeater {
                            model: group.values.length
                            delegate: RowLayout {
                                required property int index
                                readonly property var entry: group.values[index] || ["", "", false]
                                Layout.fillWidth: true
                                Text { textFormat: Text.PlainText; text: parent.entry[0]; color: Theme.muted; font.pixelSize: Theme.px(23) }
                                Text {
                                    Layout.fillWidth: true
                                    textFormat: Text.PlainText
                                    text: parent.entry[1]
                                    color: parent.entry[2] ? Theme.bad : Theme.text
                                    font.pixelSize: Theme.px(23)
                                    font.weight: Font.DemiBold
                                    horizontalAlignment: Text.AlignRight
                                    elide: Text.ElideRight
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
