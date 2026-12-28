// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick

// Which part of an edge sends the mouse over (#1462), as EdgeZone in the Rust code.
QtObject {
    // Where the zone starts along an edge `length` long from `from`, and how long it is.
    function along(position, percent, from, length) {
        if (position !== "top" && position !== "middle" && position !== "bottom")
            return { from: from, length: length }
        const pct = Math.max(15, Math.min(75, Number(percent) || 50))
        const part = Math.max(1, Math.min(length, Math.round(length * pct / 100)))
        if (position === "middle")
            return { from: from + Math.floor((length - part) / 2), length: part }
        return { from: position === "bottom" ? from + length - part : from, length: part }
    }
}
