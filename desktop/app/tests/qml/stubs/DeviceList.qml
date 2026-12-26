// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust DeviceList in QML tests.
ListModel {
    property int revision: 0

    function rowOf(deviceId) {
        for (let i = 0; i < count; i++) {
            if (get(i).deviceId === deviceId)
                return i
        }
        return -1
    }

    function deviceIdAt(index) {
        return index >= 0 && index < count ? String(get(index).deviceId || "") : ""
    }

    function deviceNameAt(index) {
        return index >= 0 && index < count ? String(get(index).name || "") : ""
    }

    function roleAt(index, role) {
        return index >= 0 && index < count ? get(index)[role] : undefined
    }
}
