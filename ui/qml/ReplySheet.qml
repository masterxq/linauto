// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Reply with a prepared text: choose, then confirm.
Item {
    id: sheet
    property var target: ({})
    property bool opened: false
    property string chosen: ""
    visible: opened
    z: 35

    function open() {
        chosen = "";
        opened = true;
    }
    function close() {
        opened = false;
        chosen = "";
    }
    function send() {
        if (target.kind === "sms")
            host.sendSms(target.key, chosen);
        else
            host.replyToNotification(target.id, chosen);
        close();
    }

    Rectangle {
        anchors.fill: parent
        color: Theme.scrim
        MouseArea {
            anchors.fill: parent
            onClicked: sheet.close()
        }
    }
    Rectangle {
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.horizontalCenterOffset: Theme.px(60)
        anchors.bottom: parent.bottom
        anchors.bottomMargin: Theme.px(24)
        width: Math.min(Theme.px(1300), parent.width - Theme.px(180))
        height: column.implicitHeight + Theme.px(60)
        radius: Theme.px(34)
        color: Theme.surface
        MouseArea { anchors.fill: parent }
        ColumnLayout {
            id: column
            anchors.fill: parent
            anchors.margins: Theme.px(30)
            anchors.leftMargin: Theme.px(36)
            anchors.rightMargin: Theme.px(36)
            spacing: Theme.px(18)
            Text {
                Layout.fillWidth: true
                text: sheet.chosen === "" ? i18nc("@title", "Reply to %1", sheet.target.title || "") : i18nc("@title", "Send to %1?", sheet.target.title || "")
                color: Theme.text
                font.pixelSize: Theme.px(32)
                font.weight: Font.DemiBold
                elide: Text.ElideRight
            }
            Flow {
                Layout.fillWidth: true
                visible: sheet.chosen === ""
                spacing: Theme.px(16)
                Repeater {
                    model: settings.quickReplies
                    delegate: CarButton {
                        required property string modelData
                        text: modelData
                        onClicked: sheet.chosen = modelData
                    }
                }
            }
            Text {
                Layout.fillWidth: true
                visible: sheet.chosen !== ""
                text: "„" + sheet.chosen + "“"
                color: Theme.text
                font.pixelSize: Theme.px(34)
                wrapMode: Text.Wrap
            }
            RowLayout {
                spacing: Theme.px(16)
                CarButton {
                    visible: sheet.chosen !== ""
                    style: "primary"
                    icon: "mail-send"
                    text: i18nc("@action:button", "Send")
                    onClicked: sheet.send()
                }
                CarButton {
                    icon: "window-close"
                    text: i18nc("@action:button", "Cancel")
                    onClicked: sheet.chosen === "" ? sheet.close() : sheet.chosen = ""
                }
            }
        }
    }
}
