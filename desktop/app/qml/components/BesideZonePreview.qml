// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// Briefly highlights the Beside this PC crossing zone on the screen edge when
// the user changes where a device is, or that zone (#1462, #1807).
QtObject {
    id: preview

    property var screens: Qt.application.screens
    property int durationMs: 1800
    property int thickness: 6
    property rect previewZone: Qt.rect(0, 0, 0, 0)

    readonly property Window window: indicator.window

    readonly property BesideZoneParts parts: BesideZoneParts {}

    // The zone on the `side` of the monitor that starts at (`x`, `y`), whose
    // edge is free from `from` to `to` of its length. Qt keeps where a screen
    // starts in the system's pixels and scales only its size.
    function zoneRect(x, y, side, from, to, position, percent, screenList) {
        const none = Qt.rect(0, 0, 0, 0)
        let screen = null
        for (let i = 0; screenList && i < screenList.length; ++i) {
            const s = screenList[i]
            if (s && s.width > 0 && s.height > 0 && s.virtualX === x && s.virtualY === y)
                screen = s
        }
        if (!screen || ["left", "right", "top", "bottom"].indexOf(side) < 0)
            return none
        const level = side === "top" || side === "bottom"
        const length = level ? screen.width : screen.height
        const start = (level ? screen.virtualX : screen.virtualY) + Math.round(length * from)
        const zone = parts.along(position, percent, start, Math.round(length * (to - from)))
        const thick = Math.min(level ? screen.height : screen.width, Math.max(2, preview.thickness))
        if (level)
            return Qt.rect(zone.from, side === "top" ? screen.virtualY : screen.virtualY + screen.height - thick, zone.length, thick)
        return Qt.rect(side === "left" ? screen.virtualX : screen.virtualX + screen.width - thick, zone.from, thick, zone.length)
    }

    // Lights up where the mouse crosses to `deviceId`: `layout` is what
    // Preferences.besideLayout() says, `options` that device's own.
    function show(deviceId, layout, options) {
        const place = (layout.places || []).find((p) => p.device === deviceId)
        const monitors = place ? place.at.map((at) => ({ at: at, on: layout.monitors.find((m) => m.id === at.monitor) })) : []
        const one = monitors.find((m) => m.on && m.on.main) || monitors.find((m) => m.on)
        const rect = one && !place.off ? zoneRect(one.on.x, one.on.y, place.side, one.at.from, one.at.to,
                                    options.zonePosition || "whole", options.zoneHeight || 50, preview.screens)
                         : Qt.rect(0, 0, 0, 0)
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
