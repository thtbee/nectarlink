// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// More, in another PC's window: what the bar has no button for. A click
// anywhere else, or Esc, closes it.
Item {
    id: menu
    // The window (PcScreenWindow).
    required property var win
    property bool opened: false
    // The button it opened from: the card hangs under it, and the keyboard
    // goes back there.
    property Item opener: null
    property point corner: Qt.point(0, 0)

    anchors.fill: parent
    visible: opened || fade.running
    z: 50

    function open(from, byKeyboard) {
        opener = from
        corner = from.mapToItem(menu, from.width, from.height)
        opened = true
        rows.children[0].forceActiveFocus(byKeyboard ? Qt.TabFocusReason : Qt.PopupFocusReason)
    }
    function close() {
        if (!opened)
            return
        opened = false
        if (opener && opener.visible)
            opener.forceActiveFocus(Qt.PopupFocusReason)
    }
    function pick(action) {
        close()
        action()
    }

    MouseArea {
        anchors.fill: parent
        enabled: menu.opened
        acceptedButtons: Qt.AllButtons
        onPressed: menu.close()
        onWheel: (wheel) => wheel.accepted = true
    }

    FocusScope {
        id: card
        x: Math.max(8, Math.min(menu.width - width - 8, menu.corner.x - width))
        y: menu.corner.y + 6
        width: Math.min(280, menu.width - 16)
        height: rows.height + 12
        opacity: menu.opened ? 1 : 0
        Behavior on opacity {
            enabled: !Theme.reduceMotion
            NumberAnimation { id: fade; duration: Theme.fadeFast; easing.type: Easing.OutCubic }
        }
        Accessible.role: Accessible.PopupMenu
        Accessible.name: qsTranslate("MirrorWindow", "More")

        function step(by) {
            const all = rows.children
            let at = -1
            for (let i = 0; i < all.length; i++) {
                if (all[i].activeFocus)
                    at = i
            }
            all[at < 0 ? 0 : (at + by + all.length) % all.length].forceActiveFocus(Qt.TabFocusReason)
        }
        Keys.onPressed: (event) => {
            if (event.key === Qt.Key_Escape)
                menu.close()
            else if (event.key === Qt.Key_Down)
                step(1)
            else if (event.key === Qt.Key_Up)
                step(-1)
            else
                return
            event.accepted = true
        }

        Rectangle {
            anchors.fill: parent
            radius: Theme.radiusMd
            color: Qt.rgba(0.106, 0.106, 0.11, 0.97)
            border.width: 1
            border.color: Qt.rgba(1, 1, 1, 0.14)
        }
        Column {
            id: rows
            x: 6
            y: 6
            width: card.width - 12
            MirrorToolbarMenu.ToolbarMenuRow {
                iconPath: menu.win.info.recording === true ? Icons.stopSquare : Icons.record
                text: menu.win.info.recording === true ? qsTranslate("PcScreenWindow", "Stop recording")
                                                       : qsTranslate("PcScreenWindow", "Record video")
                onTriggered: menu.pick(() => Mirror.toggleRecording(menu.win.mirrorKey))
            }
            MirrorToolbarMenu.ToolbarMenuRow {
                iconPath: Icons.camera
                text: qsTranslate("PcScreenWindow", "Save screenshot")
                onTriggered: menu.pick(() => Mirror.screenshotFile(menu.win.mirrorKey))
            }
            MirrorToolbarMenu.ToolbarMenuRow {
                objectName: "pcScreenMonitor"
                iconPath: Icons.desktop
                text: qsTranslate("PcScreenWindow", "Use as a monitor")
                checkable: true
                checked: menu.win.asMonitor
                onTriggered: menu.pick(() => menu.win.toggleMonitor())
            }
            MirrorToolbarMenu.ToolbarMenuRow {
                iconPath: Icons.pin
                text: qsTranslate("MirrorWindow", "Keep on top")
                checkable: true
                checked: menu.win.staysOnTop
                onTriggered: menu.pick(() => menu.win.toggleStayOnTop())
            }
        }
    }
}
