// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Window
import app.nectarlink

// Edits a clip's text from the Shelf.
Sheet {
    id: editSheet
    required property Window shelfWin

    property alias editText: editText
    Column {
        width: parent.width
        spacing: 12
        Txt { text: qsTranslate("ShelfWindow", "Edit clip"); role: "headline" }
        Rectangle {
            width: parent.width
            height: 110
            radius: Theme.radiusSm
            color: Theme.surfaceContainerHigh
            border.width: editText.activeFocus ? 2 : 1
            border.color: editText.activeFocus ? Theme.primary : Theme.outlineVariant
            Flickable {
                id: editFlick
                width: parent.width - 16
                height: parent.height - 16
                anchors.centerIn: parent
                contentHeight: editText.implicitHeight
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                TextEdit {
                    id: editText
                    width: parent.width
                    focus: true
                    activeFocusOnTab: true
                    textFormat: TextEdit.PlainText
                    wrapMode: TextEdit.Wrap
                    selectByMouse: true
                    font.family: Theme.fontUi
                    font.pixelSize: Theme.textPx(14)
                    color: Theme.surfaceContent
                    selectionColor: Theme.primaryContainer
                    selectedTextColor: Theme.primaryContainerContent
                    Accessible.name: qsTranslate("ShelfWindow", "Clip text")
                    onCursorRectangleChanged: {
                        const cursorBottom = cursorRectangle.y + cursorRectangle.height
                        if (cursorBottom > editFlick.contentY + editFlick.height)
                            editFlick.contentY = cursorBottom - editFlick.height
                        else if (cursorRectangle.y < editFlick.contentY)
                            editFlick.contentY = cursorRectangle.y
                    }
                }
            }
        }
        Row {
            anchors.right: parent.right
            spacing: 6
            Button { text: qsTranslate("HomePage", "Cancel"); variant: "text"; onClicked: editSheet.close() }
            Button {
                text: qsTranslate("HomePage", "Save")
                enabled: editText.text.trim().length > 0
                onClicked: {
                    ClipboardOverlays.editClipboardHistoryText(shelfWin.selectedClip.id, editText.text)
                    editSheet.close()
                }
            }
        }
    }
}
