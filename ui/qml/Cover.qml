// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import org.kde.kirigami as Kirigami

// Cover picture of the playing media, or a placeholder.
Item {
    id: cover
    property url source
    property real size: 300
    implicitWidth: Theme.px(size)
    implicitHeight: Theme.px(size)

    Rectangle {
        anchors.fill: parent
        radius: Theme.px(26)
        visible: image.status !== Image.Ready
        gradient: Gradient {
            GradientStop { position: 0; color: Theme.night ? "#2c3e50" : "#3daee9" }
            GradientStop { position: 1; color: Theme.night ? "#1d242c" : "#2c3e50" }
        }
        CarIcon {
            anchors.centerIn: parent
            source: "view-media-track"
            size: cover.size * 0.4
            color: "white"
        }
    }
    Image {
        id: image
        visible: false
        source: cover.source
        sourceSize.width: cover.width
        sourceSize.height: cover.height
        fillMode: Image.PreserveAspectCrop
        asynchronous: true
    }
    Kirigami.ShadowedTexture {
        anchors.fill: parent
        visible: image.status === Image.Ready
        radius: Theme.px(26)
        source: image.status === Image.Ready ? image : null
    }
}
