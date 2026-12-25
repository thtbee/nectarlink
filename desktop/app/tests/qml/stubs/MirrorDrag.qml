// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust MirrorDrag in QML tests: the tray's lists and
// states are set by the test, and every call is kept.
QtObject {
    property string windowKey: ""
    property string photosStatus: "ready"
    property string filesStatus: "ready"
    property string photos: "[]"
    property string files: "[]"
    property string shared: "[]"
    property string thumbs: "{}"
    property string states: "{}"
    property string arrivals: "{}"
    property string problem: ""
    property var calls: []
    // What startDrag answers: whether the file was dropped somewhere.
    property bool dropAccepted: true
    // Runs while the drag is under way, to see the tray then.
    property var duringDrag: null

    function reset() {
        windowKey = ""
        photosStatus = "ready"
        filesStatus = "ready"
        photos = "[]"
        files = "[]"
        shared = "[]"
        thumbs = "{}"
        states = "{}"
        arrivals = "{}"
        problem = ""
        calls = []
        dropAccepted = true
        duringDrag = null
    }
    function called(name, arg) { calls = calls.concat([name + ":" + arg]) }

    function open(key) { windowKey = key; called("open", key) }
    function close(key) { if (windowKey === key) windowKey = ""; called("close", key) }
    function reload() { called("reload", "") }
    function prepare(key) { called("prepare", key) }
    function prefetch(key) { called("prefetch", key) }
    function cancel(key) { called("cancel", key) }
    function startDrag(key) {
        called("startDrag", key)
        if (duringDrag)
            duringDrag()
        return dropAccepted
    }
    function dismissArrival(device) { arrivals = "{}"; called("dismissArrival", device) }
}
