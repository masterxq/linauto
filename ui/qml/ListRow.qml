// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Row of a list: avatar or icon, title with the time beside it, a second
// line of text with a count, up to two trailing actions. A swipeable row
// is put aside by dragging it to either side.
Item {
    id: row
    property string title
    property string subtitle
    // Icon before the second line; alertIcon: in the colour of a failure.
    property string subtitleIcon
    property bool alertIcon: false
    property string meta
    property int count: 0
    property bool selected: false
    property bool alert: false
    property bool italic: false
    property bool separator: true
    property alias avatar: avatarItem
    property string badge
    // trailing actions: [{icon, action}]
    property var actions: []
    property bool swipeable: false
    property var sim: ({})
    signal clicked()
    /// Pressed longer; clicked is not sent then.
    signal held()
    signal action(string name)
    /// The row was dragged far enough to a side and let go.
    signal dismissed()

    implicitHeight: Math.max(Theme.px(104), content.implicitHeight + Theme.px(20))

    Rectangle {
        anchors.fill: parent
        radius: Theme.px(20)
        color: tap.pressed ? Theme.chip : row.selected ? Theme.surface2 : "transparent"
    }
    Rectangle {
        visible: row.separator
        anchors.top: parent.top
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.leftMargin: Theme.px(14)
        anchors.rightMargin: Theme.px(14)
        height: 1
        color: Theme.line
    }
    TapHandler {
        gesturePolicy: TapHandler.ReleaseWithinBounds
        id: tap
        onTapped: row.clicked()
        onLongPressed: row.held()
    }
    DragHandler {
        id: swipe
        enabled: row.swipeable
        target: null
        xAxis.enabled: true
        yAxis.enabled: false
        dragThreshold: Theme.px(12)
        // The distance the content follows the finger.
        readonly property real offset: active ? activeTranslation.x : 0
        // Speed of the finger when last seen (pixels a second, to the right
        // positive).
        property real speed: 0
        onCentroidChanged: if (active) speed = centroid.velocity.x
        onActiveChanged: {
            if (active) {
                speed = 0;
                return;
            }
            // Far enough, or a short quick flick in the same direction.
            const far = Math.abs(content.shift);
            if (far > Math.min(row.width * 0.25, Theme.px(180)) || (far > Theme.px(30) && speed * content.shift > 0 && Math.abs(speed) > Theme.px(500)))
                row.dismissed();
            content.shift = 0;
        }
        onOffsetChanged: if (active) content.shift = offset
    }
    // What a swipe does, shown behind the moving content.
    Row {
        visible: content.shift !== 0
        anchors.verticalCenter: parent.verticalCenter
        // On the side the content leaves.
        x: content.shift > 0 ? Theme.px(24) : parent.width - width - Theme.px(24)
        spacing: Theme.px(12)
        opacity: Math.min(1, Math.abs(content.shift) / Theme.px(90))
        CarIcon { source: "dialog-ok"; size: 36; color: Theme.good }
        Text {
            textFormat: Text.PlainText
            anchors.verticalCenter: parent.verticalCenter
            text: i18nc("@action swipe a notification away", "Hide")
            color: Theme.good
            font.pixelSize: Theme.px(26)
            font.weight: Font.DemiBold
        }
    }
    RowLayout {
        id: content
        property real shift: 0
        Behavior on shift { enabled: !swipe.active; NumberAnimation { duration: 120 } }
        x: Theme.px(14) + shift
        width: parent.width - Theme.px(28)
        height: parent.height
        opacity: 1 - Math.min(0.7, Math.abs(shift) / Math.max(1, row.width))
        spacing: Theme.px(22)
        Avatar { id: avatarItem }
        ColumnLayout {
            Layout.fillWidth: true
            spacing: Theme.px(4)
            RowLayout {
                Layout.fillWidth: true
                spacing: Theme.px(10)
                TextMetrics {
                    id: titleMetrics
                    font: titleText.font
                    text: row.title
                }
                Text {
                    id: titleText
                    Layout.fillWidth: true
                    Layout.maximumWidth: Math.ceil(titleMetrics.advanceWidth) + 2
                    Layout.minimumWidth: Math.min(Math.ceil(titleMetrics.advanceWidth) + 2, Theme.px(120))
                    text: row.title
                    textFormat: Text.PlainText
                    color: row.alert ? Theme.bad : Theme.text
                    font.pixelSize: Theme.px(29)
                    font.weight: Font.DemiBold
                    elide: Text.ElideRight
                }
                Rectangle {
                    visible: row.badge !== ""
                    radius: Theme.px(10)
                    color: Theme.chip
                    implicitWidth: Math.min(badgeText.implicitWidth, Theme.px(180)) + Theme.px(20)
                    implicitHeight: badgeText.implicitHeight + Theme.px(4)
                    Text {
                        textFormat: Text.PlainText
                        id: badgeText
                        anchors.centerIn: parent
                        width: Math.min(implicitWidth, Theme.px(180))
                        elide: Text.ElideRight
                        text: row.badge
                        color: Theme.muted
                        font.pixelSize: Theme.px(18)
                    }
                }
                Item { Layout.fillWidth: true }
                SimIcon { sim: row.sim }
                Text {
                    textFormat: Text.PlainText
                    visible: row.meta !== ""
                    text: row.meta
                    color: Theme.muted
                    font.pixelSize: Theme.px(20)
                }
            }
            // The second line has the whole width: the time stands beside
            // the title.
            RowLayout {
                Layout.fillWidth: true
                visible: row.subtitle !== "" || row.count > 0
                spacing: Theme.px(10)
                CarIcon {
                    visible: row.subtitleIcon !== ""
                    source: row.subtitleIcon
                    size: 30
                    color: row.alertIcon ? Theme.bad : Theme.text
                }
                Text {
                    Layout.fillWidth: true
                    text: row.subtitle
                    textFormat: Text.PlainText
                    color: Theme.muted
                    font.pixelSize: Theme.px(24)
                    font.italic: row.italic
                    elide: Text.ElideRight
                    maximumLineCount: 1
                }
                Rectangle {
                    visible: row.count > 0
                    radius: Theme.px(16)
                    color: Theme.accent
                    implicitHeight: Theme.px(32)
                    implicitWidth: Math.max(Theme.px(36), countText.implicitWidth + Theme.px(20))
                    Text {
                        textFormat: Text.PlainText
                        id: countText
                        anchors.centerIn: parent
                        text: row.count
                        color: Theme.accentText
                        font.pixelSize: Theme.px(20)
                        font.weight: Font.Bold
                    }
                }
            }
        }
        Repeater {
            model: row.actions
            delegate: Rectangle {
                required property var modelData
                implicitWidth: Theme.px(80)
                implicitHeight: Theme.px(80)
                radius: Theme.px(20)
                color: actionTap.pressed ? Theme.chip : Theme.surface2
                CarIcon {
                    anchors.centerIn: parent
                    source: modelData.icon
                    size: 36
                    color: Theme.text
                }
                TapHandler {
                    gesturePolicy: TapHandler.ReleaseWithinBounds
                    id: actionTap
                    onTapped: row.action(modelData.action)
                }
            }
        }
    }
}
