// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// A thin scrollbar along the right edge of `flick`, a sibling Flickable,
// ListView or GridView in the same parent. A view in a Column or a Layout,
// which would place the rail as one of its rows, takes it inside instead:
// `ScrollRail { flick: list; parent: list }`. It shows while the view moves or
// the pointer is over its edge, and can be dragged, or clicked to jump there;
// the wheel still scrolls the view underneath.
Item {
    id: rail
    required property Flickable flick
    // Kept off the window's edge, where Windows' resize border takes the mouse.
    property real inset: 6
    // Where the view is, such as the date of the photos at the top: shown
    // beside the thumb while it's held or hovered (#442).
    property string label: ""
    // Smooth wheel scrolling is attached by default so every rail-backed view
    // glides consistently. Views that declare their own WheelScroll set false.
    property bool wheel: true

    readonly property real ratio: flick ? Math.min(1, flick.visibleArea.heightRatio) : 1
    readonly property bool hot: area.containsMouse || area.pressed
    readonly property bool shown: hot || (flick && flick.moving) || lingering
    // On the view itself rather than beside it.
    readonly property bool onView: flick !== null && parent === flick
    // Shown for a moment after the view last moved, however it was moved.
    property bool lingering: false
    property real lastMove: 0

    z: 2
    // On the view's right edge, or its left one in a right-to-left language.
    readonly property bool rtl: LayoutMirroring.enabled
    x: flick ? (onView ? 0 : flick.x) + (rtl ? inset : flick.width - width - inset) : 0
    y: flick && !onView ? flick.y : 0
    width: 12
    height: flick ? flick.height : 0
    visible: flick !== null && flick.visible && ratio < 0.999

    WheelScroll {
        id: wheelScroller
        flick: rail.flick
        enabled: rail.wheel
    }

    // Started when the view starts moving and checked when it fires, rather
    // than restarted on every frame of the motion.
    Timer {
        id: linger
        readonly property int hold: 900
        interval: hold
        onTriggered: {
            const left = hold - (Date.now() - rail.lastMove)
            if (left > 16) {
                interval = left
                restart()
            } else {
                rail.lingering = false
            }
        }
    }

    Connections {
        target: rail.flick
        function onContentYChanged() {
            rail.lastMove = Date.now()
            if (!rail.lingering) {
                rail.lingering = true
                linger.interval = linger.hold
                linger.restart()
            }
        }
    }

    Rectangle {
        id: thumb
        width: rail.hot ? 8 : 5
        radius: width / 2
        x: rail.rtl ? 2 : rail.width - width - 2
        height: Math.max(32, rail.height * rail.ratio)
        y: {
            const free = 1 - rail.ratio
            const at = free > 0 ? rail.flick.visibleArea.yPosition / free : 0
            return (rail.height - height) * Math.max(0, Math.min(1, at))
        }
        color: Theme.surfaceContentVariant
        opacity: rail.shown ? (rail.hot ? 0.7 : 0.45) : 0

        Behavior on opacity {
            enabled: !Theme.reduceMotion
            NumberAnimation { duration: 180 }
        }
        Behavior on width {
            enabled: !Theme.reduceMotion
            NumberAnimation { duration: 120 }
        }
    }

    Rectangle {
        id: bubble
        visible: rail.label.length > 0
        anchors.right: thumb.left
        anchors.rightMargin: 10
        y: Math.max(0, Math.min(rail.height - height, thumb.y + thumb.height / 2 - height / 2))
        width: bubbleText.implicitWidth + 24
        height: 32
        radius: Theme.pill(height)
        color: Theme.primaryContainer
        opacity: rail.hot ? 1 : 0
        Behavior on opacity {
            enabled: !Theme.reduceMotion
            NumberAnimation { duration: 140 }
        }
        Txt {
            id: bubbleText
            anchors.centerIn: parent
            text: rail.label
            role: "label"
            color: Theme.primaryContainerContent
        }
    }

    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.ArrowCursor
        // Where on the thumb it was taken hold of.
        property real grip: 0

        function scrollTo(py) {
            wheelScroller.stop()
            const track = rail.height - thumb.height
            const at = track > 0 ? Math.max(0, Math.min(1, (py - grip) / track)) : 0
            const f = rail.flick
            f.cancelFlick()
            const minY = f.originY - f.topMargin
            const maxY = Math.max(minY, f.originY + f.contentHeight + f.bottomMargin - f.height)
            f.contentY = minY + at * (maxY - minY)
        }

        onPressed: (mouse) => {
            const onThumb = mouse.y >= thumb.y && mouse.y <= thumb.y + thumb.height
            grip = onThumb ? mouse.y - thumb.y : thumb.height / 2
            if (!onThumb)
                scrollTo(mouse.y)
        }
        onPositionChanged: (mouse) => {
            if (pressed)
                scrollTo(mouse.y)
        }
    }
}
