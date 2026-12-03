// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick

QtObject {
    id: root
    readonly property CarColors colors: CarColors { night: session.nightMode }
    readonly property Home home: Home { colors: root.colors }
    readonly property Rail rail: Rail { colors: root.colors }
}
