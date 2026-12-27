// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window

// The car user interface: one surface over the whole picture sent to the
// car; the visible area lies inside the picture margins.
Window {
    id: win
    visible: false
    // The map lies below: the background is drawn by `ground`.
    color: "transparent"
    title: "linauto"

    // Picture margins (layer surface) or none (window).
    readonly property var margins: layerShell ? car.pictureMargins : ({ left: 0, top: 0, right: 0, bottom: 0 })
    property string section: "home"
    property string returnSection: "home"
    readonly property var pages: ({ home: homePage, phone: phonePage, messages: messagesPage, messengers: chooserPage, notifications: notificationsPage,
                                    media: mediaPage, map: mapPage, apps: appsPage, settings: settingsPage, app: appPage })
    // The messenger shown: "sms", the id of an application of the category
    // "messaging", or "".
    readonly property string shownMessenger: section === "messages" ? "sms"
                                             : section === "app" && appPage.item && messengers.has(appPage.item.appId) ? appPage.item.appId : ""

    // The music application or player shown by the media section, or "".
    readonly property string shownMusic: section === "media" && mediaPage.item ? mediaPage.item.shown : ""

    // Size of the user interface: by the density the car states, so that
    // it has the same physical size on every display and a larger display
    // shows more; times the size chosen for this car (settings). Without
    // a density the display counts as 720 design pixels high. The limits
    // keep the pages usable: 600 to 1200 design pixels of height.
    readonly property int displaySize: settings.cars, settings.displaySize(session.carKeys)
    readonly property real smallest: screen.height / 1200
    readonly property real largest: screen.height / 600
    readonly property real designScale: {
        const fit = screen.height / 720;
        const stated = session.density > 0 ? session.density / 240 / Screen.devicePixelRatio : fit;
        const wanted = Math.min(largest, Math.max(screen.height / 1080, stated)) * displaySize / 100;
        return Math.max(0.3, Math.min(largest, Math.max(smallest, wanted)));
    }
    // Whether a step of the size still changes something on this display.
    readonly property bool canGrow: displaySize < 160 && designScale < largest * 0.999
    readonly property bool canShrink: displaySize > 60 && designScale > smallest * 1.001
    Binding { target: Theme; property: "u"; value: win.designScale }
    Binding { target: Theme; property: "night"; value: settings.theme === 2 || (settings.theme === 0 && session.nightMode) }

    // The page that shows the map.
    readonly property var mapHolder: car.activeApp !== "" ? null : section === "map" ? mapPage.item : section === "home" ? homePage.item : null
    Binding { target: mapSurface; property: "hole"; value: win.mapHolder && carMap.app !== "" ? win.mapHolder.hole : null }
    Binding { target: mapSurface; property: "free"; value: win.mapHolder && carMap.app !== "" ? win.mapHolder.free : null }
    // Under a sheet every touch belongs to the sheet.
    Binding { target: mapSurface; property: "small"; value: win.section !== "map" || voice.mode !== "" || replySheet.opened }

    function show(name, from) {
        // The messages place: not a section of its own.
        if (name === "messenger")
            return openMessages();
        if (name === "settings")
            returnSection = from || section;
        section = name;
        if (name === "notifications")
            host.notificationsSeen();
    }

    // A page asked for by a key of the car: also in front of an application
    // or an open reply.
    function showPage(name) {
        replySheet.close();
        if (car.activeApp !== "")
            car.showHome();
        show(name);
    }

    // The messages place: the standard messenger, or the question which
    // one it is.
    function openMessages() {
        if (messengers.standard !== "")
            openMessenger(messengers.standard);
        else if (messengers.list.length > 0)
            show("messengers");
    }
    function openMessenger(id) {
        const m = messengers.entry(id);
        if (m.kind === "sms") {
            if (car.activeApp !== "")
                car.showHome();
            show("messages");
        } else if (m.kind === "template") {
            if (car.activeApp !== "")
                car.showHome();
            openApp(id, []);
        } else if (m.kind === "projection") {
            apps.launchApp(id);
        }
    }

    // A template application: its root and the given paths above it.
    function openApp(appId, paths) {
        // Not offered (any more), e.g. a messenger under "do not disturb".
        if (!carApps.has(appId))
            return;
        replySheet.close();
        // So has the navigation.
        if (appId === carMap.app) {
            show("map");
            if (paths && paths.length > 0)
                mapPage.item.show(paths[paths.length - 1]);
            return;
        }
        // A music application has its place.
        if (musicApps.has(appId)) {
            show("media");
            mediaPage.item.openLibrary(appId, paths || []);
            return;
        }
        appPage.active = true;
        appPage.item.open(appId, paths || []);
        show("app");
    }

    // The visible area for the applications (Hello, context).
    function updateDisplay() {
        carApps.setDisplay(screen.width, screen.height, Screen.pixelDensity * 25.4, screen.width / Theme.u > 1500);
    }

    // The voice commands; an application that covered the display comes
    // back when nothing else was opened.
    property string coveredApp: ""
    function talk() {
        const app = car.activeApp;
        carVoice.press();
        if (app !== "" && voice.mode !== "") {
            coveredApp = app;
            car.showHome();
        }
    }

    // Back: the topmost state first (sheet, then page states), then the page.
    function back() {
        if (voice.mode !== "") {
            voice.close();
            return true;
        }
        if (replySheet.opened)
            return replySheet.back();
        const page = pages[section].item;
        if (page && page.back && page.back())
            return true;
        if (section === "settings") {
            section = returnSection;
            return true;
        }
        if (section === "app") {
            appPage.item.closeAll();
            section = "apps";
            return true;
        }
        if (section !== "home") {
            section = "home";
            return true;
        }
        return false;
    }

    function openConversation(key) {
        // The SMS application shows its conversations itself.
        if (host.smsApp !== "") {
            carApps.resolveConversation(host.smsApp, key);
            return;
        }
        show("messages");
        messagesPage.active = true;
        messagesPage.item.openConversation(key);
    }

    function openNotification(id) {
        for (const n of host.notifications)
            if (n.id === id && n.conversation && carApps.has(n.app)) {
                carApps.resolveConversation(n.app, n.conversation);
                pendingNotification = id;
                return;
            }
        showNotification(id);
    }
    function showNotification(id) {
        show("notifications");
        notificationsPage.active = true;
        notificationsPage.item.openNotification(id);
    }
    // Notification waiting for its conversation screen in the application.
    property var pendingNotification: null

    function reply(target) {
        replySheet.target = target;
        replySheet.open();
    }

    Connections {
        target: car
        function onHomeRequested() {
            replySheet.close();
            win.show("home");
        }
        function onKey(code) {
            // Android key codes: 5 call, 6 end call; car keys 65537 media,
            // 65538 navigation, 65540 phone; 84 and 231 voice commands.
            if (code === 5 || code === 65540) {
                if (host.call.ringing)
                    host.accept();
                else
                    win.showPage("phone");
            } else if (code === 6) {
                host.hangUp();
            } else if (code === 84 || code === 231) {
                win.talk();
            } else if (code === 65537) {
                win.showPage("media");
            } else if (code === 65538) {
                win.showPage(carMap.app !== "" ? "map" : "apps");
            }
        }
    }
    Connections {
        target: media
        // "Play" of the car without anything to play.
        function onShowRequested() {
            if (car.activeApp !== "")
                car.showHome();
            win.show("media");
        }
        function onStartFailed(appId, name) {
            toast.show({ kind: "info", title: name, text: i18nc("@info", "Could not be started."), icon: "dialog-information" });
        }
    }
    Connections {
        target: carVoice
        function onNotice(title, text) {
            toast.show({ kind: "info", title: title, text: text, icon: "audio-input-microphone" });
        }
        function onOpenRequested(appId, paths) {
            win.coveredApp = "";
            win.openApp(appId, paths);
        }
    }
    Connections {
        target: voice
        function onDone(what) {
            // The banner of the call stands in this user interface.
            if (what === "call")
                win.coveredApp = "";
        }
        function onClosed() {
            const app = win.coveredApp;
            win.coveredApp = "";
            if (app !== "" && !host.call.ringing && car.activeApp === "")
                car.activate(app);
        }
    }
    Connections {
        target: hostInterface
        function onShowSectionRequested(name) {
            // Not a section, but useful to start from a script as well.
            if (name === "voice")
                win.talk();
            else
                win.show(name);
        }
    }
    Connections {
        target: carApps
        function onConversationResolved(appId, path) {
            // Shown in its application: the notification is done with.
            if (win.pendingNotification !== null)
                host.dismissNotification(win.pendingNotification);
            win.pendingNotification = null;
            win.openApp(appId, [path]);
        }
        function onConversationFailed(appId, conversationId) {
            if (win.pendingNotification !== null)
                win.showNotification(win.pendingNotification);
            win.pendingNotification = null;
        }
        function onOpenRequested(appId, path) { win.openApp(appId, [path]) }
        function onOpenAsked(appId, path, appName) {
            toast.show({ kind: "open", app: appId, path: path, title: appName, icon: "window-new",
                         text: i18nc("@info", "Wants to show something. Tap to open.") });
        }
        function onReset() {
            if (win.section === "app")
                win.section = "home";
        }
    }
    Binding {
        target: carApps
        property: "frontApp"
        value: win.section === "map" ? carMap.app : win.section === "app" && appPage.item ? appPage.item.appId : musicApps.has(win.shownMusic) ? win.shownMusic : ""
    }
    // No messenger is offered any more ("do not disturb").
    Connections {
        target: messengers
        function onChanged() {
            if (messengers.list.length === 0 && (win.section === "messages" || win.section === "messengers" || win.section === "notifications")) {
                replySheet.close();
                win.section = "home";
            }
        }
    }
    // Leaving the car: start afresh next time.
    Connections {
        target: host
        function onActiveChanged() {
            if (!host.active) {
                replySheet.close();
                win.section = "home";
            }
        }
        function onBanner(banner) { toast.show(banner) }
        // A ringing call takes the screen from a projected application.
        function onCallChanged() {
            if (host.call.ringing && car.activeApp !== "")
                car.showHome();
        }
    }

    MapHole {
        id: ground
        anchors.fill: parent
        color: Theme.bg
        hole: carMap.ready ? mapSurface.hole : null
        radius: win.section === "map" ? 0 : Theme.px(28)
    }

    Item {
        id: screen
        x: win.margins.left
        y: win.margins.top
        width: win.width - win.margins.left - win.margins.right
        height: win.height - win.margins.top - win.margins.bottom
        focus: true
        onWidthChanged: win.updateDisplay()
        onHeightChanged: win.updateDisplay()
        Keys.onEscapePressed: win.back()
        Keys.onBackPressed: win.back()
        Shortcut {
            sequences: ["Alt+Left"]
            onActivated: win.back()
        }

        Rail {
            id: rail
            anchors.left: parent.left
            anchors.top: parent.top
            anchors.bottom: parent.bottom
            current: win.section
            messengerShown: win.shownMessenger !== "" || win.section === "messengers"
            onChosen: name => win.show(name)
        }

        Item {
            id: main
            anchors.left: rail.right
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.bottom: parent.bottom

            // The next manoeuvre, unless the page shows it on the map.
            TurnBar {
                id: turnBar
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.top: parent.top
                anchors.leftMargin: Theme.px(32)
                anchors.rightMargin: Theme.px(28)
                anchors.topMargin: Theme.px(16)
                visible: carMap.guided && !!carMap.guidance.maneuver && win.section !== "map" && !(win.section === "home" && carMap.app !== "")
                onClicked: win.show(carMap.app !== "" ? "map" : "home")
            }

            TopBar {
                id: topBar
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.top: turnBar.visible ? turnBar.bottom : parent.top
                visible: win.section !== "map" && !(win.section === "home" && carMap.app !== "")
                section: win.section
                page: win.pages[win.section].item
                tabs: win.section === "media" ? musicApps.list : messengers.list
                currentTab: win.section === "media" ? win.shownMusic : win.shownMessenger
                onTabChosen: id => {
                    if (win.section === "media") {
                        mediaPage.item.choose(id);
                    } else {
                        // The messages place opens the one chosen last.
                        messengers.choose(id);
                        win.openMessenger(id);
                    }
                }
                onBack: win.back()
                onOpenMedia: {
                    win.show("media");
                    mediaPage.item.openPlayer();
                }
            }

            Item {
                id: pagesArea
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.top: topBar.visible ? topBar.bottom : parent.top
                anchors.topMargin: topBar.visible ? 0 : Theme.px(24)
                anchors.bottom: parent.bottom
                anchors.leftMargin: Theme.px(32)
                anchors.rightMargin: Theme.px(28)
                anchors.bottomMargin: Theme.px(24)

                // Pages load when first shown and stay loaded.
                Loader {
                    id: homePage
                    anchors.fill: parent
                    visible: win.section === "home"
                    active: true
                    sourceComponent: HomePage {
                        onShowSection: name => win.show(name)
                        onOpenConversation: key => win.openConversation(key)
                        onOpenNotification: id => win.openNotification(id)
                        onSearchPlace: {
                            win.show("map");
                            mapPage.item.search();
                        }
                    }
                }
                Loader {
                    id: phonePage
                    anchors.fill: parent
                    visible: win.section === "phone"
                    active: visible || item !== null
                    sourceComponent: PhonePage {
                        onOpenConversation: key => win.openConversation(key)
                    }
                }
                Loader {
                    id: messagesPage
                    anchors.fill: parent
                    visible: win.section === "messages"
                    active: visible || item !== null
                    sourceComponent: MessagesPage {
                        onReply: target => win.reply(target)
                    }
                }
                Loader {
                    id: chooserPage
                    anchors.fill: parent
                    visible: win.section === "messengers"
                    active: visible
                    sourceComponent: AppChooser {
                        title: i18nc("@title section", "Messages")
                        note: i18nc("@info", "This place opens the application you chose last.")
                        model: messengers.list
                        onChosen: id => {
                            messengers.choose(id);
                            win.openMessenger(id);
                        }
                    }
                }
                Loader {
                    id: notificationsPage
                    anchors.fill: parent
                    visible: win.section === "notifications"
                    active: visible || item !== null
                    sourceComponent: NotificationsPage {
                        onReply: target => win.reply(target)
                        onOpenInApp: (app, conversation, id) => {
                            win.pendingNotification = id;
                            carApps.resolveConversation(app, conversation);
                        }
                    }
                }
                Loader {
                    id: mediaPage
                    anchors.fill: parent
                    visible: win.section === "media"
                    active: visible || item !== null
                    sourceComponent: MediaPage {
                        onInput: target => win.reply(target)
                        onNotice: (title, text) => toast.show({ kind: "info", title: title, text: text, icon: "dialog-information" })
                    }
                }
                Loader {
                    id: appsPage
                    anchors.fill: parent
                    visible: win.section === "apps"
                    active: visible || item !== null
                    sourceComponent: AppsPage {
                        onShowSection: name => win.show(name, "apps")
                        onOpenApp: appId => win.openApp(appId, [])
                    }
                }
                Loader {
                    id: appPage
                    anchors.fill: parent
                    visible: win.section === "app"
                    active: false
                    sourceComponent: CarAppPage {
                        onInput: target => win.reply(target)
                        onNotice: text => toast.show({ kind: "info", title: appName, text: text, icon: "dialog-information" })
                        onLeave: win.show("apps")
                        readonly property string appName: carApps.name(appId)
                    }
                }
                Loader {
                    id: settingsPage
                    anchors.fill: parent
                    visible: win.section === "settings"
                    active: visible || item !== null
                    sourceComponent: SettingsPage {}
                }
            }

            // Up to the edges, without the bars.
            Loader {
                id: mapPage
                anchors.fill: parent
                visible: win.section === "map"
                active: visible || item !== null
                sourceComponent: MapPage {
                    onInput: target => win.reply(target)
                    onNotice: text => toast.show({ kind: "info", title: carApps.name(carMap.app), text: text, icon: "dialog-information" })
                    onShowMedia: {
                        win.show("media");
                        mediaPage.item.openPlayer();
                    }
                }
            }
        }

        Toast {
            id: toast
            Component.onCompleted: mapSurface.addControl(toast)
            onActivated: banner => {
                if (banner.kind === "sms")
                    win.openConversation(banner.key);
                else if (banner.kind === "open")
                    win.openApp(banner.app, [banner.path]);
                else if (banner.kind === "notification")
                    win.openNotification(banner.id);
            }
        }

        CallBanner {
            id: callBanner
            Component.onCompleted: mapSurface.addControl(callBanner)
        }

        ReplySheet {
            id: replySheet
            anchors.fill: parent
        }

        VoiceSheet {
            anchors.fill: parent
        }
    }

    KnobFrame { Component.onCompleted: mapSurface.addControl(this) }
    Binding { target: knob; property: "map"; value: win.section === "map" && carMap.ready ? mapSurface.hole : null }

    // While an application window is projected: a rail of its own beside it.
    Loader {
        active: layerShell && car.activeApp !== ""
        sourceComponent: ProjectionRail {
            onOpenMessenger: id => {
                messengers.choose(id);
                win.openMessenger(id);
            }
        }
    }
}
