// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Stands in for the Rust PhonePicker in QML tests: nothing on the phone.
QtObject {
    property string busy: ""
    property string problem: ""
    property string crumbs: "[]"
    property string entries: "[]"
    property string photos: "[]"
    property string folder: ""
    property string filesStatus: ""
    property string photosStatus: ""
    property bool photosMore: false
    property bool photosLoadingOlder: false
    property int thumbRevision: 0
    property string picked: ""
    function open(device) {}
    function close() {}
    function loadPhotos() {}
    function loadOlderPhotos() {}
    function openFolder(path) {}
    function pickFile(path) {}
    function pickPhoto(id) {}
    function thumbUrl(id) { return "" }
}
