// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// The Files sheet to rename, or to name a new folder.
Sheet {
    id: nameSheet
    required property ListView fileList

    objectName: "filesNameSheet"
    property string mode: "rename"
    property string path
    property string problem
    cardWidth: 420

    function ask(kind, row) {
        mode = kind
        problem = ""
        path = row ? row.path : ""
        nameField.text = row ? row.name : PhoneFiles.newFolderName()
        open()
        nameField.forceActiveFocus()
        // The name without its extension is picked, ready to type over.
        const dot = row && !row.isDir ? nameField.text.lastIndexOf(".") : -1
        nameField.select(0, dot > 0 ? dot : nameField.text.length)
    }
    function accept() {
        const reason = mode === "rename" ? PhoneFiles.rename(path, nameField.text) : PhoneFiles.newFolder(nameField.text)
        if (reason.length > 0) {
            problem = reason
            return
        }
        close()
        fileList.forceActiveFocus()
    }

    Column {
        width: parent.width
        spacing: 14
        Txt {
            role: "title"
            text: nameSheet.mode === "rename" ? qsTranslate("PhoneFilesPane", "Rename") : qsTranslate("PhoneFilesPane", "New folder")
            Accessible.role: Accessible.Heading
        }
        Rectangle {
            width: parent.width
            height: 40
            radius: Theme.graphite ? Theme.radiusSm : Theme.radiusMd
            color: Theme.graphite ? "transparent" : Theme.surfaceContainerHighest
            border.width: nameField.activeFocus ? 2 : 1
            border.color: nameField.activeFocus ? Theme.primary : Theme.outlineVariant
            Field {
                id: nameField
                objectName: "filesNameField"
                anchors.fill: parent
                anchors.leftMargin: 12
                anchors.rightMargin: 12
                verticalAlignment: TextInput.AlignVCenter
                font.family: Theme.fontUi
                font.variableAxes: Theme.fieldAxes
                font.pixelSize: Theme.textPx(14)
                renderType: Theme.textRenderType
                color: Theme.surfaceContent
                selectionColor: Theme.primaryContainer
                selectedTextColor: Theme.primaryContainerContent
                clip: true
                maximumLength: 255
                Accessible.role: Accessible.EditableText
                Accessible.name: nameSheet.mode === "rename" ? qsTranslate("PhoneFilesPane", "New name") : qsTranslate("PhoneFilesPane", "Folder name")
                onTextChanged: nameSheet.problem = ""
                Keys.onReturnPressed: nameSheet.accept()
                Keys.onEnterPressed: nameSheet.accept()
            }
        }
        Txt {
            width: parent.width
            visible: nameSheet.problem.length > 0
            wrapMode: Text.WordWrap
            role: "bodySmall"
            color: Theme.error
            text: nameSheet.problem
            Accessible.role: Accessible.AlertMessage
        }
        Row {
            anchors.right: parent.right
            spacing: 8
            Button {
                variant: "text"
                text: qsTranslate("PhoneFilesPane", "Cancel")
                onClicked: nameSheet.close()
            }
            Button {
                text: nameSheet.mode === "rename" ? qsTranslate("PhoneFilesPane", "Rename") : qsTranslate("PhoneFilesPane", "Make folder")
                enabled: nameField.text.trim().length > 0
                onClicked: nameSheet.accept()
            }
        }
    }
}
