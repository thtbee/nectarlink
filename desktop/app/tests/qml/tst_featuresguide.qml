// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink
import "../../qml/pages" as Pages

// The Features guide: Learn more only on cards with more to say, what a card
// needs shown whole, and the Privacy chapter among the tabs.
Item {
    id: root
    width: 1000
    height: 760

    Component { id: guideComponent; Pages.FeaturesGuidePage { width: root.width; height: root.height } }

    TestCase {
        name: "FeaturesGuide"
        when: windowShown

        function init() { AppController.openedGuideDoc = "" }

        function make() {
            const page = createTemporaryObject(guideComponent, root)
            verify(page !== null)
            return page
        }
        function shownTexts(item, into) {
            for (let i = 0; i < item.children.length; i++) {
                const c = item.children[i]
                if (c instanceof Text && c.visible) into.push(c)
                shownTexts(c, into)
            }
            return into
        }
        // The one card of the feature called `name`.
        function card(page, name) {
            page.searchQuery = name
            const feature = page.filteredFeatures.find((f) => f.name === name)
            verify(feature, name)
            return feature
        }

        function test_learn_more_shows_only_with_a_chapter() {
            const page = make()
            for (const [name, id, has] of [["Clipboard", "clipboard", true], ["Command palette", "command_palette", false]]) {
                card(page, name)
                tryVerify(() => findChild(page, "learnMoreButton:" + id) !== null, 1000, name)
                compare(findChild(page, "learnMoreButton:" + id).visible, has, name)
            }
        }

        function test_what_a_card_needs_is_shown_whole() {
            const page = make()
            page.width = 480
            const needs = card(page, "Screen mirroring").needsLabel
            let text = null
            tryVerify(() => (text = shownTexts(page, []).find((t) => t.text === needs)) !== undefined, 1000)
            tryVerify(() => text.width > 0)
            verify(!text.truncated, "not cut off")
            verify(text.lineCount > 1, "goes on in the next line")
        }

        function test_privacy_is_a_tab_with_its_own_chapter() {
            const page = make()
            const keys = page.guideChapters.map((c) => c.key)
            verify(keys.indexOf("privacy") >= 0)
            verify(keys.indexOf("faq") < 0)
            page.openDoc("privacy")
            compare(AppController.openedGuideDoc, "privacy")
        }
    }
}
