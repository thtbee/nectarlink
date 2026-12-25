// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings › Clipboard: apps whose copies are kept out of clipboard history
// and never sent (#1279). Built only where the OS reports which app owns the
// clipboard (Windows), so search never finds a hidden row elsewhere.
Loader {
    id: excludedRow
    // Where the OS reports the app behind a copy: Windows. Tests can set it.
    property bool available: Preferences.clipboardExcludedAppsSupported
    signal openEditor

    readonly property var apps: {
        try { return JSON.parse(Preferences.clipboardExcludedApps || "[]") } catch (e) { return [] }
    }

    active: available
    visible: active

    sourceComponent: Column {
        width: excludedRow.width
        spacing: 0

        Divider { width: parent.width }

        ListRow {
            id: row
            // settings:clipboard:clipboard-excluded-apps
            objectName: "clipboard-excluded-apps"
            width: parent.width
            iconPath: StrokeIcons.eyeOff
            newKey: "clipboard-excluded-apps"
            title: qsTr("Apps kept out of clipboard history")
            description: excludedRow.apps.length === 0
                ? qsTr("Copies from listed apps are never saved to clipboard history. Choose for each one whether it still syncs.")
                : qsTr("%n on the list. Copies from these apps stay out of history.", "", excludedRow.apps.length)
            property string searchKeywords: qsTr("exclude ignore block apps privacy clipboard")

            Button {
                objectName: "manageExcludedAppsButton"
                variant: "tonal"
                size: "sm"
                text: qsTr("Manage")
                Accessible.name: qsTr("Manage apps kept out of clipboard history")
                onClicked: excludedRow.openEditor()
            }
        }
    }
}
