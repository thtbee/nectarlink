// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// The phone's files in the Photos page (#761, #734): the Files view lists
// a folder, picks rows by click and by keyboard, asks before deleting (to
// the trash or for good, as the rows say), renames and says what's locked.
// Rows drag out onto the PC once their copies are here (#1389).
Item {
    id: root
    width: 1100
    height: 720

    PhoneFilesPane {
        id: pane
        anchors.fill: parent
        deviceId: "phone"
        deviceName: "Pixel"
        sections: [{ value: "photos", label: "Photos" }, { value: "files", label: "Files" }]
    }

    function find(item, name) {
        if (item.objectName === name)
            return item
        const kids = item.children
        for (let i = 0; i < kids.length; i++) {
            const found = find(kids[i], name)
            if (found)
                return found
        }
        return null
    }

    // A row's mouse area as the list shows it now. The list keeps rows it
    // took off screen to reuse (culled, so still "visible"), and one can
    // still carry an old row's name, so the row comes from its index.
    function shownRow(item, path) {
        const list = find(item, "filesList")
        const index = pane.rows.findIndex(r => r.path === path)
        const row = index >= 0 ? list.itemAtIndex(index) : null
        return row ? find(row, "filesRow:" + path) : null
    }

    function listDownload() {
        PhoneFiles.folder = "Download"
        PhoneFiles.fill("Download", [
            PhoneFiles.row("Receipts", true, false),
            PhoneFiles.row("IMG_1.jpg", false, true),
            PhoneFiles.row("IMG_2.jpg", false, true),
            PhoneFiles.row("report.pdf", false, false)
        ])
    }

    TestCase {
        name: "PhoneFiles"
        when: windowShown

        function init() {
            root.width = 1100
            PhoneFiles.reset()
            DeviceList.clear()
            DeviceList.append({ deviceId: "phone", name: "Pixel", kind: "phone", online: true })
            DeviceList.revision++
            AppController.featureStates = { "files.browse_phone": { state: "available" } }
            AppController.capsRevision++
            pane.confirmDeleteTimeoutMs = 5000
            // The tests answer at once; the wait has a test of its own.
            pane.confirmDeleteArmMs = 0
            pane.confirmDelete = false
            pane.active = false
            pane.active = true
            root.listDownload()
            pane.clearSelection()
        }

        // A sheet stays over the list while it fades out (the name sheet an
        // earlier test closed, say): the mouse waits for it to go.
        function waitForTheList() {
            tryVerify(() => !find(pane, "filesNameSheet").visible, 2000, "no sheet over the list")
            waitForRendering(pane, 500)
        }

        // Presses `path`'s row and takes the pointer out of the list (onto the
        // places beside it), the button held.
        function startRowDrag(path) {
            waitForTheList()
            const area = root.shownRow(pane, path)
            verify(area, path + " is listed")
            mousePress(area, 20, 20, Qt.LeftButton)
            mouseMove(area, 10, 22, -1, Qt.LeftButton)
            mouseMove(area, -40, 24, -1, Qt.LeftButton)
            return area
        }

        function test_a_row_dragged_comes_over_then_drags_while_held() {
            const area = startRowDrag("Download/IMG_1.jpg")
            compare(PhoneFiles.prepared.length, 1)
            compare(PhoneFiles.prepared[0], ["Download/IMG_1.jpg"])
            compare(pane.selectedPaths, ["Download/IMG_1.jpg"], "the row dragged is picked")
            compare(PhoneFiles.drags.length, 0, "nothing to drag until it's here")
            PhoneFiles.dragReady = JSON.stringify(["Download/IMG_1.jpg"])
            tryVerify(() => PhoneFiles.drags.length === 1, 1000, "the drag starts under the pointer")
            compare(PhoneFiles.drags[0], ["Download/IMG_1.jpg"])
            verify(!pane.draggingOut)
            mouseRelease(area, -40, 24, Qt.LeftButton)
            verify(!find(pane, "filesDragReady").visible)
        }

        function test_let_go_before_it_came_it_waits_for_the_next_drag() {
            const area = startRowDrag("Download/report.pdf")
            mouseRelease(area, -40, 24, Qt.LeftButton)
            PhoneFiles.dragReady = JSON.stringify(["Download/report.pdf"])
            verify(find(pane, "filesDragReady").visible, "it says it's ready")
            wait(50)
            compare(PhoneFiles.drags.length, 0, "no drag without the button held")
            startRowDrag("Download/report.pdf")
            tryVerify(() => PhoneFiles.drags.length === 1, 1000, "here already: it drags at once")
            compare(PhoneFiles.prepared.length, 1, "not brought over twice")
            mouseRelease(root.shownRow(pane, "Download/report.pdf"), -40, 24, Qt.LeftButton)
            verify(!find(pane, "filesDragReady").visible)
        }

        function test_the_selection_drags_together() {
            waitForTheList()
            mouseClick(root.shownRow(pane, "Download/IMG_1.jpg"), 20, 20)
            mouseClick(root.shownRow(pane, "Download/IMG_2.jpg"), 20, 20, Qt.LeftButton, Qt.ControlModifier)
            compare(pane.selectedPaths, ["Download/IMG_1.jpg", "Download/IMG_2.jpg"], "Ctrl+click picked both")
            verify(pane.canRead, "the list can bring files over")
            // Past the double-click time, so the press below starts a drag.
            wait(Qt.styleHints.mouseDoubleClickInterval + 50)
            const area = startRowDrag("Download/IMG_2.jpg")
            verify(area.pressed, "the row has the press")
            verify(area.dragWanted, "the move went past the drag distance")
            compare(PhoneFiles.prepared[0], ["Download/IMG_1.jpg", "Download/IMG_2.jpg"])
            mouseRelease(area, -40, 24, Qt.LeftButton)
            compare(pane.selectedCount, 2, "letting go doesn't pick only the row")
        }

        function test_a_press_that_stays_in_the_list_brings_nothing_over() {
            waitForTheList()
            const area = root.shownRow(pane, "Download/IMG_1.jpg")
            mousePress(area, 20, 20, Qt.LeftButton)
            mouseMove(area, 80, 22, -1, Qt.LeftButton)
            mouseMove(area, 200, 70, -1, Qt.LeftButton)
            compare(PhoneFiles.prepared.length, 0, "moved within the list")
            mouseRelease(area, 200, 70, Qt.LeftButton)
            compare(PhoneFiles.prepared.length, 0)
        }

        function test_let_go_as_they_arrive_drops_nothing() {
            const area = startRowDrag("Download/IMG_1.jpg")
            compare(PhoneFiles.prepared.length, 1)
            // They arrive and the drag is queued; the button comes up before it runs.
            PhoneFiles.dragReady = JSON.stringify(["Download/IMG_1.jpg"])
            mouseRelease(area, -40, 24, Qt.LeftButton)
            wait(50)
            compare(PhoneFiles.drags.length, 0, "no drag without the button held")
            verify(find(pane, "filesDragReady").visible, "they wait for the next drag")
        }

        function test_a_click_still_picks_and_drags_nothing() {
            waitForTheList()
            const area = root.shownRow(pane, "Download/IMG_2.jpg")
            verify(area)
            mouseClick(area, 20, 20)
            compare(pane.selectedPaths, ["Download/IMG_2.jpg"])
            compare(PhoneFiles.prepared.length, 0)
        }

        function test_a_file_listed_twice_moves_no_other() {
            const rows = ["IMG_1.jpg", "IMG_1.jpg", "IMG_2.jpg", "report.pdf"].map(name => PhoneFiles.row(name, false, false))
            PhoneFiles.fill("Download", rows)
            compare(pane.rows.map(r => r.name), ["IMG_1.jpg", "IMG_2.jpg", "report.pdf"])
            waitForTheList()
            const area = root.shownRow(pane, "Download/report.pdf")
            verify(area)
            mouseClick(area, 20, 20)
            compare(pane.selectedPaths, ["Download/report.pdf"])
        }

        function test_nothing_comes_over_while_another_job_runs() {
            PhoneFiles.job = "save"
            const area = startRowDrag("Download/IMG_1.jpg")
            compare(PhoneFiles.prepared.length, 0)
            mouseRelease(area, -40, 24, Qt.LeftButton)
        }

        function test_bringing_files_over_to_drag_shows_with_stop() {
            PhoneFiles.job = "drag"
            PhoneFiles.jobName = "IMG_1.jpg"
            PhoneFiles.jobBytes = 4096
            PhoneFiles.jobBytesDone = 1024
            const text = find(pane, "filesJobText")
            verify(text.text.indexOf("IMG_1.jpg") >= 0 && text.text.indexOf("drag") >= 0, text.text)
            verify(find(pane, "filesJob").stoppable)
        }

        function test_a_save_says_that_it_waits_for_the_phone() {
            PhoneFiles.job = "save"
            PhoneFiles.jobFiles = 5000
            PhoneFiles.jobFilesDone = 1200
            const text = find(pane, "filesJobText")
            verify(text.text.indexOf("1200") >= 0, text.text)
            PhoneFiles.connected = false
            PhoneFiles.jobWaiting = true
            compare(text.text, "Waiting for the phone")
            verify(find(pane, "filesJob").stoppable)
            PhoneFiles.jobWaiting = false
            verify(text.text.indexOf("1200") >= 0, text.text)
        }

        function test_it_lists_the_phone_when_shown_and_lets_go_when_hidden() {
            compare(PhoneFiles.opened[PhoneFiles.opened.length - 1], "phone")
            compare(pane.rows.length, 4)
            const list = find(pane, "filesList")
            verify(list.visible)
            compare(list.count, 4)
            const hides = PhoneFiles.hides
            pane.active = false
            compare(PhoneFiles.hides, hides + 1)
        }

        function test_nothing_is_asked_while_the_phone_doesnt_share() {
            PhoneFiles.reset()
            AppController.featureStates = { "files.browse_phone": { state: "locked", reason: "phone_allows" } }
            AppController.capsRevision++
            pane.active = false
            pane.active = true
            compare(PhoneFiles.opened.length, 0, "a locked view doesn't ask the phone")
            verify(!pane.available)
            verify(!find(pane, "filesList").visible)
        }

        function lock(feature) {
            PhoneFiles.reset()
            pane.asked = ""
            AppController.asks = []
            AppController.featureStates = { "files.browse_phone": Object.assign({ state: "locked" }, feature) }
            AppController.capsRevision++
        }

        function test_a_phone_that_doesnt_share_is_asked_once_data() {
            return [
                { tag: "its switch for this PC", feature: { action: "allowOnPhone", target: "storage" }, ask: "phone|allow:storage" },
                { tag: "Android's permission", feature: { action: "grantPermission", target: "storage" }, ask: "phone|permission:storage" }
            ]
        }
        function test_a_phone_that_doesnt_share_is_asked_once(data) {
            AppController.peerPermissionsFor = { phone: { canAsk: true } }
            lock(data.feature)
            const button = find(pane, "filesNoticeAction")
            verify(button.visible)
            compare(button.text, "Ask on phone")
            button.clicked()
            compare(AppController.asks, [data.ask])
            verify(!button.visible, "sent: not again right away")
            pane.askAgainMs = 50
            pane.asked = ""
            button.clicked()
            tryVerify(() => button.visible, 2000, "it can be asked again later")
            pane.askAgainMs = 60000
        }

        function test_a_phone_that_isnt_connected_isnt_asked() {
            AppController.peerPermissionsFor = { phone: { canAsk: true } }
            DeviceList.setProperty(0, "online", false)
            DeviceList.revision++
            lock({ action: "allowOnPhone", target: "storage" })
            verify(!find(pane, "filesNoticeAction").visible, "it couldn't get the question")
            DeviceList.setProperty(0, "online", true)
            DeviceList.revision++
            verify(find(pane, "filesNoticeAction").visible)
        }

        function test_an_older_phone_isnt_asked() {
            AppController.peerPermissionsFor = { phone: { canAsk: false } }
            lock({ action: "grantPermission", target: "storage" })
            verify(!find(pane, "filesNoticeAction").visible, "it says where to go on the phone instead")
        }

        function test_clicks_pick_one_ctrl_adds_shift_runs() {
            pane.selectOnly(1)
            compare(pane.selectedPaths, ["Download/IMG_1.jpg"])
            pane.toggleAt(3)
            compare(pane.selectedCount, 2)
            pane.toggleAt(3)
            compare(pane.selectedPaths, ["Download/IMG_1.jpg"], "again takes it out")
            pane.selectRange(3)
            compare(pane.selectedCount, 3, "from the last one picked to this one")
            pane.selectAll()
            compare(pane.selectedCount, 4)
        }

        function test_the_keyboard_moves_picks_and_opens() {
            const list = find(pane, "filesList")
            list.forceActiveFocus()
            keyClick(Qt.Key_Down)
            compare(list.currentIndex, 0)
            compare(pane.selectedPaths, ["Download/Receipts"])
            keyClick(Qt.Key_Down, Qt.ShiftModifier)
            compare(pane.selectedCount, 2, "Shift runs on")
            keyClick(Qt.Key_Up)
            keyClick(Qt.Key_Return)
            compare(PhoneFiles.folders, ["Download/Receipts"], "a folder opens in the list")
            keyClick(Qt.Key_End)
            keyClick(Qt.Key_Return)
            compare(PhoneFiles.files, ["Download/report.pdf"], "a file opens in its app")
            keyClick(Qt.Key_A, Qt.ControlModifier)
            compare(pane.selectedCount, 4)
            keyClick(Qt.Key_Escape)
            compare(pane.selectedCount, 0)
            keyClick(Qt.Key_Backspace)
            compare(PhoneFiles.folders[PhoneFiles.folders.length - 1], "", "up to the phone's storage")
        }

        function test_photos_go_to_the_trash_after_asking() {
            pane.selectOnly(1)
            pane.toggleAt(2)
            verify(pane.allMedia)
            const button = find(pane, "filesDelete")
            verify(button.visible)
            button.clicked()
            verify(pane.confirmDelete)
            compare(PhoneFiles.deleted.length, 0, "the first press only asks")
            compare(button.text, "Move to the phone's trash?")
            button.clicked()
            compare(PhoneFiles.deleted, ["Download/IMG_1.jpg", "Download/IMG_2.jpg"])
            verify(!PhoneFiles.deletedForGood, "photos only go to the trash")
            compare(pane.selectedCount, 0)
        }

        function test_other_files_say_they_go_for_good() {
            pane.selectOnly(1)
            pane.toggleAt(3)
            verify(!pane.allMedia)
            const button = find(pane, "filesDelete")
            button.clicked()
            compare(button.text, "Delete for good?")
            button.clicked()
            compare(PhoneFiles.deleted, ["Download/IMG_1.jpg", "Download/report.pdf"])
            verify(PhoneFiles.deletedForGood)
        }

        function test_a_held_key_or_a_double_click_doesnt_answer_delete() {
            pane.confirmDeleteArmMs = 500
            const list = find(pane, "filesList")
            list.forceActiveFocus()
            pane.selectOnly(3)
            keyClick(Qt.Key_Delete)
            verify(pane.confirmDelete)
            keyClick(Qt.Key_Delete)
            find(pane, "filesDelete").clicked()
            compare(PhoneFiles.deleted.length, 0, "a second press right after the first")
            pane.confirmDeleteArmMs = 0
            pane.deleteSelected(true)
            compare(PhoneFiles.deleted.length, 0, "a key held down never answers")
            pane.confirmDelete = false
            pane.deleteSelected(true)
            verify(!pane.confirmDelete, "nor asks")
            pane.deleteSelected()
            pane.confirmDeleteArmMs = 100
            wait(150)
            keyClick(Qt.Key_Delete)
            compare(PhoneFiles.deleted, ["Download/report.pdf"], "a press of its own does")
        }

        function test_asking_shows_only_the_question_data() {
            return [{ tag: "wide", width: 1100 }, { tag: "narrow", width: 760 }]
        }
        function test_asking_shows_only_the_question(data) {
            root.width = data.width
            pane.selectOnly(1)
            const info = find(pane, "filesPickedInfo")
            const actions = find(pane, "filesPickedActions")
            waitForPolish(root.Window.window)
            verify(info.x + info.width <= actions.x, "the count and the actions don't overlap")
            verify(!find(pane, "filesDeleteCancel").visible)
            pane.deleteSelected()
            waitForPolish(root.Window.window)
            verify(find(pane, "filesDeleteCancel").visible)
            verify(!find(pane, "filesSave").visible)
            verify(!find(pane, "filesPickedMore").visible)
            verify(info.x + info.width <= actions.x, "nor while it asks")
            find(pane, "filesDeleteCancel").clicked()
            verify(!pane.confirmDelete)
            compare(pane.selectedCount, 1, "what's picked stays picked")
            verify(find(pane, "filesSave").visible)
            compare(PhoneFiles.deleted.length, 0)
        }

        function test_deleting_for_good_is_red_and_the_trash_isnt() {
            const button = find(pane, "filesDelete")
            pane.selectOnly(3)
            compare(button.variant, "tonal")
            pane.deleteSelected()
            compare(button.variant, "danger")
            pane.selectOnly(1)
            pane.deleteSelected()
            compare(button.variant, "fill")
        }

        function test_alt_up_goes_up_a_folder() {
            const list = find(pane, "filesList")
            list.forceActiveFocus()
            pane.selectOnly(2)
            list.currentIndex = 2
            keyClick(Qt.Key_Up, Qt.AltModifier)
            compare(PhoneFiles.folders, [""], "up to the phone's storage")
        }

        function test_a_range_starts_from_the_same_file_after_a_sort() {
            pane.selectOnly(3)
            PhoneFiles.fill("Download", [
                PhoneFiles.row("report.pdf", false, false),
                PhoneFiles.row("IMG_2.jpg", false, true),
                PhoneFiles.row("IMG_1.jpg", false, true),
                PhoneFiles.row("Receipts", true, false)
            ])
            pane.selectRange(1)
            compare(pane.selectedPaths, ["Download/report.pdf", "Download/IMG_2.jpg"])
            pane.selectRange(0)
            compare(pane.selectedPaths, ["Download/report.pdf"], "the start itself")
        }

        function test_a_delete_that_asked_lets_go() {
            pane.confirmDeleteTimeoutMs = 50
            pane.selectOnly(3)
            pane.deleteSelected()
            verify(pane.confirmDelete)
            tryCompare(pane, "confirmDelete", false, 1000)
            pane.deleteSelected()
            verify(pane.confirmDelete)
            pane.selectOnly(2)
            verify(!pane.confirmDelete, "another pick asks again")
            compare(PhoneFiles.deleted.length, 0)
        }

        function test_nothing_changes_while_the_phone_is_away() {
            PhoneFiles.connected = false
            verify(!pane.canChange)
            pane.selectOnly(3)
            pane.deleteSelected()
            pane.deleteSelected()
            compare(PhoneFiles.deleted.length, 0)
            verify(!find(pane, "filesDelete").enabled)
            PhoneFiles.connected = true
            PhoneFiles.canWrite = false
            verify(!pane.canChange, "a phone that takes no changes")
            verify(!find(pane, "filesDelete").visible)
        }

        function test_a_refresh_keeps_whats_still_there_picked() {
            pane.selectOnly(1)
            pane.toggleAt(3)
            PhoneFiles.fill("Download", [PhoneFiles.row("Receipts", true, false), PhoneFiles.row("report.pdf", false, false)])
            compare(pane.selectedPaths, ["Download/report.pdf"], "what left the folder leaves the selection")
        }

        function test_rename_says_why_it_cant_and_closes_when_it_can() {
            pane.selectOnly(3)
            pane.startRename()
            const sheet = find(pane, "filesNameSheet")
            verify(sheet.opened)
            const field = find(pane, "filesNameField")
            compare(field.text, "report.pdf")
            compare(field.selectedText, "report", "the name without its extension is ready to type over")
            PhoneFiles.nameReply = "There's already something called notes.pdf here."
            field.text = "notes.pdf"
            sheet.accept()
            verify(sheet.opened)
            compare(sheet.problem, PhoneFiles.nameReply)
            PhoneFiles.nameReply = ""
            field.text = "plan.pdf"
            sheet.accept()
            verify(!sheet.opened)
            compare(PhoneFiles.renamed, [{ path: "Download/report.pdf", name: "plan.pdf" }])
        }

        function test_new_folder_takes_a_free_name() {
            pane.startNewFolder()
            const field = find(pane, "filesNameField")
            compare(field.text, "New folder")
            find(pane, "filesNameSheet").accept()
            compare(PhoneFiles.madeFolders, ["New folder"])
        }

        // The list can turn to another device by itself while a sheet or the
        // picker is open: what's confirmed there was meant for the one before.
        function test_a_name_and_picked_files_stay_with_their_device() {
            // (The picker itself would open a window of the system's.)
            const files = ["file:///C:/a.txt"]
            try {
                const sheet = find(pane, "filesNameSheet")
                pane.startNewFolder()
                verify(sheet.opened)
                pane.filesPickedFor = "phone"
                pane.deviceId = "tablet"
                verify(!sheet.opened, "New folder closes")
                pane.sendPicked(files)
                compare(PhoneFiles.uploaded, [])
                // Back on the first, at its top folder: not where it was picked.
                pane.deviceId = "phone"
                pane.sendPicked(files)
                compare(PhoneFiles.uploaded, [])
                pane.filesPickedFor = "phone"
                pane.sendPicked(files)
                compare(PhoneFiles.uploaded, files)
            } finally {
                pane.deviceId = "phone"
            }
        }

        function test_save_takes_whats_picked() {
            pane.selectOnly(0)
            pane.toggleAt(3)
            find(pane, "filesSave").clicked()
            compare(PhoneFiles.saved.length, 1)
            compare(PhoneFiles.saved[0].paths, ["Download/Receipts", "Download/report.pdf"])
            compare(PhoneFiles.saved[0].folder, "", "to where received files go")
        }

        function test_an_empty_folder_and_one_of_hidden_files() {
            PhoneFiles.hidden = 2
            PhoneFiles.fill("Download", [])
            compare(pane.rows.length, 0)
            verify(!find(pane, "filesList").visible)
            PhoneFiles.revealHidden(true)
            verify(PhoneFiles.showHidden)
        }

        function listDeep() {
            PhoneFiles.fill("Pictures/Holidays 2026/Lisbon by the river/Day two at the market/Best ones", [
                PhoneFiles.row("IMG_9.jpg", false, true)
            ])
        }

        function test_a_deep_path_keeps_the_folder_shown_and_folds_the_rest() {
            root.width = 760
            listDeep()
            const bar = find(pane, "filesPathBar")
            tryVerify(() => bar.folded, 1000, "the front folds into …")
            const fold = find(pane, "filesPathFold")
            verify(fold.width > 0 && fold.enabled)
            const folded = pane.foldedEntries()
            verify(folded.length >= 1)
            compare(folded[0].key, "crumb:", "the phone's storage is first in …")
            const last = pane.crumbs.length - 1
            verify(bar.firstShown <= last, "the folder shown stays in view")
            verify(bar.firstShown > 0)
            root.width = 1100
            PhoneFiles.fill("Download", [])
            tryVerify(() => !bar.folded, 1000, "a short path shows whole")
            compare(fold.width, 0)
        }

        function test_a_typed_path_opens_and_a_bad_one_says_why() {
            find(pane, "filesPathBar")
            pane.editPath()
            verify(pane.editingPath)
            const field = find(pane, "filesPathField")
            compare(field.text, "/Download", "the folder shown, ready to type over")
            verify(field.activeFocus)
            field.text = "/sdcard/DCIM/Camera"
            keyClick(Qt.Key_Return)
            compare(PhoneFiles.paths, ["/sdcard/DCIM/Camera"])
            verify(!pane.editingPath, "the field closes while the phone is asked")

            // The phone hasn't got it: the field comes back with what was typed.
            PhoneFiles.pathProblem = "There's no folder at /DCIM/Camera on the phone."
            verify(pane.editingPath)
            compare(field.text, "/sdcard/DCIM/Camera")
            const problem = find(pane, "filesPathProblem")
            verify(problem.visible)
            keyClick(Qt.Key_A)
            verify(!problem.visible, "typing again clears it")

            // What can't be a path is said at once, and the field stays.
            PhoneFiles.pathReply = "That isn't a path on the phone. Try one like /DCIM/Camera."
            field.text = "../x"
            keyClick(Qt.Key_Return)
            verify(pane.editingPath)
            compare(pane.pathMessage, PhoneFiles.pathReply)
            keyClick(Qt.Key_Escape)
            verify(!pane.editingPath)
            verify(!problem.visible)
        }

        function test_ctrl_l_and_copy_path() {
            find(pane, "filesList").forceActiveFocus()
            keyClick(Qt.Key_L, Qt.ControlModifier)
            verify(pane.editingPath)
            find(pane, "filesCopyPath").clicked()
            compare(AppController.copied, "/Download")
            keyClick(Qt.Key_Escape)
            verify(!pane.editingPath)
        }

        function test_search_opens_from_its_icon() {
            const box = find(pane, "filesSearchBox")
            verify(!box.expanded, "folded, the path keeps the room")
            box.open()
            verify(box.expanded)
            const field = find(pane, "filesSearch")
            verify(field.activeFocus)
            field.text = "IMG"
            compare(PhoneFiles.query, "IMG")
            find(pane, "filesList").forceActiveFocus()
            verify(box.expanded, "with something typed it stays open")
            field.text = ""
            find(pane, "filesList").forceActiveFocus()
            box.open()
            find(pane, "filesList").forceActiveFocus()
            verify(!box.expanded, "empty, it folds when left")
        }

        function test_move_to_takes_whats_picked_to_the_folder_opened_next() {
            pane.selectOnly(1)
            pane.toggleAt(0)
            find(pane, "filesMove").clicked()
            verify(pane.moving)
            compare(pane.selectedCount, 0)
            const bar = find(pane, "filesMoving")
            verify(bar.visible)
            const here = find(pane, "filesMoveHere")
            verify(!here.enabled, "not where they are")
            PhoneFiles.fill("Download/Receipts", [])
            verify(!here.enabled, "nor into a folder being moved")
            PhoneFiles.fill("Documents", [])
            verify(here.enabled)
            here.clicked()
            compare(PhoneFiles.moved, [["Download/IMG_1.jpg", "Download/Receipts"]])
            verify(!pane.moving)
            verify(!bar.visible)
        }

        function test_the_selection_toolbar_lines_up() {
            pane.selectOnly(3)
            const save = find(pane, "filesSave")
            const more = find(pane, "filesPickedMore")
            verify(more.visible)
            compare(more.height, save.height, "icon-only actions are as tall as the rest")
        }

        function test_the_job_shows_with_stop() {
            PhoneFiles.job = "save"
            PhoneFiles.jobFiles = 4
            PhoneFiles.jobFilesDone = 1
            const bar = find(pane, "filesJob")
            verify(bar.stoppable)
            compare(bar.text, "Saving 1 of 4 files…")
            verify(!pane.canChange, "one job at a time")
            PhoneFiles.job = ""
            verify(pane.canChange)
        }

        // A job with no size to go by sweeps, but only while it can be seen.
        function test_the_sweep_rests_while_the_pane_is_out_of_sight() {
            Appearance.reduceMotion = false
            try {
                PhoneFiles.job = "save"
                const sweep = find(pane, "filesJobSweep")
                verify(sweep !== null)
                tryVerify(() => sweep.moving, 2000, "sweeps while it shows")
                pane.visible = false
                verify(!sweep.moving, "rests while the pane is hidden")
                pane.visible = true
                verify(sweep.moving, "and sweeps again when it's back")
            } finally {
                pane.visible = true
                PhoneFiles.job = ""
                Appearance.reduceMotion = true
            }
        }

        function test_job_filename_does_not_overlap_byte_progress() {
            root.width = 420
            PhoneFiles.job = "open"
            PhoneFiles.jobName = "a-very-long-phone-backup-archive-2026-12-05.tar.gz"
            PhoneFiles.jobBytes = 50 * 1024 * 1024
            PhoneFiles.jobBytesDone = 12 * 1024 * 1024
            waitForRendering(pane, 500)

            const jobText = find(pane, "filesJobText")
            const jobBytes = find(pane, "filesJobBytes")
            const track = find(pane, "filesJobTrack")
            verify(jobText !== null && jobBytes !== null && track !== null)
            verify(jobBytes.visible)
            verify(jobText.x + jobText.width <= jobBytes.x - 12,
                   "filename stops before byte progress: " + (jobText.x + jobText.width) + " vs " + jobBytes.x)
            verify(track.x + track.width >= jobBytes.x + jobBytes.width - 1,
                   "progress track still spans under both filename and byte counter")
        }

        function test_photo_and_video_rows_request_and_cancel_thumbnails() {
            PhoneFiles.neededThumbs = []
            PhoneFiles.droppedThumbs = []
            PhoneFiles.folder = "DCIM"
            const video = PhoneFiles.row("clip.mp4", false, true)
            video.kind = "video"
            PhoneFiles.fill("DCIM", [
                PhoneFiles.row("Albums", true, false),
                PhoneFiles.row("IMG_1.jpg", false, true),
                video,
                PhoneFiles.row("notes.pdf", false, false)
            ])
            waitForRendering(pane, 500)

            compare(PhoneFiles.neededThumbs, ["DCIM/IMG_1.jpg", "DCIM/clip.mp4"],
                    "only photo and video rows ask for thumbnails")

            const list = find(pane, "filesList")
            const imgRow = list.itemAtIndex(1)
            verify(imgRow !== null)
            compare(imgRow.thumbUrl, "")

            PhoneFiles.giveThumb("DCIM/IMG_1.jpg", "file:///tmp/img1.jpg")
            compare(imgRow.thumbUrl, "file:///tmp/img1.jpg", "ready thumbnail updates row in place")

            // Leaving the folder cancels the still-pending video thumbnail without cancelling the ready photo.
            PhoneFiles.folder = "Documents"
            PhoneFiles.fill("Documents", [PhoneFiles.row("notes.txt", false, false)])
            waitForRendering(pane, 500)
            verify(PhoneFiles.droppedThumbs.indexOf("DCIM/clip.mp4") >= 0,
                   "pending thumbnail is cancelled when its row leaves view")
            compare(PhoneFiles.droppedThumbs.indexOf("DCIM/IMG_1.jpg"), -1,
                    "ready thumbnail does not need cancellation")
        }
    }
}
