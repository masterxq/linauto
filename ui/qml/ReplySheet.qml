// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Text for a reply or an application: prepared texts and suggestions, the
// keyboard while the car allows typing; then confirm (if asked) and send.
// Targets: {kind: "sms", key, title}, {kind: "notification", id, title},
// {kind: "carapp", screen, field, prompt, confirm, suggestions, reply, typing,
// view}.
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
    // The application follows the text while it is typed. The first rows of a
    // search are suggestions, tapping one chooses it; completions only change the text.
    readonly property string follow: carApp && target.typing ? target.typing : ""
    property string followed: ""
    readonly property bool searching: follow !== "" && !!target.screen && target.screen.type === "search"
    // Once the application has completions, their row stays: nothing moves.
    property bool completing: false
    property var places: []
    // They belong to the text as it is now.
    property bool current: false
    function complete() {
        const all = opened && follow !== "" && target.screen ? target.screen.content.completions : undefined;
        const c = all && all.field === follow ? all : undefined;
        if (c)
            completing = true;
        current = !!c && c.for === keys.text;
        if (current)
            places = c.places;
        else if (!c)
            places = [];
    }
    function take(entry) {
        keys.text = entry.text;
        keys.expect(entry.next);
        tell();
    }
    Connections {
        target: sheet.carApp && sheet.target.screen ? sheet.target.screen : null
        function onContentChanged() { sheet.complete() }
    }

    // Design pixels left for the keys. What does not fit is decided by the
    // display, not by what is there to show: first smaller keys, then no rows.
    readonly property real room: (height - Theme.px(100)) / Theme.u
    readonly property real keyRoom: (room - 214) / 4
    readonly property bool rowsFit: !completing || keyRoom - 26 >= 72
    readonly property var found: {
        const list = [];
        if (!searching || followed === "" || !target.screen)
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
        onTriggered: sheet.tell()
    }
    function tell() {
        pause.stop();
        // A space at the end says that a word is complete.
        const text = completing ? keys.text : keys.text.trim();
        if (!typing || follow === "" || !target.screen || text === followed)
            return;
        followed = text;
        target.screen.typed(follow, text);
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
        keys.clear();
        followed = "";
        completing = false;
        places = [];
        typing = carApp && choices.length === 0 && keyboardAllowed && !carVoice.available;
        opened = true;
        complete();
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
            spacing: Theme.px(sheet.typing && sheet.completing ? 12 : 18)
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
            // What is typed; with completions the buttons are beside it.
            RowLayout {
                Layout.fillWidth: true
                visible: sheet.typing
                spacing: Theme.px(12)
                Rectangle {
                    Layout.fillWidth: true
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
                CarButton {
                    visible: sheet.completing && carVoice.available
                    size: 80
                    icon: "audio-input-microphone"
                    onClicked: sheet.dictate()
                }
                CarButton {
                    visible: sheet.completing
                    size: 80
                    icon: "window-close"
                    onClicked: sheet.back()
                }
            }
            // Always as high, so that no key moves under the finger.
            RowLayout {
                Layout.fillWidth: true
                Layout.preferredHeight: Theme.px(92)
                visible: sheet.typing && sheet.searching && sheet.rowsFit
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
                        CarIcon {
                            id: suggestionIcon
                            anchors.left: parent.left
                            anchors.leftMargin: Theme.px(18)
                            anchors.verticalCenter: parent.verticalCenter
                            visible: sheet.completing && source !== ""
                            source: suggestion.row && suggestion.row.icon || ""
                            size: 36
                            color: Theme.muted
                        }
                        ColumnLayout {
                            anchors.fill: parent
                            anchors.leftMargin: Theme.px(suggestionIcon.visible ? 66 : 18)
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
                                fontSizeMode: Text.HorizontalFit
                                minimumPixelSize: Theme.px(22)
                                font.weight: Font.DemiBold
                                // Often the end tells them apart, as a number.
                                elide: Text.ElideMiddle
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
            // Beside the keys, as they only type.
            RowLayout {
                Layout.fillWidth: true
                Layout.preferredHeight: Theme.px(80)
                visible: sheet.typing && sheet.completing
                spacing: Theme.px(12)
                uniformCellSizes: true
                Repeater {
                    model: 3
                    delegate: Rectangle {
                        id: completion
                        required property int index
                        readonly property var entry: sheet.places[index] || {}
                        readonly property bool there: !!entry.text
                        Layout.fillWidth: true
                        Layout.preferredWidth: 100
                        Layout.fillHeight: true
                        radius: height / 2
                        color: completionTap.pressed ? Theme.chip : "transparent"
                        border.width: there ? Theme.px(3) : 0
                        border.color: Theme.accent
                        // Of the text before: stays until the answer, but cannot be taken.
                        opacity: sheet.current ? 1 : 0.4
                        Text {
                            anchors.fill: parent
                            anchors.leftMargin: Theme.px(22)
                            anchors.rightMargin: Theme.px(22)
                            text: completion.entry.title || ""
                            textFormat: Text.PlainText
                            color: Theme.text
                            horizontalAlignment: Text.AlignHCenter
                            verticalAlignment: Text.AlignVCenter
                            font.pixelSize: Theme.px(30)
                            fontSizeMode: Text.HorizontalFit
                            minimumPixelSize: Theme.px(23)
                            elide: Text.ElideMiddle
                        }
                        TapHandler {
                            id: completionTap
                            enabled: completion.there && sheet.current
                            gesturePolicy: TapHandler.ReleaseWithinBounds
                            onTapped: sheet.take(completion.entry)
                        }
                    }
                }
            }
            CarKeyboard {
                id: keys
                keySize: sheet.completing ? Math.max(48, Math.min(84, sheet.searching && sheet.rowsFit ? sheet.keyRoom - 26 : sheet.keyRoom)) : 84
                onTextChanged: {
                    if (sheet.follow !== "")
                        pause.restart();
                    sheet.complete();
                }
                Layout.fillWidth: true
                visible: sheet.typing
                onDone: sheet.choose(keys.text.trim())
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
                visible: !(sheet.typing && sheet.completing)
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
