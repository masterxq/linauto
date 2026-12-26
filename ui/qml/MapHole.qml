// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Shapes

// The background of the user interface, open where the map is to be seen.
Shape {
    id: ground
    // The item that shows the map, or null; its corners are rounded.
    property Item hole: null
    property real radius: 0
    property color color
    // The item moves with what is around it.
    property rect at: Qt.rect(0, 0, 0, 0)
    function look() {
        const r = hole && hole.visible ? hole.mapToItem(ground, 0, 0, hole.width, hole.height) : Qt.rect(0, 0, 0, 0);
        if (r.x !== at.x || r.y !== at.y || r.width !== at.width || r.height !== at.height)
            at = r;
    }
    FrameAnimation {
        running: ground.visible && ground.Window.window !== null && settling.running
        onTriggered: ground.look()
    }
    Timer { id: settling; interval: 400 }
    onHoleChanged: { look(); settling.restart() }
    onWidthChanged: settling.restart()
    onHeightChanged: settling.restart()
    Connections {
        target: ground.hole
        function onWidthChanged() { ground.look(); settling.restart() }
        function onHeightChanged() { ground.look(); settling.restart() }
        function onXChanged() { ground.look(); settling.restart() }
        function onYChanged() { ground.look(); settling.restart() }
        function onVisibleChanged() { ground.look(); settling.restart() }
    }
    ShapePath {
        strokeWidth: -1
        fillColor: ground.color
        fillRule: ShapePath.OddEvenFill
        PathRectangle { width: ground.width; height: ground.height }
        PathRectangle { x: ground.at.x; y: ground.at.y; width: ground.at.width; height: ground.at.height; radius: ground.radius }
    }
}
