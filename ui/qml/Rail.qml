// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Bar at the driver side: the sections and the clock.
Rectangle {
    id: rail
    property string current
    signal chosen(string name)
    width: Theme.px(120)
    color: Theme.rail

    component RailButton: Rectangle {
        id: button
        property string name
        property string icon
        property int badge: 0
        Layout.alignment: Qt.AlignHCenter
        implicitWidth: Theme.px(96)
        implicitHeight: Theme.px(96)
        radius: Theme.px(22)
        readonly property bool on: rail.current === name || (name === "apps" && (rail.current === "settings" || rail.current === "app"))
        color: on ? Theme.accent : tap.pressed ? Qt.lighter(Theme.rail, 1.8) : "transparent"
        CarIcon {
            anchors.centerIn: parent
            source: button.icon
            size: 44
            color: button.on ? Theme.accentText : Theme.railText
        }
        Rectangle {
            visible: button.badge > 0
            anchors.top: parent.top
            anchors.right: parent.right
            anchors.topMargin: Theme.px(8)
            anchors.rightMargin: Theme.px(8)
            height: Theme.px(30)
            width: Math.max(height, badgeText.implicitWidth + Theme.px(16))
            radius: height / 2
            color: Theme.bad
            Text {
                textFormat: Text.PlainText
                id: badgeText
                anchors.centerIn: parent
                text: button.badge > 99 ? "99+" : button.badge
                color: "white"
                font.pixelSize: Theme.px(20)
                font.weight: Font.Bold
            }
        }
        TapHandler {
            gesturePolicy: TapHandler.ReleaseWithinBounds
            id: tap
            onTapped: rail.chosen(button.name)
        }
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.topMargin: Theme.px(14)
        anchors.bottomMargin: Theme.px(14)
        spacing: Theme.px(6)
        RailButton { name: "home"; icon: "go-home" }
        RailButton { name: "phone"; icon: "call-start" }
        RailButton { name: "messages"; icon: "mail-message"; badge: host.unread }
        RailButton { name: "media"; icon: "view-media-track" }
        RailButton { name: "apps"; icon: "view-list-icons" }
        Item { Layout.fillHeight: true }
        Text {
            textFormat: Text.PlainText
            id: clock
            Layout.alignment: Qt.AlignHCenter
            color: Theme.railText
            font.pixelSize: Theme.px(30)
            font.weight: Font.Bold
            text: new Date().toLocaleTimeString(Qt.locale(settings.localeName), Locale.ShortFormat)
            Timer {
                // Wakes once a minute, at the turn of the minute.
                interval: 60000 - (new Date().getSeconds() * 1000)
                running: host.active
                repeat: true
                triggeredOnStart: true
                onTriggered: {
                    const now = new Date();
                    clock.text = now.toLocaleTimeString(Qt.locale(settings.localeName), Locale.ShortFormat);
                    interval = 60000 - now.getSeconds() * 1000 - now.getMilliseconds() + 50;
                }
            }
        }
    }
}
