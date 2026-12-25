// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Settings, Clipboard on a Mac: a card says when macOS keeps NectarLink from
// reading the clipboard, with a button to where that's changed.
Item {
    id: root
    width: 640
    height: 480

    Item {
        id: fakePage
        property bool onMac: true
        property bool active: true
    }

    Component {
        id: cardComponent
        ClipboardAccessCard {
            width: 600
            page: fakePage
        }
    }

    TestCase {
        name: "ClipboardAccess"
        when: windowShown

        function cleanup() {
            AppController.clipboardBlockedForTest = false
            fakePage.onMac = true
            fakePage.active = true
        }

        function test_shows_only_while_macos_blocks_the_clipboard() {
            let card = createTemporaryObject(cardComponent, root)
            verify(!card.visible)

            AppController.clipboardBlockedForTest = true
            card = createTemporaryObject(cardComponent, root)
            verify(card.visible)
            const before = AppController.openClipboardSettingsCalls
            findChild(card, "clipboardAccessAllowButton").clicked()
            compare(AppController.openClipboardSettingsCalls, before + 1)

            // Allowed meanwhile: gone when the page is back in front.
            AppController.clipboardBlockedForTest = false
            fakePage.active = false
            fakePage.active = true
            verify(!card.visible)
        }

        function test_never_shows_elsewhere() {
            fakePage.onMac = false
            AppController.clipboardBlockedForTest = true
            const card = createTemporaryObject(cardComponent, root)
            verify(!card.visible)
        }
    }
}
