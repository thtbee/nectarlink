// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick

// Which part of an edge sends the mouse over (#1462), as EdgeZone in the Rust code.
QtObject {
    /** The least of an edge the user's own part covers, in percent. */
    readonly property int least: 5

    // Where a device's zone starts along an edge `length` long from `from`, and
    // how long it is. `options` are the device's own.
    function along(options, from, length) {
        const position = options.zonePosition || "whole"
        if (position === "own") {
            const start = options.zoneFrom || 0
            const end = options.zoneTo === undefined ? 100 : options.zoneTo
            return { from: from + Math.floor(length * start / 100), length: Math.max(1, Math.floor(length * (end - start) / 100)) }
        }
        if (position !== "top" && position !== "middle" && position !== "bottom")
            return { from: from, length: length }
        const pct = Math.max(15, Math.min(75, Number(options.zoneHeight) || 50))
        const part = Math.max(1, Math.min(length, Math.round(length * pct / 100)))
        if (position === "middle")
            return { from: from + Math.floor((length - part) / 2), length: part }
        return { from: position === "bottom" ? from + length - part : from, length: part }
    }
}
