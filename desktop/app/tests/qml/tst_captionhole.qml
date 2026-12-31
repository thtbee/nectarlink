// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The main window drags by its top 48 px (NativeWindow's captionHeight, the top
// bar). Window-level overlays can reach up there in a short window: a tall
// sheet's card starts 24 px from the top, the device menu's 18 px. Their cards
// are caption holes, so a press on them is theirs, not a window move; the scrim
// and the empty top bar still drag.
Item {
    id: root
    width: 640
    height: 480

    // Stands in for NativeWindow: the same hole list, and on Windows the same
    // WM_NCHITTEST order (native_window.cpp hitTest, past the resize border):
    // maximize button, below the band, a visible hole under the point, else drag.
    component FakeWindow: QtObject {
        property real captionHeight: Theme.topBarHeight
        property var holes: []
        function addCaptionHole(item) {
            if (holes.indexOf(item) < 0)
                holes = holes.concat([item])
        }
        function removeCaptionHole(item) {
            holes = holes.filter(h => h !== item)
        }
        function hit(x, y) {
            if (y >= captionHeight)
                return "client"
            for (const h of holes) {
                if (!h.visible)
                    continue
                const r = h.mapToItem(null, 0, 0, h.width, h.height)
                if (x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height)
                    return "client"
            }
            return "caption"
        }
    }

    FakeWindow { id: fake }
    FakeWindow { id: other }

    Component {
        id: tallSheet
        Sheet {
            cardWidth: 420
            Item { width: 10; height: 2000 }
        }
    }
    Component {
        id: bareHole
        CaptionHole {}
    }
    Component {
        id: deviceMenu
        DeviceMenu { pinned: [] }
    }
    Component {
        id: contextMenu
        ContextMenu {}
    }
    Component {
        id: commandPalette
        CommandPalette { visible: false }
    }
    Component {
        id: card
        Rectangle { width: 100; height: 40 }
    }

    TestCase {
        name: "CaptionHole"
        when: windowShown

        function holeOf(overlay) {
            for (let i = 0; i < overlay.resources.length; ++i) {
                if (overlay.resources[i].objectName === "captionHole")
                    return overlay.resources[i]
            }
            return null
        }

        function init() {
            fake.holes = []
            other.holes = []
        }

        function test_registers_and_follows_window() {
            const target = createTemporaryObject(card, root)
            const hole = createTemporaryObject(bareHole, root, { target: target, window: fake })
            compare(fake.holes.length, 1)
            verify(fake.holes[0] === target)
            hole.window = other
            compare(fake.holes.length, 0, "the old window lets go")
            compare(other.holes.length, 1)
            hole.destroy()
            tryVerify(() => other.holes.length === 0, 5000, "destroyed: the window lets go")
        }

        function test_plain_window_is_left_alone() {
            // A plain Window (the mirror window) has no drag band: nothing to call.
            const target = createTemporaryObject(card, root)
            const hole = createTemporaryObject(bareHole, root, { target: target })
            verify(hole.window === target.Window.window, "defaults to the item's own window")
            verify(typeof hole.window.addCaptionHole !== "function")
        }

        function test_tall_sheet_card_is_not_a_drag_handle() {
            const sheet = createTemporaryObject(tallSheet, root)
            const hole = holeOf(sheet)
            verify(hole, "Sheet has a caption hole")
            const sheetCard = findChild(sheet, "sheetCard")
            verify(hole.target === sheetCard)
            hole.window = fake
            verify(fake.holes[0] === sheetCard)

            // Closed: the whole band drags, as before.
            compare(fake.hit(320, 30), "caption")

            sheet.open()
            tryCompare(sheetCard, "opacity", 1)
            const top = sheetCard.mapToItem(null, 0, 0).y
            verify(top < Theme.topBarHeight, "a tall sheet reaches the band (top " + top + ")")
            compare(fake.hit(320, top + 6), "client", "the card's title row is the sheet's")
            compare(fake.hit(10, top + 6), "caption", "the scrim beside the card still drags")
            compare(fake.hit(320, 80), "client")

            sheet.close()
            tryVerify(() => !sheet.visible)
            compare(fake.hit(320, top + 6), "caption", "closed again: drag")
        }

        function test_device_menu_card_is_a_hole() {
            const menu = createTemporaryObject(deviceMenu, root)
            const hole = holeOf(menu)
            verify(hole)
            verify(hole.target === findChild(menu, "deviceMenuCard"))
        }

        function test_context_menu_card_is_a_hole() {
            const menu = createTemporaryObject(contextMenu, root)
            const hole = holeOf(menu)
            verify(hole)
            verify(hole.target === findChild(menu, "contextMenuCard"))
        }

        function test_command_palette_card_is_a_hole() {
            const palette = createTemporaryObject(commandPalette, root)
            const hole = holeOf(palette)
            verify(hole)
            verify(hole.target === findChild(palette, "commandPaletteCard"))
        }
    }
}
