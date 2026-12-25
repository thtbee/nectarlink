// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// Briefly highlights the Beside this PC crossing zone on the screen edge when
// the user changes its side, position, or height (#1462).
QtObject {
    id: preview

    property var screens: Qt.application.screens
    property int durationMs: 1800
    property int thickness: 6
    property rect previewZone: Qt.rect(0, 0, 0, 0)

    readonly property Window window: indicator.window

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

    // Every screen with none above it has a top edge that crosses. The main
    // one's lights up when it's one of them, or else the first that is.
    function topRect(position, percent, screenList) {
        const usable = []
        for (let i = 0; i < screenList.length; ++i) {
            const s = screenList[i]
            if (s && s.width > 0 && s.height > 0)
                usable.push(s)
        }
        const top = usable.find((s) => !usable.some((o) => o.virtualY + o.height <= s.virtualY
            && o.virtualX < s.virtualX + s.width && s.virtualX < o.virtualX + o.width))
        if (!top)
            return Qt.rect(0, 0, 0, 0)
        const zone = along(position, percent, top.virtualX, top.width)
        return Qt.rect(zone.from, top.virtualY, zone.length, Math.min(top.height, Math.max(2, preview.thickness)))
    }

    function zoneRect(side, position, heightPercent, screenList) {
        if ((side !== "left" && side !== "right" && side !== "top") || !screenList || screenList.length === 0)
            return Qt.rect(0, 0, 0, 0)
        if (side === "top")
            return topRect(position, heightPercent, screenList)
        let chosen = null
        for (let i = 0; i < screenList.length; ++i) {
            const s = screenList[i]
            if (!s || s.width <= 0 || s.height <= 0)
                continue
            if (!chosen) {
                chosen = s
                continue
            }
            if (side === "left" && s.virtualX < chosen.virtualX)
                chosen = s
            else if (side === "right" && (s.virtualX + s.width) > (chosen.virtualX + chosen.width))
                chosen = s
        }
        if (!chosen)
            return Qt.rect(0, 0, 0, 0)
        const w = Math.min(chosen.width, Math.max(2, preview.thickness))
        const x = side === "left" ? chosen.virtualX : chosen.virtualX + chosen.width - w
        const zone = along(position, heightPercent, chosen.virtualY, chosen.height)
        return Qt.rect(x, zone.from, w, zone.length)
    }

    function show(side, position, heightPercent) {
        const rect = zoneRect(side, position, heightPercent, preview.screens)
        if (rect.width <= 0 || rect.height <= 0) {
            hide()
            return
        }
        previewZone = rect
        hideTimer.restart()
    }

    function hide() {
        hideTimer.stop()
        previewZone = Qt.rect(0, 0, 0, 0)
    }

    readonly property Timer hideTimer: Timer {
        interval: preview.durationMs
        onTriggered: preview.hide()
    }

    readonly property ShelfEdgeIndicator indicator: ShelfEdgeIndicator {
        zone: preview.previewZone
        style: preview.previewZone.width > 0 ? "accent" : "off"
        shelfOpen: false
        screens: preview.screens
    }
}
