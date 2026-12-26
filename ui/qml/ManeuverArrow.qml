// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import "Glyphs.js" as Glyphs

// The arrow of a manoeuvre as a navigation application describes it.
Item {
    id: arrow
    property var maneuver: ({})
    property real size: 88
    property color color: "white"
    readonly property var glyph: Glyphs.maneuver(maneuver.type || "unknown", typeof maneuver.angle === "number" ? turned(maneuver.angle) : undefined)
    implicitWidth: Theme.px(size)
    implicitHeight: Theme.px(size)

    // Way out of a roundabout: 180 is straight on (from the way in), the
    // outlines count from straight on, clockwise.
    function turned(angle) {
        const a = (angle - 180) % 360;
        return a > 180 ? a - 360 : a <= -180 ? a + 360 : a;
    }

    ArrowShape {
        width: arrow.width
        height: arrow.height
        glyph: arrow.glyph
        color: arrow.color
        transform: Scale {
            origin.x: arrow.width / 2
            xScale: arrow.glyph.mirrored ? -1 : 1
        }
    }
    Text {
        visible: arrow.glyph.number !== undefined && arrow.maneuver.exit > 0
        x: (arrow.glyph.number ? arrow.glyph.number[0] : 50) * arrow.width / 100 - width / 2
        y: (arrow.glyph.number ? arrow.glyph.number[1] : 50) * arrow.height / 100 - height / 2
        text: arrow.maneuver.exit || ""
        color: arrow.color
        font.pixelSize: Math.max(1, Math.round(0.23 * arrow.width))
        font.weight: Font.Bold
    }
}
