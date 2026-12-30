// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The pieces everything in the app moves with (docs/technical/motion.md):
// where each starts and ends, what a change in the middle does, fades only
// with reduced motion, and nothing running and no picture kept at rest. Not
// the curves themselves (tst_motionspring).
Item {
    id: root
    width: 600
    height: 500
    // As the main window says it (Glide, HeightEdge).
    Window {
        id: win
        property bool placing: false
        width: 500
        height: 480

        Column {
            id: list
            width: 300
            Glides { id: glides }
            Repeater {
                id: rows
                model: ListModel { id: names }
                delegate: Item {
                    required property string name
                    objectName: name
                    width: 300
                    height: 40
                    Text { text: parent.name }
                }
            }
        }

        Row {
            id: tabs
            x: 10
            y: 260
            spacing: 10
            Repeater {
                id: tabRows
                model: 4
                delegate: Item {
                    required property int index
                    width: 50 + index * 10
                    height: 30
                }
            }
        }
        Marker {
            id: marker
            property int picked: 0
            readonly property Item tab: tabRows.count > picked ? tabRows.itemAt(picked) : null
            at: tab ? { key: tab.index, x: tabs.x + tab.x, y: tabs.y + tab.y, width: tab.width, height: tab.height } : null
        }

        Column {
            id: cards
            x: 320
            width: 160
            Glides {}
            Card {
                id: card
                width: 160
                Item { id: inCard; width: 10; height: 40 }
            }
            Grow {
                id: grow
                width: 160
                Rectangle {
                    id: growing
                    width: 160; height: 80; color: "#ff0000"
                    MouseArea { id: pressing; property int presses: 0; anchors.fill: parent; onPressed: presses++ }
                }
            }
            Item { id: below; width: 160; height: 20 }
        }
        SignalSpy { id: blinks; target: growing; signalName: "visibleChanged" }

        ListGlides { id: viewGlides; view: view }
        ListView {
            id: view
            x: 180
            y: 330
            width: 120
            height: 120
            clip: true
            model: ListModel { id: viewNames }
            remove: RowLeaves { on: !viewGlides.fresh }
            delegate: Item {
                id: viewRow
                required property string name
                readonly property Glide glide: Glide { item: viewRow; moves: !viewGlides.fresh }
                width: 120
                height: 30
                ListView.onAdd: if (!viewGlides.fresh) glide.come(0, Theme.rowTravel)
                Text { text: viewRow.name }
            }
        }

        ChangingText { id: number; y: 320; text: "4" }

        Item {
            id: thumb
            x: 40; y: 340; width: 60; height: 40
        }
        Opener {
            id: opener
            anchors.fill: parent
            carries: [{ item: big, from: thumb, fills: true }]
            Rectangle { id: big; x: 50; y: 40; width: 400; height: 300 }
        }
        Picture {
            id: picture
            x: 20.3; y: 400.4; width: 60.2; height: 30
            Item { id: pictured; anchors.fill: parent }
        }
        SignalSpy { id: moved; target: picture.sheet; signalName: "xChanged" }
        SignalSpy { id: closed; target: opener; signalName: "closed" }
        Item {
            anchors.fill: parent
            visible: pop.shown
            PopOut {
                id: pop
                property bool asked: false
                open: asked
                origin: Qt.point(width, 0)
                width: 200
                height: 100
                Rectangle { anchors.fill: parent }
            }
        }
        Rectangle {
            id: pressed
            property bool down: false
            scale: down ? 0.97 : 1
            Lively on scale {}
        }
    }

    TestCase {
        name: "MotionPieces"
        when: windowShown

        function initTestCase() {
            win.show()
            verify(waitForRendering(win.contentItem, 3000))
        }
        function init() {
            Appearance.reduceMotion = false
            win.placing = true
            names.clear()
            for (const name of ["a", "b", "c", "d"])
                names.append({ name: name })
            marker.picked = 0
            grow.open = false
            inCard.height = 40
            opener.closeNow()
            closed.clear()
            pop.asked = false
            // Past what's only just been made or shown.
            wait(130)
            win.placing = false
            tryVerify(still, 2000, "nothing moves to begin with")
        }
        function cleanup() { Appearance.reduceMotion = true }

        function row(i) { return rows.itemAt(i) }
        function glide(i) { return glides.glideOf(row(i)) }
        function gliding(i) { return glides._now.has(row(i)) }
        // Where it's drawn, not where the layout has it.
        function drawn(item) { return item.mapToItem(win.contentItem, 0, 0) }
        function still() {
            for (let i = 0; i < rows.count; i++)
                if (gliding(i) || row(i).layer.enabled) return false
            return !marker.moving && !grow.moving && !opener.moving && !number.moving
        }

        function test_the_others_close_the_gap_from_where_they_were() {
            const c = row(2)
            compare(drawn(c).y, 80)
            names.remove(1)
            tryCompare(c, "y", 40, 1000, "its place is the new one at once")
            verify(drawn(c).y > 60, "but it's drawn on its way there: " + drawn(c).y)
            verify(c.layer.enabled, "as one picture")
            // What Qt draws that with stands in the list too, and isn't a row.
            compare(glides._now.size, 2, "one for each that moves, and only those")
            tryVerify(() => drawn(c).y === 40 && still(), 2000)
            compare(glides._now.size, 0, "at rest there is none")
        }

        // Its rows are only just made, or it opens on its way there.
        function test_a_picture_is_as_large_as_what_its_of() {
            const c = row(2)
            names.remove(1)
            tryVerify(() => c.layer.enabled, 1000)
            const dpr = Screen.devicePixelRatio
            compare(c.layer.textureSize, Qt.size(300 * dpr, 40 * dpr))
            c.height = 90
            compare(c.layer.textureSize, Qt.size(300 * dpr, 90 * dpr))
            c.height = 20000
            verify(!c.layer.enabled, "none of a very long one")
            c.height = 40
            verify(c.layer.enabled)
            tryVerify(still, 2000)
        }

        function test_a_second_change_goes_on_from_where_it_is() {
            const d = row(3)
            names.remove(0)
            tryCompare(d, "y", 80, 1000)
            tryVerify(() => drawn(d).y < 115, 1000)
            const at = drawn(d).y
            names.remove(0)
            tryCompare(d, "y", 40, 1000)
            verify(drawn(d).y <= at + 0.5 && drawn(d).y > 40, "no jump: from " + at + " to " + drawn(d).y)
            tryVerify(() => drawn(d).y === 40 && still(), 2000)
        }

        function test_a_new_row_comes_in_and_the_others_make_room() {
            const b = row(1)
            names.insert(1, { name: "new" })
            const made = row(1)
            tryCompare(b, "y", 80, 1000)
            verify(made.opacity < 1)
            verify(drawn(b).y < 80)
            // Also once the layout has put it in its place.
            tryCompare(made, "y", 40, 1000)
            verify(glide(1).moving && drawn(made).y > 40, "it comes from below: " + drawn(made).y)
            tryVerify(() => made.opacity === 1 && drawn(made).y === 40 && still(), 2000)
        }

        // Its place in the layout is only known after it has begun to come.
        function test_a_new_row_is_still_coming_once_its_laid_out() {
            names.insert(1, { name: "new" })
            const made = row(1)
            tryCompare(made, "y", 40, 1000)
            verify(glide(1).moving && made.opacity < 1, "it isn't cut short: " + made.opacity)
            verify(drawn(made).y > 40, "from below: " + drawn(made).y)
            tryVerify(still, 2000)
            compare(made.opacity, 1)
        }

        function test_a_row_thats_dismissed_goes_out_and_then_from_the_model() {
            const c = row(2)
            let asked = 0
            glides.leave(row(1), () => { asked++; names.remove(1) })
            compare(asked, 0)
            verify(!row(1).visible, "out of the layout at once")
            tryCompare(c, "y", 40, 1000)
            tryVerify(() => asked === 1, 1000)
            compare(names.count, 3)
            tryVerify(still, 2000)
            compare(drawn(c).y, 40)
        }

        // The view went back by as much as the list got shorter.
        function test_a_row_whose_view_moved_is_drawn_from_where_it_was() {
            const b = row(1)
            glides.glideOf(b).shift(0, -40)
            compare(b.y, 40)
            verify(drawn(b).y < 10, "from above: " + drawn(b).y)
            tryVerify(() => drawn(b).y === 40 && still(), 2000)
            Appearance.reduceMotion = true
            glides.glideOf(b).shift(0, -40)
            compare(drawn(b).y, 40)
            tryVerify(still, 1000)
        }

        // The phone said no, or only took the rest of a group.
        function test_a_row_that_isnt_taken_out_after_all_comes_back() {
            const b = row(1)
            let asked = 0
            glides.leave(b, () => asked++)
            verify(!b.visible)
            tryVerify(() => asked === 1, 1000)
            tryVerify(() => b.visible && b.opacity === 1, 3000)
            tryVerify(() => drawn(b).y === 40 && still(), 2000)
        }

        // Closed in the middle of it: the phone is still told.
        function test_whats_asked_for_happens_when_the_list_goes() {
            let asked = 0
            glides.leave(row(0), () => asked++)
            names.clear()
            tryVerify(() => asked === 1, 1000)
        }

        function test_a_row_thats_hidden_and_shown_again_goes_and_comes() {
            const b = row(1), c = row(2)
            b.visible = false
            tryCompare(c, "y", 40, 1000)
            verify(drawn(c).y > 60)
            tryVerify(still, 2000)
            b.visible = true
            tryCompare(c, "y", 80, 1000)
            verify(drawn(c).y < 60 && b.opacity < 1)
            tryVerify(() => still() && b.opacity === 1 && drawn(b).y === 40, 2000)
        }

        // The page it's on was away: what changed meanwhile isn't news.
        function test_a_list_thats_shown_again_is_just_there() {
            list.visible = false
            names.remove(1)
            wait(60)
            list.visible = true
            const c = row(1)
            tryCompare(c, "y", 40, 1000)
            compare([drawn(c).y, c.opacity], [40, 1])
            verify(still())
        }

        function test_nothing_glides_while_a_page_or_the_window_moves() {
            win.placing = true
            const c = row(2)
            names.remove(1)
            tryCompare(c, "y", 40, 1000)
            compare(drawn(c).y, 40)
            verify(still())
        }

        function test_reduced_motion_puts_rows_there_at_once() {
            Appearance.reduceMotion = true
            const c = row(2)
            names.remove(1)
            tryCompare(c, "y", 40, 1000)
            compare(drawn(c).y, 40)
            verify(!c.layer.enabled)
            names.append({ name: "new" })
            const made = row(3)
            waitForPolish(made.parent)
            verify(made.opacity < 1 && !made.layer.enabled, "a new one fades, without a picture")
            tryVerify(() => made.opacity === 1 && still(), 1000)
        }

        // Software draws a picture of something clipped black where nothing is.
        function test_without_a_graphics_card_nothing_is_drawn_into_a_picture() {
            Theme.softwareRendering = true
            let gone = false
            glides.leave(row(1), () => { gone = true })
            verify(gone, "a row goes at once")
            glide(2).come(0, Theme.rowTravel)
            verify(glide(2).moving && !row(2).layer.enabled, "one that comes only fades")
            Theme.softwareRendering = false
            tryVerify(still, 2000)
        }

        function fillView(n) {
            win.placing = true
            viewNames.clear()
            for (let i = 0; i < n; i++)
                viewNames.append({ name: "row " + i })
            view.contentY = 0
            view.forceLayout()
            wait(400)
            win.placing = false
        }
        function test_in_a_list_view_a_row_goes_and_the_others_close_the_gap() {
            fillView(3)
            const gone = view.itemAtIndex(0), last = view.itemAtIndex(2)
            const from = drawn(last).y
            viewNames.remove(0)
            view.forceLayout()
            compare(last.y, 30, "its place at once")
            verify(drawn(last).y > from - 20 && last.glide.moving, "drawn on its way: " + drawn(last).y)
            verify(gone.visible, "and the one that goes is still seen going")
            tryVerify(() => !last.glide.moving && drawn(last).y === from - 30, 2000)
            verify(!last.layer.enabled)
            compare(view.contentHeight, 60)
        }
        function test_in_a_list_view_a_new_row_comes_and_scrolling_moves_nothing() {
            fillView(20)
            const first = view.itemAtIndex(0)
            viewNames.insert(0, { name: "new" })
            view.forceLayout()
            const made = view.itemAtIndex(0)
            verify(made.glide.moving && first.glide.moving)
            tryVerify(() => !made.glide.moving && !first.glide.moving && made.opacity === 1, 2000)
            for (let y = 0; y <= 300; y += 30) {
                view.contentY = y
                view.forceLayout()
                wait(20)
                for (let i = 0; i < view.count; i++) {
                    const item = view.itemAtIndex(i)
                    verify(!item || !item.glide.moving, "row " + i + " at " + y)
                }
            }
        }

        function test_in_a_list_view_the_row_that_goes_really_goes_sideways() {
            fillView(3)
            const gone = view.itemAtIndex(0)
            const x = drawn(gone).x
            viewNames.remove(0)
            view.forceLayout()
            let furthest = 0
            tryVerify(() => {
                if (gone && gone.visible)
                    furthest = Math.max(furthest, drawn(gone).x - x)
                return furthest > Theme.pageTravel / 2
            }, 1000, "its own Glide doesn't hold it back")
        }
        function test_rows_go_along_when_their_list_is_moved() {
            fillView(3)
            const first = view.itemAtIndex(0)
            const y = drawn(first).y
            view.y += 40
            compare(view.y, 370, "the list is there at once")
            verify(Math.abs(drawn(first).y - y) < 5, "its rows are still where they were: " + drawn(first).y)
            compare(viewGlides.offset, drawn(first).y - y - 40)
            // Back again in the middle of it: no jump.
            tryVerify(() => drawn(first).y > y + 10, 1000)
            const at = drawn(first).y
            view.y -= 40
            verify(Math.abs(drawn(first).y - at) < 5, "from " + at + " to " + drawn(first).y)
            tryVerify(() => !first.glide.moving && viewGlides.offset === 0, 2000)
            compare(drawn(first).y, y)
            verify(!first.layer.enabled)
        }
        function test_a_list_thats_filled_anew_is_just_there() {
            fillView(3)
            const last = view.itemAtIndex(2)
            viewNames.remove(0)
            viewNames.insert(0, { name: "x" })
            viewNames.insert(0, { name: "y" })
            viewGlides.refill()
            view.y += 40
            view.forceLayout()
            verify(!last.glide.moving && !view.itemAtIndex(0).glide.moving)
            compare(view.itemAtIndex(0).opacity, 1)
            tryVerify(() => !viewGlides.fresh, 1000)
            view.y -= 40
            tryVerify(() => !last.glide.moving, 2000)
        }
        function test_with_reduced_motion_a_moved_list_has_its_rows_at_once() {
            fillView(3)
            Appearance.reduceMotion = true
            const first = view.itemAtIndex(0), y = drawn(first).y
            view.y += 40
            compare(drawn(first).y, y + 40)
            compare(viewGlides.offset, 0)
            view.y -= 40
        }
        Component {
            id: cells
            GridView {
                id: view
                width: 400
                height: 300
                clip: true
                reuseItems: true
                cacheBuffer: 0
                cellWidth: 100
                cellHeight: 60
                model: ListModel {}
                remove: RowLeaves {}
                property int reused: 0
                delegate: Item {
                    property alias glide: cellGlide
                    width: 100
                    height: 60
                    Glide { id: cellGlide }
                    required property int index
                    GridView.onPooled: cellGlide.aside(index < 0)
                    GridView.onReused: {
                        view.reused++
                        cellGlide.anew()
                    }
                }
            }
        }
        function test_a_cell_used_again_is_just_there_and_one_that_goes_leaves_from_its_column() {
            const view = createTemporaryObject(cells, win.contentItem)
            for (let i = 0; i < 200; i++)
                view.model.append({ n: i })
            waitForPolish(view)
            wait(130)
            for (let step = 0; step < 15; step++) {
                view.contentY += 90
                waitForPolish(view)
                for (const cell of view.contentItem.children)
                    verify(!cell.glide || !cell.glide.moving, "scrolling moves nothing by itself")
                wait(5)
            }
            verify(view.reused > 20)
            view.positionViewAtBeginning()
            waitForPolish(view)
            wait(130)
            const going = view.itemAtIndex(2)
            view.model.remove(2)
            tryVerify(() => going.opacity < 0.9, 1000)
            verify(going.x >= 200 && going.x <= 200 + Theme.pageTravel, "to the side from where it was")
            wait(Theme.leaveTime * 2)
            // Used again after that, a cell is all there and in its column.
            for (let step = 0; step < 15; step++) {
                view.contentY += 90
                waitForPolish(view)
                for (let i = 0; i < view.count; i++) {
                    const cell = view.itemAtIndex(i)
                    if (cell)
                        verify(cell.opacity === 1 && cell.x === i % 4 * 100, "cell " + i)
                }
            }
        }

        Component {
            id: usedAgain
            ListView {
                width: 200
                height: 300
                reuseItems: true
                cacheBuffer: 0
                model: ListModel {}
                remove: RowLeaves {}
                delegate: Item {
                    id: again
                    required property int index
                    property alias glide: againGlide
                    width: 200
                    height: 30
                    opacity: 1
                    Glide { id: againGlide }
                    ListView.onPooled: againGlide.aside(index < 0)
                    ListView.onReused: againGlide.anew()
                }
            }
        }
        // Qt breaks a row's leaving off when another changes its height.
        function test_a_row_broken_off_as_it_left_is_whole_when_its_used_again() {
            const view = createTemporaryObject(usedAgain, win.contentItem)
            for (let i = 0; i < 60; i++)
                view.model.append({ n: i })
            waitForPolish(view)
            wait(130)
            const going = view.itemAtIndex(1)
            view.model.remove(1)
            tryVerify(() => going.opacity < 0.95 && going.x > 0, 1000)
            verify(going.layer.enabled, "as one picture")
            view.itemAtIndex(0).height = 50
            waitForPolish(view)
            wait(Theme.leaveTime * 2)
            tryVerify(() => Array.from(view.contentItem.children).every(r => !r.glide || !r.glide.moving), 2000)
            for (let step = 0; step < 20; step++) {
                view.contentY += 60
                waitForPolish(view)
                for (let i = 0; i < view.count; i++) {
                    const cell = view.itemAtIndex(i)
                    if (cell)
                        compare([cell.visible, cell.opacity, cell.x, cell.layer.enabled, cell.glide.goes],
                                [true, 1, 0, false, false], "row " + i)
                }
            }
            // And it glides again like any other.
            wait(130)
            const first = view.indexAt(5, view.contentY + 1)
            const other = view.itemAtIndex(first + 3)
            view.model.remove(first + 1)
            tryVerify(() => other.glide.moving, 1000)
            tryVerify(() => !other.glide.moving, 2000)
        }

        function test_the_marker_stretches_and_gathers() {
            compare([marker.x, marker.width], [10, 50])
            marker.picked = 2
            verify(marker.moving)
            verify(marker.x + marker.width > 60, "it answers at once")
            let widest = 0
            tryVerify(() => { widest = Math.max(widest, marker.width); return !marker.moving }, 3000)
            verify(widest > 80, "stretched: " + widest)
            compare([marker.x, marker.width], [tabs.x + marker.tab.x, 70])
        }

        function test_a_layout_that_moves_whats_picked_takes_the_marker_along() {
            tabs.x = 30
            compare(marker.x, 30)
            verify(!marker.moving)
            tabs.x = 10
        }

        function test_a_card_grows_and_the_ones_below_move_with_its_edge() {
            const surface = findChild(card, "cardSurface")
            const was = drawn(below).y
            compare(surface.height, card.height)
            inCard.height = 140
            tryCompare(below, "y", was + 100, 1000)
            verify(surface.height < card.height - 20, "its edge is on its way: " + surface.height)
            for (let i = 0; i < 6; i++) {
                verify(Math.abs(drawn(below).y - surface.height) < 6, drawn(below).y + " is under " + surface.height)
                wait(16)
            }
            tryVerify(() => surface.height === card.height && drawn(below).y === below.y, 2000)
        }

        function test_what_closes_under_its_header_takes_no_clicks() {
            grow.open = true
            tryVerify(still, 2000)
            const at = drawn(growing)
            pressing.presses = 0
            mouseClick(win.contentItem, at.x + 20, at.y + 5)
            compare(pressing.presses, 1)
            grow.open = false
            wait(20)
            verify(grow.moving)
            mouseClick(win.contentItem, at.x + 20, at.y + 5)
            compare(pressing.presses, 1)
        }

        function test_something_opens_under_its_header_and_closes() {
            const from = drawn(below).y
            grow.open = true
            compare(grow.height, 80)
            verify(grow.moving)
            tryVerify(() => !grow.moving && drawn(below).y === from + 80, 2000)
            blinks.clear()
            grow.open = false
            compare(grow.implicitHeight, 0)
            tryVerify(() => Math.abs(below.y - from) < 0.01, 100, "no room for it, at once")
            verify(grow.moving && growing.visible, "what's in it stays until the edge is there")
            compare(blinks.count, 0, "and isn't gone for a moment first")
            verify(Qt.colorEqual(grabImage(win.contentItem).pixel(cards.x + 20, from + 4), "#ff0000"), "it's drawn")
            tryVerify(() => !grow.moving && drawn(below).y === from, 2000)
            verify(!growing.visible)
            compare(grow.height, 0)
            Appearance.reduceMotion = true
            grow.open = true
            verify(growing.visible)
            grow.open = false
            verify(!growing.visible, "at once with reduced motion")
        }

        // A change too small to be seen is nothing to move, and nothing to wait for.
        function test_a_hair_more_height_leaves_nothing_moving() {
            grow.open = true
            tryVerify(() => !grow.moving, 2000)
            growing.height = 80.1
            compare(grow.height, 80.1)
            verify(!grow.moving)
            growing.height = 80
            grow.open = false
        }

        function test_it_opens_out_of_its_place_and_goes_back() {
            const frame = opener.children[opener.children.length - 2]
            opener.open(thumb)
            verify(opener.opened && opener.shown && opener.enabled)
            verify(frame.width < 200 && frame.width >= 60, "from the thumbnail: " + frame.width)
            tryVerify(() => !opener.moving, 2000)
            compare([frame.x, frame.y, frame.width, frame.height], [0, 0, 500, 480])
            compare(opener._fliers.length, 0)
            opener.close()
            verify(!opener.enabled && opener.shown, "it takes no more clicks, and is still seen")
            tryVerify(() => !opener.shown, 2000)
            tryCompare(closed, "count", 1)
        }

        function test_closed_in_the_middle_it_turns_round() {
            opener.open(thumb)
            tryVerify(() => opener.part > 0.3, 2000)
            const at = opener.part
            opener.close()
            verify(Math.abs(opener.part - at) < 0.15, "from where it is")
            tryVerify(() => !opener.shown, 2000)
        }

        function test_without_a_graphics_card_nothing_is_a_layer() {
            Appearance.withoutCard = true
            const item = row(1)
            glide(1).come(0, 20)
            verify(glide(1).moving && !item.layer.enabled)
            tryVerify(still, 2000)
            let gone = false
            glides.leave(item, () => { gone = true })
            verify(gone, "it goes at once")
            Appearance.withoutCard = false
        }

        function test_without_its_row_it_only_fades() {
            opener.open(null)
            compare(opener.part, 1)
            tryVerify(() => !opener.moving, 2000)
            thumb.visible = false
            opener.close()
            tryVerify(() => !opener.shown, 1000)
            thumb.visible = true
            Appearance.reduceMotion = true
            opener.open(thumb)
            compare(opener.part, 1, "and with reduced motion")
            opener.closeNow()
        }

        function test_a_panel_grows_out_of_its_button_and_fades_where_it_is() {
            pop.asked = true
            verify(pop.shown && pop.enabled && pop.on)
            const scale = pop.transform[0]
            compare([scale.origin.x, scale.origin.y], [200, 0])
            verify(scale.xScale < 1)
            tryVerify(() => pop.opacity > 0.3, 1000)
            pop.asked = false
            verify(pop.shown && !pop.enabled, "seen, and out of the way")
            const seen = pop.opacity
            pop.asked = true
            verify(pop.opacity >= seen - 0.2, "it turns round where it is")
            tryVerify(() => !pop.moving && pop.opacity === 1 && scale.xScale === 1, 2000)
            verify(!pop.on, "no picture at rest")
            pop.asked = false
            tryVerify(() => !pop.shown && !pop.moving && !pop.on, 1000)
        }
        function test_with_reduced_motion_a_panel_only_fades() {
            Appearance.reduceMotion = true
            pop.asked = true
            compare(pop.transform[0].xScale, 1)
            verify(!pop.on)
            tryCompare(pop, "opacity", 1, 1000)
            pop.asked = false
        }
        function test_after_closing_without_its_row_it_opens_out_of_one_again() {
            opener.open(thumb)
            tryCompare(opener, "moving", false, 2000)
            opener.from = null
            opener.close()
            tryCompare(opener, "shown", false, 2000)
            opener.open(thumb)
            tryVerify(() => opener.part > 0.9, 1000, "it doesn't stay in the row's place")
            tryCompare(opener, "moving", false, 2000)
            compare(opener.part, 1)
        }

        function test_a_number_changes_and_comes_to_rest() {
            number.text = "5"
            verify(number.moving)
            compare(number._way, 1)
            number.text = "3"
            compare(number._way, -1, "smaller: the other way")
            tryVerify(() => !number.moving, 2000)
            compare(number._old, "")
        }

        // Each change of its place is told to everything in it.
        function test_a_picture_stays_lined_up_when_its_let_go() {
            picture.on = true
            const across = (picture.x + picture.sheet.x) * Screen.devicePixelRatio
            fuzzyCompare(across, Math.round(across), 0.001, "on a whole pixel")
            moved.clear()
            for (const on of [false, true, false]) {
                picture.on = on
                compare(picture.sheet.layer.enabled, on)
                fuzzyCompare(pictured.mapToItem(win.contentItem, 0, 0).x, 20.3, 0.0001, "what's in it is where it was")
                compare(pictured.width, 60.2)
            }
            compare(moved.count, 0)
        }

        function test_a_press_is_there_soon_and_comes_to_rest() {
            pressed.down = true
            tryVerify(() => pressed.scale < 0.975, 400)
            pressed.down = false
            tryCompare(pressed, "scale", 1, 1000)
            fuzzyCompare(Theme.smallCurve[5], 0.639, 0.01, "the small spring's own place at a quarter")
            compare(Theme.smallCurve.length, 18)
        }
    }
}
