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
    color: Theme.surfaceContent
    selectionColor: Theme.primaryContainer
    selectedTextColor: Theme.primaryContainerContent
    font.family: Theme.fontUi
    font.variableAxes: Theme.fieldAxes
    font.pixelSize: Theme.textPx(14)
    renderType: Theme.textRenderType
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
