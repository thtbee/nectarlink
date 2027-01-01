// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Settings › Permissions (#293): a phone's missing Android permissions and
// its switches for this PC that are off, each with Ask on phone, and the
// rest folded into one row.
Item {
    id: root
    width: 640
    height: 1200

    SettingsLogic {
        id: logic
    }

    PermissionsSection {
        id: section
        width: 600
        logic: logic
    }

    TestCase {
        name: "PermissionsSection"
        when: windowShown

        function init() {
            DeviceList.clear()
            AppController.asks = []
            logic.asked = ({})
            AppController.peerPermissionsFor = {
                p1: {
                    power: "assist",
                    permissions: [{ id: "contacts", allowed: false }, { id: "sms", allowed: true }],
                    allows: ["mic", "clipboard", "clipboard_receive", "links"],
                    canAsk: true
                }
            }
            DeviceList.append({ deviceId: "p1", name: "Pixel 9", kind: "phone", os: "android", online: true,
                                 proximity: "", awayControl: false })
            tryVerify(() => logic.devices.length === 1)
            AppController.capsRevision++
            waitForRendering(section, 500)
        }

        function cleanup() {
            DeviceList.clear()
            tryVerify(() => logic.devices.length === 0)
        }

        function test_a_missing_permission_is_listed_with_an_ask() {
            const row = findChild(section, "missing:contacts")
            verify(row)
            compare(row.title, "Contacts")
            compare(findChild(section, "missing:sms"), null)
            mouseClick(findChild(section, "ask:permission:contacts"))
            compare(AppController.asks, ["p1|permission:contacts"])
            tryCompare(row, "reason", "Sent. Finish on Pixel 9.")
        }

        function test_switches_the_phone_has_off_for_this_pc_are_listed() {
            verify(findChild(section, "off:storage"))
            verify(findChild(section, "off:unlock"))
            compare(findChild(section, "off:mic"), null)
            mouseClick(findChild(section, "ask:allow:storage"))
            compare(AppController.asks, ["p1|allow:storage"])
        }

        function test_the_power_level_can_be_changed_on_the_phone() {
            const ask = findChild(section, "ask:power")
            verify(ask.visible)
            compare(ask.text, "Change on phone")
        }

        function test_an_older_phone_shows_no_switches_and_no_asks() {
            AppController.peerPermissionsFor = {
                p1: { power: "basic", permissions: [{ id: "contacts", allowed: false }], allows: null, canAsk: false }
            }
            AppController.capsRevision++
            waitForRendering(section, 500)
            compare(findChild(section, "off:storage"), null)
            verify(!findChild(section, "ask:permission:contacts").visible)
            compare(findChild(section, "missing:contacts").reason, "")
            const once = findChild(section, "changedThere")
            verify(once.visible, "said once, at the top")
            compare(once.text, "To change these, open NectarLink on Pixel 9.")

            // Everything allowed already: nothing to change.
            AppController.peerPermissionsFor = {
                p1: { power: "elevated", permissions: [{ id: "contacts", allowed: true }], allows: null, canAsk: false }
            }
            AppController.capsRevision++
            tryCompare(findChild(section, "changedThere"), "visible", false)
        }

        function test_a_mac_says_whether_others_may_control_it() {
            const card = findChild(section, "pcCard")
            const row = findChild(section, "macControlRow")
            const allow = findChild(section, "macControlAllow")
            verify(!row.visible || Qt.platform.os === "osx")
            card.onMac = true
            card.controlAllowed = false
            tryCompare(row, "visible", true)
            verify(allow.visible)
            compare(row.description, "")
            card.controlAllowed = true
            verify(!allow.visible)
            compare(row.description, "Allowed. Other devices can move this Mac's pointer and type here.")
        }

        function test_the_header_counts_what_is_left_to_allow() {
            compare(logic.missingPermissions(), 1)
        }
    }
}
