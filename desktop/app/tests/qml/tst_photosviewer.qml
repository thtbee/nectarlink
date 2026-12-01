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

    TestCase {
        name: "PhotosViewer"
        when: windowShown

        function init() {
            Photos.fill(3)
            page.clearSelection()
            page.viewerIndex = -1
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
    }
}
