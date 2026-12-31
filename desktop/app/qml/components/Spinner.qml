// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Shapes
import app.nectarlink

// An indeterminate progress ring. Pulses instead of spinning when the
// user asked for reduced motion.
Item {
    id: spinner
    property color color: Theme.primary
    readonly property bool windowShown: Window.window !== null
        && Window.window.visible
        && Window.window.visibility !== Window.Hidden
        && Window.window.visibility !== Window.Minimized
    implicitWidth: 20
    implicitHeight: 20
    layer.enabled: Theme.shapeLayers
    layer.smooth: true

    Shape {
        objectName: "spinnerRing"
        anchors.fill: parent
        preferredRendererType: Shape.CurveRenderer
        // Bound to a clock, not an Animator (#1182). The app draws on the
        // GUI thread (QSG_RENDER_LOOP=basic), where an Animator gains nothing
        // and moves only the scene graph node, never `rotation`: the item is
        // never marked dirty, and the ring was seen standing still where
        // nothing else on screen changed (the Doctor's Test the connection).
        // Setting `rotation` marks it dirty, which asks for the next frame.
        LoopClock {
            id: turn
            running: spinner.visible && spinner.windowShown
            period: Theme.reduceMotion ? 1200 : 900
            frameMs: Theme.reduceMotion ? 33 : 16
        }
        rotation: Theme.reduceMotion ? 0 : 360 * turn.phase
        opacity: Theme.reduceMotion ? 1 - 0.65 * turn.wave : 1
        ShapePath {
            strokeColor: spinner.color
            strokeWidth: Math.max(2, spinner.width / 10)
            fillColor: "transparent"
            capStyle: ShapePath.RoundCap
            PathAngleArc {
                centerX: spinner.width / 2; centerY: spinner.height / 2
                radiusX: spinner.width / 2 - 2; radiusY: spinner.height / 2 - 2
                startAngle: 0; sweepAngle: 270
            }
        }
    }
}
