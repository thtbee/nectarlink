// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import QtQml.Models
import app.nectarlink

// The bar over the Shelf's screen-edge trigger (Settings > Shelf > Edge
// indicator), shown while edge activation is on and the Shelf is closed.
// An Instantiator rather than a Loader (#1239): a Window loaded by a Loader
// becomes a child of the Loader's window, and App.qml's root has none, so
// the bar was made but never shown.
//
// The bar is only ever shown at its trigger's place (#1353). It starts
// hidden, shows once its own geometry matches the trigger on a screen Qt
// knows, and hides and goes back to its place whenever anything else gives
// it another size or position, for example Windows while the displays come
// up after a restart. A bound size isn't enough: the binding only runs again
// when the trigger moves, so a bar resized from outside stayed a large grey
// window until NectarLink quit.
Instantiator {
    id: indicator

    // The trigger zone on screen; empty while edge activation is off or waits
    // for a full-screen app.
    property rect zone: Qt.rect(0, 0, 0, 0)
    // "off", "neutral" or "accent".
    property string style: "off"
    property bool shelfOpen: false
    // The screens the bar may sit on (each with virtualX, virtualY, width and
    // height): the app's screens, or a test's.
    property var screens: Qt.application.screens

    readonly property Window window: object
    // The bar belongs on screen now: there's a trigger, the Shelf is closed,
    // and a screen holds the whole trigger.
    readonly property bool armed: zone.width > 0 && zone.height > 0 && !shelfOpen
        && onScreen(zone, screens)

    active: style === "neutral" || style === "accent"

    function onScreen(rect, list) {
        if (!list)
            return false
        for (let i = 0; i < list.length; ++i) {
            const s = list[i]
            if (s && s.width > 0 && s.height > 0
                    && rect.x >= s.virtualX && rect.y >= s.virtualY
                    && rect.x + rect.width <= s.virtualX + s.width
                    && rect.y + rect.height <= s.virtualY + s.height)
                return true
        }
        return false
    }

    // Within a pixel: on a screen scaled by a fraction, Qt can round a
    // window's logical position or size one pixel off the one asked for.
    function fits(win, rect) {
        return Math.abs(win.x - rect.x) <= 1 && Math.abs(win.y - rect.y) <= 1
            && Math.abs(win.width - rect.width) <= 1 && Math.abs(win.height - rect.height) <= 1
    }

    Window {
        id: bar

        property bool placing: false

        // Shown by sync() alone, never before the bar has its place.
        visible: false
        flags: Qt.Tool | Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint
            | Qt.WindowDoesNotAcceptFocus | Qt.WindowTransparentForInput
        color: indicator.style === "accent" ? Theme.primary : Theme.outlineVariant

        function sync() {
            if (bar.placing)
                return
            const zone = indicator.zone
            if (!indicator.armed) {
                bar.visible = false
                return
            }
            if (!indicator.fits(bar, zone)) {
                bar.visible = false
                bar.placing = true
                bar.x = zone.x
                bar.y = zone.y
                bar.width = zone.width
                bar.height = zone.height
                bar.placing = false
            }
            // A window system that hasn't moved it yet reports the new place
            // later, and that change calls sync() again.
            bar.visible = indicator.fits(bar, zone)
        }

        Component.onCompleted: bar.sync()
        onXChanged: bar.sync()
        onYChanged: bar.sync()
        onWidthChanged: bar.sync()
        onHeightChanged: bar.sync()

        Connections {
            target: indicator
            function onZoneChanged() { bar.sync() }
            function onArmedChanged() { bar.sync() }
        }
    }
}
