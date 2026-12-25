// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust PhonePicker model in QML tests. Its folder listing
// is what the tests drive (the Synced folders sheet's phone browser, #1358):
// `fill(path, names)` lists the folders in `path`, and what was asked is kept
// to check. The photos and picks are there so the Messages picker loads.
QtObject {
    property string device: ""
    property string photosStatus: "idle"
    property string photos: "[]"
    property bool photosMore: false
    property bool photosLoadingOlder: false
    property int thumbRevision: 0
    property string busy: ""
    property string problem: ""
    property int picked: 0
    property string filesStatus: "idle"
    property string folder: ""
    property string crumbs: "[]"
    property string entries: "[]"
    property string folders: "[]"

    // What was asked.
    property var opened: []
    property int closes: 0
    property var listed: []

    function reset() {
        device = ""; filesStatus = "idle"; folder = ""; crumbs = "[]"; entries = "[]"; folders = "[]"
        opened = []; closes = 0; listed = []
    }

    // Lists `names` as the folders in `path`.
    function fill(path, names) {
        const crumbList = [{ name: "", path: "" }]
        let at = ""
        const parts = path.split("/").filter(p => p.length > 0)
        for (let i = 0; i < parts.length; i++) {
            at = at.length > 0 ? at + "/" + parts[i] : parts[i]
            crumbList.push({ name: parts[i], path: at })
        }
        folder = path
        crumbs = JSON.stringify(crumbList)
        folders = JSON.stringify(names.map(n => ({ name: n, path: path.length > 0 ? path + "/" + n : n })))
        filesStatus = "ready"
    }

    function open(id) {
        device = id
        filesStatus = "idle"
        opened = opened.concat([id])
    }
    function close() { closes++ }
    function loadPhotos() {}
    function loadOlderPhotos() {}
    function thumbUrl(id) { return "" }
    function pickPhoto(id) {}
    function pickFile(path) {}
    function openFolder(path) {
        folder = path
        filesStatus = "loading"
        listed = listed.concat([path])
    }
}
