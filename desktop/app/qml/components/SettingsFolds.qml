// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick

// Which sections of the one-page Settings are open (#813). Plain logic, so
// it's testable without the page. Several can be open at once; opening one
// never folds another.
QtObject {
    id: folds
    // Section IDs, in the order they were opened.
    property var open: []
    // Sections that just folded (one, or every one on Fold all), so their
    // New settings can count as seen.
    signal folded(var ids)

    function isOpen(id) {
        return open.indexOf(id) >= 0
    }

    // Opens `id` if it's folded; nothing if it's open already.
    function ensureOpen(id) {
        if (typeof id !== "string" || id.length === 0 || isOpen(id))
            return
        open = open.concat([id])
    }

    function fold(id) {
        if (!isOpen(id))
            return
        open = open.filter(o => o !== id)
        folded([id])
    }

    function toggle(id) {
        if (isOpen(id))
            fold(id)
        else
            ensureOpen(id)
    }

    function foldAll() {
        if (open.length === 0)
            return
        const was = open
        open = []
        folded(was)
    }
}
