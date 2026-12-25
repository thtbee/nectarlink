// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Dialogs
import app.nectarlink

// A FileDialog that always opens something: the system's file picker, or
// Qt's own when that one doesn't show (see PickerOpener). Used as a
// FileDialog is: open(), then `accepted` with selectedFile or selectedFiles.
Item {
    id: picker
    // A short name for the log, such as "send_files".
    property string what: "file"
    property string title
    property int fileMode: FileDialog.OpenFile
    property list<string> nameFilters
    property string defaultSuffix
    // What was picked; when saving, also the name offered: set it before open().
    property url selectedFile
    property list<url> selectedFiles
    signal accepted()
    signal rejected()

    function open() {
        if (fileMode === FileDialog.SaveFile && selectedFile.toString().length > 0) {
            systemPicker.selectedFile = selectedFile
            ownPicker.selectedFile = selectedFile
        }
        return opener.open(systemPicker, what, ownPicker)
    }
    function take(dialog) {
        selectedFile = dialog.selectedFile
        selectedFiles = dialog.selectedFiles
        accepted()
    }

    PickerOpener { id: opener }
    FileDialog {
        id: systemPicker
        title: picker.title
        fileMode: picker.fileMode
        nameFilters: picker.nameFilters
        defaultSuffix: picker.defaultSuffix
        onAccepted: picker.take(systemPicker)
        onRejected: picker.rejected()
    }
    FileDialog {
        id: ownPicker
        title: picker.title
        fileMode: picker.fileMode
        nameFilters: picker.nameFilters
        defaultSuffix: picker.defaultSuffix
        options: FileDialog.DontUseNativeDialog
        onAccepted: picker.take(ownPicker)
        onRejected: picker.rejected()
    }
}
