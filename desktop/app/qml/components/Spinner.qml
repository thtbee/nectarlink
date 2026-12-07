// SPDX-License-Identifier: GPL-3.0-or-later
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

    Shape {
        objectName: "spinnerRing"
        anchors.fill: parent
        preferredRendererType: Shape.CurveRenderer
        // A plain animation, not an Animator (#1182). The app draws on the
        // GUI thread (QSG_RENDER_LOOP=basic), where an Animator gains nothing
        // and moves only the scene graph node, never `rotation`: the item is
        // never marked dirty, and the ring was seen standing still where
        // nothing else on screen changed (the Doctor's Test the connection).
        // Setting `rotation` marks it dirty, which asks for the next frame
        // on every step.
        RotationAnimation on rotation {
            running: spinner.visible && spinner.windowShown && !Theme.reduceMotion
            from: 0; to: 360; duration: 900
            loops: Animation.Infinite
        }
        SequentialAnimation on opacity {
            running: spinner.visible && spinner.windowShown && Theme.reduceMotion
            loops: Animation.Infinite
            NumberAnimation { to: 0.35; duration: 600 }
            NumberAnimation { to: 1; duration: 600 }
        }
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
