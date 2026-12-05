// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Media: the current player with its controls, and the source choice.
Item {
    id: page

    // The position is asked for only while this page is shown.
    Binding { target: media; property: "tracking"; value: page.visible && host.active }

    function time(s) {
        s = Math.max(0, Math.round(s));
        const m = Math.floor(s / 60);
        return m + ":" + String(s % 60).padStart(2, "0");
    }

    RowLayout {
        anchors.fill: parent
        spacing: Theme.px(24)

        Card {
            Layout.preferredWidth: Theme.px(640)
            Layout.fillHeight: true
            ColumnLayout {
                anchors.fill: parent
                spacing: Theme.px(10)
                Cover {
                    Layout.alignment: Qt.AlignHCenter
                    source: media.artUrl
                    size: Math.min(280, (page.height / Theme.u) - 330)
                }
                Text {
                    textFormat: Text.PlainText
                    Layout.fillWidth: true
                    Layout.topMargin: Theme.px(8)
                    text: media.hasPlayer ? (media.title || media.identity) : i18nc("@info", "Nothing is playing")
                    color: Theme.text
                    font.pixelSize: Theme.px(32)
                    font.weight: Font.Bold
                    horizontalAlignment: Text.AlignHCenter
                    elide: Text.ElideRight
                }
                Text {
                    textFormat: Text.PlainText
                    Layout.fillWidth: true
                    text: [media.artist, media.album, media.identity].filter(s => s).join(" · ")
                    color: Theme.muted
                    font.pixelSize: Theme.px(25)
                    horizontalAlignment: Text.AlignHCenter
                    elide: Text.ElideRight
                }
                Rectangle {
                    Layout.fillWidth: true
                    Layout.topMargin: Theme.px(12)
                    visible: media.length > 0
                    implicitHeight: Theme.px(10)
                    radius: height / 2
                    color: Theme.line
                    Rectangle {
                        width: parent.width * Math.min(1, media.position / Math.max(1, media.length))
                        height: parent.height
                        radius: height / 2
                        color: Theme.accent
                    }
                }
                RowLayout {
                    Layout.fillWidth: true
                    visible: media.length > 0
                    Text { text: page.time(media.position); color: Theme.muted; font.pixelSize: Theme.px(20) }
                    Item { Layout.fillWidth: true }
                    Text { text: "-" + page.time(media.length - media.position); color: Theme.muted; font.pixelSize: Theme.px(20) }
                }
                Item { Layout.fillHeight: true }
                RowLayout {
                    Layout.alignment: Qt.AlignHCenter
                    spacing: Theme.px(18)
                    enabled: media.hasPlayer
                    CarButton { round: true; icon: "media-skip-backward"; enabled: media.canPrevious; onClicked: media.previous() }
                    CarButton { round: true; style: "primary"; icon: media.playing ? "media-playback-pause" : "media-playback-start"; onClicked: media.playPause() }
                    CarButton { round: true; icon: "media-skip-forward"; enabled: media.canNext; onClicked: media.next() }
                }
            }
        }

        Card {
            Layout.fillWidth: true
            Layout.fillHeight: true
            title: i18nc("@title", "Sources")
            icon: "view-media-track"
            padding: 20
            ListView {
                id: sources
                anchors.fill: parent
                clip: true
                model: media.players
                delegate: ListRow {
                    required property var modelData
                    required property int index
                    width: ListView.view.width
                    separator: index > 0
                    selected: modelData.service === media.player
                    title: modelData.identity
                    subtitle: modelData.service === media.player && media.playing ? i18nc("@info player state", "Playing") : ""
                    avatar.icon: "view-media-track"
                    avatar.colour: modelData.service === media.player ? Theme.accent : Theme.muted
                    onClicked: media.choose(modelData.service)
                }
                EmptyNote {
                    anchors.centerIn: parent
                    visible: sources.count === 0
                    icon: "view-media-track"
                    text: i18nc("@info", "Start music, a podcast or the radio on the phone; it appears here.")
                }
            }
        }
    }
}
