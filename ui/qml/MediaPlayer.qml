// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// The player: cover, title, position (drag to seek) and controls.
Card {
    id: player
    // The position is asked for only while the player is shown.
    property bool tracking: false
    Binding { target: media; property: "tracking"; value: player.tracking }

    function time(s) {
        s = Math.max(0, Math.round(s));
        const m = Math.floor(s / 60);
        return m + ":" + String(s % 60).padStart(2, "0");
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: Theme.px(8)
        Cover {
            Layout.alignment: Qt.AlignHCenter
            source: media.artUrl
            size: Math.max(80, Math.min(280, player.width / Theme.u - 60, player.height / Theme.u - 390))
        }
        Text {
            textFormat: Text.PlainText
            Layout.fillWidth: true
            Layout.topMargin: Theme.px(6)
            text: media.available ? (media.title || media.identity) : i18nc("@info", "Nothing is playing")
            color: Theme.text
            font.pixelSize: Theme.px(32)
            font.weight: Font.Bold
            horizontalAlignment: Text.AlignHCenter
            elide: Text.ElideRight
        }
        Text {
            textFormat: Text.PlainText
            Layout.fillWidth: true
            text: media.starting ? i18nc("@title %1 is an application", "Starting %1", media.identity)
                                 : media.title === "" ? "" : [media.artist, media.album || media.identity].filter(s => s).join(" · ")
            color: Theme.muted
            font.pixelSize: Theme.px(25)
            horizontalAlignment: Text.AlignHCenter
            elide: Text.ElideRight
        }
        Item {
            id: bar
            Layout.fillWidth: true
            visible: media.length > 0
            implicitHeight: Theme.px(56)
            // Where the finger is, from 0 to 1; -1 without one.
            property real held: -1
            readonly property real part: held >= 0 ? held : Math.min(1, media.position / Math.max(1, media.length))
            Rectangle {
                id: groove
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width
                height: Theme.px(10)
                radius: height / 2
                color: Theme.line
                Rectangle {
                    width: parent.width * bar.part
                    height: parent.height
                    radius: height / 2
                    color: Theme.accent
                }
            }
            Rectangle {
                visible: media.canSeek
                anchors.verticalCenter: parent.verticalCenter
                x: bar.width * bar.part - width / 2
                width: Theme.px(bar.held >= 0 ? 40 : 26)
                height: width
                radius: width / 2
                color: Theme.accent
            }
            MouseArea {
                anchors.fill: parent
                enabled: media.canSeek
                preventStealing: true
                function at(x) { return Math.max(0, Math.min(1, x / width)); }
                onPressed: mouse => bar.held = at(mouse.x)
                onPositionChanged: mouse => bar.held = at(mouse.x)
                onReleased: {
                    media.seek(bar.held * media.length);
                    bar.held = -1;
                }
                onCanceled: bar.held = -1
            }
        }
        RowLayout {
            Layout.fillWidth: true
            visible: media.length > 0
            Text { text: player.time(bar.part * media.length); color: Theme.muted; font.pixelSize: Theme.px(20) }
            Item { Layout.fillWidth: true }
            Text { text: "-" + player.time((1 - bar.part) * media.length); color: Theme.muted; font.pixelSize: Theme.px(20) }
        }
        Item { Layout.fillHeight: true }
        RowLayout {
            id: controls
            // Next to a library all five buttons only fit a little smaller.
            readonly property real fit: Math.min(1, (player.width / Theme.u - 2 * player.padding) / (media.canShuffle || media.canRepeat ? 512 : 324))
            Layout.alignment: Qt.AlignHCenter
            spacing: Theme.px(14 * fit)
            enabled: media.available
            CarButton {
                visible: media.canShuffle
                round: true
                size: 80 * controls.fit
                style: media.shuffle ? "primary" : "normal"
                icon: "media-playlist-shuffle"
                onClicked: media.toggleShuffle()
            }
            CarButton { round: true; size: 96 * controls.fit; icon: "media-skip-backward"; enabled: media.canPrevious; onClicked: media.previous() }
            CarButton { round: true; size: 104 * controls.fit; style: "primary"; icon: media.playing || media.starting ? "media-playback-pause" : "media-playback-start"; onClicked: media.playPause() }
            CarButton { round: true; size: 96 * controls.fit; icon: "media-skip-forward"; enabled: media.canNext; onClicked: media.next() }
            CarButton {
                visible: media.canRepeat
                round: true
                size: 80 * controls.fit
                style: media.repeat > 0 ? "primary" : "normal"
                icon: media.repeat === 2 ? "media-playlist-repeat-song" : "media-playlist-repeat"
                onClicked: media.nextRepeat()
            }
        }
    }
}
