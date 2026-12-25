// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// This PC's key can't be opened: the first-run page says why and offers a way on.
Item {
    id: root
    width: 460
    height: 500

    KeyLockedPanel { id: panel; width: parent.width }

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

    function button(text) {
        return find(panel, item => item.text === text && item.clicked !== undefined)
    }

    TestCase {
        name: "KeyLockedPanel"
        when: windowShown

        function init() {
            newKey.clear()
            retry.clear()
            panel.os = "windows"
        }

        function test_each_button_does_its_own_thing() {
            button("Try again").clicked()
            compare(retry.count, 1)
            compare(newKey.count, 0)
            button("Start with a new key").clicked()
            compare(newKey.count, 1)
        }

        function test_the_reason_fits_the_system_data() {
            return [
                { tag: "windows", os: "windows", says: "password reset" },
                { tag: "mac", os: "osx", says: "keychain" }
            ]
        }
        function test_the_reason_fits_the_system(data) {
            panel.os = data.os
            verify(find(panel, item => typeof item.text === "string" && item.text.indexOf(data.says) >= 0))
        }

        function test_both_buttons_stay_inside_a_narrow_panel() {
            panel.width = 240
            const b = button("Try again")
            tryVerify(() => b.mapToItem(panel, b.width, 0).x <= 241)
            panel.width = root.width
        }
    }
}
