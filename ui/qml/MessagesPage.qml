// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Messages: SMS conversations and notifications of applications in one
// list, the chosen entry beside it.
Item {
    id: page
    // A reply is wanted: {kind: "sms", key, title} or {kind: "notification", id, title}
    signal reply(var target)
    // A notification of a template application with a conversation: its
    // screen in the application.
    signal openInApp(string app, string conversation, var id)

    property string selectedKey: ""
    property var selectedNotification: null
    readonly property bool canGoBack: false

    function back() {
        if (selectedKey !== "" || selectedNotification !== null) {
            closeAll();
            return true;
        }
        return false;
    }
    function closeAll() {
        selectedKey = "";
        selectedNotification = null;
        host.closeConversation();
    }
    function openConversation(key) {
        // An entry without key stands for all conversations (no senders shown).
        if (key === "") {
            closeAll();
            return;
        }
        selectedNotification = null;
        selectedKey = key;
        host.openConversation(key);
    }
    function openNotification(id) {
        selectedKey = "";
        host.closeConversation();
        selectedNotification = null;
        for (const n of host.notifications)
            if (n.id === id)
                selectedNotification = n;
    }

    Connections {
        target: host
        function onActiveChanged() { page.closeAll() }
        function onListsChanged() {
            // The chosen notification may be gone or changed.
            if (page.selectedNotification !== null)
                page.openNotification(page.selectedNotification.id);
        }
    }

    readonly property var entries: {
        const list = [];
        for (const c of host.conversations)
            list.push({ kind: "sms", key: c.key, title: c.title, text: c.preview, hidden: c.hidden, time: c.time, unread: c.unread,
                        photo: c.photo, initials: c.initials, colour: c.colour, section: i18nc("@title list section", "SMS") });
        for (const n of host.notifications)
            list.push({ kind: "notification", id: n.id, title: n.title, text: n.text, hidden: n.hidden, time: n.time, unread: 0,
                        icon: n.appIcon, badge: n.appName, app: n.app, conversation: n.conversation,
                        section: i18nc("@title list section", "Notifications") });
        return list;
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
                model: page.entries
                delegate: Column {
                    id: entry
                    required property var modelData
                    required property int index
                    readonly property bool first: index === 0 || page.entries[index - 1].kind !== modelData.kind
                    width: ListView.view.width
                    Text {
                        textFormat: Text.PlainText
                        visible: entry.first
                        width: parent.width
                        topPadding: Theme.px(12)
                        bottomPadding: Theme.px(8)
                        leftPadding: Theme.px(14)
                        text: entry.modelData.section
                        color: Theme.muted
                        font.pixelSize: Theme.px(22)
                        font.weight: Font.DemiBold
                    }
                    ListRow {
                        width: parent.width
                        separator: !entry.first
                        selected: entry.modelData.kind === "sms" ? entry.modelData.key !== "" && entry.modelData.key === page.selectedKey
                                                                 : page.selectedNotification !== null && page.selectedNotification.id === entry.modelData.id
                        title: entry.modelData.title
                        subtitle: entry.modelData.text
                        italic: entry.modelData.hidden
                        meta: entry.modelData.time
                        count: entry.modelData.unread
                        badge: entry.modelData.badge || ""
                        avatar.photo: entry.modelData.photo || ""
                        avatar.initials: entry.modelData.initials || ""
                        avatar.colour: entry.modelData.colour || Theme.muted
                        avatar.icon: entry.modelData.kind === "notification" ? (entry.modelData.icon || "notifications") : ""
                        onClicked: {
                            const e = entry.modelData;
                            if (e.kind === "sms")
                                page.openConversation(e.key);
                            else if (e.conversation && carApps.has(e.app))
                                page.openInApp(e.app, e.conversation, e.id);
                            else
                                page.openNotification(e.id);
                        }
                    }
                }
                header: Item {
                    width: ListView.view.width
                    height: serviceNote.visible ? serviceNote.implicitHeight : 0
                    Text {
                        textFormat: Text.PlainText
                        id: serviceNote
                        width: parent.width
                        visible: host.active && !host.smsAvailable
                        padding: Theme.px(14)
                        text: i18nc("@info", "The SMS service of the phone is not running.")
                        color: Theme.muted
                        font.pixelSize: Theme.px(22)
                        wrapMode: Text.Wrap
                    }
                }
                EmptyNote {
                    anchors.centerIn: parent
                    visible: list.count === 0
                    icon: "mail-message"
                    text: i18nc("@info", "No messages")
                }
            }
        }

        Card {
            Layout.fillWidth: true
            Layout.fillHeight: true

            // SMS conversation
            ColumnLayout {
                anchors.fill: parent
                visible: page.selectedKey !== "" && host.conversation.key === page.selectedKey
                spacing: Theme.px(14)
                RowLayout {
                    spacing: Theme.px(16)
                    Avatar {
                        size: 56
                        photo: host.conversation.photo || ""
                        initials: host.conversation.initials || ""
                        colour: host.conversation.colour || Theme.muted
                    }
                    Text {
                        textFormat: Text.PlainText
                        Layout.fillWidth: true
                        text: host.conversation.title || ""
                        color: Theme.text
                        font.pixelSize: Theme.px(32)
                        font.weight: Font.DemiBold
                        elide: Text.ElideRight
                    }
                }
                ListView {
                    id: bubbles
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    visible: !host.conversation.hidden
                    clip: true
                    spacing: Theme.px(14)
                    model: host.conversation.messages || []
                    onCountChanged: positionViewAtEnd()
                    delegate: Item {
                        id: bubble
                        required property var modelData
                        width: ListView.view.width
                        height: box.height
                        Rectangle {
                            id: box
                            anchors.right: bubble.modelData.mine ? parent.right : undefined
                            width: Math.min(bubble.width * 0.78, bubbleText.implicitWidth + Theme.px(44))
                            height: bubbleColumn.implicitHeight + Theme.px(32)
                            radius: Theme.px(24)
                            color: bubble.modelData.mine ? (bubble.modelData.failed ? Theme.bad : Theme.accent) : Theme.surface2
                            ColumnLayout {
                                id: bubbleColumn
                                anchors.fill: parent
                                anchors.margins: Theme.px(16)
                                anchors.leftMargin: Theme.px(22)
                                anchors.rightMargin: Theme.px(22)
                                spacing: Theme.px(4)
                                Text {
                                    textFormat: Text.PlainText
                                    visible: bubble.modelData.from !== ""
                                    text: bubble.modelData.from
                                    color: Theme.accent
                                    font.pixelSize: Theme.px(20)
                                    font.weight: Font.Bold
                                }
                                Text {
                                    id: bubbleText
                                    Layout.fillWidth: true
                                    text: bubble.modelData.text
                                    textFormat: Text.PlainText
                                    color: bubble.modelData.mine ? Theme.accentText : Theme.text
                                    font.pixelSize: Theme.px(27)
                                    wrapMode: Text.Wrap
                                }
                                Text {
                                    textFormat: Text.PlainText
                                    text: bubble.modelData.time
                                    color: bubble.modelData.mine ? Theme.accentText : Theme.muted
                                    opacity: 0.8
                                    font.pixelSize: Theme.px(19)
                                }
                            }
                        }
                    }
                }
                EmptyNote {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    visible: !!host.conversation.hidden
                    icon: "view-hidden"
                    text: i18nc("@info", "Content hidden (sender only)") + "\n"
                          + i18ncp("@info", "%1 received message", "%1 received messages", host.conversation.received || 0)
                }
                RowLayout {
                    spacing: Theme.px(16)
                    CarButton {
                        style: "primary"
                        icon: "mail-reply-sender"
                        text: i18nc("@action:button", "Reply")
                        onClicked: page.reply({ kind: "sms", key: page.selectedKey, title: host.conversation.title })
                    }
                    CarButton {
                        visible: (host.conversation.numbers || []).length === 1
                        icon: "call-start"
                        text: i18nc("@action:button", "Call")
                        onClicked: host.dial(host.conversation.numbers[0])
                    }
                    CarButton {
                        visible: {
                            for (const c of host.conversations)
                                if (c.key === page.selectedKey)
                                    return c.unread > 0;
                            return false;
                        }
                        icon: "dialog-ok"
                        text: i18nc("@action:button", "Mark read")
                        onClicked: host.markRead(page.selectedKey)
                    }
                }
            }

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
                Text {
                    textFormat: Text.PlainText
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    text: page.selectedNotification ? page.selectedNotification.text : ""
                    color: Theme.text
                    font.pixelSize: Theme.px(28)
                    font.italic: page.selectedNotification ? page.selectedNotification.hidden : false
                    wrapMode: Text.Wrap
                    elide: Text.ElideRight
                    verticalAlignment: Text.AlignTop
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
                        icon: "edit-delete"
                        text: i18nc("@action:button", "Dismiss")
                        onClicked: {
                            host.dismissNotification(page.selectedNotification.id);
                            page.selectedNotification = null;
                        }
                    }
                }
            }

            EmptyNote {
                anchors.centerIn: parent
                visible: page.selectedKey === "" && page.selectedNotification === null
                icon: "mail-message"
                text: i18nc("@info", "No conversation chosen")
            }
        }
    }
}
