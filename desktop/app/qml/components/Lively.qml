// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// How a small thing changes: pressed, on, hovered, a badge. In place of a
// Behavior with a duration of its own:
//
//     scale: mouse.pressed ? Theme.pressScale : 1
//     Lively on scale {}
//
// Not for text that moves (Glide) nor for what's drawn from a gesture
// (MotionSpring, which carries its speed on). Fades have Theme.fadeFast.
Behavior {
    enabled: !Theme.reduceMotion
    NumberAnimation {
        // Theme.springSmall: there at 0.13 s, a hair past it, still at 0.28.
        // From where it is, whenever it's changed.
        duration: Theme.smallTime
        easing.type: Easing.BezierSpline
        easing.bezierCurve: Theme.smallCurve
    }
}
