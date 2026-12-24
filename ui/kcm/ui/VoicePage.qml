// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kcmutils as KCM

// Practising the voice commands of the car on the phone: nothing is
// called, sent or played. Below, what helps with difficult names.
KCM.SimpleKCM {
    id: page
    title: i18ndc("linauto", "@title:window", "Voice commands")

    readonly property var practice: kcm.practice
    readonly property var voice: practice.voice
    property int step: 0
    // What came out of the last attempt, and whether the step is done.
    property string outcome: ""
    property bool succeeded: false

    readonly property string example: practice.example
    readonly property string firstName: example.split(" ")[0]
    readonly property var steps: [
        { title: i18ndc("linauto", "@title:group", "1. Call somebody"),
          text: i18ndc("linauto", "@info", "Press the microphone and say:"),
          say: voice.phrase("call", example),
          then: i18ndc("linauto", "@info", "A numbered list appears. Say the number, or tap. Nobody is called without this choice."),
          wants: "call" },
        { title: i18ndc("linauto", "@title:group", "2. Only the first name"),
          text: i18ndc("linauto", "@info", "The more often you call somebody, the further up they stand. Say:"),
          say: voice.phrase("call", firstName),
          then: i18ndc("linauto", "@info", "Not in the list? Say the first letters of the first and last name, for example “%1”. “More” shows the next ones, “Again” listens once more.", voice.phrase("letters", example)),
          wants: "call" },
        { title: i18ndc("linauto", "@title:group", "3. Only initials"),
          text: i18ndc("linauto", "@info", "Difficult names go by their initials as well. Say:"),
          say: voice.phrase("call", voice.phrase("letters", example)),
          then: i18ndc("linauto", "@info", "With much noise a spelling alphabet is understood better (“Anton Berta”)."),
          wants: "call" },
        { title: i18ndc("linauto", "@title:group", "4. Music"),
          text: i18ndc("linauto", "@info", "Say:"),
          say: voice.phrase("play", ""),
          then: i18ndc("linauto", "@info", "In the car the results come as a numbered list. “Pause”, “next song” and “resume” work too."),
          wants: "music" },
        { title: i18ndc("linauto", "@title:group", "5. Dictate a message"),
          text: i18ndc("linauto", "@info", "Say:"),
          say: voice.phrase("message", example),
          then: i18ndc("linauto", "@info", "Choose the person, then speak the text. It is sent only after “Send”."),
          wants: "message" }
    ]
    readonly property var current: step < steps.length ? steps[step] : null

    function go(n) {
        practice.stop();
        outcome = "";
        succeeded = false;
        step = n;
    }

    Component.onCompleted: practice.compare()
    Component.onDestruction: if (practice) practice.stop()
    onVisibleChanged: if (!visible) practice.stop()

    Connections {
        target: page.voice
        function onOpened() {
            page.outcome = "";
            page.succeeded = false;
        }
        function onDone(what, details) {
            const wants = page.current ? page.current.wants : "";
            const music = ["play", "resume", "pause", "next", "previous"].indexOf(what) >= 0;
            if (what === "call")
                page.outcome = i18ndc("linauto", "@info", "In the car, %1 would be called now.", details.title);
            else if (what === "message")
                page.outcome = i18ndc("linauto", "@info", "In the car, %1 would now get: “%2”", details.title, details.text);
            else if (what === "play")
                page.outcome = i18ndc("linauto", "@info", "In the car, the music application would look for “%1”.", details.text);
            else if (music)
                page.outcome = i18ndc("linauto", "@info", "In the car, this would control the music.");
            else if (what === "read")
                page.outcome = i18ndc("linauto", "@info", "In the car, new messages would be read aloud.");
            page.succeeded = what === wants || (wants === "music" && music);
            if (what === "play")
                Qt.callLater(page.voice.close);
        }
    }
    Connections {
        target: page.practice
        function onLearned(name, sentence) {
            teachResult.text = sentence !== "" ? i18ndc("linauto", "@info", "Heard “%1”. It will be found as %2 from now on.", sentence, name)
                                               : i18ndc("linauto", "@info", "Nothing was heard.");
        }
    }

    ColumnLayout {
        spacing: Kirigami.Units.largeSpacing

        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: !page.voice.available
            type: Kirigami.MessageType.Information
            text: i18ndc("linauto", "@info", "Speech recognition is not installed. It comes with the keyboard Keyloom: package “keyloom-speech-de” for German, “keyloom-speech-en” for English.")
        }
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.voice.available && page.practice.contacts.length === 0
            type: Kirigami.MessageType.Information
            text: i18ndc("linauto", "@info", "There are no contacts with a phone number yet; calling can be practised when there are.")
        }

        // The exercise
        Kirigami.Heading {
            Layout.fillWidth: true
            level: 2
            wrapMode: Text.Wrap
            text: page.current ? page.current.title : i18ndc("linauto", "@title:group", "That was all")
        }
        QQC2.Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            text: page.current ? page.current.text : i18ndc("linauto", "@info", "In the car, press the voice button on the steering wheel or the microphone on the display. “Help” shows the commands. It is louder there and the microphone is another one: expect a few more mistakes than here.")
        }
        Kirigami.Heading {
            Layout.fillWidth: true
            visible: page.current !== null
            level: 1
            wrapMode: Text.Wrap
            horizontalAlignment: Text.AlignHCenter
            text: page.current ? i18ndc("linauto", "@info a sentence to say", "“%1”", page.current.say) : ""
        }
        QQC2.RoundButton {
            Layout.alignment: Qt.AlignHCenter
            visible: page.current !== null
            enabled: page.voice.available && !page.voice.thinking
            implicitWidth: Kirigami.Units.gridUnit * (4 + (page.voice.listening ? page.voice.level : 0))
            implicitHeight: implicitWidth
            icon.name: "audio-input-microphone"
            icon.width: Kirigami.Units.iconSizes.medium
            icon.height: Kirigami.Units.iconSizes.medium
            highlighted: page.voice.listening
            // The style colours a focused button like a highlighted one.
            focusPolicy: Qt.TabFocus
            text: i18ndc("linauto", "@action:button", "Speak")
            display: QQC2.AbstractButton.IconOnly
            onClicked: page.voice.mode === "notice" || page.voice.mode === "help" ? page.voice.again() : page.voice.press()
        }
        QQC2.Label {
            Layout.fillWidth: true
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            visible: text !== ""
            font.bold: true
            textFormat: Text.PlainText
            text: page.voice.mode !== "" ? page.voice.title : ""
        }
        QQC2.Label {
            Layout.fillWidth: true
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            visible: text !== ""
            textFormat: Text.PlainText
            text: page.voice.mode === "" ? "" : page.voice.heard !== "" ? i18ndc("linauto", "@info", "Heard: “%1”", page.voice.heard)
                  : page.voice.listening ? i18ndc("linauto", "@info the microphone is open", "Listening …") : ""
        }
        Repeater {
            model: page.voice.mode === "choose" ? page.voice.rows : []
            delegate: QQC2.ItemDelegate {
                required property var modelData
                Layout.fillWidth: true
                text: modelData.number + "   " + modelData.title + (modelData.subtitle ? "  (" + modelData.subtitle + ")" : "")
                onClicked: page.voice.choose(modelData.number)
            }
        }
        RowLayout {
            Layout.alignment: Qt.AlignHCenter
            visible: page.voice.mode === "choose" || page.voice.mode === "confirm"
            QQC2.Button {
                visible: page.voice.mode === "confirm"
                text: i18ndc("linauto", "@action:button", "Send")
                onClicked: page.voice.send()
            }
            QQC2.Button {
                visible: page.voice.mode === "choose" && page.voice.more
                text: i18ndc("linauto", "@action:button next page of a list", "More")
                onClicked: page.voice.nextPage()
            }
            QQC2.Button {
                text: i18ndc("linauto", "@action:button speak anew", "Again")
                onClicked: page.voice.again()
            }
            QQC2.Button {
                text: i18ndc("linauto", "@action:button", "Cancel")
                onClicked: page.voice.close()
            }
        }
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.outcome !== ""
            type: page.succeeded ? Kirigami.MessageType.Positive : Kirigami.MessageType.Information
            text: page.outcome
        }
        QQC2.Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            visible: page.current !== null
            text: page.current ? page.current.then : ""
        }
        RowLayout {
            Layout.fillWidth: true
            QQC2.Button {
                visible: page.step > 0
                text: page.current ? i18ndc("linauto", "@action:button previous step", "Back") : i18ndc("linauto", "@action:button", "From the beginning")
                onClicked: page.go(page.current ? page.step - 1 : 0)
            }
            Item { Layout.fillWidth: true }
            QQC2.Button {
                visible: page.current !== null
                highlighted: page.succeeded
                text: page.succeeded ? i18ndc("linauto", "@action:button next step", "Next") : i18ndc("linauto", "@action:button", "Skip")
                onClicked: page.go(page.step + 1)
            }
        }

        Kirigami.Separator { Layout.fillWidth: true }

        // Difficult names
        Kirigami.Heading {
            Layout.fillWidth: true
            level: 2
            wrapMode: Text.Wrap
            text: i18ndc("linauto", "@title:group", "Difficult names")
        }
        QQC2.Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            text: i18ndc("linauto", "@info", "Give a contact a name of its own for voice commands, or say its name once: the car then knows how it is heard. The car also learns when you choose somebody after an unclear sentence. All of this stays on the phone, as text.")
        }
        QQC2.ComboBox {
            id: who
            Layout.fillWidth: true
            editable: true
            model: page.practice.contacts
            enabled: count > 0
        }
        RowLayout {
            Layout.fillWidth: true
            QQC2.TextField {
                id: nickname
                Layout.fillWidth: true
                placeholderText: i18ndc("linauto", "@info:placeholder", "Another name, for example “Mum”")
                onAccepted: save.clicked()
            }
            QQC2.Button {
                id: save
                enabled: who.currentIndex >= 0 && nickname.text.trim() !== ""
                text: i18ndc("linauto", "@action:button", "Save")
                onClicked: {
                    page.practice.setNickname(who.textAt(who.currentIndex), nickname.text);
                    nickname.clear();
                }
            }
        }
        QQC2.Button {
            Layout.fillWidth: true
            enabled: page.voice.available && who.currentIndex >= 0
            icon.name: "audio-input-microphone"
            text: page.practice.teaching !== "" ? i18ndc("linauto", "@info", "Say now: “%1”", page.voice.phrase("call", page.practice.teaching))
                                                : i18ndc("linauto", "@action:button", "Say the name once")
            onClicked: {
                teachResult.text = "";
                if (page.practice.teaching !== "")
                    page.practice.stop();
                else
                    page.practice.teach(who.textAt(who.currentIndex));
            }
        }
        QQC2.Label {
            id: teachResult
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            visible: text !== ""
        }
        Repeater {
            model: page.practice.taught
            delegate: ColumnLayout {
                id: known
                required property var modelData
                Layout.fillWidth: true
                spacing: 0
                RowLayout {
                    Layout.fillWidth: true
                    QQC2.Label {
                        Layout.fillWidth: true
                        wrapMode: Text.Wrap
                        textFormat: Text.PlainText
                        font.bold: true
                        text: known.modelData.nickname !== "" ? i18ndc("linauto", "@info contact and its other name", "%1, also “%2”", known.modelData.name, known.modelData.nickname) : known.modelData.name
                    }
                    QQC2.ToolButton {
                        visible: known.modelData.nickname !== ""
                        icon.name: "edit-delete-remove"
                        text: i18ndc("linauto", "@action:button", "Remove the other name")
                        display: QQC2.AbstractButton.IconOnly
                        onClicked: page.practice.setNickname(known.modelData.name, "")
                    }
                }
                Repeater {
                    model: known.modelData.heard
                    delegate: RowLayout {
                        id: sentence
                        required property string modelData
                        Layout.fillWidth: true
                        QQC2.Label {
                            Layout.fillWidth: true
                            wrapMode: Text.Wrap
                            textFormat: Text.PlainText
                            text: i18ndc("linauto", "@info", "Heard: “%1”", sentence.modelData)
                        }
                        QQC2.ToolButton {
                            icon.name: "edit-delete-remove"
                            text: i18ndc("linauto", "@action:button", "Forget")
                            display: QQC2.AbstractButton.IconOnly
                            onClicked: page.practice.forget(known.modelData.name, sentence.modelData)
                        }
                    }
                }
            }
        }
        QQC2.Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            visible: page.practice.similar.length > 0
            text: i18ndc("linauto", "@info", "These contacts sound alike; tap one to give it another name:")
        }
        Flow {
            Layout.fillWidth: true
            spacing: Kirigami.Units.smallSpacing
            Repeater {
                model: page.practice.similar
                delegate: QQC2.Button {
                    required property var modelData
                    text: modelData.a + " / " + modelData.b
                    onClicked: {
                        who.currentIndex = who.find(modelData.a);
                        nickname.forceActiveFocus();
                    }
                }
            }
        }
    }
}
