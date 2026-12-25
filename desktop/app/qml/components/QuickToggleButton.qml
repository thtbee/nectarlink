// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A small square toggle in Home's Phone controls: an icon with a short name
// under it, lit while on. The phone's own settings (Do Not Disturb, Torch,
// Wi-Fi, Bluetooth, Location, Instant Hotspot) pass their `feature`; one the
// phone doesn't allow shows a lock and asks for `lockedClicked`. This PC's
// toggles (Phone as speaker, Play on phone, Phone sound on this PC, Phone as
// microphone) have no feature and pass `reason` while they can't be used:
// dimmed, no lock, the reason on hover and for screen readers.
//
// Like the switch, it lights up the moment it's pressed and holds that
// while the phone answers, ignoring an older state that arrives in between,
// so it never flickers; `reject(reason)` or no answer within
// `confirmTimeout` fades it back. `clicked(wasActive)` says what it showed
// before the press: by then `shownActive` already shows the change, so act
// on `wasActive`, never on `shownActive`. A press that only asks first
// (Wi-Fi off) sets `optimistic: false`.
FocusScope {
    id: qbtn
    property string iconPath
    property string shortTitle
    property string label
    property bool active: false
    property var feature: ({ state: "available" })
    // Why it can't be used now ("Play a video on this PC first"), or empty.
    property string reason: ""
    // What it's doing ("Watching on Pixel"), on hover and for screen readers.
    property string detail: ""
    // Lights up on press, before `active` follows.
    property bool optimistic: true
    // How long a press waits for `active` to follow, in ms.
    property int confirmTimeout: 4000
    // Why the last change didn't happen, or "".
    property string failure: ""
    readonly property bool locked: feature.state !== "available"
    readonly property bool available: !locked && reason.length === 0
    readonly property string tip: failure.length > 0 ? failure : reason.length > 0 ? reason : detail
    readonly property alias hovered: qhover.hovered
    // What it shows: the change it's waiting on, or `active`.
    readonly property bool shownActive: _holding ? _held : active
    readonly property bool pending: _holding && active !== _held
    signal clicked(bool wasActive)
    signal lockedClicked

    function press() {
        if (available) {
            const was = shownActive
            if (optimistic) {
                failure = ""
                _held = !was
                _holding = true
                // A phone's status sent before it took the change can still
                // arrive for a moment after it answered: hold through it.
                floorTimer.restart()
                holdTimer.restart()
            }
            clicked(was)
        } else if (locked) {
            lockedClicked()
        }
    }

    // The change didn't happen: fades back to `active`, and says `reason`
    // (if any) in the tip and to screen readers.
    function reject(reason) {
        _holding = false
        floorTimer.stop()
        holdTimer.stop()
        failure = reason || ""
        if (failure.length > 0) {
            failureTimer.restart()
            if (typeof qbtn.Accessible.announce === "function")
                qbtn.Accessible.announce(failure)
        }
    }

    property bool _holding: false
    property bool _held: false
    onActiveChanged: if (_holding && active === _held && !floorTimer.running) _holding = false
    Timer {
        id: floorTimer
        interval: 1200
        onTriggered: if (qbtn._holding && qbtn.active === qbtn._held) qbtn._holding = false
    }
    Timer {
        id: holdTimer
        interval: Math.max(1, qbtn.confirmTimeout)
        onTriggered: {
            if (!qbtn._holding)
                return
            if (qbtn.active === qbtn._held)
                qbtn._holding = false
            else
                qbtn.reject(qsTr("Couldn't change this. Try again."))
        }
    }
    Timer {
        id: failureTimer
        interval: 4000
    }

    // A name on two lines makes the toggle taller; the strip gives every
    // toggle the tallest one's height, so the row stays even.
    implicitHeight: Math.max(52, toggleBody.implicitHeight + 14)
    height: implicitHeight
    // Out of the Tab order once it can't be used, but only after focus has
    // left it: Qt won't take the focused item out (and keeps it in for good).
    activeFocusOnTab: available || activeFocus

    Accessible.role: Accessible.CheckBox
    Accessible.name: label
    Accessible.description: tip
    Accessible.checked: shownActive
    Accessible.checkable: true
    Accessible.onPressAction: if (qbtn.enabled) qbtn.press()
    Accessible.onToggleAction: if (qbtn.enabled) qbtn.press()
    Keys.onPressed: (event) => {
        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
            event.accepted = true
            if (!event.isAutoRepeat)
                qbtn.press()
        }
    }

    // The tip on hover, drawn here: the app doesn't ship Qt Quick Controls'
    // styles, so their ToolTip would leave the whole card unloaded.
    Timer {
        id: tipDelay
        interval: 450
        running: qhover.hovered && qbtn.tip.length > 0
    }
    Rectangle {
        id: tipBubble
        objectName: "toggleTip"
        // Centered over the toggle, moved over where that would run past the window's edge.
        property real shift: 0
        function place() {
            const host = qbtn.Window.contentItem
            const middle = Math.round((qbtn.width - width) / 2)
            const at = host ? qbtn.mapToItem(host, middle, 0).x : 0
            shift = host ? Math.round(Math.max(8, Math.min(host.width - width - 8, at)) - at) : 0
        }
        onVisibleChanged: if (visible) place()
        onWidthChanged: if (visible) place()
        visible: (qhover.hovered && qbtn.tip.length > 0 && !tipDelay.running)
                 || (qbtn.failure.length > 0 && failureTimer.running)
        z: 20
        width: Math.min(tipText.implicitWidth + 16, 260)
        height: tipText.implicitHeight + 10
        x: Math.round((qbtn.width - width) / 2) + shift
        y: -height - 6
        radius: Theme.radiusSm
        color: Theme.menuSurface
        border.width: 1
        border.color: Theme.outlineVariant
        Txt {
            id: tipText
            anchors.left: parent.left
            anchors.leftMargin: 8
            y: 5
            width: parent.width - 16
            role: "bodySmall"
            wrapMode: Text.Wrap
            text: qbtn.tip
        }
    }

    readonly property color fillColor: {
        if (shownActive && available)
            return Theme.graphite ? Theme.surfaceContent : Theme.primary
        if (shownActive && !available)
            return Theme.graphite ? Theme.surfaceContainerHigh : Theme.secondaryContainer
        return Theme.graphite ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0)
            : (Theme.glass ? Theme.tileColor : Theme.surfaceContainerHigh)
    }
    readonly property color contentColor: {
        if (shownActive && available)
            return Theme.graphite ? Theme.surface : Theme.primaryContent
        if (shownActive && !available)
            return Theme.graphite ? Theme.surfaceContent : Theme.secondaryContainerContent
        return available ? Theme.surfaceContent : Theme.surfaceContentVariant
    }
    // The colors fade between states (the reduced-motion fade too), in step.
    property color _fill: fillColor
    Behavior on _fill { ColorAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
    property color _content: contentColor
    Behavior on _content { ColorAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
    readonly property color _borderColor: Theme.focusVisible(qbtn) ? Theme.primary : (Theme.glass ? Theme.cardBorder : Theme.outlineVariant)
    property color _border: _borderColor
    Behavior on _border { ColorAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }

    // A slow answer (the phone's) shows it's on its way.
    Timer {
        id: pendingDelay
        interval: 400
        running: qbtn.pending
    }
    property real _pulse: 0
    SequentialAnimation on _pulse {
        running: qbtn.pending && !pendingDelay.running && !Theme.reduceMotion && qbtn.visible
        loops: Animation.Infinite
        NumberAnimation { from: 0; to: 1; duration: 600; easing.type: Easing.InOutSine }
        NumberAnimation { from: 1; to: 0; duration: 600; easing.type: Easing.InOutSine }
        onRunningChanged: if (!running) qbtn._pulse = 0
    }

    Rectangle {
        anchors.fill: parent
        radius: Theme.radiusMd
        color: qbtn._fill
        border.width: Theme.focusVisible(qbtn) ? 2 : (Theme.graphite || Theme.glass || (qbtn.shownActive && !qbtn.available) ? 1 : 0)
        border.color: qbtn._border
        opacity: qbtn.available || qbtn.shownActive ? 1 : 0.55
        // The same press as the app's other controls.
        scale: qtap.pressed && qbtn.available ? Theme.pressScale : 1
        Behavior on scale { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }

        // Hover and press, as a wash of the content color.
        Rectangle {
            objectName: "toggleWash"
            anchors.fill: parent
            radius: parent.radius
            color: qbtn._content
            opacity: !(qbtn.available || qbtn.locked) ? 0 : qtap.pressed ? 0.10 : qhover.hovered ? 0.06 : 0
            Behavior on opacity { NumberAnimation { duration: Theme.fadeFast; easing.type: Easing.OutCubic } }
        }

        Column {
            id: toggleBody
            anchors.centerIn: parent
            width: parent.width - 4
            spacing: 3
            opacity: 1 - 0.35 * qbtn._pulse
            Icon {
                anchors.horizontalCenter: parent.horizontalCenter
                size: Theme.iconMd
                name: qbtn.iconPath
                filled: qbtn.shownActive
                color: qbtn._content
            }
            Txt {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                role: "caption"
                size: 11
                font.letterSpacing: Theme.graphite || Theme.cjk || Theme.arabic ? 0 : spec.tracking * size
                color: qbtn._content
                text: qbtn.shortTitle
                // "Phone sound" fits on two lines rather than ending in "…".
                wrapMode: Text.Wrap
                maximumLineCount: 2
                elide: Text.ElideRight
            }
        }

        Icon {
            visible: qbtn.locked
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: 4
            size: 12
            name: Icons.lock
            color: qbtn._content
            opacity: 0.7
        }
    }

    HoverHandler { id: qhover; cursorShape: qbtn.available || qbtn.locked ? Qt.PointingHandCursor : Qt.ArrowCursor }
    TapHandler { id: qtap; gesturePolicy: TapHandler.ReleaseWithinBounds; onTapped: qbtn.press() }
}
