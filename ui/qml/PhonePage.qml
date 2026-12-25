// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Phone: recent calls, frequent contacts, contacts, keypad.
Item {
    id: page
    signal openConversation(string key)

    property string tab: "recent"
    property var contact: null
    property string digits: ""

    function back() {
        if (contact !== null) {
            contact = null;
            return true;
        }
        if (tab === "keypad" && digits !== "") {
            digits = "";
            return true;
        }
        return false;
    }

    // Leaving the car forgets the selection.
    Connections {
        target: host
        function onActiveChanged() {
            page.contact = null;
            page.digits = "";
            page.tab = "recent";
        }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: Theme.px(14)

        TabRow {
            current: page.tab
            onChosen: key => { page.tab = key; page.contact = null; }
            model: [
                { key: "recent", text: i18nc("@title tab", "Recents"), icon: "view-history" },
                { key: "frequent", text: i18nc("@title tab", "Frequent"), icon: "rating" },
                { key: "contacts", text: i18nc("@title tab", "Contacts"), icon: "im-user" },
                { key: "keypad", text: i18nc("@title tab", "Keypad"), icon: "input-dialpad" }
            ]
        }

        // Recent calls
        Card {
            visible: page.tab === "recent"
            Layout.fillWidth: true
            Layout.fillHeight: true
            padding: 14
            ListView {
                id: recentList
                anchors.fill: parent
                clip: true
                model: page.tab === "recent" ? host.recentCalls : []
                delegate: ListRow {
                    required property var modelData
                    required property int index
                    width: ListView.view.width
                    separator: index > 0
                    title: modelData.title
                    subtitle: modelData.kind
                    subtitleIcon: modelData.kindIcon
                    alertIcon: modelData.missed || modelData.unanswered
                    alert: modelData.missed
                    meta: modelData.time
                    avatar.photo: modelData.photo
                    avatar.initials: modelData.initials
                    avatar.colour: modelData.colour
                    actions: [{ icon: "mail-message", action: "sms" }]
                    sim: modelData.sim
                    // Back through the SIM of the call; held: the other one.
                    onClicked: host.dial(modelData.number, modelData.simId)
                    onHeld: host.dialOther(modelData.number, modelData.simId)
                    onAction: page.openConversation(host.conversationKey(modelData.number))
                }
                EmptyNote {
                    anchors.centerIn: parent
                    visible: recentList.count === 0
                    icon: "view-history"
                    text: i18nc("@info", "No recent calls")
                }
            }
        }

        // Frequent contacts
        Card {
            visible: page.tab === "frequent"
            Layout.fillWidth: true
            Layout.fillHeight: true
            GridView {
                id: frequentGrid
                anchors.fill: parent
                clip: true
                cellWidth: width / Math.max(1, Math.floor(width / Theme.px(250)))
                cellHeight: Theme.px(230)
                model: page.tab === "frequent" ? host.frequent : []
                delegate: Item {
                    id: tile
                    required property var modelData
                    width: GridView.view.cellWidth
                    height: GridView.view.cellHeight
                    Rectangle {
                        anchors.fill: parent
                        anchors.margins: Theme.px(8)
                        radius: Theme.px(22)
                        color: tileTap.pressed ? Theme.chip : Theme.surface2
                        ColumnLayout {
                            anchors.centerIn: parent
                            width: parent.width - Theme.px(16)
                            spacing: Theme.px(12)
                            Avatar {
                                Layout.alignment: Qt.AlignHCenter
                                size: 110
                                photo: tile.modelData.photo
                                initials: tile.modelData.initials
                                colour: tile.modelData.colour
                            }
                            Text {
                                textFormat: Text.PlainText
                                Layout.fillWidth: true
                                text: tile.modelData.title
                                color: Theme.text
                                font.pixelSize: Theme.px(24)
                                horizontalAlignment: Text.AlignHCenter
                                elide: Text.ElideRight
                            }
                        }
                        TapHandler { id: tileTap; gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: host.dial(tile.modelData.number); onLongPressed: host.dialOther(tile.modelData.number) }
                    }
                }
                EmptyNote {
                    anchors.centerIn: parent
                    visible: frequentGrid.count === 0
                    icon: "rating"
                    text: i18nc("@info", "Contacts you call often appear here")
                }
            }
        }

        // Contacts: list and the numbers of the chosen contact
        RowLayout {
            visible: page.tab === "contacts"
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: Theme.px(24)
            Card {
                Layout.preferredWidth: page.width > Theme.px(1300) ? Theme.px(820) : page.width * 0.55
                Layout.fillHeight: true
                padding: 14
                RowLayout {
                    anchors.fill: parent
                    spacing: Theme.px(6)
                    ListView {
                        id: contactList
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        clip: true
                        model: page.tab === "contacts" ? host.contacts : []
                        cacheBuffer: 0
                        delegate: ListRow {
                            required property var modelData
                            required property int index
                            width: ListView.view.width
                            separator: index > 0
                            selected: page.contact !== null && page.contact.id === modelData.id
                            title: modelData.title
                            subtitle: modelData.numbers.length === 1 ? (modelData.numbers[0].label || modelData.numbers[0].number)
                                                                     : i18ncp("@info", "%1 number", "%1 numbers", modelData.numbers.length)
                            avatar.photo: modelData.photo
                            avatar.initials: modelData.initials
                            avatar.colour: modelData.colour
                            onClicked: page.contact = modelData
                        }
                        EmptyNote {
                            anchors.centerIn: parent
                            visible: contactList.count === 0
                            icon: "im-user"
                            text: i18nc("@info", "No contacts")
                        }
                    }
                    // Letters to jump to
                    ColumnLayout {
                        Layout.fillHeight: true
                        Layout.fillWidth: false
                        Layout.preferredWidth: Theme.px(44)
                        spacing: 0
                        Repeater {
                            model: {
                                const letters = [];
                                for (const c of host.contacts)
                                    if (letters.indexOf(c.letter) < 0)
                                        letters.push(c.letter);
                                return letters.length > 1 ? letters : [];
                            }
                            delegate: Text {
                                textFormat: Text.PlainText
                                required property string modelData
                                Layout.preferredWidth: Theme.px(44)
                                Layout.fillHeight: true
                                text: modelData
                                color: Theme.muted
                                font.pixelSize: Theme.px(20)
                                horizontalAlignment: Text.AlignHCenter
                                verticalAlignment: Text.AlignVCenter
                                TapHandler {
                                    gesturePolicy: TapHandler.ReleaseWithinBounds
                                    onTapped: {
                                        const list = host.contacts;
                                        for (let i = 0; i < list.length; ++i)
                                            if (list[i].letter === modelData) {
                                                contactList.positionViewAtIndex(i, ListView.Beginning);
                                                break;
                                            }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Card {
                Layout.fillWidth: true
                Layout.fillHeight: true
                title: page.contact ? page.contact.title : ""
                ColumnLayout {
                    anchors.fill: parent
                    visible: page.contact !== null
                    spacing: Theme.px(16)
                    Repeater {
                        model: page.contact ? page.contact.numbers : []
                        delegate: RowLayout {
                            required property var modelData
                            Layout.fillWidth: true
                            spacing: Theme.px(16)
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 0
                                Text {
                                    textFormat: Text.PlainText
                                    Layout.fillWidth: true
                                    text: modelData.number
                                    color: Theme.text
                                    font.pixelSize: Theme.px(30)
                                    elide: Text.ElideRight
                                }
                                Text {
                                    textFormat: Text.PlainText
                                    visible: modelData.label !== ""
                                    text: modelData.label
                                    color: Theme.muted
                                    font.pixelSize: Theme.px(22)
                                }
                            }
                            CarButton { round: true; size: 88; icon: "mail-message"; onClicked: page.openConversation(host.conversationKey(modelData.number)) }
                            CarButton { round: true; size: 88; style: "good"; icon: "call-start"; sim: host.defaultSim; onClicked: host.dial(modelData.number); onHeld: host.dialOther(modelData.number) }
                        }
                    }
                    Item { Layout.fillHeight: true }
                }
                EmptyNote {
                    anchors.centerIn: parent
                    visible: page.contact === null
                    icon: "im-user"
                    text: i18nc("@info", "Choose a contact")
                }
            }
        }

        // Keypad
        Card {
            visible: page.tab === "keypad"
            Layout.fillWidth: true
            Layout.fillHeight: true
            RowLayout {
                anchors.centerIn: parent
                spacing: Theme.px(40)
                ColumnLayout {
                    spacing: Theme.px(12)
                    Text {
                        textFormat: Text.PlainText
                        Layout.fillWidth: true
                        Layout.preferredHeight: Theme.px(62)
                        text: page.digits
                        color: Theme.text
                        font.pixelSize: Theme.px(52)
                        font.letterSpacing: Theme.px(3)
                        horizontalAlignment: Text.AlignHCenter
                        elide: Text.ElideLeft
                    }
                    GridLayout {
                        columns: 3
                        rowSpacing: Theme.px(12)
                        columnSpacing: Theme.px(12)
                        Repeater {
                            model: [["1", ""], ["2", "ABC"], ["3", "DEF"], ["4", "GHI"], ["5", "JKL"], ["6", "MNO"],
                                    ["7", "PQRS"], ["8", "TUV"], ["9", "WXYZ"], ["*", ""], ["0", "+"], ["#", ""]]
                            delegate: Rectangle {
                                id: key
                                required property var modelData
                                implicitWidth: Theme.px(150)
                                implicitHeight: Math.min(Theme.px(84), (page.height - Theme.px(330)) / 4)
                                radius: Theme.px(24)
                                color: keyTap.pressed ? Theme.chip : Theme.surface2
                                ColumnLayout {
                                    anchors.centerIn: parent
                                    spacing: 0
                                    Text {
                                        textFormat: Text.PlainText
                                        Layout.alignment: Qt.AlignHCenter
                                        text: key.modelData[0]
                                        color: Theme.text
                                        font.pixelSize: Theme.px(40)
                                    }
                                    Text {
                                        textFormat: Text.PlainText
                                        Layout.alignment: Qt.AlignHCenter
                                        visible: key.modelData[1] !== ""
                                        text: key.modelData[1]
                                        color: Theme.muted
                                        font.pixelSize: Theme.px(15)
                                        font.letterSpacing: Theme.px(2)
                                    }
                                }
                                TapHandler {
                                    gesturePolicy: TapHandler.ReleaseWithinBounds
                                    id: keyTap
                                    onTapped: page.digits += key.modelData[0]
                                    onLongPressed: page.digits += key.modelData[0] === "0" ? "+" : key.modelData[0]
                                }
                            }
                        }
                    }
                }
                ColumnLayout {
                    spacing: Theme.px(20)
                    CarButton { round: true; style: "good"; icon: "call-start"; sim: host.defaultSim; enabled: page.digits !== ""; onClicked: host.dial(page.digits); onHeld: host.dialOther(page.digits) }
                    CarButton { round: true; icon: "edit-clear"; enabled: page.digits !== ""; onClicked: page.digits = page.digits.slice(0, -1) }
                }
            }
        }
    }
}
