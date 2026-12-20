// SPDX-License-Identifier: GPL-3.0-or-later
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

    function zoneRect(side, position, heightPercent, screenList) {
        if ((side !== "left" && side !== "right") || !screenList || screenList.length === 0)
            return Qt.rect(0, 0, 0, 0)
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
        if (position === "top" || position === "middle" || position === "bottom") {
            const pct = Math.max(15, Math.min(75, Number(heightPercent) || 50))
            const h = Math.max(1, Math.min(chosen.height, Math.round(chosen.height * pct / 100)))
            let y = chosen.virtualY
            if (position === "middle")
                y = chosen.virtualY + Math.floor((chosen.height - h) / 2)
            else if (position === "bottom")
                y = chosen.virtualY + chosen.height - h
            return Qt.rect(x, y, w, h)
        }
        return Qt.rect(x, chosen.virtualY, w, chosen.height)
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
