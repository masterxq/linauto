// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick

// Screens of a template application: a stack of paths held by the host;
// Back pops one screen, the root goes back to the apps.
Item {
    id: page
    // An input is wanted: {kind: "carapp", screen, field, prompt, confirm, suggestions, reply}
    signal input(var target)
    signal notice(string text)
    signal leave()

    property string appId: ""
    property bool overMap: false
    property bool quiet: false
    property bool fieldOutside: false
    // The screen at the bottom of the others above the root, never twice.
    property string home: ""
    // Screens (CarScreen) and their views, bottom first.
    property var stack: []
    property var views: []
    readonly property var topScreen: stack.length > 0 ? stack[stack.length - 1] : null
    readonly property var topView: views.length > 0 ? views[views.length - 1] : null
    readonly property bool canGoBack: true
    // Header actions of the shown screen, drawn in the top bar.
    readonly property var headerActions: topScreen && (topScreen.type === "list" || topScreen.type === "search") ? (topScreen.content.actions || []) : []
    function runHeaderAction(action) {
        if (topScreen)
            runAction(topScreen, action, "");
    }
    readonly property string title: {
        if (!topScreen)
            return "";
        const t = topScreen.content.title || "";
        return t !== "" ? t : (stack.length === 1 ? topScreen.appName : "");
    }

    // Opens an application: its root, then the given paths above it.
    function open(app, paths) {
        closeAll();
        appId = app;
        const list = [carApps.open(app, "")];
        for (const p of paths || [])
            if (p !== "" && list.length < 5)
                list.push(carApps.open(app, p));
        setStack(list.filter(s => s !== null));
        if (stack.length === 0)
            page.leave();
    }
    // Keeps one view per screen; views of screens still in the stack stay.
    function setStack(list) {
        const keep = [];
        for (let i = 0; i < views.length; ++i) {
            if (list.indexOf(views[i].screen) >= 0)
                keep.push(views[i]);
            else
                views[i].destroy();
        }
        const next = [];
        for (const s of list) {
            let v = keep.find(view => view.screen === s);
            if (!v)
                v = viewComponent.createObject(page, { screen: s });
            next.push(v);
        }
        views = next;
        stack = list;
    }
    // The root with these paths above it; screens that are open already stay
    // as they are.
    function show(paths) {
        const list = [stack[0]];
        for (const p of paths) {
            const s = stack.slice(1).find(o => o.path === p && list.indexOf(o) < 0) || carApps.open(appId, p);
            if (s)
                list.push(s);
        }
        const old = stack.filter(s => list.indexOf(s) < 0);
        setStack(list);
        for (const s of old)
            carApps.close(s);
    }
    function push(path) {
        if (path === home && home !== "") {
            show([home]);
            return;
        }
        if (stack.length >= 5) {
            replace(path);
            return;
        }
        const s = carApps.open(appId, path);
        if (s)
            setStack(stack.concat([s]));
    }
    function replace(path) {
        if (path === home && home !== "") {
            show([home]);
            return;
        }
        const s = carApps.open(appId, path);
        if (!s)
            return;
        const list = stack.slice();
        const old = list.pop();
        list.push(s);
        setStack(list);
        carApps.close(old);
    }
    function pop(n) {
        const list = stack.slice();
        const closed = [];
        for (let i = 0; i < n && list.length > 1; ++i)
            closed.push(list.pop());
        setStack(list);
        for (const s of closed)
            carApps.close(s);
    }
    function closeAll() {
        const old = stack;
        setStack([]);
        for (const s of old)
            carApps.close(s);
        appId = "";
    }
    function back() {
        if (views.length > 0 && views[views.length - 1].back())
            return true;
        if (stack.length > 1) {
            pop(1);
            return true;
        }
        return false;
    }
    // The last action was held: a call goes through the other SIM.
    property bool otherSim: false
    // What the application asked for after an action.
    function handle(screen, result) {
        if (result.toast)
            page.notice(result.toast);
        if (result.call)
            otherSim ? host.dialOther(result.call) : host.dial(result.call);
        if (result.openOnPhone)
            page.notice(i18nc("@info", "Continue on the phone"));
        if (result.input)
            page.input({ kind: "carapp", screen: screen, field: result.input.field, prompt: result.input.prompt,
                         confirm: result.input.confirm, suggestions: result.input.suggestions || [], reply: false,
                         typing: result.input.typing || "", view: topView });
        if (result.push && overMap && stack.length > 1 && screen === stack[0])
            pop(stack.length - 1); // a button of the map, not of what lies on it
        if (result.push)
            push(result.push);
        else if (result.replace)
            replace(result.replace);
        else if (result.pop)
            pop(result.pop);
    }
    // An action of a template: asks for text first if it says so.
    function runAction(screen, action, row) {
        otherSim = !!action.otherSim;
        if (action.input)
            page.input({ kind: "carapp", screen: screen, field: action.input.field, prompt: action.input.prompt || action.title,
                         confirm: action.input.confirm, suggestions: [], reply: action.kind === "reply",
                         typing: action.input.typing || "", view: topView });
        else
            screen.activate(action.id, row);
    }

    Connections {
        target: carApps
        function onReset() {
            page.setStack([]);
            page.appId = "";
        }
    }

    Component {
        id: viewComponent
        TemplateView {
            id: view
            anchors.fill: parent
            actionsOutside: true
            overMap: page.overMap
            quiet: page.quiet
            fieldOutside: page.fieldOutside
            visible: page.topScreen === view.screen
            // The map of an application is the page around this one.
            shown: (visible && page.visible) || type === "map"
            onResult: (s, r) => page.handle(s, r)
            onAction: (s, a, row) => page.runAction(s, a, row)
            onPushPath: path => page.push(path)
        }
    }
}
