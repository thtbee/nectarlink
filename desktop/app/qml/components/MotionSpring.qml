// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick

// One number on a spring, moved by the real time between frames along the
// spring's exact path, so it moves on every frame and traces the same curve
// at any refresh rate (Qt's SpringAnimation steps in whole 16 ms ticks,
// which judders at 120 and 144 Hz).
//
// Read `value`; set `target` and it springs there from where it is, keeping
// its speed. `velocity` can be set before a new target to hand over a
// gesture's speed (a drag let go). `jump(to)` puts it somewhere at once.
// `stiffness` and `damping` are the token springs' (docs/design/tokens.json:
// snappy is 620 and 34); critical damping is 2 * sqrt(stiffness * mass).
FrameAnimation {
    id: spring
    property real target: 0
    property real value: 0
    property real velocity: 0
    property real stiffness: 620
    property real damping: 34
    property real mass: 1
    // It stops once it's this close to the target, in the value's own
    // units, and slower than `restSpeed` units a second.
    property real restDistance: 0.001
    property real restSpeed: 0.01
    // Off: `value` follows `target` at once (reduced motion).
    property bool enabled: true
    signal settled()

    property bool _ready: false
    property bool _fresh: false

    onTargetChanged: kick()
    onEnabledChanged: if (!enabled) jump(target)

    // Starts it towards `target`, if it isn't there and still.
    function kick() {
        if (!_ready)
            return
        if (!enabled) {
            jump(target)
            return
        }
        if (Math.abs(value - target) < restDistance && Math.abs(velocity) < restSpeed) {
            if (running)
                stop()
            value = target
            velocity = 0
            return
        }
        if (!running) {
            _fresh = true
            start()
        }
    }

    function jump(to) {
        if (running)
            stop()
        value = to
        velocity = 0
    }

    // Moves it on by `seconds` along the spring's exact path, so it's the
    // same curve at any frame rate and after any frame time.
    function advance(seconds) {
        if (value === target && velocity === 0) {
            if (running)
                stop()
            return
        }
        // Long stalls don't throw it across the screen.
        let t = Math.min(Math.max(seconds, 0), 0.064)
        // The change came during the frame before this one: move on this one.
        if (_fresh)
            t = Math.max(t, 1 / 60)
        _fresh = false
        if (stiffness <= 0 || mass <= 0) {
            jump(target)
            settled()
            return
        }
        const w0 = Math.sqrt(stiffness / mass)
        const zeta = damping / (2 * Math.sqrt(stiffness * mass))
        const y0 = value - target
        const v0 = velocity
        let y = 0
        let v = 0
        if (Math.abs(zeta - 1) < 1e-3) {
            const e = Math.exp(-w0 * t)
            const b = v0 + w0 * y0
            y = (y0 + b * t) * e
            v = (v0 - w0 * b * t) * e
        } else if (zeta < 1) {
            const wd = w0 * Math.sqrt(1 - zeta * zeta)
            const e = Math.exp(-zeta * w0 * t)
            const c = Math.cos(wd * t)
            const s = Math.sin(wd * t)
            y = e * (y0 * c + (v0 + zeta * w0 * y0) / wd * s)
            v = e * (v0 * c - (zeta * w0 * v0 + w0 * w0 * y0) / wd * s)
        } else {
            const root = Math.sqrt(zeta * zeta - 1)
            const r1 = -w0 * (zeta - root)
            const r2 = -w0 * (zeta + root)
            const c1 = (v0 - r2 * y0) / (r1 - r2)
            const c2 = y0 - c1
            const e1 = Math.exp(r1 * t)
            const e2 = Math.exp(r2 * t)
            y = c1 * e1 + c2 * e2
            v = c1 * r1 * e1 + c2 * r2 * e2
        }
        if (Math.abs(y) < restDistance && Math.abs(v) < restSpeed) {
            stop()
            velocity = 0
            value = target
            settled()
            return
        }
        velocity = v
        value = target + y
    }

    onTriggered: advance(frameTime)

    Component.onCompleted: {
        value = target
        _ready = true
    }
}
