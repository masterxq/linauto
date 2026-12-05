// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Template "tabs": two to four tabs, each a screen of the application. The
// screens of visited tabs stay open while the tabs are shown.
ColumnLayout {
    id: tabs
    property var view
    readonly property var c: view.content
    property int current: c.current || 0
    property var screens: ({})
    readonly property var tabList: c.tabs || []
    readonly property string currentPath: tabList.length > current ? tabList[current].path : ""
    property var currentScreen: null
    function ensure() {
        if (currentPath === "") {
            currentScreen = null;
            return;
        }
        if (!screens[currentPath])
            screens[currentPath] = carApps.open(view.screen.appId, currentPath);
        currentScreen = screens[currentPath];
    }
    onCurrentPathChanged: ensure()
    Component.onCompleted: ensure()
    spacing: Theme.px(16)

    Component.onDestruction: {
        for (const p in screens)
            carApps.close(screens[p]);
    }
    Connections {
        target: carApps
        function onReset() { tabs.screens = {}; }
    }

    RowLayout {
        Layout.fillWidth: true
        spacing: Theme.px(14)
        TabRow {
            model: tabs.tabList.map((t, i) => ({ key: String(i), text: t.title, icon: t.icon }))
            current: String(tabs.current)
            onChosen: key => tabs.current = Number(key)
        }
        Item { Layout.fillWidth: true }
        // Header actions of the screen of the tab.
        Repeater {
            model: tabs.currentScreen && tabs.currentScreen.type !== "tabs" ? (tabs.currentScreen.content.actions || []) : []
            delegate: CarButton {
                required property var modelData
                icon: modelData.icon
                text: modelData.title
                style: modelData.style === "primary" ? "primary" : modelData.style === "destructive" ? "bad" : "normal"
                enabled: modelData.enabled
                onClicked: tabs.view.action(tabs.currentScreen, modelData, "")
            }
        }
    }
    // Loaded by URL: a template view contains tabs.
    Loader {
        id: child
        Layout.fillWidth: true
        Layout.fillHeight: true
        source: "TemplateView.qml"
        onLoaded: {
            item.embedded = true;
            item.actionsOutside = true;
            item.result.connect((s, r) => tabs.view.result(s, r));
            item.action.connect((s, a, row) => tabs.view.action(s, a, row));
            item.pushPath.connect(path => tabs.view.pushPath(path));
        }
        Binding { target: child.item; property: "screen"; value: tabs.currentScreen; when: child.item !== null }
        Binding { target: child.item; property: "shown"; value: tabs.view.shown; when: child.item !== null }
    }
}
