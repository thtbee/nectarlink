// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// A locked feature that the PC can unlock takes you to the right page of Settings.
Item {
    id: root
    width: 480
    height: 120

    LockChip {
        id: chip
        maxWidth: 400
    }

    TestCase {
        name: "LockChip"
        when: windowShown

        function test_opens_the_settings_page_that_unlocks_it_data() {
            return [
                { tag: "add-on", action: "enableAddon", lock: "x", target: "settings:camera" },
                { tag: "phone's switch", action: "enableToggle", lock: "storage", target: "settings:files" },
                { tag: "phone's call switch", action: "enableToggle", lock: "call_audio", target: "settings:calls" },
                { tag: "not allowed on the phone", action: "allowOnPhone", lock: "mic", target: "settings:permissions" },
                { tag: "connection", action: "enablePath", lock: "relay", target: "settings:connection" }
            ]
        }

        function test_names_why_it_cant_work_data() {
            return [
                { tag: "Windows 11", reason: "windows:22000", label: "Needs Windows 11" },
                { tag: "Android", reason: "android:11", label: "Needs Android 11" },
                { tag: "HarmonyOS", reason: "harmonyos", label: "Not on HarmonyOS" },
                { tag: "server", reason: "headless", label: "Not on a server" },
                { tag: "iPhone, never", reason: "iphone", label: "Not on iPhone" },
                { tag: "iPhone, later", reason: "iphoneLater", label: "Not on iPhone yet" },
                { tag: "anything else", reason: "notOnThisDevice", label: "Unavailable" }
            ]
        }

        function test_names_why_it_cant_work(data) {
            chip.feature = { state: "unsupported", reason: data.reason }
            compare(chip.label, data.label)
        }

        function test_what_another_pc_lacks_is_explained_here() {
            AppController.highlightTarget = ""
            chip.feature = { state: "locked", action: "enableAddon", target: "pc_screen" }
            compare(chip.label, "Not set up there")
            waitForRendering(chip, 500)
            mouseClick(chip)
            compare(AppController.highlightTarget, "", "no page of this PC adds it")
            verify(chip.helpShown)
            verify(chip.helpText.indexOf("Connection Doctor") > 0)
            chip.hideHelp()
        }

        function test_the_keyboard_opens_the_page_too() {
            AppController.highlightTarget = ""
            chip.feature = { state: "locked", action: "enableAddon", target: "x" }
            chip.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Return)
            compare(AppController.highlightTarget, "settings:camera")
        }

        function test_help_stays_until_asked_away() {
            chip.feature = { state: "locked", action: "raisePower", target: "elevated" }
            chip.forceActiveFocus(Qt.TabFocusReason)
            verify(!chip.helpShown)
            keyClick(Qt.Key_Space)
            verify(chip.helpShown)
            wait(2800)
            verify(chip.helpShown, "long enough to read 25 words")
            keyClick(Qt.Key_Escape)
            verify(!chip.helpShown)
        }

        function test_opens_the_settings_page_that_unlocks_it(data) {
            AppController.highlightTarget = ""
            chip.feature = { state: "locked", action: data.action, target: data.lock }
            waitForRendering(chip, 500)
            mouseClick(chip)
            compare(AppController.highlightTarget, data.target)
        }
    }
}
