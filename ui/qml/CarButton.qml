// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Button for the car: at least 88 design pixels high.
Rectangle {
    id: button
    property string text
    property string icon
    // normal | primary | good | bad
    property string style: "normal"
    property bool round: false
    property real size: round ? 104 : 88
    // SIM a call goes through, shown on the button
    property var sim: ({})
    signal clicked()
    /// Pressed longer; tapped is not sent then.
    signal held()

    readonly property color fg: style === "primary" ? Theme.accentText : (style === "good" || style === "bad") ? "white" : Theme.text
    implicitHeight: Theme.px(size)
    implicitWidth: round ? Theme.px(size) : row.implicitWidth + Theme.px(60)
    radius: round ? height / 2 : Theme.px(20)
    opacity: enabled ? 1 : 0.35
    color: {
        const base = style === "primary" ? Theme.accent : style === "good" ? Theme.good : style === "bad" ? Theme.bad : Theme.surface2;
        return tap.pressed ? Qt.darker(base, Theme.night ? 0.7 : 1.15) : base;
    }

    RowLayout {
        id: row
        anchors.centerIn: parent
        spacing: Theme.px(14)
        CarIcon {
            source: button.icon
            visible: button.icon !== ""
            size: button.round ? button.size * 0.42 : 36
            color: button.fg
        }
        Text {
            textFormat: Text.PlainText
            visible: button.text !== "" && !button.round
            text: button.text
            color: button.fg
            font.pixelSize: Theme.px(28)
            font.weight: button.style === "primary" ? Font.DemiBold : Font.Normal
        }
        SimIcon {
            sim: button.round ? null : button.sim
            size: 28
            color: button.fg
        }
    }
    // Round buttons carry it at the edge.
    Rectangle {
        visible: roundSim.known
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.margins: -Theme.px(4)
        width: Theme.px(40)
        height: width
        radius: width / 2
        color: Theme.surface
        SimIcon {
            id: roundSim
            anchors.centerIn: parent
            sim: button.round ? button.sim : null
            color: Theme.text
        }
    }
    TapHandler {
        gesturePolicy: TapHandler.ReleaseWithinBounds
        id: tap
        enabled: button.enabled
        onTapped: button.clicked()
        onLongPressed: button.held()
    }
}
