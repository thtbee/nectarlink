// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// What's new and the crash card's Update reach the Updater singleton, which
// holds what AppController held for updates: the panel reads its notes from
// Updater.whatsNew() and opening it clears Updater.whatsNewPending, and
// Update asks Updater to check.
Item {
    id: root
    width: 800
    height: 600

    CrashCard { id: card; width: 400; eligible: true }
    Item {
        x: 400
        width: 400
        height: 600
        WhatsNewPanel { id: panel }
    }

    function findButton(item, text) {
        if (item.text === text && item.clicked !== undefined)
            return item
        for (let i = 0; i < item.children.length; i++) {
            const found = findButton(item.children[i], text)
            if (found)
                return found
        }
        return null
    }

    TestCase {
        name: "Updater"
        when: windowShown

        function cleanup() {
            panel.close()
            Report.crash = ""
            Report.crashFixedIn = ""
        }

        function test_whats_new_reads_and_clears_through_the_updater() {
            Updater.whatsNewPending = true
            Updater.whatsNewJson = JSON.stringify({
                version: "0.1.8", mode: "full", newCount: 1,
                groups: [{ title: "New", items: ["Phones ring from the tray"], more: 0 }], url: ""
            })
            panel.open()
            verify(panel.opened)
            compare(panel.rows.length, 2)
            compare(panel.rows[1].text, "Phones ring from the tray")
            verify(!Updater.whatsNewPending)
        }

        function test_crash_card_update_checks_through_the_updater() {
            Report.crash = "b3af6c6e31db"
            Report.crashState = ""
            Report.crashFixedIn = "0.1.8"
            const button = findButton(card, "Update")
            verify(button)
            verify(button.visible)
            const before = Updater.checkForUpdatesCalls
            button.clicked()
            compare(Updater.checkForUpdatesCalls, before + 1)
        }
    }
}
