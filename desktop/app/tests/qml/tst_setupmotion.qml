// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink
import "../../qml/pages" as Pages

// How the Timeline, the guide, the walkthrough and pairing move: rows close
// their gap, another filter's rows are just there, steps come from their
// side, and a code to scan or compare never waits for any of it.
Item {
    id: root
    width: 1000
    height: 760

    Component { id: timelineComponent; Pages.TimelinePage { width: root.width; height: root.height } }
    Component { id: guideComponent; Pages.FeaturesGuidePage { width: root.width; height: root.height } }
    Component { id: walkthroughComponent; WalkthroughPage { width: root.width; height: root.height } }
    Component { id: pairingComponent; PairingPanel { width: 460; running: true } }

    TestCase {
        name: "SetupMotion"
        when: windowShown

        function init() { Appearance.reduceMotion = false }
        function cleanup() {
            Appearance.reduceMotion = true
            TimelineModel.clear()
            TimelineModel.hasAny = false
            TimelineModel.kindFilter = ""
            Pairing.state = "idle"
            Preferences.walkthroughStep = 0
        }
        function each(item, does) {
            does(item)
            for (let i = 0; i < item.children.length; i++)
                each(item.children[i], does)
        }
        // Every one that's on its way: rows, cards, a page's own turn.
        function moving(page) {
            let n = 0
            each(page, (i) => { if (i instanceof Glide && i.moving) n++; else if (i.glide instanceof Glide && i.glide.moving) n++ })
            return n
        }
        function still(page) { tryVerify(() => moving(page) === 0, 3000) }
        function drawn(item) { return item.mapToItem(root, 0, 0) }

        function entry(n, more) {
            return Object.assign({
                entryId: "e" + n, kind: "clip", direction: "in", incoming: true, deviceId: "p", deviceName: "Pixel 9",
                timestamp: 1700000000 - n * 60, prevTimestamp: n === 0 ? 0 : 1700000000 - (n - 1) * 60,
                title: "Entry " + n, subtitle: "From Pixel 9", sizeBytes: 0, durationSecs: 0, itemCount: 1, thumbUrl: "",
                canOpen: false, canShowInFolder: false, canCopy: true, canSendAgain: false, fullText: "one\ntwo\nthree\nfour"
            }, more || {})
        }
        function timeline(count) {
            TimelineModel.hasAny = true
            for (let i = 0; i < count; i++)
                TimelineModel.append(entry(i))
            const page = createTemporaryObject(timelineComponent, root)
            verify(page)
            let list = null
            each(page, (i) => { if (i instanceof ListView) list = i })
            tryVerify(() => list.itemAtIndex(2) !== null, 2000)
            wait(600)
            still(page)
            return { page: page, list: list }
        }

        function test_timeline_rows_close_the_gap() {
            const t = timeline(6)
            const third = t.list.itemAtIndex(2)
            const from = drawn(third).y
            TimelineModel.remove(1)
            t.list.forceLayout()
            verify(third.glide.moving, "from where it was")
            verify(drawn(third).y > from - 40, drawn(third).y + " from " + from)
            still(t.page)
            compare(drawn(third).y, drawn(t.list.itemAtIndex(0)).y + t.list.itemAtIndex(0).height + 8)
        }
        function test_timeline_text_opens_and_the_rows_below_go_along() {
            const t = timeline(6)
            const first = t.list.itemAtIndex(0), second = t.list.itemAtIndex(1)
            const from = drawn(second).y
            first.expanded = true
            waitForPolish(root.Window.window)
            verify(second.y > first.height, "its place at once")
            verify(second.glide.moving)
            still(t.page)
            const open = drawn(second).y
            verify(open > from + 40)
            first.expanded = false
            waitForPolish(root.Window.window)
            verify(second.glide.moving && drawn(second).y > from, "and back from there")
            tryVerify(() => drawn(second).y === from, 2000)
        }
        function test_another_filters_rows_are_just_there() {
            const t = timeline(5)
            TimelineModel.kindFilter = "clip"
            // Looked up first, and there a moment later.
            wait(50)
            TimelineModel.remove(1)
            TimelineModel.insert(0, entry(20))
            TimelineModel.insert(1, entry(21))
            t.list.forceLayout()
            wait(1)
            let rows = 0
            for (let i = 0; i < t.list.count; i++) {
                const row = t.list.itemAtIndex(i)
                if (!row) continue
                rows++
                verify(!row.glide.moving && row.opacity === 1, "row " + i)
            }
            verify(rows >= 5)
        }
        function test_scrolling_the_timeline_moves_no_row() {
            const t = timeline(60)
            for (let y = 0; y < 2400; y += 90) {
                t.list.contentY = y
                t.list.forceLayout()
                wait(10)
                for (let i = 0; i < t.list.count; i++) {
                    const row = t.list.itemAtIndex(i)
                    verify(!row || !row.glide.moving, "row " + i + " at " + y)
                }
            }
        }

        function test_the_guides_areas_come_from_their_side_and_letters_dont() {
            const page = createTemporaryObject(guideComponent, root)
            verify(page)
            wait(150)
            let list = null
            each(page, (i) => { if (i instanceof ListView) list = i })
            const at = drawn(list).x
            page.selectedArea = "messages"
            verify(drawn(list).x > at, "from the right, as its chip")
            still(page)
            compare(drawn(list).x, at)
            page.selectedArea = "all"
            verify(drawn(list).x < at)
            still(page)
            page.searchQuery = "c"
            page.searchQuery = "cl"
            wait(20)
            compare(moving(page), 0)
        }

        function test_steps_come_from_their_side_and_turn_round() {
            const page = createTemporaryObject(walkthroughComponent, root)
            verify(page)
            wait(150)
            let turn = null
            each(page, (i) => { if (i instanceof Glide && i.parent === page) turn = i })
            const at = drawn(turn.item).x
            page.goNext()
            verify(drawn(turn.item).x > at)
            compare(page.step, 1)
            page.goBack()
            verify(drawn(turn.item).x < at)
            still(page)
            compare(drawn(turn.item).x, at)
            verify(!turn.item.layer.enabled)
        }

        // A phone on a cable asks by itself: its code is there to be read.
        function test_a_code_to_compare_waits_for_nothing() {
            const page = createTemporaryObject(walkthroughComponent, root)
            verify(page)
            wait(150)
            Pairing.code = "123456"
            Pairing.state = "comparing"
            compare(page.step, 3)
            waitForPolish(root.Window.window)
            let digits = null
            each(page, (i) => { if (i instanceof CodeDigits) digits = i })
            verify(digits.visible)
            for (let p = digits; p !== page; p = p.parent)
                verify(p.opacity === 1 && !p.layer.enabled, p + " is whole and still")
        }
        function test_the_code_to_scan_stands_still_when_a_device_asks() {
            Pairing.state = "hosting"
            const panel = createTemporaryObject(pairingComponent, root)
            verify(panel)
            wait(150)
            const code = findChild(panel, "pairingCode")
            const at = drawn(code)
            Pairing.asking = true
            for (let i = 0; i < 8; i++) {
                compare(drawn(code), at)
                compare(code.parent.opacity, 1)
                wait(16)
            }
            Pairing.asking = false
        }
    }
}
