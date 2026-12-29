// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The main window's pages are kept alive while it's open: going back to a
// page finds the same page, only the shown one is active, the switch
// crossfades (opacity only: nothing moves or scales), a page not built yet is
// built a frame after the click while the old one stays on screen, and
// Settings and Home can be built ahead in idle time.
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
        sourceFor: key => Qt.resolvedUrl(key === "big" ? "pagehost/BigPage.qml" : "pagehost/StubPage.qml")
        property var loadedKeys: []
        onPageLoaded: (key, item) => loadedKeys = loadedKeys.concat([key])
        property var marks: []
        mark: (phase, pages) => marks = marks.concat([pages.length > 0 ? phase + " " + pages : phase])
    }

    TestCase {
        name: "PageHost"
        when: windowShown

        function init() {
            Appearance.reduceMotion = false
            host.preload = []
            host.preloadDelay = 60000
            host.unload = []
            host.unloadDelay = 60000
            host.enterDuration = 200
            host.exitDuration = 100
            host.current = "home"
            host.loadedKeys = []
            host.live = true
            tryVerify(() => host.currentItem !== null, 2000, "the first page is built")
        }
        function cleanup() {
            host.live = false
            Appearance.reduceMotion = true
        }

        function slotOf(item) { return item.parent }
        function settle(item) {
            tryCompare(slotOf(item), "opacity", 1, 2000)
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

        function test_the_new_page_fades_in_without_moving_or_scaling() {
            const home = host.currentItem
            // Slowed down, so a busy test machine still sees it mid-way.
            host.enterDuration = 1500
            host.exitDuration = 750
            host.current = "photos"
            tryVerify(() => host.itemFor("photos") !== null, 2000)
            const slot = slotOf(host.itemFor("photos"))
            verify(slot.opacity < 1, "starts faded")
            const at = slot.mapToItem(host, 0, 0)
            compare([at.x, at.y], [0, 0], "in its place from the start: text stays on whole pixels")
            compare(slot.scale, 1, "never scaled: text stays sharp")
            verify(home.visible, "the old page crossfades out under it")
            tryCompare(slot, "opacity", 1, 5000)
            tryVerify(() => !home.visible, 5000)
        }

        // Qt's renderer leaves out what's under 0.001: at 0 the frame that's
        // waited for would draw nothing of the new page, and all its work would
        // land in the first frame of the movement.
        function test_the_first_frame_has_the_new_page_in_it_unseen() {
            const home = host.currentItem
            const settings = go("settings")
            settle(settings)
            tryVerify(() => !home.visible, 2000)
            const clock = findChild(host, "pageFadeClock")
            host.current = "home"
            const back = slotOf(home), old = slotOf(settings)
            verify(!clock.running, "nothing moves before that frame")
            verify(back.visible && back.opacity >= 0.001, "drawn: " + back.opacity)
            verify(back.opacity * 255 < 0.5, "and not seen")
            verify(old.opacity < 0.999 && (1 - old.opacity) * 255 < 0.5, "the old page is sorted anew here too")
            settle(home)
            compare(old.opacity, 1)
            verify(!clock.running)
        }

        function test_the_old_page_goes_only_at_the_end() {
            const home = host.currentItem
            const settings = go("settings")
            settle(settings)
            host.current = "home"
            const back = slotOf(home), old = slotOf(settings)
            host._onFrame()
            findChild(host, "pageFadeClock").stop()
            let steps = 0
            while (old.leaving && steps < 200) {
                verify(old.visible && old.opacity >= 0.001, "still drawn")
                verify(back.opacity < 0.999, "both change their place in the renderer at the end")
                host._advance(7)
                steps++
            }
            verify(steps > 10, "a fade, not a jump: " + steps)
            verify(!settings.visible)
            compare(back.opacity, 1)
        }

        // What a page starts on `settled` or `gone`, and the next preload, stay
        // out of the fade's frames.
        function test_nothing_heavy_starts_before_the_fade_is_over() {
            const home = host.currentItem
            tryCompare(host, "switching", false, 2000)
            verify(home.settled, "the first page too")
            verify(!home.gone)
            const settings = go("settings")
            settle(settings)
            tryCompare(host, "switching", false, 2000)
            compare(home.told, ["settled", "gone"])
            const timer = findChild(host, "pagePreloadTimer")
            host.preload = ["messages"]
            host.current = "home"
            verify(host.switching && !settings.settled)
            verify(!settings.active && !settings.gone, "still on screen")
            host._preloadNext()
            compare(host.itemFor("messages"), null)
            compare(host.keptKeys(), ["home", "settings"], "no page is started ahead now")
            host._onFrame()
            findChild(host, "pageFadeClock").stop()
            while (slotOf(settings).leaving) {
                verify(!settings.gone && !home.settled)
                host._advance(10)
            }
            verify(settings.gone, "it can't be seen any more")
            verify(host.switching && !home.settled, "not at once: a moment later")
            tryCompare(host, "switching", false, 2000)
            verify(home.settled)
            verify(timer.running, "and the next page can be built ahead")
        }

        // For the frame log (cpp/frame_log.cpp).
        function test_each_switch_says_how_it_goes() {
            tryCompare(host, "switching", false, 2000)
            host.marks = []
            host.current = "deck"
            tryCompare(host, "switching", false, 5000)
            compare(host.marks, ["click home>deck", "build", "built", "step", "end", "settled"])
            host.marks = []
            host.current = "home"
            tryCompare(host, "switching", false, 5000)
            compare(host.marks, ["click deck>home", "step", "end", "settled"], "kept: nothing is built")
        }

        function test_a_late_frame_doesnt_make_it_jump() {
            const settings = go("settings")
            settle(settings)
            host.current = "home"
            host._onFrame()
            findChild(host, "pageFadeClock").stop()
            host._advance(200)
            compare(host._fadeMs, 25)
            verify(slotOf(settings).leaving, "the fade goes on")
            host._advance(200)
            verify(!slotOf(settings).leaving, "but not for long where every frame is late")
            settle(host.currentItem)
        }

        // What's behind the pages is the moving comb: fading both at once must
        // not let it shine through the cards.
        function test_the_two_pages_cover_whats_behind_them_all_along() {
            const settings = go("settings")
            settle(settings)
            const old = slotOf(settings)
            host.enterDuration = 140
            host.exitDuration = 70
            host.current = "home"
            const back = slotOf(host.currentItem)
            host._onFrame()
            findChild(host, "pageFadeClock").stop()
            let least = 1
            while (old.leaving) {
                host._advance(1)
                least = Math.min(least, 1 - (1 - old.opacity) * (1 - back.opacity))
            }
            verify(least > 0.93, "covered: " + least)
        }

        function test_reduced_motion_fades_without_moving() {
            Appearance.reduceMotion = true
            host.current = "calls"
            tryVerify(() => host.itemFor("calls") !== null, 2000)
            const slot = slotOf(host.itemFor("calls"))
            compare(slot.mapToItem(host, 0, 0).y, 0, "no movement")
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

        // Settings and Photos: large, and seldom left open.
        function test_a_large_page_goes_after_a_while_and_opens_where_it_was() {
            host.unload = ["big"]
            const big = go("big")
            big.place = 7
            settle(big)
            const home = go("home")
            settle(home)
            host.unloadDelay = 50
            tryVerify(() => host.itemFor("big") === null, 2000, "it's gone")
            compare(host.keptKeys(), ["home"])
            verify(host.itemFor("home") === home, "the others stay")
            host.unloadDelay = 60000
            compare(go("big").place, 7, "where it was")
            compare(host.loadedKeys, ["home", "big", "big"])
        }

        function test_a_busy_or_shown_page_stays() {
            host.unload = ["big"]
            const big = go("big")
            host.unloadDelay = 30
            wait(120)
            verify(host.itemFor("big") === big, "on screen: it stays")
            big.keepBuilt = true
            go("home")
            wait(200)
            verify(host.itemFor("big") === big, "busy: it stays")
            big.keepBuilt = false
            tryVerify(() => host.itemFor("big") === null, 2000, "done: it goes the next time")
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

        // QML's unused memory is freed once after the last of several page
        // changes, not after each.
        function test_quick_page_changes_free_memory_once() {
            const quiet = findChild(host, "pageQuietCollect")
            let collected = 0
            quiet.needed = true
            quiet.delay = 300
            quiet.stillMs = () => 1000
            quiet.collect = () => collected++
            const settings = go("settings")
            go("home")
            go("settings")
            settle(settings)
            tryCompare(quiet, "running", false, 2000)
            compare(collected, 1)
            wait(400)
            compare(collected, 1, "and not again")
            host.current = "home"
            verify(quiet.running, "the next change asks for it again")
            host.live = false
            verify(!quiet.running, "no pages, nothing to free")
            quiet.needed = false
        }
    }
}
