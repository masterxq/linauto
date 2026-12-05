// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Row of a list: avatar or icon, two lines of text, time and count, up to
// two trailing actions.
Item {
    id: row
    property string title
    property string subtitle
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
    signal clicked()
    signal action(string name)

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
    }
    RowLayout {
        id: content
        anchors.fill: parent
        anchors.leftMargin: Theme.px(14)
        anchors.rightMargin: Theme.px(14)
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
                    implicitWidth: badgeText.implicitWidth + Theme.px(20)
                    implicitHeight: badgeText.implicitHeight + Theme.px(4)
                    Text {
                        textFormat: Text.PlainText
                        id: badgeText
                        anchors.centerIn: parent
                        text: row.badge
                        color: Theme.muted
                        font.pixelSize: Theme.px(18)
                    }
                }
                Item { Layout.fillWidth: row.badge !== "" }
            }
            Text {
                Layout.fillWidth: true
                visible: row.subtitle !== ""
                text: row.subtitle
                textFormat: Text.PlainText
                color: Theme.muted
                font.pixelSize: Theme.px(24)
                font.italic: row.italic
                elide: Text.ElideRight
                maximumLineCount: 1
            }
        }
        ColumnLayout {
            visible: row.meta !== "" || row.count > 0
            spacing: Theme.px(8)
            Text {
                textFormat: Text.PlainText
                Layout.alignment: Qt.AlignRight
                text: row.meta
                color: Theme.muted
                font.pixelSize: Theme.px(22)
            }
            Rectangle {
                Layout.alignment: Qt.AlignRight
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
