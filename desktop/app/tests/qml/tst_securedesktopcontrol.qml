// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Settings › Control (Windows): the row for answering admin prompts from the
// phone is off by default, needs Remote mouse, keyboard & Deck and a protected
// install folder to turn on, can always be turned off, and says plainly why a
// change didn't happen.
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
            Updater.onlyMe = false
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
            // Said before it's turned on: the picture shows more than the prompt.
            const says = findChild(row, "secureDesktopRow").description
            verify(says.indexOf("screen behind the prompt, even with screen sharing off") >= 0, says)

            mouseClick(toggle())
            compare(AppController.secureDesktopCalls.length, 1)
            compare(AppController.secureDesktopCalls[0].device, "p1")
            compare(AppController.secureDesktopCalls[0].on, true)

            AppController.secureDesktopResult("p1", "declined")
            verify(note().visible)
            compare(note().text, row.outcomeText("declined"))
            verify(note().text.indexOf("Nothing changed") >= 0)
            verify(!toggle().checked)
        }

        function test_each_outcome_says_why_and_ok_says_nothing() {
            if (Qt.platform.os !== "windows")
                skip("Secure-desktop control row is Windows-only")
            AppController.deviceTogglesFor = { p1: [{ name: "remote_input", on: true }] }
            AppController.togglesRevision++
            AppController.secureDesktopResult("p1", "code_mismatch")
            verify(note().text.indexOf("didn't match") >= 0)
            AppController.secureDesktopResult("p1", "phone_unavailable")
            verify(note().text.indexOf("Connect the phone") >= 0)
            AppController.secureDesktopResult("p1", "phone_cant")
            verify(note().text.indexOf("fingerprint") >= 0)
            AppController.secureDesktopResult("p1", "interrupted")
            verify(note().text.indexOf("took over the screen") >= 0)
            AppController.secureDesktopResult("p1", "needs_admin_account")
            verify(note().text.indexOf("administrator account") >= 0)
            // Another phone's result doesn't touch this row.
            AppController.secureDesktopResult("p2", "failed")
            verify(note().text.indexOf("administrator account") >= 0)
            AppController.secureDesktopResult("p1", "ok")
            verify(!note().visible)
        }

        // Installed only for this account (#901).
        function test_a_copy_for_one_account_offers_one_for_everyone() {
            if (Qt.platform.os !== "windows")
                skip("Secure-desktop control row is Windows-only")
            const button = findChild(row, "secureDesktopForEveryone")
            verify(!button.visible)
            AppController.deviceTogglesFor = { p1: [{ name: "remote_input", on: true }] }
            AppController.secureDesktopNeedsProtectedFolderForTest = true
            AppController.togglesRevision++
            Updater.onlyMe = true
            verify(button.visible && !toggle().enabled)
            verify(findChild(row, "secureDesktopRow").description.indexOf("for everyone") >= 0)
            const before = Updater.installForEveryoneCalls
            // The row lays itself out on the next frame.
            waitForRendering(row, 500)
            mouseClick(button)
            compare(Updater.installForEveryoneCalls, before + 1)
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
