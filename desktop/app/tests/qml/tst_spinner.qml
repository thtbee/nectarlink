// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// The progress ring turns by its own `rotation` (#1182): the app draws on the
// GUI thread, where an Animator moved only the scene graph node and the ring
// stood still under the Doctor's Test the connection. A plain animation
// changes `rotation`, which asks for every frame.
Item {
    id: root
    width: 640
    height: 600

    Spinner { id: spinner }

    Button {
        id: busyButton
        y: 40
        text: "Save"
        busy: true
    }

    DoctorSheet { id: doctor }

    TestCase {
        name: "Spinner"
        when: windowShown

        function cleanup() {
            AppController.reduceMotion = true
            AppController.linkTestBusy = false
            doctor.close()
        }

        function ring(item) {
            const found = findChild(item, "spinnerRing")
            verify(found, "the ring is there")
            return found
        }

        function test_the_ring_turns() {
            AppController.reduceMotion = false
            const r = ring(spinner)
            const start = r.rotation
            tryVerify(() => r.rotation !== start, 2000, "rotation moves while it runs")
        }

        function test_a_busy_buttons_ring_turns() {
            AppController.reduceMotion = false
            const r = ring(busyButton)
            verify(r.visible)
            const start = r.rotation
            tryVerify(() => r.rotation !== start, 2000, "the busy button's ring moves")
        }

        function test_the_doctors_test_button_spins_while_measuring() {
            AppController.reduceMotion = false
            doctor.open()
            const button = findChild(doctor, "testConnection")
            verify(button)
            const r = ring(button)
            verify(!r.visible, "no ring before a test")
            AppController.linkTestBusy = true
            tryVerify(() => r.visible)
            const start = r.rotation
            tryVerify(() => r.rotation !== start, 2000, "the ring turns while the test runs")
            AppController.linkTestBusy = false
            tryVerify(() => !r.visible, 2000, "and goes when it's done")
        }

        function test_reduced_motion_pulses_instead_of_turning() {
            AppController.reduceMotion = true
            const r = ring(spinner)
            const start = r.rotation
            tryVerify(() => r.opacity < 0.9, 2000, "it pulses")
            compare(r.rotation, start, "and holds its angle")
        }
    }
}
