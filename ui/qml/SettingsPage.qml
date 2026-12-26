// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Settings: appearance, language, "do not disturb", reading aloud and what
// the car display shows (the notification settings of the phone). In the
// car settings can only become stricter; looser ones are set on the phone.
Item {
    id: page

    // Levels of the notification settings: 1 everything, 2 only the sender,
    // 3 only the application, 4 nothing.
    readonly property var globalOptions: [
        { value: 1, text: i18nc("@option car visibility", "Everything") },
        { value: 2, text: i18nc("@option car visibility", "Sender") },
        { value: 3, text: i18nc("@option car visibility", "App only") },
        { value: 4, text: i18nc("@option car visibility", "Nothing") }
    ]
    readonly property var appOptions: [
        { value: 1, text: i18nc("@option car visibility of an application", "As for all") },
        { value: 2, text: i18nc("@option car visibility", "Sender") },
        { value: 3, text: i18nc("@option car visibility", "App only") },
        { value: 4, text: i18nc("@option car visibility", "Nothing") }
    ]
    readonly property var speakOptions: [
        { value: 0, text: i18nc("@option read aloud", "Automatic") },
        { value: 1, text: i18nc("@option read aloud", "Ask") },
        { value: 2, text: i18nc("@option read aloud", "Never") }
    ]
    property string notice: ""
    // The technical details are shown.
    property bool details: false
    readonly property string title: details ? i18nc("@title", "Technical Details") : i18nc("@title section", "Settings")
    function back() {
        const was = details;
        details = false;
        return was;
    }
    onVisibleChanged: if (!visible) details = false

    function lockedFor(key, options) {
        const locked = [];
        for (const o of options)
            if (!privacy.allowed(key, o.value))
                locked.push(o.value);
        return locked;
    }
    function lockedSpeak() {
        const locked = [];
        for (const o of speakOptions)
            if (!settings.readAloudAllowed(o.value))
                locked.push(o.value);
        return locked;
    }

    Timer { id: noticeTimer; interval: 4000; onTriggered: page.notice = "" }
    function refuse() {
        notice = i18nc("@info", "Settings can only become stricter in the car; relax them in the settings of the phone.");
        noticeTimer.restart();
    }

    Loader {
        anchors.fill: parent
        active: page.details
        sourceComponent: DiagnosticsPage {}
    }

    RowLayout {
        anchors.fill: parent
        visible: !page.details
        spacing: Theme.px(24)

        Card {
            Layout.preferredWidth: Theme.px(470)
            Layout.fillHeight: true
            // Scrolls on low displays.
            Flickable {
                anchors.fill: parent
                clip: true
                contentHeight: general.implicitHeight
                interactive: contentHeight > height
                ColumnLayout {
                    id: general
                    width: parent.width
                    spacing: Theme.px(14)
                    Text { text: i18nc("@title", "Appearance"); color: Theme.muted; font.pixelSize: Theme.px(26); font.weight: Font.DemiBold }
                    Segmented {
                        current: settings.theme
                        options: [
                            { value: 0, text: i18nc("@option day or night colours", "Automatic") },
                            { value: 1, text: i18nc("@option theme", "Day") },
                            { value: 2, text: i18nc("@option theme", "Night") }
                        ]
                        onChosen: value => settings.theme = value
                    }
                    Text {
                        Layout.topMargin: Theme.px(16)
                        visible: sizeChoice.visible
                        text: i18nc("@title size of the user interface on this car", "Size on this display")
                        color: Theme.muted
                        font.pixelSize: Theme.px(26)
                        font.weight: Font.DemiBold
                    }
                    RowLayout {
                        id: sizeChoice
                        // Stored for the car: needs one that is recognised.
                        visible: session.carKeys.length > 0
                        spacing: Theme.px(14)
                        function step(by) { settings.setDisplaySize(session.carKeys, session.carName, win.displaySize + by) }
                        CarButton { text: "−"; size: 72; enabled: win.canShrink; onClicked: sizeChoice.step(-10) }
                        Text {
                            textFormat: Text.PlainText
                            Layout.preferredWidth: Theme.px(110)
                            horizontalAlignment: Text.AlignHCenter
                            text: i18nc("@info size in percent", "%1 %", win.displaySize)
                            color: Theme.text
                            font.pixelSize: Theme.px(26)
                        }
                        CarButton { text: "+"; size: 72; enabled: win.canGrow; onClicked: sizeChoice.step(10) }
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
                        textFormat: Text.PlainText
                        Layout.fillWidth: true
                        text: i18nc("@info", "The same switch as on the phone: no messages, no calls, no contacts on the start screen, no notification sounds.")
                        color: Theme.muted
                        font.pixelSize: Theme.px(21)
                        wrapMode: Text.Wrap
                    }
                    Text {
                        Layout.topMargin: Theme.px(16)
                        visible: carMap.app !== ""
                        text: i18nc("@title", "Zoom buttons on the map")
                        color: Theme.muted
                        font.pixelSize: Theme.px(26)
                        font.weight: Font.DemiBold
                    }
                    Segmented {
                        visible: carMap.app !== ""
                        current: settings.zoomButtons
                        options: [
                            { value: false, text: i18nc("@option zoom buttons", "Off") },
                            { value: true, text: i18nc("@option zoom buttons", "On") }
                        ]
                        onChosen: value => settings.zoomButtons = value
                    }
                    CarButton {
                        Layout.topMargin: Theme.px(16)
                        icon: "view-statistics"
                        text: i18nc("@action:button", "Technical Details")
                        onClicked: page.details = true
                    }
                }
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
                // All rows at once: a few dozen applications at most.
                Flickable {
                    id: rules
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    contentHeight: rulesColumn.height
                    boundsBehavior: Flickable.StopAtBounds
                    Column {
                        id: rulesColumn
                        width: rules.width
                        Loader {
                            width: rulesColumn.width
                            sourceComponent: ruleRow
                            onLoaded: {
                                item.title = i18nc("@label car visibility", "All applications");
                                item.kind = "all";
                                item.options = page.globalOptions;
                                item.value = Qt.binding(() => privacy.global);
                            }
                        }
                        Loader {
                            width: rulesColumn.width
                            sourceComponent: ruleRow
                            onLoaded: {
                                item.title = i18nc("@label", "Read messages aloud");
                                item.kind = "speak";
                                item.options = page.speakOptions;
                                item.value = Qt.binding(() => settings.readAloud);
                            }
                        }
                        Repeater {
                            model: appList
                            delegate: Loader {
                                required property string key
                                required property string name
                                required property string iconName
                                required property string kind
                                required property int own
                                width: rulesColumn.width
                                sourceComponent: ruleRow
                                onLoaded: {
                                    item.key = key;
                                    item.title = name;
                                    item.icon = iconName;
                                    item.kind = kind;
                                    item.options = page.appOptions;
                                    item.value = Qt.binding(() => own);
                                }
                            }
                        }
                    }
                }
                Text {
                    textFormat: Text.PlainText
                    Layout.fillWidth: true
                    text: page.notice !== "" ? page.notice : i18nc("@info", "What the car display shows of notifications, messages and calls; the same settings as in the notification settings of the phone. Only what is shown is read aloud. In the car settings can only become stricter.")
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
            // settings entry of the notification settings, "" = all applications
            property string key: ""
            property string title: ""
            property string icon: ""
            // all, speak, phone, sms, app
            property string kind: "app"
            property var options: []
            property int value: 1
            readonly property bool header: kind === "all" || kind === "speak"
            implicitHeight: Math.max(Theme.px(104), grid.implicitHeight + Theme.px(16))
            Rectangle {
                visible: rule.kind !== "all"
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
                        visible: !rule.header
                        size: 60
                        icon: rule.icon
                        colour: rule.kind === "phone" ? "#27ae60" : rule.kind === "sms" ? "#3498db" : "#7f8c8d"
                    }
                    Text {
                        textFormat: Text.PlainText
                        Layout.preferredWidth: Theme.px(rule.header ? 300 : 220)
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
                Segmented {
                    Layout.alignment: grid.columns === 2 ? Qt.AlignRight : Qt.AlignLeft
                    fontSize: 20
                    options: rule.options
                    current: rule.value
                    locked: {
                        privacy.revision;
                        settings.readAloud;
                        return rule.kind === "speak" ? page.lockedSpeak() : page.lockedFor(rule.key, rule.options);
                    }
                    onChosen: value => rule.kind === "speak" ? settings.setReadAloud(value) : privacy.set(rule.key, value)
                    onRefused: page.refuse()
                }
            }
        }
    }
}
