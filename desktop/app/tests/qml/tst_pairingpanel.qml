// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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

    SignalSpy { id: cancelled; target: panel; signalName: "cancelled" }

    TestCase {
        name: "PairingPanel"
        when: windowShown

        function init() {
            panel.running = false
            Pairing.asking = false
            Pairing.askName = ""
            Pairing.blocker = ""
            Pairing.vpn = ""
            Pairing.publicNetwork = ""
            Pairing.reachBusy = false
            Pairing.state = "hosting"
            panel.running = true
            Pairing.calls = []
        }

        function test_an_ask_waits_under_the_qr_code() {
            const ask = findChild(panel, "pairingAsk")
            const code = findChild(panel, "pairingCode")
            verify(!ask.visible)
            const before = code.mapToItem(panel, 0, 0).y
            Pairing.askName = "Pixel 9"
            Pairing.asking = true
            verify(ask.visible)
            compare(panel.state_, "hosting")
            compare(Pairing.calls, [], "nothing is taken up by itself")
            tryVerify(() => ask.mapToItem(panel, 0, 0).y >= before + code.height, 1000, "under it")
            compare(code.mapToItem(panel, 0, 0).y, before, "the code stays where a phone is aimed at it")
            findChild(panel, "pairingIgnore").clicked()
            compare(Pairing.calls, ["ignoreAsk"])
        }

        function test_a_device_that_asks_got_through_so_nothing_is_in_the_way() {
            const note = findChild(panel, "pairingBlocker")
            Pairing.blocker = "firewall"
            verify(note.visible)
            Pairing.asking = true
            verify(!note.visible)
            Pairing.asking = false
            verify(note.visible)
        }

        // At any length its words keep clear of its buttons, and inside the row.
        function test_a_notice_makes_room_for_long_words() {
            const ask = findChild(panel, "pairingAsk")
            const compareCodes = findChild(panel, "pairingCompare")
            Pairing.asking = true
            for (const name of ["Pixel", "sdk_gphone64_x86_64", "Samsung Galaxy S26 Ultra in the kitchen, upstairs", "W".repeat(60)]) {
                Pairing.askName = name
                waitForPolish(panel)
                const words = findChild(ask, "noticeWords")
                const at = words.mapToItem(ask, 0, 0)
                const button = compareCodes.mapToItem(ask, 0, 0)
                const ignore = findChild(panel, "pairingIgnore").mapToItem(ask, 0, 0)
                verify(at.y >= 0 && at.y + words.height <= ask.height, name)
                verify(at.x + words.width <= ignore.x || at.y + words.height <= button.y, name + " runs into the buttons")
            }
        }

        function test_installing_over_usb_leaves_for_its_page() {
            cancelled.clear()
            AppController.highlightTarget = ""
            findChild(panel, "pairingInstall").clicked()
            compare(AppController.highlightTarget, "settings:install_phone")
            compare(cancelled.count, 1, "the page isn't left under this window")
        }

        function test_the_way_out_is_beside_the_title() {
            const close = findChild(panel, "pairingClose")
            cancelled.clear()
            verify(close.visible)
            close.clicked()
            compare(cancelled.count, 1)
            panel.cancellable = false
            verify(!close.visible)
            verify(findChild(panel, "pairingTitle").visible)
            panel.cancellable = true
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

        function test_a_public_network_is_set_to_private_only_after_a_question() {
            const words = findChild(findChild(panel, "pairingBlocker"), "noticeWords")
            const set = findChild(panel, "pairingPrivate")
            const cancel = findChild(panel, "pairingPrivateCancel")
            Pairing.blocker = "public"
            verify(!set.visible, "which network isn't known")
            Pairing.publicNetwork = "Home 5G"
            verify(set.visible && !cancel.visible)
            verify(!findChild(panel, "pairingNetworkSettings").visible)
            set.clicked()
            compare(Pairing.calls, [], "it asks first")
            verify(words.text.includes("Home 5G") && words.text.includes("every app"), words.text)
            verify(cancel.visible)
            cancel.clicked()
            verify(!cancel.visible && !words.text.includes("Home 5G"))
            compare(Pairing.calls, [])
            set.clicked()
            set.clicked()
            compare(Pairing.calls, ["makePrivate"])
            verify(!cancel.visible)
            // Another network meanwhile: its question is another one.
            set.clicked()
            Pairing.blocker = ""
            Pairing.blocker = "public"
            verify(!cancel.visible)
        }

        function test_a_network_the_rules_arent_for_opens_the_firewalls_settings() {
            Pairing.blocker = "elsewhere"
            verify(findChild(panel, "pairingBlocker").visible)
            verify(!findChild(panel, "pairingAllow").visible)
            Diagnostics.doctorFixes = []
            findChild(panel, "pairingFirewallSettings").clicked()
            compare(Diagnostics.doctorFixes, ["firewall-settings"])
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

        function test_the_code_looks_the_same_in_every_language() {
            Pairing.code = "482915"
            Pairing.state = "comparing"
            const digits = () => {
                const all = []
                const walk = (item) => {
                    if (item.objectName === "codeDigit") all.push(item.text)
                    for (const kid of item.children) walk(kid)
                }
                walk(panel)
                return all.join("")
            }
            compare(digits(), "482915")
            Preferences.uiLanguage = "fa"
            compare(digits(), "482915")
            Preferences.uiLanguage = "en"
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
