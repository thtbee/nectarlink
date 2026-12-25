// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
    LoopClock { id: loop; period: 600; frameMs: 16 }

    Button {
        id: busyButton
        y: 40
        text: "Save"
        busy: true
    }

    Button {
        id: idleButton
        y: 80
        text: "Cancel"
    }

    DoctorSheet { id: doctor }

    TestCase {
        name: "Spinner"
        when: windowShown

        function cleanup() {
            Appearance.reduceMotion = true
            Diagnostics.linkTestBusy = false
            idleButton.busy = false
            doctor.close()
        }

        function ring(item) {
            const found = findChild(item, "spinnerRing")
            verify(found, "the ring is there")
            return found
        }

        function test_the_ring_turns() {
            Appearance.reduceMotion = false
            const r = ring(spinner)
            const start = r.rotation
            tryVerify(() => r.rotation !== start, 2000, "rotation moves while it runs")
        }

        // What loops for as long as it takes runs on a clock of its own, so
        // it doesn't keep a fast screen drawing at its full rate.
        function test_the_loop_clock_goes_round_and_rests() {
            loop.running = true
            tryVerify(() => loop.phase > 0.4 && loop.phase < 0.7, 2000)
            verify(loop.wave > 0.6, "halfway round it's at its far end")
            const at = loop.phase
            tryVerify(() => loop.phase < at, 2000, "and starts again")
            verify(loop.swing >= 0 && loop.swing <= 1)
            loop.running = false
            compare(loop.phase, 0)
            compare(loop.wave, 0)
        }

        function test_a_busy_buttons_ring_turns() {
            Appearance.reduceMotion = false
            const r = ring(busyButton)
            verify(r.visible)
            const start = r.rotation
            tryVerify(() => r.rotation !== start, 2000, "the busy button's ring moves")
        }

        function test_the_doctors_test_button_spins_while_measuring() {
            Appearance.reduceMotion = false
            doctor.open()
            const button = findChild(doctor, "testConnection")
            verify(button)
            compare(findChild(button, "spinnerRing"), null, "no ring before a test")
            Diagnostics.linkTestBusy = true
            tryVerify(() => findChild(button, "spinnerRing") !== null)
            const r = ring(button)
            verify(r.visible)
            const start = r.rotation
            tryVerify(() => r.rotation !== start, 2000, "the ring turns while the test runs")
            Diagnostics.linkTestBusy = false
            tryVerify(() => findChild(button, "spinnerRing") === null, 2000, "and goes when it's done")
        }

        // Most buttons never spin: the ring is built only while one is busy.
        function test_a_button_builds_its_ring_only_while_busy() {
            compare(findChild(idleButton, "spinnerRing"), null, "an idle button has no ring")
            const width = idleButton.width
            idleButton.busy = true
            tryVerify(() => findChild(idleButton, "spinnerRing") !== null, 2000, "built when busy")
            verify(ring(idleButton).visible)
            idleButton.busy = false
            tryVerify(() => findChild(idleButton, "spinnerRing") === null, 2000, "dropped when done")
            compare(idleButton.width, width, "and the button is back to its size")
        }

        function test_reduced_motion_pulses_instead_of_turning() {
            Appearance.reduceMotion = true
            const r = ring(spinner)
            const start = r.rotation
            tryVerify(() => r.opacity < 0.9, 2000, "it pulses")
            compare(r.rotation, start, "and holds its angle")
        }
    }
}
