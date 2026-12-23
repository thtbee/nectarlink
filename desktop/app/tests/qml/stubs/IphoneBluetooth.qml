// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Stands in for the Rust IphoneBluetooth (an iPhone's Bluetooth bridge and
// its setup) in QML tests.
QtObject {
    property bool supported: true
    property string setup: "null"
    property int revision: 0
    property string shown: ""
    property bool phoneLink: false
    // By device: what `view` gives, as an object.
    property var views: ({})
    // What was asked for, in order.
    property var calls: []
    function did(what) { calls = calls.concat([what]) }
    function reset() { setup = "null"; shown = ""; phoneLink = false; views = {}; calls = []; revision++ }

    function view(device) { return views[device] ? JSON.stringify(views[device]) : "" }
    function open(device) { did("open:" + device); shown = device }
    function close() { did("close"); shown = "" }
    function look(device) { did("look:" + device) }
    function choose(address) { did("choose:" + address) }
    function answer(same) { did("answer:" + same) }
    function stopLooking() { did("stopLooking"); setup = "null" }
    function retry() { did("retry") }
    function remove(device) { did("remove:" + device) }
    function openSystemSettings() { did("systemSettings") }
    function openStartupSettings() { did("startupSettings") }
    function checkPhoneLink() {}
    function refresh() {}
}
