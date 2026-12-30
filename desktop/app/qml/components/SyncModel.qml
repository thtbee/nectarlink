// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick

// A model that follows a list of rows (objects with a unique `id`)
// by changing only what differs: a row that is new is inserted, one that is
// gone removed, one that moved is moved, one that changed is updated where
// it is. A view of it keeps its scroll position and the delegates it has
// (their images, their focus), which a plain array as a model, replaced
// whole at every change, does not: a list view puts itself back at the top
// and builds every delegate again.
// A row whose `id` changes and that stays the same to who looks at it has the
// one it had first as its `rowId`.
// A delegate reads its row from the `json` role: `JSON.parse(json)`.
//
// `sync(rows)`, or bind `rows`. A list of IDs alone does too, where a delegate
// looks its row up by its `rid`:
//     Repeater { model: SyncModel { rows: page.phoneIds.split(",") } }
ListModel {
    id: model
    property var rows: null
    onRowsChanged: sync((rows || []).map(r => typeof r === "object" ? r : { id: r }).filter(r => String(r.id).length > 0))

    // Always text: the role keeps the type of the first one it's given.
    function keyOf(row) { return String(row.rowId || row.id) }

    function sync(rows) {
        const wanted = {}
        const list = []
        for (let i = 0; i < rows.length; i++) {
            if (wanted[keyOf(rows[i])] === true)
                continue
            wanted[keyOf(rows[i])] = true
            list.push(rows[i])
        }
        // Read once: each look into a ListModel costs far more than one into an
        // array, and a list can have thousands of rows.
        const ids = keys()
        // What goes, and what's new, a run at a time: thousands of rows that
        // come back when a search is cleared are one change, not thousands.
        const there = {}
        for (let i = ids.length - 1; i >= 0; i--) {
            let from = i
            while (from >= 0 && wanted[ids[from]] !== true)
                from--
            if (from < i) {
                remove(from + 1, i - from)
                ids.splice(from + 1, i - from)
            }
            if (from >= 0)
                there[ids[from]] = true
            i = from
        }
        for (let i = 0; i < list.length; i++) {
            const key = keyOf(list[i])
            if (ids[i] !== key) {
                if (there[key] !== true) {
                    const run = []
                    const names = []
                    for (let j = i; j < list.length && there[keyOf(list[j])] !== true; j++) {
                        names.push(keyOf(list[j]))
                        run.push({ rid: names[names.length - 1], json: JSON.stringify(list[j]) })
                    }
                    insert(i, run)
                    // Not splice(...names): thousands of them are too many for a call.
                    const rest = ids.splice(i)
                    for (const name of names)
                        ids.push(name)
                    for (const name of rest)
                        ids.push(name)
                    i += run.length - 1
                    continue
                }
                const from = ids.indexOf(key, i + 1)
                move(from, i, 1)
                for (let j = from; j > i; j--)
                    ids[j] = ids[j - 1]
                ids[i] = key
            }
            const json = JSON.stringify(list[i])
            if (get(i).json !== json)
                setProperty(i, "json", json)
        }
    }

    // The IDs of all its rows, in order.
    function keys() {
        const list = []
        for (let i = 0; i < count; i++)
            list.push(get(i).rid)
        return list
    }

    // The ID (`rowId`, where it has one) of the row at `index`, or "".
    function idAt(index) {
        return index >= 0 && index < count ? get(index).rid : ""
    }

    // The index of the row with this ID, or -1.
    function indexOfId(id) {
        const key = String(id)
        for (let i = 0; i < count; i++) {
            if (get(i).rid === key)
                return i
        }
        return -1
    }
}
