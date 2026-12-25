// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The keyring that has this PC's key is away: a new key is offered only where
// the old one may be gone.
Item {
    id: root
    width: 460
    height: 500

    KeyringPanel { id: panel; width: parent.width; message: "Unlock it" }

    SignalSpy { id: newKey; target: panel; signalName: "newKeyRequested" }
    SignalSpy { id: retry; target: panel; signalName: "retryRequested" }

    function find(item, test) {
        if (test(item))
            return item
        for (let i = 0; i < item.children.length; i++) {
            const found = find(item.children[i], test)
            if (found)
                return found
        }
        return null
    }

    TestCase {
        name: "KeyringPanel"
        when: windowShown

        function init() {
            newKey.clear()
            retry.clear()
            panel.gone = false
        }

        function test_a_locked_keyring_offers_only_to_try_again() {
            verify(!findChild(panel, "newKey").visible)
            root.find(panel, item => item.text === "Try again" && item.clicked !== undefined).clicked()
            compare(retry.count, 1)
            compare(newKey.count, 0)
        }

        function test_a_keyring_without_the_key_offers_a_new_one() {
            panel.gone = true
            const button = findChild(panel, "newKey")
            verify(button.visible)
            button.clicked()
            compare(newKey.count, 1)
            compare(retry.count, 0)
        }
    }
}
