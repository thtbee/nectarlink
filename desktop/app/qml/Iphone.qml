// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick
import app.nectarlink

// What's different about an iPhone, in one place: which devices are one,
// when it's asleep, and the words for what it can't do. iOS allows an app
// less than Android does, and some of it comes later; the core sorts every
// feature (docs/architecture/capabilities.md, "iPhone") and this says so.
// `state` is always what AppController.featureState() gives.
QtObject {
    id: iphone

    readonly property string os: "ios"

    // One role of a paired device, read again whenever a device changes.
    function role(deviceId, name) {
        if (!deviceId || DeviceList.revision < 0)
            return undefined
        const row = DeviceList.rowOf(deviceId)
        return row >= 0 ? DeviceList.roleAt(row, name) : undefined
    }
    function is(deviceId) {
        return role(deviceId, "os") === os
    }

    // ---- Asleep: iOS suspends the app whenever it isn't open ----

    function asleep(deviceId) {
        return Boolean(role(deviceId, "asleep"))
    }
    readonly property string asleepWord: qsTr("Asleep")
    // What a list says of a device that isn't connected: `word`, or "Asleep".
    function awayWord(deviceId, word) {
        return asleep(deviceId) ? asleepWord : word
    }
    // The line under a card that says "Asleep".
    function asleepNote(kind, deviceId) {
        if (deviceId && wakes(deviceId))
            return qsTr("Wakes when you send it something.")
        return kind === "tablet" ? qsTr("Connects when you open NectarLink on your iPad.")
                                 : qsTr("Connects when you open NectarLink on your iPhone.")
    }
    function asleepTitle(name) {
        return qsTr("%1 is asleep").arg(name)
    }

    // What to do about it, on a page that needs the device awake.
    function wakeHint(name) {
        return qsTr("Open NectarLink on %1 to go on.").arg(name)
    }

    // ---- The doorbell: this PC wakes its app over Bluetooth ----

    // How it stands (crate::doorbell::view), or null for a device without one.
    function doorbell(deviceId) {
        void IphoneBluetooth.revision
        try { return JSON.parse(IphoneBluetooth.doorbell(deviceId || "") || "null") } catch (e) { return null }
    }
    // It can be woken: it's set up. Whether it's in range shows when it's tried.
    function canWake(deviceId) {
        const d = doorbell(deviceId)
        return d !== null && d.set
    }
    // It's in range too, so what's sent wakes it.
    function wakes(deviceId) {
        const d = doorbell(deviceId)
        return d !== null && d.set && d.status === "near"
    }
    function waking(deviceId) {
        const d = doorbell(deviceId)
        return d !== null && d.waking
    }
    // How it stands, in a sentence for its row.
    function doorbellWords(deviceId) {
        const d = doorbell(deviceId)
        if (!d || !d.set)
            return qsTr("What you send arrives with its app closed. Turn it on in NectarLink on the iPhone, on this PC's page.")
        switch (d.status) {
        case "near": return qsTr("On. The iPhone is in range.")
        case "bluetoothOff": return qsTr("On, but this PC's Bluetooth is off.")
        case "noBluetooth": return qsTr("On, but this PC can't be reached over Bluetooth now.")
        }
        return qsTr("On. The iPhone isn't in range now.")
    }

    // ---- Over Bluetooth: what it gives with no app open ----

    // It isn't set up yet, or something is in the way: its page says what.
    function needsBluetooth(state) {
        return Boolean(state) && state.state === "locked" && state.action === "setUpBluetooth"
    }
    // Opens that page for `deviceId` if it's an iPhone, else for the first one.
    function openBluetooth(deviceId) {
        const ids = [deviceId || ""]
        for (let i = 0; i < DeviceList.count; i++)
            ids.push(DeviceList.deviceIdAt(i))
        const id = ids.find(d => is(d))
        if (id)
            IphoneBluetooth.open(id)
    }
    // What IphoneBluetooth.view says, or null when it isn't set up.
    function bluetooth(deviceId) {
        void IphoneBluetooth.revision
        try { return JSON.parse(IphoneBluetooth.view(deviceId) || "null") } catch (e) { return null }
    }
    // Connected that way now, with its app open or not: its battery level is current.
    function onBluetooth(deviceId) {
        const b = bluetooth(deviceId)
        return b !== null && (b.status === "connected" || b.status === "noNotifications")
    }
    // How it stands, in a few words for a row.
    function bluetoothWords(deviceId) {
        const b = bluetooth(deviceId)
        if (!b)
            return qsTr("Its notifications, calls and music here, without opening NectarLink on it.")
        switch (b.status) {
        case "connected":
            return b.notifications === "blocked" || !(b.worked || b.heard) ? qsTr("Connected. One more step on the iPhone.")
                                                                           : qsTr("Connected.")
        case "away": return qsTr("Not in range. It connects by itself.")
        case "bluetoothOff": case "noBluetooth": return qsTr("This PC's Bluetooth is off or missing.")
        case "notPaired": case "noNotifications": return qsTr("It has to be paired again.")
        }
        return qsTr("Connecting.")
    }

    // ---- What it can't do ----

    // iOS lets no app do it.
    function never(state) {
        return Boolean(state) && state.state === "unsupported" && state.reason === "iphone"
    }
    // The app for iPhone doesn't do it yet.
    function later(state) {
        return Boolean(state) && state.state === "unsupported" && state.reason === "iphoneLater"
    }
    // Neither has anything to press: Home, the rail and menus leave it out.
    function out(state) {
        return never(state) || later(state)
    }
    // Short, for a chip.
    function label(state) {
        return never(state) ? qsTr("Not on iPhone") : later(state) ? qsTr("Not on iPhone yet") : ""
    }
    // A sentence, for a page's title.
    function title(state) {
        return never(state) ? qsTr("iPhone doesn't allow this") : later(state) ? qsTr("Not on iPhone yet") : ""
    }
    // The sentence with why, for a row or a tip.
    function words(state, feature) {
        if (later(state))
            return qsTr("Not on iPhone yet.")
        if (!never(state))
            return ""
        const reason = why(feature || state.feature || "")
        return reason.length > 0 ? qsTr("iPhone doesn't allow this.") + " " + reason : qsTr("iPhone doesn't allow this.")
    }
    // One line why iOS allows no app the feature.
    function why(feature) {
        const f = String(feature || "")
        if (f.indexOf("toggles.") === 0)
            return qsTr("Only you can change these settings, on the iPhone.")
        if (f.indexOf("notifications.") === 0)
            return qsTr("No app there may read or answer another app's notifications.")
        if (f.indexOf("messages.") === 0)
            return qsTr("No app there may read your texts.")
        if (f.indexOf("calls.") === 0)
            return qsTr("No app there may take a call's sound.")
        if (f.indexOf("mirroring.sound") === 0)
            return qsTr("No app there may pass on another app's sound.")
        if (f === "mirroring.control" || f === "mirroring.key_mapping")
            return qsTr("No app there may tap or type for you.")
        if (f.indexOf("mirroring.app_") === 0)
            return qsTr("No app there may open or manage other apps.")
        return ""
    }

    // The app's pages an iPhone may have nothing for, by the features that give
    // each something to show.
    readonly property var pageFeatures: ({
        messages: ["messages.sms"], calls: ["calls.log", "contacts.read"], photos: ["files.recent_photos"],
        apps: ["mirroring.app_windows"]
    })
    // Those of `deviceId`, and Notifications when no paired phone has any.
    function emptyPages(deviceId) {
        const list = []
        if (AppController.capsRevision < 0 || DeviceList.revision < 0)
            return list
        for (const page in pageFeatures) {
            if (is(deviceId) && pageFeatures[page].every(f => out(AppController.featureState(deviceId, f))))
                list.push(page)
        }
        let phones = 0
        for (let i = 0; i < DeviceList.count; i++) {
            const kind = DeviceList.roleAt(i, "kind")
            if (kind === "desktop" || kind === "laptop" || kind === "server")
                continue
            phones++
            if (!out(AppController.featureState(DeviceList.deviceIdAt(i), "notifications.mirror")))
                return list
        }
        if (phones > 0)
            list.push("notifications")
        return list
    }

    // ---- Its picture ----

    // The models with a notch; the others without a Home button have the
    // Dynamic Island. iOS tells an app neither.
    readonly property var notched: /^iPhone(12,[135]|13,[1-4]|14,[234578]|17,5)$/
    // The screen Home draws for an iPhone: what it said about itself, with
    // the corners and the camera filled in.
    function screen(data, model, kind) {
        if (kind === "tablet")
            return data
        const s = Object.assign({ aspect: 0.461 }, data || {})
        // An iPhone SE has square corners and no camera in its screen.
        if (s.aspect >= 0.5)
            return s
        if (!s.corners)
            s.corners = { tl: 0.15, tr: 0.15, br: 0.15, bl: 0.15 }
        if (!(s.cutouts && s.cutouts.length > 0) && !s.cutout_path)
            s.cutouts = [notched.test(String(model || ""))
                ? { x: 0.23, y: 0, w: 0.54, h: 0.036 } : { x: 0.34, y: 0.014, w: 0.32, h: 0.043 }]
        return s
    }
}
