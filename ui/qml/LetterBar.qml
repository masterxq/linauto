// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick

// Letters beside a long list: [{title, offset}]. Tapping or dragging along
// them jumps; the letter under the finger is shown large.
Item {
    id: bar
    property var letters: []
    property int first: 0
    signal jump(int offset)
    readonly property int current: {
        let at = 0;
        for (let i = 0; i < letters.length; ++i)
            if (letters[i].offset <= first)
                at = i;
        return at;
    }
    property int held: -1
    visible: letters.length > 1
    implicitWidth: Theme.px(64)

    function pick(y) {
        const i = Math.max(0, Math.min(letters.length - 1, Math.floor(y / height * letters.length)));
        if (i === held)
            return;
        held = i;
        jump(letters[i].offset);
    }

    Rectangle {
        anchors.fill: parent
        radius: width / 2
        color: Theme.surface2
    }
    Repeater {
        model: bar.letters
        delegate: Text {
            required property var modelData
            required property int index
            readonly property bool on: index === (bar.held >= 0 ? bar.held : bar.current)
            width: bar.width
            height: bar.height / bar.letters.length
            y: index * height
            textFormat: Text.PlainText
            text: modelData.title
            color: on ? Theme.accent : Theme.muted
            font.pixelSize: Math.min(Theme.px(24), height * 0.95)
            font.weight: on ? Font.Bold : Font.DemiBold
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
        }
    }
    MouseArea {
        anchors.fill: parent
        preventStealing: true
        onPressed: mouse => bar.pick(mouse.y)
        onPositionChanged: mouse => bar.pick(mouse.y)
        onReleased: bar.held = -1
        onCanceled: bar.held = -1
    }
    Rectangle {
        visible: bar.held >= 0
        anchors.right: parent.left
        anchors.rightMargin: Theme.px(24)
        y: Math.max(0, Math.min(bar.height - height, (bar.held + 0.5) * bar.height / bar.letters.length - height / 2))
        width: Theme.px(150)
        height: width
        radius: Theme.px(32)
        color: Theme.accent
        Text {
            anchors.centerIn: parent
            textFormat: Text.PlainText
            text: bar.held >= 0 ? bar.letters[bar.held].title : ""
            color: Theme.accentText
            font.pixelSize: Theme.px(90)
            font.weight: Font.Bold
        }
    }
}
