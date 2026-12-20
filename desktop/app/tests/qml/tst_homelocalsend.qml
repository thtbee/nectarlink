// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Dialogs
import QtTest
import app.nectarlink

// Home's LocalSend card. A paired device that also answers LocalSend isn't
// listed (it sends through NectarLink), so the card shows a line saying so,
// and shows at all while such a device is near, even with no one else listed.
Item {
    id: root
    width: 600
    height: 400

    Item {
        id: page
        property var localsendPeers: []
        property var pickers: null
    }
    FileDialog { id: picker }

    HomeLocalSendCard {
        id: card
        cardId: "localSend"
        page: page
        localsendFilePicker: picker
    }
    HomeLocalSendPeers {
        id: peers
        page: page
        localsendFilePicker: picker
        width: 400
    }

    function findNamed(item, name) {
        if (item.objectName === name)
            return item
        for (let i = 0; i < item.children.length; i++) {
            const found = findNamed(item.children[i], name)
            if (found)
                return found
        }
        return null
    }

    TestCase {
        name: "HomeLocalSend"

        function init() {
            HomeDiscovery.localsendEnabled = true
            HomeDiscovery.localsendPairedHidden = 0
            page.localsendPeers = []
        }

        function cleanupTestCase() {
            HomeDiscovery.localsendEnabled = false
            HomeDiscovery.localsendPairedHidden = 0
        }

        function test_no_one_near_keeps_the_card_away() {
            verify(!card.available)
            verify(!findNamed(peers, "localsendPairedNote").visible)
        }

        function test_a_paired_device_answering_localsend_shows_why_it_isnt_listed() {
            HomeDiscovery.localsendPairedHidden = 1
            verify(card.available, "the card shows to say why the paired device isn't there")
            const note = findNamed(peers, "localsendPairedNote")
            verify(note.visible)
            compare(note.text, qsTranslate("HomePage", "Your paired devices send through NectarLink and aren't listed here."))
        }

        function test_listed_devices_alone_show_no_paired_note() {
            page.localsendPeers = [{ id: "a", alias: "Laptop", deviceType: "desktop", ip: "192.168.1.5" }]
            verify(card.available)
            verify(!findNamed(peers, "localsendPairedNote").visible)
        }

        function test_localsend_off_hides_the_card_even_with_a_paired_device_near() {
            HomeDiscovery.localsendEnabled = false
            HomeDiscovery.localsendPairedHidden = 1
            verify(!card.available)
        }
    }
}
