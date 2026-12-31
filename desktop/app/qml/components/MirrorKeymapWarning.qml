// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// Shown once, the first time key mapping turns on: games may not all take it.
Rectangle {
    id: keymapWarning
    required property Window win
    required property Item video

    anchors.fill: parent
    visible: win.keymapWarningOpen || opacity > 0
    enabled: win.keymapWarningOpen
    opacity: win.keymapWarningOpen ? 1 : 0
    Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
    z: 60
    color: Qt.rgba(0, 0, 0, 0.5)
    onEnabledChanged: if (enabled) warningOk.forceActiveFocus()
    // Clicks around the card are its own.
    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.AllButtons
        onWheel: (wheel) => wheel.accepted = true
    }
    Rectangle {
        anchors.centerIn: parent
        width: Math.min(parent.width - 32, 360)
        height: warningColumn.implicitHeight + 32
        radius: Theme.radiusLg
        color: Qt.rgba(0.1, 0.1, 0.1, 0.96)
        border.width: 1
        border.color: Qt.rgba(1, 1, 1, 0.12)
        Accessible.role: Accessible.AlertMessage
        Accessible.name: warningText.text
        Column {
            id: warningColumn
            anchors.fill: parent
            anchors.margins: 16
            spacing: 16
            Txt {
                id: warningText
                width: parent.width
                wrapMode: Text.WordWrap
                role: "body"
                color: "white"
                text: qsTranslate("MirrorWindow", "Some online games don't allow key mapping and may treat it as cheating. Check the game's rules before using it there.")
            }
            Button {
                id: warningOk
                anchors.right: parent.right
                size: "sm"
                text: qsTranslate("MirrorWindow", "OK")
                onClicked: {
                    win.keymapWarningOpen = false
                    Keymap.setWarned()
                    win.turnMappingOn()
                    video.forceActiveFocus()
                }
                Keys.onEscapePressed: {
                    win.keymapWarningOpen = false
                    video.forceActiveFocus()
                }
            }
        }
    }
}
