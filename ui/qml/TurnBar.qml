// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// The next manoeuvre in one line, over the sections without the map.
Rectangle {
    id: bar
    signal clicked()
    readonly property var guidance: carMap.guidance
    TurnCard { id: source; visible: false }

    visible: carMap.guided && !!guidance.maneuver
    implicitHeight: Theme.px(100)
    radius: Theme.px(24)
    color: Theme.turn
    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: Theme.px(30)
        anchors.rightMargin: Theme.px(30)
        spacing: Theme.px(26)
        ManeuverArrow { maneuver: source.maneuver; size: 62 }
        Text {
            textFormat: Text.PlainText
            text: source.lost ? i18nc("@info", "New route…") : carMap.distanceText(bar.guidance.to_next_m, source.imperial)
            color: "white"
            font.pixelSize: Theme.px(42)
            font.weight: Font.Bold
        }
        Text {
            textFormat: Text.PlainText
            Layout.fillWidth: true
            text: source.road || source.maneuver.text || ""
            color: "#dfe5eb"
            font.pixelSize: Theme.px(34)
            elide: Text.ElideRight
        }
        Text {
            textFormat: Text.PlainText
            visible: bar.width > Theme.px(900) && bar.guidance.remaining_s > 0
            text: i18nc("@info %1 time of arrival, %2 remaining time", "Arrival %1 · %2", carMap.arrivalText(bar.guidance.remaining_s), carMap.durationText(bar.guidance.remaining_s))
            color: "#b9c4cf"
            font.pixelSize: Theme.px(28)
        }
    }
    TapHandler { gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: bar.clicked() }
}
