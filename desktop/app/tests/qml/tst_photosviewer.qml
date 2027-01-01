// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Deleting from the opened photo viewer (#734): Delete asks first, as the
// grid's does, then moves the photo to the phone's trash and shows the next.
Item {
    id: root
    width: 1000
    height: 700

    PhotosPage {
        id: page
        anchors.fill: parent
        active: true
        deviceId: "phone"
        deviceName: "Pixel"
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

    TestCase {
        name: "PhotosViewer"
        when: windowShown

        function init() {
            Photos.fill(3)
            Photos.saving = false
            page.active = true
            page.confirmDeleteTimeoutMs = 5000
            page.clearSelection()
            page.confirmDelete = false
            page.viewerIndex = -1
            page.confirmViewerDelete = false
            PhoneFiles.section = "photos"
        }

        // The photo comes over first; the window never waits for it, and a
        // thumbnail is never dragged in its place.
        function test_a_photo_dragged_out_comes_over_first() {
            Photos.dragReady = ""
            Photos.prepared = []
            Photos.dragged = []
            page.dragPhoto("p1")
            compare(Photos.prepared, ["p1"])
            verify(page.dragWaiting)
            compare(Photos.dragged.length, 0)
            Photos.dragReady = "p1"
            tryVerify(() => Photos.dragged.length === 1)
            verify(!page.dragWaiting)

            // Let go before it came: nothing is dropped where the pointer is.
            page.dragPhoto("p2")
            page.releaseDrag()
            verify(!page.dragWaiting)
            Photos.dragReady = "p2"
            wait(20)
            compare(Photos.dragged, ["p1"])
            // The next drag starts at once.
            page.dragPhoto("p2")
            tryVerify(() => Photos.dragged.length === 2)
            compare(Photos.prepared, ["p1", "p2"])
            Photos.dragReady = ""
        }

        function test_thumbnail_change_skips_day_scan_without_selection() {
            Photos.reads.count = 0
            Photos.revision++
            compare(Photos.reads.count, 0)
            page.toggleDay(0)
            verify(Photos.reads.count > 0)
            page.clearSelection()
        }

        function test_received_album_keeps_multiple_columns() {
            const grid = find(page, "photosGrid")
            verify(grid !== null)
            const originalAlbums = Photos.albums
            const originalWidth = root.width
            // Check the actual wrap, not just the requested column count.
            function wrapsAt(n) {
                grid.forceLayout()
                const first = grid.itemAtIndex(0)
                const last = grid.itemAtIndex(n - 1)
                const next = grid.itemAtIndex(n)
                return !!first && !!last && !!next && first.x !== last.x
                    && first.y === last.y && next.y > first.y && next.x === first.x
            }
            try {
                Photos.albums = JSON.stringify([{ id: "camera", name: "Camera", count: 11 }])
                Photos.fill(11)
                compare(page.albums.length, 1)
                const columns = grid.columns
                verify(columns > 1)
                tryVerify(() => wrapsAt(columns))

                Photos.albums = JSON.stringify([
                    { id: "received", name: "Nectarlink", count: 1 },
                    { id: "camera", name: "Camera", count: 11 }
                ])
                Photos.fill(12)
                Photos.setProperty(0, "album", "received")
                compare(page.albums.length, 2)
                compare(grid.columns, columns)
                tryVerify(() => wrapsAt(columns))
                root.width = originalWidth + 200
                tryVerify(() => grid.columns > columns && wrapsAt(grid.columns))
            } finally {
                root.width = originalWidth
                Photos.albums = originalAlbums
            }
        }

        function test_the_files_view_takes_over_and_gives_back() {
            AppController.featureStates = { "files.browse_phone": { state: "available" } }
            AppController.capsRevision++
            verify(page.filesOffered)
            page.openViewer(0)
            page.showSection("files")
            verify(page.showingFiles)
            verify(!page.photosActive, "the photo shortcuts rest")
            compare(page.viewerIndex, -1, "the viewer closes")
            verify(find(page, "photosFiles").visible)
            page.showSection("photos")
            verify(!page.showingFiles)
            verify(page.photosActive)
            verify(!find(page, "photosFiles").visible)
            AppController.featureStates = ({})
            AppController.capsRevision++
            verify(!page.filesOffered, "a phone that doesn't offer files shows no switch")
        }

        function test_the_button_asks_then_deletes_and_shows_the_next() {
            page.openViewer(0)
            const button = find(page, "viewerDelete")
            verify(button !== null)
            tryCompare(button, "visible", true)
            button.clicked()
            compare(Photos.deleted.length, 0, "the first press only asks")
            verify(page.confirmViewerDelete)
            button.clicked()
            compare(Photos.deleted, ["p0"])
            compare(page.viewerId, "p1", "on to the next photo")
            verify(!page.confirmViewerDelete, "the next photo asks again")
            // The phone confirms: the photo leaves, the viewer stays on p1.
            Photos.removeId("p0")
            compare(page.viewerId, "p1")
            compare(page.viewerIndex, 0)
        }

        function test_the_last_photo_goes_back_one_and_the_only_one_closes() {
            page.openViewer(2)
            page.deleteViewed()
            page.deleteViewed()
            compare(Photos.deleted, ["p2"])
            compare(page.viewerId, "p1", "the one before, at the end")

            Photos.fill(1)
            page.openViewer(0)
            page.deleteViewed()
            page.deleteViewed()
            compare(Photos.deleted, ["p0"])
            compare(page.viewerIndex, -1, "nothing left to show")
        }

        function test_the_delete_key_asks_then_deletes() {
            page.openViewer(1)
            page.forceActiveFocus()
            keyClick(Qt.Key_Delete)
            compare(Photos.deleted.length, 0)
            verify(page.confirmViewerDelete)
            keyClick(Qt.Key_Delete)
            compare(Photos.deleted, ["p1"])
        }

        function test_the_context_menu_lists_its_actions() {
            page.toggleSelect("p0", 0, false)
            page.forceActiveFocus()
            keyClick(Qt.Key_F10, Qt.ShiftModifier)
            const menu = findChild(page, "photosContextMenu")
            tryCompare(menu, "opened", true)
            const keys = menu.entries.filter(e => !e.separator).map(e => e.key)
            compare(keys, ["open", "copy", "save", "move", "saveToFolder", "share", "delete"])
            compare(menu.entries.filter(e => e.separator).length, 2)
            verify(menu.entries.find(e => e.key === "delete").danger)
            keyClick(Qt.Key_Escape)
            tryCompare(menu, "opened", false)
        }

        function test_more_holds_save_to_folder_and_lines_up() {
            page.toggleSelect("p0", 0, false)
            const more = find(page, "gridMore")
            verify(more !== null)
            tryCompare(more, "visible", true)
            compare(more.height, find(page, "gridDelete").height, "one height for the toolbar's actions")
            more.clicked()
            const menu = findChild(page, "photosContextMenu")
            tryCompare(menu, "opened", true)
            verify(menu.entries.some(e => e.key === "saveToFolder"), "Save to folder is in More")
            keyClick(Qt.Key_Escape)
            tryCompare(menu, "opened", false)
        }

        function test_picking_delete_from_the_menu_asks_first() {
            page.toggleSelect("p0", 0, false)
            page.showPhotoMenu(page.selectedIds, null, page, 10, 10)
            const menu = findChild(page, "photosContextMenu")
            tryCompare(menu, "opened", true)
            menu.chosen("delete")
            menu.close()
            compare(Photos.deleted.length, 0, "nothing goes before the question")
            verify(page.actionDialogOpen, "it asks")
            keyClick(Qt.Key_Escape)
            tryCompare(page, "actionDialogOpen", false)
        }

        function test_moving_on_forgets_the_question() {
            page.openViewer(0)
            page.deleteViewed()
            verify(page.confirmViewerDelete)
            page.stepViewer(1)
            verify(!page.confirmViewerDelete)
            page.deleteViewed()
            compare(Photos.deleted.length, 0)
        }

        function test_a_selected_photo_leaves_the_selection() {
            page.toggleSelect("p0", 0, false)
            page.toggleSelect("p1", 1, false)
            page.openViewer(0)
            page.deleteViewed()
            page.deleteViewed()
            compare(page.selectedIds, ["p1"])
        }

        function test_viewer_delete_disarms_after_the_timeout() {
            page.confirmDeleteTimeoutMs = 80
            page.openViewer(0)
            page.deleteViewed()
            verify(page.confirmViewerDelete)
            tryCompare(page, "confirmViewerDelete", false, 1000)
            page.deleteViewed()
            compare(Photos.deleted.length, 0, "after timeout, Delete asks again")
            verify(page.confirmViewerDelete)
        }

        function test_grid_delete_disarms_after_the_timeout() {
            page.confirmDeleteTimeoutMs = 80
            page.toggleSelect("p0", 0, false)
            const button = find(page, "gridDelete")
            verify(button !== null)
            tryCompare(button, "visible", true)
            button.clicked()
            compare(Photos.deleted.length, 0)
            verify(page.confirmDelete)
            tryCompare(page, "confirmDelete", false, 1000)
            button.clicked()
            compare(Photos.deleted.length, 0, "after timeout, grid Delete asks again")
            verify(page.confirmDelete)
            button.clicked()
            compare(Photos.deleted, ["p0"])
            compare(page.selectedCount, 0)
        }

        function test_armed_delete_sets_accessible_description() {
            page.openViewer(0)
            const viewerBtn = find(page, "viewerDelete")
            verify(viewerBtn !== null)
            compare(viewerBtn.Accessible.description, "")
            compare(viewerBtn.Accessible.name, "Delete")
            compare(viewerBtn.text, "", "an icon until it asks")
            viewerBtn.clicked()
            compare(viewerBtn.text, "Move to the phone's trash?")
            verify(viewerBtn.danger)
            compare(viewerBtn.Accessible.description, "Press again to move it to the phone's trash")
            page.stepViewer(1)
            compare(viewerBtn.Accessible.description, "")

            page.viewerIndex = -1
            page.toggleSelect("p0", 0, false)
            const gridBtn = find(page, "gridDelete")
            verify(gridBtn !== null)
            compare(gridBtn.Accessible.description, "")
            gridBtn.clicked()
            compare(gridBtn.Accessible.description, "Press again to move it to the phone's trash")
            page.toggleSelect("p1", 1, false)
            verify(!page.confirmDelete)
            compare(gridBtn.Accessible.description, "")
            gridBtn.clicked()
            compare(gridBtn.Accessible.description, "Press again to move them to the phone's trash")
        }

        function test_escape_disarms_before_closing_viewer_or_clearing_selection() {
            page.openViewer(0)
            page.forceActiveFocus()
            page.deleteViewed()
            verify(page.confirmViewerDelete)
            keyClick(Qt.Key_Escape)
            verify(!page.confirmViewerDelete)
            compare(page.viewerIndex, 0, "first Escape disarms, stays in viewer")
            keyClick(Qt.Key_Escape)
            compare(page.viewerIndex, -1, "second Escape closes viewer")

            page.toggleSelect("p0", 0, false)
            const gridBtn = find(page, "gridDelete")
            verify(gridBtn !== null)
            gridBtn.clicked()
            verify(page.confirmDelete)
            page.forceActiveFocus()
            keyClick(Qt.Key_Escape)
            verify(!page.confirmDelete)
            compare(page.selectedIds, ["p0"], "first Escape disarms, keeps selection")
            keyClick(Qt.Key_Escape)
            compare(page.selectedIds, [], "second Escape clears selection")
        }

        function test_other_key_and_leaving_page_disarm_delete() {
            page.openViewer(0)
            page.forceActiveFocus()
            page.deleteViewed()
            verify(page.confirmViewerDelete)
            keyClick(Qt.Key_A)
            verify(!page.confirmViewerDelete)

            page.deleteViewed()
            verify(page.confirmViewerDelete)
            page.active = false
            verify(!page.confirmViewerDelete)
        }

        // An iPhone's IDs don't start with what they are.
        function test_an_iphones_video_is_known_by_its_row() {
            Photos.setProperty(1, "isVideo", true)
            verify(page.isVideoId("p1"))
            verify(!page.isVideoId("p0"))
            verify(!page.isVideoId("gone"))
            compare(page.canCopy(["p1"]), page.fileClipboard && page.canTransfer)
        }

        function test_deleting_a_video_in_the_viewer_works_the_same_way() {
            Photos.setProperty(0, "isVideo", true)
            Photos.revision++
            page.openViewer(0)
            verify(page.viewedItem !== null && page.viewedItem.isVideo)
            const button = find(page, "viewerDelete")
            verify(button !== null)
            button.clicked()
            verify(page.confirmViewerDelete)
            compare(Photos.deleted.length, 0)
            button.clicked()
            compare(Photos.deleted, ["p0"])
            compare(page.viewerId, "p1")
        }

        function test_select_loaded_respects_the_gallery_limit() {
            Photos.fill(520)
            page.selectAllLoaded()
            compare(page.selectedCount, Photos.selectionLimit())
            verify(page.selectedIds.indexOf("p499") >= 0)
            verify(page.selectedIds.indexOf("p500") < 0)
        }

        function test_ctrl_a_and_delete_work_in_the_grid() {
            page.forceActiveFocus()
            const before = Photos.deleted.length
            keyClick(Qt.Key_A, Qt.ControlModifier)
            compare(page.selectedCount, 3)
            keyClick(Qt.Key_Delete)
            verify(page.confirmDelete)
            compare(Photos.deleted.length, before)
            keyClick(Qt.Key_Delete)
            compare(Photos.deleted.length, before + 3)
            compare(page.selectedCount, 0)
        }

        function test_tab_stays_in_the_open_viewer() {
            page.forceActiveFocus()
            page.openViewer(0)
            const viewer = find(page, "viewerDelete")
            tryVerify(() => viewer.visible)
            for (let i = 0; i < 20; i++) {
                keyClick(Qt.Key_Tab)
                const at = root.Window.window.activeFocusItem
                let inGrid = false
                for (let p = at; p; p = p.parent)
                    inGrid = inGrid || p.objectName === "photosGrid"
                verify(!inGrid, "Tab " + i + " went behind the viewer")
            }
            page.viewerIndex = -1
        }

        function test_moving_a_turned_photo_keeps_the_turn() {
            page.openViewer(0)
            find(page, "stageImage").rotateRight()
            const turns = page.viewerRotationTurns([page.viewedItem.id])
            verify(turns !== 0)
            const sheet = moveSheetOf(page)
            sheet.ask([page.viewedItem.id])
            compare(sheet.turns, turns)
            sheet.close()
        }
        function moveSheetOf(item) {
            for (const kid of item.children)
                if (kid.turns !== undefined && kid.ask !== undefined)
                    return kid
            return null
        }

        function test_rotate_buttons_turn_photo_and_reset_on_next_photo() {
            page.openViewer(0)
            const stage = find(page, "stageImage")
            const more = find(page, "viewerMore")
            const menu = findChild(page, "photosContextMenu")
            verify(stage !== null && more !== null)
            tryCompare(more, "visible", true)
            more.clicked()
            tryCompare(menu, "opened", true)
            compare(menu.entries.filter(e => !e.separator).map(e => e.key),
                    ["rotateLeft", "rotateRight", "open", "saveToFolder", "move"])
            keyClick(Qt.Key_Escape)
            tryCompare(menu, "opened", false)
            const leftBtn = { clicked: () => page.photoMenuChosen("rotateLeft") }
            const rightBtn = { clicked: () => page.photoMenuChosen("rotateRight") }
            compare(stage.rotationDegrees, 0)
            compare(stage.rotationTurns, 0)

            rightBtn.clicked()
            compare(stage.rotationDegrees, 90)
            compare(stage.rotationTurns, 1)
            rightBtn.clicked()
            compare(stage.rotationDegrees, 180)
            compare(stage.rotationTurns, 2)
            leftBtn.clicked()
            compare(stage.rotationDegrees, 90)
            leftBtn.clicked()
            leftBtn.clicked()
            compare(stage.rotationDegrees, 270)
            compare(stage.rotationTurns, 3)

            // Moving to another photo resets rotation immediately without spinning back.
            page.stepViewer(1)
            compare(page.viewerId, "p1")
            compare(stage.rotationDegrees, 0)
            compare(stage.rotationTurns, 0)
            compare(stage.visualRotation, 0)
        }

        function test_rotate_shortcuts_turn_photo_and_disarm_delete() {
            page.openViewer(0)
            const stage = find(page, "stageImage")
            verify(stage !== null)
            page.forceActiveFocus()

            page.deleteViewed()
            verify(page.confirmViewerDelete)
            keyClick(Qt.Key_R, Qt.ControlModifier)
            verify(!page.confirmViewerDelete, "rotating disarms pending delete")
            compare(stage.rotationDegrees, 90)

            keyClick(Qt.Key_BracketRight)
            compare(stage.rotationDegrees, 180)

            keyClick(Qt.Key_L, Qt.ControlModifier)
            compare(stage.rotationDegrees, 90)

            keyClick(Qt.Key_BracketLeft)
            compare(stage.rotationDegrees, 0)

            // Closing the viewer resets rotation for the next open.
            keyClick(Qt.Key_BracketRight)
            compare(stage.rotationDegrees, 90)
            page.viewerIndex = -1
            compare(stage.rotationDegrees, 0)
            compare(stage.visualRotation, 0)
        }

        function test_rotate_controls_hide_and_shortcuts_ignore_videos() {
            Photos.setProperty(0, "isVideo", true)
            Photos.revision++
            page.openViewer(0)
            const stage = find(page, "stageImage")
            const menu = findChild(page, "photosContextMenu")
            find(page, "viewerMore").clicked()
            tryCompare(menu, "opened", true)
            verify(!menu.entries.some(e => e.key === "rotateLeft" || e.key === "rotateRight"))
            keyClick(Qt.Key_Escape)
            tryCompare(menu, "opened", false)
            verify(find(page, "viewerPlay").visible, "a video keeps its Play button")
            page.forceActiveFocus()
            keyClick(Qt.Key_R, Qt.ControlModifier)
            keyClick(Qt.Key_BracketRight)
            compare(stage.rotationDegrees, 0)
        }

        function test_rotate_fits_landscape_photo_and_preserves_zoom() {
            // 4x1 red PNG so paintedWidth >> paintedHeight in the 1000x700 viewer.
            const widePng = "data:image/png;base64,"
                + "iVBORw0KGgoAAAANSUhEUgAAAAQAAAABCAYAAAD5PA/NAAAAD0lEQVR4nGP4z8DwHxkDAEPNB/lfEPxcAAAAAElFTkSuQmCC"
            Photos.setProperty(0, "fullUrl", widePng)
            Photos.revision++
            page.openViewer(0)
            const stage = find(page, "stageImage")
            verify(stage !== null)
            tryCompare(stage, "status", Image.Ready, 2000)
            compare(stage.targetFitScale, 1)

            stage.rotateRight()
            compare(stage.rotationDegrees, 90)
            verify(stage.targetFitScale < 1, "rotated wide photo scales down to fit height")

            stage.zoomBy(2)
            compare(stage.zoom, 2)
            const zoomImg = find(stage, "zoomImage")
            verify(zoomImg !== null)
            // Pan vertically while rotated 90°, then rotate again to 180° and verify pan rotates with it.
            zoomImg.panY = 100
            zoomImg.clampPan()
            fuzzyCompare(stage.panY, 100, 0.01)

            stage.rotateRight()
            compare(stage.rotationDegrees, 180)
            compare(stage.targetFitScale, 1)
            compare(stage.zoom, 2)
            verify(stage.panX < -100, "pan follows clockwise rotation and rescales with fit")
            fuzzyCompare(stage.panY, 0, 0.01)

            stage.reset()
            compare(stage.zoom, 1)
            compare(stage.rotationDegrees, 0)
            compare(stage.panX, 0)
            compare(stage.panY, 0)
        }

        function test_save_and_copy_pass_viewer_rotation_only_when_rotated() {
            page.openViewer(0)
            const stage = find(page, "stageImage")
            const saveBtn = find(page, "viewerSave")
            const copyBtn = find(page, "viewerCopy")
            verify(stage !== null && saveBtn !== null && copyBtn !== null)

            saveBtn.clicked()
            compare(Photos.savedCalls.length, 1)
            compare(Photos.savedRotatedCalls.length, 0)
            copyBtn.clicked()
            compare(Photos.copiedCalls.length, 1)
            compare(Photos.copiedRotatedCalls.length, 0)

            stage.rotateRight()
            saveBtn.clicked()
            compare(Photos.savedRotatedCalls.length, 1)
            compare(Photos.savedRotatedCalls[0].id, "p0")
            compare(Photos.savedRotatedCalls[0].quarterTurns, 1)
            copyBtn.clicked()
            compare(Photos.copiedRotatedCalls.length, 1)
            compare(Photos.copiedRotatedCalls[0].id, "p0")
            compare(Photos.copiedRotatedCalls[0].quarterTurns, 1)

            // Rotating back to upright uses the normal unrotated save path.
            stage.rotateRight()
            stage.rotateRight()
            stage.rotateRight()
            compare(stage.rotationTurns, 0)
            saveBtn.clicked()
            compare(Photos.savedCalls.length, 2)
            compare(Photos.savedRotatedCalls.length, 1)
        }
    }
}
