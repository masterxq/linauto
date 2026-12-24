// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// The current call across the top: answer and decline while ringing, hang
// up otherwise; with several SIMs the one of the call.
Rectangle {
    id: banner
    readonly property var call: host.call
    readonly property bool shown: call.state !== undefined
    visible: shown
    anchors.top: parent.top
    anchors.left: parent.left
    anchors.right: parent.right
    anchors.margins: Theme.px(16)
    anchors.leftMargin: Theme.px(144)
    anchors.rightMargin: Theme.px(24)
    height: Theme.px(150)
    radius: Theme.px(30)
    color: Theme.surface
    border.width: Theme.px(3)
    border.color: call.ringing ? Theme.good : Theme.accent
    z: 30

    property int seconds: 0
    Timer {
        running: banner.shown && banner.call.state === 4
        interval: 1000
        repeat: true
        triggeredOnStart: true
        onTriggered: banner.seconds = banner.call.activeSince ? Math.max(0, (Date.now() - banner.call.activeSince.getTime()) / 1000) : 0
    }
    function duration(s) {
        s = Math.floor(s);
        const m = Math.floor(s / 60);
        return m + ":" + String(s % 60).padStart(2, "0");
    }
    // Touches on the banner do not reach what lies behind it.
    MouseArea { anchors.fill: parent }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: Theme.px(30)
        anchors.rightMargin: Theme.px(30)
        spacing: Theme.px(28)
        Avatar {
            size: 104
            photo: banner.call.photo || ""
            initials: banner.call.initials || ""
            colour: banner.call.colour || Theme.muted
            icon: (banner.call.initials || "") === "" && (banner.call.photo || "") === "" ? "call-start" : ""
        }
        ColumnLayout {
            Layout.fillWidth: true
            spacing: Theme.px(4)
            Text {
                textFormat: Text.PlainText
                Layout.fillWidth: true
                text: banner.call.title || ""
                color: Theme.text
                font.pixelSize: Theme.px(38)
                font.weight: Font.Bold
                elide: Text.ElideRight
            }
            Text {
                textFormat: Text.PlainText
                Layout.fillWidth: true
                text: {
                    const parts = [];
                    if (banner.call.ringing)
                        parts.push(i18nc("@info call state", "Incoming call"));
                    else if (banner.call.state === 4)
                        parts.push(i18nc("@info call state with duration", "Call %1", banner.duration(banner.seconds)));
                    else if (banner.call.state === 5)
                        parts.push(i18nc("@info call state", "On hold"));
                    else
                        parts.push(i18nc("@info call state", "Calling…"));
                    if (banner.call.number)
                        parts.push(banner.call.number);
                    return parts.join(" · ");
                }
                color: Theme.muted
                font.pixelSize: Theme.px(24)
                elide: Text.ElideRight
            }
            RowLayout {
                visible: callSim.known
                spacing: Theme.px(10)
                SimIcon {
                    id: callSim
                    sim: banner.call.sim
                    size: 26
                    color: Theme.text
                }
                Text {
                    textFormat: Text.PlainText
                    text: banner.call.sim && banner.call.sim.name || ""
                    color: Theme.text
                    font.pixelSize: Theme.px(22)
                }
            }
        }
        CarButton {
            visible: !!banner.call.ringing
            style: "bad"
            icon: "call-stop"
            text: i18nc("@action:button", "Decline")
            onClicked: host.hangUp()
        }
        CarButton {
            visible: !!banner.call.ringing
            style: "good"
            icon: "call-start"
            text: i18nc("@action:button", "Answer")
            onClicked: host.accept()
        }
        CarButton {
            visible: !banner.call.ringing
            style: "bad"
            icon: "call-stop"
            text: i18nc("@action:button", "Hang up")
            onClicked: host.hangUp()
        }
    }
}
