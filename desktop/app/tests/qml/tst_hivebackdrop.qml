// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Hive's comb grows out of the logo once, where it can be seen, and is there
// whole where it isn't asked to grow, as in a main window opened again.
Item {
    id: root
    width: 200
    height: 200

    Component {
        id: combComponent
        HiveBackdrop {
            width: 100
            height: 100
            ownClock: false
        }
    }

    TestCase {
        name: "HiveBackdrop"
        when: windowShown

        function test_it_grows_once() {
            const comb = createTemporaryObject(combComponent, root)
            verify(comb.grow < 1)
            tryCompare(comb, "grow", 1, 5000)
            comb.growLater = true
            comb.growLater = false
            wait(50)
            compare(comb.grow, 1, "and never again")
        }

        function test_opened_again_its_whole() {
            compare(createTemporaryObject(combComponent, root, { growIn: false }).grow, 1)
            compare(createTemporaryObject(combComponent, root, { animate: false }).grow, 1, "nor where nothing moves")
        }

        function test_it_waits_until_it_can_be_seen() {
            const comb = createTemporaryObject(combComponent, root, { growLater: true })
            wait(100)
            compare(comb.grow, 0)
            comb.growLater = false
            tryVerify(() => comb.grow > 0, 2000)
        }
    }
}
