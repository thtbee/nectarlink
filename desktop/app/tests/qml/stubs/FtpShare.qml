// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Stands in for the Rust FtpShare (LAN FTP/FTPS folder sharing, #1362) in QML tests.
QtObject {
    property string state: JSON.stringify({
        running: false,
        starting: false,
        problem: "",
        endedReason: "",
        requireTls: true,
        onlyPairedIps: true,
        folders: [],
        urls: [],
        url: "",
        host: "",
        port: 2121,
        passiveStart: 53330,
        passiveEnd: 53345,
        username: "",
        password: "",
        certFingerprint: "",
        certFingerprintFormatted: "",
        address: 0,
        qrPath: "",
        qrSize: 0,
        keptOut: false,
        activeConnections: 0,
        tlsReuseRejected: false
    })
    property var calls: []
    function record(call) { calls = calls.concat([call]) }
    function start() { record("start") }
    function stop() { record("stop") }
    function rotateCredentials() { record("rotate") }
    function useAddress(index) { record("address:" + index) }
    function addFolder(url) { record("add:" + url) }
    function removeFolder(index) { record("remove:" + index) }
    function setFolderWritable(index, writable) { record("writable:" + index + ":" + writable) }
    function setRequireTls(on) { record("tls:" + on) }
    function setOnlyPairedIps(on) { record("paired:" + on) }
    function refresh() {}
}
