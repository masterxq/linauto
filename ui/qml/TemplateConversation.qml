// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Template "conversation": participants, the newest messages, actions
// (reply, mark as read, call). With only the sender visible: the title and
// the number of received messages.
Card {
    id: conv
    property var view
    readonly property var c: view.content

    // Opened is read: showing the content does what the application offers
    // as "mark as read", once for each state of the screen; there is no
    // button for it. A screen whose content the settings hide does not get
    // here (it is replaced as a whole).
    readonly property var shownActions: (c.actions || []).filter(a => a.kind !== "mark-read")
    readonly property var readAction: (c.actions || []).find(a => a.kind === "mark-read" && a.enabled) || null
    property string readFor: ""
    function markRead() {
        const state = [view.screen ? view.screen.path : "", c.title || "", c.unread || 0, c.messages ? c.messages.length : 0].join("|");
        if (!readAction || state === readFor)
            return;
        readFor = state;
        view.action(view.screen, readAction, "");
    }
    onReadActionChanged: Qt.callLater(markRead)
    Component.onCompleted: Qt.callLater(markRead)

    ColumnLayout {
        anchors.fill: parent
        spacing: Theme.px(14)
        RowLayout {
            spacing: Theme.px(16)
            visible: conv.view.embedded
            AppImage {
                image: conv.c.image || ({})
                icon: conv.c.group ? "group" : ""
                size: 56
            }
            Text {
                Layout.fillWidth: true
                text: conv.c.title || ""
                textFormat: Text.PlainText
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
            clip: true
            spacing: Theme.px(14)
            model: conv.c.messages || []
            onCountChanged: positionViewAtEnd()
            Component.onCompleted: positionViewAtEnd()
            delegate: Item {
                id: bubble
                required property var modelData
                width: ListView.view.width
                height: box.height
                Rectangle {
                    id: box
                    anchors.right: bubble.modelData.mine ? parent.right : undefined
                    width: Math.min(bubble.width * 0.78, Math.max(bubbleText.implicitWidth, senderText.implicitWidth, attachmentText.implicitWidth, timeText.implicitWidth) + Theme.px(48))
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
                            id: senderText
                            visible: conv.c.group && bubble.modelData.sender !== ""
                            text: bubble.modelData.sender
                            textFormat: Text.PlainText
                            color: Theme.accent
                            font.pixelSize: Theme.px(20)
                            font.weight: Font.Bold
                        }
                        Text {
                            id: attachmentText
                            visible: bubble.modelData.attachment !== ""
                            text: "[" + bubble.modelData.attachment + "]"
                            textFormat: Text.PlainText
                            color: bubble.modelData.mine ? Theme.accentText : Theme.muted
                            font.pixelSize: Theme.px(24)
                            font.italic: true
                        }
                        Text {
                            id: bubbleText
                            Layout.fillWidth: true
                            visible: text !== ""
                            text: bubble.modelData.text
                            textFormat: Text.PlainText
                            color: bubble.modelData.mine ? Theme.accentText : Theme.text
                            font.pixelSize: Theme.px(27)
                            wrapMode: Text.Wrap
                        }
                        RowLayout {
                            id: timeText
                            spacing: Theme.px(8)
                            opacity: 0.8
                            Text {
                                text: bubble.modelData.time
                                textFormat: Text.PlainText
                                color: bubble.modelData.mine ? Theme.accentText : Theme.muted
                                font.pixelSize: Theme.px(19)
                            }
                            SimIcon { sim: bubble.modelData.sim; size: 20; color: bubble.modelData.mine ? Theme.accentText : Theme.muted }
                        }
                    }
                }
            }
        }
        RowLayout {
            spacing: Theme.px(16)
            Repeater {
                model: conv.shownActions
                delegate: CarButton {
                    required property var modelData
                    icon: modelData.icon
                    // Beside the list on a narrow display the call button has only its icon.
                    text: compact ? "" : modelData.title
                    style: modelData.style === "primary" ? "primary" : modelData.style === "destructive" ? "bad" : "normal"
                    enabled: modelData.enabled && conv.view.screen.busyAction === ""
                    // An SMS conversation: replies through its SIM, calls
                    // through the default one, held through the other one.
                    readonly property bool compact: modelData.kind === "call" && modelData.icon !== "" && conv.width < Theme.px(620)
                    sim: compact || !conv.c.sim || !conv.c.sim.icon ? null : modelData.kind === "reply" ? conv.c.sim : modelData.kind === "call" ? host.defaultSim : null
                    onClicked: conv.view.action(conv.view.screen, modelData, "")
                    onHeld: if (modelData.kind === "call" && host.defaultSim.icon) conv.view.action(conv.view.screen, Object.assign({}, modelData, { otherSim: true }), "")
                }
            }
        }
    }
}
