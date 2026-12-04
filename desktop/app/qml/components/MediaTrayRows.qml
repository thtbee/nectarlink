// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Settings › General: the media tray icon (#911), a second tray icon for
// what's playing, off by default, and whether it stays when nothing plays.
// Windows and Linux; the menu bar on a Mac has none. On Windows it opens Now
// playing on hover (#1067).
Column {
    id: mediaTrayRows
    spacing: 0
    readonly property bool windows: Qt.platform.os === "windows"
    readonly property alias keepVisible: keepBlock.visible

    ListRow {
        id: mediaTrayRow
        // settings:general:media-tray
        objectName: "media-tray"
        width: parent.width
        iconPath: Icons.music
        newKey: "media-tray"
        title: qsTr("Media tray icon")
        description: mediaTrayRows.windows
            ? qsTr("A second tray icon for what's playing. Rest the pointer on it for Now playing, click to play or pause, middle-click for the next track, right-click for more. Windows may put it with the hidden icons at first.")
            : qsTr("A second tray icon for what's playing. Click to play or pause, middle-click for the next track, right-click for more.")
        property string searchKeywords: qsTr("Media controls")
        Toggle {
            label: mediaTrayRow.title
            checked: Preferences.mediaTray
            onToggled: (on) => Preferences.mediaTray = on
        }
    }

    Column {
        id: keepBlock
        visible: Preferences.mediaTray
        width: parent.width
        spacing: 0

        Divider { width: parent.width }

        ListRow {
            id: keepRow
            width: parent.width
            title: qsTr("Keep it when nothing plays")
            description: qsTr("Otherwise it goes away until something plays.")
            Toggle {
                label: keepRow.title
                checked: Preferences.mediaTrayKeep
                onToggled: (on) => Preferences.mediaTrayKeep = on
            }
        }
    }
}
