// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import "Glyphs.js" as Glyphs

// The lanes before a junction, the ones to use bright.
Row {
    id: row
    property var lanes: []
    property real available: 1000
    readonly property real size: Math.min(Theme.px(46), available / Math.max(1, lanes.length) - spacing)
    spacing: Theme.px(8)
    Repeater {
        model: row.lanes
        ArrowShape {
            required property var modelData
            width: row.size
            height: width
            opacity: modelData.use ? 1 : 0.4
            glyph: Glyphs.lane(modelData.arrows)
            color: "white"
            lineWidth: modelData.use ? 13 : 10
        }
    }
}
