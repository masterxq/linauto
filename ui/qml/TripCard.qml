// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// What remains of the trip, and its end.
Rectangle {
    id: card
    // The action that ends the trip, if the application offers one.
    property var stop: null
    signal stopped()
    readonly property var guidance: carMap.guidance
    readonly property real seconds: guidance.remaining_s > 0 ? guidance.remaining_s : -1

    visible: carMap.guided && seconds > 0
    implicitWidth: row.implicitWidth + Theme.px(56)
    implicitHeight: Theme.px(116)
    radius: Theme.px(26)
    color: Theme.surface

    component Value: ColumnLayout {
        property string value
        property string label
        spacing: 0
        Text {
            textFormat: Text.PlainText
            Layout.alignment: Qt.AlignHCenter
            text: parent.value
            color: Theme.text
            font.pixelSize: Theme.px(38)
            font.weight: Font.Bold
        }
        Text {
            textFormat: Text.PlainText
            Layout.alignment: Qt.AlignHCenter
            text: parent.label
            color: Theme.muted
            font.pixelSize: Theme.px(23)
        }
    }
    RowLayout {
        id: row
        anchors.centerIn: parent
        spacing: Theme.px(36)
        Value { value: carMap.arrivalText(card.seconds); label: i18nc("@label time of arrival", "Arrival") }
        Value { value: carMap.durationText(card.seconds); label: i18nc("@label remaining time", "Time") }
        Value { value: carMap.distanceText(card.guidance.remaining_m, card.guidance.units === "imperial"); label: i18nc("@label remaining distance", "Distance") }
        Rectangle {
            visible: !!card.stop
            implicitWidth: Theme.px(84)
            implicitHeight: Theme.px(84)
            radius: width / 2
            color: Qt.alpha(Theme.bad, stopTap.pressed ? 0.35 : 0.15)
            CarIcon { anchors.centerIn: parent; source: "window-close"; size: 38; color: Theme.bad }
            TapHandler { id: stopTap; gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: card.stopped() }
        }
    }
}
