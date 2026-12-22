// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Stands in for the Rust PhotoBackup in QML tests.
QtObject {
    function backUpAgain(device) {}
    function backUpNow(device) {}
    function chooseFolder(device, url) {}
    function openFolder(device) {}
    property string phones: "[]"
    function setEnabled(device, on) {}
    function setVideos(device, on) {}
}
