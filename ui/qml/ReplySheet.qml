// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Text for a reply or an application: prepared texts and suggestions, the
// keyboard while the car allows typing; then confirm (if asked) and send.
// Targets: {kind: "sms", key, title}, {kind: "notification", id, title},
// {kind: "carapp", screen, field, prompt, confirm, suggestions, reply}.
Item {
    id: sheet
    property var target: ({})
    property bool opened: false
    property string chosen: ""
    property bool typing: false
    visible: opened
    z: 35

    readonly property bool carApp: target.kind === "carapp"
    // Driving status bit 2: no keyboard.
    readonly property bool keyboardAllowed: (session.drivingStatus & 2) === 0
    readonly property var choices: {
        const list = [];
        if (!carApp || target.reply)
            for (const r of settings.quickReplies)
                list.push(r);
        for (const s of (carApp ? target.suggestions : []) || [])
            if (list.indexOf(s) < 0)
                list.push(s);
        return list;
    }
    // The application follows the text while it is typed; its first rows are suggestions.
    readonly property string follow: carApp && target.typing ? target.typing : ""
    property string followed: ""
    readonly property var found: {
        const list = [];
        if (follow === "" || followed === "" || !target.screen)
            return list;
        for (const s of target.screen.content.sections || [])
            for (const r of s.rows || [])
                if (list.length < 3 && r.enabled !== false)
                    list.push(r);
        return list;
    }
    Timer {
        id: pause
        interval: 300
        onTriggered: {
            if (!sheet.typing || sheet.follow === "" || !sheet.target.screen || keys.text.trim() === sheet.followed)
                return;
            sheet.followed = keys.text.trim();
            sheet.target.screen.typed(sheet.follow, sheet.followed);
        }
    }
    function pick(row) {
        const view = target.view;
        close();
        if (view)
            view.tapRow(row);
    }
    readonly property bool needsConfirm: !carApp || target.confirm !== false
    readonly property string heading: {
        if (chosen !== "")
            return i18nc("@title", "Send to %1?", target.title || target.prompt || "");
        if (carApp)
            return target.prompt || "";
        return i18nc("@title", "Reply to %1", target.title || "");
    }

    function open() {
        chosen = "";
        keys.text = "";
        followed = "";
        typing = carApp && choices.length === 0 && keyboardAllowed && !carVoice.available;
        opened = true;
    }
    function close() {
        opened = false;
        chosen = "";
        typing = false;
    }
    function choose(text) {
        if (text.trim() === "")
            return;
        typing = false;
        if (needsConfirm)
            chosen = text;
        else
            submit(text);
    }
    function send() {
        submit(chosen);
    }
    // Speaks the text; the voice view asks before it is sent.
    function dictate() {
        dictating = true;
        voice.dictate(needsConfirm ? target.title || target.prompt || "" : target.prompt || target.title || "", needsConfirm);
    }
    property bool dictating: false
    Connections {
        target: voice
        function onDone(what, details) {
            if (what === "dictated" && sheet.dictating) {
                sheet.dictating = false;
                sheet.submit(details.text);
            }
        }
        function onClosed() { sheet.dictating = false }
    }
    function submit(text) {
        if (target.kind === "sms")
            host.sendSms(target.key, text);
        else if (target.kind === "notification")
            host.replyToNotification(target.id, text);
        else if (carApp && target.screen)
            target.screen.submitText(target.field, text);
        close();
    }
    // Back: the keyboard first, then the confirmation, then the sheet.
    function back() {
        if (typing && choices.length > 0) {
            typing = false;
            return true;
        }
        if (chosen !== "") {
            chosen = "";
            return true;
        }
        close();
        return true;
    }
    onKeyboardAllowedChanged: if (!keyboardAllowed) typing = false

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
        width: Math.min(Theme.px(sheet.typing ? 1500 : 1300), parent.width - Theme.px(180))
        height: Math.min(column.implicitHeight + Theme.px(60), parent.height - Theme.px(40))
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
                visible: text !== "" && !(sheet.typing && sheet.follow !== "")
                text: sheet.heading
                textFormat: Text.PlainText
                color: Theme.text
                font.pixelSize: Theme.px(32)
                font.weight: Font.DemiBold
                elide: Text.ElideRight
            }
            Flow {
                Layout.fillWidth: true
                visible: sheet.chosen === "" && !sheet.typing
                spacing: Theme.px(16)
                Repeater {
                    model: sheet.choices
                    delegate: CarButton {
                        required property string modelData
                        text: modelData
                        onClicked: sheet.choose(modelData)
                    }
                }
            }
            Text {
                textFormat: Text.PlainText
                Layout.fillWidth: true
                visible: sheet.chosen === "" && !sheet.typing && sheet.choices.length === 0 && !sheet.keyboardAllowed && !carVoice.available
                text: i18nc("@info", "Typing is not possible while driving.")
                color: Theme.muted
                font.pixelSize: Theme.px(26)
                wrapMode: Text.Wrap
            }
            // What is typed
            Rectangle {
                Layout.fillWidth: true
                visible: sheet.typing
                implicitHeight: Theme.px(80)
                radius: Theme.px(18)
                color: Theme.surface2
                Text {
                    anchors.fill: parent
                    anchors.leftMargin: Theme.px(24)
                    anchors.rightMargin: Theme.px(24)
                    verticalAlignment: Text.AlignVCenter
                    text: keys.text === "" && sheet.follow !== "" ? sheet.heading : keys.text + "|"
                    textFormat: Text.PlainText
                    color: keys.text === "" ? Theme.muted : Theme.text
                    font.pixelSize: Theme.px(30)
                    elide: Text.ElideLeft
                }
            }
            // Always as high, so that no key moves under the finger.
            RowLayout {
                Layout.fillWidth: true
                Layout.preferredHeight: Theme.px(92)
                visible: sheet.typing && sheet.follow !== ""
                spacing: Theme.px(12)
                uniformCellSizes: true
                Repeater {
                    model: 3
                    delegate: Rectangle {
                        id: suggestion
                        required property int index
                        readonly property var row: sheet.found[index] || null
                        Layout.fillWidth: true
                        Layout.preferredWidth: 100
                        Layout.fillHeight: true
                        radius: Theme.px(18)
                        color: !row ? "transparent" : suggestionTap.pressed ? Theme.chip : Theme.surface2
                        ColumnLayout {
                            anchors.fill: parent
                            anchors.leftMargin: Theme.px(18)
                            anchors.rightMargin: Theme.px(18)
                            spacing: 0
                            visible: suggestion.row !== null
                            Item { Layout.fillHeight: true }
                            Text {
                                Layout.fillWidth: true
                                text: suggestion.row ? suggestion.row.title : ""
                                textFormat: Text.PlainText
                                color: Theme.text
                                font.pixelSize: Theme.px(28)
                                font.weight: Font.DemiBold
                                elide: Text.ElideRight
                            }
                            Text {
                                Layout.fillWidth: true
                                visible: text !== ""
                                text: suggestion.row && suggestion.row.text ? suggestion.row.text[0] || "" : ""
                                textFormat: Text.PlainText
                                color: Theme.muted
                                font.pixelSize: Theme.px(22)
                                elide: Text.ElideRight
                            }
                            Item { Layout.fillHeight: true }
                        }
                        TapHandler {
                            id: suggestionTap
                            enabled: suggestion.row !== null
                            gesturePolicy: TapHandler.ReleaseWithinBounds
                            onTapped: sheet.pick(suggestion.row)
                        }
                    }
                }
            }
            CarKeyboard {
                id: keys
                onTextChanged: if (sheet.follow !== "") pause.restart()
                Layout.fillWidth: true
                visible: sheet.typing
                onDone: sheet.choose(keys.text)
            }
            Text {
                Layout.fillWidth: true
                visible: sheet.chosen !== ""
                text: "„" + sheet.chosen + "“"
                textFormat: Text.PlainText
                color: Theme.text
                font.pixelSize: Theme.px(34)
                wrapMode: Text.Wrap
                maximumLineCount: 4
                elide: Text.ElideRight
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
                    visible: sheet.chosen === "" && carVoice.available
                    style: "primary"
                    icon: "audio-input-microphone"
                    text: i18nc("@action:button", "Speak")
                    onClicked: sheet.dictate()
                }
                CarButton {
                    visible: sheet.chosen === "" && !sheet.typing && sheet.keyboardAllowed
                    icon: "input-keyboard"
                    text: i18nc("@action:button", "Keyboard")
                    onClicked: sheet.typing = true
                }
                CarButton {
                    icon: "window-close"
                    text: i18nc("@action:button", "Cancel")
                    onClicked: sheet.back()
                }
            }
        }
    }
}
