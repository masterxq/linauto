// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import org.kde.kirigami as Kirigami

// Single-colour icon of the icon theme.
Kirigami.Icon {
    property real size: 44
    implicitWidth: Theme.px(size)
    implicitHeight: Theme.px(size)
    isMask: true
    color: Theme.text
}
