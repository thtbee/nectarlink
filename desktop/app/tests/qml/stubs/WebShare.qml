// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust WebShare (Share by QR code, #1229) in QML tests:
// tests set `state` and read what was called in `calls`.
QtObject {
    property string state: "{\"state\":\"idle\",\"problem\":\"\"}"
    property var calls: []
    function record(call) { calls = calls.concat([call]) }
    function start(urls, texts, receive) { record("start:" + urls.length + ":" + texts.length + ":" + receive) }
    function addFiles(urls) { record("add:" + urls.length) }
    function addText(text) { record("text:" + text) }
    function removeFile(id) { record("remove:" + id) }
    function extend() { record("extend") }
    function stop() { record("stop") }
    function restart() { record("restart") }
    function useAddress(index) { record("address:" + index) }
    function openReceived(id) { record("open:" + id) }
    function showReceived(id) { record("show:" + id) }
    function refresh() {}
}
