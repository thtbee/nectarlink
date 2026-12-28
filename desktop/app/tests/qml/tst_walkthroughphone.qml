// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Setup's switches are the phone's being set up: the one paired last, and
// never another PC, wherever it is in the list.
Item {
    id: root
    width: 900
    height: 700

    Component {
        id: pageComponent
        WalkthroughPage { width: root.width; height: root.height }
    }

    TestCase {
        name: "WalkthroughPhone"
        when: windowShown

        property var page: null

        function init() {
            DeviceList.clear()
            Preferences.walkthroughStep = 4
            AppController.deviceTogglesFor = {
                pc: [{ name: "pc_folders", on: false }, { name: "remote_input", on: false }],
                p1: [{ name: "pc_folders", on: false }, { name: "remote_input", on: false }],
                p2: [{ name: "pc_folders", on: false }, { name: "remote_input", on: false }]
            }
            page = createTemporaryObject(pageComponent, root)
            verify(page, "WalkthroughPage loads with the stubs")
        }

        function cleanup() {
            DeviceList.clear()
            AppController.deviceTogglesFor = ({})
            Preferences.walkthroughStep = 0
            Preferences.sharePcStorage = false
            Pairing.state = "hosting"
        }

        function add(id, kind, os, pairedAt) {
            DeviceList.append({ deviceId: id, name: "Name of " + id, kind: kind, os: os, pairedAt: pairedAt })
        }
        function on(id, name) {
            return AppController.deviceToggles(id).find((t) => t.name === name).on
        }

        function test_another_pc_first_in_the_list_is_left_alone() {
            add("pc", "desktop", "windows", 5)
            add("p1", "phone", "android", 1)
            compare(page.activeDeviceId, "p1")
            compare(page.activeDeviceName, "Name of p1")
            const folders = findChild(page, "share_pc_folders")
            const control = findChild(page, "share_remote_input")
            verify(folders.enabled && control.enabled)
            folders.toggled(true)
            control.toggled(true)
            verify(on("p1", "pc_folders") && on("p1", "remote_input"))
            verify(!on("pc", "pc_folders") && !on("pc", "remote_input"))
        }

        function test_with_only_another_pc_there_is_no_phone_yet() {
            add("pc", "unknown", "linux", 5)
            compare(page.activeDeviceId, "")
            verify(!page.hasPairedDevice)
            verify(!findChild(page, "share_pc_folders").enabled)
            page.setDeviceToggleValue("pc_folders", true)
            verify(!on("pc", "pc_folders"))
        }

        function test_the_phone_paired_last_is_the_one_being_set_up() {
            add("p1", "phone", "android", 1)
            compare(page.activeDeviceId, "p1")
            add("p2", "tablet", "android", 2)
            compare(page.activeDeviceId, "p2")
            DeviceList.move(1, 0, 1)
            page.refreshDeviceToggles()
            compare(page.activeDeviceId, "p2", "whichever is connected")
        }

        function test_a_code_to_compare_shows_from_any_step_data() {
            return [{ tag: "install", step: 2 }, { tag: "last", step: 6 }]
        }
        function test_a_code_to_compare_shows_from_any_step(data) {
            page.step = data.step
            Pairing.state = "comparing"
            compare(page.step, 3)
            compare(Preferences.walkthroughStep, 3)
            // Only when it comes up: going on from there stays possible.
            page.goNext()
            compare(page.step, 4)
        }

        function test_setup_opened_with_a_code_to_compare_starts_there() {
            Pairing.state = "comparing"
            Preferences.walkthroughStep = 2
            const opened = createTemporaryObject(pageComponent, root)
            compare(opened.step, 3)
        }
    }
}
