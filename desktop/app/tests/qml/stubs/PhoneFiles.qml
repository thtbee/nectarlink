// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust PhoneFiles model in QML tests: `fill(folder, rows)`
// lists a folder, and what the Files view asks for is kept to check.
QtObject {
    property string device: ""
    property string section: "photos"
    property string status: "idle"
    property bool refreshing: false
    property bool connected: true
    property bool canWrite: true
    property string folder: ""
    property string crumbs: "[]"
    property string places: "[]"
    property string rows: "[]"
    property int shown: 0
    property int total: 0
    property int hidden: 0
    property string sort: "name"
    property bool descending: false
    property string query: ""
    property bool showHidden: false
    property string job: ""
    property string jobName: ""
    property int jobFiles: 0
    property int jobFilesDone: 0
    property real jobBytes: 0
    property real jobBytesDone: 0
    property bool jobWaiting: false
    property int untrashable: 0
    property string pathProblem: ""
    property int thumbRevision: 0
    // The paths whose copies are here to drag out, as JSON.
    property string dragReady: "[]"

    // What was asked.
    property var opened: []
    property int hides: 0
    property var folders: []
    property var files: []
    property var saved: []
    property var uploaded: []
    property var deleted: []
    property bool deletedForGood: false
    property var renamed: []
    property var madeFolders: []
    property var sorts: []
    property int stops: 0
    property int refreshes: 0
    property var paths: []
    property var moved: []
    property int pathProblemsCleared: 0
    property var thumbs: ({})
    property var neededThumbs: []
    property var droppedThumbs: []
    property var prepared: []
    property var drags: []
    // What startDrag answers: whether they were dropped somewhere.
    property bool dropReply: true
    // What rename and newFolder answer ("" goes ahead).
    property string nameReply: ""
    // What goToPath answers ("" goes ahead).
    property string pathReply: ""

    function reset() {
        device = ""; section = "photos"; status = "idle"; refreshing = false; connected = true
        canWrite = true; folder = ""; crumbs = "[]"; places = "[]"; rows = "[]"
        shown = 0; total = 0; hidden = 0; sort = "name"; descending = false; query = ""; showHidden = false
        job = ""; jobName = ""; jobFiles = 0; jobFilesDone = 0; jobBytes = 0; jobBytesDone = 0; jobWaiting = false; untrashable = 0
        pathProblem = ""; paths = []; moved = []; pathProblemsCleared = 0; pathReply = ""
        thumbRevision = 0; thumbs = ({}); neededThumbs = []; droppedThumbs = []
        dragReady = "[]"; prepared = []; drags = []; dropReply = true
        opened = []; hides = 0; folders = []; files = []; saved = []; uploaded = []; deleted = []
        deletedForGood = false; renamed = []; madeFolders = []; sorts = []; stops = 0; refreshes = 0; nameReply = ""
    }

    // Lists `list` (rows as the Rust model makes them) as the folder `path`.
    function fill(path, list) {
        const crumbList = [{ name: "", path: "" }]
        let at = ""
        const parts = path.split("/").filter(p => p.length > 0)
        for (let i = 0; i < parts.length; i++) {
            at = at.length > 0 ? at + "/" + parts[i] : parts[i]
            crumbList.push({ name: parts[i], path: at })
        }
        folder = path
        crumbs = JSON.stringify(crumbList)
        places = JSON.stringify([{ name: "", path: "" }, { name: "Download", path: "Download" }])
        status = "ready"
        shown = list.length
        total = list.length + hidden
        rows = JSON.stringify(list)
    }
    function row(name, isDir, media) {
        const path = folder.length > 0 ? folder + "/" + name : name
        return {
            name: name, path: path, isDir: isDir, kind: isDir ? "folder" : (media ? "image" : "document"),
            size: isDir ? 0 : 2048, sizeText: isDir ? "" : "2 KB", modified: 1700000000000,
            media: !isDir && media, runsCode: false
        }
    }

    function open(id) { device = id; opened = opened.concat([id]) }
    function hide() { hides++ }
    function openFolder(path) { folders = folders.concat([path]) }
    function refresh() { refreshes++ }
    function goToPath(text) {
        if (pathReply.length === 0) paths = paths.concat([text])
        return pathReply
    }
    function clearPathProblem() { pathProblem = ""; pathProblemsCleared++ }
    function moveItems(list) { moved = moved.concat([list]) }
    function sortBy(key) { sorts = sorts.concat([key]) }
    function search(text) { query = text }
    function revealHidden(show) { showHidden = show }
    function openFile(path) { files = files.concat([path]) }
    function saveItems(paths, folderUrl) { saved = saved.concat([{ paths: paths, folder: folderUrl }]) }
    function upload(urls) { uploaded = uploaded.concat(urls) }
    function rename(path, name) {
        if (nameReply.length === 0) renamed = renamed.concat([{ path: path, name: name }])
        return nameReply
    }
    function newFolderName() { return "New folder" }
    function newFolder(name) {
        if (nameReply.length === 0) madeFolders = madeFolders.concat([name])
        return nameReply
    }
    function deleteItems(paths, forGood) {
        deleted = paths
        deletedForGood = forGood
    }
    function deleteUntrashable() { untrashable = 0 }
    function keepUntrashable() { untrashable = 0 }
    function stop() { stops++ }
    function thumbFor(path) { return thumbs[path] || "" }
    function needThumb(path) {
        if (thumbs[path]) return thumbs[path]
        neededThumbs = neededThumbs.concat([path])
        return ""
    }
    function dropThumb(path) { droppedThumbs = droppedThumbs.concat([path]) }
    function prepareDrag(paths) { prepared = prepared.concat([paths]) }
    function startDrag(paths) {
        drags = drags.concat([paths])
        return dropReply
    }
    function giveThumb(path, url) {
        const next = Object.assign({}, thumbs)
        next[path] = url
        thumbs = next
        thumbRevision++
    }
}
