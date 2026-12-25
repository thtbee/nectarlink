// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Dialogs
import QtTest
import app.nectarlink

// FilePicker and FolderPicker pass on what a page sets and what was picked,
// as the dialogs they stand in for do.
Item {
    id: root
    width: 400
    height: 300

    FilePicker {
        id: files
        what: "send_files"
        title: "Send files"
        fileMode: FileDialog.OpenFiles
        nameFilters: ["Pictures (*.png)"]
    }
    FolderPicker { id: folder; what: "save_photos" }
    SignalSpy { id: picked; target: files; signalName: "accepted" }
    SignalSpy { id: pickedFolder; target: folder; signalName: "accepted" }

    TestCase {
        name: "FilePicker"
        when: windowShown

        function test_what_was_picked_is_there_when_accepted() {
            picked.clear()
            files.take({ selectedFile: "file:///a.png", selectedFiles: ["file:///a.png", "file:///b.png"] })
            compare(picked.count, 1)
            compare(files.selectedFile.toString(), "file:///a.png")
            compare(files.selectedFiles.map((url) => url.toString()), ["file:///a.png", "file:///b.png"])
        }

        function test_a_folder_named_only_as_the_current_one_counts() {
            pickedFolder.clear()
            folder.take({ selectedFolder: Qt.url(""), currentFolder: Qt.url("file:///photos") })
            compare(pickedFolder.count, 1)
            compare(folder.selectedFolder.toString(), "file:///photos")
        }
    }
}
