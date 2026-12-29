// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Shapes
import app.nectarlink

// An icon from Icons. A glyph that had a stroke drawing before Material
// Symbols (Icons.strokes) is drawn as that stroke, as it always was: an SVG
// path on a 24×24 grid with round caps and joins, scaled to the icon's size.
// Glyphs added since are Material Symbols Rounded, drawn as text so the
// system's font rasteriser draws them at their exact device-pixel size and
// Qt puts them on whole device pixels, sharp at any display scale. Sizes
// snap to the ramp in tokens.json; selected and "on" states fill a glyph
// instead of growing it (a stroke stays a stroke: its colour and what's
// around it show the state).
Item {
    id: icon
    // A glyph from Icons (Icons.home); empty draws nothing.
    property string name
    // Logical px. Snaps to the nearest step of the ramp (Theme.iconRamp).
    property real size: Theme.iconMd
    readonly property int pixelSize: Theme.iconSize(size)
    // The filled glyph: selected destinations, toggles that are on, transport.
    // A stroke drawing ignores it, as it always showed those states without.
    property bool filled: false
    property color color: Theme.surfaceContent
    // Font axes, from the tokens unless a surface needs its own: `weight`
    // within the bundled font's 200 to 400 (Settings › Appearance draws 300),
    // `grade` -25 (dark) to 0.
    property real weight: Theme.iconWeight
    property real grade: Theme.iconGrade
    // The optical size axis: the ramp rule unless a surface needs its own
    // drawing (Settings › Appearance draws opsz 24 at 20 px).
    property real opticalSize: Theme.iconOpticalSize(pixelSize)
    // Set (once, statically) on icons that rotate or scale, such as a
    // spinning refresh: they're drawn as curves, which stay smooth while
    // they move, and the drawing never switches while they do.
    property bool curveRendered: false
    // Flip in right-to-left layouts: on for glyphs that point one way.
    property bool mirrorRtl: Icons.mirrored[name] === true
    // An optical nudge, px: play sits 1 px right of centre in a round button.
    // Glyphs only: the stroke drawings are centred in their own grid.
    property int opticalX: 0
    // The glyph's stroke drawing; empty draws the glyph.
    property string strokePath: Icons.strokes[name] || ""
    // The stroke's width on the 24×24 grid; it scales with the icon.
    property real stroke: 1.8
    readonly property bool stroked: strokePath.length > 0

    implicitWidth: pixelSize
    implicitHeight: pixelSize
    layer.enabled: Theme.shapeLayers && stroked
    layer.smooth: true

    Text {
        id: glyph
        // The glyph's box is pixelSize wide and its ink sits on the baseline,
        // pixelSize tall: centre the box, baseline on the box's bottom edge.
        x: Math.round((icon.width - icon.pixelSize) / 2) + icon.opticalX
        width: icon.pixelSize
        anchors.baseline: icon.top
        anchors.baselineOffset: Math.round((icon.height + icon.pixelSize) / 2)
        horizontalAlignment: Text.AlignHCenter
        visible: !icon.stroked
        text: icon.stroked ? "" : icon.name
        textFormat: Text.PlainText
        color: icon.color
        font.family: Icons.fontFamily
        font.pixelSize: icon.pixelSize
        font.hintingPreference: Font.PreferVerticalHinting
        font.variableAxes: ({
            "FILL": icon.filled ? 1 : 0,
            "GRAD": icon.grade,
            "opsz": icon.opticalSize,
            "wght": icon.weight
        })
        // Set explicitly: the app only turns native text on for some languages.
        renderType: icon.curveRendered ? Text.CurveRendering : Text.NativeRendering
        transform: Scale {
            xScale: icon.mirrorRtl && icon.LayoutMirroring.enabled ? -1 : 1
            origin.x: icon.pixelSize / 2
        }
        // A private-use character means nothing read aloud.
        Accessible.ignored: true
    }

    // Made only for a stroke drawing; the path is laid out once and the
    // icon's size is a scale on it.
    Loader {
        active: icon.stroked
        sourceComponent: Shape {
            objectName: "strokeShape"
            x: (icon.width - width) / 2
            y: (icon.height - height) / 2
            width: 24
            height: 24
            scale: icon.pixelSize / 24
            preferredRendererType: Shape.CurveRenderer
            // Not asynchronous: the app crashed in Qt 6.12's worker thread for it (#1755), and a page full of
            // icons shows no sooner with it.
            transform: Scale {
                xScale: icon.mirrorRtl && icon.LayoutMirroring.enabled ? -1 : 1
                origin.x: 12
            }
            ShapePath {
                strokeColor: icon.color
                strokeWidth: icon.stroke
                fillColor: "transparent"
                capStyle: ShapePath.RoundCap
                joinStyle: ShapePath.RoundJoin
                PathSvg { path: icon.strokePath }
            }
        }
    }
}
