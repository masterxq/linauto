// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts

// Templates "message" (icon or image, title, short text, two buttons) and
// "long-message" (scrolling text); also "not supported" and errors.
Card {
    id: message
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
    readonly property bool isLong: c.type === "long-message"

    ColumnLayout {
        anchors.fill: parent
        spacing: Theme.px(22)
        Item { Layout.fillHeight: !message.isLong }
        QQC2.BusyIndicator {
            Layout.alignment: Qt.AlignHCenter
            visible: !!message.c.loading
            running: visible
            implicitWidth: Theme.px(96)
            implicitHeight: Theme.px(96)
        }
        AppImage {
            Layout.alignment: Qt.AlignHCenter
            visible: !message.isLong && !message.c.loading && (!!(message.c.image && message.c.image.source) || !!message.c.icon)
            image: message.c.image || ({})
            icon: message.c.icon || ""
            size: 110
            colour: "transparent"
        }
        Text {
            Layout.fillWidth: true
            visible: text !== ""
            text: message.c.title || ""
            textFormat: Text.PlainText
            color: Theme.text
            font.pixelSize: Theme.px(36)
            font.weight: Font.DemiBold
            horizontalAlignment: message.isLong ? Text.AlignLeft : Text.AlignHCenter
            wrapMode: Text.Wrap
            maximumLineCount: 2
            elide: Text.ElideRight
        }
        Text {
            Layout.fillWidth: true
            visible: !message.isLong && text !== ""
            text: message.c.text || ""
            textFormat: Text.PlainText
            color: Theme.muted
            font.pixelSize: Theme.px(28)
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            maximumLineCount: 2
            elide: Text.ElideRight
        }
        Flickable {
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: message.isLong
            clip: true
            contentHeight: longText.implicitHeight
            Text {
                id: longText
                width: parent.width
                text: message.isLong ? (message.c.text || "") : ""
                textFormat: Text.PlainText
                color: Theme.text
                font.pixelSize: Theme.px(28)
                wrapMode: Text.Wrap
                lineHeight: 1.15
            }
        }
        RowLayout {
            Layout.alignment: message.isLong ? Qt.AlignLeft : Qt.AlignHCenter
            spacing: Theme.px(16)
            Repeater {
                model: message.shownActions
                delegate: CarButton {
                    required property var modelData
                    icon: modelData.icon
                    text: modelData.title
                    style: modelData.style === "primary" ? "primary" : modelData.style === "destructive" ? "bad" : "normal"
                    enabled: modelData.enabled
                    onClicked: message.view.action(message.view.screen, modelData, "")
                }
            }
        }
        Item { Layout.fillHeight: !message.isLong }
    }
}
