// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// SMS: the conversations, the chosen one beside the list.
Item {
    id: page
    // A reply is wanted: {kind: "sms", key, title}
    signal reply(var target)

    property string selectedKey: ""
    readonly property bool canGoBack: false

    function back() {
        if (selectedKey !== "") {
            closeAll();
            return true;
        }
        return false;
    }
    function closeAll() {
        selectedKey = "";
        host.closeConversation();
    }
    function openConversation(key) {
        // An entry without key stands for all conversations (no senders shown).
        if (key === "") {
            closeAll();
            return;
        }
        selectedKey = key;
        host.openConversation(key);
    }

    Connections {
        target: host
        function onActiveChanged() { page.closeAll() }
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
                model: host.conversations
                delegate: ListRow {
                    required property var modelData
                    required property int index
                    width: ListView.view.width
                    separator: index > 0
                    selected: modelData.key !== "" && modelData.key === page.selectedKey
                    title: modelData.title
                    subtitle: modelData.preview
                    italic: modelData.hidden
                    meta: modelData.time
                    count: modelData.unread
                    avatar.photo: modelData.photo || ""
                    avatar.initials: modelData.initials || ""
                    avatar.colour: modelData.colour || Theme.muted
                    onClicked: page.openConversation(modelData.key)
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

            EmptyNote {
                anchors.centerIn: parent
                visible: page.selectedKey === ""
                icon: "mail-message"
                text: i18nc("@info", "No conversation chosen")
            }
        }
    }
}
