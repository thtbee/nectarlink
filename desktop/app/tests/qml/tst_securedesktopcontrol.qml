// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// Settings › Control (Windows): opt-in secure-desktop control row defaults off,
// gates enabling on Remote mouse, keyboard & Deck and a protected install
// folder, allows turning off even if remote_input is off, and surfaces calm
// feedback when administrator approval is declined.
Item {
    id: root
    width: 640
    height: 600

    SecureDesktopControlRow {
        id: row
        width: 600
        deviceId: "p1"
        isPc: false
    }

    TestCase {
        name: "SecureDesktopControlRow"
        when: windowShown

        function cleanup() {
            row.deviceId = "p1"
            row.isPc = false
            row.note = ""
            AppController.deviceTogglesFor = ({})
            AppController.secureDesktopEnabledFor = ({})
            AppController.secureDesktopNeedsProtectedFolderForTest = false
            AppController.secureDesktopCalls = []
            AppController.togglesRevision++
        }

        function toggle() { return findChild(row, "secureDesktopToggle") }
        function note() { return findChild(row, "secureDesktopNote") }

        function test_hidden_for_other_pcs() {
            row.isPc = true
            verify(!row.visible)
        }

        function test_disabled_until_remote_input_is_on_and_always_allows_turn_off() {
            if (Qt.platform.os !== "windows")
                skip("Secure-desktop control row is Windows-only")
            AppController.deviceTogglesFor = { p1: [{ name: "remote_input", on: false }] }
            AppController.secureDesktopEnabledFor = { p1: false }
            AppController.togglesRevision++
            verify(row.visible)
            verify(!toggle().checked)
            verify(!toggle().enabled)

            // If it was already on and remote_input was later turned off, user can still turn it off.
            AppController.secureDesktopEnabledFor = { p1: true }
            AppController.togglesRevision++
            verify(toggle().checked)
            verify(toggle().enabled)
        }

        function test_toggling_on_calls_bridge_and_handles_declined_uac() {
            if (Qt.platform.os !== "windows")
                skip("Secure-desktop control row is Windows-only")
            AppController.deviceTogglesFor = { p1: [{ name: "remote_input", on: true }] }
            AppController.secureDesktopEnabledFor = { p1: false }
            AppController.togglesRevision++
            verify(toggle().enabled)

            mouseClick(toggle())
            compare(AppController.secureDesktopCalls.length, 1)
            compare(AppController.secureDesktopCalls[0].device, "p1")
            compare(AppController.secureDesktopCalls[0].on, true)

            AppController.secureDesktopResult("p1", "declined")
            verify(note().visible)
            verify(note().text.indexOf("administrator approval") >= 0)
            verify(!toggle().checked)
        }

        function test_blocked_outside_protected_folder() {
            if (Qt.platform.os !== "windows")
                skip("Secure-desktop control row is Windows-only")
            AppController.deviceTogglesFor = { p1: [{ name: "remote_input", on: true }] }
            AppController.secureDesktopNeedsProtectedFolderForTest = true
            AppController.togglesRevision++
            verify(!toggle().enabled)
        }
    }
}
