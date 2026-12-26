// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
    readonly property bool mac: Qt.platform.os === "osx"
    readonly property bool trayHidden: Preferences.hideTrayIcon
    // The old switch's name, so searching for it still finds this.
    readonly property string searchKeywords: qsTr("Stay in system tray")
    readonly property string value: !trayAvailable || !Preferences.closeToTray ? "quit" : "keep"

    iconPath: StrokeIcons.window
    title: qsTr("When closing the window")
    description: !trayAvailable
        ? qsTr("Your desktop has no system tray, so closing the window quits NectarLink.")
        : (trayHidden ? qsTr("Keep NectarLink running in the background, or quit it.")
           : (mac ? qsTr("Keep NectarLink running in the menu bar, or quit it.")
                  : qsTr("Keep NectarLink running in the tray, or quit it.")))

    function choose(choice) {
        if (!trayAvailable)
            return
        Preferences.closeToTray = choice === "keep"
        Preferences.closeChoiceMade = true
    }

    Segmented {
        enabled: closeRow.trayAvailable
        opacity: enabled ? 1 : 0.55
        Accessible.name: closeRow.title
        options: [
            { value: "keep", label: closeRow.trayHidden ? qsTr("Keep running") : (closeRow.mac ? qsTr("Keep in menu bar") : qsTr("Keep in tray")) },
            { value: "quit", label: qsTr("Quit") }
        ]
        value: closeRow.value
        onPicked: (choice) => closeRow.choose(choice)
    }
}
