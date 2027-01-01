// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import QtTest
import app.nectarlink

// What the mirror window says while the phone asks its user: a phone on
// Elevated has nothing to choose after the notification.
Item {
    id: root
    width: 400
    height: 300

    Window {
        id: win
        property string phase: "asking"
        property var info: ({ device: "p1", app: false })
        property string deviceName: "Pixel"
        property string mirrorKey: "test"
    }
    Item {
        id: video
        property size frameSize: Qt.size(0, 0)
    }
    MirrorStatusOverlay {
        id: overlay
        win: win
        video: video
    }

    TestCase {
        name: "MirrorStatusOverlay"
        when: windowShown

        function says(item, text) {
            if (item.text === text && item.visible)
                return true
            const kids = item.children || []
            for (let i = 0; i < kids.length; i++) {
                if (says(kids[i], text))
                    return true
            }
            return false
        }
        function setPower(power) {
            AppController.peerPermissionsFor = { p1: { power: power, permissions: [], allows: [], canAsk: true } }
            AppController.capsRevision++
        }
        function cleanupTestCase() {
            AppController.peerPermissionsFor = ({})
        }

        function test_what_to_do_on_the_phone_follows_its_power_level() {
            setPower("basic")
            verify(says(overlay, "Tap the notification on Pixel, then choose to share the entire screen."))
            setPower("elevated")
            verify(says(overlay, "Tap the notification on Pixel"))
        }
        // It comes back by itself (#1877): nothing to tap on the phone, for the screen and for an app.
        function test_a_lost_connection_waits_without_asking_for_a_tap_data() {
            return [{ tag: "screen", app: false }, { tag: "app window", app: true }]
        }
        function test_a_lost_connection_waits_without_asking_for_a_tap(row) {
            const before = win.info
            const cancel = findChild(overlay, "mirrorStatusCancel")
            verify(!cancel.visible)
            win.info = { device: "p1", app: row.app, title: "Maps", returning: true }
            verify(says(overlay, "Waiting for Pixel"))
            verify(says(overlay, "The connection to Pixel was lost."))
            verify(!says(overlay, "Allow it on your phone"))
            verify(!says(overlay, "Opening Maps"))
            verify(cancel.visible)
            // Given up: why, and one button.
            win.phase = "ended"
            win.info = { device: "p1", app: row.app, title: "Maps", returning: false, reason: "The connection to Pixel was lost." }
            verify(says(overlay, "The connection to Pixel was lost."))
            verify(says(overlay, row.app ? "Open again" : "Try again"))
            verify(!cancel.visible)
            win.phase = "asking"
            win.info = before
        }
    }
}
