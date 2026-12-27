// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Window
import app.nectarlink

// Edits a clip's text from the Shelf.
Sheet {
    id: editSheet
    required property Window shelfWin

    property alias editText: editText
    // The box is the same one for every clip: it starts at the text's top.
    onOpenedChanged: {
        if (opened) {
            editText.cursorPosition = 0
            editFlick.cancelFlick()
            editFlick.contentY = 0
        }
    }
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
                objectName: "shelfEditFlick"
                width: parent.width - 16
                height: parent.height - 16
                anchors.centerIn: parent
                contentHeight: editText.implicitHeight
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                FieldArea {
                    id: editText
                    width: parent.width
                    focus: true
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
