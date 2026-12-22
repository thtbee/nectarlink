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
            Pairing.blocker = ""
            Pairing.vpn = ""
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

        function test_a_firewall_in_the_way_is_said_beside_the_code() {
            const note = findChild(panel, "pairingBlocker")
            const allow = findChild(panel, "pairingAllow")
            verify(!note.visible)
            tryVerify(() => Pairing.reachChecks > 0, 2000, "it looks while the code shows")
            Pairing.blocker = "firewall"
            verify(note.visible)
            verify(allow.visible)
            compare(panel.state_, "hosting", "the code stays")
            allow.clicked()
            compare(Pairing.calls, ["allowInFirewall"])
            Pairing.blocker = ""
            verify(!note.visible)
        }

        function test_a_public_network_opens_its_settings_not_the_firewall() {
            const settings = findChild(panel, "pairingNetworkSettings")
            verify(!settings.visible)
            Pairing.blocker = "public"
            verify(findChild(panel, "pairingBlocker").visible)
            verify(!findChild(panel, "pairingAllow").visible)
            verify(settings.visible)
            Diagnostics.doctorFixes = []
            settings.clicked()
            compare(Diagnostics.doctorFixes, ["network-settings"])
            compare(Pairing.calls, [])
        }

        function test_no_network_has_nothing_to_allow() {
            Pairing.blocker = "network"
            verify(findChild(panel, "pairingBlocker").visible)
            verify(!findChild(panel, "pairingAllow").visible)
        }

        function test_a_vpn_is_only_mentioned_once_nobody_joined() {
            const note = findChild(panel, "pairingBlocker")
            Pairing.vpn = "Mullvad"
            verify(!note.visible)
            panel.waitedLong = true
            verify(note.visible)
            // The code went: the next one starts over.
            Pairing.state = "paired"
            Pairing.state = "hosting"
            verify(!note.visible)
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
