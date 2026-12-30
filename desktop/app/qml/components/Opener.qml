// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Something that opens out of where it was in a list, and goes back into it: a
// chat out of its row, a photo out of its thumbnail, a notification out of its
// line. Give it the place it fills once it's open, and what it shows:
//
//     Opener {
//         id: opener
//         anchors.fill: parent
//         carries: [{ item: bigAvatar, from: row.avatar }]
//         ChatView { anchors.fill: parent }
//     }
//     onClicked: opener.open(row)
//
// Its frame grows from the row's place to its own and what's in it is there
// at once behind that, as one picture; nothing in it is laid out on the way.
// What's in `carries` flies from its place in the row to the one in here; with
// `fills` it covers that place, as a photo does its thumbnail.
//
// `opened` changes at once: hand over the keyboard and the clicks with it.
// `shown` is true until it's back in its place. If the row isn't there any more
// (scrolled away, deleted), it only fades.
Item {
    id: opener
    property bool opened: false
    readonly property bool shown: opened || run.running || fade.running
    readonly property bool moving: run.running || fade.running
    // Where it comes from.
    property Item from: null
    property real fromRadius: Theme.radiusMd
    property real radius: 0
    property color color: Theme.surface
    property var carries: []
    default property alias content: inner.content
    signal closed()

    function open(item) {
        from = item || null
        opened = true
    }
    function close() { opened = false }
    // At once, where the page goes at the same time.
    function closeNow() {
        opened = false
        fade.complete()
        run.jump(0)
        _done()
    }

    // 0 in the row's place, 1 in its own.
    readonly property real part: Math.max(0, run.value)
    property var _start: null
    property var _fliers: []
    property real _seen: 0

    function _rect(item) {
        const a = item.mapToItem(opener, 0, 0), b = item.mapToItem(opener, item.width, item.height)
        return Qt.rect(Math.min(a.x, b.x), Math.min(a.y, b.y), Math.abs(b.x - a.x), Math.abs(b.y - a.y))
    }
    function _between(a, b) { return a + (b - a) * part }
    // The row's place now, or null when it can't be seen.
    function _placeOf(item) {
        if (!item || !item.visible || item.width <= 0)
            return null
        const r = _rect(item)
        return r.y + r.height < 0 || r.y > height || r.x + r.width < 0 || r.x > width ? null : r
    }

    onOpenedChanged: {
        const place = Theme.reduceMotion ? null : _placeOf(from)
        if (place)
            _start = place
        if (!place && !run.running)
            run.jump(1)
        if (place) {
            // Caught on its way it goes on from there, as fast as it was.
            if (!run.running && opened)
                run.jump(0)
            _fly()
            run.feel = opened ? Theme.springMove : Theme.springLead
            run.target = opened ? 1 : 0
            // Closed without its row, the target is still where it was.
            run.kick()
        }
        fade.to = opened ? 1 : 0
        fade.duration = opened ? Theme.fadeNormal : (place ? Theme.leaveTime : Theme.fadeFast)
        fade.restart()
    }
    function _fly() {
        if (_fliers.length > 0)
            return
        const list = []
        for (const c of carries) {
            const place = c && c.item ? _placeOf(c.from) : null
            if (place)
                list.push(flier.createObject(window, { of: c.item, place: place, fills: c.fills === true }))
        }
        _fliers = list
    }
    function _land() {
        for (const f of _fliers)
            f.destroy()
        _fliers = []
    }
    function _done() {
        if (moving)
            return
        _land()
        if (!opened)
            closed()
    }

    MotionSpring {
        id: run
        prompt: true
        restDistance: 0.0005
        restSpeed: 0.02
        onRunningChanged: if (!running) Qt.callLater(opener._done)
    }
    NumberAnimation {
        id: fade
        target: opener
        property: "_seen"
        easing.type: opener.opened ? Easing.OutCubic : Easing.InQuad
        onRunningChanged: if (!running) Qt.callLater(opener._done)
    }

    visible: shown
    enabled: opened

    Rectangle {
        id: frame
        readonly property var start: opener._start || Qt.rect(0, 0, opener.width, opener.height)
        x: run.running ? opener._between(start.x, 0) : 0
        y: run.running ? opener._between(start.y, 0) : 0
        width: run.running ? Math.max(0, opener._between(start.width, opener.width)) : opener.width
        height: run.running ? Math.max(0, opener._between(start.height, opener.height)) : opener.height
        // Not less than none where the spring goes past its end.
        radius: run.running ? Math.max(0, opener._between(opener.fromRadius, opener.radius)) : opener.radius
        color: opener.color
        // The row is itself again as it's reached.
        opacity: run.running ? Math.min(1, opener.part * 8) : opener._seen
    }
    Item {
        id: window
        x: frame.x
        y: frame.y
        width: frame.width
        height: frame.height
        clip: run.running
        Picture {
            id: inner
            x: -window.x
            y: -window.y
            width: opener.width
            height: opener.height
            on: opener.moving && !Theme.reduceMotion
            opacity: opener._seen
        }
    }

    // The thing itself, in between its two places. It's left out of the rest
    // meanwhile.
    Component {
        id: flier
        ShaderEffectSource {
            id: flying
            property Item of
            property rect place
            property bool fills: false
            readonly property rect home: opener._rect(of)
            // As large as needed to cover the place, or to be as high.
            readonly property real first: fills
                ? Math.max(place.width / Math.max(1, home.width), place.height / Math.max(1, home.height))
                : place.height / Math.max(1, home.height)
            readonly property real by: opener._between(first, 1)
            sourceItem: of
            hideSource: true
            smooth: true
            width: home.width * by
            height: home.height * by
            x: opener._between(place.x + place.width / 2, home.x + home.width / 2) - width / 2 - window.x
            y: opener._between(place.y + place.height / 2, home.y + home.height / 2) - height / 2 - window.y
        }
    }
}
