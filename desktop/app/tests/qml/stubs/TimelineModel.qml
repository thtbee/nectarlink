// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust TimelineModel in QML tests: tests append its rows.
ListModel {
    property bool pageActive: false
    property bool hasAny: false
    property bool hasMore: false
    property string searchQuery: ""
    property string kindFilter: ""
    property string deviceFilter: ""
    function clearAll() {}
    function loadMore() {}
    function removeEntry(id) {}
    function openEntry(id) {}
    function revealEntry(id) {}
    function copyEntry(id) {}
    function sendAgain(id, deviceId) {}
}
