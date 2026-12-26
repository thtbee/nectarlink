// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// A layer's gate (#1260): on as soon as it's wanted, off only after the
// change that turned it off is done, so a layer never goes off (and deletes
// the items it's drawn with) in the middle of something Qt is doing.
Item {
    id: root
    width: 100
    height: 100

    Component {
        id: gateComponent
        LayerGate {}
    }

    TestCase {
        name: "LayerGate"

        function test_it_starts_as_wanted() {
            compare(createTemporaryObject(gateComponent, root, { wanted: true }).on, true)
            compare(createTemporaryObject(gateComponent, root, { wanted: false }).on, false)
        }

        function test_it_turns_on_at_once() {
            const gate = createTemporaryObject(gateComponent, root)
            gate.wanted = true
            compare(gate.on, true)
        }

        function test_it_turns_off_after_the_change() {
            const gate = createTemporaryObject(gateComponent, root, { wanted: true })
            gate.wanted = false
            compare(gate.on, true, "still on in the change that turned it off")
            tryCompare(gate, "on", false)
        }

        function test_off_and_on_again_in_one_change_stays_on() {
            const gate = createTemporaryObject(gateComponent, root, { wanted: true })
            let wentOff = false
            gate.onChanged.connect(() => { if (!gate.on) wentOff = true })
            gate.wanted = false
            gate.wanted = true
            wait(50)
            compare(gate.on, true)
            verify(!wentOff, "the layer never went off")
        }
    }
}
