// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Notifications of applications: the list, the chosen one beside it.
Item {
    id: page
    // A reply is wanted: {kind: "notification", id, title}
    signal reply(var target)
    // A notification of a template application with a conversation: its
    // screen in the application.
    signal openInApp(string app, string conversation, var id)

    property var selectedNotification: null
    readonly property bool canGoBack: false

    // What the user opened is seen: leaving it puts it aside, here and on
    // the phone.
    function leave() {
        const seen = selectedNotification;
        selectedNotification = null;
        if (seen !== null)
            host.dismissNotification(seen.id);
    }
    function back() {
        if (selectedNotification !== null) {
            leave();
            return true;
        }
        return false;
    }
    function openNotification(id) {
        if (selectedNotification !== null && selectedNotification.id !== id)
            leave();
        // Opened by the user: with its content from "only the sender" on.
        const n = host.openedNotification(id);
        selectedNotification = n.id !== undefined ? n : null;
    }
    onVisibleChanged: if (!visible) leave()

    Connections {
        target: host
        function onActiveChanged() { page.selectedNotification = null }
        function onListsChanged() {
            // The chosen notification may be gone or changed.
            if (page.selectedNotification !== null)
                page.openNotification(page.selectedNotification.id);
        }
    }

    RowLayout {
        anchors.fill: parent
        spacing: Theme.px(24)

        Card {
            Layout.preferredWidth: page.width > Theme.px(1300) ? Theme.px(720) : page.width * 0.5
            Layout.fillHeight: true
            padding: 14
            ListView {
                id: list
                anchors.fill: parent
                clip: true
                model: host.notifications
                delegate: ListRow {
                    required property var modelData
                    required property int index
                    width: ListView.view.width
                    separator: index > 0
                    selected: page.selectedNotification !== null && page.selectedNotification.id === modelData.id
                    title: modelData.title
                    subtitle: modelData.text
                    italic: modelData.hidden
                    meta: modelData.time
                    badge: modelData.appName && modelData.appName !== modelData.title ? modelData.appName : ""
                    avatar.colour: Theme.muted
                    avatar.icon: modelData.appIcon || "notifications"
                    swipeable: true
                    onDismissed: {
                        if (page.selectedNotification !== null && page.selectedNotification.id === modelData.id)
                            page.selectedNotification = null;
                        host.dismissNotification(modelData.id);
                    }
                    onClicked: {
                        if (modelData.conversation && carApps.has(modelData.app))
                            page.openInApp(modelData.app, modelData.conversation, modelData.id);
                        else
                            page.openNotification(modelData.id);
                    }
                }
                EmptyNote {
                    anchors.centerIn: parent
                    visible: list.count === 0
                    icon: "notifications"
                    text: i18nc("@info", "No notifications")
                }
            }
        }

        Card {
            Layout.fillWidth: true
            Layout.fillHeight: true

            // Notification
            ColumnLayout {
                anchors.fill: parent
                visible: page.selectedNotification !== null
                spacing: Theme.px(18)
                RowLayout {
                    spacing: Theme.px(16)
                    Avatar {
                        size: 56
                        icon: page.selectedNotification ? (page.selectedNotification.appIcon || "notifications") : ""
                        colour: Theme.muted
                    }
                    Text {
                        textFormat: Text.PlainText
                        Layout.fillWidth: true
                        text: page.selectedNotification ? page.selectedNotification.appName : ""
                        color: Theme.muted
                        font.pixelSize: Theme.px(26)
                        elide: Text.ElideRight
                    }
                    Text {
                        textFormat: Text.PlainText
                        text: page.selectedNotification ? page.selectedNotification.time : ""
                        color: Theme.muted
                        font.pixelSize: Theme.px(22)
                    }
                }
                Text {
                    textFormat: Text.PlainText
                    Layout.fillWidth: true
                    text: page.selectedNotification ? page.selectedNotification.title : ""
                    color: Theme.text
                    font.pixelSize: Theme.px(34)
                    font.weight: Font.DemiBold
                    wrapMode: Text.Wrap
                }
                // Long texts scroll.
                Flickable {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    contentHeight: body.implicitHeight
                    interactive: contentHeight > height
                    Text {
                        id: body
                        textFormat: Text.PlainText
                        width: parent.width
                        text: page.selectedNotification ? page.selectedNotification.text : ""
                        color: Theme.text
                        font.pixelSize: Theme.px(28)
                        font.italic: page.selectedNotification ? page.selectedNotification.hidden : false
                        wrapMode: Text.Wrap
                    }
                }
                RowLayout {
                    spacing: Theme.px(16)
                    CarButton {
                        visible: page.selectedNotification !== null && page.selectedNotification.replyable && host.canReplyToNotifications
                        style: "primary"
                        icon: "mail-reply-sender"
                        text: i18nc("@action:button", "Reply")
                        onClicked: page.reply({ kind: "notification", id: page.selectedNotification.id, title: page.selectedNotification.title })
                    }
                    CarButton {
                        icon: "dialog-ok"
                        text: i18nc("@action:button put a notification aside", "Hide")
                        onClicked: page.leave()
                    }
                }
            }

            EmptyNote {
                anchors.centerIn: parent
                visible: page.selectedNotification === null
                icon: "notifications"
                text: i18nc("@info", "No notification chosen")
            }
        }
    }
}
