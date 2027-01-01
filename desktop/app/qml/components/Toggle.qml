// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A switch. Bind `checked` to the source of truth and handle `toggled`.
//
// It moves the moment it's clicked (or Space, Enter, a screen reader's
// toggle, or a drag let go past the middle) and holds the new state until
// `checked` catches up, ignoring an older value that arrives in between, so
// it never flickers. If `checked` hasn't caught up after `confirmTimeout`, or
// the caller calls `reject(reason)`, it eases back and says why, in a tip
// and to screen readers. A source that changes inside `toggled` (most
// settings) confirms it at once.
//
// The knob and the colors follow one number, `pos` (0 off, 1 on), on a
// spring: a hair of overshoot in Bloom, Graphite, Hive and Glass, none in
// Fluent. Hover and press are transforms, so nothing fights the knob's
// travel. With reduced motion it jumps and only the colors fade.
FocusScope {
    id: toggle
    property bool checked: false
    property string label
    // How long a change can wait for `checked` to follow, in ms. 0: no
    // hold, `checked` alone decides what shows.
    property int confirmTimeout: 4000
    // Off: shows the state but takes no input of its own; whatever it sits
    // in (a chip) handles the click and calls flip().
    property bool interactive: true
    // Smaller, drawn at its own size rather than scaled (a chip).
    property bool compact: false
    // "spring", or "bezier" for a flat 167 ms curve with no overshoot. The
    // app's --switch-motion=bezier picks it everywhere, to compare.
    property string motion: Qt.application.arguments.indexOf("--switch-motion=bezier") >= 0 ? "bezier" : "spring"
    // Why the last change didn't happen, or "".
    property string failure: ""
    signal toggled(bool checked)

    // What it shows: the change it's waiting on, or `checked`.
    readonly property bool shownOn: _holding ? _held : checked
    // Waiting for `checked` to follow a change.
    readonly property bool pending: _holding && checked !== _held
    // Where the knob is: 0 off, 1 on (a little past either end while it settles).
    readonly property real pos: _bezier ? _bezPos : spring.value
    // 0..1 for the colors: they arrive with the knob, or fade with reduced motion.
    readonly property real tone: Theme.reduceMotion && !_dragging ? _fade : Math.max(0, Math.min(1, pos))
    // The knob's size against its resting one, and the press stretch.
    readonly property real thumbScale: _rest + (1 - _rest) * Math.max(_hover, _press)
    readonly property real thumbStretch: thumbScale + (_stretchTo - 1) * _press

    // Flips it, as a click does.
    function flip() {
        _commit(!shownOn)
    }

    // The change didn't happen: eases back to `checked`, and says `reason`
    // (if any) in a tip and to screen readers.
    function reject(reason) {
        _holding = false
        timer.stop()
        failure = reason || ""
        if (failure.length > 0) {
            // The reason shows for a while without hovering.
            timer.interval = 4000
            timer.restart()
            if (typeof toggle.Accessible.announce === "function")
                toggle.Accessible.announce(failure)
        }
    }

    property bool _holding: false
    property bool _held: false
    property bool _dragging: false
    property bool _dragged: false
    property real _pressX: 0
    property real _pressPos: 0
    property real _lastPos: 0
    property real _lastTime: 0
    property real _dragVelocity: 0
    property bool _keyDown: false
    property bool _fadeJump: false
    readonly property bool _bezier: motion === "bezier"
    readonly property bool _mirrored: LayoutMirroring.enabled
    readonly property real _k: compact ? 0.72 : 1
    // The knob's travel, center to center: each end's center is the cap's.
    readonly property real _offX: _mirrored ? width - height / 2 : height / 2
    readonly property real _onX: _mirrored ? height / 2 : width - height / 2
    readonly property real _travel: Math.max(1, width - height)
    // The knob is drawn at its hover size and scaled: Material's knob is
    // smaller off than on; WinUI's is the same size both ways.
    readonly property real _thumbBase: Math.round((Theme.fluent ? 14 : 20) * _k)
    readonly property real _rest: Theme.fluent ? 12 / 14 : (16 + 2 * tone) / 20
    readonly property real _stretchTo: Theme.fluent ? 17 / 14 : 22 / 20

    // Hover and press, eased.
    property real _hover: mouse.containsMouse && interactive ? 1 : 0
    Behavior on _hover { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
    // Stays stretched while dragged, as WinUI's does.
    property real _press: mouse.pressed || _keyDown ? 1 : 0
    Behavior on _press { enabled: !Theme.reduceMotion; NumberAnimation { duration: 90; easing.type: Easing.OutCubic } }
    // Reduced motion: the colors' own 120 ms fade.
    // After a drag they're already there: no fade.
    property real _fade: shownOn ? 1 : 0
    Behavior on _fade {
        enabled: Theme.reduceMotion && !toggle._fadeJump
        NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic }
    }
    // The flat curve, when `motion` is "bezier".
    property real _bezPos: shownOn ? 1 : 0
    Behavior on _bezPos {
        enabled: toggle._bezier && !Theme.reduceMotion && !toggle._dragging
        NumberAnimation { duration: 167; easing.type: Easing.BezierSpline; easing.bezierCurve: [0.2, 0, 0, 1, 1, 1] }
    }

    MotionSpring {
        id: spring
        target: toggle.shownOn ? 1 : 0
        enabled: !Theme.reduceMotion && !toggle._bezier
        // It answers in the frame after the click, 90% of the way in 100 ms.
        // Fluent's settles flat (critically damped, 2 * sqrt(900)), a little
        // stiffer so it isn't slower to arrive.
        prompt: true
        stiffness: Theme.fluent ? 900 : Theme.springSmall.stiffness
        damping: Theme.fluent ? 60 : Theme.springSmall.damping
    }

    function _mix(a, b, t) {
        return Qt.rgba(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t, a.a + (b.a - a.a) * t)
    }
    function _alpha(c, a) {
        return Qt.rgba(c.r, c.g, c.b, a)
    }

    function _commit(next) {
        if (!enabled)
            return
        failure = ""
        timer.stop()
        _held = next
        _holding = confirmTimeout > 0
        if (_holding) {
            timer.interval = confirmTimeout
            timer.restart()
        }
        toggled(next)
    }

    onCheckedChanged: {
        // The change arrived. An older value on the way is ignored.
        if (_holding && checked === _held) {
            _holding = false
            timer.stop()
        }
    }

    function _dragStart(x) {
        _dragged = false
        _dragging = false
        _pressX = x
        _pressPos = Math.max(0, Math.min(1, pos))
    }
    function _dragMove(x) {
        const dx = x - _pressX
        if (!_dragging) {
            if (Math.abs(dx) < Qt.styleHints.startDragDistance)
                return
            _dragging = true
            _dragged = true
            mouse.preventStealing = true
            _lastPos = _pressPos
            _lastTime = Date.now()
            _dragVelocity = 0
        }
        const p = Math.max(0, Math.min(1, _pressPos + (_mirrored ? -dx : dx) / _travel))
        const now = Date.now()
        const dt = (now - _lastTime) / 1000
        if (dt > 0.001) {
            // Smoothed, in units a second, for the spring to carry on with.
            _dragVelocity = 0.6 * ((p - _lastPos) / dt) + 0.4 * _dragVelocity
            _lastPos = p
            _lastTime = now
        }
        _bezPos = p
        spring.jump(p)
    }
    function _dragEnd(commit) {
        if (!_dragging)
            return
        _dragging = false
        mouse.preventStealing = false
        const next = commit ? pos >= 0.5 : shownOn
        // A drag that stopped a moment before letting go has no speed left.
        const still = Date.now() - _lastTime > 80
        spring.velocity = still ? 0 : Math.max(-20, Math.min(20, _dragVelocity))
        _bezPos = Qt.binding(() => toggle.shownOn ? 1 : 0)
        _fadeJump = true
        if (next !== shownOn)
            _commit(next)
        else
            spring.kick()
        _fadeJump = false
    }

    implicitWidth: Math.round((Theme.fluent ? 40 : 46) * _k)
    implicitHeight: Math.round((Theme.fluent ? 20 : 28) * _k)
    activeFocusOnTab: interactive
    opacity: enabled ? 1 : 0.38

    Accessible.role: Accessible.CheckBox
    Accessible.name: label
    Accessible.description: failure
    Accessible.checkable: true
    Accessible.checked: shownOn
    Accessible.ignored: !interactive
    // Screen readers toggle it, others (UI Automation's Invoke) press it. Without a
    // handler Qt sets `checked` itself: it showed on and nothing was saved.
    Accessible.onToggleAction: if (toggle.enabled && toggle.interactive) toggle.flip()
    Accessible.onPressAction: if (toggle.enabled && toggle.interactive) toggle.flip()
    Keys.onPressed: (event) => {
        if (event.key === Qt.Key_Space || event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
            event.accepted = true
            if (event.isAutoRepeat || !toggle.enabled || !toggle.interactive)
                return
            toggle._keyDown = true
            toggle.flip()
        }
    }
    Keys.onReleased: (event) => {
        if (event.key === Qt.Key_Space || event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
            event.accepted = true
            if (!event.isAutoRepeat)
                toggle._keyDown = false
        }
    }
    onActiveFocusChanged: if (!activeFocus) _keyDown = false

    // While holding, the deadline for `checked` to follow; after a failure,
    // how long its reason shows without hovering.
    Timer {
        id: timer
        onTriggered: {
            if (!toggle._holding)
                return
            if (toggle.checked === toggle._held)
                toggle._holding = false
            else
                toggle.reject(qsTr("Couldn't change this. Try again."))
        }
    }

    // A slow change (a phone's answer) shows it's on its way: after 400 ms
    // the knob breathes (dims, with reduced motion). Made only while waiting.
    property bool _pendingLong: false
    property real _pulse: 0
    readonly property real _thumbOpacity: !_pendingLong ? 1 : (Theme.reduceMotion ? 0.7 : 1 - 0.35 * _pulse)
    Loader {
        active: toggle.pending
        sourceComponent: Item {
            Timer {
                interval: 400
                running: true
                onTriggered: toggle._pendingLong = true
            }
            SequentialAnimation {
                running: toggle._pendingLong && !Theme.reduceMotion && toggle.visible
                loops: Animation.Infinite
                NumberAnimation { target: toggle; property: "_pulse"; from: 0; to: 1; duration: 600; easing.type: Easing.InOutSine }
                NumberAnimation { target: toggle; property: "_pulse"; from: 1; to: 0; duration: 600; easing.type: Easing.InOutSine }
            }
            Component.onDestruction: {
                toggle._pendingLong = false
                toggle._pulse = 0
            }
        }
    }

    // Hive: a soft honey halo around a switch that's on.
    Rectangle {
        visible: Theme.hive && opacity > 0
        anchors.fill: track
        anchors.margins: -3
        radius: track.radius + 3
        color: Theme.glow
        opacity: toggle.tone * (0.55 + 0.45 * toggle._hover)
    }

    // Fluent: WinUI's ToggleSwitch. Off, a stroked track with a dark knob; on,
    // the accent with a knob in its text color. The knob grows under the
    // pointer and stretches while pressed.
    Rectangle {
        id: fluentTrack
        objectName: "toggleFluentTrack"
        visible: Theme.fluent
        anchors.fill: parent
        radius: height / 2
        readonly property color onFill: toggle._alpha(Theme.primary,
            1 - 0.10 * Math.max(toggle._hover, toggle._press) - 0.10 * toggle._press)
        readonly property color offFill: toggle._mix(Theme.controlAltFill, Theme.subtleFillSecondary,
            toggle._hover * (1 - toggle._press))
        color: toggle._mix(offFill, onFill, toggle.tone)
        // Ends in the fill's own color, so on reads as borderless.
        border.width: 1
        border.color: toggle._mix(Theme.controlStrong, onFill, toggle.tone)

        Rectangle {
            id: fluentKnob
            objectName: "toggleFluentKnob"
            width: toggle._thumbBase
            height: toggle._thumbBase
            radius: height / 2
            x: toggle._offX + (toggle._onX - toggle._offX) * toggle.pos - width / 2
            anchors.verticalCenter: parent.verticalCenter
            color: toggle._mix(Theme.controlStrong, Theme.primaryContent, toggle.tone)
            opacity: toggle._thumbOpacity
            transform: Scale {
                origin.x: fluentKnob.width / 2
                origin.y: fluentKnob.height / 2
                xScale: toggle.thumbStretch
                yScale: toggle.thumbScale
            }
        }
    }

    Rectangle {
        id: track
        objectName: "toggleTrack"
        visible: !Theme.fluent
        anchors.fill: parent
        radius: Theme.graphite ? Theme.radiusSm * toggle._k : height / 2
        // Glass, off: a smoky well dark enough that it and the white thumb in
        // it each stand out at least 3:1, even on a light card.
        readonly property color onColor: Theme.glass
            ? toggle._alpha(Theme.primary, Theme.dark ? 0.68 : 0.80)
            : Theme.primary
        readonly property color offColor: Theme.glass
            ? (Theme.dark ? Qt.rgba(0, 0, 0, 0.28) : Qt.rgba(0, 0, 0, 0.46))
            : Theme.surfaceContainerHighest
        color: toggle._mix(offColor, onColor, toggle.tone)
        // Off, an outline; on, it ends in the fill's color and reads as none.
        border.width: Theme.glass || toggle.compact ? 1 : 1.5
        border.color: Theme.glass
            ? toggle._mix(Qt.rgba(1, 1, 1, Theme.dark ? 0.16 : 0.55), Qt.rgba(1, 1, 1, Theme.dark ? 0.26 : 0.50), toggle.tone)
            : toggle._mix(Theme.outline, onColor, toggle.tone)

        // Glass: subtle curved reflection along the top of the switch track.
        Rectangle {
            visible: Theme.glass
            anchors.fill: parent
            radius: track.radius
            gradient: Gradient {
                GradientStop {
                    position: 0.0
                    color: Qt.rgba(1, 1, 1, Theme.dark ? 0.08 + 0.12 * toggle.tone : 0.12 + 0.16 * toggle.tone)
                }
                GradientStop { position: 0.55; color: Qt.rgba(1, 1, 1, 0.0) }
            }
        }

        Rectangle {
            id: thumb
            objectName: "toggleThumb"
            width: toggle._thumbBase
            height: toggle._thumbBase
            radius: Theme.graphite ? Theme.radiusXs : height / 2
            x: toggle._offX + (toggle._onX - toggle._offX) * toggle.pos - width / 2
            anchors.verticalCenter: parent.verticalCenter
            readonly property color offColor: Theme.glass
                ? (Theme.dark ? Qt.rgba(1, 1, 1, 0.84 + 0.10 * toggle._hover) : Qt.rgba(1, 1, 1, 0.92 + 0.06 * toggle._hover))
                : toggle._mix(Theme.outline, Theme.surfaceContentVariant, toggle._hover)
            readonly property color onColor: Theme.glass ? "#FFFFFF" : Theme.primaryContent
            color: toggle._mix(offColor, onColor, toggle.tone)
            opacity: toggle._thumbOpacity
            // Glass's rim stays a crisp pixel at any scale.
            border.width: Theme.glass ? 1 / Math.max(0.5, toggle.thumbScale) : 0
            border.color: Theme.dark ? Qt.rgba(1, 1, 1, 0.65) : Qt.rgba(0, 0, 0, 0.10)
            transform: Scale {
                origin.x: thumb.width / 2
                origin.y: thumb.height / 2
                xScale: toggle.thumbStretch
                yScale: toggle.thumbScale
            }
        }
    }

    // Keyboard focus, around whichever track shows.
    Rectangle {
        anchors.fill: parent
        anchors.margins: -3
        radius: (Theme.fluent ? fluentTrack.radius : track.radius) + 3
        color: "transparent"
        border.width: 2
        border.color: Theme.primary
        visible: Theme.focusVisible(toggle)
    }

    MouseArea {
        id: mouse
        anchors.fill: parent
        enabled: toggle.interactive
        hoverEnabled: true
        cursorShape: Theme.controlCursor
        onPressed: (m) => toggle._dragStart(m.x)
        onPositionChanged: (m) => { if (pressed) toggle._dragMove(m.x) }
        onReleased: toggle._dragEnd(true)
        onCanceled: toggle._dragEnd(false)
        onClicked: { if (!toggle._dragged) toggle.flip() }
    }

    // Why a change didn't happen: shown for a few seconds, then on hover.
    // Drawn here (the app doesn't ship Qt Quick Controls' styles), and made
    // only once there's a reason.
    Loader {
        z: 20
        active: toggle.failure.length > 0
        sourceComponent: Rectangle {
            objectName: "toggleFailureTip"
            visible: timer.running || mouse.containsMouse
            width: Math.min(failureText.implicitWidth + 16, 260)
            height: failureText.implicitHeight + 10
            // Switches sit at a row's end: the tip opens back across the row.
            x: toggle._mirrored ? 0 : toggle.width - width
            y: -height - 6
            radius: Theme.radiusSm
            color: Theme.menuSurface
            border.width: 1
            border.color: Theme.outlineVariant
            Txt {
                id: failureText
                anchors.left: parent.left
                anchors.leftMargin: 8
                y: 5
                width: parent.width - 16
                role: "bodySmall"
                wrapMode: Text.Wrap
                text: toggle.failure
            }
        }
    }
}
