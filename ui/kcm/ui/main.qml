// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.kde.kcmutils as KCM

KCM.ScrollViewKCM {
    id: root

    readonly property var showModel: [
        { value: 0, text: i18ndc("linauto", "@item:inlistbox privacy show", "Content") },
        { value: 1, text: i18ndc("linauto", "@item:inlistbox privacy show", "Sender only") },
        { value: 2, text: i18ndc("linauto", "@item:inlistbox privacy show", "Nothing") }
    ]
    readonly property var callModel: [
        { value: 1, text: i18ndc("linauto", "@item:inlistbox privacy calls", "Show caller") },
        { value: 2, text: i18ndc("linauto", "@item:inlistbox privacy calls", "Nothing") }
    ]
    readonly property var speakModel: [
        { value: 0, text: i18ndc("linauto", "@item:inlistbox read aloud", "Automatic") },
        { value: 1, text: i18ndc("linauto", "@item:inlistbox read aloud", "Ask") },
        { value: 2, text: i18ndc("linauto", "@item:inlistbox read aloud", "Never") }
    ]
    readonly property var defaultEntry: [{ value: -1, text: i18ndc("linauto", "@item:inlistbox follow the default rule", "Default") }]

    function indexOf(model, value) {
        for (let i = 0; i < model.length; ++i)
            if (model[i].value === value)
                return i;
        return 0;
    }

    header: Kirigami.FormLayout {
        QQC2.Switch {
            Kirigami.FormData.label: i18ndc("linauto", "@label", "Do not disturb:")
            checked: kcm.session.doNotDisturb
            onToggled: kcm.session.setDoNotDisturb(checked)
        }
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
        Kirigami.Separator {
            Kirigami.FormData.isSection: true
            Kirigami.FormData.label: i18ndc("linauto", "@title:group", "Privacy in the car")
        }
        QQC2.ComboBox {
            Kirigami.FormData.label: i18ndc("linauto", "@label", "Show by default:")
            textRole: "text"
            model: root.showModel
            currentIndex: { kcm.settings.revision; return root.indexOf(root.showModel, kcm.settings.ownShow("")); }
            onActivated: index => kcm.settings.setRule("", "show", root.showModel[index].value)
        }
        QQC2.ComboBox {
            Kirigami.FormData.label: i18ndc("linauto", "@label", "Read aloud by default:")
            textRole: "text"
            model: root.speakModel
            currentIndex: { kcm.settings.revision; return root.indexOf(root.speakModel, kcm.settings.ownSpeak("")); }
            onActivated: index => kcm.settings.setRule("", "speak", root.speakModel[index].value)
        }
    }

    view: ListView {
        model: kcm.apps
        delegate: QQC2.ItemDelegate {
            id: item
            required property string appId
            required property string name
            required property string iconName
            required property string kind
            required property int ownShow
            required property int ownSpeak
            width: ListView.view.width
            hoverEnabled: false
            down: false
            contentItem: GridLayout {
                columns: root.width > Kirigami.Units.gridUnit * 30 ? 4 : 2
                columnSpacing: Kirigami.Units.largeSpacing
                Kirigami.Icon {
                    source: item.iconName
                    Layout.preferredWidth: Kirigami.Units.iconSizes.medium
                    Layout.preferredHeight: Kirigami.Units.iconSizes.medium
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    text: item.name
                    elide: Text.ElideRight
                }
                QQC2.ComboBox {
                    readonly property var entries: root.defaultEntry.concat(item.kind === "phone" ? root.callModel : root.showModel)
                    Layout.columnSpan: parent.columns === 2 ? 2 : 1
                    Layout.fillWidth: parent.columns === 2
                    textRole: "text"
                    model: entries
                    currentIndex: root.indexOf(entries, item.kind === "phone" && item.ownShow === 0 ? 1 : item.ownShow)
                    onActivated: index => kcm.settings.setRule(item.appId, "show", entries[index].value)
                }
                QQC2.ComboBox {
                    readonly property var entries: root.defaultEntry.concat(root.speakModel)
                    visible: item.kind !== "phone"
                    Layout.columnSpan: parent.columns === 2 ? 2 : 1
                    Layout.fillWidth: parent.columns === 2
                    textRole: "text"
                    model: entries
                    currentIndex: root.indexOf(entries, item.ownSpeak)
                    onActivated: index => kcm.settings.setRule(item.appId, "speak", entries[index].value)
                }
            }
        }
    }

    footer: QQC2.Label {
        padding: Kirigami.Units.largeSpacing
        wrapMode: Text.Wrap
        text: i18ndc("linauto", "@info", "Show: what an application may bring onto the car display. Read aloud: for messages, once reading aloud is available. In the car itself, rules can only become stricter.")
    }
}
