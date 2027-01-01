// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The Shelf as clipboard history (#1169): pinned then recent clips, type filters and
// search, pin reordering (#1168), a send bound to the device picked when it was queued,
// Clear recent keeping pins, and closing on a click outside unless it's pinned open (#1239),
// also when it opened without focus over a full-screen app or Windows refused it focus,
// and staying open for a file dragged in from another app (#1324).
Item {
    id: root
    width: 400
    height: 300

    function clip(id, text, extra) {
        return Object.assign({
            id: id, kind: "text", text: text, imageDataUrl: "", deviceName: "Pixel",
            incoming: true, timestamp: 1765000000, pinned: false
        }, extra || {})
    }

    function shelfItems(deviceId) {
        return {
            hasDevice: true,
            deviceId: deviceId,
            deviceName: deviceId === "d1" ? "Pixel" : "Laptop",
            deviceIsPc: deviceId !== "d1",
            devices: [
                { id: "d1", name: "Pixel", online: false },
                { id: "d2", name: "Laptop", online: true }
            ],
            latestPhoto: null,
            latestScreenshot: null,
            currentClip: null,
            recentFiles: []
        }
    }

    function calls(name) {
        return ClipboardOverlays.shelfCalls.filter(call => call.name === name)
    }

    function buttons(item, text) {
        return findAll(item, it => it.visible && it.text === text && typeof it.clicked === "function")
    }

    function findAll(item, predicate, out) {
        const list = out || []
        if (!item)
            return list
        if (predicate(item))
            list.push(item)
        const kids = item.children || []
        for (let i = 0; i < kids.length; i++)
            findAll(kids[i], predicate, list)
        return list
    }

    // An item by its objectName, also one a Repeater made: findChild walks
    // the QObject tree, which doesn't hold a Repeater's delegates.
    function named(item, name) {
        return findAll(item.contentItem || item, it => it.objectName === name)[0] || null
    }

    Window {
        id: other
        width: 80
        height: 60
        visible: true
    }

    Loader {
        id: loader
        active: false
        sourceComponent: ShelfWindow { transientParent: null }
    }

    TestCase {
        name: "ShelfWindow"
        when: windowShown

        property var shelf: loader.item

        function init() {
            ClipboardOverlays.shelfCalls = []
            ClipboardOverlays.applyClipboardHistoryPolicy(false, 50, 604800)
            ClipboardOverlays.shelfCopySucceeds = true
            ClipboardOverlays.shelfPasteOutcome = "pasted"
            Preferences.shelfControls = "{}"
            Preferences.shelfGeometry = "null"
            ShelfItems.setShelf(root.shelfItems("d1"))
            ClipboardHistory.setClips([
                root.clip("p1", "first pin", { pinned: true }),
                root.clip("p2", "second pin", { pinned: true }),
                root.clip("p3", "third pin", { pinned: true }),
                root.clip("r1", "a plain note"),
                root.clip("r2", "https://example.com/page"),
                root.clip("r3", "", { kind: "image" })
            ])
            loader.active = true
            tryVerify(() => loader.item && loader.item.visible)
            // It asks for focus as it opens.
            tryVerify(() => loader.item.wasActive)
            shelf.keepOpen = true
            tryVerify(() => clipActions().every(actions => actions.item))
        }

        // The rows' buttons, in the Loaders that make them.
        function clipActions() {
            return root.findAll(shelf.contentItem, it => it.objectName === "shelfClipActions")
        }

        function cleanup() {
            loader.active = false
            ClipboardOverlays.shelfNoActivate = false
            ClipboardOverlays.pointerHeld = false
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
            Preferences.seed = ""
            Preferences.textSize = 100
            Appearance.reduceMotion = true
        }

        // Its content is in place as it opens with reduced motion (#1694),
        // and slides in without.
        function test_slides_in_only_with_motion() {
            loader.active = false
            Appearance.reduceMotion = true
            loader.active = true
            let slide = findChild(shelf, "shelfSlideIn")
            verify(slide)
            verify(!slide.running, "nothing moves with reduced motion")
            compare(slide.target.x, 0)

            loader.active = false
            Appearance.reduceMotion = false
            loader.active = true
            slide = findChild(shelf, "shelfSlideIn")
            verify(slide.running, "it slides in with motion")
            tryVerify(() => !slide.running)
            compare(slide.target.x, 0)
        }

        // The first frame doesn't wait for the clips' buttons (#1391), and
        // nothing moves when they come.
        function test_the_clips_draw_before_their_buttons() {
            loader.active = false
            loader.active = true
            verify(!shelf.drawn)
            const rows = clipActions()
            verify(rows.length >= 3, "the pinned ones, at least")
            verify(rows.every(actions => !actions.item))
            compare(rows[0].width, 3 * 32)
            tryVerify(() => shelf.drawn && clipActions().every(actions => actions.item))
            for (const actions of clipActions()) {
                compare(actions.item.implicitWidth, actions.width)
                compare(actions.item.implicitHeight, actions.height)
            }
            // A row that's made later has its buttons at once.
            ClipboardHistory.setClips([root.clip("n1", "a new note")])
            verify(clipActions().every(actions => actions.item))
        }

        // Two quick taps on an item, so its TapHandler sees a double tap. Not
        // mouseDoubleClickSequence: QtTest moves its mouse clock on by 500 ms
        // after every release, past the double-click interval, so a TapHandler
        // never counts a second mouse tap (it ignores the synthetic DblClick).
        // Touch events carry real timestamps.
        function doubleTap(item) {
            for (let i = 0; i < 2; i++) {
                touchEvent(item).press(0, item, item.width / 2, item.height / 2).commit()
                touchEvent(item).release(0, item, item.width / 2, item.height / 2).commit()
            }
        }

        function lastWatch() {
            const list = root.calls("watchOutside")
            return list.length > 0 ? list[list.length - 1].args[0] : undefined
        }

        // Puts focus on the other window without the Shelf closing for it.
        function leaveShelfUnfocused() {
            shelf.keepOpen = true
            other.requestActivate()
            tryVerify(() => other.active && !shelf.active)
        }

        // What the list shows, top to bottom: the headings and the clips under them.
        function historyRows() {
            const rows = []
            const add = (heading, clips, folded) => {
                if (clips.length === 0)
                    return
                rows.push({ heading: heading })
                if (!folded) {
                    for (const clip of clips)
                        rows.push({ clip: clip })
                }
            }
            add("Pinned", shelf.visiblePinnedClips, shelf.pinnedCollapsed)
            add("Recent", shelf.visibleRecentClips, false)
            add("Current clipboard", shelf.visibleLiveClips, false)
            compare(shelf.historyEmpty, rows.length === 0)
            return rows
        }

        function rowIds() {
            return historyRows().map(row => row.clip ? row.clip.id : "#" + row.heading)
        }

        function test_pinned_then_recent() {
            compare(rowIds(), ["#Pinned", "p1", "p2", "p3", "#Recent", "r1", "r2", "r3"])
            verify(shelf.canReorder)
        }

        // A clip says where it came from, or where this PC sent it (#1280).
        function test_a_clip_says_where_it_came_from() {
            compare(shelf.clipSource(root.clip("a", "x")), "From Pixel")
            compare(shelf.clipSource(root.clip("b", "x", { incoming: false, deviceName: "Pixel, Laptop" })),
                    "Sent to Pixel, Laptop")
            compare(shelf.clipSource(root.clip("c", "x", { incoming: false, deviceName: "" })), "From this PC")
            compare(shelf.clipSource(root.clip("d", "x", { deviceName: "" })), "From phone")
            // What's on the clipboard now, shown while history is empty.
            compare(shelf.clipSource(root.clip("", "x", { incoming: undefined, deviceName: "This PC" })), "")
            const details = root.findAll(shelf.contentItem, item => item.visible && typeof item.text === "string"
                                         && item.text.indexOf("From Pixel") === 0)
            verify(details.length > 0, "the row shows it")
        }

        function test_type_filters() {
            shelf.filter = "links"
            compare(rowIds(), ["#Recent", "r2"])
            verify(!shelf.canReorder)
            shelf.filter = "images"
            compare(rowIds(), ["#Recent", "r3"])
            verify(!shelf.canReorder)
            shelf.filter = "text"
            compare(rowIds(), ["#Pinned", "p1", "p2", "p3", "#Recent", "r1"])
            verify(shelf.canReorder)
            shelf.filter = "files"
            compare(historyRows().length, 0)
            verify(!shelf.canReorder)
        }

        // The clips whose rows exist, by ID (#1391).
        function builtRows() {
            return root.findAll(shelf.contentItem, item => /^shelfClipPreview_/.test(item.objectName))
                .map(item => item.objectName.slice("shelfClipPreview_".length))
        }
        function manyClips(count) {
            const clips = []
            for (let i = 0; i < count; i++)
                clips.push(root.clip("c" + i, i % 2 ? "https://example.com/" + i : "note " + i))
            return clips
        }

        // Opening it, a filter and search build a screenful or two, not the whole history.
        function test_a_long_history_builds_only_the_rows_near_the_screen() {
            ClipboardHistory.setClips(manyClips(500))
            const flick = root.named(shelf, "shelfContent")
            tryVerify(() => flick.contentHeight > 499 * 60, 5000, "the scroll bar knows the whole length")
            compare(shelf.visibleRecentClips.length, 500)
            // Near means within a screen of what shows, a page at a time.
            const most = (Math.ceil(2 * flick.height / 480) + 1) * 8
            verify(builtRows().indexOf("c0") >= 0, "the first ones are there at once")
            wait(200)
            verify(builtRows().length <= most, builtRows().length)
            shelf.filter = "links"
            verify(builtRows().indexOf("c1") >= 0)
            compare(builtRows().indexOf("c0"), -1)
            wait(200)
            verify(builtRows().length <= most, builtRows().length)
        }

        function test_scrolling_builds_the_rows_it_reaches() {
            ClipboardHistory.setClips(manyClips(200))
            const flick = root.named(shelf, "shelfContent")
            compare(builtRows().indexOf("c199"), -1)
            tryVerify(() => flick.contentHeight > 199 * 60)
            flick.contentY = flick.contentHeight - flick.height
            verify(builtRows().indexOf("c199") >= 0, "on screen: there at once")
            // The pages jumped over stay unbuilt.
            compare(builtRows().indexOf("c100"), -1)
        }

        function test_keyboard_focus_scrolls_its_clip_into_view() {
            ClipboardHistory.setClips(manyClips(60))
            const flick = root.named(shelf, "shelfContent")
            tryVerify(() => flick.contentHeight > 59 * 60)
            tryVerify(() => builtRows().indexOf("c15") >= 0, 5000, "a screen ahead")
            compare(flick.contentY, 0)
            // Its rows are all at the top until the next frame lays them out.
            const button = root.named(shelf, "shelfClipSend_c15")
            tryVerify(() => button.mapToItem(flick.contentItem, 0, 0).y > 15 * 60)
            button.forceActiveFocus(Qt.TabFocusReason)
            verify(flick.contentY > 0)
            tryVerify(() => builtRows().indexOf("c20") >= 0, 5000, "more to Tab to")
        }

        function test_a_long_clip_shows_its_start_on_one_line() {
            compare(shelf.clipLine("one\n   two"), "one two")
            compare(shelf.clipLine(""), "")
            const long = "word ".repeat(20000)
            compare(shelf.clipLine(long), long.slice(0, 300))
            // Search still reads all of it.
            ClipboardHistory.setClips([root.clip("big", long + "needle")])
            root.named(shelf, "shelfSearch").text = "needle"
            compare(rowIds(), ["#Recent", "big"])
        }

        // ---- Clips of several lines open in place (#1695) ----
        function lines(count, word) {
            const out = []
            for (let i = 1; i <= count; i++)
                out.push((word || "line") + " " + i)
            return out.join("\n")
        }
        function preview(id) { return root.named(shelf, "shelfClipPreview_" + id) }
        function wholeText(id) { return root.named(shelf, "shelfClipText_" + id) }
        // Where a clip's row is in the window, once the list is laid out.
        function placeOf(id) {
            // Rows further down are built a little later, on a busy PC noticeably so.
            tryVerify(() => preview(id) !== null)
            verify(waitForPolish(shelf, 1000))
            return preview(id).mapToItem(null, 0, 0).y
        }
        function showClips(clips, motion) {
            Appearance.reduceMotion = !motion
            ClipboardHistory.setClips(clips)
            tryVerify(() => preview(clips[0].id) !== null)
            waitForRendering(preview(clips[0].id), 500)
        }

        function test_a_clip_of_several_lines_opens_in_place_and_closes() {
            const text = "first line\n    second, indented\n\nfourth"
            showClips([root.clip("m1", text), root.clip("s1", "single"), root.clip("s2", "a line break after it\n")])
            const flick = root.named(shelf, "shelfContent")
            const before = [placeOf("m1"), placeOf("s1"), flick.contentHeight]
            mouseClick(preview("m1"))
            compare(shelf.openClip, "m1")
            const whole = wholeText("m1")
            verify(whole)
            compare(whole.parts, [text], "all of it, its spaces too")
            verify(!whole.scrolls)
            compare(whole.height, Math.ceil(whole.line * 4))
            compare(root.findAll(preview("m1"), it => it.objectName === "shelfClipTitle")[0].text.indexOf("first"), -1,
                "the first line isn't there twice")
            compare(placeOf("m1"), before[0])
            compare(placeOf("s1"), before[1] + shelf.openHeight)
            tryCompare(flick, "contentHeight", before[2] + shelf.openHeight)
            compare(root.calls("copyClip").length + root.calls("pasteClip").length, 0)

            // A click on the text itself closes it, as one on the row does.
            mouseClick(whole)
            compare(shelf.openClip, "")
            tryVerify(() => wholeText("m1") === null)
            compare(placeOf("s1"), before[1])
            wait(Qt.styleHints.mouseDoubleClickInterval + 50)

            // One line that fits stays as it was.
            for (const id of ["s1", "s2"]) {
                mouseClick(preview(id))
                compare(shelf.openClip, "", id)
                verify(!preview(id).activeFocusOnTab, id)
            }
        }

        function title(id) { return root.findAll(preview(id), it => it.objectName === "shelfClipTitle")[0] }
        function chevron(id) { return root.findAll(preview(id), it => it.objectName === "shelfClipChevron")[0] }

        function test_one_line_that_is_cut_off_opens_too_data() {
            return [
                { tag: "sentence", text: "Read all of this before you paste it, since only its start fits. ".repeat(4).trim() },
                { tag: "link", text: "https://example.com/" + "a-long-path/".repeat(12) },
                { tag: "right to left", text: "این متن بلند است و در یک خط جا نمی‌شود، پس باید باز شود. ".repeat(4).trim() }
            ]
        }
        function test_one_line_that_is_cut_off_opens_too(data) {
            const long = root.clip("long", data.text)
            showClips([long, root.clip("s1", "it fits")])
            tryVerify(() => title("long").truncated)
            verify(!title("s1").truncated)
            verify(chevron("long").visible)
            verify(!chevron("s1").visible)
            const row = preview("long")
            verify(row.activeFocusOnTab)
            verify(!row.Accessible.ignored)
            verify(preview("s1").Accessible.ignored)

            mouseClick(row)
            compare(shelf.openClip, "long")
            compare(wholeText("long").parts, [data.text])
            verify(wholeText("long").height > wholeText("long").line * 1.5, "wrapped")
            compare(title("long").text, "Show less", "its start isn't there twice")
            verify(row.Accessible.expanded)
            compare(row.Accessible.name, data.text.slice(0, 120))

            // Another clip arrives, and it stays open; a new text closes it.
            ClipboardHistory.setClips([root.clip("new", "just in"), long])
            compare(shelf.openClip, "long")
            tryVerify(() => wholeText("long") !== null)
            ClipboardHistory.setClips([root.clip("long", "short now")])
            compare(shelf.openClip, "")
            tryVerify(() => preview("long") !== null && !chevron("long").visible)

            // The keyboard opens and closes it.
            showClips([long])
            tryVerify(() => chevron("long").visible)
            preview("long").forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Return)
            compare(shelf.openClip, "long")
            keyClick(Qt.Key_Left)
            compare(shelf.openClip, "")
            verify(preview("long").activeFocus)
        }

        // What fits depends on the letters' size and the Shelf's width.
        function test_a_line_opens_only_while_it_is_cut_off() {
            showClips([root.clip("s1", "w".repeat(100)), root.clip("r1", "short")])
            const row = title("s1").parent
            tryVerify(() => row.width > 0 && title("s1").truncated)
            // As many as fit, a little under the width.
            const count = Math.floor((row.width - 4) / (title("s1").implicitWidth / 100))
            ClipboardHistory.setClips([root.clip("s1", "w".repeat(count)), root.clip("r1", "short")])
            tryVerify(() => preview("s1") !== null && title("s1").text.length === count && !title("s1").truncated)
            verify(!title("s1").truncated)
            verify(!chevron("s1").visible, "it just fits")
            mouseClick(preview("s1"))
            compare(shelf.openClip, "")
            wait(Qt.styleHints.mouseDoubleClickInterval + 50)

            Preferences.textSize = 150
            tryVerify(() => title("s1").implicitWidth > title("s1").parent.width)
            verify(chevron("s1").visible)
            verify(!chevron("r1").visible)
            mouseClick(preview("s1"))
            compare(shelf.openClip, "s1")
            // It fits again: the open one can still be closed.
            Preferences.textSize = 100
            verify(chevron("s1").visible)
            mouseClick(preview("s1"))
            compare(shelf.openClip, "")
            tryVerify(() => !chevron("s1").visible)
        }

        function test_opening_a_clip_closes_the_other_and_keeps_its_row_in_place() {
            const clips = []
            for (let i = 0; i < 40; i++)
                clips.push(root.clip("c" + i, lines(5, "clip " + i)))
            showClips(clips)
            const flick = root.named(shelf, "shelfContent")
            mouseClick(preview("c1"))
            compare(shelf.openClip, "c1")
            // Its page is as long as its rows, and those after it know where they start.
            tryVerify(() => placeOf("c9") - placeOf("c0") === 9 * 60 + shelf.openHeight, 5000, "its page is as long as its rows")
            flick.contentY = 440
            const there = placeOf("c8")
            mouseClick(preview("c8"))
            compare(shelf.openClip, "c8")
            tryVerify(() => wholeText("c1") === null)
            compare(placeOf("c8"), there, "the list doesn't move under the pointer")
            tryVerify(() => placeOf("c9") - placeOf("c0") === 9 * 60 + shelf.openHeight, 5000, "its page is as long as its rows")
        }

        // An open clip that isn't in the list now takes nothing from it as another opens.
        function test_an_open_clip_out_of_sight_does_not_move_the_list() {
            const clips = [root.clip("p", lines(9), { pinned: true })]
            for (let i = 0; i < 40; i++)
                clips.push(root.clip("c" + i, lines(3, "clip " + i)))
            showClips(clips)
            const flick = root.named(shelf, "shelfContent")
            mouseClick(preview("p"))
            compare(shelf.openClip, "p")
            shelf.setPinnedCollapsed(true)
            verify(waitForPolish(shelf, 1000))
            flick.contentY = 300
            const there = placeOf("c6")
            mouseClick(preview("c6"))
            compare(shelf.openClip, "c6")
            compare(placeOf("c6"), there)
            compare(flick.contentY, 300)
        }

        function test_a_clip_opened_at_the_bottom_comes_into_sight() {
            const clips = []
            for (let i = 0; i < 40; i++)
                clips.push(root.clip("c" + i, lines(8, "clip " + i)))
            showClips(clips)
            const flick = root.named(shelf, "shelfContent")
            const last = Math.floor((flick.height - 60) / 60)
            mouseClick(preview("c" + last))
            verify(waitForPolish(shelf, 1000))
            const whole = wholeText("c" + last)
            const bottom = whole.mapToItem(flick, 0, whole.height).y
            verify(bottom <= flick.height, bottom + " in " + flick.height)
        }

        function test_a_double_tap_pastes_and_leaves_the_clip_as_it_was() {
            showClips([root.clip("m1", lines(3)), root.clip("m2", lines(3))])
            doubleTap(preview("m1"))
            compare(root.calls("pasteClip").map(call => call.args), [["m1"]])
            compare(shelf.openClip, "")
            wait(Qt.styleHints.mouseDoubleClickInterval + 50)
            mouseClick(preview("m1"))
            compare(shelf.openClip, "m1")
            wait(Qt.styleHints.mouseDoubleClickInterval + 50)
            verify(waitForPolish(shelf, 1000))
            doubleTap(preview("m1"))
            compare(root.calls("pasteClip").length, 2)
            compare(shelf.openClip, "m1", "still open")
        }

        // Closing the first clip moves the second one up, so the second click
        // of a double click is on something else by then.
        function test_a_double_click_pastes_the_clip_it_began_on() {
            for (const count of [3, 9]) {
                ClipboardOverlays.shelfCalls = []
                showClips([root.clip("a", lines(9)), root.clip("b", lines(count)), root.clip("c", "one"), root.clip("d", "two"),
                    root.clip("e", "three"), root.clip("f", "four")])
                mouseClick(preview("a"))
                wait(Qt.styleHints.mouseDoubleClickInterval + 50)
                verify(waitForPolish(shelf, 1000))
                const at = preview("b").mapToItem(shelf.contentItem, 60, 20)
                mouseClick(shelf.contentItem, at.x, at.y)
                compare(shelf.openClip, "b")
                verify(waitForPolish(shelf, 1000))
                mouseClick(shelf.contentItem, at.x, at.y)
                compare(root.calls("pasteClip").map(call => call.args), [["b"]])
                compare(shelf.openClip, "a", "and all is as it was")
                shelf.setOpenClip("", null)
                wait(Qt.styleHints.mouseDoubleClickInterval + 50)
            }
        }

        function test_a_long_clip_shows_ten_lines_and_scrolls_inside() {
            showClips([root.clip("long", lines(5000)), root.clip("next", "after it")])
            mouseClick(preview("long"))
            verify(waitForPolish(shelf, 1000))
            const whole = wholeText("long")
            const flick = root.named(shelf, "shelfContent")
            tryVerify(() => whole.scrolls)
            verify(whole.height <= Math.ceil(whole.line * 10.5), whole.height)
            verify(whole.height < flick.height)
            compare(whole.parts.join("\n"), lines(5000), "nothing of it is left out")
            const shown = () => root.findAll(whole, it => typeof it.text === "string" && it.visible && it.text.indexOf("line") === 0)
            verify(shown().length < 5, "only the parts in sight are laid out")

            // The keys scroll it, not the list around it.
            preview("long").forceActiveFocus(Qt.TabFocusReason)
            const outside = flick.contentY
            const inside = root.named(shelf, "shelfClipLines")
            keyClick(Qt.Key_Down)
            verify(inside.contentY > inside.originY)
            keyClick(Qt.Key_End)
            tryVerify(() => shown().some(it => it.text.endsWith("line 5000")))
            compare(flick.contentY, outside)
            keyClick(Qt.Key_Home)
            tryVerify(() => shown().some(it => it.text.startsWith("line 1\n")))
        }

        function test_one_endless_line_is_cut_between_words_and_never_in_an_emoji() {
            showClips([root.clip("m1", "a\nb")])
            mouseClick(preview("m1"))
            const whole = wholeText("m1")
            const words = "word ".repeat(3000).trim()
            const cut = whole.split("top\n" + words)
            compare(cut.slice(1).join(""), words)
            verify(cut.every(part => part.length <= 4000))
            verify(cut.slice(1, -1).every(part => part.endsWith(" ")))
            const faces = "\ud83d\ude00".repeat(5001)
            for (const part of whole.split("x" + faces))
                verify(!/^[\udc00-\udfff]|[\ud800-\udbff]$/.test(part))
            compare(whole.split("a\r\nb\rc\n\n"), ["a\nb\nc"])
        }

        function test_the_keyboard_and_a_screen_reader_open_a_clip() {
            showClips([root.clip("m1", lines(3)), root.clip("s1", "single")])
            const row = preview("m1")
            verify(row.activeFocusOnTab)
            verify(!row.Accessible.ignored)
            compare(row.Accessible.name, "line 1 line 2 line 3")
            verify(!row.Accessible.expanded)
            verify(preview("s1").Accessible.ignored, "nothing to open there")
            row.forceActiveFocus(Qt.TabFocusReason)
            keyClick(Qt.Key_Return)
            compare(shelf.openClip, "m1")
            verify(row.Accessible.expanded)
            compare(row.Accessible.name, "line 1 line 2 line 3", "still called what it is")
            keyClick(Qt.Key_Left)
            compare(shelf.openClip, "")
            keyClick(Qt.Key_Left)
            compare(shelf.openClip, "", "closed stays closed")
            keyClick(Qt.Key_Right)
            compare(shelf.openClip, "m1")
            keyClick(Qt.Key_Space)
            compare(shelf.openClip, "")
        }

        function test_an_open_clip_outlives_a_new_clip_but_not_its_own_end() {
            const long = root.clip("m1", lines(400))
            showClips([long, root.clip("s1", "single")])
            mouseClick(preview("m1"))
            verify(waitForPolish(shelf, 1000))
            root.named(shelf, "shelfClipLines").contentY = 300
            const height = shelf.openHeight
            // Another clip arrives: every row is made again.
            ClipboardHistory.setClips([root.clip("new", "just in"), long, root.clip("s1", "single")])
            compare(shelf.openClip, "m1")
            tryVerify(() => wholeText("m1") !== null)
            compare(shelf.openHeight, height)
            tryVerify(() => root.named(shelf, "shelfClipLines").contentY > 200, 1000, "and it's where it was in the text")

            // Edited down to one line, then deleted.
            ClipboardHistory.setClips([root.clip("m1", "short now")])
            compare(shelf.openClip, "")
            ClipboardHistory.setClips([long])
            shelf.setOpenClip("m1", null)
            ClipboardHistory.setClips([root.clip("s1", "single")])
            compare(shelf.openClip, "")
            compare(shelf.openExtra, 0)
        }

        function test_opening_a_clip_moves_only_with_motion() {
            const clips = [root.clip("m1", lines(6)), root.clip("m2", lines(6))]
            showClips(clips, false)
            const anim = findChild(shelf, "shelfOpenClip")
            mouseClick(preview("m1"))
            verify(!anim.running, "at once with reduced motion")
            compare(shelf.openExtra, shelf.openHeight)
            shelf.setOpenClip("", null)

            showClips(clips, true)
            mouseClick(preview("m1"))
            verify(anim.running)
            verify(shelf.openExtra < shelf.openHeight)
            tryVerify(() => !anim.running)
            compare(shelf.openExtra, shelf.openHeight)
            // Turned round halfway, it goes back from where it is.
            shelf.setOpenClip("", null)
            verify(anim.running)
            compare(shelf.closingClip, "m1")
            tryVerify(() => shelf.closingExtra < shelf.closingHeight)
            const left = shelf.closingExtra
            shelf.setOpenClip("m1", null)
            verify(Math.abs(shelf.openExtra - left) < 2, shelf.openExtra + " from " + left)
            shelf.setOpenClip("m2", null)
            tryVerify(() => !anim.running)
            compare([shelf.openClip, shelf.closingClip, shelf.closingExtra], ["m2", "", 0])
        }

        function test_what_is_on_the_clipboard_now_opens_too() {
            ClipboardHistory.setClips([])
            const live = root.shelfItems("d1")
            live.currentClip = { id: "", kind: "text", text: "two\nlines", imageDataUrl: "", deviceName: "This PC" }
            ShelfItems.setShelf(live)
            tryVerify(() => preview("live") !== null)
            waitForRendering(preview("live"), 500)
            mouseClick(preview("live"))
            compare(shelf.openClip, "live")
            verify(wholeText("live"))
            // Something else is copied.
            const next = root.shelfItems("d1")
            next.currentClip = { id: "", kind: "text", text: "other\nlines", imageDataUrl: "", deviceName: "This PC" }
            ShelfItems.setShelf(next)
            compare(shelf.openClip, "")
        }

        function test_the_files_tab_is_built_when_it_shows() {
            const items = root.shelfItems("d1")
            items.recentFiles = [{ name: "a.pdf", path: "C:/a.pdf", size: 10, deviceName: "Pixel" }]
            ShelfItems.setShelf(items)
            const cards = () => root.findAll(shelf.contentItem, item => item.label === "Show in folder").length
            compare(cards(), 0)
            shelf.filter = "files"
            compare(cards(), 1)
            shelf.filter = "all"
            compare(cards(), 0)
        }

        function test_search_matches_text_and_hides_reordering() {
            const field = root.findAll(shelf.contentItem, item => item.objectName === "shelfSearch")[0]
            verify(field)
            field.text = "  SECOND "
            compare(rowIds(), ["#Pinned", "p2"])
            verify(!shelf.canReorder)
            field.text = "nothing like this"
            compare(historyRows().length, 0)
            field.text = ""
            verify(shelf.canReorder)
        }

        // The box clips what's typed; the grey hint is as whole with that as without.
        function test_the_search_hint_is_not_cut_off_data() {
            return [{ tag: "en", text: "Search Shelf, gjpqy" }, { tag: "ar", text: "ابحث في الرف، جميع العناصر" },
                    { tag: "fa", text: "جستجو در قفسه، همهٔ چیزها" }]
        }
        function test_the_search_hint_is_not_cut_off(data) {
            const field = root.named(shelf, "shelfSearch")
            const hint = root.named(shelf, "shelfSearchHint")
            verify(hint.visible)
            const text = hint.text
            hint.text = data.text
            // Its blinking isn't a difference.
            field.cursorVisible = false
            waitForRendering(shelf.contentItem, 300)
            const clipped = grabImage(shelf.contentItem)
            field.clip = false
            waitForRendering(shelf.contentItem, 300)
            const whole = grabImage(shelf.contentItem)
            field.clip = true
            hint.text = text
            field.cursorVisible = field.activeFocus
            const at = field.mapToItem(shelf.contentItem, 0, 0)
            const middle = Math.floor(at.y + field.height / 2)
            let cut = 0
            let drawn = 0
            for (let y = Math.floor(at.y) - 8; y < at.y + field.height + 8; y++) {
                for (let x = Math.floor(at.x); x < at.x + Math.min(field.width, 200); x++) {
                    if (!Qt.colorEqual(clipped.pixel(x, y), whole.pixel(x, y)))
                        cut++
                    if (Math.abs(y - middle) < 10 && !Qt.colorEqual(whole.pixel(x, y), whole.pixel(Math.floor(at.x) - 2, middle)))
                        drawn++
                }
            }
            verify(drawn > 50)
            compare(cut, 0)
        }

        function test_move_up_and_down_name_the_right_neighbour() {
            shelf.moveClip("p1", 1)
            shelf.moveClip("p3", -1)
            shelf.moveClip("p2", 1)
            shelf.moveClip("p1", -1)
            shelf.moveClip("p3", 1)
            shelf.moveClip("r1", -1)
            compare(root.calls("movePinned").map(call => call.args), [
                ["p1", "p3"],
                ["p3", "p2"],
                ["p2", ""]
            ])
        }

        function test_queued_send_keeps_the_device_it_was_queued_for() {
            shelf.queueSendToPhone([], "hello", "")
            verify(shelf.undoPending)
            // Picking another device during the Undo doesn't move the send.
            ShelfItems.setShelf(root.shelfItems("d2"))
            shelf.commitPendingSend()
            compare(root.calls("dropToShelf").map(call => call.args[0]), ["d1"])
            verify(!shelf.sentToOnlineDevice)
            compare(shelf.sendDeviceName, "Pixel")
        }

        function test_saved_clip_send_and_undo() {
            shelf.queueSendToPhone([], "", "the copied image", "r3")
            shelf.cancelPendingSend()
            verify(shelf.undoCancelled)
            shelf.queueSendToPhone([], "", "the copied image", "r3")
            shelf.commitPendingSend()
            compare(root.calls("sendClipboardHistory").map(call => call.args), [["d1", "r3"]])
            compare(root.calls("dropToShelf").length, 0)
        }

        function test_an_open_shelf_does_not_hold_up_quitting() {
            verify(shelf.visible)
            AppController.quitting = true
            const closed = shelf.close()
            AppController.quitting = false
            verify(closed)
            verify(!shelf.visible)
        }

        function test_closing_sends_what_is_waiting() {
            shelf.queueSendToPhone([], "on the way out", "")
            shelf.dismiss()
            compare(root.calls("dropToShelf").length, 1)
            compare(root.calls("closeShelf").length, 1)
        }

        function test_clear_history_only_confirms_full_clear() {
            const button = root.buttons(shelf.contentItem, "Clear history")[0]
            verify(button)
            button.clicked()
            const menu = findChild(shelf, "shelfClearMenu")
            verify(menu.opened)
            menu.chosen("15")
            compare(root.calls("clearRange")[0].args, [15])
            menu.close()
            button.clicked()
            menu.chosen("all")
            menu.close()
            compare(root.calls("clearAll").length, 0)
            compare(root.calls("clearUnpinned").length, 0)
            const confirm = root.buttons(shelf.contentItem, "Clear")
            compare(confirm.length, 1)
            confirm[0].clicked()
            // Pinned clips stay unless asked (#1303).
            compare(root.calls("clearUnpinned").length, 1)
            compare(root.calls("clearAll").length, 0)
        }

        function test_clear_all_removes_pins_only_when_ticked() {
            const button = root.buttons(shelf.contentItem, "Clear history")[0]
            const menu = findChild(shelf, "shelfClearMenu")
            const removePinned = findChild(shelf, "shelfClearRemovePinned")
            verify(removePinned)
            button.clicked()
            menu.chosen("all")
            menu.close()
            verify(!removePinned.selected, "off by default")
            removePinned.clicked()
            verify(removePinned.selected)
            root.buttons(shelf.contentItem, "Clear")[0].clicked()
            compare(root.calls("clearAll").length, 1)
            compare(root.calls("clearUnpinned").length, 0)
            // It's off again the next time it asks.
            button.clicked()
            menu.chosen("all")
            menu.close()
            verify(!removePinned.selected)
        }

        // Two Escape shortcuts at once run neither (tst_escapeshortcuts).
        function test_escape_closes_the_incognito_menu_only() {
            const menu = findChild(shelf, "shelfIncognitoMenu")
            findChild(shelf, "shelfIncognito").clicked()
            verify(menu.opened)
            verify(shelf.anyMenuOpen)
            verify(!findChild(shelf, "shelfCancelShortcut").enabled)
            menu.close()
            verify(!shelf.anyMenuOpen)
            verify(findChild(shelf, "shelfCancelShortcut").enabled)
        }

        // Up and down is how a finger scrolls the list; a mouse has its wheel.
        function test_a_finger_going_up_scrolls_and_does_not_take_the_card() {
            const from = Qt.point(50, 50)
            const finger = (x, y) => ({ x: x, y: y, source: Qt.MouseEventSynthesizedByQt })
            const mouse = (x, y) => ({ x: x, y: y, source: Qt.MouseEventNotSynthesized })
            verify(!shelf.dragsOut(finger(52, 10), from))
            verify(shelf.dragsOut(finger(80, 45), from))
            verify(shelf.dragsOut(mouse(52, 10), from))
            verify(!shelf.dragsOut(mouse(54, 52), from), "not yet")
        }

        function test_incognito_toggle_indicates_when_recording_paused() {
            const button = findChild(shelf, "shelfIncognito")
            const notice = findChild(shelf, "shelfIncognitoNotice")
            const menu = findChild(shelf, "shelfIncognitoMenu")
            verify(!notice.visible)
            // Turning it on asks for how long (#1611).
            button.clicked()
            verify(menu.opened)
            compare(menu.entries.map(e => e.key), ["15", "60", "0"])
            menu.chosen("0")
            menu.close()
            verify(notice.visible)
            verify(JSON.parse(ClipboardOverlays.clipboardHistoryPolicy).incognito)
            compare(findChild(notice, "shelfIncognitoNoticeText").text, "Incognito is on. New clips aren't saved.")
            // Turning it off doesn't ask.
            button.clicked()
            verify(!menu.opened)
            verify(!notice.visible)
        }

        // Timed incognito says how long it has left, and ends by itself (#1611).
        function test_timed_incognito_shows_the_time_left() {
            const button = findChild(shelf, "shelfIncognito")
            const notice = findChild(shelf, "shelfIncognitoNotice")
            const menu = findChild(shelf, "shelfIncognitoMenu")
            // The clock's last tick is seconds old when incognito starts.
            shelf.incognitoNow = Date.now() - 9000
            button.clicked()
            menu.chosen("60")
            menu.close()
            compare(ClipboardOverlays.incognitoStarts[ClipboardOverlays.incognitoStarts.length - 1], 60)
            verify(notice.visible)
            compare(findChild(notice, "shelfIncognitoNoticeText").text, "Incognito ends in 60 min. New clips aren't saved.")
            shelf.incognitoNow = Date.now() + 59.5 * 60000
            compare(findChild(notice, "shelfIncognitoNoticeText").text, "Incognito ends in 1 min. New clips aren't saved.")
            // The app ends it when the time comes.
            ClipboardOverlays.clipboardHistoryPolicy = JSON.stringify({ incognito: false, items: 50, seconds: 604800, until: 0 })
            verify(!notice.visible)
            shelf.incognitoNow = Date.now()
        }

        function test_geometry_is_clamped_to_current_work_area() {
            compare(shelf.clampGeometry([9000, -9000, 1000, 120], [100, 50, 700, 550]),
                    [100, 50, 700, 420])
            if (shelf.compositorPlacesWindow)
                return
            Preferences.shelfGeometry = "[200,100,540,700]"
            shelf.restoreGeometry()
            compare([shelf.x, shelf.y, shelf.width, shelf.height], [200, 100, 540, 700])
        }

        function test_close_after_copy_requires_success_and_unpinned_shelf() {
            Preferences.shelfControls = '{"closeOnCopy":true}'
            shelf.copyHistoryClip("r1")
            compare(root.calls("closeShelf").length, 0)

            shelf.keepOpen = false
            ClipboardOverlays.shelfCopySucceeds = false
            shelf.copyHistoryClip("r1")
            compare(root.calls("closeShelf").length, 0)

            ClipboardOverlays.shelfCopySucceeds = true
            shelf.copyHistoryClip("r1")
            compare(root.calls("closeShelf").length, 1)
        }

        function test_edge_opened_shelf_respects_pin() {
            shelf.edgeZone = Qt.rect(1916, 380, 4, 200)
            // Opened by hover, it never took focus.
            shelf.wasActive = false
            verify(!shelf.edgeCanDismiss)
            shelf.keepOpen = false
            verify(shelf.edgeCanDismiss)
            // Clicked into to type: the pointer leaving no longer closes it.
            shelf.wasActive = true
            verify(!shelf.edgeCanDismiss)
        }

        function test_click_outside_closes_unless_pinned_open() {
            shelf.requestActivate()
            tryVerify(() => shelf.active)
            other.requestActivate()
            tryVerify(() => other.active)
            wait(50)
            compare(root.calls("closeShelf").length, 0)

            shelf.keepOpen = false
            shelf.requestActivate()
            tryVerify(() => shelf.active)
            other.requestActivate()
            tryVerify(() => root.calls("closeShelf").length === 1)
        }

        function test_opening_the_shelf_puts_typing_in_search() {
            const field = root.findAll(shelf.contentItem, item => item.objectName === "shelfSearch")[0]
            tryVerify(() => field.activeFocus)
        }

        function test_opens_without_focus_over_a_full_screen_app() {
            loader.active = false
            ClipboardOverlays.shelfCalls = []
            ClipboardOverlays.shelfNoActivate = true
            loader.active = true
            tryVerify(() => loader.item && loader.item.visible)
            verify(shelf.noActivate)
            verify(shelf.flags & Qt.WindowDoesNotAcceptFocus)
            leaveShelfUnfocused()
            wait(50)
            verify(lastWatch() !== true)

            // Not pinned open: a click outside it closes it.
            shelf.keepOpen = false
            tryVerify(() => lastWatch() === true)
            shelf.keepOpen = true
            tryVerify(() => lastWatch() === false)
            shelf.keepOpen = false
            tryVerify(() => lastWatch() === true)

            // A press in search takes focus, so losing it closes the Shelf again.
            const focusArea = root.findAll(shelf.contentItem, item => item.objectName === "shelfSearchFocus")[0]
            verify(focusArea && focusArea.enabled)
            shelf.promote()
            verify(!shelf.noActivate)
            verify(!(shelf.flags & Qt.WindowDoesNotAcceptFocus))
            verify(!focusArea.enabled)
            tryVerify(() => lastWatch() === false)
            compare(root.calls("closeShelf").length, 0)
        }

        function test_refused_focus_falls_back_to_watching_clicks() {
            // It had focus once: losing it closes the Shelf, nothing to watch.
            leaveShelfUnfocused()
            shelf.checkActivation()
            verify(!shelf.focusRefused)

            // Windows never gave it focus.
            shelf.wasActive = false
            shelf.checkActivation()
            verify(shelf.focusRefused)
            wait(50)
            verify(lastWatch() !== true)
            shelf.keepOpen = false
            tryVerify(() => lastWatch() === true)
            compare(root.calls("closeShelf").length, 0)

            // Focus arrives after all: the watch stops, and click-away works as usual.
            shelf.requestActivate()
            tryVerify(() => shelf.active)
            tryVerify(() => lastWatch() === false)
            other.requestActivate()
            tryVerify(() => root.calls("closeShelf").length === 1)
        }

        function test_focused_shelf_never_watches() {
            shelf.keepOpen = false
            shelf.requestActivate()
            tryVerify(() => shelf.active)
            shelf.checkActivation()
            verify(!shelf.focusRefused)
            verify(!shelf.watchOutside)
            wait(50)
            compare(root.calls("watchOutside").length, 0)
        }

        // Dragging a file in from Explorer starts with a press there, which takes
        // focus from the Shelf. It waits for that press to let go: a drop on it
        // keeps it open, a press that ends anywhere else closes it (#1324).
        function test_a_press_away_waits_to_see_where_it_lets_go() {
            shelf.keepOpen = false
            shelf.requestActivate()
            tryVerify(() => shelf.active)
            ClipboardOverlays.pointerHeld = true
            other.requestActivate()
            tryVerify(() => shelf.heldAway)
            wait(150)
            compare(root.calls("closeShelf").length, 0)
            verify(!shelf.watchOutside)

            shelf.acceptDrop(["file:///C:/Users/me/photo.jpg"], "")
            ClipboardOverlays.pointerHeld = false
            tryVerify(() => !shelf.heldAway)
            wait(100)
            compare(root.calls("closeShelf").length, 0)
            verify(shelf.undoPending, "the drop is on its way, with Undo")
            // Open without focus now, so a click outside it closes it.
            tryVerify(() => lastWatch() === true)
            ClipboardOverlays.shelfPressedAway()
            tryVerify(() => root.calls("closeShelf").length === 1)
        }

        function test_a_press_away_that_drops_nothing_closes_on_release() {
            shelf.keepOpen = false
            shelf.requestActivate()
            tryVerify(() => shelf.active)
            ClipboardOverlays.pointerHeld = true
            other.requestActivate()
            tryVerify(() => shelf.heldAway)
            wait(100)
            compare(root.calls("closeShelf").length, 0)
            ClipboardOverlays.pointerHeld = false
            tryVerify(() => root.calls("closeShelf").length === 1)
        }

        // Without focus (over a full-screen app) a press outside comes from the
        // mouse watch, and waits the same way.
        function test_a_watched_press_outside_waits_for_release_too() {
            loader.active = false
            ClipboardOverlays.shelfCalls = []
            ClipboardOverlays.shelfNoActivate = true
            loader.active = true
            tryVerify(() => loader.item && loader.item.visible)
            leaveShelfUnfocused()
            shelf.keepOpen = false
            tryVerify(() => lastWatch() === true)

            ClipboardOverlays.pointerHeld = true
            ClipboardOverlays.shelfPressedAway()
            verify(shelf.heldAway)
            tryVerify(() => lastWatch() === false)
            wait(100)
            compare(root.calls("closeShelf").length, 0)
            ClipboardOverlays.pointerHeld = false
            tryVerify(() => root.calls("closeShelf").length === 1)
        }

        // Turning off the device label hides it under clips while keeping the time (#1280).
        function test_device_label_setting_hides_device_but_keeps_time() {
            const expectedTime = new Date(1765000000 * 1000).toLocaleString(Qt.locale(), Locale.ShortFormat)
            verify(shelf.showClipDevice, "shown by default")
            let details = root.findAll(shelf.contentItem, item => item.objectName === "shelfClipDetails" && item.visible)
            compare(details.length, 6)
            verify(details.every(item => item.text.indexOf("From Pixel") === 0 && item.text.indexOf(expectedTime) >= 0))

            Preferences.shelfControls = '{"showClipDevice":false}'
            verify(!shelf.showClipDevice)
            details = root.findAll(shelf.contentItem, item => item.objectName === "shelfClipDetails" && item.visible)
            compare(details.length, 6, "timestamp keeps every row visible")
            for (let i = 0; i < details.length; i++)
                compare(details[i].text, expectedTime)

            const field = root.findAll(shelf.contentItem, item => item.objectName === "shelfSearch")[0]
            field.text = "Pixel"
            compare(historyRows().length, 0, "hidden device names don't match search")
            Preferences.shelfControls = '{"showClipDevice":true}'
            verify(historyRows().length > 0)
            field.text = ""
        }

        // The configured delay maps to milliseconds; 0 (default) closes immediately (#1344).
        function test_auto_close_delay_reads_configured_seconds() {
            compare(shelf.autoCloseMs, 0)
            const offered = [0, 5, 15, 30, 60, 300, 900]
            for (let i = 0; i < offered.length; i++) {
                Preferences.shelfControls = JSON.stringify({ autoCloseSeconds: offered[i] })
                compare(shelf.autoCloseMs, offered[i] * 1000)
            }
        }

        // During the auto-close delay the Shelf stays open and usable; coming back cancels it (#1344).
        function test_auto_close_delay_waits_and_cancels_when_returning() {
            shelf.keepOpen = false
            shelf.autoCloseMs = 150
            shelf.requestActivate()
            tryVerify(() => shelf.active)

            other.requestActivate()
            tryVerify(() => other.active && !shelf.active)
            tryVerify(() => shelf.autoClosePending)
            compare(root.calls("closeShelf").length, 0, "stays open during the delay")

            // Returning focus cancels the countdown.
            shelf.requestActivate()
            tryVerify(() => shelf.active)
            verify(!shelf.autoClosePending)
            wait(220)
            compare(root.calls("closeShelf").length, 0)

            // Leaving again restarts it and closes once it runs out.
            other.requestActivate()
            tryVerify(() => other.active && !shelf.active)
            tryVerify(() => shelf.autoClosePending)
            tryVerify(() => root.calls("closeShelf").length === 1, 1000)
        }

        function test_focus_lost_during_native_drag_closes_after_drag() {
            shelf.keepOpen = false
            shelf.nativeDragActive = true
            other.requestActivate()
            tryVerify(() => other.active && !shelf.active)
            compare(root.calls("closeShelf").length, 0)
            shelf.nativeDragActive = false
            tryVerify(() => root.calls("closeShelf").length === 1)
        }

        function test_cancelled_hover_drag_keeps_the_close_delay() {
            const drag = Qt.createQmlObject('import QtQuick; Item { x: 30; y: 30; width: 5; height: 5 }',
                                           shelf.contentItem)
            shelf.keepOpen = false
            shelf.autoCloseMs = 150
            other.requestActivate()
            tryVerify(() => shelf.autoClosePending)
            drag.Drag.active = true
            tryVerify(() => drag.Drag.target !== null)
            wait(210)
            verify(shelf.autoClosePending)
            drag.Drag.cancel()
            tryVerify(() => root.calls("closeShelf").length === 1, 1000)
        }

        // A pinned Shelf ignores the auto-close delay, and pinning during a countdown cancels it (#1344).
        function test_pinned_shelf_ignores_auto_close_delay() {
            shelf.keepOpen = true
            shelf.autoCloseMs = 100
            shelf.requestActivate()
            tryVerify(() => shelf.active)
            other.requestActivate()
            tryVerify(() => other.active && !shelf.active)
            wait(180)
            verify(!shelf.autoClosePending)
            compare(root.calls("closeShelf").length, 0)

            shelf.keepOpen = false
            shelf.requestActivate()
            tryVerify(() => shelf.active)
            other.requestActivate()
            tryVerify(() => shelf.autoClosePending)
            shelf.keepOpen = true
            verify(!shelf.autoClosePending)
            wait(180)
            compare(root.calls("closeShelf").length, 0)
        }

        // Esc and the Close button still close the Shelf at once even with a long delay (#1344).
        function test_close_button_and_esc_close_immediately_during_delay() {
            shelf.keepOpen = false
            Preferences.shelfControls = '{"autoCloseSeconds":900}'
            compare(shelf.autoCloseMs, 900000)
            const closeBtn = findChild(shelf, "shelfClose")
            verify(closeBtn)
            closeBtn.clicked()
            compare(root.calls("closeShelf").length, 1)

            loader.active = false
            ClipboardOverlays.shelfCalls = []
            loader.active = true
            tryVerify(() => loader.item && loader.item.visible)
            shelf.keepOpen = false
            compare(shelf.autoCloseMs, 900000)
            const cancel = findChild(shelf, "shelfCancelShortcut")
            verify(cancel && cancel.enabled)
            cancel.activated()
            compare(root.calls("closeShelf").length, 1)
        }

        // Over a full-screen app (noActivate), clicking outside starts the delay without
        // restarting it on later outside clicks; interacting cancels it and resumes watching (#1344).
        function test_no_activate_shelf_uses_auto_close_delay() {
            loader.active = false
            ClipboardOverlays.shelfCalls = []
            ClipboardOverlays.shelfNoActivate = true
            loader.active = true
            tryVerify(() => loader.item && loader.item.visible)
            leaveShelfUnfocused()
            shelf.autoCloseMs = 150
            shelf.keepOpen = false
            tryVerify(() => lastWatch() === true)

            ClipboardOverlays.shelfPressedAway()
            verify(shelf.autoClosePending)
            tryVerify(() => lastWatch() === false, 500, "stops watching outside clicks during countdown")
            compare(root.calls("closeShelf").length, 0)

            // Using the Shelf cancels the countdown and resumes watching.
            shelf.copyHistoryClip("r1")
            verify(!shelf.autoClosePending)
            tryVerify(() => lastWatch() === true)
            wait(220)
            compare(root.calls("closeShelf").length, 0)

            // A later click outside runs the delay to completion.
            ClipboardOverlays.shelfPressedAway()
            verify(shelf.autoClosePending)
            tryVerify(() => root.calls("closeShelf").length === 1, 1000)
        }

        // External drags unwind pointer delivery via Qt.callLater before running the nested OS
        // drag loop, refuse re-entrant drags, and skip starting if the Shelf closes first (#1354).
        function test_native_drag_defers_past_pointer_delivery() {
            shelf.nativeDrag("clip", "r1", "a plain note")
            verify(shelf.nativeDragActive, "marks drag active before unwinding")
            compare(root.calls("startShelfDrag").length, 0, "does not enter OS drag synchronously")

            // A second drag queued while the first is pending is ignored.
            shelf.nativeDrag("clip", "r2", "https://example.com/page")
            tryVerify(() => root.calls("startShelfDrag").length === 1, 1000)
            compare(root.calls("startShelfDrag")[0].args, ["clip", "r1", "a plain note"])
            verify(!shelf.nativeDragActive, "clears active flag after drag ends")

            // Closing before the deferred callback runs cancels the drag cleanly.
            ClipboardOverlays.shelfCalls = []
            shelf.nativeDrag("file", "/tmp/a.txt", "a.txt")
            verify(shelf.nativeDragActive)
            shelf.dismiss()
            tryVerify(() => !shelf.nativeDragActive, 1000)
            compare(root.calls("startShelfDrag").length, 0)
        }

        // ---- How the rows move (docs/technical/motion.md) ----

        // The row of a clip in its list, and where it's drawn in the window.
        function slotOf(id) {
            for (let item = preview(id); item; item = item.parent) {
                if (item.rid === id && item.glide)
                    return item
            }
            return null
        }
        function drawnAt(id) { return slotOf(id).mapToItem(null, 0, 0).y }
        function slots() { return root.findAll(shelf.contentItem, it => it.rid !== undefined && it.glide !== undefined) }
        function still() {
            return !shelf.placing && slots().every(slot => !slot.glide.moving && !slot.glide.leaving && !slot.layer.enabled)
                && root.findAll(shelf.contentItem, it => it.moving === true).length === 0
        }
        function fillStill(clips) {
            Appearance.reduceMotion = true
            ClipboardHistory.setClips(clips)
            verify(waitForPolish(shelf, 1000) || true)
            tryVerify(() => slots().length > 0)
            // Past what has only just been made.
            wait(160)
            Appearance.reduceMotion = false
            tryVerify(still, 2000, "nothing moves to begin with")
        }
        function notes(...ids) { return ids.map(id => root.clip(id, "note " + id)) }

        function test_a_new_clip_comes_in_and_the_others_make_room() {
            fillStill(notes("a", "b", "c"))
            const a = slotOf("a")
            const top = drawnAt("a")
            ClipboardHistory.setClips(notes("new", "a", "b", "c"))
            compare(slotOf("a"), a, "it's the same row")
            verify(drawnAt("a") < top + 20, "on its way from where it was: " + drawnAt("a") + " from " + top)
            verify(slotOf("new").opacity < 0.5)
            verify(a.layer.enabled, "as one picture")
            tryVerify(() => still() && drawnAt("a") === top + 60 && drawnAt("new") === top, 2000)
            compare(slotOf("new").opacity, 1)
            // The next one, in the middle of it.
            ClipboardHistory.setClips(notes("n2", "new", "a", "b", "c"))
            tryVerify(() => drawnAt("a") > top + 75, 1000)
            const at = drawnAt("a")
            ClipboardHistory.setClips(notes("n3", "n2", "new", "a", "b", "c"))
            verify(Math.abs(drawnAt("a") - at) < 2, "no jump: " + at + " to " + drawnAt("a"))
            tryVerify(() => still() && drawnAt("a") === top + 180, 2000)
        }

        function test_a_deleted_clip_goes_and_the_others_close_the_gap() {
            fillStill(notes("a", "b", "c", "d"))
            const c = slotOf("c")
            const from = drawnAt("c")
            const list = root.named(shelf, "shelfContent")
            ClipboardHistory.setClips(notes("a", "c", "d"))
            compare(shelf.visibleRecentClips.length, 3, "out of the list at once")
            verify(!slotOf("b").visible && slotOf("b").glide.leaving, "and still seen going")
            compare(slotOf("c"), c)
            verify(drawnAt("c") > from - 20, "on its way: " + drawnAt("c"))
            tryVerify(() => preview("b") === null && still(), 2000)
            compare(drawnAt("c"), from - 60)
            compare(shelf.clipsByKey["b"], undefined, "nothing of it is kept")
            tryCompare(list, "contentHeight", 23 + 6 + 3 * 60 - 6)
        }

        // Deleted at the very end of a long list, which goes back by a row.
        function test_at_the_end_of_the_list_nothing_jumps() {
            const clips = manyClips(30)
            fillStill(clips)
            const flick = root.named(shelf, "shelfContent")
            flick.contentY = flick.contentHeight - flick.height
            tryVerify(() => preview("c29") !== null && preview("c24") !== null)
            wait(160)
            tryVerify(still, 2000)
            const last = drawnAt("c29"), above = drawnAt("c25")
            const was = flick.contentY
            clips.splice(27, 1)
            ClipboardHistory.setClips(clips)
            tryCompare(flick, "contentY", was - 60, 1000)
            verify(Math.abs(drawnAt("c29") - last) < 3, "the last one stays: " + drawnAt("c29") + " was " + last)
            verify(drawnAt("c25") < above + 30, "and the ones above come down: " + drawnAt("c25") + " was " + above)
            tryVerify(still, 2000)
            compare(drawnAt("c29"), last)
            compare(drawnAt("c25"), above + 60)
        }

        function test_it_comes_back_while_it_goes() {
            fillStill(notes("a", "b", "c"))
            const b = slotOf("b")
            ClipboardHistory.setClips(notes("a", "c"))
            verify(b.glide.leaving)
            ClipboardHistory.setClips(notes("a", "b", "c"))
            const rows = slots().map(slot => slot.rid)
            compare(rows.filter(rid => rid === "b").length, 1, "once")
            verify(slotOf("b") !== b && slotOf("b").visible)
            tryVerify(still, 2000)
            wait(200)
            verify(preview("b") !== null, "the first going doesn't take it along")
            compare(drawnAt("c") - drawnAt("a"), 120)
        }

        function test_a_pin_that_moves_travels_to_its_place() {
            const pins = ids => ids.map(id => root.clip(id, "pin " + id, { pinned: true }))
            fillStill(pins(["p1", "p2", "p3"]))
            const p3 = slotOf("p3")
            const from = drawnAt("p3")
            ClipboardHistory.setClips(pins(["p3", "p1", "p2"]))
            compare(slotOf("p3"), p3)
            verify(waitForPolish(shelf, 1000))
            verify(drawnAt("p3") > from - 60, "on its way up: " + drawnAt("p3"))
            tryVerify(() => still() && drawnAt("p3") === from - 120, 2000)
        }

        function test_a_filter_and_a_search_put_the_rows_there_at_once() {
            fillStill(manyClips(12))
            shelf.filter = "links"
            const flick = root.named(shelf, "shelfContent")
            verify(flick.layer.enabled, "the list comes as one picture")
            verify(flick.mapToItem(null, 0, 0).x > 20, "from the side it went to")
            verify(slots().every(slot => !slot.glide.moving && !slot.glide.leaving))
            tryVerify(still, 2000)
            shelf.filter = "all"
            verify(flick.mapToItem(null, 0, 0).x < 0, "and back")
            tryVerify(still, 2000)
            verify(!flick.layer.enabled)
            root.named(shelf, "shelfSearch").text = "note"
            compare(shelf.visibleRecentClips.length, 6)
            verify(!flick.layer.enabled)
            verify(slots().every(slot => !slot.glide.moving && !slot.glide.leaving))
            tryVerify(still, 2000)
        }

        function test_scrolling_moves_no_row_by_itself() {
            fillStill(manyClips(60))
            const flick = root.named(shelf, "shelfContent")
            for (let y = 0; y < 1500; y += 90) {
                flick.contentY = y
                wait(20)
                verify(slots().every(slot => !slot.glide.moving), "at " + y)
                verify(!flick.layer.enabled)
            }
        }

        function test_pinned_folds_and_the_list_goes_along() {
            fillStill([root.clip("p1", "pin", { pinned: true })].concat(notes("a")))
            const body = root.named(shelf, "shelfPinnedBody")
            const from = drawnAt("a")
            shelf.setPinnedCollapsed(true)
            compare(body.implicitHeight, 0)
            verify(body.moving && preview("p1").visible, "its clips are still seen")
            verify(waitForPolish(shelf, 1000))
            verify(drawnAt("a") > from - 20, "on its way: " + drawnAt("a"))
            // Turned round in the middle.
            tryVerify(() => drawnAt("a") < from - 25, 1000)
            const at = drawnAt("a")
            shelf.setPinnedCollapsed(false)
            verify(waitForPolish(shelf, 1000))
            verify(Math.abs(drawnAt("a") - at) < 25, "no jump, it only goes on for a moment: " + at + " to " + drawnAt("a"))
            tryVerify(() => still() && drawnAt("a") === from, 2000)
        }

        // A clip that opens moves the list itself: nothing glides behind it.
        function test_an_opening_clip_moves_the_rows_with_it() {
            fillStill([root.clip("m1", lines(5)), root.clip("s1", "one")])
            const from = drawnAt("s1")
            mouseClick(preview("m1"))
            const anim = findChild(shelf, "shelfOpenClip")
            while (anim.running) {
                verify(!slotOf("s1").glide.moving)
                compare(drawnAt("s1"), from + shelf.openExtra)
                wait(10)
            }
            compare(drawnAt("s1"), from + shelf.openHeight)
            tryVerify(still, 2000)
        }

        // What it's for: a press, the focus and a double click outlive a new clip.
        function test_a_new_clip_leaves_the_focus_and_the_row_alone() {
            fillStill([root.clip("m1", lines(3)), root.clip("s1", "one")])
            const row = preview("m1")
            row.forceActiveFocus(Qt.TabFocusReason)
            ClipboardHistory.setClips([root.clip("new", "just in"), root.clip("m1", lines(3)), root.clip("s1", "one")])
            verify(row.activeFocus)
            compare(preview("m1"), row)
            keyClick(Qt.Key_Return)
            compare(shelf.openClip, "m1")
            tryVerify(still, 2000)
            // On its way, a row is clicked where it's seen.
            ClipboardHistory.setClips(notes("a", "b", "c"))
            tryVerify(still, 2000)
            ClipboardHistory.setClips(notes("b", "c"))
            const at = preview("c").mapToItem(shelf.contentItem, 40, 20)
            doubleTapAt(at)
            compare(root.calls("pasteClip").map(call => call.args), [["c"]])
        }
        function doubleTapAt(at) {
            for (let i = 0; i < 2; i++) {
                touchEvent(shelf.contentItem).press(0, shelf.contentItem, at.x, at.y).commit()
                touchEvent(shelf.contentItem).release(0, shelf.contentItem, at.x, at.y).commit()
            }
        }

        function test_closed_while_a_clip_goes() {
            failOnWarning(/TypeError|ReferenceError|Binding loop/)
            fillStill(notes("a", "b", "c"))
            ClipboardHistory.setClips(notes("a", "c"))
            verify(slotOf("b").glide.leaving)
            loader.active = false
            wait(300)
        }

        function test_a_new_photo_leaves_the_cards() {
            const items = root.shelfItems("d1")
            items.latestPhoto = { id: "1", name: "one.jpg", localPath: "C:/one.jpg", thumbUrl: "" }
            ShelfItems.setShelf(items)
            shelf.filter = "files"
            const cards = () => root.findAll(shelf.contentItem, it => it.itemData !== undefined && it.thumbSource !== undefined)
            const photo = cards()[0]
            verify(photo.hasItem && photo.visible)
            items.latestPhoto = { id: "2", name: "two.jpg", localPath: "C:/two.jpg", thumbUrl: "" }
            ShelfItems.setShelf(items)
            compare(cards()[0], photo)
            compare(photo.targetRef, "C:/two.jpg")
        }

        // Double-clicking a clip pastes into the active window by default (#1414),
        // and falls back to copy-only when pasteOnDoubleClick is off (#1285).
        function test_double_click_pastes_or_copies_clipboard_history_item() {
            const pinnedRow = root.named(shelf, "shelfClipPreview_p1")
            const textRow = root.named(shelf, "shelfClipPreview_r1")
            verify(pinnedRow && textRow)
            waitForRendering(textRow, 500)

            // Single click does not paste or copy.
            mouseClick(pinnedRow)
            compare(root.calls("pasteClip").length, 0)
            compare(root.calls("copyClip").length, 0)

            // Default (pasteOnDoubleClick on): double-click pastes a text clip; pinned Shelf stays open.
            verify(shelf.pasteOnDoubleClick)
            doubleTap(textRow)
            compare(root.calls("pasteClip").map(call => call.args), [["r1"]])
            compare(root.calls("closeShelf").length, 0)

            // Filter to images and double-click an image clip.
            shelf.filter = "images"
            const imageRow = root.named(shelf, "shelfClipPreview_r3")
            verify(imageRow)
            waitForRendering(imageRow, 500)
            doubleTap(imageRow)
            compare(root.calls("pasteClip").map(call => call.args), [["r1"], ["r3"]])

            // Unpinned Shelf closes automatically after pasting, even with closeOnCopy off.
            shelf.filter = "all"
            const closeRow = root.named(shelf, "shelfClipPreview_p1")
            verify(closeRow)
            waitForRendering(closeRow, 500)
            shelf.keepOpen = false
            doubleTap(closeRow)
            compare(root.calls("closeShelf").length, 1)

            // Copy-only fallback ("copied") respects closeOnCopy.
            loader.active = false
            ClipboardOverlays.shelfCalls = []
            ClipboardOverlays.shelfPasteOutcome = "copied"
            Preferences.shelfControls = '{"closeOnCopy":false}'
            loader.active = true
            tryVerify(() => loader.item && loader.item.visible)
            shelf.keepOpen = false
            shelf.pasteHistoryClip("r1")
            compare(root.calls("pasteClip").map(call => call.args), [["r1"]])
            compare(root.calls("closeShelf").length, 0)
            Preferences.shelfControls = '{"closeOnCopy":true}'
            shelf.pasteHistoryClip("r1")
            compare(root.calls("closeShelf").length, 1)

            // With pasteOnDoubleClick turned off, double-clicking copies only.
            loader.active = false
            ClipboardOverlays.shelfCalls = []
            ClipboardOverlays.shelfPasteOutcome = "pasted"
            Preferences.shelfControls = '{"pasteOnDoubleClick":false,"closeOnCopy":true}'
            loader.active = true
            tryVerify(() => loader.item && loader.item.visible)
            shelf.keepOpen = false
            const copyOnlyRow = root.named(shelf, "shelfClipPreview_p1")
            verify(copyOnlyRow)
            waitForRendering(copyOnlyRow, 500)
            doubleTap(copyOnlyRow)
            compare(root.calls("pasteClip").length, 0)
            compare(root.calls("copyClip").map(call => call.args), [["p1"]])
            compare(root.calls("closeShelf").length, 1)

            // With history empty, double-clicking the live clipboard item pastes (or copies when off).
            loader.active = false
            ClipboardOverlays.shelfCalls = []
            Preferences.shelfControls = "{}"
            ClipboardHistory.setClips([])
            const live = root.shelfItems("d1")
            live.currentClip = { id: "", kind: "text", text: "live clip", imageDataUrl: "", deviceName: "This PC" }
            ShelfItems.setShelf(live)
            loader.active = true
            tryVerify(() => loader.item && loader.item.visible)
            shelf.keepOpen = true
            const liveRow = root.named(shelf, "shelfClipPreview_live")
            verify(liveRow)
            waitForRendering(liveRow, 500)
            doubleTap(liveRow)
            compare(root.calls("pasteClip").map(call => call.args), [[""]])
            Preferences.shelfControls = '{"pasteOnDoubleClick":false}'
            // Wait past the double-click window so TapHandler counts a fresh double-tap, not taps 3-4.
            wait(Qt.styleHints.mouseDoubleClickInterval + 50)
            doubleTap(liveRow)
            compare(root.calls("activateShelfItem").map(call => call.args), [["clip", "copy", ""]])
        }

        // The active filter pill has a clear selected look on every theme (#1296).
        function test_active_filter_pill_shows_selected_state_across_themes() {
            const allChip = root.named(shelf, "shelfFilterChip_all")
            const textChip = root.named(shelf, "shelfFilterChip_text")
            const marker = root.named(shelf, "shelfFilterMarker")
            verify(allChip && textChip && marker)
            const marks = chip => marker.visible && marker.x === chip.x && marker.y === chip.y
                && marker.width === chip.width && marker.height === chip.height

            const cases = [
                { theme: "bloom", mode: "light", seed: "honey" },
                { theme: "bloom", mode: "dark", seed: "honey" },
                { theme: "bloom", mode: "light", seed: "black" },
                { theme: "bloom", mode: "dark", seed: "black" },
                { theme: "hive", mode: "light", seed: "" },
                { theme: "hive", mode: "dark", seed: "" },
                { theme: "fluent", mode: "light", seed: "" },
                { theme: "fluent", mode: "dark", seed: "" },
                { theme: "graphite", mode: "light", seed: "" },
                { theme: "graphite", mode: "dark", seed: "" },
                { theme: "glass", mode: "dark", seed: "" }
            ]
            for (const c of cases) {
                Preferences.theme = c.theme
                Preferences.colorMode = c.mode
                Preferences.seed = c.seed
                shelf.filter = "all"
                verify(allChip.selected && !textChip.selected)
                // The marker is the selected one's fill, over the chips' own.
                verify(marks(allChip), "the marker is behind it")
                verify(!Qt.colorEqual(marker.color, textChip.restFill),
                    c.theme + " " + c.mode + " " + c.seed + ": selected chip fill differs from unselected")
                if (c.theme !== "glass") {
                    verify(marker.border.width > 0,
                        c.theme + " " + c.mode + ": selected chip has a visible border")
                }

                // Clicking another filter pill moves the selected look to it.
                textChip.clicked()
                compare(shelf.filter, "text")
                verify(textChip.selected && !allChip.selected)
                verify(marks(textChip))
            }
        }

        // Clip items use the pointing hand cursor; pinned drag handles use open hand
        // on hover and closed hand while held or dragging (#1376).
        function test_clip_and_reorder_handle_cursors() {
            const clipPreview = root.named(shelf, "shelfClipPreview_r1")
            const handle = root.named(shelf, "shelfReorderHandle_p1")
            verify(clipPreview && handle)
            waitForRendering(handle, 500)

            const clipHover = findChild(clipPreview, "shelfClipCursor_r1")
            const handleHover = findChild(handle, "shelfReorderCursor_p1")
            const dragOverlay = findChild(shelf, "shelfPinDragCursor")
            verify(clipHover && handleHover && dragOverlay)

            compare(clipHover.cursorShape, Qt.PointingHandCursor)
            compare(handleHover.cursorShape, Qt.OpenHandCursor)
            verify(!dragOverlay.parent.visible)

            // Holding and dragging the handle switches the cursor to ClosedHandCursor.
            mousePress(handle, handle.width / 2, handle.height / 2, Qt.LeftButton)
            tryCompare(handleHover, "cursorShape", Qt.ClosedHandCursor)
            mouseMove(handle, handle.width / 2, handle.height / 2 + 40)
            tryVerify(() => dragOverlay.parent.visible)
            compare(dragOverlay.cursorShape, Qt.ClosedHandCursor)
            compare(clipHover.cursorShape, Qt.ClosedHandCursor)
            mouseRelease(handle, handle.width / 2, handle.height / 2 + 40, Qt.LeftButton)

            tryCompare(handleHover, "cursorShape", Qt.OpenHandCursor)
            compare(clipHover.cursorShape, Qt.PointingHandCursor)
            verify(!dragOverlay.parent.visible)
        }

        // Drag-reordering and Move up/down work in every filter (Text, Links, Images)
        // and keep one consistent pinned order without disturbing hidden pins (#1393).
        function test_reorder_pinned_items_in_filtered_views() {
            ClipboardHistory.setClips([
                root.clip("t1", "text one", { pinned: true }),
                root.clip("l1", "https://one.example", { pinned: true }),
                root.clip("i1", "", { kind: "image", pinned: true }),
                root.clip("t2", "text two", { pinned: true }),
                root.clip("l2", "https://two.example", { pinned: true }),
                root.clip("t3", "text three", { pinned: true }),
                root.clip("l3", "https://three.example", { pinned: true }),
                root.clip("r1", "recent note")
            ])

            function applyMove(id, beforeId) {
                const items = ClipboardHistory.items()
                const from = items.findIndex(c => c.pinned && c.id === id)
                if (from < 0)
                    return
                const moved = items.splice(from, 1)[0]
                let to = beforeId
                    ? items.findIndex(c => c.pinned && c.id === beforeId)
                    : items.filter(c => c.pinned).length
                if (to < 0)
                    to = items.filter(c => c.pinned).length
                items.splice(to, 0, moved)
                ClipboardHistory.setClips(items)
            }

            // Images has only 1 pin -> cannot reorder; Text and Links have 3 -> can reorder.
            shelf.filter = "images"
            verify(!shelf.canReorder)
            shelf.filter = "text"
            verify(shelf.canReorder)
            const t1Handle = root.named(shelf, "shelfReorderHandle_t1")
            verify(t1Handle && t1Handle.visible)

            // Dropping in the item's own visible slot is a no-op (does not move past hidden l1).
            ClipboardOverlays.shelfCalls = []
            shelf.movePinnedBeforeVisible("t1", "t2")
            compare(root.calls("movePinned").length, 0)

            // Moving t1 after the last visible text pin (t3) lands right before trailing hidden l3.
            shelf.movePinnedBeforeVisible("t1", "")
            compare(root.calls("movePinned").map(c => c.args), [["t1", "l3"]])
            applyMove("t1", "l3")
            compare(rowIds(), ["#Pinned", "t2", "t3", "t1", "#Recent", "r1"])

            // Hidden Links keep their exact order, and All reflects the single canonical order.
            shelf.filter = "links"
            verify(shelf.canReorder)
            compare(rowIds(), ["#Pinned", "l1", "l2", "l3"])
            shelf.filter = "all"
            compare(rowIds(), ["#Pinned", "l1", "i1", "t2", "l2", "t3", "t1", "l3", "#Recent", "r1"])

            // Move up/down in Links steps over hidden pins in one move.
            shelf.filter = "links"
            ClipboardOverlays.shelfCalls = []
            shelf.moveClip("l1", 1)
            compare(root.calls("movePinned").map(c => c.args), [["l1", "l3"]])
            applyMove("l1", "l3")
            compare(rowIds(), ["#Pinned", "l2", "l1", "l3"])

            // Dragging l3 above l2 in Links reorders via the drag handle and updates All.
            const l3Handle = root.named(shelf, "shelfReorderHandle_l3")
            verify(l3Handle && l3Handle.visible)
            waitForRendering(l3Handle, 500)
            ClipboardOverlays.shelfCalls = []
            mousePress(l3Handle, l3Handle.width / 2, l3Handle.height / 2, Qt.LeftButton)
            mouseMove(l3Handle, l3Handle.width / 2, l3Handle.height / 2 - 20)
            mouseMove(l3Handle, l3Handle.width / 2, l3Handle.height / 2 - 135)
            mouseRelease(l3Handle, l3Handle.width / 2, l3Handle.height / 2 - 135, Qt.LeftButton)
            compare(root.calls("movePinned").map(c => c.args), [["l3", "l2"]])
            applyMove("l3", "l2")
            compare(rowIds(), ["#Pinned", "l3", "l2", "l1"])
            shelf.filter = "all"
            compare(rowIds(), ["#Pinned", "i1", "t2", "l3", "l2", "t3", "t1", "l1", "#Recent", "r1"])
        }

        // The Pinned section collapses and expands by clicking its title or chevron,
        // remembers its state across Shelf reopens, never expands on hover, and
        // respects reduced motion (#1386).
        function test_pinned_section_collapses_persists_and_ignores_hover() {
            const header = root.named(shelf, "shelfPinnedHeader")
            const title = root.named(shelf, "shelfPinnedTitle")
            const chevron = root.named(shelf, "shelfPinnedChevron")
            const body = root.named(shelf, "shelfPinnedBody")
            verify(header && title && chevron && body)
            waitForRendering(header, 500)

            verify(!shelf.pinnedCollapsed, "expanded by default")
            verify(body.visible && body.height > 0)
            compare(chevron.rotation, 0)
            compare(rowIds(), ["#Pinned", "p1", "p2", "p3", "#Recent", "r1", "r2", "r3"])

            // Clicking the title collapses Pinned and persists in shelfControls.
            mouseClick(title)
            verify(shelf.pinnedCollapsed)
            verify(JSON.parse(Preferences.shelfControls).pinnedCollapsed === true)
            verify(body.height === 0 && !root.named(shelf, "shelfClipPreview_p1").visible)
            compare(chevron.rotation, -90)
            compare(rowIds(), ["#Pinned", "#Recent", "r1", "r2", "r3"])

            // Hovering over the collapsed header does NOT expand it.
            mouseMove(header, header.width / 2, header.height / 2)
            wait(80)
            verify(shelf.pinnedCollapsed)
            verify(body.height === 0 && !root.named(shelf, "shelfClipPreview_p1").visible)

            // Reopening the Shelf restores the collapsed state.
            loader.active = false
            loader.active = true
            tryVerify(() => loader.item && loader.item.visible)
            shelf.keepOpen = true
            const reopenedHeader = root.named(shelf, "shelfPinnedHeader")
            const reopenedChevron = root.named(shelf, "shelfPinnedChevron")
            const reopenedBody = root.named(shelf, "shelfPinnedBody")
            verify(reopenedHeader && reopenedChevron && reopenedBody)
            waitForRendering(reopenedHeader, 500)
            verify(shelf.pinnedCollapsed)
            verify(reopenedBody.height === 0 && !root.named(shelf, "shelfClipPreview_p1").visible)
            compare(reopenedChevron.rotation, -90)

            // Clicking the chevron expands Pinned again and saves the expanded state.
            mouseClick(reopenedChevron)
            verify(!shelf.pinnedCollapsed)
            verify(JSON.parse(Preferences.shelfControls).pinnedCollapsed === false)
            verify(reopenedBody.visible && reopenedBody.height > 0)
            compare(reopenedChevron.rotation, 0)
            compare(rowIds(), ["#Pinned", "p1", "p2", "p3", "#Recent", "r1", "r2", "r3"])

            // Keyboard activation (Space / Left / Right) toggles cleanly too.
            reopenedHeader.forceActiveFocus()
            keyClick(Qt.Key_Left)
            verify(shelf.pinnedCollapsed)
            keyClick(Qt.Key_Right)
            verify(!shelf.pinnedCollapsed)
            keyClick(Qt.Key_Space)
            verify(shelf.pinnedCollapsed)
            keyClick(Qt.Key_Return)
            verify(!shelf.pinnedCollapsed)
        }

        // Pinned Send button opens a device menu (online first, offline marked, excluding
        // non-clip devices, plus All devices) and sends to one or all devices (#1297).
        function test_pinned_send_button_opens_device_menu_and_sends() {
            ShelfItems.setShelf({
                hasDevice: true,
                deviceId: "d1",
                deviceName: "Pixel",
                deviceIsPc: false,
                devices: [
                    { id: "d1", name: "Pixel", isPc: false, online: false, canClip: true },
                    { id: "d2", name: "Laptop", isPc: true, online: true, canClip: true },
                    { id: "d3", name: "Tablet", isPc: false, online: true, canClip: false }
                ],
                latestPhoto: null,
                latestScreenshot: null,
                currentClip: null,
                recentFiles: []
            })
            compare(shelf.clipSendDevices.map(d => d.id), ["d2", "d1"], "online first, non-clip excluded")

            const sendBtn = root.named(shelf, "shelfClipSend_r1")
            verify(sendBtn && sendBtn.visible)
            sendBtn.clicked()

            const menu = findChild(shelf, "shelfSendClipMenu")
            verify(menu && menu.opened)
            compare(menu.entries.map(e => e.separator ? "---" : e.key), ["d2", "d1", "---", "__all__"])
            compare(menu.entries[0].hint, "")
            verify(menu.entries[1].hint.length > 0, "offline device is marked")

            // Pick the offline device directly (independent of top-left picker).
            menu.chosen("d1")
            menu.close()
            verify(shelf.undoPending)
            shelf.commitPendingSend()
            compare(root.calls("sendClipboardHistory").map(c => c.args), [["d1", "r1"]])
            verify(!shelf.sentToOnlineDevice)

            // Pick All devices: sends to every clip-capable device.
            ClipboardOverlays.shelfCalls = []
            sendBtn.clicked()
            menu.chosen("__all__")
            menu.close()
            shelf.commitPendingSend()
            compare(root.calls("sendClipboardHistory").map(c => c.args), [["d2", "r1"], ["d1", "r1"]])
            verify(shelf.sentToMultipleDevices)
            verify(shelf.sentAnyOfflineDevice)
        }

        // Dragging a clip shows one drop zone per clip-capable device plus All devices (#1297).
        function test_clip_drag_shows_per_device_drop_zones() {
            const zones = findChild(shelf, "shelfDeviceDropZones")
            verify(zones && !zones.visible)

            shelf.draggingClip = root.clip("r1", "a plain note")
            verify(zones.visible)
            const d1Zone = root.named(shelf, "shelfDropZone_d1")
            const d2Zone = root.named(shelf, "shelfDropZone_d2")
            const allZone = root.named(shelf, "shelfDropZone_all")
            verify(d1Zone && d2Zone && allZone)

            // Dropping onto Laptop (d2) sends directly to d2, not the top-left picker's d1.
            zones.handleZoneDrop("d2", null)
            shelf.draggingClip = null
            verify(shelf.undoPending)
            shelf.commitPendingSend()
            compare(root.calls("sendClipboardHistory").map(c => c.args), [["d2", "r1"]])
            verify(shelf.sentToOnlineDevice)

            // Dropping onto All devices queues for every clip-capable device.
            ClipboardOverlays.shelfCalls = []
            shelf.draggingClip = root.clip("r2", "https://example.com/page")
            zones.handleZoneDrop("__all__", null)
            shelf.draggingClip = null
            shelf.commitPendingSend()
            compare(root.calls("sendClipboardHistory").map(c => c.args), [["d2", "r2"], ["d1", "r2"]])
        }

        // A move would let the file manager delete the original.
        function test_a_file_dropped_on_a_device_is_copied() {
            const zones = findChild(shelf, "shelfDeviceDropZones")
            const actions = []
            zones.handleZoneDrop("d2", {
                urls: ["file:///C:/photo.jpg"],
                text: "",
                proposedAction: Qt.MoveAction,
                accept: action => actions.push(action),
                acceptProposedAction: () => actions.push(Qt.MoveAction)
            })
            compare(actions, [Qt.CopyAction])
            shelf.cancelPendingSend()
        }

        // Updating clipboard history, changing filter, collapsing Pinned, or hiding the Shelf
        // mid-drag must clear the pinned drag state and cursor overlay without reordering.
        function test_pinned_drag_clears_when_history_or_filter_changes_mid_drag() {
            const dragOverlay = findChild(shelf, "shelfPinDragCursor")
            const historyList = findChild(shelf, "shelfHistoryList")
            verify(dragOverlay && historyList)

            // Case 1: new clipboard clip arrives from the phone while dragging p1.
            const handle1 = root.named(shelf, "shelfReorderHandle_p1")
            verify(handle1)
            waitForRendering(handle1, 500)
            ClipboardOverlays.shelfCalls = []
            mousePress(handle1, handle1.width / 2, handle1.height / 2, Qt.LeftButton)
            mouseMove(handle1, handle1.width / 2, handle1.height / 2 + 40)
            tryVerify(() => dragOverlay.parent.visible && historyList.draggingId === "p1")

            const items = ClipboardHistory.items()
            items.push(root.clip("r4", "incoming clip"))
            ClipboardHistory.setClips(items)
            tryVerify(() => !dragOverlay.parent.visible)
            compare(historyList.draggingId, "")
            compare(historyList.dropBeforeId, "")
            mouseRelease(shelf.contentItem, 20, 20, Qt.LeftButton)
            compare(root.calls("movePinned").length, 0)

            // Case 2: switching filter mid-drag clears the drag state without reordering.
            const handle2 = root.named(shelf, "shelfReorderHandle_p1")
            verify(handle2)
            waitForRendering(handle2, 500)
            ClipboardOverlays.shelfCalls = []
            mousePress(handle2, handle2.width / 2, handle2.height / 2, Qt.LeftButton)
            mouseMove(handle2, handle2.width / 2, handle2.height / 2 + 40)
            tryVerify(() => dragOverlay.parent.visible && historyList.draggingId === "p1")

            shelf.filter = "files"
            tryVerify(() => !dragOverlay.parent.visible)
            compare(historyList.draggingId, "")
            compare(historyList.dropBeforeId, "")
            mouseRelease(shelf.contentItem, 20, 20, Qt.LeftButton)
            compare(root.calls("movePinned").length, 0)

            // Case 3: collapsing Pinned mid-drag disables the drag handler and clears state.
            shelf.filter = "all"
            const handle3 = root.named(shelf, "shelfReorderHandle_p1")
            verify(handle3)
            waitForRendering(handle3, 500)
            ClipboardOverlays.shelfCalls = []
            mousePress(handle3, handle3.width / 2, handle3.height / 2, Qt.LeftButton)
            mouseMove(handle3, handle3.width / 2, handle3.height / 2 + 40)
            tryVerify(() => dragOverlay.parent.visible && historyList.draggingId === "p1")

            shelf.setPinnedCollapsed(true)
            tryVerify(() => !dragOverlay.parent.visible)
            compare(historyList.draggingId, "")
            compare(historyList.dropBeforeId, "")
            mouseRelease(shelf.contentItem, 20, 20, Qt.LeftButton)
            compare(root.calls("movePinned").length, 0)

            // Case 4: hiding the Shelf mid-drag clears state without committing a reorder.
            shelf.setPinnedCollapsed(false)
            const handle4 = root.named(shelf, "shelfReorderHandle_p1")
            verify(handle4)
            waitForRendering(handle4, 500)
            ClipboardOverlays.shelfCalls = []
            mousePress(handle4, handle4.width / 2, handle4.height / 2, Qt.LeftButton)
            mouseMove(handle4, handle4.width / 2, handle4.height / 2 + 40)
            tryVerify(() => dragOverlay.parent.visible && historyList.draggingId === "p1")

            shelf.visible = false
            tryVerify(() => !dragOverlay.parent.visible)
            compare(historyList.draggingId, "")
            compare(historyList.dropBeforeId, "")
            mouseRelease(shelf.contentItem, 20, 20, Qt.LeftButton)
            compare(root.calls("movePinned").length, 0)
        }

        // Rebuilding or hiding per-device drop zones mid-drag must clear
        // deviceDropHover so the zones, banners, and auto-close don't get stuck.
        function test_device_drop_hover_clears_when_zones_rebuild_or_hide() {
            const zones = findChild(shelf, "shelfDeviceDropZones")
            verify(zones)

            shelf.draggingClip = root.clip("r1", "a plain note")
            tryVerify(() => zones.visible && root.named(shelf, "shelfDropZone_d1") !== null)
            const d1Zone = root.named(shelf, "shelfDropZone_d1")
            waitForRendering(d1Zone, 500)
            const pt = d1Zone.mapToItem(shelf.contentItem, d1Zone.width / 2, d1Zone.height / 2)
            const drag = Qt.createQmlObject(
                'import QtQuick; Item { x: ' + pt.x + '; y: ' + pt.y + '; width: 5; height: 5 }',
                shelf.contentItem)
            try {
                // Case 1: the devices change mid-hover, rebuilding the zone Repeater.
                drag.Drag.active = true
                tryVerify(() => shelf.deviceDropHover)
                const nextData = ShelfItems.shelf()
                nextData.devices[0].online = !nextData.devices[0].online
                ShelfItems.setShelf(nextData)
                tryVerify(() => !shelf.deviceDropHover)
                drag.Drag.cancel()
                shelf.draggingClip = null
                verify(!zones.visible)

                // Case 2: undoPending hides the drop zones mid-hover; finishing it must not reopen them.
                shelf.draggingClip = root.clip("r1", "a plain note")
                tryVerify(() => zones.visible && root.named(shelf, "shelfDropZone_d1") !== null)
                const d1Again = root.named(shelf, "shelfDropZone_d1")
                waitForRendering(d1Again, 500)
                const pt2 = d1Again.mapToItem(shelf.contentItem, d1Again.width / 2, d1Again.height / 2)
                drag.x = pt2.x
                drag.y = pt2.y
                drag.Drag.active = true
                tryVerify(() => shelf.deviceDropHover)
                shelf.undoPending = true
                tryVerify(() => !zones.visible && !shelf.deviceDropHover)
                drag.Drag.cancel()
                shelf.draggingClip = null
                shelf.undoPending = false
                verify(!shelf.deviceDropHover && !zones.visible)

                // Case 3: hiding the Shelf while hovered clears deviceDropHover.
                shelf.draggingClip = root.clip("r1", "a plain note")
                tryVerify(() => zones.visible && root.named(shelf, "shelfDropZone_d1") !== null)
                const d1Third = root.named(shelf, "shelfDropZone_d1")
                waitForRendering(d1Third, 500)
                const pt3 = d1Third.mapToItem(shelf.contentItem, d1Third.width / 2, d1Third.height / 2)
                drag.x = pt3.x
                drag.y = pt3.y
                drag.Drag.active = true
                tryVerify(() => shelf.deviceDropHover)
                shelf.visible = false
                tryVerify(() => !shelf.deviceDropHover)
                drag.Drag.cancel()
                shelf.draggingClip = null
            } finally {
                drag.destroy()
            }
        }
    }
}
