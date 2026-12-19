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
