// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Continuity Camera's paste prompt reaches the HomeDiscovery singleton,
// which holds what AppController held for Home's phone summary, the rail's
// badges, Continuity Camera and LocalSend: the sheet opens on its prompt,
// shows its title and answers through it.
Item {
    id: root
    width: 800
    height: 600

    MainContinuityPasteSheet { id: sheet }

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

    function findText(item, text) {
        if (item.text === text && item.clicked === undefined)
            return item
        for (let i = 0; i < item.children.length; i++) {
            const found = findText(item.children[i], text)
            if (found)
                return found
        }
        return null
    }

    TestCase {
        name: "HomeDiscovery"
        when: windowShown

        function init() {
            HomeDiscovery.calls = []
            HomeDiscovery.continuityPastePromptVisible = false
            HomeDiscovery.continuityPastePromptTitle = ""
        }

        function test_the_paste_prompt_opens_and_answers_through_home_discovery() {
            verify(!sheet.opened)
            HomeDiscovery.continuityPastePromptTitle = "Photo from Pixel 9"
            HomeDiscovery.continuityPastePromptVisible = true
            verify(sheet.opened)
            verify(findText(sheet, "Photo from Pixel 9"))
            const paste = findButton(sheet, qsTranslate("MainWindow", "Paste into active window"))
            verify(paste)
            paste.clicked()
            compare(HomeDiscovery.calls, ["confirmContinuityPaste"])
            verify(!sheet.opened)
        }
    }
}
