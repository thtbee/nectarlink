// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Stands in for the Rust Mirror bridge in QML tests.
QtObject {
    property var startedApps: []

    function reset() {
        startedApps = []
    }

    function startApp(device, app, label) {
        startedApps = startedApps.concat([{ device: device, app: app, label: label }])
    }
}
