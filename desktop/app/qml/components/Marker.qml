// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The mark behind the one that's picked: in the side bar, tabs, a segmented
// choice, the device pills. When another one is picked it stretches to the
// new place and gathers there. Declare it before the choices (under them),
// in the same parent as their row, and give it the look with `color`,
// `radius` and children.
//
//     Marker {
//         at: picked ? { key: picked.key, x: row.x + picked.x, y: picked.y,
//                        width: picked.width, height: picked.height } : null
//     }
//
// `at` is where the picked one is, in the marker's parent, with a `key` that
// says which. It moves only when the key changes: when a layout moves the one
// that's picked (the window's size, a longer name), it's there at once.
Rectangle {
    id: marker
    property var at: null
    // Off: always there at once.
    property bool moves: true
    readonly property bool moving: leftEdge.running || rightEdge.running || topEdge.running || bottomEdge.running

    property var _key: undefined

    function _place() {
        if (!at) {
            _key = undefined
            return
        }
        const to = { l: at.x, r: at.x + at.width, t: at.y, b: at.y + at.height }
        const slides = moves && !Theme.reduceMotion && _key !== undefined && _key !== at.key && at.width > 0
        const same = _key === at.key
        _key = at.key
        if (slides) {
            // The edge on the side it goes to leads.
            const ahead = to.l + to.r > leftEdge.target + rightEdge.target
            const down = to.t + to.b > topEdge.target + bottomEdge.target
            leftEdge.feel = ahead ? Theme.springTrail : Theme.springLead
            rightEdge.feel = ahead ? Theme.springLead : Theme.springTrail
            topEdge.feel = down ? Theme.springTrail : Theme.springLead
            bottomEdge.feel = down ? Theme.springLead : Theme.springTrail
        }
        for (const pair of [[leftEdge, to.l], [rightEdge, to.r], [topEdge, to.t], [bottomEdge, to.b]]) {
            const edge = pair[0]
            // Still on its way there: it goes on to where that is now.
            edge.enabled = slides || (same && edge.running)
            edge.target = pair[1]
        }
    }
    onAtChanged: _place()
    Component.onCompleted: _place()

    visible: at !== null
    x: leftEdge.value
    y: topEdge.value
    width: Math.max(0, rightEdge.value - leftEdge.value)
    height: Math.max(0, bottomEdge.value - topEdge.value)

    component Edge: MotionSpring {
        prompt: true
        restDistance: 0.1
        restSpeed: 5
    }
    Edge { id: leftEdge }
    Edge { id: rightEdge }
    Edge { id: topEdge }
    Edge { id: bottomEdge }
}
