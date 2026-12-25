// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Reception of the SIMs side by side in the order of their slots, as in the
// status bar of the phone. The one with the data connection names its
// network in the free corner of its triangle.
Row {
    id: reception
    // Height of the triangles.
    property real size: 20
    property color color: Theme.text
    readonly property real h: Theme.px(size)
    spacing: Theme.px(size * 0.2)

    component Triangle: Canvas {
        property real part: 1
        property color ink: reception.color
        width: reception.h
        height: reception.h
        onInkChanged: requestPaint()
        onPartChanged: requestPaint()
        onPaint: {
            const c = getContext("2d");
            c.reset();
            const w = width, x = w * part;
            c.fillStyle = Qt.rgba(ink.r, ink.g, ink.b, 0.35);
            c.beginPath(); c.moveTo(0, w); c.lineTo(w, 0); c.lineTo(w, w); c.fill();
            c.fillStyle = ink;
            c.beginPath(); c.moveTo(0, w); c.lineTo(x, w - x); c.lineTo(x, w); c.fill();
        }
    }
    Repeater {
        model: vitals.sims
        delegate: Item {
            required property var modelData
            readonly property bool named: !!modelData.network
            // The name reaches out of its corner to the left.
            readonly property real lead: named ? Math.max(0, Math.round(name.implicitWidth - reception.h * 0.38)) : 0
            width: lead + reception.h
            height: reception.h
            Triangle { x: parent.lead; part: modelData.signal / 100 }
            Text {
                id: name
                visible: parent.named
                textFormat: Text.PlainText
                text: modelData.network || ""
                color: reception.color
                font.pixelSize: Math.round(reception.h * 0.58)
                font.weight: Font.Bold
                y: -Math.round(reception.h * 0.17)
            }
        }
    }
}
