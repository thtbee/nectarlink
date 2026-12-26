// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import QtTest
import app.nectarlink

// A window hidden to the tray keeps its items "visible", so looping
// animations and timers used to keep waking the app with nothing on screen.
// Spinners, transfer bars and their kind now stop until the window shows again.
Item {
    id: root
    width: 200
    height: 200

    Window {
        id: side
        width: 240
        height: 140
        visible: false

        Spinner { id: spinner }

        TransferItem {
            id: transfer
            y: 30
            width: 220
            transferId: "t1"
            deviceName: "Pixel"
            incoming: false
            recording: false
            title: "holiday.mp4"
            total: 100
            done: 40
            progress: 0.4
            rate: 10
            status: "running"
            reason: ""
            savedPath: ""
        }
    }

    TestCase {
        name: "WindowShown"
        when: windowShown

        function cleanup() {
            side.visible = false
            Appearance.reduceMotion = true
        }

        function test_spinner_stops_while_its_window_is_hidden() {
            verify(spinner.visible, "the spinner itself still counts as visible")
            verify(!spinner.windowShown, "but its window is hidden")
            side.visible = true
            tryVerify(() => spinner.windowShown, 2000, "runs once the window shows")
            side.visible = false
            tryVerify(() => !spinner.windowShown, 2000, "and stops when it hides again")
        }

        function test_transfer_bar_moves_only_while_its_window_shows() {
            Appearance.reduceMotion = false
            verify(transfer.visible)
            verify(!transfer.motion, "no sweep in a hidden window")
            side.visible = true
            tryVerify(() => transfer.motion, 2000, "sweeps once the window shows")
            side.visible = false
            tryVerify(() => !transfer.motion, 2000, "and stops when it hides again")
        }
    }
}
