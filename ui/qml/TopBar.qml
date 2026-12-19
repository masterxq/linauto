// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Title of the section, back button, and what is playing.
Item {
    id: bar
    property string section
    property var page
    // Id of the messenger shown, or "": the others are offered beside the
    // title.
    property string messenger: ""
    signal back()
    signal openMedia()
    signal openMessenger(string id)
    implicitHeight: Theme.px(96)

    readonly property bool canGoBack: section === "settings" || (page && page.canGoBack === true)
    readonly property string title: {
        if (page && page.title)
            return page.title;
        switch (section) {
        case "home": return now.toLocaleDateString(Qt.locale(settings.localeName), Locale.LongFormat);
        case "phone": return i18nc("@title section", "Phone");
        case "messages": return i18nc("@title section", "SMS");
        case "notifications": return i18nc("@title section", "Notifications");
        case "media": return i18nc("@title section", "Media");
        case "apps": return i18nc("@title section", "Apps");
        case "settings": return i18nc("@title section", "Settings");
        }
        return "";
    }
    property date now: new Date()
    Timer {
        interval: 60000
        running: host.active && bar.section === "home"
        repeat: true
        onTriggered: bar.now = new Date()
    }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: Theme.px(32)
        anchors.rightMargin: Theme.px(28)
        spacing: Theme.px(18)

        Rectangle {
            visible: bar.canGoBack
            implicitWidth: Theme.px(80)
            implicitHeight: Theme.px(80)
            radius: Theme.px(20)
            color: backTap.pressed ? Theme.chip : Theme.surface
            CarIcon { anchors.centerIn: parent; source: "go-previous"; size: 40 }
            TapHandler { id: backTap; gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: bar.back() }
        }
        Text {
            textFormat: Text.PlainText
            Layout.fillWidth: true
            text: bar.title
            color: Theme.text
            font.pixelSize: Theme.px(40)
            font.weight: Font.DemiBold
            elide: Text.ElideRight
        }
        // Header actions of an application screen.
        Repeater {
            model: bar.page && bar.page.headerActions ? bar.page.headerActions : []
            delegate: CarButton {
                required property var modelData
                icon: modelData.icon
                text: modelData.title
                style: modelData.style === "primary" ? "primary" : modelData.style === "destructive" ? "bad" : "normal"
                enabled: modelData.enabled
                onClicked: bar.page.runHeaderAction(modelData)
            }
        }
        // The other messengers, with what waits there.
        Repeater {
            model: bar.messenger !== "" ? messengers.list.filter(m => m.id !== bar.messenger) : []
            delegate: Rectangle {
                id: other
                required property var modelData
                implicitWidth: Theme.px(80)
                implicitHeight: Theme.px(80)
                radius: Theme.px(20)
                color: otherTap.pressed ? Theme.chip : Theme.surface
                CarIcon {
                    anchors.centerIn: parent
                    source: other.modelData.icon
                    size: other.modelData.kind === "sms" ? 40 : 56
                    isMask: other.modelData.kind === "sms"
                }
                Rectangle {
                    visible: other.modelData.unread > 0
                    anchors.top: parent.top
                    anchors.right: parent.right
                    anchors.topMargin: -Theme.px(4)
                    anchors.rightMargin: -Theme.px(4)
                    height: Theme.px(30)
                    width: Math.max(height, otherCount.implicitWidth + Theme.px(16))
                    radius: height / 2
                    color: Theme.bad
                    Text {
                        id: otherCount
                        textFormat: Text.PlainText
                        anchors.centerIn: parent
                        text: other.modelData.unread > 99 ? "99+" : other.modelData.unread
                        color: "white"
                        font.pixelSize: Theme.px(20)
                        font.weight: Font.Bold
                    }
                }
                TapHandler { id: otherTap; gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: bar.openMessenger(other.modelData.id) }
            }
        }
        // What is playing, outside home and media.
        Rectangle {
            visible: media.hasPlayer && bar.section !== "home" && bar.section !== "media"
            Layout.maximumWidth: Theme.px(560)
            implicitWidth: miniRow.implicitWidth + Theme.px(18)
            implicitHeight: Theme.px(80)
            radius: Theme.px(22)
            color: Theme.surface
            TapHandler { gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: bar.openMedia() }
            RowLayout {
                id: miniRow
                anchors.fill: parent
                anchors.leftMargin: Theme.px(8)
                anchors.rightMargin: Theme.px(10)
                spacing: Theme.px(14)
                Cover { source: media.artUrl; size: 64 }
                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.maximumWidth: Theme.px(320)
                    spacing: 0
                    Text {
                        textFormat: Text.PlainText
                        Layout.fillWidth: true
                        text: media.title || media.identity
                        color: Theme.text
                        font.pixelSize: Theme.px(24)
                        font.weight: Font.DemiBold
                        elide: Text.ElideRight
                    }
                    Text {
                        textFormat: Text.PlainText
                        Layout.fillWidth: true
                        text: media.artist || media.identity
                        color: Theme.muted
                        font.pixelSize: Theme.px(22)
                        elide: Text.ElideRight
                    }
                }
                CarButton {
                    round: true
                    size: 64
                    icon: media.playing ? "media-playback-pause" : "media-playback-start"
                    onClicked: media.playPause()
                }
            }
        }
    }
}
