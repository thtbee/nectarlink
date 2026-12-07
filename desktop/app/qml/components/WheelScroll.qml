// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// Scrolls `flick` with the wheel the way the system scrolls. Events that
// carry pixel distances (macOS gives them for a mouse wheel, from the system's
// own scroll speed and acceleration) move the view by exactly those pixels, and
// so do wheel angles finer than a notch (a Windows precision touchpad or a
// free-spinning wheel), which come in quick streams. Whole notches (Windows,
// Linux) glide `notch` pixels a notch with an exponential frame damper so rapid
// turns add smoothly without restarting the curve or lurching. Devices that
// report themselves as touchpads keep the view's own scrolling and momentum.
// At the end the wheel moves toward, the event goes on to the view behind, so
// a page keeps scrolling when a smaller scroll area passes under the pointer.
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
    // The wheel moved the view; `settled` when it has come to rest, or when
    // its motion was cut short.
    signal moved()
    signal settled()

    property real targetY: 0
    property real writtenY: 0
    // This view took the first event of the stream in progress, so the rest of
    // the stream stays here even once the view reaches its end; a stream that
    // starts at the end goes on to the view behind.
    property bool latched: false
    // The stream in progress carries wheel angles finer than a notch.
    property bool fineStream: false

    width: 0
    height: 0

    function stop() {
        const was = active
        glide.running = false
        rest.stop()
        latched = false
        if (was)
            settled()
    }

    onEnabledChanged: if (!enabled) stop()

    function topEdge() {
        return flick.originY - flick.topMargin
    }

    function bottomEdge() {
        return Math.max(topEdge(), flick.originY + flick.contentHeight + flick.bottomMargin - flick.height)
    }

    function clamp(y) {
        return Math.max(topEdge(), Math.min(bottomEdge(), y))
    }

    function bounded(delta) {
        return Math.max(-maxAdvance, Math.min(maxAdvance, delta))
    }

    // Declines the event at `edge`. A glide still heading there finishes now,
    // so the view sits exactly at its end and the Flickable itself passes the
    // event on instead of flicking the last few pixels.
    function release(edge) {
        const was = active
        glide.running = false
        rest.stop()
        latched = false
        if (flick.contentY !== edge)
            flick.contentY = edge
        writtenY = edge
        if (was)
            settled()
        return false
    }

    // Returns whether the view took the event; false lets it go on.
    function applyWheel(angleY, pixelY) {
        if (!enabled || !flick || (angleY === 0 && pixelY === 0))
            return false
        const top = topEdge()
        const bottom = bottomEdge()
        if (bottom <= top + 0.5)
            return false
        const streaming = rest.running
        // A negative delta moves down the page (contentY grows).
        const down = (pixelY !== 0 ? pixelY : angleY) < 0
        const edge = down ? bottom : top
        // Where the view is headed, so a notch past a glide's end passes on.
        const from = glide.running ? targetY : flick.contentY
        const atEdge = down ? from >= bottom - 0.5 : from <= top + 0.5
        const fine = pixelY === 0 && (angleY % 120 !== 0 || (streaming && fineStream))
        if (pixelY !== 0 || fine) {
            if (atEdge && !(streaming && latched))
                return release(edge)
            glide.running = false
            flick.cancelFlick()
            latched = true
            fineStream = fine
            const pixels = pixelY !== 0 ? pixelY : angleY / 120 * notch
            const nextY = clamp(flick.contentY - bounded(pixels))
            const changed = Math.abs(nextY - flick.contentY) > 0.001
            flick.contentY = nextY
            writtenY = nextY
            rest.restart()
            if (changed)
                moved()
            return true
        }
        if (atEdge)
            return release(edge)
        flick.cancelFlick()
        rest.stop()
        latched = false
        // From where the last notch is headed, so quick turns add up.
        const delta = from - flick.contentY - angleY / 120 * notch
        const to = clamp(flick.contentY + bounded(delta))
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
        moved()
        return true
    }

    // In the view's content item, below the content (a negative z stacks a
    // child under its parent, so this sits between the content and the
    // Flickable): a scroll area inside the content gets the wheel first, this
    // comes before the Flickable's own wheel scrolling, and a declined event
    // goes on to the Flickable and the views behind it. A WheelHandler can't
    // do this: it stops the event whether or not its handler takes it.
    MouseArea {
        parent: scroller.flick ? scroller.flick.contentItem : null
        anchors.fill: parent
        z: -1
        enabled: scroller.enabled
        acceptedButtons: Qt.NoButton
        onWheel: (wheel) => {
            const touchpad = !!wheel.device && wheel.device.type === PointerDevice.TouchPad
            wheel.accepted = !touchpad && scroller.applyWheel(wheel.angleDelta.y, wheel.pixelDelta.y)
        }
    }

    // Pixel events come in streams: at rest when they stop.
    Timer {
        id: rest
        interval: 150
        onTriggered: {
            scroller.latched = false
            scroller.settled()
        }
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
                scroller.settled()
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
