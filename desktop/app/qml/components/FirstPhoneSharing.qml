// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// What setup's "What's shared" turned off before a phone was there: kept, and
// applied to the first phone that pairs. Only what's on by default can be
// turned off this way; access that starts off waits for the phone itself.
QtObject {
    id: sharing
    readonly property var names: ["notifications", "clipboard", "files", "media", "messages", "calls"]
    readonly property var off: Preferences.firstPhoneOff.split(",").filter(n => names.indexOf(n) >= 0)

    function isOn(name) { return off.indexOf(name) < 0 }
    function set(name, on) {
        if (names.indexOf(name) < 0)
            return
        const rest = off.filter(n => n !== name)
        Preferences.firstPhoneOff = (on ? rest : rest.concat([name])).join(",")
    }
    // The first phone or tablet (another PC keeps the choices waiting).
    function applyTo() {
        if (off.length === 0)
            return
        for (let i = 0; i < DeviceList.count; i++) {
            const kind = DeviceList.roleAt(i, "kind")
            if (kind !== "phone" && kind !== "tablet")
                continue
            const id = DeviceList.deviceIdAt(i)
            const chosen = off
            Preferences.firstPhoneOff = ""
            for (const name of chosen)
                AppController.setDeviceToggle(id, name, false)
            return
        }
    }

    readonly property Connections _devices: Connections {
        target: DeviceList
        function onCountChanged() { sharing.applyTo() }
    }
}
