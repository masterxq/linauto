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
    anchors.topMargin: Theme.px(16)
    anchors.horizontalCenter: parent.horizontalCenter
    anchors.horizontalCenterOffset: Theme.px(60)
    width: Math.min(Theme.px(1180), parent.width - Theme.px(200))
    height: Theme.px(120)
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
        onTapped: {
            toast.visible = false;
            toast.activated(toast.banner);
        }
    }
    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: Theme.px(22)
        anchors.rightMargin: Theme.px(22)
        spacing: Theme.px(22)
        Avatar {
            size: 76
            icon: toast.banner.icon || "notifications"
            colour: Theme.accent
        }
        ColumnLayout {
            Layout.fillWidth: true
            spacing: Theme.px(2)
            Text {
                Layout.fillWidth: true
                text: toast.banner.title || ""
                color: Theme.text
                font.pixelSize: Theme.px(28)
                font.weight: Font.Bold
                elide: Text.ElideRight
            }
            Text {
                Layout.fillWidth: true
                text: toast.banner.text || ""
                color: Theme.muted
                font.pixelSize: Theme.px(24)
                elide: Text.ElideRight
            }
        }
        Rectangle {
            implicitWidth: Theme.px(80)
            implicitHeight: Theme.px(80)
            radius: Theme.px(20)
            color: closeTap.pressed ? Theme.chip : Theme.surface2
            CarIcon { anchors.centerIn: parent; source: "window-close"; size: 36 }
            TapHandler { id: closeTap; onTapped: toast.visible = false }
        }
    }
}
