// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Sidebar page reordering (#1062): drag, press-and-hold, drop indicator,
// pinned Home/Settings, hidden capability pages, keyboard shortcuts, context
// menu, Reorder pages sheet, persistence and reset.
Item {
    id: root
    width: 520
    height: 680

    property string currentPage: "home"

    RailNavList {
        id: nav
        x: 0
        y: 16
        currentPage: root.currentPage
        spacing: 4
        holdDelayMs: 40
        onPageSelected: (key) => root.currentPage = key
    }

    RailPagesSheet {
        id: reorderSheet
    }

    Component {
        id: freshNavComponent
        RailNavList {
            spacing: 4
        }
    }

    Component {
        id: scrolledRailComponent
        Flickable {
            id: box
            x: 160
            y: 16
            width: Theme.railWidth
            height: 220
            clip: true
            contentWidth: width
            contentHeight: innerNav.implicitHeight
            readonly property alias nav: innerNav
            RailNavList {
                id: innerNav
                scrollFlick: box
                spacing: 4
                holdDelayMs: 40
            }
        }
    }

    SignalSpy { id: selectedSpy; target: nav; signalName: "pageSelected" }
    SignalSpy { id: sheetSpy; target: nav; signalName: "reorderSheetRequested" }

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
        name: "RailNavList"
        when: windowShown

        function init() {
            Preferences.resetRailPages()
            Preferences.hiddenRailPages = "[]"
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            nav.compact = false
            nav.hiddenPages = []
            nav.spacing = 4
            nav.holdDelayMs = 40
            root.currentPage = "home"
            reorderSheet.close()
            reorderSheet.hiddenPages = []
            selectedSpy.clear()
            sheetSpy.clear()
            waitForRendering(nav, 500)
        }

        function cleanup() {
            Preferences.resetRailPages()
            Preferences.hiddenRailPages = "[]"
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            nav.compact = false
            nav.hiddenPages = []
            reorderSheet.close()
            reorderSheet.hiddenPages = []
        }

        function test_default_order_pins_home_first_and_settings_last() {
            compare(nav.shownPages, [
                "home", "notifications", "messages", "calls", "photos", "apps", "deck", "guide", "settings"
            ])
            compare(Preferences.railPagesCustom, false)

            const home = root.find(nav, "navItem_home")
            const settings = root.find(nav, "navItem_settings")
            const messages = root.find(nav, "navItem_messages")
            verify(home && settings && messages)
            verify(!home.movable, "Home is pinned first")
            verify(!settings.movable, "Settings is pinned last")
            verify(messages.movable, "middle pages are movable")
            compare(home.y, 0)
            compare(settings.y, (nav.itemCount - 1) * nav.pitch)
        }

        function test_drag_arithmetic_and_clamping() {
            compare(nav.slotDuringDrag(0, 2, 5), 0, "Home never shifts")
            compare(nav.slotDuringDrag(8, 2, 5), 8, "Settings never shifts")
            compare(nav.slotDuringDrag(2, 2, 5), 2, "dragged item keeps its slot")
            compare(nav.slotDuringDrag(3, 2, 5), 2)
            compare(nav.slotDuringDrag(5, 2, 5), 4)
            compare(nav.slotDuringDrag(6, 2, 5), 6)
            compare(nav.slotDuringDrag(1, 4, 1), 2)
            compare(nav.slotDuringDrag(3, 4, 1), 4)

            // Clamped between Home (slot 0) and Settings (slot 8).
            compare(nav.dropIndex(-100), 1)
            compare(nav.dropIndex(0), 1)
            compare(nav.dropIndex(nav.pitch * 3), 3)
            compare(nav.dropIndex(nav.pitch * 20), 7)
        }

        function test_drag_reorders_shows_drop_indicator_and_cancels_outside() {
            const x = nav.width / 2
            const notifY = nav.pitch * 1 + nav.itemHeight / 2
            const callsY = nav.pitch * 3 + nav.itemHeight / 2
            const indicator = root.find(nav, "navDropIndicator")
            const line = root.find(nav, "navDropLine")
            verify(indicator && line)
            verify(!indicator.visible)

            // Drag Notifications (slot 1) down to slot 3 (after Calls).
            mousePress(nav, x, notifY)
            mouseMove(nav, x, notifY + 14, -1, Qt.LeftButton)
            compare(nav.dragFrom, 1)
            verify(indicator.visible, "drop indicator appears while dragging")
            mouseMove(nav, x, callsY, -1, Qt.LeftButton)
            compare(nav.dragTo, 3)
            verify(line.visible, "accent drop line appears when over a new slot")
            mouseRelease(nav, x, callsY)

            tryCompare(nav, "shownPages", [
                "home", "messages", "calls", "notifications", "photos", "apps", "deck", "guide", "settings"
            ])
            verify(Preferences.railPagesCustom)
            verify(!indicator.visible, "drop indicator hides after drop")
            compare(selectedSpy.count, 0, "dragging does not switch pages")

            // Dragging far outside cancels without moving.
            waitForRendering(nav, 500)
            mousePress(nav, x, notifY)
            mouseMove(nav, x, notifY + 14, -1, Qt.LeftButton)
            mouseMove(nav, 260, callsY, -1, Qt.LeftButton)
            mouseRelease(nav, 260, callsY)
            compare(nav.dragFrom, -1)
            wait(40)
            compare(nav.shownPages, [
                "home", "messages", "calls", "notifications", "photos", "apps", "deck", "guide", "settings"
            ], "releasing outside keeps the order")

            // Dragging above Home clamps to slot 1 (Home stays first).
            const photosY = nav.pitch * 4 + nav.itemHeight / 2
            mousePress(nav, x, photosY)
            mouseMove(nav, x, photosY - 14, -1, Qt.LeftButton)
            mouseMove(nav, x, -40, -1, Qt.LeftButton)
            compare(nav.dragTo, 1, "clamped below Home")
            mouseRelease(nav, x, 10)
            tryCompare(nav, "shownPages", [
                "home", "photos", "messages", "calls", "notifications", "apps", "deck", "guide", "settings"
            ])
        }

        function test_press_and_hold_lifts_and_reorders() {
            const x = nav.width / 2
            const messagesY = nav.pitch * 2 + nav.itemHeight / 2
            const notifY = nav.pitch * 1 + nav.itemHeight / 2

            mousePress(nav, x, messagesY)
            // Hold without moving past threshold: button lifts on timer.
            tryCompare(nav, "dragFrom", 2, 500)
            const liftedItem = root.find(nav, "navItem_messages")
            verify(liftedItem && liftedItem.lifted)
            mouseMove(nav, x, notifY, -1, Qt.LeftButton)
            compare(nav.dragTo, 1)
            mouseRelease(nav, x, notifY)

            tryCompare(nav, "shownPages", [
                "home", "messages", "notifications", "calls", "photos", "apps", "deck", "guide", "settings"
            ])
            compare(selectedSpy.count, 0, "press-and-hold drag does not navigate")
        }

        function test_pinned_items_cannot_be_dragged() {
            const x = nav.width / 2
            const homeY = nav.itemHeight / 2
            mousePress(nav, x, homeY)
            mouseMove(nav, x, nav.pitch * 3, -1, Qt.LeftButton)
            compare(nav.dragFrom, -1, "Home never enters drag mode")
            mouseRelease(nav, x, nav.pitch * 3)
            wait(40)
            compare(nav.shownPages[0], "home")
            compare(nav.shownPages[nav.shownPages.length - 1], "settings")
        }

        function test_keyboard_reorders_and_keeps_focus() {
            const messages = root.find(nav, "navItem_messages")
            verify(messages)
            messages.forceActiveFocus(Qt.TabFocusReason)

            // Plain arrows do not reorder.
            keyClick(Qt.Key_Up)
            compare(nav.shownPages[2], "messages")

            // Alt+Up moves Messages above Notifications and keeps focus on Messages.
            keyClick(Qt.Key_Up, Qt.AltModifier)
            tryCompare(nav, "shownPages", [
                "home", "messages", "notifications", "calls", "photos", "apps", "deck", "guide", "settings"
            ])
            tryVerify(() => {
                const moved = root.find(nav, "navItem_messages")
                return moved !== null && moved.activeFocus
            })

            // Already first movable: Alt+Up does not cross Home.
            keyClick(Qt.Key_Up, Qt.AltModifier)
            wait(40)
            compare(nav.shownPages[0], "home")
            compare(nav.shownPages[1], "messages")

            // Ctrl+Shift+Down also moves it back down (matching RailDeviceStack).
            keyClick(Qt.Key_Down, Qt.ControlModifier | Qt.ShiftModifier)
            tryCompare(nav, "shownPages", [
                "home", "notifications", "messages", "calls", "photos", "apps", "deck", "guide", "settings"
            ])
            compare(Preferences.railPagesCustom, false, "moving back clears custom state")

            // Pinned Home ignores Alt+Down.
            root.find(nav, "navItem_home").forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Down, Qt.AltModifier)
            wait(40)
            compare(nav.shownPages[0], "home")
        }

        function test_persists_across_instances_themes_and_compact_mode() {
            Preferences.moveRailPage("photos", 0)
            compare(Preferences.railPagesCustom, true)

            const second = createTemporaryObject(freshNavComponent, root)
            verify(second !== null)
            compare(second.shownPages, [
                "home", "photos", "notifications", "messages", "calls", "apps", "deck", "guide", "settings"
            ], "new instance restores saved order")

            for (const look of ["hive", "bloom", "glass", "graphite", "fluent"]) {
                Preferences.theme = look
                for (const compactMode of [false, true]) {
                    second.compact = compactMode
                    waitForRendering(second, 500)
                    compare(second.shownPages[1], "photos", look + " compact=" + compactMode)
                    const photosItem = root.find(second, "navItem_photos")
                    const settingsItem = root.find(second, "navItem_settings")
                    verify(photosItem && settingsItem)
                    compare(photosItem.y, second.pitch)
                    compare(settingsItem.y, (second.itemCount - 1) * second.pitch)
                }
            }
        }

        function test_hidden_pages_by_capability_preserve_order() {
            nav.hiddenPages = ["calls", "deck"]
            waitForRendering(nav, 500)
            compare(nav.shownPages, [
                "home", "notifications", "messages", "photos", "apps", "guide", "settings"
            ])

            // Move Messages (visible movable 1) down past Photos (visible movable 2).
            nav.movePageToVisible("messages", 2)
            compare(nav.shownPages, [
                "home", "notifications", "photos", "messages", "apps", "guide", "settings"
            ])

            // When hidden pages return, Calls and Deck stayed in their relative places.
            nav.hiddenPages = []
            waitForRendering(nav, 500)
            compare(nav.shownPages, [
                "home", "notifications", "calls", "photos", "messages", "apps", "deck", "guide", "settings"
            ])
        }

        function test_context_menu_and_reset() {
            compare(nav.menuEntries("home").map(e => e.key), ["reorder"])
            compare(nav.menuEntries("notifications").map(e => e.key), ["down", undefined, "reorder"])
            compare(nav.menuEntries("messages").map(e => e.key), ["up", "down", undefined, "reorder"])
            compare(nav.menuEntries("guide").map(e => e.key), ["up", undefined, "reorder"])

            nav.act("down", "notifications")
            tryCompare(nav, "shownPages", [
                "home", "messages", "notifications", "calls", "photos", "apps", "deck", "guide", "settings"
            ])
            compare(nav.menuEntries("home").map(e => e.key), ["reorder", "reset"])

            nav.act("reorder", "home")
            compare(sheetSpy.count, 1)

            nav.act("reset", "home")
            tryCompare(Preferences, "railPagesCustom", false)
            compare(nav.shownPages, [
                "home", "notifications", "messages", "calls", "photos", "apps", "deck", "guide", "settings"
            ])
        }

        function test_reorder_sheet_moves_pages_and_resets() {
            reorderSheet.open()
            waitForRendering(reorderSheet, 500)

            const resetBtn = root.find(reorderSheet, "railPagesResetBtn")
            verify(resetBtn !== null)
            verify(!resetBtn.enabled, "Reset order disabled when already default")

            // Home and Settings have no Move buttons.
            const homeUp = root.find(reorderSheet, "railPageUp_home")
            const settingsDown = root.find(reorderSheet, "railPageDown_settings")
            verify(homeUp && !homeUp.enabled)
            verify(settingsDown && !settingsDown.enabled)

            // Move Photos up twice using the sheet buttons.
            const photosUp = root.find(reorderSheet, "railPageUp_photos")
            verify(photosUp && photosUp.enabled)
            mouseClick(photosUp)
            tryCompare(nav, "shownPages", [
                "home", "notifications", "messages", "photos", "calls", "apps", "deck", "guide", "settings"
            ])
            verify(resetBtn.enabled, "Reset order enabled after reordering")

            // Reset order puts everything back.
            mouseClick(resetBtn)
            tryCompare(Preferences, "railPagesCustom", false)
            compare(nav.shownPages, [
                "home", "notifications", "messages", "calls", "photos", "apps", "deck", "guide", "settings"
            ])
            verify(!resetBtn.enabled)
        }

        // Without its rows it would be an empty card that shrinks as it fades.
        function test_the_sheet_has_its_rows_until_its_gone() {
            reorderSheet.open()
            tryVerify(() => !reorderSheet.moving, 2000)
            const card = findChild(reorderSheet, "sheetCard")
            const tall = card.height
            reorderSheet.close()
            verify(reorderSheet.visible && root.find(reorderSheet, "railPageRow_deck"))
            compare(card.height, tall)
            tryVerify(() => !reorderSheet.visible && !root.find(reorderSheet, "railPageRow_deck"), 2000)
        }

        function test_sheet_hides_and_shows_pages_but_not_home_or_settings() {
            reorderSheet.open()
            waitForRendering(reorderSheet, 500)

            // Home and Settings can't be hidden: they have no switch.
            const homeSwitch = root.find(reorderSheet, "railPageShown_home")
            const settingsSwitch = root.find(reorderSheet, "railPageShown_settings")
            verify(!homeSwitch || !homeSwitch.visible, "Home has no visible switch")
            verify(!settingsSwitch || !settingsSwitch.visible, "Settings has no visible switch")

            // Every other page has one, on while it shows in the sidebar.
            const deckSwitch = root.find(reorderSheet, "railPageShown_deck")
            verify(deckSwitch && deckSwitch.visible && deckSwitch.checked)
            compare(deckSwitch.label, "Show Deck in the sidebar")
            deckSwitch.toggled(false)
            compare(JSON.parse(Preferences.hiddenRailPages), ["deck"])
            tryCompare(deckSwitch, "checked", false)

            // A hidden page keeps its row and its place, so it can come back.
            const deckRow = root.find(reorderSheet, "railPageRow_deck")
            verify(deckRow && deckRow.hiddenByUser)
            compare(reorderSheet.shownPages, [
                "home", "notifications", "messages", "calls", "photos", "apps", "deck", "guide", "settings"
            ])

            // The rail leaves it out, and the order of the rest stays.
            nav.hiddenPages = JSON.parse(Preferences.hiddenRailPages)
            tryCompare(nav, "shownPages", [
                "home", "notifications", "messages", "calls", "photos", "apps", "guide", "settings"
            ])

            deckSwitch.toggled(true)
            compare(JSON.parse(Preferences.hiddenRailPages), [])
            tryCompare(deckSwitch, "checked", true)
            verify(!deckRow.hiddenByUser)
        }

        function test_hiding_the_page_on_show_goes_home() {
            root.currentPage = "photos"
            selectedSpy.clear()
            nav.hiddenPages = ["deck"]
            compare(selectedSpy.count, 0, "hiding another page stays put")
            nav.hiddenPages = ["photos", "deck"]
            compare(selectedSpy.count, 1)
            compare(selectedSpy.signalArguments[0][0], "home")
            compare(root.currentPage, "home")

            // Opened later from the Command Palette or a link, it stays open.
            selectedSpy.clear()
            root.currentPage = "photos"
            waitForRendering(nav, 500)
            compare(selectedSpy.count, 0)
            compare(root.currentPage, "photos")
        }

        function test_model_rebuild_mid_drag_clears_drag_state() {
            const box = createTemporaryObject(scrolledRailComponent, root)
            verify(box && box.nav)
            const sNav = box.nav
            waitForRendering(sNav, 500)

            const x = sNav.width / 2
            const notifY = sNav.pitch * 1 + sNav.itemHeight / 2
            const edgeY = box.height - 8
            const indicator = root.find(sNav, "navDropIndicator")
            verify(indicator)

            mousePress(box, x, notifY)
            mouseMove(box, x, notifY + 14, -1, Qt.LeftButton)
            mouseMove(box, x, edgeY, -1, Qt.LeftButton)
            compare(sNav.dragFrom, 1)
            verify(sNav.autoScrollVelocity > 0, "edge drag activates auto-scroll")
            verify(indicator.visible)

            // Rebuilding shownPages mid-drag destroys the old delegate; drag state and auto-scroll must reset cleanly.
            sNav.hiddenPages = ["calls"]
            compare(sNav.dragFrom, -1)
            compare(sNav.autoScrollVelocity, 0)
            verify(!indicator.visible)
            const rebuilt = root.find(sNav, "navItem_notifications")
            verify(rebuilt && !rebuilt.lifted)

            mouseRelease(box, x, edgeY)
            compare(sNav.dragFrom, -1)
        }
    }
}
