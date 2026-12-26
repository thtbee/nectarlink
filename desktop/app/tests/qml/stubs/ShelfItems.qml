// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust ShelfItems in QML tests. Tests set what the Shelf
// shows with setShelf(), as the shelfItems JSON had it: { hasDevice,
// deviceId, deviceName, deviceIsPc, online, devices, latestPhoto,
// latestScreenshot, currentClip, recentFiles }. shelf() gives it back, to
// change and set again.
ListModel {
    property int revision: 0
    property bool hasDevice: false
    property string deviceId: ""
    property string deviceName: ""
    property bool deviceIsPc: false
    property bool online: false
    property var devices: []
    property var latestPhoto: undefined
    property var latestScreenshot: undefined
    property var currentClip: undefined

    // A copy, so the Shelf's bindings see a new value.
    function copy(value) {
        return value === null || value === undefined ? undefined : JSON.parse(JSON.stringify(value))
    }

    function setShelf(shelf) {
        hasDevice = Boolean(shelf.hasDevice)
        deviceId = String(shelf.deviceId || "")
        deviceName = String(shelf.deviceName || "")
        deviceIsPc = Boolean(shelf.deviceIsPc)
        online = Boolean(shelf.online)
        devices = copy(shelf.devices) || []
        latestPhoto = copy(shelf.latestPhoto)
        latestScreenshot = copy(shelf.latestScreenshot)
        currentClip = copy(shelf.currentClip)
        clear()
        for (const f of (shelf.recentFiles || [])) {
            append({
                name: String(f.name || ""),
                path: String(f.path || ""),
                size: Number(f.size || 0),
                deviceName: String(f.deviceName || "")
            })
        }
        revision++
    }

    function shelf() {
        return {
            hasDevice: hasDevice, deviceId: deviceId, deviceName: deviceName, deviceIsPc: deviceIsPc,
            online: online, devices: copy(devices) || [], latestPhoto: copy(latestPhoto) || null,
            latestScreenshot: copy(latestScreenshot) || null, currentClip: copy(currentClip) || null,
            recentFiles: items()
        }
    }

    function items() {
        const out = []
        for (let i = 0; i < count; i++) {
            const r = get(i)
            out.push({ name: r.name, path: r.path, size: r.size, deviceName: r.deviceName })
        }
        return out
    }
}
