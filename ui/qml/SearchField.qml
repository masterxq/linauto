// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Search field of a template: opens the text input of the host.
Rectangle {
    id: field
    property var view
    readonly property var c: view ? view.content : ({})
    // In a line with buttons, and shaped like them.
    property bool low: false
    implicitHeight: Theme.px(low ? 80 : 88)
    radius: low ? Theme.px(20) : height / 2
    color: fieldTap.pressed ? Theme.chip : low || view && view.overMap ? Theme.surface2 : Theme.surface
    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: Theme.px(field.low ? 24 : 30)
        anchors.rightMargin: Theme.px(field.low ? 24 : 30)
        spacing: Theme.px(16)
        CarIcon { visible: !field.low; source: "search"; size: 36; color: Theme.muted }
        Text {
            Layout.fillWidth: true
            text: field.c.query || field.c.hint || i18nc("@info:placeholder", "Search")
            textFormat: Text.PlainText
            color: field.c.query ? Theme.text : Theme.muted
            font.pixelSize: Theme.px(28)
            elide: Text.ElideRight
        }
    }
    TapHandler {
        id: fieldTap
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onTapped: field.view.action(field.view.screen, { id: "", title: field.c.hint || field.c.title,
                                                         input: { field: field.c.field, prompt: field.c.hint || field.c.title, confirm: false, typing: field.c.typing || "" } }, "")
    }
}
