// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick

// Colours of the car shell; the car's night mode selects the dark set.
QtObject {
    property bool night: false
    readonly property color background: night ? "#101418" : "#e8ecf0"
    readonly property color surface: night ? "#1c2228" : "#ffffff"
    readonly property color rail: night ? "#05080a" : "#2a3440"
    readonly property color text: night ? "#c8d0d8" : "#18202a"
    readonly property color railText: night ? "#a0acb8" : "#f0f4f8"
    readonly property color accent: night ? "#3d7ab8" : "#2f80d0"
}
