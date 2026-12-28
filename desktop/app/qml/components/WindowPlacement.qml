// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick

// Where a window of this size goes when it asks for a spot: there, on any
// monitor, including those left of or above the main one (negative coordinates),
// as long as enough of its title bar stays reachable. Otherwise, the nearest spot
// on `fallback`.
QtObject {
    // What a monitor is known by from one start to the next. Its name comes last:
    // two of a kind without serial numbers differ in nothing else.
    function screenKey(s) {
        return s ? [s.manufacturer || "", s.model || "", s.serialNumber || "", s.name || ""].join("|") : ""
    }
    // The monitor with that key, or the same one on another socket; null when it's gone.
    function screenFor(key, screens) {
        const make = (k) => k.slice(0, k.lastIndexOf("|"))
        let same = null
        for (let i = 0; i < screens.length; i++) {
            const k = screenKey(screens[i])
            if (k === key)
                return screens[i]
            if (!same && make(k) === make(key) && make(k).replace(/\|/g, "").length > 0)
                same = screens[i]
        }
        return same
    }

    function spot(px, py, w, h, screens, fallback) {
        for (let i = 0; i < screens.length; i++) {
            const s = screens[i]
            if (px + w > s.virtualX + 80 && px < s.virtualX + s.width - 80
                    && py >= s.virtualY && py < s.virtualY + s.height - 80)
                return { x: px, y: py }
        }
        return {
            x: Math.max(fallback.virtualX, Math.min(fallback.virtualX + fallback.width - w, px)),
            y: Math.max(fallback.virtualY, Math.min(fallback.virtualY + fallback.height - h, py))
        }
    }
}
