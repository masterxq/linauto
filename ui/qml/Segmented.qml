// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Choice of one value: options [{value, text}], current value, values that
// may not be chosen (shown struck through).
Rectangle {
    id: seg
    property var options: []
    property var current
    property var locked: []
    property real fontSize: 22
    signal chosen(var value)
    signal refused(var value)

    implicitWidth: row.implicitWidth + Theme.px(10)
    implicitHeight: Theme.px(72)
    radius: Theme.px(18)
    color: Theme.surface2

    RowLayout {
        id: row
        anchors.centerIn: parent
        spacing: Theme.px(4)
        Repeater {
            model: seg.options
            delegate: Rectangle {
                id: option
                required property var modelData
                readonly property bool on: seg.current === modelData.value
                readonly property bool isLocked: !on && seg.locked.indexOf(modelData.value) >= 0
                implicitHeight: Theme.px(62)
                implicitWidth: label.implicitWidth + Theme.px(32)
                radius: Theme.px(14)
                color: on ? Theme.accent : optionTap.pressed ? Theme.chip : "transparent"
                opacity: isLocked ? 0.35 : 1
                Text {
                    textFormat: Text.PlainText
                    id: label
                    anchors.centerIn: parent
                    text: option.modelData.text
                    color: option.on ? Theme.accentText : Theme.text
                    font.pixelSize: Theme.px(seg.fontSize)
                    font.weight: option.on ? Font.DemiBold : Font.Normal
                    font.strikeout: option.isLocked
                }
                TapHandler {
                    gesturePolicy: TapHandler.ReleaseWithinBounds
                    id: optionTap
                    onTapped: option.isLocked ? seg.refused(option.modelData.value) : seg.chosen(option.modelData.value)
                }
            }
        }
    }
}
