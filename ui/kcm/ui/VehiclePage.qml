// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kcmutils as KCM

// Who may read position and movement of the car. A switch counts at once.
KCM.ScrollViewKCM {
    id: page
    title: i18ndc("linauto", "@title:window", "Position of the car")

    readonly property var access: kcm.vehicle

    header: ColumnLayout {
        spacing: Kirigami.Units.smallSpacing
        QQC2.Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            text: i18ndc("linauto", "@info", "The car often knows better than the phone where it is. Navigation gets its position from there by itself.")
        }
        QQC2.SwitchDelegate {
            Layout.fillWidth: true
            text: i18ndc("linauto", "@option:check", "Allow for applications")
            checked: page.access.allowed
            onToggled: page.access.setAll(checked)
        }
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            visible: page.access.error !== ""
            type: Kirigami.MessageType.Error
            text: i18ndc("linauto", "@info %1 is a technical message", "The list is not available: %1", page.access.error)
        }
    }

    view: ListView {
        model: page.access.apps

        delegate: QQC2.SwitchDelegate {
            required property var modelData
            width: ListView.view.width
            enabled: page.access.allowed
            text: modelData.name
            icon.name: modelData.icon
            checked: modelData.allowed
            onToggled: page.access.set(modelData.app, checked)
        }

        Kirigami.PlaceholderMessage {
            anchors.centerIn: parent
            width: parent.width - Kirigami.Units.gridUnit * 4
            visible: parent.count === 0 && page.access.error === ""
            icon.name: "mark-location-symbolic"
            text: i18ndc("linauto", "@info", "No application has read the position of the car yet")
        }
    }
}
