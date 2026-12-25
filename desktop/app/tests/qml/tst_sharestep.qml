// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Setup's "What's shared": real switches. With a phone paired they're the
// phone's own. Without one, what's on by default can be turned off for the
// first phone that pairs, and what's off waits for a phone.
Item {
    id: root
    width: 700
    height: 700

    Item {
        id: setup
        width: 640
        height: 640
        property int step: 4
        property bool hasPairedDevice: false
        property var on: ({ calls: true })
        property var changes: []
        function isDeviceToggleOn(name) { return on[name] === true }
        function setDeviceToggleValue(name, value) { changes = changes.concat([[name, value]]) }
        WalkthroughShareStep { id: step; width: parent.width; walkthrough: setup }
    }
    FirstPhoneSharing { id: sharing }

    TestCase {
        name: "ShareStep"
        when: windowShown

        function init() {
            DeviceList.clear()
            Preferences.firstPhoneOff = ""
            AppController.deviceTogglesFor = ({})
            setup.hasPairedDevice = false
            setup.changes = []
        }
        function cleanup() { init() }
        function toggle(name) {
            const found = findChild(step, "share_" + name)
            verify(found, name)
            return found
        }

        function test_without_a_phone_defaults_can_be_turned_off_for_the_first_one() {
            verify(toggle("calls").checked && toggle("calls").enabled)
            verify(!toggle("remote_input").enabled, "access that starts off waits for a phone")
            verify(!toggle("remote_input").checked)
            toggle("calls").toggled(false)
            toggle("messages").toggled(false)
            compare(Preferences.firstPhoneOff, "calls,messages")
            verify(!toggle("calls").checked)
            toggle("messages").toggled(true)
            compare(Preferences.firstPhoneOff, "calls")

            // Another PC isn't it; the first phone is, once.
            AppController.deviceTogglesFor = ({ p1: [{ name: "calls", on: true }] })
            DeviceList.append({ deviceId: "pc", name: "Laptop", kind: "laptop" })
            compare(Preferences.firstPhoneOff, "calls")
            DeviceList.append({ deviceId: "p1", name: "Pixel", kind: "phone" })
            compare(Preferences.firstPhoneOff, "")
            compare(AppController.deviceTogglesFor["p1"].map(t => [t.name, t.on]), [["calls", false]])
        }

        function test_only_a_default_can_be_kept_for_later() {
            sharing.set("remote_input", false)
            sharing.set("storage", true)
            compare(Preferences.firstPhoneOff, "")
        }

        function test_with_a_phone_they_are_its_switches() {
            setup.hasPairedDevice = true
            verify(toggle("remote_input").enabled)
            verify(toggle("calls").checked)
            toggle("remote_input").toggled(true)
            toggle("calls").toggled(false)
            compare(setup.changes, [["remote_input", true], ["calls", false]])
            compare(Preferences.firstPhoneOff, "")
        }
    }
}
