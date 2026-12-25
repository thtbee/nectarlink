// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Setup's "install it on the phone" step: a code to scan, or the guided USB
// installer right there, which runs only while it's on screen.
Item {
    id: root
    width: 700
    height: 900

    Item { id: walkthrough; property int step: 2 }
    WalkthroughInstallStep { id: step; width: 600; walkthrough: walkthrough }

    TestCase {
        name: "WalkthroughInstall"
        when: windowShown

        function cleanup() { walkthrough.step = 2 }

        function test_the_guided_installer_opens_in_the_step() {
            const button = findChild(step, "walkthroughUsbInstall")
            const pane = findChild(step, "walkthroughUsbPane")
            verify(button.visible)
            verify(!pane.active)
            button.clicked()
            verify(pane.active)
            verify(pane.item !== null)
            verify(!button.visible)
            walkthrough.step = 3
            verify(!pane.active, "it stops looking for phones once the step is left")
            walkthrough.step = 2
            verify(button.visible)
        }
    }
}
