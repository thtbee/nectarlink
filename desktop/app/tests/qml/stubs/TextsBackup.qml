// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust TextsBackup in QML tests.
QtObject {
    function backUpNow(device) {}
    function deleteBackup(device) {}
    function exportTo(device, url) {}
    function suggestedFile(device, date) { return "file:///Phone texts and calls " + date + ".json" }
    property string phones: "[]"
}
