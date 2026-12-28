// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings › General: what each click on the tray icon does (#914). Left-click,
// double-click, middle-click and middle double-click each pick an action, on
// Preferences' trayLeftClick, trayDoubleClick, trayMiddleClick and
// trayMiddleDoubleClick (TrayClickAction in settings/tray.rs), from a
// TrayActionSheet over the page. Right-click keeps the menu. The menu as a
// click's action is offered on Windows only: on Linux the panel shows the menu
// itself. With `media` set, the same rows and actions are the media tray
// icon's (#1100), on mediaTrayLeftClick, mediaTrayDoubleClick,
// mediaTrayMiddleClick and mediaTrayMiddleDoubleClick.
Column {
    id: clicks
    // The sheet that picks an action.
    property TrayActionSheet picker: null
    // Whether a click can open the tray menu.
    property bool menuOffered: Qt.platform.os === "windows"
    // The media tray icon's clicks instead of the main icon's.
    property bool media: false
    // The rows, for tests.
    readonly property Item leftClickRow: leftRow
    readonly property Item doubleClickRow: doubleRow
    readonly property Item middleClickRow: middleRow
    readonly property Item middleDoubleClickRow: middleDoubleRow
    readonly property Item skipByRow: skipRow

    // Every action a click can take, in the order they're offered, in groups:
    // the window, its pages, things to do, and nothing.
    readonly property var actions: {
        const list = [
            { value: "open", label: qsTr("Open NectarLink"), icon: Icons.window, group: "window" },
            { value: "toggle_window", label: qsTr("Show or hide window"), icon: Icons.resize, group: "window" },
            { value: "command_palette", label: qsTr("Command palette"), icon: Icons.terminal, group: "window" }
        ]
        if (menuOffered)
            list.push({ value: "menu", label: qsTr("Tray menu"), icon: Icons.more, group: "window" })
        list.push(
            { value: "page:messages", label: qsTr("Open Messages"), icon: Icons.messages, group: "pages" },
            { value: "page:calls", label: qsTr("Open Calls"), icon: Icons.call, group: "pages" },
            { value: "page:notifications", label: qsTr("Open Notifications"), icon: Icons.bell, group: "pages" },
            { value: "page:photos", label: qsTr("Open Photos"), icon: Icons.photo, group: "pages" },
            { value: "page:apps", label: qsTr("Open Apps"), icon: Icons.apps, group: "pages" },
            { value: "page:deck", label: qsTr("Open Deck"), icon: Icons.deck, group: "pages" },
            { value: "flyout", label: qsTr("Now playing"), icon: Icons.music, group: "do" },
            { value: "play_pause", label: qsTr("Play or pause"), icon: Icons.play, group: "do" },
            { value: "previous", label: qsTr("Previous track"), icon: Icons.skipPrevious, group: "do" },
            { value: "next", label: qsTr("Next track"), icon: Icons.skipNext, group: "do" },
            { value: "skip_back", label: qsTr("Skip back"), icon: Icons.rewind10, group: "do" },
            { value: "skip_forward", label: qsTr("Skip forward"), icon: Icons.forward10, group: "do" },
            { value: "player_app", label: qsTr("Open the player's app"), icon: Icons.openExternal, group: "do" },
            { value: "shelf", label: qsTr("Shelf"), icon: Icons.shelf, group: "do" },
            { value: "send_files", label: qsTr("Send files"), icon: Icons.send, group: "do" },
            { value: "mirror", label: qsTr("Mirror screen"), icon: Icons.mirror, group: "do" },
            { value: "none", label: qsTr("Nothing"), icon: Icons.close, group: "none" }
        )
        return list
    }

    // How far a skip goes is one setting for both icons, on the first of them
    // that has a click set to skip (#1830).
    readonly property bool mainSkips: !Preferences.hideTrayIcon
        && [Preferences.trayLeftClick, Preferences.trayDoubleClick, Preferences.trayMiddleClick,
            Preferences.trayMiddleDoubleClick].some(isSkip)
    readonly property bool mediaSkips: [Preferences.mediaTrayLeftClick, Preferences.mediaTrayDoubleClick,
        Preferences.mediaTrayMiddleClick, Preferences.mediaTrayMiddleDoubleClick].some(isSkip)
    readonly property bool skipShown: media ? mediaSkips && !mainSkips : mainSkips

    function isSkip(value) {
        return value === "skip_back" || value === "skip_forward"
    }

    // What a click's row shows as picked: a saved menu where it isn't offered does nothing.
    function shown(value) {
        return !menuOffered && value === "menu" ? "none" : value
    }

    // The label for a saved value, as its row shows it.
    function labelFor(value) {
        const v = shown(value)
        for (let i = 0; i < actions.length; i++) {
            if (actions[i].value === v)
                return actions[i].label
        }
        return qsTr("Nothing")
    }

    // What "left", "double", "middle" or "middle_double" is set to.
    function valueOf(click) {
        if (click === "left")
            return media ? Preferences.mediaTrayLeftClick : Preferences.trayLeftClick
        if (click === "double")
            return media ? Preferences.mediaTrayDoubleClick : Preferences.trayDoubleClick
        if (click === "middle")
            return media ? Preferences.mediaTrayMiddleClick : Preferences.trayMiddleClick
        if (click === "middle_double")
            return media ? Preferences.mediaTrayMiddleDoubleClick : Preferences.trayMiddleDoubleClick
        return "none"
    }

    // Saves `value` for "left", "double", "middle" or "middle_double".
    function choose(click, value) {
        if (click === "left") {
            if (media)
                Preferences.mediaTrayLeftClick = value
            else
                Preferences.trayLeftClick = value
        } else if (click === "double") {
            if (media)
                Preferences.mediaTrayDoubleClick = value
            else
                Preferences.trayDoubleClick = value
        } else if (click === "middle") {
            if (media)
                Preferences.mediaTrayMiddleClick = value
            else
                Preferences.trayMiddleClick = value
        } else if (click === "middle_double") {
            if (media)
                Preferences.mediaTrayMiddleDoubleClick = value
            else
                Preferences.trayMiddleDoubleClick = value
        }
    }

    // Opens the picker for one click, titled with its row.
    function pick(click, title) {
        if (picker)
            picker.ask(title, actions, shown(valueOf(click)), (value) => clicks.choose(click, value))
    }

    spacing: 0

    // One click's row: its title and a button with what it does now.
    component ClickRow: ListRow {
        id: clickRow
        property string click
        width: parent ? parent.width : 0
        Button {
            variant: "tonal"
            size: "sm"
            iconPath: Icons.chevronDown
            text: clicks.labelFor(clicks.valueOf(clickRow.click))
            Accessible.name: clickRow.title
            Accessible.description: text
            onClicked: clicks.pick(clickRow.click, clickRow.title)
        }
    }

    ClickRow {
        id: leftRow
        click: "left"
        iconPath: StrokeIcons.settingsPointer
        newKey: clicks.media ? "media-tray-clicks" : "tray-media"
        title: clicks.media ? qsTr("Media icon left-click") : qsTr("Tray left-click")
        description: clicks.menuOffered
            ? qsTr("Right-click still opens the menu.")
            : qsTr("Right-click still opens the menu. Some panels open it on every click instead.")
    }

    Divider { width: parent.width }

    ClickRow {
        id: doubleRow
        click: "double"
        subRow: true
        newKey: clicks.media ? "" : "tray-clicks"
        title: clicks.media ? qsTr("Media icon double-click") : qsTr("Tray double-click")
        description: qsTr("When this is different from the left-click, one click waits a moment to see if a second follows.")
    }

    Divider { width: parent.width }

    ClickRow {
        id: middleRow
        click: "middle"
        subRow: true
        title: clicks.media ? qsTr("Media icon middle-click") : qsTr("Tray middle-click")
        description: qsTr("Play or pause acts on what's playing. The phone comes first when both play.")
    }

    Divider { width: parent.width }

    ClickRow {
        id: middleDoubleRow
        click: "middle_double"
        subRow: true
        newKey: clicks.media ? "" : "tray-clicks"
        title: clicks.media ? qsTr("Media icon middle double-click") : qsTr("Tray middle double-click")
        description: qsTr("When this is different from the middle-click, one middle-click waits a moment to see if a second follows.")
    }

    Divider {
        visible: clicks.skipShown
        width: parent.width
    }

    ListRow {
        id: skipRow
        width: parent.width
        visible: clicks.skipShown
        subRow: true
        title: qsTr("Skip by")
        Segmented {
            maxWidth: Math.max(180, skipRow.width - 32)
            options: [5, 10, 15, 30].map((n) => ({ value: n, label: qsTr("%1 s").arg(n) }))
            value: String(Preferences.skipSeconds)
            onPicked: (val) => Preferences.skipSeconds = Number(val)
        }
    }
}
