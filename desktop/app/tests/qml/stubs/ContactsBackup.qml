// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Stands in for the Rust ContactsBackup in QML tests.
QtObject {
    property string phones: "[]"
    property var calls: []
    function backUpNow(device) { calls = calls.concat("now:" + device) }
    function showFile(device) { calls = calls.concat("show:" + device) }
}
