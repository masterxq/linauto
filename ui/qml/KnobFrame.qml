// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick

// The frame around what the rotary controller of the car selects.
Rectangle {
    readonly property real gap: Theme.px(knob.zooming ? -10 : 5)
    visible: knob.rect.width > 0
    x: knob.rect.x - gap
    y: knob.rect.y - gap
    width: knob.rect.width + 2 * gap
    height: knob.rect.height + 2 * gap
    radius: knob.radius > 0 ? knob.radius + gap : Theme.px(14)
    color: "transparent"
    border.width: Theme.px(knob.zooming ? 12 : 6)
    border.color: Theme.accent
    // On the colour itself too.
    Rectangle {
        anchors.fill: parent
        anchors.margins: parent.border.width
        radius: Math.max(0, parent.radius - parent.border.width)
        color: "transparent"
        border.width: Theme.px(2)
        border.color: Theme.surface
    }
}
