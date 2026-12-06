// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window
import app.nectarlink

// Text in one of the design's type roles: displayLarge, displaySmall,
// headline, title, body, bodySmall, label, caption, code.
Text {
    id: txt
    property string role: "body"
    // Secondary text uses the variant color.
    property bool muted: false

    readonly property var spec: Theme.typography[role] || Theme.typography.body
    readonly property bool isDisplay: role === "displayLarge" || role === "displaySmall" || role === "headline"
    // Graphite labels are mono, uppercase and tracked (docs/design/README.md).
    readonly property bool graphiteLabel: Theme.graphite && (role === "label" || role === "caption")

    // Design size in pixels; set this (not font.pixelSize) to resize, so the
    // role's tracking and line height scale with it, and Text size with them.
    property real size: Math.round(graphiteLabel ? Theme.labelStyle.size : spec.size)
    // Set this (not font.weight) to change the weight: Figtree is a variable
    // font, and its weight axis is set to match, so in-between weights such
    // as 650 render exactly instead of snapping to a named style.
    // Fluent follows Windows' type ramp: semibold titles, regular text.
    property int weight: graphiteLabel ? Theme.labelStyle.weight
        : (isDisplay && Theme.graphite && !Theme.fontPicked ? 400
            : (Theme.fluent ? (spec.weight >= 600 ? 600 : 400) : spec.weight))

    readonly property string family: role === "code" ? Theme.fontMono
        : (graphiteLabel ? Theme.fontLabel : (isDisplay ? Theme.fontDisplay : Theme.fontUi))

    // A window with a fixed layout (the Island, the media flyout, mirroring)
    // keeps its text at the design size, and may draw it its own way (the
    // Island, scaled, draws curves). Others follow Text size and the Text
    // setting (#733, #785).
    readonly property var hostWindow: Window.window
    readonly property bool fixedSize: !!hostWindow && ("fixedText" in hostWindow) && hostWindow.fixedText === true
    readonly property real scaledSize: size * (fixedSize ? 1 : Theme.textScale)
    readonly property int drawnSize: Math.max(1, Math.round(scaledSize))

    color: muted ? Theme.surfaceContentVariant : Theme.surfaceContent
    renderType: !!hostWindow && ("textRenderType" in hostWindow) ? hostWindow.textRenderType : Theme.textRenderType
    font.family: family
    font.pixelSize: drawnSize
    font.weight: weight
    // Explicitly upright: see Theme.fontAxes.
    font.italic: false
    font.variableAxes: Theme.fontAxes(family, weight)
    // No tracking for Chinese, Japanese or Korean: the headings' negative
    // tracking crowds their characters, and labels' positive tracking spreads
    // them apart. Arabic also relies on connected letterforms.
    font.letterSpacing: Theme.fluent || Theme.cjk || Qt.application.layoutDirection === Qt.RightToLeft ? 0
        : (graphiteLabel ? Theme.labelStyle.tracking : spec.tracking) * scaledSize
    font.capitalization: graphiteLabel ? Font.AllUppercase : Font.MixedCase
    // Token line heights are CSS-style (a multiple of the font size), not
    // a multiple of the font's own line spacing.
    lineHeight: Math.round(drawnSize * spec.lineHeight)
    lineHeightMode: Text.FixedHeight
    verticalAlignment: Text.AlignVCenter
    textFormat: Text.PlainText
    elide: Text.ElideRight
}
