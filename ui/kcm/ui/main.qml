// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kcmutils as KCM

KCM.SimpleKCM {
    id: root

    readonly property var speakModel: [
        { value: 0, text: i18ndc("linauto", "@item:inlistbox read aloud", "Automatic") },
        { value: 1, text: i18ndc("linauto", "@item:inlistbox read aloud", "Ask") },
        { value: 2, text: i18ndc("linauto", "@item:inlistbox read aloud", "Never") }
    ]

    Kirigami.FormLayout {
        QQC2.ComboBox {
            Kirigami.FormData.label: i18ndc("linauto", "@label", "Colours in the car:")
            model: [i18ndc("linauto", "@item:inlistbox theme", "Follow the car"), i18ndc("linauto", "@item:inlistbox theme", "Day"), i18ndc("linauto", "@item:inlistbox theme", "Night")]
            currentIndex: kcm.settings.theme
            onActivated: index => kcm.settings.theme = index
        }
        QQC2.ComboBox {
            readonly property var codes: ["", "de", "en"]
            Kirigami.FormData.label: i18ndc("linauto", "@label", "Language in the car:")
            model: [i18ndc("linauto", "@item:inlistbox language", "Language of the phone"), "Deutsch", "English"]
            currentIndex: Math.max(0, codes.indexOf(kcm.settings.language))
            onActivated: index => kcm.settings.language = codes[index]
        }
        QQC2.ComboBox {
            Kirigami.FormData.label: i18ndc("linauto", "@label", "Read messages aloud:")
            textRole: "text"
            valueRole: "value"
            model: root.speakModel
            currentIndex: count > 0 ? indexOfValue(kcm.settings.readAloud) : -1
            onActivated: kcm.settings.setReadAloud(currentValue)
        }
        QQC2.CheckBox {
            Kirigami.FormData.label: i18ndc("linauto", "@label", "Voice in the car:")
            text: i18ndc("linauto", "@option:check", "Voice commands and dictation")
            checked: kcm.settings.voice
            onToggled: kcm.settings.voice = checked
        }
        QQC2.Button {
            text: i18ndc("linauto", "@action:button", "Practise voice commands …")
            icon.name: "audio-input-microphone"
            onClicked: kcm.openVoice()
        }
        QQC2.ComboBox {
            // With one messenger there is nothing to choose.
            visible: kcm.messengers.length > 1
            Kirigami.FormData.label: i18ndc("linauto", "@label", "Messages place in the car opens:")
            textRole: "name"
            valueRole: "id"
            model: kcm.messengers
            displayText: currentIndex < 0 ? i18ndc("linauto", "@item:inlistbox messenger", "Ask in the car") : currentText
            currentIndex: count > 0 ? indexOfValue(kcm.settings.messenger) : -1
            onActivated: kcm.settings.messenger = currentValue
        }
        QQC2.ComboBox {
            visible: kcm.musicApps.length > 1
            Kirigami.FormData.label: i18ndc("linauto", "@label", "Media in the car opens:")
            textRole: "name"
            valueRole: "id"
            model: kcm.musicApps
            displayText: currentIndex < 0 ? i18ndc("linauto", "@item:inlistbox music application", "Ask in the car") : currentText
            currentIndex: count > 0 ? indexOfValue(kcm.settings.musicApp) : -1
            onActivated: kcm.settings.musicApp = currentValue
        }
        QQC2.CheckBox {
            Kirigami.FormData.label: i18ndc("linauto", "@label", "When the car connects:")
            text: i18ndc("linauto", "@option:check", "Go on with what played last")
            checked: kcm.settings.resumeMusic
            onToggled: kcm.settings.resumeMusic = checked
        }
        Kirigami.Separator {
            Kirigami.FormData.isSection: true
            Kirigami.FormData.label: i18ndc("linauto", "@title:group", "Connection to the car")
        }
        QQC2.CheckBox {
            Kirigami.FormData.label: i18ndc("linauto", "@label", "Without a cable:")
            text: i18ndc("linauto", "@option:check", "Connect over the Wi-Fi of the car")
            checked: kcm.settings.wireless
            onToggled: kcm.settings.wireless = checked
        }
        QQC2.ComboBox {
            // Without the wireless way there is nothing to choose.
            enabled: kcm.settings.wireless
            Kirigami.FormData.label: i18ndc("linauto", "@label", "When a cable is plugged in:")
            model: [i18ndc("linauto", "@item:inlistbox cable", "Use the cable"), i18ndc("linauto", "@item:inlistbox cable", "Stay wireless, only charge")]
            currentIndex: kcm.settings.preferWireless ? 1 : 0
            onActivated: index => kcm.settings.preferWireless = index === 1
        }
        QQC2.CheckBox {
            enabled: kcm.settings.wireless
            Kirigami.FormData.label: i18ndc("linauto", "@label", "Switch on for the car:")
            text: i18ndc("linauto", "@option:check", "Wi-Fi, when the car connects without a cable")
            checked: kcm.settings.switchWifiOn
            onToggled: kcm.settings.switchWifiOn = checked
        }
        QQC2.CheckBox {
            text: i18ndc("linauto", "@option:check", "Bluetooth, when the car is connected by cable")
            checked: kcm.settings.switchBluetoothOn
            onToggled: kcm.settings.switchBluetoothOn = checked
        }
        QQC2.Label {
            Layout.fillWidth: true
            Layout.maximumWidth: Kirigami.Units.gridUnit * 20
            wrapMode: Text.Wrap
            text: i18ndc("linauto", "@info", "What was switched on for the car is switched off again when the connection ends. Phone calls in the car need Bluetooth.")
        }
        Repeater {
            // Cars a size was chosen for, in the car or here.
            model: kcm.settings.cars
            delegate: QQC2.SpinBox {
                required property var modelData
                Kirigami.FormData.label: i18ndc("linauto", "@label size of the user interface on a car, %1 is its name", "Size on %1:", modelData.name !== "" ? modelData.name : i18ndc("linauto", "@info a car without a name", "a car"))
                from: 60
                to: 160
                stepSize: 10
                value: modelData.size
                textFromValue: value => i18ndc("linauto", "@info size in percent", "%1 %", value)
                valueFromText: text => parseInt(text)
                onValueModified: kcm.settings.setDisplaySize(modelData.keys, modelData.name, value)
            }
        }
        QQC2.Label {
            Layout.fillWidth: true
            Layout.maximumWidth: Kirigami.Units.gridUnit * 20
            wrapMode: Text.Wrap
            text: i18ndc("linauto", "@info", "What the car display shows of notifications, messages and calls is set in the notification settings, for all applications and per application (\"In the car\"). Only what is shown is read aloud. In the car itself, settings can only become stricter.")
        }
    }
}
