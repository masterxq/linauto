// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import org.kde.kirigami as Kirigami

// An image of a template application ({source, kind, aspect}) or an icon
// of the icon theme; avatars are round, other images rounded squares.
Item {
    id: img
    property var image: ({})
    property string icon
    property real size: 76
    property color colour: Theme.chip
    readonly property bool round: (image && image.kind === "avatar")
    readonly property bool hasImage: !!(image && image.source)
    implicitWidth: Theme.px(size) * (hasImage && image.kind !== "avatar" && image.aspect ? Math.min(image.aspect, 2) : 1)
    implicitHeight: Theme.px(size)
    visible: hasImage || icon !== ""

    Rectangle {
        anchors.fill: parent
        radius: img.round ? width / 2 : Theme.px(16)
        color: img.colour
        visible: picture.status !== Image.Ready
        CarIcon {
            anchors.centerIn: parent
            source: img.icon !== "" ? img.icon : (img.round ? "im-user" : "image-x-generic")
            size: img.size * 0.55
            color: Theme.text
        }
    }
    Image {
        id: picture
        visible: false
        source: img.hasImage ? "image://carapp/" + img.image.source : ""
        sourceSize.width: img.width
        sourceSize.height: img.height
        fillMode: Image.PreserveAspectCrop
        asynchronous: true
        cache: false
    }
    Kirigami.ShadowedTexture {
        anchors.fill: parent
        visible: picture.status === Image.Ready
        radius: img.round ? width / 2 : Theme.px(16)
        source: picture.status === Image.Ready ? picture : null
    }
}
