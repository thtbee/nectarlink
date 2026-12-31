// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// The phone's Back, Home and Recents keys in the mirror window, beside
// the toolbar or under it.
Rectangle {
    id: navPill
    required property Window win
    required property Item toolbar

    property alias backBtn: backBtn
    property alias homeBtn: homeBtn
    property alias recentsBtn: recentsBtn
    property alias navHover: navHover
    readonly property bool vertical: win.sideStrip > 0
    readonly property bool besideToolbar: win.sideToolbar || win.width >= toolbar.width + width + 30
    // Beside the toolbar on the window's inner side, or past it, away from the edge.
    x: vertical ? toolbar.x + (toolbar.width - width) / 2
        : besideToolbar
        ? (win.toolbarLeft ? toolbar.x + toolbar.width + 6 : toolbar.x - width - 6)
        : (win.toolbarLeft ? toolbar.x : toolbar.x + toolbar.width - width)
    y: vertical ? (win.toolbarBottom ? 6 : parent.height - height - 6)
        : win.sideToolbar ? (win.toolbarBottom ? toolbar.y + toolbar.height - height : toolbar.y)
        : besideToolbar ? toolbar.y
        : (win.toolbarBottom ? toolbar.y - height - 6 : toolbar.y + toolbar.height + 6)
    width: navRow.implicitWidth + 8
    height: navRow.implicitHeight + 6
    radius: 20
    color: Qt.rgba(0, 0, 0, 0.68)
    visible: toolbar.visible && win.navKeys
    opacity: toolbar.opacity

    HoverHandler { id: navHover }

    Grid {
        id: navRow
        anchors.centerIn: parent
        columns: navPill.vertical ? 1 : 3
        spacing: 2
        // Faded out, a click here belongs to the phone's screen.
        enabled: navPill.opacity > 0

        IconButton {
            id: backBtn
            iconPath: Icons.back
            iconColor: "white"
            label: !Preferences.rightClickLongPress && !win.realMouse ? qsTranslate("MirrorWindow", "Back (right-click)")
                : win.fullscreen ? qsTranslate("MirrorWindow", "Back") : qsTranslate("MirrorWindow", "Back (Esc)")
            onClicked: Mirror.press(win.mirrorKey, "back")
        }
        IconButton {
            id: homeBtn
            iconPath: Icons.home
            iconColor: "white"
            label: win.realMouse ? qsTranslate("MainWindow", "Home") : qsTranslate("MirrorWindow", "Home (middle-click)")
            onClicked: Mirror.press(win.mirrorKey, "home")
        }
        IconButton {
            id: recentsBtn
            // HDC has no key for it (#541).
            visible: win.info.hdc !== true
            iconPath: Icons.squares
            iconColor: "white"
            label: qsTranslate("MirrorWindow", "Recent apps")
            onClicked: Mirror.press(win.mirrorKey, "recents")
        }
    }
}
