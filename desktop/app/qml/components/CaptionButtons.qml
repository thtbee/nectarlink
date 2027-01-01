// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Shapes
import app.nectarlink

// Minimize, maximize/restore and close, drawn like Windows 11's own on Windows
// (Segoe Fluent Icons, or Segoe MDL2 Assets on Windows 10) and with crisp vector strokes on Linux where that font
// isn't installed: a whole number of device pixels wide, on the pixel grid at
// any display scale. The maximize button is registered with the window so
// Windows shows Snap Layouts when hovering it.
Row {
    id: buttons
    required property NativeWindow window
    readonly property bool maximized: window.visibility === Window.Maximized

    // With the system's own title bar, its buttons are there (#1847).
    visible: Qt.platform.os !== "osx" && !window.systemTitleBar
    width: visible ? implicitWidth : 0

    // As tall as the top bar, like Windows 11's tall title bars, so the glyphs
    // line up with the page title and the logo.
    height: Theme.topBarHeight
    z: 1000

    CaptionButton {
        id: minimize
        glyph: "\ue921"
        kind: "minimize"
        label: qsTr("Minimize")
        onActivated: buttons.window.showMinimized()
        Component.onCompleted: buttons.window.addCaptionHole(minimize)
    }
    CaptionButton {
        id: maximize
        glyph: buttons.maximized ? "\ue923" : "\ue922"
        kind: buttons.maximized ? "restore" : "maximize"
        label: buttons.maximized ? qsTr("Restore") : qsTr("Maximize")
        // Mouse input for this button goes through Windows (Snap Layouts) on Windows.
        nativeInput: Qt.platform.os === "windows"
        nativeHovered: buttons.window.maximizeHovered
        nativePressed: buttons.window.maximizePressed
        onActivated: buttons.window.toggleMaximized()
        Component.onCompleted: buttons.window.maximizeButton = maximize
    }
    CaptionButton {
        id: close
        glyph: "\ue8bb"
        kind: "close"
        label: qsTr("Close")
        danger: true
        onActivated: buttons.window.close()
        Component.onCompleted: buttons.window.addCaptionHole(close)
    }

    // A caption glyph's path on its 10-unit grid, for a stroke `strokePx`
    // device pixels wide at `dpr`: lines run through pixel centres (odd
    // widths) or along pixel edges (even), so no row comes out half-covered,
    // and the minimize bar's flat ends sit on pixel edges.
    function glyphPath(kind, dpr, strokePx) {
        const centre = c => (Math.round(c * dpr) + (strokePx % 2 === 1 ? 0.5 : 0)) / dpr
        const edge = c => Math.round(c * dpr) / dpr
        const at = (x, y) => centre(x) + " " + centre(y)
        switch (kind) {
        case "minimize":
            return "M " + edge(1) + " " + centre(5) + " L " + edge(9) + " " + centre(5)
        case "maximize":
            return "M " + at(1, 1) + " L " + at(9, 1) + " L " + at(9, 9) + " L " + at(1, 9) + " Z"
        case "restore":
            return "M " + at(1, 3) + " L " + at(7, 3) + " L " + at(7, 9) + " L " + at(1, 9) + " Z"
                + " M " + at(3, 3) + " L " + at(3, 1) + " L " + at(9, 1) + " L " + at(9, 7) + " L " + at(7, 7)
        default:
            return "M " + at(1, 1) + " L " + at(9, 9) + " M " + at(9, 1) + " L " + at(1, 9)
        }
    }

    component CaptionButton: Item {
        id: button
        property string glyph
        // "minimize", "maximize", "restore" or "close": the Linux glyph.
        property string kind
        property string label
        property bool danger: false
        property bool nativeInput: false
        property bool nativeHovered: false
        property bool nativePressed: false
        readonly property bool hovered: nativeInput ? nativeHovered : hover.hovered
        readonly property bool pressed: nativeInput ? nativePressed : tap.pressed
        signal activated

        readonly property real dpr: Screen.devicePixelRatio
        // A whole number of device pixels, so each button and its glyph
        // start on the pixel grid.
        width: Math.round(46 * dpr) / dpr
        height: buttons.height
        activeFocusOnTab: true

        Accessible.role: Accessible.Button
        Accessible.name: label
        Accessible.onPressAction: button.activated()
        Keys.onPressed: (event) => {
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                button.activated()
                event.accepted = true
            }
        }

        // Windows' close button turns red on hover in every theme.
        readonly property color dangerColor: "#C42B1C"
        Rectangle {
            anchors.fill: parent
            color: button.danger && (button.hovered || button.pressed)
                   ? (button.pressed ? Qt.lighter(button.dangerColor, 1.15) : button.dangerColor)
                   : Theme.surfaceContent
            opacity: button.danger && (button.hovered || button.pressed) ? 1
                     : (button.pressed ? 0.12 : (button.hovered ? 0.07 : 0))
            Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
        }
        Text {
            anchors.centerIn: parent
            visible: Qt.platform.os === "windows"
            text: button.glyph
            font.family: Theme.captionIconFont
            font.pixelSize: 10
            color: button.danger && (button.hovered || button.pressed) ? "#FFFFFF" : Theme.surfaceContent
            opacity: buttons.window.active || button.hovered ? 1 : 0.45
        }
        Shape {
            id: glyphShape
            visible: Qt.platform.os !== "windows"
            // One device pixel per 100% of scale, never less than one.
            readonly property int strokePx: Math.max(1, Math.round(button.dpr))
            width: Math.round(10 * button.dpr) / button.dpr
            height: width
            x: Math.round((button.width - width) / 2 * button.dpr) / button.dpr
            y: Math.round((button.height - height) / 2 * button.dpr) / button.dpr
            opacity: buttons.window.active || button.hovered ? 1 : 0.45
            preferredRendererType: Shape.CurveRenderer
            ShapePath {
                strokeColor: button.danger && (button.hovered || button.pressed) ? "#FFFFFF" : Theme.surfaceContent
                strokeWidth: glyphShape.strokePx / button.dpr
                fillColor: "transparent"
                // Square corners on the window squares, flat ends on the bar,
                // round ends where the close lines cross.
                capStyle: button.kind === "close" ? ShapePath.RoundCap : ShapePath.FlatCap
                joinStyle: button.kind === "close" ? ShapePath.RoundJoin : ShapePath.MiterJoin
                PathSvg { path: buttons.glyphPath(button.kind, button.dpr, glyphShape.strokePx) }
            }
        }
        Rectangle {
            anchors.fill: parent
            anchors.margins: 2
            color: "transparent"
            border.width: 2
            border.color: Theme.primary
            visible: Theme.focusVisible(button)
        }
        HoverHandler { id: hover; enabled: !button.nativeInput }
        TapHandler { id: tap; enabled: !button.nativeInput; onTapped: button.activated() }
    }
}
