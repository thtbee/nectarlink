// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// An icon in Settings: one of Settings' stroke icons (a StrokeIcons path) or
// a glyph from Icons. Settings keeps its stroke icons, apart from the ones
// that match the rest of the app (Photos, Deck, Refresh, Scan, Guide,
// Shortcuts and rules) and the Appearance section's light set. A glyph is
// one character (two past U+FFFF); a stroke path is always longer.
Item {
    id: icon
    // A StrokeIcons path or an Icons glyph.
    property string source
    property color color: Theme.surfaceContent
    // A solid stroke icon (a brand mark); glyphs in Settings are never filled.
    property bool filled: false
    property real stroke: 1.8
    // Glyphs only: the size on the ramp, the weight, and the optical size
    // (0 follows the ramp rule).
    property real glyphSize: Math.min(width, height)
    property real weight: Theme.iconWeight
    property real opticalSize: 0
    readonly property bool isGlyph: source.length > 0 && source.length <= 2

    implicitWidth: 20
    implicitHeight: 20

    Loader {
        anchors.fill: parent
        active: icon.source.length > 0
        sourceComponent: icon.isGlyph ? glyphIcon : strokeIcon
    }
    Component {
        id: glyphIcon
        Icon {
            name: icon.source
            size: icon.glyphSize
            color: icon.color
            weight: icon.weight
            opticalSize: icon.opticalSize > 0 ? icon.opticalSize : Theme.iconOpticalSize(pixelSize)
        }
    }
    Component {
        id: strokeIcon
        StrokeIcon {
            path: icon.source
            color: icon.color
            filled: icon.filled
            stroke: icon.stroke
        }
    }
}
