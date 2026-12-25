// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The core stopped for good: the page says what happened and offers Reopen,
// or says that it's being opened again.
Item {
    id: root
    width: 460
    height: 500

    CoreStoppedPanel { id: panel; width: parent.width }

    SignalSpy { id: reopen; target: panel; signalName: "reopenRequested" }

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
    function says(words) {
        return find(panel, item => item.visible && typeof item.text === "string" && item.text.indexOf(words) >= 0) !== null
    }

    TestCase {
        name: "CoreStoppedPanel"
        when: windowShown

        function init() {
            reopen.clear()
            panel.reopening = false
            panel.outOfResources = false
        }

        function test_reopen_asks_to_reopen() {
            verify(button("Reopen").visible)
            button("Reopen").clicked()
            compare(reopen.count, 1)
        }

        function test_only_running_out_of_resources_is_called_that() {
            verify(!says("system resources"))
            verify(!says("restart the PC"))
            panel.outOfResources = true
            verify(says("Windows ran out of system resources"))
            verify(says("restart the PC"))
        }

        function test_nothing_to_press_while_it_reopens() {
            panel.reopening = true
            verify(says("Reopening NectarLink"))
            verify(!button("Reopen").visible)
            verify(!says("Open the logs folder"))
        }

        function test_reopen_stays_inside_a_narrow_panel() {
            panel.width = 240
            const b = button("Reopen")
            tryVerify(() => b.mapToItem(panel, b.width, 0).x <= 241)
            panel.width = root.width
        }
    }
}
