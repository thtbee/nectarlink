// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The main window's pages are kept alive while it's open: going back to a
// page finds the same page, only the shown one is active, a page comes from the
// way you went as one picture and is itself again once it's there, a click in
// the middle goes on from where everything is, a page not built yet is built a
// frame after the click while the old one stays on screen, and Settings and
// Home can be built ahead in idle time.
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
        order: ["home", "messages", "photos", "calls", "deck", "guide", "settings"]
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
            Appearance.powerSaver = false
            Appearance.remoteSession = false
        }

        // The page's slot: a Picture with its Loader in it.
        function slotOf(item) {
            let p = item.parent
            while (p.key === undefined)
                p = p.parent
            return p
        }
        function clock() { return findChild(host, "pageFadeClock") }
        // Asks for `key`, a page that's kept, and lets its first frame pass;
        // from there the test moves the clock.
        function begin(key) {
            host.current = key
            host._onFrame()
            clock().stop()
        }
        function finish() {
            for (let i = 0; i < 200 && host._leavingSlot(); i++)
                host._advance(7)
            putAway()
        }
        // The last step, where the test moves the clock.
        function putAway() {
            if (host._put)
                host._advance(7)
        }
        function settle(item) {
            tryCompare(slotOf(item), "opacity", 1, 2000)
            if (!clock().running)
                putAway()
            tryCompare(slotOf(item).sheet.layer, "enabled", false, 1000)
            compare(slotOf(item).shift, 0)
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

        function test_a_page_comes_from_the_way_you_went() {
            const home = host.currentItem
            const settings = go("settings")
            settle(settings)
            begin("home")
            const back = slotOf(home), old = slotOf(settings)
            compare(back.shift, -Theme.pageTravel, "Home is above Settings")
            host._advance(7)
            verify(back.shift > -Theme.pageTravel && old.shift > 0, "both go down")
            finish()
            settle(home)
            begin("settings")
            compare(old.shift, Theme.pageTravel, "and Settings comes from below")
            host._advance(7)
            verify(old.shift < Theme.pageTravel && back.shift < 0)
            finish()
            verify(!home.visible)
        }

        // One the side bar doesn't have is opened from Home.
        function test_a_page_that_isnt_in_the_side_bar_is_just_below_home() {
            const messages = go("messages")
            settle(messages)
            const timeline = go("timeline")
            settle(timeline)
            begin("messages")
            compare(slotOf(messages).shift, Theme.pageTravel, "the next one is further down")
            finish()
            begin("timeline")
            compare(slotOf(timeline).shift, -Theme.pageTravel)
            finish()
            begin("home")
            compare(slotOf(host.currentItem).shift, -Theme.pageTravel, "and Home above it")
            finish()
        }

        // Sharp text ticks from pixel to pixel: it has to travel as a picture,
        // the size of whole pixels, and be itself at rest.
        function test_a_page_is_one_picture_only_while_it_moves() {
            const home = host.currentItem
            verify(!slotOf(home).sheet.layer.enabled, "none at rest")
            const settings = go("settings")
            settle(settings)
            tryCompare(host, "switching", false, 2000)
            const moving = [slotOf(home), slotOf(settings)]
            verify(moving.every(s => !s.sheet.layer.enabled))
            host.current = "home"
            verify(moving.every(s => s.sheet.layer.enabled), "from the frame before the first step")
            for (const s of moving) {
                const across = s.sheet.width * Screen.devicePixelRatio, down = s.sheet.height * Screen.devicePixelRatio
                verify(Math.abs(across - Math.round(across)) < 0.001 && Math.abs(down - Math.round(down)) < 0.001)
                const at = s.item.mapToItem(host, 0, 0)
                fuzzyCompare(at.x, 0, 0.001, "the page stays where it was in it")
                fuzzyCompare(at.y, s.shift, 0.001)
                compare(s.item.width, host.width)
                compare(s.scale, 1, "never scaled")
            }
            settle(home)
            verify(moving.every(s => !s.sheet.layer.enabled))
            for (const s of moving) {
                const at = s.item.mapToItem(host, 0, 0)
                fuzzyCompare(at.x, 0, 0.001)
                fuzzyCompare(at.y, 0, 0.001)
                compare(s.item.width, host.width)
            }
        }

        function test_a_click_in_the_middle_turns_round_from_where_it_is() {
            const home = host.currentItem
            const settings = go("settings")
            settle(settings)
            begin("home")
            for (let i = 0; i < 8; i++)
                host._advance(7)
            const back = slotOf(home), old = slotOf(settings)
            const was = [back.shift, back.speed, back.opacity, old.shift, old.speed, old.opacity]
            verify(back.speed > 0 && old.leaving)
            verify(back.z > old.z)
            host.current = "settings"
            verify(clock().running, "in that very moment: both are on screen, there's no frame to wait for")
            clock().stop()
            compare([back.shift, back.speed, old.shift, old.speed], [was[0], was[1], was[3], was[4]],
                    "nothing jumps, and as fast as it was")
            // It's on top now, for the clicks, with as much of each showing.
            verify(old.z > back.z)
            fuzzyCompare(old.opacity, (1 - was[2]) * was[5], 0.001)
            fuzzyCompare((1 - old.opacity) * back.opacity, was[2], 0.001)
            const now = [back.opacity, old.opacity]
            host._advance(1)
            verify(Math.abs(back.shift - was[0]) < 1 && Math.abs(old.shift - was[3]) < 1)
            verify(Math.abs(old.opacity - now[1]) < 0.05 && Math.abs(back.opacity - now[0]) < 0.05)
            host._advance(10)
            verify(back.speed < was[1], "the page that was coming slows down and goes back")
            finish()
            settle(settings)
            verify(settings.visible && settings.active && !home.visible)
        }

        // From the first moment, also on a page that's come back to, and never
        // on the one that's still seen under it.
        function test_clicks_are_for_the_page_that_comes_data() {
            return [20, 60, 120, 200, 300].map(ms => ({ tag: ms + " ms", ms: ms }))
        }
        function test_clicks_are_for_the_page_that_comes(data) {
            const home = host.currentItem
            const settings = go("settings")
            settle(settings)
            host.current = "home"
            settle(home)
            host.current = "settings"
            wait(80)
            host.current = "home"
            wait(data.ms)
            mouseClick(root, 50, 50)
            mouseClick(root, 50, 250)
            compare([home.hits, home.taps, settings.hits, settings.taps], [1, 1, 0, 0])
            verify(settings.enabled, "nothing on it turns grey")
            settle(home)
            // An empty place of the new page isn't the old one's either.
            home.hits = home.taps = 0
            home.children[0].visible = home.children[1].visible = false
            host.current = "settings"
            settle(settings)
            host.current = "home"
            wait(data.ms)
            mouseClick(root, 50, 50)
            mouseClick(root, 50, 250)
            compare([settings.hits, settings.taps], [0, 0])
            settle(home)
        }

        function test_quick_clicks_end_with_one_page_and_nothing_running() {
            for (const key of ["messages", "photos", "deck", "settings"])
                settle(go(key))
            for (const key of ["home", "photos", "settings", "deck", "home", "messages"]) {
                host.current = key
                wait(20)
            }
            tryCompare(host, "switching", false, 3000)
            compare(host.keptKeys().filter(k => host.itemFor(k).visible), ["messages"])
            for (const key of host.keptKeys()) {
                const s = slotOf(host.itemFor(key))
                verify(!s.sheet.layer.enabled && s.shift === 0 && s.opacity === 1 && s.z === 0 && !s.leaving, key)
            }
            verify(!clock().running)
        }

        // While a page is built, one that was still coming in comes to rest.
        function test_a_page_still_coming_in_waits_whole_for_one_that_isnt_built() {
            const home = host.currentItem
            settle(go("settings"))
            begin("home")
            host._advance(7)
            host.current = "calls"
            const back = slotOf(home)
            clock().stop()
            for (let i = 0; i < 100; i++)
                host._advance(7)
            verify(back.visible && back.opacity > 0.99 && back.shift === 0, "whole, in its place")
            compare(host._shownSlot.key, "calls")
            tryVerify(() => host.itemFor("calls") !== null, 2000)
            settle(host.itemFor("calls"))
            tryVerify(() => !home.visible, 2000)
        }

        // Qt's renderer leaves out what's under 0.001: at 0 the frame that's
        // waited for would draw nothing of the new page, and all its work would
        // land in the first frame of the movement.
        function test_the_first_frame_has_the_new_page_in_it_unseen() {
            const home = host.currentItem
            const settings = go("settings")
            settle(settings)
            tryVerify(() => !home.visible, 2000)
            host.current = "home"
            const back = slotOf(home), old = slotOf(settings)
            verify(!clock().running, "nothing moves before that frame")
            verify(back.visible && back.opacity >= 0.001, "drawn: " + back.opacity)
            verify(back.opacity * 255 < 0.5, "and not seen")
            verify(old.opacity < 0.999 && (1 - old.opacity) * 255 < 0.5, "the old page is sorted anew here too")
            settle(home)
            compare(old.opacity, 1)
            verify(!clock().running)
        }

        function test_the_old_page_goes_only_at_the_end() {
            const home = host.currentItem
            const settings = go("settings")
            settle(settings)
            host.current = "home"
            const back = slotOf(home), old = slotOf(settings)
            host._onFrame()
            clock().stop()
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
            verify(back.sheet.layer.enabled, "the new page is drawn as it is in the frame after that")
            host._advance(7)
            verify(!back.sheet.layer.enabled && !clock().running)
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
            clock().stop()
            while (slotOf(settings).leaving) {
                verify(!settings.gone && !home.settled)
                host._advance(10)
            }
            verify(settings.gone, "it can't be seen any more")
            putAway()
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
            clock().stop()
            host._advance(200)
            compare(slotOf(host.currentItem).ms, 25)
            verify(slotOf(settings).leaving, "the movement goes on")
            for (let i = 0; i < 4; i++)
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
            host.exitDuration = 90
            host.current = "home"
            const back = slotOf(host.currentItem)
            host._onFrame()
            clock().stop()
            let least = 1
            while (old.leaving) {
                host._advance(1)
                least = Math.min(least, 1 - (1 - old.opacity) * (1 - back.opacity))
            }
            verify(least > 0.93, "covered: " + least)
        }

        function test_fades_only_without_moving_data() {
            return ["reduceMotion", "powerSaver", "remoteSession"].map(why => ({ tag: why, why: why }))
        }
        function test_fades_only_without_moving(data) {
            Appearance[data.why] = true
            host.current = "calls"
            tryVerify(() => host.itemFor("calls") !== null, 2000)
            const slot = slotOf(host.itemFor("calls"))
            compare(slot.mapToItem(host, 0, 0).y, 0, "no movement")
            verify(!slot.sheet.layer.enabled, "and no picture")
            tryCompare(slot, "opacity", 1, 2000)
            compare(slot.shift, 0)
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
