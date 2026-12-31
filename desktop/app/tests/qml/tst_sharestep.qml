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
        property string activeDeviceId: ""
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
            Preferences.sharePcStorage = false
            AppController.deviceTogglesFor = ({})
            setup.hasPairedDevice = false
            setup.activeDeviceId = ""
            AppController.featureStates = ({})
            AppController.capsRevision += 1
            setup.on = ({ calls: true })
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

        function test_an_iphone_has_no_switch_for_what_it_cant_do() {
            DeviceList.append({ deviceId: "i1", name: "iPhone", kind: "phone", os: "ios" })
            DeviceList.revision += 1
            AppController.featureStates = {
                "i1:notifications.mirror": { state: "unsupported", reason: "iphoneLater" },
                "i1:messages.sms": { state: "unsupported", reason: "iphoneLater" },
                "i1:calls.alerts": { state: "unsupported", reason: "iphoneLater" }
            }
            AppController.capsRevision += 1
            setup.activeDeviceId = "i1"
            setup.hasPairedDevice = true
            for (const name of ["notifications", "messages", "calls"])
                compare(findChild(step, "share_" + name), null, name)
            for (const name of ["clipboard", "files", "remote_input"])
                verify(toggle(name).enabled, name)
        }

        function test_a_screen_this_pc_cant_share_isnt_offered() {
            compare(findChild(step, "share_pc_mirror") !== null, ["windows", "linux"].includes(Qt.platform.os))
        }

        // The phone needs its own switch and the app's "Your PC in your pocket" to see the folders.
        function test_the_pc_folders_switch_turns_on_all_it_needs() {
            setup.hasPairedDevice = true
            verify(!findChild(step, "share_storage"), "that one shows the phone's files here")
            verify(!toggle("pc_folders").checked)
            toggle("pc_folders").toggled(true)
            compare(setup.changes, [["pc_folders", true]])
            verify(Preferences.sharePcStorage)

            // Off again for this phone; other devices keep theirs.
            toggle("pc_folders").toggled(false)
            compare(setup.changes, [["pc_folders", true], ["pc_folders", false]])
            verify(Preferences.sharePcStorage)
        }

        function test_the_pc_folders_switch_is_on_only_when_the_phone_sees_them() {
            setup.hasPairedDevice = true
            setup.on = ({ pc_folders: true })
            verify(!toggle("pc_folders").checked, "Your PC in your pocket is off")
            Preferences.sharePcStorage = true
            verify(toggle("pc_folders").checked)
            setup.on = ({ pc_folders: false })
            verify(!toggle("pc_folders").checked)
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
