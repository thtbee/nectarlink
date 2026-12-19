// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// The main window's pages: going back to a page soon finds the same page,
// only the shown one is active, the switch crossfades (opacity and a small
// rise, no scale), a page not built yet is built a frame after the click
// while the old one stays on screen, and Settings and Home can be built
// ahead in idle time. A page left for a while is unloaded, unless it's kept
// or busy, and comes back with its scroll and state.
Item {
    id: root
    width: 640
    height: 480

    PageHost {
        id: host
        anchors.fill: parent
        live: false
        current: "home"
        preloadDelay: 60000
        sourceFor: key => Qt.resolvedUrl("pagehost/StubPage.qml")
        property var loadedKeys: []
        property var unloadedKeys: []
        onPageLoaded: (key, item) => loadedKeys = loadedKeys.concat([key])
        onPageUnloaded: (key) => unloadedKeys = unloadedKeys.concat([key])
    }

    TestCase {
        name: "PageHost"
        when: windowShown

        function init() {
            AppController.reduceMotion = false
            host.preload = []
            host.preloadDelay = 60000
            host.keep = []
            host.unloadDelay = 0
            host.enterDuration = 200
            host.exitDuration = 100
            host.current = "home"
            host.loadedKeys = []
            host.unloadedKeys = []
            host.live = true
            tryVerify(() => host.currentItem !== null, 2000, "the first page is built")
        }
        function cleanup() {
            host.live = false
            AppController.reduceMotion = true
        }

        function slotOf(item) { return item.parent }
        function settle(item) {
            tryCompare(slotOf(item), "opacity", 1, 2000)
            tryCompare(slotOf(item), "shift", 0, 2000)
        }
        function go(key) {
            host.current = key
            tryVerify(() => host.currentItem !== null && host.itemFor(key) === host.currentItem, 2000,
                      key + " is shown")
            return host.currentItem
        }

        function test_the_first_page_appears_as_it_is() {
            const home = host.currentItem
            verify(home.active)
            verify(home.visible)
            compare(slotOf(home).opacity, 1, "no fade on the window's first page")
            compare(slotOf(home).shift, 0)
            compare(host.loadedKeys, ["home"])
        }

        function test_going_back_finds_the_same_page() {
            const home = host.currentItem
            const settings = go("settings")
            verify(settings !== home)
            verify(!home.active, "the page left is no longer active")
            verify(settings.active)
            settle(settings)
            const again = go("home")
            verify(again === home, "the same page, not a new one")
            verify(home.active)
            verify(!settings.active)
            compare(host.loadedKeys, ["home", "settings"], "each page is built once")
            compare(home.activations, 1, "active again once")
            compare(home.deactivations, 1)
        }

        function test_only_the_current_page_shows_once_settled() {
            const home = host.currentItem
            const settings = go("settings")
            settle(settings)
            tryVerify(() => !home.visible, 2000, "the old page hides once it has faded out")
            verify(settings.visible)
            go("home")
            settle(home)
            tryVerify(() => !settings.visible, 2000)
            verify(home.visible)
        }

        function test_a_new_page_waits_a_frame_with_the_old_one_on_screen() {
            const home = host.currentItem
            host.current = "messages"
            compare(host.itemFor("messages"), null, "not built in the click itself")
            compare(host.currentItem, null)
            verify(home.visible, "the old page stays on screen meanwhile")
            verify(!home.active, "but it's no longer active")
            tryVerify(() => host.itemFor("messages") !== null, 2000, "built after a frame")
            verify(host.currentItem === host.itemFor("messages"))
        }

        function test_the_new_page_fades_in_and_rises_without_scaling() {
            const home = host.currentItem
            // Slowed down, so a busy test machine still sees it mid-way.
            host.enterDuration = 1500
            host.exitDuration = 750
            host.current = "photos"
            tryVerify(() => host.itemFor("photos") !== null, 2000)
            const slot = slotOf(host.itemFor("photos"))
            verify(slot.opacity < 1, "starts faded")
            verify(slot.shift > 0 && slot.shift <= 8, "and a few pixels low")
            compare(slot.scale, 1, "never scaled: text stays sharp")
            verify(home.visible, "the old page crossfades out under it")
            tryCompare(slot, "opacity", 1, 5000)
            tryCompare(slot, "shift", 0, 5000)
            tryVerify(() => !home.visible, 5000)
        }

        function test_reduced_motion_fades_without_moving() {
            AppController.reduceMotion = true
            host.current = "calls"
            tryVerify(() => host.itemFor("calls") !== null, 2000)
            const slot = slotOf(host.itemFor("calls"))
            compare(slot.shift, 0, "no movement")
            tryCompare(slot, "opacity", 1, 2000)
        }

        function test_switching_back_mid_fade_ends_on_the_right_page() {
            const home = host.currentItem
            const deck = go("deck")
            settle(deck)
            host.current = "home"
            host.current = "deck"
            host.current = "home"
            settle(home)
            verify(home.active && home.visible)
            tryVerify(() => !deck.visible, 2000)
            verify(!deck.active)
            verify(host.currentItem === home)
        }

        function test_leaving_live_drops_every_page() {
            go("settings")
            compare(host.keptKeys().length, 2)
            host.live = false
            compare(host.keptKeys().length, 0)
            compare(host.currentItem, null)
            host.live = true
            verify(host.currentItem !== null, "built at once: nothing to fade from")
            compare(slotOf(host.currentItem).opacity, 1)
        }

        function test_preload_sleeps_until_attached_to_a_shown_window() {
            const timer = findChild(host, "pagePreloadTimer")
            host.preload = ["settings"]
            host._schedulePreload()
            verify(timer.running)
            try {
                host.parent = null
                tryCompare(host, "_windowShown", false)
                verify(!timer.running)
                host._preloadNext()
                verify(!timer.running)
            } finally {
                host.parent = root
            }
            tryCompare(timer, "running", true)
        }

        function test_preloads_build_inactive_and_hidden() {
            host.preloadDelay = 20
            host.preload = ["settings", "home"]
            go("guide")
            tryVerify(() => host.itemFor("settings") !== null, 3000, "Settings is built ahead")
            const settings = host.itemFor("settings")
            verify(!settings.builtActive, "built inactive, so it starts nothing")
            verify(!settings.active)
            verify(!settings.visible)
            const shown = go("settings")
            verify(shown === settings, "the visit uses the page built ahead")
            verify(settings.active)
            compare(host.loadedKeys.filter(k => k === "settings").length, 1)
        }

        function test_a_page_left_is_unloaded_after_a_while() {
            host.unloadDelay = 150
            host.keep = ["home"]
            const settings = go("settings")
            settle(settings)
            go("home")
            tryVerify(() => host.unloadedKeys.length === 1, 3000, "unloaded")
            compare(host.unloadedKeys, ["settings"])
            compare(host.itemFor("settings"), null)
            compare(host.keptKeys(), ["home"])
        }

        function test_kept_and_current_pages_stay() {
            host.unloadDelay = 100
            host.keep = ["home"]
            const settings = go("settings")
            settle(settings)
            wait(400)
            compare(host.unloadedKeys, [], "neither Home (kept) nor the page on screen")
            verify(host.itemFor("home") !== null)
            verify(host.currentItem === settings)
        }

        function test_going_back_soon_keeps_the_page() {
            host.unloadDelay = 1500
            const deck = go("deck")
            settle(deck)
            go("home")
            wait(300)
            verify(go("deck") === deck, "back within the delay: the same page")
            tryVerify(() => host.unloadedKeys.length === 1, 4000, "Home, left for longer, is unloaded")
            compare(host.unloadedKeys, ["home"])
            verify(host.currentItem === deck)
        }

        function test_an_unloaded_page_comes_back_where_it_was() {
            host.unloadDelay = 100
            host.keep = ["home"]
            const settings = go("settings")
            settle(settings)
            settings.note = "half written"
            settings.flick.contentY = 1200
            go("home")
            tryVerify(() => host.unloadedKeys.length === 1, 3000, "unloaded")
            const again = go("settings")
            verify(again !== settings, "built again")
            compare(again.restoredWith, { note: "half written" })
            compare(again.note, "half written")
            tryCompare(again.flick, "contentY", 1200, 2000)
            compare(host.loadedKeys.filter(k => k === "settings").length, 2)
        }

        function test_a_busy_page_stays_until_it_is_done() {
            host.unloadDelay = 100
            host.keep = ["home"]
            const calls = go("calls")
            settle(calls)
            calls.busy = true
            go("home")
            wait(500)
            compare(host.unloadedKeys, [])
            verify(host.itemFor("calls") === calls)
            calls.busy = false
            tryVerify(() => host.unloadedKeys.length === 1, 3000, "unloaded")
            compare(host.unloadedKeys, ["calls"])
        }

        function test_an_open_sheet_keeps_its_page() {
            host.unloadDelay = 100
            host.keep = ["home"]
            const apps = go("apps")
            settle(apps)
            apps.sheet.open()
            compare(slotOf(apps).openSheets, 1)
            go("home")
            wait(500)
            compare(host.unloadedKeys, [], "the sheet and what's in it stay")
            verify(host.itemFor("apps") === apps)
            apps.sheet.close()
            compare(slotOf(apps).openSheets, 0)
            tryVerify(() => host.unloadedKeys.length === 1, 3000, "unloaded once the sheet is closed")
        }

        function test_a_page_built_ahead_but_never_shown_stays() {
            host.unloadDelay = 100
            host.keep = ["home"]
            host.preloadDelay = 20
            host.preload = ["settings"]
            go("guide")
            tryVerify(() => host.itemFor("settings") !== null, 3000)
            go("home")
            tryVerify(() => host.unloadedKeys.length === 1, 3000, "unloaded")
            compare(host.unloadedKeys, ["guide"])
            verify(host.itemFor("settings") !== null, "still ready for its first visit")
        }

        function test_a_visited_page_is_not_built_ahead_again() {
            host.unloadDelay = 100
            host.keep = ["home"]
            host.preload = ["settings"]
            const settings = go("settings")
            settle(settings)
            go("home")
            tryVerify(() => host.unloadedKeys.length === 1, 3000, "unloaded")
            host.preloadDelay = 20
            host._schedulePreload()
            wait(300)
            compare(host.itemFor("settings"), null)
            compare(host.keptKeys(), ["home"])
        }
    }
}
