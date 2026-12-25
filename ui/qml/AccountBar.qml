// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick

// The accounts of a list, side by side while they fit; otherwise a button
// with the shown one, which opens all of them as a list (opened()).
Item {
    id: bar
    // [{id, title, icon, count}]
    property var accounts: []
    property string current
    readonly property bool fits: chips.implicitWidth <= width
    readonly property var shown: accounts.find(a => a.id === current) || accounts[0] || ({})
    signal chosen(string id)
    signal opened()
    implicitHeight: Theme.px(72)

    Row {
        id: chips
        visible: bar.fits
        spacing: Theme.px(16)
        Repeater {
            model: bar.accounts
            delegate: AccountChip {
                required property var modelData
                account: modelData
                on: modelData.id === bar.shown.id
                // The sum of all: the accounts beside it say where.
                counted: modelData.id !== ""
                onTapped: bar.chosen(modelData.id)
            }
        }
    }
    AccountChip {
        visible: !bar.fits
        maximumWidth: bar.width
        account: bar.shown
        on: true
        opens: true
        onTapped: bar.opened()
    }
}
