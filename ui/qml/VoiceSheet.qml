// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// The voice commands: what is heard, numbered lists to choose from by
// voice or by tapping, the dictated text before it is sent, and the
// commands there are.
Item {
    id: sheet
    readonly property string mode: voice.mode
    visible: mode !== ""
    z: 38

    Rectangle {
        anchors.fill: parent
        color: Theme.scrim
        MouseArea {
            anchors.fill: parent
            onClicked: voice.close()
        }
    }
    Rectangle {
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.horizontalCenterOffset: Theme.px(60)
        anchors.verticalCenter: parent.verticalCenter
        width: Math.min(Theme.px(1300), parent.width - Theme.px(160))
        height: Math.min(column.implicitHeight + Theme.px(48), parent.height - Theme.px(24))
        radius: Theme.px(34)
        color: Theme.surface
        MouseArea { anchors.fill: parent }
        ColumnLayout {
            id: column
            anchors.fill: parent
            anchors.margins: Theme.px(24)
            spacing: Theme.px(12)

            RowLayout {
                Layout.fillWidth: true
                spacing: Theme.px(24)
                // The microphone: grows with the voice; press to end the
                // sentence, or to speak again.
                Item {
                    implicitWidth: Theme.px(116)
                    implicitHeight: Theme.px(116)
                    Rectangle {
                        anchors.centerIn: parent
                        readonly property real size: Theme.px(88) + (voice.listening ? Theme.px(28) * voice.level : 0)
                        width: size
                        height: size
                        radius: size / 2
                        color: Theme.accent
                        opacity: 0.3
                    }
                    Rectangle {
                        anchors.centerIn: parent
                        width: Theme.px(88)
                        height: width
                        radius: width / 2
                        color: voice.listening ? Theme.accent : micTap.pressed ? Theme.chip : Theme.surface2
                        CarIcon {
                            anchors.centerIn: parent
                            source: "audio-input-microphone"
                            size: 44
                            color: voice.listening ? Theme.accentText : Theme.text
                        }
                    }
                    TapHandler {
                        id: micTap
                        gesturePolicy: TapHandler.ReleaseWithinBounds
                        onTapped: sheet.mode === "notice" || sheet.mode === "help" ? voice.again() : voice.press()
                    }
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: Theme.px(4)
                    Text {
                        Layout.fillWidth: true
                        text: voice.title
                        textFormat: Text.PlainText
                        color: Theme.text
                        font.pixelSize: Theme.px(34)
                        font.weight: Font.DemiBold
                        elide: Text.ElideRight
                    }
                    Text {
                        Layout.fillWidth: true
                        visible: text !== ""
                        text: sheet.mode === "confirm" ? "" : voice.heard !== "" ? voice.heard
                              : voice.listening ? i18nc("@info the microphone is open", "Listening …") : ""
                        textFormat: Text.PlainText
                        color: Theme.muted
                        font.pixelSize: Theme.px(26)
                        wrapMode: Text.Wrap
                        maximumLineCount: sheet.mode === "dictate" ? 5 : 2
                        elide: Text.ElideRight
                    }
                }
                CarButton {
                    round: true
                    size: 80
                    icon: "window-close"
                    onClicked: voice.close()
                }
            }

            // The text before it is sent.
            Text {
                Layout.fillWidth: true
                visible: sheet.mode === "confirm"
                text: "„" + voice.heard + "“"
                textFormat: Text.PlainText
                color: Theme.text
                font.pixelSize: Theme.px(34)
                wrapMode: Text.Wrap
                maximumLineCount: 6
                elide: Text.ElideRight
            }

            // The numbered list: on a low display the rows shrink so that
            // all five are there.
            Repeater {
                model: sheet.mode === "choose" ? voice.rows : []
                delegate: Rectangle {
                    id: entry
                    required property var modelData
                    readonly property real space: sheet.height - Theme.px(24 + 48 + 116 + 88 + 7 * 12)
                    Layout.fillWidth: true
                    implicitHeight: Math.max(Theme.px(64), Math.min(Theme.px(88), space / 5))
                    radius: Theme.px(20)
                    color: rowTap.pressed ? Theme.chip : Theme.surface2
                    TapHandler {
                        id: rowTap
                        gesturePolicy: TapHandler.ReleaseWithinBounds
                        onTapped: voice.choose(entry.modelData.number)
                    }
                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: Theme.px(24)
                        anchors.rightMargin: Theme.px(24)
                        spacing: Theme.px(22)
                        Text {
                            Layout.preferredWidth: Theme.px(40)
                            horizontalAlignment: Text.AlignHCenter
                            text: entry.modelData.number
                            textFormat: Text.PlainText
                            color: Theme.accent
                            font.pixelSize: Theme.px(44)
                            font.weight: Font.Bold
                        }
                        Avatar {
                            size: 56
                            photo: entry.modelData.photo || ""
                            initials: entry.modelData.initials || ""
                            icon: entry.modelData.icon || ""
                            colour: entry.modelData.colour || Theme.muted
                        }
                        Text {
                            Layout.fillWidth: true
                            text: entry.modelData.title
                            textFormat: Text.PlainText
                            color: Theme.text
                            font.pixelSize: Theme.px(32)
                            font.weight: Font.DemiBold
                            elide: Text.ElideRight
                        }
                        Text {
                            Layout.maximumWidth: entry.width * 0.42
                            visible: text !== ""
                            text: entry.modelData.subtitle || ""
                            textFormat: Text.PlainText
                            color: Theme.muted
                            font.pixelSize: Theme.px(24)
                            elide: Text.ElideRight
                        }
                    }
                }
            }

            // The commands: when asked for, or after a sentence that was
            // not understood; also while the first one is awaited.
            GridLayout {
                Layout.fillWidth: true
                visible: sheet.mode === "help" || (sheet.mode === "command" && voice.heard === "")
                columns: 2
                columnSpacing: Theme.px(36)
                rowSpacing: Theme.px(8)
                Repeater {
                    model: voice.examples
                    delegate: ColumnLayout {
                        required property var modelData
                        Layout.fillWidth: true
                        Layout.preferredWidth: 1
                        spacing: 0
                        Text {
                            Layout.fillWidth: true
                            text: "„" + modelData.say + "“"
                            textFormat: Text.PlainText
                            color: Theme.text
                            font.pixelSize: Theme.px(28)
                            font.weight: Font.DemiBold
                            elide: Text.ElideRight
                        }
                        Text {
                            Layout.fillWidth: true
                            text: modelData.does
                            textFormat: Text.PlainText
                            color: Theme.muted
                            font.pixelSize: Theme.px(22)
                            elide: Text.ElideRight
                        }
                    }
                }
            }

            RowLayout {
                visible: sheet.mode === "confirm" || sheet.mode === "choose" || sheet.mode === "dictate"
                spacing: Theme.px(16)
                CarButton {
                    visible: sheet.mode === "confirm"
                    style: "primary"
                    icon: "mail-send"
                    text: i18nc("@action:button", "Send")
                    onClicked: voice.send()
                }
                CarButton {
                    visible: sheet.mode === "dictate" && voice.listening
                    style: "primary"
                    icon: "dialog-ok"
                    text: i18nc("@action:button end of dictation", "Done")
                    onClicked: voice.press()
                }
                CarButton {
                    visible: sheet.mode === "choose" && voice.more
                    icon: "go-next"
                    text: i18nc("@action:button next page of a list", "More")
                    onClicked: voice.nextPage()
                }
                CarButton {
                    visible: sheet.mode !== "dictate"
                    icon: "view-refresh"
                    text: i18nc("@action:button speak anew", "Again")
                    onClicked: voice.again()
                }
            }
        }
    }
}
