// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The first close of the main window on a new install, once a phone is
// paired (#814): keep running in the tray, or quit. The answer becomes
// Settings › General › When closing the window, and it's never asked again.
// Esc or a click outside keeps the window open, saves nothing, and the next
// close asks again.
Sheet {
    id: firstClose
    cardWidth: 440

    // The answer, after it's saved: close the window, or quit.
    signal keepRunning
    signal quit

    function ask() {
        open()
        keepButton.forceActiveFocus(Qt.OtherFocusReason)
    }

    function answer(keep) {
        Preferences.closeToTray = keep
        Preferences.closeChoiceMade = true
        close()
        if (keep)
            keepRunning()
        else
            quit()
    }

    Column {
        width: parent.width
        spacing: 14
        Txt {
            width: parent.width
            text: Preferences.hideTrayIcon
                ? qsTr("Keep NectarLink running in the background?")
                : qsTr("Keep NectarLink running in the tray?")
            role: "headline"
            wrapMode: Text.Wrap
        }
        Txt {
            width: parent.width
            wrapMode: Text.Wrap
            color: Theme.surfaceContentVariant
            text: qsTr("It keeps bringing your phone's calls, messages and notifications to this PC. You can change this in Settings › General.")
        }
        Row {
            anchors.right: parent.right
            spacing: 8
            Button {
                variant: "text"
                text: qsTr("Quit")
                enabled: firstClose.opened
                onClicked: firstClose.answer(false)
            }
            Button {
                id: keepButton
                text: qsTr("Keep running")
                enabled: firstClose.opened
                onClicked: firstClose.answer(true)
            }
        }
    }
}
