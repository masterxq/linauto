// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Shapes

// The speed of the car and what is allowed, as the guiding application says.
Rectangle {
    id: card
    readonly property var guidance: carMap.guidance
    readonly property bool imperial: guidance.units === "imperial"
    readonly property bool known: typeof guidance.speed === "number"
    readonly property var limit: guidance.limit || null
    readonly property var next: guidance.next_limit || null
    function shown(kmh) { return Math.round(imperial ? kmh / 1.609344 : kmh) }

    visible: carMap.guided && (known || limit !== null || next !== null)
    implicitWidth: row.implicitWidth + Theme.px(32)
    implicitHeight: Theme.px(116)
    radius: Theme.px(26)
    color: Theme.surface

    // As it stands at the road, by day and by night.
    component Sign: Rectangle {
        // km/h, null: the end of all limits
        property var kmh: null
        readonly property bool ends: kmh === null
        width: Theme.px(88)
        height: width
        radius: width / 2
        color: "white"
        border.width: Math.max(1, width * (ends ? 0.025 : 0.12))
        border.color: ends ? "#3c3c3c" : "#c1121c"
        Shape {
            anchors.fill: parent
            visible: parent.ends
            preferredRendererType: Shape.CurveRenderer
            ShapePath {
                strokeColor: "#3c3c3c"
                strokeWidth: 3.5
                fillColor: "transparent"
                PathSvg { path: "M9 73 L73 9 M13 80 L80 13 M17 83 L83 17 M20 87 L87 20 M27 91 L91 27" }
            }
            transform: Scale { xScale: card.signSize / 100; yScale: xScale }
        }
        Text {
            anchors.centerIn: parent
            visible: !parent.ends
            text: parent.ends ? "" : card.shown(parent.kmh)
            textFormat: Text.PlainText
            color: "black"
            font.pixelSize: parent.width * (text.length > 2 ? 0.36 : 0.46)
            font.weight: Font.Bold
        }
    }
    readonly property real signSize: Theme.px(88)

    Row {
        id: row
        anchors.centerIn: parent
        spacing: Theme.px(16)
        Column {
            visible: card.known
            anchors.verticalCenter: parent.verticalCenter
            width: Theme.px(96)
            Text {
                anchors.horizontalCenter: parent.horizontalCenter
                text: card.known ? card.shown(card.guidance.speed * 3.6) : ""
                textFormat: Text.PlainText
                color: card.guidance.too_fast === true ? Theme.bad : Theme.text
                font.pixelSize: Theme.px(46)
                font.weight: Font.Bold
            }
            Text {
                anchors.horizontalCenter: parent.horizontalCenter
                text: card.imperial ? i18nc("unit of speed", "mph") : i18nc("unit of speed", "km/h")
                textFormat: Text.PlainText
                color: Theme.muted
                font.pixelSize: Theme.px(22)
            }
        }
        Sign {
            visible: card.limit !== null
            anchors.verticalCenter: parent.verticalCenter
            kmh: card.limit ? card.limit.kmh ?? null : null
        }
        // The next lower one, in time to roll out.
        Column {
            visible: card.next !== null && card.next.kmh > 0
            anchors.verticalCenter: parent.verticalCenter
            spacing: Theme.px(2)
            Sign {
                anchors.horizontalCenter: parent.horizontalCenter
                width: Theme.px(58)
                kmh: card.next ? card.next.kmh : 0
            }
            Text {
                text: card.next ? carMap.distanceText(card.next.to_m, card.imperial) : ""
                textFormat: Text.PlainText
                color: Theme.muted
                font.pixelSize: Theme.px(22)
            }
        }
    }
}
