// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick

// Icon of a SIM ({icon, name}); not there with only one SIM in the phone.
CarIcon {
    property var sim: ({})
    // Not visible itself: that is false in a hidden parent, too.
    readonly property bool known: !!(sim && sim.icon)
    visible: known
    source: sim && sim.icon || ""
    size: 30
    color: Theme.text
}
