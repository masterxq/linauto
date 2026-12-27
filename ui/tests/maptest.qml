// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import "../qml"

Rectangle {
    property bool night: true
    property real scale_: 1
    color: night ? "#28313b" : "#cfd8d2"
    onNightChanged: Theme.night = night
    onScale_Changed: Theme.u = scale_
    Component.onCompleted: { Theme.night = night; Theme.u = scale_ }
    MapPage {
        objectName: "page"
        anchors.fill: parent
        onNotice: text => fakeApps.notice(text)
        onInput: target => fakeApps.input()
    }
}
