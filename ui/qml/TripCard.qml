// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import "Glyphs.js" as Glyphs

// What remains of the trip, and its end. Where there is more to it, a tap
// opens the card of the trip, whose lowest line this is then.
Rectangle {
    id: card
    // The action that ends the trip, if the application offers one.
    property var stop: null
    signal stopped()
    property bool openable: false
    property bool open: false
    signal clicked()
    // Wide enough for the button that closes it.
    readonly property real openWidth: row.implicitWidth + Theme.px(84 + 56 + 14)
    readonly property bool quiet: openable || open
    readonly property var guidance: carMap.guidance
    readonly property real seconds: guidance.remaining_s > 0 ? guidance.remaining_s : -1

    visible: carMap.guided && seconds > 0
    implicitWidth: row.implicitWidth + Theme.px(56)
    implicitHeight: Theme.px(116)
    radius: Theme.px(26)
    color: open ? "transparent" : Theme.surface

    // It can be opened.
    Rectangle {
        visible: card.openable && !card.open
        anchors.horizontalCenter: parent.horizontalCenter
        y: Theme.px(7)
        width: Theme.px(56)
        height: Theme.px(5)
        radius: height / 2
        color: Theme.muted
        opacity: 0.6
    }
    TapHandler {
        enabled: card.openable || card.open
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onTapped: card.clicked()
    }
    component Value: ColumnLayout {
        property string value
        property string label
        // A sign beside the label, which stays where it is.
        property bool old: false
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
            ArrowShape {
                objectName: "old"
                visible: parent.parent.old
                anchors.left: parent.right
                anchors.leftMargin: Theme.px(6)
                anchors.verticalCenter: parent.verticalCenter
                width: Theme.px(32)
                height: width
                glyph: Glyphs.unheard
                color: Theme.muted
            }
        }
    }
    RowLayout {
        id: row
        x: Theme.px(28)
        anchors.verticalCenter: parent.verticalCenter
        spacing: Theme.px(36)
        Value { value: card.seconds < 0 ? "–" : carMap.arrivalText(card.seconds); label: i18nc("@label time of arrival", "Arrival"); old: card.guidance.traffic_old === true }
        Value { value: card.seconds < 0 ? "–" : carMap.durationText(card.seconds); label: i18nc("@label remaining time", "Time") }
        Value { value: card.seconds < 0 ? "–" : carMap.distanceText(card.guidance.remaining_m, card.guidance.units === "imperial"); label: i18nc("@label remaining distance", "Distance") }
        Rectangle {
            visible: !!card.stop
            implicitWidth: Theme.px(84)
            implicitHeight: Theme.px(84)
            radius: width / 2
            color: card.quiet ? (stopTap.pressed ? Theme.chip : "transparent") : Qt.alpha(Theme.bad, stopTap.pressed ? 0.35 : 0.15)
            CarIcon { anchors.centerIn: parent; source: "window-close"; size: 38; color: card.quiet ? Theme.text : Theme.bad }
            TapHandler { id: stopTap; gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: card.stopped() }
        }
    }
    Rectangle {
        visible: card.open
        anchors.right: parent.right
        anchors.rightMargin: Theme.px(14)
        anchors.verticalCenter: parent.verticalCenter
        width: Theme.px(84)
        height: width
        radius: width / 2
        color: closeTap.pressed ? Theme.chip : "transparent"
        CarIcon { anchors.centerIn: parent; source: "go-down"; size: 38 }
        TapHandler { id: closeTap; gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: card.clicked() }
    }
}
