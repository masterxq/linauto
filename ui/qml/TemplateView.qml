// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Layouts

// One screen of a template application: the template drawn by type, a
// loading indicator while the application is slow, errors with a retry.
Item {
    id: tv
    property var screen: null
    property bool shown: false
    // Inside tabs or beside a list.
    property bool embedded: false
    // In the panel beside the map, which has the colour of a card.
    property bool overMap: false
    // In the card of the trip, below its shortcuts: no loud buttons.
    property bool quiet: false
    // The search field is drawn by the container.
    property bool fieldOutside: false
    // The header actions are drawn by the container (top bar, tab row).
    property bool actionsOutside: false
    signal result(var screen, var result)
    signal action(var screen, var action, string row)
    signal pushPath(string path)

    readonly property var content: screen ? screen.content : ({})
    readonly property string type: screen ? screen.type : ""
    readonly property bool hasContent: type !== ""
    // Height the content needs, where the page around can follow it.
    readonly property real contentHeight: body.item && body.item.contentHeight ? body.item.contentHeight : 0

    Binding {
        target: tv.screen
        property: "shown"
        value: tv.shown
        when: tv.screen !== null
    }
    Connections {
        target: tv.screen
        function onResult(r) { tv.result(tv.screen, r) }
    }

    // True if something open on the screen was closed.
    function back() {
        return !!(body.item && body.item.back && body.item.back());
    }
    function tapRow(row) {
        if (!row.enabled)
            return;
        if (row.push)
            tv.pushPath(row.push);
        else if (row.action)
            screen.activate(row.action, row.id, row.trailing && (row.trailing.kind === "toggle" || row.trailing.kind === "radio") ? !row.trailing.value : undefined);
        else if (row.preview)
            tv.pushPath(row.preview);
    }

    Loader {
        id: body
        anchors.fill: parent
        active: tv.hasContent
        sourceComponent: {
            switch (tv.type) {
            case "list":
            case "search":
                return listComponent;
            case "pane":
                return paneComponent;
            case "tabs":
                return tabsComponent;
            case "map":
                return null;
            case "conversation":
                return conversationComponent;
            default:
                return messageComponent;
            }
        }
    }
    Component {
        id: listComponent
        TemplateList {
            view: tv
        }
    }
    Component {
        id: paneComponent
        TemplatePane {
            view: tv
        }
    }
    Component {
        id: messageComponent
        TemplateMessage {
            view: tv
        }
    }
    Component {
        id: tabsComponent
        TemplateTabs {
            view: tv
        }
    }
    Component {
        id: conversationComponent
        TemplateConversation {
            view: tv
        }
    }

    // Before the first answer: loading, or why there is nothing.
    ColumnLayout {
        anchors.centerIn: parent
        visible: !tv.hasContent && tv.screen !== null
        spacing: Theme.px(24)
        QQC2.BusyIndicator {
            Layout.alignment: Qt.AlignHCenter
            visible: tv.screen && tv.screen.loading && tv.screen.slow
            running: visible
            implicitWidth: Theme.px(96)
            implicitHeight: Theme.px(96)
        }
        EmptyNote {
            Layout.alignment: Qt.AlignHCenter
            visible: tv.screen && tv.screen.error !== ""
            icon: "dialog-warning"
            text: tv.screen ? tv.screen.error : ""
        }
        CarButton {
            Layout.alignment: Qt.AlignHCenter
            visible: tv.screen && tv.screen.error !== "" && !tv.screen.loading
            icon: "view-refresh"
            text: i18nc("@action:button", "Try again")
            onClicked: tv.screen.refresh()
        }
    }

    // Old content while the application is gone or does not answer.
    Rectangle {
        anchors.top: parent.top
        anchors.right: parent.right
        visible: tv.hasContent && tv.screen && (tv.screen.stale || (tv.screen.loading && tv.screen.slow))
        z: 5
        radius: height / 2
        color: Theme.chip
        implicitHeight: Theme.px(56)
        implicitWidth: staleRow.implicitWidth + Theme.px(32)
        RowLayout {
            id: staleRow
            anchors.centerIn: parent
            spacing: Theme.px(10)
            QQC2.BusyIndicator {
                visible: tv.screen && tv.screen.loading
                running: visible
                implicitWidth: Theme.px(36)
                implicitHeight: Theme.px(36)
            }
            CarIcon {
                visible: tv.screen && !tv.screen.loading
                source: "view-refresh"
                size: 30
                color: Theme.muted
            }
            Text {
                textFormat: Text.PlainText
                text: tv.screen && tv.screen.loading ? i18nc("@info", "Updating…") : i18nc("@info", "Not up to date")
                color: Theme.muted
                font.pixelSize: Theme.px(22)
            }
        }
        TapHandler {
            gesturePolicy: TapHandler.ReleaseWithinBounds
            onTapped: tv.screen.refresh()
        }
    }
}
