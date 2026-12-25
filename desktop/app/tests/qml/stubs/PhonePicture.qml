// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust PhonePicture in QML tests: `pictures` and
// `statuses` map device IDs to what `source` and `status` answer, and the
// files picked are kept in `picked`.
QtObject {
    property int revision: 0
    property string custom: ""
    property bool busy: false
    property string problem: ""
    property var pictures: ({})
    property var statuses: ({})
    property var picked: []

    function source(deviceId) {
        return pictures[deviceId] || ""
    }

    function status(deviceId) {
        return statuses[deviceId] || ""
    }

    function pickCustom(url) {
        picked = picked.concat([url])
    }

    function clearProblem() {
        problem = ""
    }
}
