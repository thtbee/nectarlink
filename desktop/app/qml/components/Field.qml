// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// One line of text to type in: the app's font, colors and text setting, a
// place in the Tab order (a plain TextInput has none), and a grey hint while
// it's empty. The box around it belongs to whoever uses it, and shows the
// focus. FieldArea is the same for several lines.
TextInput {
    id: field
    property string hint

    activeFocusOnTab: true
    selectByMouse: true
    clip: true
    // As tall as its line, it would cut off what reaches below that. A box that fills
    // another one has the room.
    readonly property real below: anchors.fill ? 0 : Theme.belowLine(font.pixelSize, text)
    topPadding: below
    bottomPadding: below
    color: Theme.surfaceContent
    selectionColor: Theme.primaryContainer
    selectedTextColor: Theme.primaryContainerContent
    font.family: Theme.fontUi
    font.variableAxes: Theme.fieldAxes
    font.pixelSize: Theme.textPx(14)
    renderType: Theme.textRenderType
    // In a right-to-left language at the right, where the hint is (Qt mirrors "left").
    // Left to itself it follows the text, and while there's none the keyboard's language.
    horizontalAlignment: LayoutMirroring.enabled ? TextInput.AlignLeft : undefined
    Accessible.name: hint

    Txt {
        anchors.verticalCenter: parent.verticalCenter
        width: parent.width
        horizontalAlignment: field.horizontalAlignment === TextInput.AlignHCenter ? Text.AlignHCenter : Text.AlignLeft
        visible: field.hint.length > 0 && Theme.hintShown(field)
        muted: true
        text: field.hint
    }
}
