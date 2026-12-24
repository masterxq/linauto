// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

// Media: the library of the music application, which starts with it, and
// the player: beside it on a wide display, otherwise opened from the top
// bar. Players without a library show the player and the sources.
Item {
    id: page
    signal input(var target)
    signal notice(string title, string text)

    // Id of the shown entry of musicApps.list, or "".
    property string shown: ""
    readonly property bool wide: width > Theme.px(1500)
    readonly property bool library: shown !== "" && musicApps.has(shown)
    // The application has to be chosen first.
    readonly property bool asking: shown === "" && musicApps.libraries.length > 1
    // Narrow display: the player over the library.
    property bool playerOpen: false
    onWideChanged: playerOpen = false

    // For the top bar.
    readonly property bool showsPlayer: !asking && (!library || wide || playerOpen)
    readonly property bool canGoBack: playerOpen || (library && browser.stack.length > 1)
    readonly property string title: library && !playerOpen ? browser.title : i18nc("@title section", "Media")
    readonly property var headerActions: library && !playerOpen ? browser.headerActions : []
    function runHeaderAction(action) { browser.runHeaderAction(action) }
    function back() {
        if (playerOpen) {
            playerOpen = false;
            return true;
        }
        return library && browser.back();
    }

    function has(id) { return musicApps.list.some(e => e.id === id) }
    function openLibrary(id, paths) {
        playerOpen = false;
        shown = id;
        const old = browser.appId;
        if (old !== id || browser.stack.length === 0 || (paths || []).length > 0) {
            browser.open(id, paths || []);
            // Only one music application is kept running for the car.
            if (old !== "" && old !== id)
                carApps.release(old);
        }
        media.select(id);
    }
    // Chosen in the top bar or among the sources.
    function choose(id) {
        if (musicApps.has(id)) {
            openLibrary(id, []);
        } else if (has(id)) {
            shown = id;
            playerOpen = false;
            media.choose(id);
        }
    }
    function openPlayer() {
        if (library && !wide)
            playerOpen = true;
    }
    // What the section shows when it opens, or after an application or a
    // player went away.
    function settle() {
        if (!visible || !host.active)
            return;
        if (shown !== "" && !has(shown))
            shown = "";
        if (shown === "" && musicApps.standard !== "")
            openLibrary(musicApps.standard, []);
        else if (library && browser.stack.length === 0)
            openLibrary(shown, []);
    }
    onVisibleChanged: visible ? settle() : playerOpen = false
    Component.onCompleted: settle()
    Connections {
        target: musicApps
        function onChanged() { page.settle() }
    }
    Connections {
        target: carApps
        // The screens of all applications are gone.
        function onReset() {
            page.shown = "";
            Qt.callLater(page.settle);
        }
    }

    AppChooser {
        anchors.fill: parent
        visible: page.asking
        model: musicApps.libraries
        onChosen: id => {
            musicApps.choose(id);
            page.openLibrary(id, []);
        }
    }

    RowLayout {
        anchors.fill: parent
        visible: !page.asking
        spacing: Theme.px(24)

        CarAppPage {
            id: browser
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: page.library && !page.playerOpen
            onInput: target => page.input(target)
            onNotice: text => page.notice(carApps.name(appId), text)
        }

        MediaPlayer {
            Layout.preferredWidth: Theme.px(page.library && page.wide ? 520 : 640)
            Layout.fillWidth: page.playerOpen
            Layout.fillHeight: true
            visible: page.showsPlayer
            tracking: page.visible && page.showsPlayer && host.active
        }

        Card {
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: !page.library
            title: i18nc("@title", "Sources")
            icon: "view-media-track"
            padding: 20
            ListView {
                id: sources
                anchors.fill: parent
                clip: true
                model: musicApps.list
                delegate: ListRow {
                    required property var modelData
                    required property int index
                    readonly property bool current: modelData.id === media.player
                    width: ListView.view.width
                    separator: index > 0
                    selected: current
                    title: modelData.name
                    subtitle: current && media.playing ? i18nc("@info player state", "Playing") : ""
                    avatar.icon: "view-media-track"
                    avatar.colour: current ? Theme.accent : Theme.muted
                    onClicked: page.choose(modelData.id)
                }
                EmptyNote {
                    anchors.centerIn: parent
                    visible: sources.count === 0
                    icon: "view-media-track"
                    text: i18nc("@info", "Start music, a podcast or the radio on the phone; it appears here.")
                }
            }
        }
    }
}
