// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Keyboard of the car display (only while the car allows typing): letters
// in the layout of the language, digits and signs, large keys.
ColumnLayout {
    id: keyboard
    property string text: ""
    property bool shift: false
    property bool symbols: false
    // The page with the digits was opened by expect(), not by the user.
    property bool expected: false
    // Design pixels
    property real keySize: 84
    readonly property bool german: settings.localeName.startsWith("de")
    signal done()
    // What is probably typed next: "digits", "letters" or nothing.
    function expect(next) {
        shift = false;
        if (next === "")
            return;
        expected = next === "digits" && (expected || !symbols);
        symbols = next === "digits";
    }
    function clear() {
        text = "";
        if (expected)
            expect("letters");
    }
    spacing: Theme.px(10)

    readonly property var letters: german ? ["qwertzuiopü", "asdfghjklöä", "yxcvbnmß"] : ["qwertyuiop", "asdfghjkl", "zxcvbnm"]
    readonly property var signs: ["1234567890", "@#&*-+()/", ".,?!'\":;"]
    readonly property var rows: symbols ? signs : letters

    component Key: Rectangle {
        id: key
        property string label
        property string icon
        property real weight: 1
        signal pressed()
        Layout.fillWidth: true
        Layout.preferredWidth: weight * 100
        implicitHeight: Theme.px(keyboard.keySize)
        radius: Theme.px(16)
        color: keyTap.pressed ? Theme.chip : Theme.surface2
        Text {
            anchors.centerIn: parent
            visible: key.icon === ""
            text: key.label
            textFormat: Text.PlainText
            color: Theme.text
            font.pixelSize: Theme.px(32)
        }
        CarIcon {
            anchors.centerIn: parent
            visible: key.icon !== ""
            source: key.icon
            size: 36
        }
        TapHandler {
            id: keyTap
            gesturePolicy: TapHandler.ReleaseWithinBounds
            onTapped: key.pressed()
        }
    }

    Repeater {
        model: keyboard.rows
        delegate: RowLayout {
            id: keyRow
            required property string modelData
            required property int index
            Layout.fillWidth: true
            spacing: Theme.px(10)
            Key {
                visible: keyRow.index === 2
                icon: keyboard.symbols ? "" : "go-up"
                label: ""
                weight: 1.5
                color: keyboard.shift ? Theme.accent : Theme.surface2
                onPressed: keyboard.shift = !keyboard.shift
            }
            Repeater {
                model: keyRow.modelData.split("")
                delegate: Key {
                    required property string modelData
                    label: keyboard.shift ? modelData.toUpperCase() : modelData
                    onPressed: {
                        keyboard.text += label;
                        keyboard.shift = false;
                    }
                }
            }
            Key {
                visible: keyRow.index === 2
                icon: "edit-clear"
                weight: 1.5
                onPressed: keyboard.text = keyboard.text.slice(0, -1)
            }
        }
    }
    RowLayout {
        Layout.fillWidth: true
        spacing: Theme.px(10)
        Key {
            label: keyboard.symbols ? "abc" : "?123"
            weight: 1.5
            onPressed: {
                keyboard.symbols = !keyboard.symbols;
                keyboard.expected = false;
            }
        }
        Key {
            label: " "
            weight: 6
            onPressed: {
                keyboard.text += " ";
                // The number is complete.
                if (keyboard.expected)
                    keyboard.expect("letters");
            }
        }
        Key {
            icon: "dialog-ok"
            weight: 1.5
            color: Theme.accent
            onPressed: keyboard.done()
        }
    }
}
