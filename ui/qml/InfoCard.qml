// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Start page: time, day and night colours, and what the phone and the car
// report. Phone and car have a field each with its name, so that their
// charges cannot be taken for one another.
Card {
    id: card
    readonly property bool roomy: width > Theme.px(600)
    readonly property bool carKnown: vitals.carCharge >= 0 || vitals.carRange >= 0
    padding: 22

    component Field: Rectangle {
        id: field
        property string name
        property string icon
        default property alias content: inner.data
        Layout.fillWidth: true
        Layout.fillHeight: true
        Layout.preferredWidth: 1
        radius: Theme.px(20)
        color: Theme.surface2
        ColumnLayout {
            anchors.fill: parent
            anchors.margins: Theme.px(14)
            spacing: Theme.px(4)
            RowLayout {
                Layout.fillHeight: false
                spacing: Theme.px(8)
                CarIcon { source: field.icon; size: 26; color: Theme.muted }
                Text {
                    textFormat: Text.PlainText
                    Layout.fillWidth: true
                    text: field.name
                    color: Theme.muted
                    font.pixelSize: Theme.px(22)
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                }
            }
            RowLayout {
                id: inner
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredHeight: 1
                spacing: Theme.px(10)
            }
        }
    }
    component Value: Text {
        textFormat: Text.PlainText
        color: Theme.text
        font.pixelSize: Theme.px(card.roomy ? 36 : 30)
        font.weight: Font.Bold
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: Theme.px(14)
        RowLayout {
            Layout.fillWidth: true
            Text {
                visible: card.roomy
                textFormat: Text.PlainText
                Layout.fillWidth: true
                text: rail.time
                color: Theme.text
                font.pixelSize: Theme.px(60)
                font.weight: Font.Bold
            }
            Segmented {
                Layout.alignment: Qt.AlignHCenter
                current: settings.theme
                options: [
                    { value: 0, text: i18nc("@option day or night colours", "Automatic") },
                    { value: 1, text: i18nc("@option theme", "Day") },
                    { value: 2, text: i18nc("@option theme", "Night") }
                ]
                onChosen: value => settings.theme = value
            }
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: Theme.px(14)
            Field {
                name: i18nc("@title", "Phone")
                icon: "smartphone"
                PhoneBattery { Layout.leftMargin: Theme.px(4); size: card.roomy ? 30 : 26; level: vitals.battery; charging: vitals.charging; color: Theme.text; ground: Theme.surface2 }
                Value { text: i18nc("@info charge in percent", "%1 %", vitals.battery) }
                Item { Layout.fillWidth: true }
                Reception { visible: card.roomy; size: 30 }
            }
            Field {
                visible: card.carKnown
                name: i18nc("@title", "Car")
                icon: "qrc:/linauto/icons/car.svg"
                Value { visible: vitals.carCharge >= 0; text: i18nc("@info charge in percent", "%1 %", vitals.carCharge) }
                Item { Layout.fillWidth: true }
                Text {
                    visible: vitals.carRange >= 0 && card.roomy
                    textFormat: Text.PlainText
                    text: i18nc("@info range of the car", "%1 km", vitals.carRange)
                    color: Theme.muted
                    font.pixelSize: Theme.px(28)
                }
            }
        }
    }
}
