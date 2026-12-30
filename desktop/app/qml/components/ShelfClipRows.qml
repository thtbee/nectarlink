// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The rows of one of the Shelf's lists of clips (Pinned, Recent), by the
// clips' keys alone: a clip can be a megabyte, and its row reads it from the
// Shelf. A row stays the same one while its clip is in the list, so it can
// move, and keeps its focus, a press on it and where its text is scrolled to.
//
// A clip that's gone from the list is out of it at once. Its row stays in
// here, hidden, for as long as it's seen going (Glide.leave).
SyncModel {
    id: clipRows
    // The Repeater that shows them; its rows have a function `leave(then)`.
    property Repeater view: null
    // The keys of the rows that are going.
    property var leaving: ({})
    // The row of this clip has gone.
    signal gone(string key)

    // Follows `keys`, in their order. `goes(key)` says whether one that's no
    // longer there is to be seen going; without it, all of them are gone at
    // once, also those on their way.
    function follow(keys, goes) {
        const wanted = {}
        for (const key of keys)
            wanted[key] = true
        for (let i = count - 1; i >= 0; i--) {
            const key = get(i).rid
            const going = leaving[key] === true
            if (going ? goes && !wanted[key] : wanted[key])
                continue
            const row = !going && goes && goes(key) ? view.itemAt(i) : null
            if (!row) {
                // Also one that came back while it was going: it comes in as a new row.
                delete leaving[key]
                remove(i)
                gone(key)
                continue
            }
            leaving[key] = true
            row.leave(() => clipRows._end(key))
        }
        const rows = []
        for (const key of keys)
            rows.push({ id: key })
        for (let i = 0; i < count; i++) {
            if (leaving[get(i).rid] === true)
                rows.push({ id: get(i).rid })
        }
        sync(rows)
    }
    // The keys of all its rows, those that are going too.
    function keys() {
        const list = []
        for (let i = 0; i < count; i++)
            list.push(get(i).rid)
        return list
    }
    function _end(key) {
        if (leaving[key] !== true)
            return
        delete leaving[key]
        const at = indexOfId(key)
        if (at >= 0)
            remove(at)
        gone(key)
    }
}
