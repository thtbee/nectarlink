// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink
import "../../qml/pages" as Pages

// A device that asks to pair doesn't take the QR code away, and its code can't
// be answered the moment it shows.
Item {
    id: root
    width: 520
    height: 700

    Pages.PairingPanel { id: panel; width: 480 }

    TestCase {
        name: "PairingPanel"
        when: windowShown

        function init() {
            panel.running = false
            Pairing.asking = false
            Pairing.askName = ""
            Pairing.state = "hosting"
            panel.running = true
            Pairing.calls = []
        }

        function test_an_ask_waits_beside_the_qr_code() {
            const ask = findChild(panel, "pairingAsk")
            verify(!ask.visible)
            Pairing.askName = "Pixel 9"
            Pairing.asking = true
            verify(ask.visible)
            compare(panel.state_, "hosting")
            compare(Pairing.calls, [], "nothing is taken up by itself")
        }

        function test_on_the_nearby_list_the_code_shows_at_once() {
            panel.showNearby = true
            Pairing.asking = true
            compare(Pairing.calls, ["compareAsk"])
        }

        function test_codes_match_waits_a_moment() {
            const match = findChild(panel, "codesMatch")
            Pairing.state = "comparing"
            verify(!match.enabled)
            tryCompare(match, "enabled", true, 3000)
            // The next code waits again.
            Pairing.state = "hosting"
            Pairing.state = "comparing"
            verify(!match.enabled)
        }
    }
}
