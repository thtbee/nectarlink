// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings › General: the media tray icon (#911), a second tray icon for
// what's playing, off by default, whether it stays when nothing plays, and
// what each click on it does (#1100), from the main icon's list. Windows and
// Linux; the menu bar on a Mac has none. On Windows it opens Now playing on
// hover (#1067), with a setting of its own to turn that off (#1241). Linux
// tray icons don't report hover, so the row isn't there.
Column {
    id: mediaTrayRows
    spacing: 0
    readonly property bool windows: Qt.platform.os === "windows"
    // Where the icon can open Now playing on hover: Windows. Tests set it.
    property bool hoverAvailable: windows
    readonly property alias keepVisible: keepBlock.visible
    // The hover row, for tests.
    readonly property alias hoverRow: mediaHoverRow
    // The sheet that picks what a click does.
    property TrayActionSheet picker: null
    // The click rows, for tests.
    readonly property alias clickRows: mediaClicks

    ListRow {
        id: mediaTrayRow
        // settings:general:media-tray
        objectName: "media-tray"
        width: parent.width
        iconPath: Icons.music
        newKey: "media-tray"
        title: qsTr("Media tray icon")
        description: mediaTrayRows.windows
            ? qsTr("A second tray icon for what's playing. Click to play or pause, middle-click for the next track, double middle-click for the one before, right-click for more. Windows may put it with the hidden icons at first.")
            : qsTr("A second tray icon for what's playing. Click to play or pause, middle-click for the next track, double middle-click for the one before, right-click for more.")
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

        Divider {
            visible: mediaTrayRows.hoverAvailable
            width: parent.width
        }

        ListRow {
            id: mediaHoverRow
            objectName: "media-tray-hover"
            visible: mediaTrayRows.hoverAvailable
            width: parent.width
            newKey: "media-tray-hover"
            title: qsTr("Media icon hover")
            description: qsTr("Rest the pointer on the media icon to show Now playing. It replaces the icon's tooltip.")
            Segmented {
                maxWidth: Math.max(180, mediaHoverRow.width - 32)
                options: [
                    { value: "off", label: qsTr("Off") },
                    { value: "flyout", label: qsTr("Now playing") }
                ]
                value: Preferences.mediaTrayHover
                onPicked: (val) => Preferences.mediaTrayHover = val
            }
        }

        Divider { width: parent.width }

        TrayClickRows {
            id: mediaClicks
            width: parent.width
            media: true
            picker: mediaTrayRows.picker
        }
    }
}
