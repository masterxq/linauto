// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Tabs: [{key, text, icon}]
RowLayout {
    id: tabs
    property var model: []
    property string current
    signal chosen(string key)
    spacing: Theme.px(12)

    Repeater {
        model: tabs.model
        delegate: Rectangle {
            id: tab
            required property var modelData
            readonly property bool on: tabs.current === modelData.key
            implicitHeight: Theme.px(72)
            implicitWidth: tabRow.implicitWidth + Theme.px(60)
            radius: height / 2
            color: on ? Theme.accent : tabTap.pressed ? Theme.chip : Theme.surface2
            RowLayout {
                id: tabRow
                anchors.centerIn: parent
                spacing: Theme.px(10)
                CarIcon {
                    source: tab.modelData.icon || ""
                    visible: !!tab.modelData.icon
                    size: 30
                    color: tab.on ? Theme.accentText : Theme.text
                }
                Text {
                    textFormat: Text.PlainText
                    text: tab.modelData.text
                    color: tab.on ? Theme.accentText : Theme.text
                    font.pixelSize: Theme.px(26)
                    font.weight: tab.on ? Font.DemiBold : Font.Normal
                }
            }
            TapHandler {
                gesturePolicy: TapHandler.ReleaseWithinBounds
                id: tabTap
                onTapped: tabs.chosen(tab.modelData.key)
            }
        }
    }
}
