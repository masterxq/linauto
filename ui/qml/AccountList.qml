// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick

// All accounts of a list, over the list.
Rectangle {
    id: sheet
    property var accounts: []
    property string current
    signal chosen(string id)
    signal closed()
    color: Theme.bg

    // Taps beside the accounts close it; nothing below is reached.
    TapHandler { gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: sheet.closed() }
    Card {
        anchors.fill: parent
        Flickable {
            anchors.fill: parent
            clip: true
            contentHeight: flow.height
            interactive: contentHeight > height
            Flow {
                id: flow
                width: parent.width
                // Room for the numbers on the corners.
                topPadding: Theme.px(8)
                spacing: Theme.px(24)
                Repeater {
                    model: sheet.accounts
                    delegate: AccountChip {
                        required property var modelData
                        account: modelData
                        large: true
                        maximumWidth: flow.width
                        on: modelData.id === sheet.current
                        onTapped: sheet.chosen(modelData.id)
                    }
                }
            }
        }
    }
}
