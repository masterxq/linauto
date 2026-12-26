// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts

// Start: what is playing, what waits for the user (unread SMS,
// notifications, a missed call), frequent contacts or shortcuts. With "do
// not disturb" the notifications are not shown at all.
Item {
    id: page
    signal showSection(string name)
    signal openConversation(string key)
    signal openNotification(var id)
    signal searchPlace()

    readonly property bool wide: width > Theme.px(1500)
    // The missed call the user put aside (number and time).
    property string callAside: ""
    // The notifications card: unread SMS conversations, the notifications
    // of applications, and the last call if it was missed.
    readonly property var recent: {
        const items = [];
        for (const c of host.conversations)
            if (c.pending)
                items.push({ kind: "sms", key: c.key, title: c.title, text: c.preview, hidden: c.hidden, time: c.time, unread: c.unread, sim: c.sim,
                             photo: c.photo, initials: c.initials, colour: c.colour, badge: i18nc("@title messenger", "SMS") });
        for (const n of host.notifications)
            items.push({ kind: "notification", id: n.id, title: n.title, text: n.text, hidden: n.hidden, time: n.time, unread: 0,
                         icon: n.appIcon, badge: n.appName });
        for (const r of host.recentCalls.slice(0, 1))
            if (r.missed && r.number + r.time !== page.callAside)
                items.push({ kind: "call", number: r.number, simId: r.simId, sim: r.sim, title: r.title, text: r.kind, textIcon: r.kindIcon, time: r.time, missed: r.missed, unread: 0,
                             photo: r.photo, initials: r.initials, colour: r.colour });
        return items;
    }

    // The map, if there is a navigation application.
    readonly property bool map: carMap.app !== ""
    readonly property Item hole: mapTile
    readonly property Item free: mapFree

    GridLayout {
        anchors.fill: parent
        columnSpacing: Theme.px(24)
        rowSpacing: Theme.px(24)
        flow: GridLayout.TopToBottom
        rows: page.map ? 2 : 1

        Item {
            id: mapTile
            visible: page.map
            Layout.rowSpan: 2
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.preferredWidth: 5
            Item {
                id: mapFree
                anchors.fill: parent
                anchors.topMargin: tileTurn.visible ? tileTurn.y + tileTurn.height : 0
                anchors.bottomMargin: tileTrip.visible ? parent.height - tileTrip.y : 0
            }
            TapHandler { gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: page.showSection("map") }
            QQC2.BusyIndicator {
                anchors.centerIn: parent
                running: !carMap.ready && page.visible
                implicitWidth: Theme.px(88)
                implicitHeight: Theme.px(88)
            }
            TurnCard {
                id: tileTurn
                x: Theme.px(20)
                y: Theme.px(20)
                width: Math.min(Theme.px(540), parent.width - Theme.px(40))
                onClicked: page.showSection("map")
            }
            TripCard {
                id: tileTrip
                x: Theme.px(20)
                y: parent.height - height - Theme.px(20)
            }
            CarButton {
                visible: !carMap.guided
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                anchors.margins: Theme.px(20)
                style: "primary"
                icon: "search"
                text: i18nc("@action:button start of the navigation", "Where to?")
                onClicked: page.searchPlace()
            }
        }

        // What is playing, and below it the state of phone and car.
        ColumnLayout {
            Layout.preferredWidth: page.map ? 3 : Theme.px(page.wide ? 700 : 480)
            Layout.fillWidth: host.doNotDisturb || page.map
            Layout.rowSpan: page.map && host.doNotDisturb ? 2 : 1
            Layout.fillHeight: true
            spacing: Theme.px(24)
            Card {
                id: mediaCard
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredHeight: 1
                padding: 22
                RowLayout {
                    anchors.fill: parent
                    spacing: Theme.px(26)
                    Cover {
                        Layout.alignment: Qt.AlignVCenter
                        visible: page.wide
                        source: media.artUrl
                        size: 210
                        TapHandler { gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: page.showSection("media") }
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: Theme.px(8)
                        RowLayout {
                            spacing: Theme.px(12)
                            CarIcon { source: "view-media-track"; size: 28; color: Theme.muted }
                            Text {
                                textFormat: Text.PlainText
                                Layout.fillWidth: true
                                text: media.starting ? i18nc("@title %1 is an application", "Starting %1", media.identity)
                                      : !media.available ? i18nc("@title", "Now playing")
                                      : media.playing ? i18nc("@title", "Now playing · %1", media.identity) : i18nc("@title", "Played last · %1", media.identity)
                                color: Theme.muted
                                font.pixelSize: Theme.px(26)
                                font.weight: Font.DemiBold
                                elide: Text.ElideRight
                            }
                        }
                        Text {
                            textFormat: Text.PlainText
                            Layout.fillWidth: true
                            TapHandler { gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: page.showSection("media") }
                            text: media.available ? (media.title || media.identity) : i18nc("@info", "Nothing is playing")
                            color: Theme.text
                            font.pixelSize: Theme.px(36)
                            font.weight: Font.Bold
                                                    maximumLineCount: 1
                            elide: Text.ElideRight
                        }
                        Text {
                            textFormat: Text.PlainText
                            Layout.fillWidth: true
                            visible: text !== ""
                            text: [media.artist, media.album].filter(s => s).join(" · ")
                            color: Theme.muted
                            font.pixelSize: Theme.px(25)
                            elide: Text.ElideRight
                        }
                        Item { Layout.fillHeight: true }
                        RowLayout {
                            spacing: Theme.px(18)
                            visible: media.available
                            CarButton { round: true; size: 88; icon: "media-skip-backward"; enabled: media.canPrevious; onClicked: media.previous() }
                            CarButton { round: true; size: 88; style: "primary"; icon: media.playing || media.starting ? "media-playback-pause" : "media-playback-start"; onClicked: media.playPause() }
                            CarButton { round: true; size: 88; icon: "media-skip-forward"; enabled: media.canNext; onClicked: media.next() }
                        }
                        CarButton {
                            visible: !media.available
                            text: i18nc("@action:button", "Media")
                            icon: "view-media-track"
                            onClicked: page.showSection("media")
                        }
                    }
                }
            }
            InfoCard {
                visible: !page.map
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredHeight: 1
            }
        }

        Card {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.preferredWidth: page.map ? 3 : -1
            visible: !host.doNotDisturb
            title: i18nc("@title", "Notifications")
            icon: "notifications"
            ListView {
                anchors.fill: parent
                clip: true
                interactive: contentHeight > height
                model: page.recent
                delegate: ListRow {
                    required property var modelData
                    required property int index
                    width: ListView.view.width
                    separator: index > 0
                    title: modelData.title
                    subtitle: modelData.text
                    subtitleIcon: modelData.textIcon || ""
                    alertIcon: !!modelData.missed
                    italic: !!modelData.hidden
                    meta: modelData.time
                    count: modelData.unread
                    alert: !!modelData.missed
                    badge: modelData.badge && modelData.badge !== modelData.title ? modelData.badge : ""
                    avatar.photo: modelData.photo || ""
                    avatar.initials: modelData.initials || ""
                    avatar.colour: modelData.colour || Theme.muted
                    avatar.icon: modelData.kind === "notification" ? (modelData.icon || "notifications") : ""
                    // Swiped to the right: put aside, here and on the phone.
                    swipeable: modelData.kind !== "sms" || modelData.key !== ""
                    onDismissed: {
                        if (modelData.kind === "sms")
                            host.dismissSms(modelData.key);
                        else if (modelData.kind === "notification")
                            host.dismissNotification(modelData.id);
                        else
                            page.callAside = modelData.number + modelData.time;
                    }
                    sim: modelData.sim
                    onHeld: if (modelData.kind === "call") host.dialOther(modelData.number, modelData.simId)
                    onClicked: {
                        if (modelData.kind === "sms")
                            page.openConversation(modelData.key);
                        else if (modelData.kind === "notification")
                            page.openNotification(modelData.id);
                        else
                            host.dial(modelData.number, modelData.simId);
                    }
                }
                EmptyNote {
                    anchors.centerIn: parent
                    visible: parent.count === 0
                    icon: "notifications"
                    text: i18nc("@info", "No new notifications")
                }
            }
        }

        Card {
            visible: page.wide && !page.map
            Layout.preferredWidth: Theme.px(430)
            Layout.fillHeight: true
            title: host.frequent.length > 0 ? i18nc("@title", "Frequent") : i18nc("@title", "Shortcuts")
            icon: host.frequent.length > 0 ? "call-start" : "view-list-icons"
            GridView {
                id: frequentGrid
                anchors.fill: parent
                interactive: false
                cellWidth: width / 2
                cellHeight: Theme.px(166)
                model: host.frequent.length > 0 ? host.frequent.slice(0, 4) : shortcuts
                readonly property var shortcuts: [
                    { key: "phone", title: i18nc("@action", "Keypad"), icon: "input-dialpad" },
                    { key: "messenger", title: i18nc("@title section", "Messages"), icon: "mail-message" },
                    { key: "apps", title: i18nc("@title section", "Apps"), icon: "view-list-icons" },
                    { key: "settings", title: i18nc("@title section", "Settings"), icon: "configure" }
                ].filter(s => s.key !== "messenger" || messengers.list.length > 0)
                delegate: Item {
                    id: tile
                    required property var modelData
                    width: GridView.view.cellWidth
                    height: GridView.view.cellHeight
                    Rectangle {
                        anchors.fill: parent
                        anchors.margins: Theme.px(8)
                        radius: Theme.px(22)
                        color: tileTap.pressed ? Theme.chip : Theme.surface2
                        ColumnLayout {
                            anchors.centerIn: parent
                            width: parent.width - Theme.px(16)
                            spacing: Theme.px(10)
                            Avatar {
                                Layout.alignment: Qt.AlignHCenter
                                size: 72
                                photo: tile.modelData.photo || ""
                                initials: tile.modelData.initials || ""
                                colour: tile.modelData.colour || Theme.accent
                                icon: tile.modelData.icon || ""
                            }
                            Text {
                                textFormat: Text.PlainText
                                Layout.fillWidth: true
                                text: tile.modelData.icon ? tile.modelData.title : tile.modelData.title.split(" ")[0]
                                color: Theme.text
                                font.pixelSize: Theme.px(24)
                                horizontalAlignment: Text.AlignHCenter
                                elide: Text.ElideRight
                            }
                        }
                        TapHandler {
                            gesturePolicy: TapHandler.ReleaseWithinBounds
                            id: tileTap
                            onTapped: tile.modelData.icon ? page.showSection(tile.modelData.key) : host.dial(tile.modelData.number)
                            onLongPressed: if (!tile.modelData.icon) host.dialOther(tile.modelData.number)
                        }
                    }
                }
            }
        }
    }
}
