// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A short text that changes in place: a number, a count, a state. The old one
// goes up and out, the new one comes from below; a number that gets smaller
// goes the other way. Set `text`; the look is a Txt's (`role`, `color`,
// `size`, `weight`). Not for what ticks along by itself, such as a time.
Item {
    id: changing
    property string text
    property alias role: now.role
    property alias color: now.color
    property alias size: now.size
    property alias weight: now.weight
    property alias muted: now.muted
    property alias verbatim: now.verbatim
    property bool moves: true
    readonly property bool moving: run.running

    property string _old: ""
    property int _way: 1
    property real _part: 1
    property bool _ready: false

    implicitWidth: now.implicitWidth
    implicitHeight: now.implicitHeight
    baselineOffset: now.baselineOffset
    clip: moving

    property string _shown: ""
    onTextChanged: _change()
    function _change() {
        const from = _shown
        _shown = text
        if (!_ready || !moves || !visible || from === text || from.length === 0)
            return
        const a = parseFloat(from), b = parseFloat(text)
        _old = from
        _way = !isNaN(a) && !isNaN(b) && b < a ? -1 : 1
        run.restart()
    }
    Component.onCompleted: {
        _shown = text
        _ready = true
    }

    NumberAnimation {
        id: run
        target: changing
        property: "_part"
        from: 0
        to: 1
        duration: Theme.reduceMotion ? Theme.fadeFast : Theme.fadeNormal
        easing.type: Easing.OutCubic
        onStopped: changing._old = ""
    }
    readonly property real _far: Theme.reduceMotion ? 0 : height * 0.6

    Txt {
        id: now
        width: Math.min(implicitWidth, changing.width)
        text: changing._shown
        opacity: changing._part
        layer.enabled: changing.moving && Theme.pictures
        layer.smooth: true
        transform: Translate { y: (1 - changing._part) * changing._way * changing._far }
    }
    Loader {
        active: changing._old.length > 0
        sourceComponent: Txt {
            role: now.role
            color: now.color
            size: now.size
            weight: now.weight
            verbatim: now.verbatim
            text: changing._old
            // Only the new one is read out.
            Accessible.ignored: true
            opacity: 1 - changing._part
            layer.enabled: Theme.pictures
            layer.smooth: true
            transform: Translate { y: -changing._part * changing._way * changing._far }
        }
    }
}
