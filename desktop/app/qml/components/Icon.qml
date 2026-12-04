// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import app.nectarlink

// An icon from Icons: a Material Symbols Rounded glyph, drawn as text so the
// system's font rasteriser draws it at its exact device-pixel size and Qt
// puts it on whole device pixels, sharp at any display scale. Sizes snap to
// the ramp in tokens.json; selected and "on" states fill the glyph instead
// of growing it.
Item {
    id: icon
    // A glyph from Icons (Icons.home); empty draws nothing.
    property string name
    // Logical px. Snaps to the nearest step of the ramp (Theme.iconRamp).
    property real size: Theme.iconMd
    readonly property int pixelSize: Theme.iconSize(size)
    // The filled glyph: selected destinations, toggles that are on, transport.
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
    property int opticalX: 0

    implicitWidth: pixelSize
    implicitHeight: pixelSize

    Text {
        id: glyph
        // The glyph's box is pixelSize wide and its ink sits on the baseline,
        // pixelSize tall: centre the box, baseline on the box's bottom edge.
        x: Math.round((icon.width - icon.pixelSize) / 2) + icon.opticalX
        width: icon.pixelSize
        anchors.baseline: icon.top
        anchors.baselineOffset: Math.round((icon.height + icon.pixelSize) / 2)
        horizontalAlignment: Text.AlignHCenter
        text: icon.name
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
}
