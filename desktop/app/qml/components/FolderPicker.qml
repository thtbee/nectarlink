// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Dialogs
import app.nectarlink

// A FolderDialog that always opens something, as FilePicker does for files.
Item {
    id: picker
    // A short name for the log, such as "save_photos".
    property string what: "folder"
    property string title
    // Where it starts, or empty for where the system last was.
    property url currentFolder
    property url selectedFolder
    signal accepted()
    signal rejected()

    function open() {
        if (currentFolder.toString().length > 0) {
            systemPicker.currentFolder = currentFolder
            ownPicker.currentFolder = currentFolder
        }
        return opener.open(systemPicker, what, ownPicker)
    }
    function take(dialog) {
        // Some systems name only the folder it was in.
        selectedFolder = dialog.selectedFolder.toString().length > 0 ? dialog.selectedFolder : dialog.currentFolder
        accepted()
    }

    PickerOpener { id: opener }
    FolderDialog {
        id: systemPicker
        title: picker.title
        onAccepted: picker.take(systemPicker)
        onRejected: picker.rejected()
    }
    FolderDialog {
        id: ownPicker
        title: picker.title
        options: FolderDialog.DontUseNativeDialog
        onAccepted: picker.take(ownPicker)
        onRejected: picker.rejected()
    }
}
