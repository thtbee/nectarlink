// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The main window's navigation rail at tall and short heights across every
// theme: the paired phone entry stays visible and reachable down to the
// minimum window height, while middle destinations tighten, go compact, show
// only their icons, and scroll last, with Settings standing below them.
Item {
    id: root
    width: Theme.railWidth
    height: 740

    NavRail {
        id: rail
        anchors.fill: parent
        page: "home"
        currentDeviceIndex: 0
        currentDeviceName: DeviceList.count > 0 && DeviceList.revision >= 0 ? DeviceList.deviceNameAt(0) : ""
        railPinned: []
    }

    SignalSpy { id: pageSpy; target: rail; signalName: "pageSelected" }
    SignalSpy { id: menuSpy; target: rail; signalName: "deviceMenuRequested" }
    SignalSpy { id: pairSpy; target: rail; signalName: "pairRequested" }

    function find(item, name) {
        if (!item) return null
        if (item.objectName === name) return item
        const kids = item.children || []
        for (let i = 0; i < kids.length; i++) {
            const hit = find(kids[i], name)
            if (hit) return hit
        }
        return null
    }

    TestCase {
        name: "NavRail"
        when: windowShown

        // Shorter than the usual minimum: a 1080p screen at 200 %.
        readonly property int shortest: 480

        function init() {
            Preferences.theme = "hive"
            Preferences.colorMode = "dark"
            Preferences.textSize = 100
            Preferences.railDevices = "[]"
            Preferences.resetRailPages()
            DeviceList.clear()
            DeviceList.append({ deviceId: "p1", name: "Xiaomi 15", kind: "phone", online: true })
            DeviceList.revision++
            root.height = 740
            rail.page = "home"
            rail.railPinned = []
            rail.hiddenPages = []
            rail.holdDelayMs = 40
            pageSpy.clear()
            menuSpy.clear()
            pairSpy.clear()
        }

        function cleanup() {
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            Preferences.textSize = 100
            Preferences.railDevices = "[]"
            Preferences.resetRailPages()
        }

        function test_unpinned_phone_stays_visible_at_every_allowed_height_in_all_themes() {
            const themes = ["hive", "bloom", "glass", "graphite", "fluent"]
            const heights = [740, 730, 725, 710, 680, 650, Theme.layout.minWindow[1], shortest]
            const chip = root.find(rail, "railDeviceChip")
            const flick = root.find(rail, "railNavFlick")
            const pair = root.find(rail, "railPairButton")
            verify(chip && flick && pair)

            for (const look of themes) {
                Preferences.theme = look
                for (const h of heights) {
                    root.height = h
                    waitForRendering(rail, 500)
                    verify(chip.visible, look + " at height " + h + ": phone chip stays visible")
                    verify(chip.y >= flick.y + flick.height + 7.5,
                        look + " at height " + h + ": phone chip stays clear of nav flick")
                    verify(chip.y + chip.height <= pair.y,
                        look + " at height " + h + ": phone chip stays above pair button")
                    verify(pair.y + pair.height <= rail.height,
                        look + " at height " + h + ": pair button stays inside rail")
                }
            }
        }

        function test_unpinned_phone_stays_visible_at_largest_text_size() {
            Preferences.textSize = 125
            const chip = root.find(rail, "railDeviceChip")
            const flick = root.find(rail, "railNavFlick")
            const pair = root.find(rail, "railPairButton")
            for (const look of ["hive", "bloom", "glass", "graphite", "fluent"]) {
                Preferences.theme = look
                root.height = Theme.layout.minWindow[1]
                waitForRendering(rail, 500)
                verify(chip.visible, look + " at 125% text and min height")
                verify(chip.y >= flick.y + flick.height + 7.5, look + " chip clear of nav at 125% text")
                verify(chip.y + chip.height <= pair.y, look + " chip above pair at 125% text")
            }
        }

        function test_middle_destinations_compact_then_scroll_and_reveal_selection() {
            const flick = root.find(rail, "railNavFlick")
            const col = root.find(rail, "railNavColumn")
            const settings = root.find(rail, "navItem_settings")
            const home = root.find(rail, "navItem_home")
            verify(flick && col && settings && home)

            // Tall window: full items, no scrolling.
            root.height = 740
            waitForRendering(rail, 500)
            verify(!col.compactItems)
            verify(!flick.overflows)
            compare(flick.contentY, 0)

            // Minimum window height: the icons alone, all of them in sight.
            root.height = Theme.layout.minWindow[1]
            waitForRendering(rail, 500)
            verify(col.iconOnly)
            verify(!flick.overflows)
            compare(settings.implicitHeight, 40)
            verify(!root.find(settings, "navLabel").visible)
            compare(settings.Accessible.name, settings.text, "a screen reader still names it")

            // Shorter still: the pages scroll, and Settings stays below them.
            root.height = shortest
            waitForRendering(rail, 500)
            verify(flick.overflows)
            verify(col.shownPages.indexOf("settings") < 0)
            const pinned = root.find(rail, "navItem_settings")
            const chip = root.find(rail, "railDeviceChip")
            verify(pinned.visible && pinned.y >= flick.y + flick.height)
            verify(pinned.y + pinned.height <= chip.y)
            mouseClick(pinned)
            compare(pageSpy.signalArguments[pageSpy.count - 1][0], "settings")

            // Selecting the last destination brings it into the visible scroll window.
            const guide = root.find(rail, "navItem_guide")
            rail.page = "guide"
            tryVerify(() => guide.y + guide.height <= flick.contentY + flick.height + 0.5)
            verify(guide.y >= flick.contentY - 0.5)

            // Returning to Home scrolls back to the top.
            rail.page = "home"
            tryVerify(() => flick.contentY <= 0.5)

            // Growing the window back clears scrolling.
            root.height = 740
            waitForRendering(rail, 500)
            verify(!flick.overflows)
            compare(flick.contentY, 0)
        }

        function test_pinned_phone_stays_reachable_at_minimum_height() {
            Preferences.railDevices = JSON.stringify(["p1"])
            rail.railPinned = ["p1"]
            const stack = root.find(rail, "railDeviceStack")
            const flick = root.find(rail, "railNavFlick")
            const pair = root.find(rail, "railPairButton")
            verify(stack && flick && pair)

            for (const look of ["hive", "bloom", "glass", "graphite", "fluent"]) {
                Preferences.theme = look
                root.height = Theme.layout.minWindow[1]
                waitForRendering(rail, 500)
                verify(stack.visible, look + " stack visible at min height")
                verify(stack.height >= stack.compactHeight, look + " stack keeps room for a device")
                verify(stack.y >= flick.y + flick.height + 7.5, look + " stack clear of nav flick")
                verify(stack.y + stack.height <= pair.y, look + " stack above pair button")
                compare(stack.itemCount, 1, look + " pinned device stays shown at min height")
            }
        }

        function test_unpinned_phone_chip_stays_clickable_at_minimum_height() {
            root.height = Theme.layout.minWindow[1]
            waitForRendering(rail, 500)
            const chip = root.find(rail, "railDeviceChip")
            const pair = root.find(rail, "railPairButton")
            const home = root.find(rail, "navItem_home")
            mouseClick(chip)
            compare(menuSpy.count, 1)
            mouseClick(pair)
            compare(pairSpy.count, 1)
            mouseClick(home)
            compare(pageSpy.count, 1)
            compare(pageSpy.signalArguments[0][0], "home")
        }

        function test_drag_reorder_auto_scrolls_and_clamps_inside_scrolling_rail() {
            root.height = shortest
            waitForRendering(rail, 500)

            const flick = root.find(rail, "railNavFlick")
            const col = root.find(rail, "railNavColumn")
            const indicator = root.find(rail, "navDropIndicator")
            const chip = root.find(rail, "railDeviceChip")
            const pair = root.find(rail, "railPairButton")
            verify(flick && col && indicator && chip && pair)
            verify(flick.overflows, "rail scrolls in a very short window")
            compare(flick.contentY, 0)

            const x = flick.width / 2
            const notifY = col.pitch * 1 + col.itemHeight / 2

            // Drag Notifications (slot 1) to the bottom edge of the scroll viewport:
            // Flickable auto-scrolls down and clamps the drop indicator above Settings.
            mousePress(flick, x, notifY)
            mouseMove(flick, x, notifY + 14, -1, Qt.LeftButton)
            compare(col.dragFrom, 1)
            verify(indicator.visible)
            mouseMove(flick, x, flick.height - 6, -1, Qt.LeftButton)
            verify(col.autoScrollVelocity > 0, "near bottom edge triggers downward auto-scroll")
            const maxScroll = flick.contentHeight - flick.height
            tryVerify(() => flick.contentY >= maxScroll - 1, 2000, "auto-scroll reaches bottom")
            compare(col.dragTo, col.lastMovable, "drop target clamped above Settings")
            compare(indicator.y, col.lastMovable * col.pitch)
            mouseRelease(flick, x, flick.height - 6)

            tryCompare(col, "shownPages", [
                "home", "messages", "calls", "photos", "apps", "deck", "guide", "notifications"
            ])
            compare(col.dragFrom, -1)
            compare(col.autoScrollVelocity, 0)
            verify(chip.visible, "phone chip stays visible after reorder")
            verify(chip.y >= flick.y + flick.height + 7.5)

            // Drag Notifications (now last movable, slot 7) near the top edge of
            // the viewport: auto-scrolls back up and clamps below Home; dropping
            // down onto the pair button outside the scroll viewport cancels.
            flick.contentY = maxScroll
            waitForRendering(rail, 500)
            const lastMovableViewportY = col.lastMovable * col.pitch + col.itemHeight / 2 - flick.contentY
            mousePress(flick, x, lastMovableViewportY)
            mouseMove(flick, x, lastMovableViewportY - 14, -1, Qt.LeftButton)
            compare(col.dragFrom, col.lastMovable)
            mouseMove(flick, x, 6, -1, Qt.LeftButton)
            verify(col.autoScrollVelocity < 0, "near top edge triggers upward auto-scroll")
            tryVerify(() => flick.contentY <= 1, 2000, "auto-scroll reaches top")
            compare(col.dragTo, 1, "drop target clamped below Home")

            // Release over pairButton (below the scroll area) -> cancels reorder.
            const pairInFlick = flick.mapFromItem(pair, pair.width / 2, pair.height / 2)
            mouseMove(flick, pairInFlick.x, pairInFlick.y, -1, Qt.LeftButton)
            mouseRelease(flick, pairInFlick.x, pairInFlick.y)
            compare(col.dragFrom, -1)
            wait(40)
            compare(col.shownPages, [
                "home", "messages", "calls", "photos", "apps", "deck", "guide", "notifications"
            ], "releasing over pair button cancels without changing order")
        }

        function test_keyboard_reorder_in_scrolling_rail_reveals_moved_item() {
            root.height = shortest
            waitForRendering(rail, 500)

            const flick = root.find(rail, "railNavFlick")
            const col = root.find(rail, "railNavColumn")
            verify(flick && col && flick.overflows)

            // Focus the bottom visible movable item and move it down past the fold.
            const deck = root.find(rail, "navItem_deck")
            verify(deck)
            deck.forceActiveFocus(Qt.TabFocusReason)
            tryVerify(() => deck.y + deck.height <= flick.contentY + flick.height + 0.5)

            keyClick(Qt.Key_Down, Qt.AltModifier)
            tryCompare(col, "shownPages", [
                "home", "notifications", "messages", "calls", "photos", "apps", "guide", "deck"
            ])
            tryVerify(() => {
                const moved = root.find(rail, "navItem_deck")
                return moved !== null && moved.activeFocus
                    && moved.y >= flick.contentY - 0.5
                    && moved.y + moved.height <= flick.contentY + flick.height + 0.5
            })
        }
    }
}
