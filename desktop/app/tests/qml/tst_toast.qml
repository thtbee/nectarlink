// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Toasts: one with something to press isn't swept away by the next message,
// and stays while the keyboard is on its button.
Item {
    id: root
    width: 700
    height: 300

    Toast { id: toast; timeout: 150; actionTimeout: 200 }

    TestCase {
        name: "Toast"
        when: windowShown

        function text() { return toast.Accessible.name }

        function cleanup() {
            root.forceActiveFocus()
            toast.next = ""
            toast.shown = false
        }

        function test_a_message_replaces_a_plain_one() {
            toast.show("one")
            toast.show("two")
            compare(text(), "two")
        }

        function test_a_message_waits_for_one_with_an_action() {
            toast.showWithAction("Not sent yet", "Undo")
            toast.show("Copied")
            compare(text(), "Not sent yet Undo")
            tryVerify(() => text() === "Copied" && toast.shown, 2000)
        }

        function test_a_newer_action_takes_over() {
            toast.showWithAction("one", "Undo")
            toast.showWithAction("two", "Undo")
            compare(text(), "two Undo", "its button does what the newest says")
        }

        function test_it_stays_while_its_button_has_the_focus() {
            toast.showWithAction("Not sent yet", "Undo")
            keyClick(Qt.Key_Tab)
            verify(toast.inUse)
            wait(400)
            verify(toast.shown)
            root.forceActiveFocus()
            tryVerify(() => !toast.shown, 2000)
        }
    }
}
