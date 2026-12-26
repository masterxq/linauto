// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Colours and sizes of the car user interface. Sizes are given in design
// pixels: 1.5 of them make one density-independent pixel of the car (1/160
// inch at the density the car states), so a 1920x720 display at 240 dpi
// shows 1920x720 of them. `u` scales them to the display.
QtObject {
    // Logical pixels per design pixel (Main.qml).
    property real u: 1
    property bool night: false

    readonly property color bg: night ? "#0c1014" : "#e9edf2"
    readonly property color surface: night ? "#161c23" : "#ffffff"
    readonly property color surface2: night ? "#1d242c" : "#f3f5f8"
    readonly property color text: night ? "#dce3ea" : "#1c2126"
    readonly property color muted: night ? "#8a97a5" : "#5d6874"
    readonly property color line: night ? "#28313b" : "#d5dbe2"
    readonly property color accent: night ? "#3daee9" : "#1d99f3"
    readonly property color accentText: night ? "#08121a" : "#ffffff"
    readonly property color rail: night ? "#080b0e" : "#20262d"
    readonly property color railText: night ? "#b9c4cf" : "#dfe5eb"
    // The next manoeuvre, dark by day too.
    readonly property color turn: night ? "#11171d" : "#20262d"
    readonly property color good: night ? "#2ecc71" : "#27ae60"
    readonly property color bad: night ? "#ed5565" : "#da4453"
    readonly property color chip: night ? "#232c36" : "#e1e8ef"
    readonly property color scrim: night ? "#a0000000" : "#73000000"

    function px(v) { return Math.round(v * u) }
}
