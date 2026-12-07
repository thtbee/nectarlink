// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Scrolls `flick` with the wheel or trackpad the way the system scrolls.
// Events that carry pixel distances (macOS passes them for every device, and
// for a wheel they come from the system's own scroll speed and acceleration)
// move the view by exactly those pixels. Events with only wheel notches
// (Windows, Linux) glide `notch` pixels a notch with an exponential frame
// damper so rapid turns add smoothly without restarting the curve or lurching.
// Declare it beside the view, not inside it, which would attach the handler
// to the view's content instead.
Item {
    id: scroller
    required property Flickable flick
    // Pixels for one notch (120 units of angle) when no pixel distance comes.
    property real notch: 135
    // Exponential glide speed (1/s) for mouse-wheel notches; higher settles faster.
    property real damping: 14
    // Keep queued mouse-wheel motion close enough for a paginated view to load.
    property real maxAdvance: Infinity
    // The wheel is moving the view.
    readonly property bool active: glide.running || rest.running
    // The wheel moved the view; `settled` when it has come to rest.
    signal moved()
    signal settled()

    property real targetY: 0
    property real writtenY: 0

    width: 0
    height: 0

    function stop() {
        glide.running = false
        rest.stop()
    }

    onEnabledChanged: if (!enabled) stop()

    function clamp(y) {
        const top = flick.originY - flick.topMargin
        const bottom = Math.max(top, flick.originY + flick.contentHeight + flick.bottomMargin - flick.height)
        return Math.max(top, Math.min(bottom, y))
    }

    function applyWheel(angleY, pixelY) {
        if (!enabled || !flick || (angleY === 0 && pixelY === 0))
            return false
        const top = flick.originY - flick.topMargin
        const bottom = Math.max(top, flick.originY + flick.contentHeight + flick.bottomMargin - flick.height)
        if (bottom <= top + 0.5)
            return false
        flick.cancelFlick()
        if (pixelY !== 0) {
            glide.running = false
            const nextY = clamp(flick.contentY - Math.max(-maxAdvance, Math.min(maxAdvance, pixelY)))
            flick.contentY = nextY
            writtenY = nextY
            rest.restart()
        } else {
            // From where the last notch is headed, so quick turns add up.
            const from = glide.running ? targetY : flick.contentY
            const delta = from - flick.contentY - angleY / 120 * notch
            const to = clamp(flick.contentY + Math.max(-maxAdvance, Math.min(maxAdvance, delta)))
            if (Theme.reduceMotion || Math.abs(to - flick.contentY) < 0.5) {
                glide.running = false
                flick.contentY = to
                writtenY = to
                moved()
                settled()
                return true
            }
            targetY = to
            writtenY = flick.contentY
            if (!glide.running)
                glide.running = true
        }
        moved()
        return true
    }

    WheelHandler {
        parent: scroller.flick
        target: null
        enabled: scroller.enabled
        onWheel: (event) => {
            if (!scroller.applyWheel(event.angleDelta.y, event.pixelDelta.y))
                event.accepted = false
        }
    }

    // Pixel events come in streams: at rest when they stop.
    Timer {
        id: rest
        interval: 150
        onTriggered: scroller.settled()
    }

    // VSync-locked exponential glide: continuous velocity across rapid wheel
    // turns and stops immediately if something else drags or jumps the view.
    FrameAnimation {
        id: glide
        onTriggered: {
            const flick = scroller.flick
            if (!flick || flick.dragging || flick.flicking
                    || Math.abs(flick.contentY - scroller.writtenY) > 1.5) {
                running = false
                return
            }
            const target = scroller.clamp(scroller.targetY)
            scroller.targetY = target
            const diff = target - flick.contentY
            if (Math.abs(diff) < 0.5) {
                flick.contentY = target
                scroller.writtenY = target
                running = false
                scroller.settled()
                return
            }
            const dt = Math.min(Math.max(frameTime, 1 / 240), 0.05)
            const nextY = scroller.clamp(flick.contentY + diff * (1 - Math.exp(-scroller.damping * dt)))
            flick.contentY = nextY
            scroller.writtenY = nextY
        }
    }
}
