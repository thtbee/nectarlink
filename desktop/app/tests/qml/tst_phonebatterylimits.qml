// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// A phone's charging limits on the PC (#1219): the pill on Home says what to
// do at the phone's own levels, and Settings' Full charge target offers the
// same levels a phone can pick.
Item {
    id: root
    width: 480
    height: 200

    BatteryPillText {
        id: pill
    }

    ChargeTargetPicker {
        id: target
        target: 80
    }

    SignalSpy {
        id: picked
        target: target
        signalName: "picked"
    }

    TestCase {
        name: "PhoneBatteryLimits"
        when: windowShown

        function init() {
            pill.battery = -1
            pill.charging = false
            pill.plugged = false
            pill.chargeEta = ""
            pill.unplugAt = -1
            pill.plugInAt = -1
            target.target = 80
            picked.clear()
        }

        function test_pill_data() {
            return [
                { tag: "unknown battery", battery: -1, charging: false, plugged: false, unplugAt: 80, plugInAt: 20, text: "" },
                { tag: "on battery, nothing to say", battery: 64, charging: false, plugged: false, unplugAt: -1, plugInAt: -1, text: "" },
                { tag: "charging", battery: 64, charging: true, plugged: true, unplugAt: -1, plugInAt: -1, text: "Charging" },
                { tag: "charging to the phone's limit", battery: 64, charging: true, plugged: true, unplugAt: 80, plugInAt: 20, text: "Charging" },
                { tag: "at the phone's limit", battery: 80, charging: true, plugged: true, unplugAt: 80, plugInAt: 20, text: "Unplug · 80%" },
                { tag: "holding at the limit, plugged in", battery: 81, charging: false, plugged: true, unplugAt: 80, plugInAt: 20, text: "Unplug · 81%" },
                { tag: "past the limit but unplugged", battery: 85, charging: false, plugged: false, unplugAt: 80, plugInAt: 20, text: "" },
                { tag: "at the phone's lower limit", battery: 20, charging: false, plugged: false, unplugAt: 80, plugInAt: 20, text: "Low · 20%" },
                { tag: "above the phone's lower limit", battery: 18, charging: false, plugged: false, unplugAt: 80, plugInAt: 15, text: "" },
                { tag: "low but plugged in", battery: 12, charging: true, plugged: true, unplugAt: 80, plugInAt: 20, text: "Charging" },
                { tag: "no limits: low as before", battery: 18, charging: false, plugged: false, unplugAt: -1, plugInAt: -1, text: "Low" },
                { tag: "no limits: full is just charging", battery: 100, charging: true, plugged: true, unplugAt: -1, plugInAt: -1, text: "Charging" }
            ]
        }

        function test_pill(data) {
            pill.battery = data.battery
            pill.charging = data.charging
            pill.plugged = data.plugged
            pill.unplugAt = data.unplugAt
            pill.plugInAt = data.plugInAt
            compare(pill.text, data.text)
        }

        function test_pill_shows_how_long_to_full_while_charging() {
            pill.battery = 64
            pill.charging = true
            pill.plugged = true
            pill.unplugAt = 80
            pill.chargeEta = "~20 min to full"
            compare(pill.text, "~20 min to full")
            pill.battery = 80
            compare(pill.text, "Unplug · 80%")
        }

        function test_full_charge_target_offers_the_phones_levels() {
            compare(target.options.map(o => o.value), [75, 80, 85, 90, 100])
            compare(target.options.map(o => o.label), ["75%", "80%", "85%", "90%", "100%"])
            compare(target.value, "80")
        }

        function test_full_charge_target_shows_an_older_level_as_the_nearest_data() {
            return [
                { tag: "the old Standard", saved: 100, shown: "100" },
                { tag: "the old Protect battery", saved: 80, shown: "80" },
                { tag: "a level from the config file", saved: 50, shown: "75" },
                { tag: "between two", saved: 87, shown: "85" },
                { tag: "halfway between", saved: 95, shown: "90" }
            ]
        }

        function test_full_charge_target_shows_an_older_level_as_the_nearest(data) {
            target.target = data.saved
            compare(target.value, data.shown)
        }

        function test_picking_a_level_says_which() {
            // 80% is selected; the segment after it is 85%.
            const segments = target.selectedItem.parent.children
            mouseClick(segments[2])
            compare(picked.count, 1)
            compare(picked.signalArguments[0][0], "85")
            compare(target.value, "80", "the level is the owner's to change")
        }
    }
}
