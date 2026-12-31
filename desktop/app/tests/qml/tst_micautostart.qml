// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Settings › Sound and media › Start when an app opens the microphone (#1665).
Item {
    id: root
    width: 1100
    height: 800

    Component {
        id: pageComponent
        SettingsPage {
            width: root.width
            height: root.height
            active: true
        }
    }

    TestCase {
        name: "MicAutoStart"
        when: windowShown

        function init() {
            PhoneMic.autoStart = false
            PhoneMic.autoStartSupported = true
            PhoneMic.output = "cable"
            PhoneMic.cable = true
            Preferences.settingsLayout = "sidebar"
        }

        function cleanup() {
            init()
            PhoneMic.output = ""
            PhoneMic.cable = false
        }

        function make() {
            const page = createTemporaryObject(pageComponent, root)
            verify(page, "SettingsPage loads")
            page.showSection("sound")
            waitForPolish(root.Window.window)
            return page
        }

        function test_it_is_off_and_turns_on() {
            const page = make()
            const row = findChild(page, "micAutoStartRow")
            const toggle = findChild(page, "micAutoStartToggle")
            verify(row && toggle)
            verify(row.visible)
            verify(toggle.enabled)
            verify(!toggle.checked)
            compare(row.reason, "")
            toggle.toggled(true)
            verify(PhoneMic.autoStart)
            verify(toggle.checked)
        }

        function test_into_speakers_it_says_what_it_needs() {
            PhoneMic.cable = false
            const page = make()
            const row = findChild(page, "micAutoStartRow")
            const toggle = findChild(page, "micAutoStartToggle")
            verify(row.visible)
            verify(!toggle.enabled)
            compare(row.reason, "Choose a virtual audio cable or microphone under Output first.")
            // On from before the cable went: it can still be turned off.
            PhoneMic.autoStart = true
            verify(toggle.enabled)
            // The outputs aren't listed yet: nothing to complain about.
            PhoneMic.autoStart = false
            PhoneMic.output = ""
            compare(row.reason, "")
        }

        function test_a_mac_doesnt_offer_it() {
            PhoneMic.autoStartSupported = false
            verify(!findChild(make(), "micAutoStartRow").visible)
        }
    }
}
