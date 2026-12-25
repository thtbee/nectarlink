// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Photos copy progress card (#1342): stays visible when copying finishes,
// shows "Copied N photos" and a "Show files" button, and closes only when
// the user clicks Close.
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
        if (!item)
            return null
        if (item.objectName === name)
            return item
        const kids = item.children || []
        for (let i = 0; i < kids.length; i++) {
            const found = find(kids[i], name)
            if (found)
                return found
        }
        return null
    }

    TestCase {
        name: "PhotosCopyProgress"
        when: windowShown

        property bool savedReduceMotion: false
        function initTestCase() { savedReduceMotion = Appearance.reduceMotion }
        function cleanupTestCase() { Appearance.reduceMotion = savedReduceMotion }

        function init() {
            Appearance.reduceMotion = true
            Photos.fill(3)
            Photos.saving = false
            Photos.downloadProgress = "{}"
            Photos.dismissedCount = 0
            Photos.showFilesCount = 0
            page.active = true
            PhoneFiles.section = "photos"
        }

        function test_stays_open_after_copy_shows_count_and_show_files_until_closed() {
            const card = find(page, "photoTransferCard")
            verify(card !== null)
            verify(!card.visible)

            // Active copy shows progress while saving.
            Photos.saving = true
            Photos.downloadProgress = JSON.stringify({
                device: "phone",
                id: "tx-1",
                folder: "Downloads\\Nectarlink",
                batch: 1,
                batches: 1,
                completed: 0,
                total: 3,
                moving: false,
                queued: 0,
                done: false
            })
            verify(card.visible)
            const title = find(page, "photoTransferTitle")
            const showBtn = find(page, "showDownloadedFilesButton")
            const closeBtn = find(page, "closeTransferCard")
            verify(title !== null)
            verify(showBtn !== null)
            verify(closeBtn !== null)
            compare(title.text, "Saving 3 items")
            verify(!showBtn.visible)
            verify(!closeBtn.visible)

            // Copying finishes: Photos.saving turns false, card stays visible with
            // "Copied 3 photos", "Show files", and Close.
            Photos.saving = false
            Photos.downloadProgress = JSON.stringify({
                device: "phone",
                id: "",
                folder: "Downloads\\Nectarlink",
                batch: 1,
                batches: 1,
                completed: 3,
                total: 3,
                moving: false,
                queued: 0,
                done: true,
                stopped: false,
                statusText: "",
                canShowFiles: true
            })
            verify(card.visible)
            compare(title.text, "Copied 3 photos")
            verify(showBtn.visible)
            verify(closeBtn.visible)

            // Clicking "Show files" invokes Photos.showDownloadedFiles() without closing the card.
            // The card grows to fit its new rows first; a click before that misses.
            waitForRendering(card, 500)
            tryVerify(() => showBtn.width > 0
                && showBtn.mapToItem(card, 0, showBtn.height).y <= card.height)
            mouseClick(showBtn)
            compare(Photos.showFilesCount, 1)
            verify(card.visible)

            // Clicking Close dismisses the card.
            mouseClick(closeBtn)
            compare(Photos.dismissedCount, 1)
            verify(!card.visible)
        }

        function test_singular_and_stopped_states() {
            const card = find(page, "photoTransferCard")
            const title = find(page, "photoTransferTitle")
            const status = find(page, "photoTransferStatus")
            const showBtn = find(page, "showDownloadedFilesButton")

            Photos.downloadProgress = JSON.stringify({
                device: "phone",
                id: "",
                folder: "Pictures",
                batch: 1,
                batches: 1,
                completed: 1,
                total: 1,
                moving: false,
                queued: 0,
                done: true,
                stopped: false,
                statusText: "",
                canShowFiles: true
            })
            verify(card.visible)
            compare(title.text, "Copied 1 photo")
            verify(!status.visible)
            verify(showBtn.visible)

            Photos.downloadProgress = JSON.stringify({
                device: "phone",
                id: "",
                folder: "Pictures",
                batch: 1,
                batches: 1,
                completed: 0,
                total: 2,
                moving: false,
                queued: 0,
                done: true,
                stopped: true,
                statusText: "0 saved · 2 failed to save · 0 not fetched",
                canShowFiles: false
            })
            verify(card.visible)
            compare(title.text, "Copy stopped")
            verify(status.visible)
            verify(!showBtn.visible)
        }
    }
}
