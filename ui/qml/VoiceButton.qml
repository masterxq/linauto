// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick

// Starts the voice commands; not there without speech recognition.
Rectangle {
    id: button
    visible: carVoice.available
    implicitWidth: Theme.px(80)
    implicitHeight: Theme.px(80)
    radius: Theme.px(20)
    color: tap.pressed ? Theme.chip : Theme.surface
    CarIcon { anchors.centerIn: parent; source: "audio-input-microphone"; size: 40 }
    TapHandler {
        id: tap
        gesturePolicy: TapHandler.ReleaseWithinBounds
        onTapped: carVoice.press()
    }
}
