// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Settings › Control › Control with HDC (HarmonyOS), #541: only for a phone
// that can't take this PC's input, off by default, its setup shown once on,
// and each step asked of the bridge for that phone alone.
Item {
    id: root
    width: 720
    height: 640

    HdcControl {
        id: hdc
        width: parent.width
        deviceId: "p1"
        deviceName: "Mate 70"
    }

    TestCase {
        name: "HdcControl"
        when: windowShown

        function state(fields) {
            const base = {
                enabled: false, program: "", programName: "", target: "",
                targets: null, busy: "", result: null
            }
            return JSON.stringify({ p1: Object.assign(base, fields || {}) })
        }

        function init() {
            Mirror.hdc = "{}"
            Mirror.hdcCalls = []
        }

        function find(item, pred) {
            if (!item)
                return null
            if (pred(item))
                return item
            const kids = item.children || []
            for (let i = 0; i < kids.length; ++i) {
                const found = find(kids[i], pred)
                if (found)
                    return found
            }
            return null
        }
        function named(name) {
            return find(hdc, i => i.objectName === name)
        }
        function toggle() {
            return find(hdc, i => i.Accessible.role === Accessible.CheckBox
                        && i.Accessible.name === "Control with HDC (HarmonyOS)")
        }

        function test_nothing_for_a_phone_hdc_doesnt_apply_to() {
            verify(!hdc.visible)
            Mirror.hdc = JSON.stringify({ other: { enabled: true } })
            verify(!hdc.visible, "another phone's setup isn't this one's")
        }

        function test_off_by_default_and_the_switch_asks_for_this_phone() {
            Mirror.hdc = state()
            verify(hdc.visible)
            const t = toggle()
            verify(t !== null)
            verify(!t.checked)
            verify(!named("hdcTest").visible, "no setup while it's off")
            mouseClick(t)
            compare(Mirror.hdcCalls, [["enabled", "p1", true]])
        }

        function test_each_step_needs_the_one_before() {
            Mirror.hdc = state({ enabled: true })
            verify(named("hdcTest").visible)
            verify(!named("hdcRefresh").enabled, "no listing before the program is picked")
            verify(!named("hdcTest").enabled)
            verify(!named("hdcConnect").enabled)

            Mirror.hdc = state({ enabled: true, program: "C:/hdc/hdc.exe", programName: "hdc.exe" })
            verify(named("hdcRefresh").enabled)
            verify(!named("hdcTest").enabled, "no test before a phone is chosen")
            named("hdcRefresh").clicked()
            compare(Mirror.hdcCalls, [["refresh", "p1", ""]])

            Mirror.hdc = state({
                enabled: true, program: "C:/hdc/hdc.exe", target: "FMR0223",
                targets: ["FMR0223", "192.168.1.20:5555"]
            })
            const list = named("hdcTargets")
            verify(list.visible)
            compare(list.value, "FMR0223")
            list.picked("192.168.1.20:5555")
            verify(named("hdcTest").enabled)
            named("hdcTest").clicked()
            compare(Mirror.hdcCalls.slice(1), [["target", "p1", "192.168.1.20:5555"], ["test", "p1", ""]])
        }

        function test_a_wireless_address_is_sent_trimmed() {
            Mirror.hdc = state({ enabled: true, program: "/opt/hdc/hdc" })
            hdc.addressField.text = "  192.168.1.20:5555 "
            verify(named("hdcConnect").enabled)
            named("hdcConnect").clicked()
            compare(Mirror.hdcCalls, [["wireless", "p1", "192.168.1.20:5555"]])
        }

        function test_busy_and_results_are_shown() {
            Mirror.hdc = state({ enabled: true, program: "/opt/hdc/hdc", target: "FMR0223", busy: "testing" })
            verify(named("hdcTest").busy)
            verify(!named("hdcRefresh").enabled, "one thing at a time")
            Mirror.hdc = state({ enabled: true, program: "/opt/hdc/hdc", target: "FMR0223", targets: [] })
            verify(!named("hdcTargets").visible)
            const result = named("hdcResult")
            verify(!result.visible)
            Mirror.hdc = state({ program: "", result: { ok: false, text: "That isn't the hdc program." } })
            verify(result.visible, "a problem shows even while it's off")
            compare(result.text, "That isn't the hdc program.")
            Mirror.hdc = state({ enabled: true, result: { ok: true, text: "Worked" } })
            compare(result.text, "Worked")
        }
    }
}
