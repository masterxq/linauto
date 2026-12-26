// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// The next manoeuvre: arrow, distance, road, lanes, and what follows
// closely. Dark by day and night, so that it stands out from the map.
Rectangle {
    id: card
    readonly property var guidance: carMap.guidance
    readonly property var maneuver: guidance.maneuver || ({})
    readonly property bool imperial: guidance.units === "imperial"
    // Number and name of the road, or where the sign points.
    readonly property string road: {
        const ref = (maneuver.ref || "").trim();
        const name = maneuver.road && maneuver.road !== ref ? maneuver.road : (maneuver.toward || "");
        return ref === "" || name.indexOf(ref) >= 0 ? name : name === "" ? ref : ref + " " + name;
    }
    readonly property bool lost: guidance.off_route === true
    // What the application does about it, else that it looks for a route.
    readonly property string lostTitle: guidance.off_title || i18nc("@info", "New route…")
    // Lanes known in words only: no picture is made up.
    readonly property string laneWords: !lost && lanes.lanes.length <= 1 ? maneuver.lanes_text || "" : ""
    signal clicked()

    visible: carMap.guided && !!guidance.maneuver
    implicitHeight: column.implicitHeight + Theme.px(36)
    radius: Theme.px(26)
    color: Theme.turn

    ColumnLayout {
        id: column
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        anchors.leftMargin: Theme.px(28)
        anchors.rightMargin: Theme.px(28)
        spacing: Theme.px(10)
        RowLayout {
            spacing: Theme.px(26)
            ManeuverArrow { maneuver: card.maneuver; size: 96; opacity: card.lost ? 0.4 : 1 }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 0
                Text {
                    textFormat: Text.PlainText
                    Layout.fillWidth: true
                    text: card.lost ? card.lostTitle : carMap.distanceText(card.guidance.to_next_m, card.imperial)
                    color: "white"
                    font.pixelSize: Theme.px(card.lost ? 40 : 60)
                    font.weight: Font.Bold
                    elide: Text.ElideRight
                }
                Text {
                    textFormat: Text.PlainText
                    Layout.fillWidth: true
                    visible: text !== ""
                    text: (card.lost && card.guidance.off_text) || card.road || card.maneuver.text || ""
                    color: "#dfe5eb"
                    font.pixelSize: Theme.px(34)
                    elide: Text.ElideRight
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            visible: lanes.lanes.length > 1 || card.laneWords !== "" || !!card.guidance.then
            spacing: Theme.px(16)
            LaneRow {
                id: lanes
                visible: lanes.lanes.length > 1
                lanes: card.maneuver.lanes || []
                available: column.width - (card.guidance.then ? Theme.px(150) : 0)
            }
            ManeuverArrow { visible: card.laneWords !== ""; maneuver: card.maneuver; size: 46 }
            Text {
                Layout.fillWidth: true
                visible: text !== ""
                textFormat: Text.PlainText
                text: card.laneWords
                color: "white"
                font.pixelSize: Theme.px(30)
                font.weight: Font.DemiBold
                elide: Text.ElideRight
            }
            Item { Layout.fillWidth: true; visible: card.laneWords === "" }
            Text {
                textFormat: Text.PlainText
                visible: !!card.guidance.then
                text: i18nc("@info before the arrow of the manoeuvre after the next", "then")
                color: "#b9c4cf"
                font.pixelSize: Theme.px(26)
            }
            ManeuverArrow {
                visible: !!card.guidance.then
                maneuver: card.guidance.then || ({})
                size: 46
            }
        }
    }
    TapHandler { gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: card.clicked() }
}
