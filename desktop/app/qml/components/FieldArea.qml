// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Several lines of text to type in, as Field is for one. Tab moves on
// instead of typing a tab, so the keyboard can always leave.
TextEdit {
    id: field
    property string hint

    activeFocusOnTab: true
    selectByMouse: true
    textFormat: TextEdit.PlainText
    wrapMode: TextEdit.Wrap
    color: Theme.surfaceContent
    selectionColor: Theme.primaryContainer
    selectedTextColor: Theme.primaryContainerContent
    font.family: Theme.fontUi
    font.variableAxes: Theme.fieldAxes
    font.pixelSize: Theme.textPx(14)
    renderType: Theme.textRenderType
    // In a right-to-left language at the right, where the hint is (Qt mirrors "left").
    // Left to itself it follows the text, and while there's none the keyboard's language.
    horizontalAlignment: LayoutMirroring.enabled ? TextEdit.AlignLeft : undefined
    Accessible.name: hint

    Keys.onTabPressed: nextItemInFocusChain(true).forceActiveFocus(Qt.TabFocusReason)
    Keys.onBacktabPressed: nextItemInFocusChain(false).forceActiveFocus(Qt.BacktabFocusReason)

    Txt {
        width: parent.width
        visible: field.hint.length > 0 && Theme.hintShown(field)
        muted: true
        text: field.hint
    }
}
