// SPDX-License-Identifier: GPL-3.0-or-later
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

    SignalSpy { id: reads; target: Photos; signalName: "idRead" }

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

        function test_thumbnail_change_skips_day_scan_without_selection() {
            reads.clear()
            Photos.revision++
            compare(reads.count, 0)
            page.toggleDay(0)
            verify(reads.count > 0)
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
            viewerBtn.clicked()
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
    }
}
