// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Shapes

// Draws one of the outlines of Glyphs.js.
Shape {
    id: root

    property var glyph: ({})
    property color color
    property real lineWidth: 13
    readonly property real unit: width / 100

    preferredRendererType: Shape.CurveRenderer

    ShapePath {
        strokeColor: Qt.alpha(root.color, 0.38)
        strokeWidth: root.lineWidth * root.unit
        fillColor: "transparent"
        joinStyle: ShapePath.RoundJoin
        capStyle: ShapePath.FlatCap
        scale: Qt.size(root.unit, root.unit)
        PathSvg { path: root.glyph.faint || "" }
    }
    ShapePath {
        strokeColor: root.color
        strokeWidth: root.lineWidth * root.unit
        fillColor: "transparent"
        joinStyle: ShapePath.RoundJoin
        capStyle: ShapePath.FlatCap
        scale: Qt.size(root.unit, root.unit)
        PathSvg { path: root.glyph.main || "" }
    }
    ShapePath {
        strokeColor: root.color
        strokeWidth: 8 * root.unit
        fillColor: "transparent"
        joinStyle: ShapePath.RoundJoin
        capStyle: ShapePath.RoundCap
        scale: Qt.size(root.unit, root.unit)
        PathSvg { path: root.glyph.line || "" }
    }
    ShapePath {
        strokeWidth: -1
        fillColor: root.color
        fillRule: ShapePath.WindingFill
        scale: Qt.size(root.unit, root.unit)
        PathSvg { path: root.glyph.head || "" }
    }
    ShapePath {
        strokeWidth: -1
        fillColor: root.color
        fillRule: ShapePath.OddEvenFill
        scale: Qt.size(root.unit, root.unit)
        PathSvg { path: root.glyph.disc || "" }
    }
}
