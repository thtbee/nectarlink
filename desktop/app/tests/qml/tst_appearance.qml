// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The theme and the walkthrough reach the Appearance singleton, which holds
// what AppController held for how the system looks: Theme follows
// Appearance.reduceMotion and Appearance.systemDark, and Recheck asks
// Appearance whether notifications show.
Item {
    id: root
    width: 800
    height: 600

    // Every property WalkthroughOptionalStep reads from its walkthrough.
    Item {
        id: fakeWalkthrough
        property int step: 5
        property string doctorSummaryLabel: ""
    }
    WalkthroughOptionalStep { id: optional; width: 600; walkthrough: fakeWalkthrough }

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
        name: "Appearance"
        when: windowShown

        function cleanup() {
            Appearance.reduceMotion = true
            Appearance.systemDark = false
            Preferences.colorMode = "light"
        }

        function test_theme_follows_the_system_through_appearance() {
            verify(Theme.reduceMotion)
            Appearance.reduceMotion = false
            verify(!Theme.reduceMotion)
            Preferences.colorMode = "system"
            verify(!Theme.dark)
            Appearance.systemDark = true
            verify(Theme.dark)
        }

        function test_recheck_asks_appearance() {
            const button = findButton(optional, "Recheck")
            verify(button)
            const before = Appearance.refreshToastsEnabledCalls
            button.clicked()
            compare(Appearance.refreshToastsEnabledCalls, before + 1)
        }
    }
}
