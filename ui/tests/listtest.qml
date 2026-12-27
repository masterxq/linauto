// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import "../qml"

Item {
    id: view
    property var screen: fake
    readonly property var content: screen.content
    readonly property bool hasContent: true
    readonly property bool shown: true
    readonly property bool overMap: false
    readonly property bool actionsOutside: true
    signal action(var screen, var action, string row)
    function tapRow(row) {}
    TemplateList {
        anchors.fill: parent
        view: view
    }
}
