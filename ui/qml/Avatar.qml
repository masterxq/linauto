// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import org.kde.kirigami as Kirigami

// Photo of a person, or initials on a colour of the name.
Item {
    id: avatar
    property string photo
    property string initials
    property color colour: "#7f8c8d"
    property string icon
    property real size: 76
    // Without initials (a number without a contact): a person icon.
    readonly property string shownIcon: icon !== "" ? icon : (initials === "" ? "im-user" : "")
    implicitWidth: Theme.px(size)
    implicitHeight: Theme.px(size)

    Rectangle {
        anchors.fill: parent
        radius: width / 2
        color: avatar.colour
        visible: image.status !== Image.Ready
        Text {
            textFormat: Text.PlainText
            anchors.centerIn: parent
            visible: avatar.shownIcon === ""
            text: avatar.initials
            color: "white"
            font.pixelSize: avatar.height * 0.4
            font.weight: Font.Bold
        }
        CarIcon {
            anchors.centerIn: parent
            visible: avatar.shownIcon !== ""
            source: avatar.shownIcon
            size: avatar.size * 0.5
            color: "white"
        }
    }
    Image {
        id: image
        visible: false
        source: avatar.photo
        sourceSize.width: avatar.width
        sourceSize.height: avatar.height
        asynchronous: true
    }
    Kirigami.ShadowedTexture {
        anchors.fill: parent
        visible: image.status === Image.Ready
        radius: width / 2
        source: image.status === Image.Ready ? image : null
    }
}
