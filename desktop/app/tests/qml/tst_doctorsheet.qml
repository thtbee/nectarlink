// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// What the Connection Doctor says above its list.
Item {
    id: root
    width: 640
    height: 600

    DoctorSheet { id: doctor }

    TestCase {
        name: "DoctorSheet"
        when: windowShown

        function init() {
            doctor.open()
        }
        function cleanup() {
            doctor.close()
            Diagnostics.doctorChecks = "[]"
        }
        function summary(...checks) {
            const row = (id, outcome) => ({ id: id, outcome: outcome, title: id, detail: "", fix: "" })
            Diagnostics.doctorChecks = JSON.stringify(checks.map((c) => row(c[0], c[1])))
            return findChild(doctor, "doctorSummary").text
        }

        function test_only_what_stands_between_the_two_keeps_the_phone_from_connecting() {
            compare(summary(["network", "ok"]), "Everything looks right.")
            const needs = "Your phone can reach this PC. A few features need you:"
            compare(summary(["network", "ok"], ["graphics", "warn"]), needs, "that's how this window is drawn")
            compare(summary(["linux-input", "warn"], ["graphics", "warn"]), needs)
            compare(summary(["firewall", "warn"], ["graphics", "warn"]), "What keeps your phone from connecting:")
        }

        function test_a_phone_on_the_cable_that_isnt_ready_is_never_all_well() {
            compare(summary(["network", "ok"], ["adb", "warn"]), "What keeps your phone from connecting:")
            compare(summary(["network", "ok"], ["adb-cable", "warn"]),
                    "Your phone can reach this PC. A few features need you:", "a phone is connected already")
        }

        function test_a_mac_that_keeps_it_from_the_network_isnt_all_well() {
            compare(summary(["local-network", "fail"], ["network", "ok"]), "What keeps your phone from connecting:")
        }

        function test_a_missing_driver_has_a_button() {
            compare(doctor.fixLabel("get-driver"), "Find the driver")
            compare(doctor.fixLabel("local-network-settings"), "Open settings")
        }
    }
}
