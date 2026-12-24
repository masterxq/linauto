// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// A new message or notification for six seconds at the top.
Rectangle {
    id: toast
    property var banner: ({})
    signal activated(var banner)

    function show(b) {
        banner = b;
        visible = true;
        hideTimer.restart();
    }

    visible: false
    anchors.top: parent.top
    anchors.topMargin: Theme.px(6)
    anchors.horizontalCenter: parent.horizontalCenter
    anchors.horizontalCenterOffset: Theme.px(60)
    width: Math.min(Theme.px(1180), parent.width - Theme.px(200))
    height: Theme.px(84)
    radius: Theme.px(28)
    color: Theme.surface
    border.width: Theme.px(2)
    border.color: Theme.line
    z: 25

    Timer {
        id: hideTimer
        interval: 6000
        onTriggered: toast.visible = false
    }
    Connections {
        target: host
        function onActiveChanged() { toast.visible = false }
    }
    TapHandler {
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onTapped: {
            toast.visible = false;
            toast.activated(toast.banner);
        }
    }
    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: Theme.px(14)
        anchors.rightMargin: Theme.px(8)
        spacing: Theme.px(22)
        Avatar {
            size: 60
            icon: toast.banner.icon || "notifications"
            colour: Theme.accent
        }
        ColumnLayout {
            Layout.fillWidth: true
            spacing: Theme.px(2)
            Text {
                Layout.fillWidth: true
                text: toast.banner.title || ""
                textFormat: Text.PlainText
                color: Theme.text
                font.pixelSize: Theme.px(26)
                font.weight: Font.Bold
                elide: Text.ElideRight
            }
            Text {
                Layout.fillWidth: true
                text: toast.banner.text || ""
                textFormat: Text.PlainText
                color: Theme.muted
                font.pixelSize: Theme.px(22)
                elide: Text.ElideRight
            }
        }
        // Messages are read by themselves (setting "automatic"), here, or
        // not at all.
        Rectangle {
            visible: carVoice.canRead && settings.readAloud === 1 && (toast.banner.kind === "sms" || toast.banner.message === true)
            implicitWidth: Theme.px(68)
            implicitHeight: Theme.px(68)
            radius: Theme.px(18)
            color: readTap.pressed ? Theme.chip : Theme.surface2
            CarIcon { anchors.centerIn: parent; source: "audio-volume-high"; size: 36 }
            TapHandler {
                id: readTap
                gesturePolicy: TapHandler.ReleaseWithinBounds
                onTapped: {
                    carVoice.readBanner(toast.banner);
                    toast.visible = false;
                }
            }
        }
        Rectangle {
            implicitWidth: Theme.px(68)
            implicitHeight: Theme.px(68)
            radius: Theme.px(18)
            color: closeTap.pressed ? Theme.chip : Theme.surface2
            CarIcon { anchors.centerIn: parent; source: "window-close"; size: 36 }
            TapHandler { id: closeTap; gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: toast.visible = false }
        }
    }
}
