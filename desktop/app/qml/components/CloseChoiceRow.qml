// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Settings › General: what closing the main window does (#814). Keep in tray
// (menu bar on a Mac) or Quit, on Preferences.closeToTray. Choosing one
// answers the first-close question too. A Linux desktop without a tray (stock
// GNOME) can only quit, and says so.
ListRow {
    id: closeRow
    // Whether the desktop shows a tray icon (AppController.hasTray()).
    property bool trayAvailable: true
    // Whether the user turned on Hide tray icon (Preferences.hideTrayIcon).
    property bool trayHidden: false
    readonly property bool canKeepInTray: trayAvailable && !trayHidden
    readonly property bool mac: Qt.platform.os === "osx"
    // The old switch's name, so searching for it still finds this.
    readonly property string searchKeywords: qsTr("Stay in system tray")
    readonly property string value: !canKeepInTray || !Preferences.closeToTray ? "quit" : "keep"

    iconPath: StrokeIcons.window
    title: qsTr("When closing the window")
    description: trayHidden
        ? (mac ? qsTr("The menu bar icon is hidden, so closing the window quits NectarLink.")
               : qsTr("The tray icon is hidden, so closing the window quits NectarLink."))
        : !trayAvailable
            ? qsTr("Your desktop has no system tray, so closing the window quits NectarLink.")
            : (mac ? qsTr("Keep NectarLink running in the menu bar, or quit it.")
                   : qsTr("Keep NectarLink running in the tray, or quit it."))

    function choose(choice) {
        if (!canKeepInTray)
            return
        Preferences.closeToTray = choice === "keep"
        Preferences.closeChoiceMade = true
    }

    Segmented {
        enabled: closeRow.canKeepInTray
        opacity: enabled ? 1 : 0.55
        Accessible.name: closeRow.title
        options: [
            { value: "keep", label: closeRow.mac ? qsTr("Keep in menu bar") : qsTr("Keep in tray") },
            { value: "quit", label: qsTr("Quit") }
        ]
        value: closeRow.value
        onPicked: (choice) => closeRow.choose(choice)
    }
}
