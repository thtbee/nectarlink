// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// A SyncModel changes only the rows that differ, so a list view over it keeps
// its place and its delegates when the list is read again.
Item {
    id: root
    width: 300
    height: 200

    SyncModel { id: model }
    property string phones: "a,b,c"
    SyncModel { id: byId; rows: root.phones.split(",") }

    function ids() {
        const out = []
        for (let i = 0; i < model.count; i++)
            out.push(model.idAt(i))
        return out
    }

    function rows(from, to) {
        const out = []
        for (let i = from; i < to; i++)
            out.push({ id: "r" + i, text: "row " + i })
        return out
    }

    ListView {
        id: view
        anchors.fill: parent
        clip: true
        model: model
        delegate: Item {
            id: item
            required property string json
            required property string rid
            property int built: 0
            width: view.width
            height: 40
            Component.onCompleted: root.built++
            Text { text: JSON.parse(item.json).text }
        }
    }
    property int built: 0

    TestCase {
        name: "SyncModel"
        when: windowShown

        function init() {
            model.clear()
            root.built = 0
        }

        // A text sent from here gets the phone's ID a moment later.
        function test_a_row_that_gets_another_id_stays_the_same_row() {
            model.sync([{ id: "local", text: "hi" }, { id: "r1", text: "row 1" }])
            view.forceLayout()
            const item = view.itemAtIndex(0)
            verify(item)
            model.sync([{ id: "42", rowId: "local", text: "hi" }, { id: "r1", text: "row 1" }])
            view.forceLayout()
            compare(view.itemAtIndex(0), item)
            compare(JSON.parse(item.json).id, "42")
            compare(model.count, 2)
        }
        // Any list from any other, and the same as if it had been made anew.
        function test_it_always_ends_with_the_rows_asked_for() {
            let seed = 7
            const next = n => { seed = (seed * 1103515245 + 12345) % 2147483648; return seed % n }
            for (let round = 0; round < 60; round++) {
                const want = []
                const n = next(12)
                for (let i = 0; i < n; i++)
                    want.push({ id: "k" + next(15), text: "t" + next(3) })
                const once = want.filter((w, i) => want.findIndex(x => x.id === w.id) === i)
                model.sync(want)
                compare(root.ids().join(), once.map(w => w.id).join())
                for (let i = 0; i < once.length; i++)
                    compare(JSON.parse(model.get(i).json).text, once[i].text)
            }
        }

        function test_thousands_of_rows_come_back_at_once() {
            const all = rows(0, 4000)
            model.sync(all.slice(100, 110))
            const start = Date.now()
            model.sync(all)
            compare(model.count, 4000)
            verify(Date.now() - start < 1500, "took " + (Date.now() - start) + " ms")
        }

        function test_rows_are_added_removed_and_moved_in_order() {
            model.sync(rows(0, 5))
            compare(root.ids().join(), "r0,r1,r2,r3,r4")
            model.sync([{ id: "r4", text: "row 4" }, { id: "r0", text: "row 0" }, { id: "new", text: "x" }, { id: "r2", text: "row 2" }])
            compare(root.ids().join(), "r4,r0,new,r2")
            model.sync([])
            compare(model.count, 0)
        }

        function test_a_changed_row_is_updated_in_place() {
            model.sync(rows(0, 3))
            compare(JSON.parse(model.get(1).json).text, "row 1")
            model.sync([{ id: "r0", text: "row 0" }, { id: "r1", text: "changed" }, { id: "r2", text: "row 2" }])
            compare(JSON.parse(model.get(1).json).text, "changed")
            compare(root.ids().join(), "r0,r1,r2")
        }

        function test_appending_older_calls_keeps_the_last_visible_row() {
            model.sync(root.rows(0, 40))
            view.forceLayout()
            view.positionViewAtEnd()
            const before = view.contentY
            verify(before > 0)
            model.sync(root.rows(0, 80))
            view.forceLayout()
            compare(view.contentY, before)
            verify(!view.atYEnd)
        }

        function test_a_row_repeated_is_listed_once() {
            model.sync([{ id: "a" }, { id: "a" }, { id: "b" }])
            compare(root.ids().join(), "a,b")
        }

        function test_nothing_changing_changes_nothing() {
            model.sync(rows(0, 4))
            let changes = 0
            const count = () => changes++
            model.dataChanged.connect(count)
            model.rowsInserted.connect(count)
            model.rowsRemoved.connect(count)
            model.rowsMoved.connect(count)
            model.sync(rows(0, 4))
            compare(changes, 0)
        }

        function test_a_view_keeps_its_place_and_delegates_when_rows_change() {
            model.sync(rows(0, 40))
            view.contentY = 400
            wait(50)
            const at = view.contentY
            const first = view.itemAtIndex(10)
            verify(first)
            // The list is read again: one changed, one moved elsewhere, one added at the top.
            const next = rows(0, 40)
            next[12].text = "changed"
            next.splice(2, 0, next.splice(35, 1)[0])
            next.unshift({ id: "fresh", text: "fresh" })
            model.sync(next)
            wait(50)
            compare(view.contentY, at)
            // One added and one moved in above it.
            compare(model.indexOfId("r10"), 12)
        }

        function test_it_follows_the_rows_its_bound_to() {
            compare([0, 1, 2].map(i => byId.idAt(i)), ["a", "b", "c"], "a list of IDs is one too")
            let gone = 0
            byId.rowsRemoved.connect(() => gone++)
            root.phones = "a,c"
            compare([byId.count, byId.idAt(1), gone], [2, "c", 1])
            root.phones = ""
            compare(byId.count, 0, "no ID is no row")
            root.phones = "a,b,c"
        }

        // A file shared in a browser has a number.
        function test_a_row_whose_id_is_a_number_is_one_too() {
            const bound = createTemporaryQmlObject("import app.nectarlink; SyncModel {}", root)
            bound.rows = [{ id: 0, name: "a" }, { id: 7, name: "b" }]
            compare([bound.count, bound.idAt(0), bound.idAt(1)], [2, "0", "7"])
            compare(bound.indexOfId(7), 1)
            bound.rows = [{ id: 7, name: "c" }]
            compare(bound.count, 1)
            compare(JSON.parse(bound.get(0).json).name, "c")
        }

        function test_a_view_does_not_build_its_delegates_again() {
            model.sync(rows(0, 6))
            wait(50)
            const before = root.built
            verify(before > 0)
            model.sync(rows(0, 6).map(r => ({ id: r.id, text: r.text })))
            wait(50)
            compare(root.built, before)
            model.sync(rows(0, 6).reverse())
            wait(50)
            compare(root.built, before)
        }
    }
}
