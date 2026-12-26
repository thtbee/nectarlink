// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust Photos model in QML tests: `fill(n)` loads n photos,
// one row each, and what the page deletes is kept in `deleted`.
ListModel {
    id: photos
    property int revision: 0
    property bool saving: false
    property string status: "ready"
    readonly property int photoCount: count
    property bool more: false
    property bool loadingOlder: false
    property string album: ""
    property string albums: "[]"
    property string saveFolder: ""
    property bool limited: false
    property string busyItem: ""
    // The photo here to drag out, and what was asked for and dragged.
    property string dragReady: ""
    property var prepared: []
    property var dragged: []
    property string downloadProgress: "{}"
    property var deleted: []
    property var savedCalls: []
    property var savedRotatedCalls: []
    property var copiedCalls: []
    property var copiedRotatedCalls: []
    property int dismissedCount: 0
    property int showFilesCount: 0

    function fill(n) {
        clear()
        deleted = []
        savedCalls = []
        savedRotatedCalls = []
        copiedCalls = []
        copiedRotatedCalls = []
        for (let i = 0; i < n; i++) {
            append({
                kind: "photo", itemId: "p" + i, name: "IMG_" + i + ".jpg",
                date: 1700000000000 - i * 1000, prevDate: i === 0 ? 0 : 1700000000000 - (i - 1) * 1000,
                size: 1000, itemWidth: 100, itemHeight: 100, duration: 0, isVideo: false,
                album: "", thumb: "", fullUrl: ""
            })
        }
        revision++
    }
    // As the phone confirms a delete: the photo leaves the grid.
    function removeId(id) {
        const row = rowOf(id)
        if (row >= 0) {
            remove(row)
            revision++
        }
    }

    function itemAt(row) {
        if (row < 0 || row >= count)
            return "null"
        const e = get(row)
        return JSON.stringify({
            id: e.itemId, name: e.name, date: e.date, prevDate: e.prevDate, size: e.size,
            width: e.itemWidth, height: e.itemHeight, duration: e.duration, isVideo: e.isVideo,
            album: e.album, thumb: e.thumb, fullUrl: e.fullUrl
        })
    }
    // How often an id was read, in an object: a signal's spy counting inside
    // a binding would make the binding depend on that count.
    readonly property var reads: ({ count: 0 })
    function idAt(row) {
        reads.count++
        return row >= 0 && row < count ? get(row).itemId : ""
    }
    function dateAt(row) { return row >= 0 && row < count ? get(row).date : 0 }
    function step(row, delta) {
        const r = row + delta
        return r >= 0 && r < count ? r : -1
    }
    function ordinal(row) { return row + 1 }
    function rowOf(id) {
        for (let i = 0; i < count; i++) {
            if (get(i).itemId === id)
                return i
        }
        return -1
    }
    function deleteItems(ids) { deleted = deleted.concat(ids) }

    function open(device) {}
    function refresh() {}
    function loadOlder() {}
    function ensureFull(id) {}
    function ensureShown(id) {}
    function setColumns(columns) {}
    function selectAlbum(id) {}
    function saveItems(ids, folder) { savedCalls = savedCalls.concat([{ ids: ids, folder: folder }]) }
    function saveRotated(id, folder, quarterTurns) {
        savedRotatedCalls = savedRotatedCalls.concat([{ id: id, folder: folder, quarterTurns: quarterTurns }])
    }
    property var savedAsJpeg: []
    function saveItemsAsJpeg(ids, folder) { savedAsJpeg = savedAsJpeg.concat([ids]) }
    property int waitingSavesCancelled: 0
    function cancelWaitingSave() { waitingSavesCancelled++ }
    function shareItems(ids) {}
    function copyItems(ids) { copiedCalls = copiedCalls.concat([ids]) }
    function copyRotated(id, quarterTurns) {
        copiedRotatedCalls = copiedRotatedCalls.concat([{ id: id, quarterTurns: quarterTurns }])
    }
    property var movedCalls: []
    function moveItems(ids, phone, quarterTurns) {
        movedCalls = movedCalls.concat([{ ids: ids, turns: quarterTurns }])
        return true
    }
    function selectionLimit() { return 500 }
    property var opened: []
    function openItem(id) { opened = opened.concat([id]) }
    function chooseSaveFolder(folder) {}
    function dismissDownload() {
        dismissedCount++
        downloadProgress = "{}"
    }
    function showDownloadedFiles() {
        showFilesCount++
    }
    function needThumb(id) {}
    function dropThumb(id) {}
    function prepareDrag(id) { prepared = prepared.concat([id]) }
    function startDrag(id) {
        dragged = dragged.concat([id])
        return true
    }
}
