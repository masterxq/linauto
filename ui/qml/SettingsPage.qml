// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Settings: appearance, language, "do not disturb", privacy rules. In the
// car rules can only become stricter; looser ones are set on the phone.
Item {
    id: page

    readonly property var showOptions: [
        { value: 0, text: i18nc("@option privacy show", "Content") },
        { value: 1, text: i18nc("@option privacy show", "Sender only") },
        { value: 2, text: i18nc("@option privacy show", "Nothing") }
    ]
    readonly property var callOptions: [
        { value: 1, text: i18nc("@option privacy calls", "Show caller") },
        { value: 2, text: i18nc("@option privacy calls", "Nothing") }
    ]
    readonly property var speakOptions: [
        { value: 0, text: i18nc("@option read aloud", "Automatic") },
        { value: 1, text: i18nc("@option read aloud", "Ask") },
        { value: 2, text: i18nc("@option read aloud", "Never") }
    ]
    readonly property var defaultOption: [{ value: -1, text: i18nc("@option follow the default rule", "Default") }]
    property string notice: ""

    function lockedFor(app, axis, options) {
        const locked = [];
        for (const o of options)
            if (!settings.allowed(app, axis, o.value))
                locked.push(o.value);
        return locked;
    }

    Timer { id: noticeTimer; interval: 4000; onTriggered: page.notice = "" }
    function refuse() {
        notice = i18nc("@info", "Rules can only become stricter in the car; relax them in the settings of the phone.");
        noticeTimer.restart();
    }

    RowLayout {
        anchors.fill: parent
        spacing: Theme.px(24)

        Card {
            Layout.preferredWidth: Theme.px(470)
            Layout.fillHeight: true
            ColumnLayout {
                anchors.fill: parent
                spacing: Theme.px(14)
                Text { text: i18nc("@title", "Appearance"); color: Theme.muted; font.pixelSize: Theme.px(26); font.weight: Font.DemiBold }
                Segmented {
                    current: settings.theme
                    options: [
                        { value: 0, text: i18nc("@option theme", "Car") },
                        { value: 1, text: i18nc("@option theme", "Day") },
                        { value: 2, text: i18nc("@option theme", "Night") }
                    ]
                    onChosen: value => settings.theme = value
                }
                Text { Layout.topMargin: Theme.px(16); text: i18nc("@title", "Language"); color: Theme.muted; font.pixelSize: Theme.px(26); font.weight: Font.DemiBold }
                Segmented {
                    current: settings.language
                    options: [
                        { value: "", text: i18nc("@option language", "Phone") },
                        { value: "de", text: "Deutsch" },
                        { value: "en", text: "English" }
                    ]
                    onChosen: value => settings.language = value
                }
                Text { Layout.topMargin: Theme.px(16); text: i18nc("@title", "Do not disturb"); color: Theme.muted; font.pixelSize: Theme.px(26); font.weight: Font.DemiBold }
                Segmented {
                    current: session.doNotDisturb
                    options: [
                        { value: false, text: i18nc("@option do not disturb", "Off") },
                        { value: true, text: i18nc("@option do not disturb", "On") }
                    ]
                    onChosen: value => session.setDoNotDisturb(value)
                }
                Text {
                    Layout.fillWidth: true
                    text: i18nc("@info", "The same switch as on the phone: no messages, no calls, no contacts on the start screen, no notification sounds.")
                    color: Theme.muted
                    font.pixelSize: Theme.px(21)
                    wrapMode: Text.Wrap
                }
                Item { Layout.fillHeight: true }
            }
        }

        Card {
            Layout.fillWidth: true
            Layout.fillHeight: true
            title: i18nc("@title", "Privacy in the car")
            icon: "object-locked"
            ColumnLayout {
                anchors.fill: parent
                spacing: Theme.px(8)
                ListView {
                    id: rules
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    model: appList
                    header: ruleRow
                    delegate: Loader {
                        required property string appId
                        required property string name
                        required property string iconName
                        required property string kind
                        required property int ownShow
                        required property int ownSpeak
                        width: ListView.view.width
                        sourceComponent: ruleRow
                        onLoaded: {
                            item.app = appId;
                            item.title = name;
                            item.icon = iconName;
                            item.kind = kind;
                            item.showValue = Qt.binding(() => ownShow);
                            item.speakValue = Qt.binding(() => ownSpeak);
                        }
                    }
                }
                Text {
                    Layout.fillWidth: true
                    text: page.notice !== "" ? page.notice : i18nc("@info", "Show: what appears on the car display. Read aloud: for messages, once reading aloud is available. In the car rules can only become stricter.")
                    color: page.notice !== "" ? Theme.bad : Theme.muted
                    font.pixelSize: Theme.px(21)
                    wrapMode: Text.Wrap
                }
            }
        }
    }

    Component {
        id: ruleRow
        Item {
            id: rule
            // "" = the default rule
            property string app: ""
            property string title: i18nc("@label privacy", "Default for all applications")
            property string icon: ""
            property string kind: "default"
            property int showValue: { settings.revision; return settings.ownShow(""); }
            property int speakValue: { settings.revision; return settings.ownSpeak(""); }
            width: ListView.view ? ListView.view.width : 0
            implicitHeight: Math.max(Theme.px(104), grid.implicitHeight + Theme.px(16))
            Rectangle {
                visible: rule.kind !== "default"
                width: parent.width
                height: 1
                color: Theme.line
            }
            // Name and choices side by side, or below each other on narrow displays.
            GridLayout {
                id: grid
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                columns: rule.width > Theme.px(1100) ? 2 : 1
                columnSpacing: Theme.px(20)
                rowSpacing: Theme.px(8)
                RowLayout {
                    spacing: Theme.px(20)
                    Avatar {
                        visible: rule.kind !== "default"
                        size: 60
                        icon: rule.icon
                        colour: rule.kind === "phone" ? "#27ae60" : rule.kind === "sms" ? "#3498db" : "#7f8c8d"
                    }
                    Text {
                        Layout.preferredWidth: Theme.px(rule.kind === "default" ? 300 : 220)
                        Layout.fillWidth: grid.columns === 1
                        text: rule.title
                        color: Theme.text
                        font.pixelSize: Theme.px(27)
                        font.weight: Font.DemiBold
                        wrapMode: Text.Wrap
                        maximumLineCount: 2
                        elide: Text.ElideRight
                    }
                }
                Flow {
                    Layout.fillWidth: true
                    layoutDirection: grid.columns === 2 ? Qt.RightToLeft : Qt.LeftToRight
                    spacing: Theme.px(12)
                    Segmented {
                        visible: rule.kind !== "phone"
                        fontSize: 20
                        options: (rule.kind === "default" ? [] : page.defaultOption).concat(page.speakOptions)
                        current: rule.speakValue
                        locked: { settings.revision; return page.lockedFor(rule.app, "speak", options); }
                        onChosen: value => settings.setRule(rule.app, "speak", value)
                        onRefused: page.refuse()
                    }
                    Segmented {
                        fontSize: 20
                        options: (rule.kind === "default" ? [] : page.defaultOption).concat(rule.kind === "phone" ? page.callOptions : page.showOptions)
                        current: rule.kind === "phone" && rule.showValue === 0 ? 1 : rule.showValue
                        locked: { settings.revision; return page.lockedFor(rule.app, "show", options); }
                        onChosen: value => settings.setRule(rule.app, "show", value)
                        onRefused: page.refuse()
                    }
                }
            }
        }
    }
}
