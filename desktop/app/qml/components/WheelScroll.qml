// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Scrolls `flick` with the wheel the way the system scrolls. Events that
// carry pixel distances (macOS gives them for a mouse wheel, from the system's
// own scroll speed and acceleration) move the view by exactly those pixels, and
// so do wheel angles finer than a notch (a Windows precision touchpad or a
// free-spinning wheel), which come in quick streams. Those are gathered and
// applied once a frame, so the view moves evenly however the events bunch up;
// the touchpad's own coasting arrives as more of them, so nothing is added.
// Whole notches (Windows, Linux) glide the system's lines a notch with an
// exponential frame damper, so rapid turns add smoothly without restarting the
// curve or lurching. Devices that report themselves as touchpads keep the
// view's own scrolling and momentum. At the end the wheel moves toward, the
// event goes on to the view behind, so a page keeps scrolling when a smaller
// scroll area passes under the pointer. Declare it beside the view, not inside
// it, which would attach the handler to the view's content instead.
Item {
    id: scroller
    required property Flickable flick
    // Lines a notch, from the system ("lines to scroll at a time" on Windows);
    // a negative count means a screen at a time.
    property int lines: Qt.styleHints.wheelScrollLines
    // Pixels for one line: three lines make the 100 a browser scrolls a notch.
    property real lineHeight: 100 / 3
    // Pixels for one notch (120 units of angle) when no pixel distance comes.
    property real notch: lines < 0
        ? (flick ? Math.max(lineHeight, flick.height - lineHeight) : lineHeight * 3)
        : (lines > 0 ? lines : 3) * lineHeight
    // Exponential glide speed (1/s) for mouse-wheel notches; higher settles
    // faster. 20 covers 90% of a notch in about 115 ms.
    property real damping: 20
    // How far ahead of the view queued wheel motion may get, so a fast spin
    // doesn't run a long way past where the hand stopped, and a paginated view
    // can load in time.
    property real maxAdvance: Math.max(notch * 2, flick ? flick.height * 1.5 : 0)
    // The glide's top speed in pixels a second, so one frame never moves far
    // enough to build a screenful of rows at once.
    property real maxSpeed: Math.max(3000, flick ? flick.height * 15 : 0)
    // The wheel is moving the view.
    readonly property bool active: glide.running || rest.running
    // The wheel moved the view; `settled` when it has come to rest, or when
    // its motion was cut short.
    signal moved()
    signal settled()

    // Where the view is headed.
    property real targetY: 0
    property real writtenY: 0
    // This view took the first event of the stream in progress, so the rest of
    // the stream stays here even once the view reaches its end; a stream that
    // starts at the end goes on to the view behind.
    property bool latched: false
    // The stream in progress carries wheel angles finer than a notch.
    property bool fineStream: false
    // One device pixel: the view rests and moves on whole ones, so text keeps
    // its place against what's behind it.
    readonly property real devicePixel: 1 / (Screen.devicePixelRatio > 0 ? Screen.devicePixelRatio : 1)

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

    // On a whole device pixel, except at the ends, which are kept exactly.
    function snapped(y) {
        const top = topEdge()
        const bottom = bottomEdge()
        if (y <= top)
            return top
        if (y >= bottom)
            return bottom
        return Math.max(top, Math.min(bottom, Math.round(y / devicePixel) * devicePixel))
    }

    // Declines the event at `edge`, so the Flickable itself passes it on
    // instead of flicking the last fraction of a pixel.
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
        // Nothing else has moved the view since the wheel last did.
        const untouched = Math.abs(flick.contentY - writtenY) <= 1.5
        // A glide or a frame of gathered motion is under way.
        const moving = glide.running && untouched
        // A negative delta moves down the page (contentY grows).
        const down = (pixelY !== 0 ? pixelY : angleY) < 0
        const edge = down ? bottom : top
        // Where the view is headed, so a notch past a glide's end passes on.
        const from = moving ? targetY : flick.contentY
        const atEdge = down ? from >= bottom - 0.5 : from <= top + 0.5
        const fine = pixelY === 0 && (angleY % 120 !== 0 || (streaming && fineStream))
        if (atEdge) {
            // Already on the way there: that motion finishes smoothly and this
            // event stays here; the next one, at rest, goes on.
            if (moving || (streaming && latched && (pixelY !== 0 || fine)))
                return true
            return release(edge)
        }
        flick.cancelFlick()
        if (!moving)
            writtenY = flick.contentY
        if (pixelY !== 0 || fine) {
            latched = true
            fineStream = fine
            const pixels = pixelY !== 0 ? pixelY : angleY / 120 * notch
            // From the exact place the stream has reached, which the view
            // shows rounded to a device pixel, so slow motion isn't lost to
            // rounding; from the view itself if a notch's glide is cut short.
            const base = glide.direct && (moving || (streaming && untouched)) ? targetY : flick.contentY
            targetY = clamp(flick.contentY + bounded(base - pixels - flick.contentY))
            glide.direct = true
            glide.running = true
            rest.restart()
            moved()
            return true
        }
        // A notch after a stream ends the stream, but keeps `active` set.
        const wasStreaming = streaming
        latched = false
        // From where the last notch is headed, so quick turns add up.
        const to = clamp(flick.contentY + bounded(from - flick.contentY - angleY / 120 * notch))
        if (Theme.reduceMotion || Math.abs(to - flick.contentY) < devicePixel / 2) {
            glide.running = false
            rest.stop()
            flick.contentY = to
            writtenY = to
            moved()
            settled()
            return true
        }
        targetY = snapped(to)
        glide.direct = false
        glide.running = true
        if (wasStreaming)
            rest.stop()
        moved()
        return true
    }

    // One frame of motion toward `targetY`.
    function step(frameTime) {
        const flick = scroller.flick
        if (!flick || flick.dragging || flick.flicking
                || Math.abs(flick.contentY - writtenY) > 1.5) {
            glide.running = false
            // A stream in progress settles when it rests.
            if (!rest.running)
                settled()
            return
        }
        const target = clamp(targetY)
        targetY = target
        const y = flick.contentY
        const diff = target - y
        let next = target
        if (!glide.direct && Math.abs(diff) > devicePixel) {
            const dt = Math.min(Math.max(frameTime, 1 / 240), 0.05)
            const limit = maxSpeed * dt
            const ideal = Math.max(-limit, Math.min(limit, diff * (1 - Math.exp(-damping * dt))))
            next = snapped(y + ideal)
            // Rounding ate the step near the end: still move a device pixel.
            if (Math.abs(next - y) < devicePixel / 2)
                next = snapped(y + (diff > 0 ? devicePixel : -devicePixel))
            if (diff > 0 ? next > target : next < target)
                next = target
        } else if (glide.direct) {
            next = snapped(target)
        }
        if (next !== y)
            flick.contentY = next
        writtenY = next
        // Gathered motion is done when it's applied; a glide when it arrives.
        if (glide.direct || next === target) {
            glide.running = false
            if (!rest.running)
                settled()
        }
    }

    // In the view's content item, below the content (a negative z stacks a
    // child under its parent, so this sits between the content and the
    // Flickable): a scroll area inside the content gets the wheel first, this
    // comes before the Flickable's own wheel scrolling, and a declined event
    // goes on to the Flickable and the views behind it. It covers the visible
    // area, wherever the content starts, so a list that runs from the bottom
    // up, rows added above and top margins are all inside it. A WheelHandler
    // can't do this: it stops the event whether or not its handler takes it.
    MouseArea {
        parent: scroller.flick ? scroller.flick.contentItem : null
        x: scroller.flick ? scroller.flick.contentX : 0
        y: scroller.flick ? scroller.flick.contentY : 0
        width: scroller.flick ? scroller.flick.width : 0
        height: scroller.flick ? scroller.flick.height : 0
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
            if (!glide.running)
                scroller.settled()
        }
    }

    // VSync-locked: gathered pixel motion is applied once a frame, and notches
    // glide with continuous velocity across rapid turns. Stops at once if
    // something else drags or jumps the view.
    FrameAnimation {
        id: glide
        // Applies gathered pixel motion as it is, rather than gliding to it.
        property bool direct: false
        onTriggered: scroller.step(frameTime)
    }
}
