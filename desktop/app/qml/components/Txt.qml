// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// Text in one of the design's type roles: displayLarge, displaySmall,
// headline, title, body, bodySmall, label, caption, code. In Graphite a
// "label" of up to three words (a section's name, a button, a chip) is set in
// mono capitals; everything longer, and every caption, in sentence case.
Text {
    id: txt
    property string role: "body"
    // Secondary text uses the variant color.
    property bool muted: false

    readonly property var spec: Theme.typography[role] || Theme.typography.body
    readonly property bool isDisplay: role === "displayLarge" || role === "displaySmall" || role === "headline"
    // Graphite's annotations are mono, uppercase and tracked (docs/design/README.md).
    // Short labels only, and never a name someone chose (`verbatim`).
    property bool verbatim: false
    readonly property bool overline: Theme.monoLabels && role === "label" && !verbatim
        && text.length > 0 && text.trim().split(/\s+/).length <= 3

    // Design size in pixels; set this (not font.pixelSize) to resize, so the
    // role's tracking and line height scale with it, and Text size with them.
    // Graphite's labels and captions outside the capitals are a plain 12.
    property real size: overline ? Math.round(Theme.labelStyle.size)
        : (Theme.graphite && (role === "label" || role === "caption") ? 12 : Math.round(spec.size))
    // Set this (not font.weight) to change the weight: Figtree is a variable
    // font, and its weight axis is set to match, so in-between weights such
    // as 650 render exactly instead of snapping to a named style.
    // Fluent follows Windows' type ramp: semibold titles, regular text.
    property int weight: overline ? Theme.labelStyle.weight
        : (isDisplay && Theme.graphiteType && !Theme.fontPicked ? 400
            : (Theme.fluent ? (spec.weight >= 600 ? 600 : 400) : spec.weight))

    readonly property string family: role === "code" ? Theme.fontMono
        : (overline ? Theme.fontLabel : (isDisplay ? Theme.fontDisplay : Theme.fontUi))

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
    // them apart. None for Arabic either, whose letters join.
    font.letterSpacing: Theme.fluent || Theme.cjk || Theme.arabic ? 0
        : (overline ? Theme.labelStyle.tracking : spec.tracking) * scaledSize
    font.capitalization: overline ? Font.AllUppercase : Font.MixedCase
    // Token line heights are CSS-style (a multiple of the font size), not
    // a multiple of the font's own line spacing.
    lineHeight: Math.round(drawnSize * spec.lineHeight)
    lineHeightMode: Text.FixedHeight
    // The height of its lines alone. A font whose letters are taller than its line, as
    // Graphite's serif and mono are, makes the text a pixel or two taller than this. Text with
    // others below it takes this as its height, so they stay where they are in every theme.
    readonly property real linesHeight: lineCount * lineHeight + topPadding + bottomPadding
    verticalAlignment: Text.AlignVCenter
    // Along the reading direction of the app, not of the text itself: a Latin
    // name in an Arabic window stays beside its picture (Qt mirrors "left").
    horizontalAlignment: Text.AlignLeft
    textFormat: Text.PlainText
    elide: Text.ElideRight

    // Read out by screen readers. A label belongs to what it names (a button,
    // a chip, a field), which says it; one with a role of its own (a section's
    // heading) is read too.
    Accessible.role: Accessible.StaticText
    Accessible.name: txt.text
    Accessible.ignored: txt.role === "label" && txt.Accessible.role === Accessible.StaticText
}
