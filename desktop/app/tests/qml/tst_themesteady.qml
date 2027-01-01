// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Another theme changes how the app looks, not where things are.
Item {
    id: root
    width: 1141
    height: 697

    Component {
        id: pageComponent
        SettingsPage {
            width: root.width
            height: root.height
            active: true
        }
    }

    TestCase {
        name: "ThemeSteady"
        when: windowShown

        function cleanup() {
            Preferences.theme = "bloom"
        }

        function gather(item, wanted, out) {
            for (const child of item.children || []) {
                if (!child.visible)
                    continue
                if (wanted(child))
                    out.push(child)
                gather(child, wanted, out)
            }
            return out
        }

        // Where every visible row and text of `page` starts, by what it says.
        function places(page) {
            const out = {}
            const said = c => typeof c.linesHeight === "number" && c.text.length > 0
            for (const text of gather(page, said, [])) {
                const at = text.mapToItem(page, 0, text.height / 2)
                const key = text.role + " " + text.text
                out[key] = (out[key] || []).concat(at.y)
            }
            return out
        }

        // `within`: a card's own small heading is a pixel lower in Graphite, and adds up.
        function test_nothing_moves_data() {
            return [{ tag: "appearance", last: "Match the screen's refresh rate", within: 1.01 },
                { tag: "general", within: 2.01 }, { tag: "clipboard", within: 3.01 },
                { tag: "files", within: 3.01 }, { tag: "storage", within: 2.01 }]
        }

        function test_nothing_moves(data) {
            const page = createTemporaryObject(pageComponent, root)
            page.currentSection = data.tag
            Preferences.theme = "bloom"
            tryVerify(() => gather(page, c => c.objectName === "rowTexts", []).length > 2)
            wait(300)
            const before = places(page)
            // Below it, Appearance has rows of one theme only.
            const end = data.last ? before["title " + data.last][0] : Infinity
            let compared = 0
            for (const theme of ["graphite", "hive", "glass"]) {
                Preferences.theme = theme
                wait(100)
                const now = places(page)
                for (const key in before) {
                    for (let i = 0; i < before[key].length; i++) {
                        if (before[key][i] > end)
                            continue
                        verify(Math.abs(now[key][i] - before[key][i]) <= data.within,
                            theme + ", " + key + ": " + before[key][i] + " to " + now[key][i])
                        compared++
                    }
                }
            }
            verify(compared > 60)
        }
    }
}
