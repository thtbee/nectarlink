// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Settings › Appearance › Reduce motion (#1605): System, On or Off, System
// by default, saved to Preferences.reduceMotion and findable by searching.
Item {
    id: root
    width: 1100
    height: 800

    Component {
        id: pageComponent
        SettingsPage {
            width: root.width
            height: root.height
            active: true
        }
    }

    TestCase {
        name: "ReduceMotion"
        when: windowShown

        function makePage() {
            const page = createTemporaryObject(pageComponent, root)
            verify(page, "SettingsPage loads")
            page.showSection("appearance")
            tryVerify(() => page.sectionItem("appearance").loaded, 5000, "Appearance builds")
            waitForPolish(page)
            return page
        }

        function init() {
            Preferences.reduceMotion = "system"
            Preferences.settingsLayout = "sidebar"
        }

        function cleanup() {
            Preferences.reduceMotion = "system"
            Preferences.settingsLayout = "sidebar"
        }

        function test_row_offers_system_on_and_off_with_system_first() {
            const page = makePage()
            const row = page.findRow("appearance", "reduce-motion")
            verify(row !== null, "Reduce motion row is in Appearance")
            verify(row.visible)
            compare(row.title, "Reduce motion")
            compare(row.newKey, "reduce-motion")
            verify(row.description.length > 0)
            const choice = findChild(row, "reduceMotionChoice")
            verify(choice !== null, "the row has its three-way choice")
            compare(choice.options.map((o) => o.value), ["system", "on", "off"])
            compare(choice.value, "system")
        }

        function test_picking_sets_the_preference() {
            const page = makePage()
            const choice = findChild(page.findRow("appearance", "reduce-motion"), "reduceMotionChoice")
            choice.picked("on")
            compare(Preferences.reduceMotion, "on")
            compare(choice.value, "on")
            choice.picked("off")
            compare(Preferences.reduceMotion, "off")
            choice.picked("system")
            compare(Preferences.reduceMotion, "system")
        }

        function test_search_finds_it_by_animations() {
            const page = makePage()
            const row = page.findRow("appearance", "reduce-motion")
            page.searchQuery = "reduce motion"
            verify(page.searchResults.some((r) => r.section === "appearance" && r.item === row),
                   "found by its title")
            page.searchQuery = "animations"
            verify(page.searchResults.some((r) => r.section === "appearance" && r.item === row),
                   "found by its keywords")
        }
    }
}
