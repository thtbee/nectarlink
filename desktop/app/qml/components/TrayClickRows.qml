// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Settings › General: what each click on the tray icon does (#914). Left-click,
// double-click and middle-click each pick an action, on Preferences'
// trayLeftClick, trayDoubleClick and trayMiddleClick (TrayClickAction in
// settings.rs). Right-click keeps the menu. The menu as a click's action is
// offered on Windows only: on Linux the panel shows the menu itself.
Column {
    id: clicks
    // Whether a click can open the tray menu.
    property bool menuOffered: Qt.platform.os === "windows"
    // The rows, for tests.
    readonly property Item leftClickRow: leftRow
    readonly property Item doubleClickRow: doubleRow
    readonly property Item middleClickRow: middleRow

    // Every action a click can take, in the order they're offered.
    readonly property var actions: {
        const list = [
            { value: "open", label: qsTr("Open NectarLink") },
            { value: "flyout", label: qsTr("Now playing") },
            { value: "shelf", label: qsTr("Shelf") },
            { value: "send_files", label: qsTr("Send files") },
            { value: "mirror", label: qsTr("Mirror screen") }
        ]
        if (menuOffered)
            list.push({ value: "menu", label: qsTr("Tray menu") })
        list.push({ value: "play_pause", label: qsTr("Play or pause") })
        list.push({ value: "none", label: qsTr("Nothing") })
        return list
    }

    // What a click's row shows as picked: a saved menu where it isn't offered does nothing.
    function shown(value) {
        return !menuOffered && value === "menu" ? "none" : value
    }

    // Saves `value` for "left", "double" or "middle".
    function choose(click, value) {
        if (click === "left")
            Preferences.trayLeftClick = value
        else if (click === "double")
            Preferences.trayDoubleClick = value
        else if (click === "middle")
            Preferences.trayMiddleClick = value
    }

    spacing: 0

    ListRow {
        id: leftRow
        width: parent.width
        iconPath: Icons.settingsPointer
        newKey: "tray-media"
        stackBelow: true
        title: qsTr("Tray left-click")
        description: clicks.menuOffered
            ? qsTr("Right-click still opens the menu.")
            : qsTr("Right-click still opens the menu. Some panels open it on every click instead.")
        Segmented {
            maxWidth: Math.max(180, leftRow.width - 32)
            Accessible.name: leftRow.title
            options: clicks.actions
            value: clicks.shown(Preferences.trayLeftClick)
            onPicked: (val) => clicks.choose("left", val)
        }
    }

    Divider { width: parent.width }

    ListRow {
        id: doubleRow
        width: parent.width
        iconPath: Icons.mark
        newKey: "tray-clicks"
        stackBelow: true
        title: qsTr("Tray double-click")
        description: qsTr("When this is different from the left-click, one click waits a moment to see if a second follows.")
        Segmented {
            maxWidth: Math.max(180, doubleRow.width - 32)
            Accessible.name: doubleRow.title
            options: clicks.actions
            value: clicks.shown(Preferences.trayDoubleClick)
            onPicked: (val) => clicks.choose("double", val)
        }
    }

    Divider { width: parent.width }

    ListRow {
        id: middleRow
        width: parent.width
        iconPath: Icons.play
        stackBelow: true
        title: qsTr("Tray middle-click")
        description: qsTr("Play or pause acts on what's playing. The phone comes first when both play.")
        Segmented {
            maxWidth: Math.max(180, middleRow.width - 32)
            Accessible.name: middleRow.title
            options: clicks.actions
            value: clicks.shown(Preferences.trayMiddleClick)
            onPicked: (val) => clicks.choose("middle", val)
        }
    }
}
