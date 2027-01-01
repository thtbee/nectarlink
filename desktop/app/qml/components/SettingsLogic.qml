// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// What Settings shows about each feature on each device (#293), read from
// the capability matrix the core computes (docs/architecture/capabilities.md)
// so the device cards, the section chips and Permissions never disagree.
// One per Settings page.
Item {
    id: logic
    visible: false

    // The paired devices, as { id, name, role, kind, online, asleep, os, proximity,
    // awayControl }; role is "phone", "tablet" or "pc"; proximity is what the
    // phone says about being near this PC (#862), or "". A new list when any
    // of it changes, so lists of cards key their delegates by ID (`device()`
    // reads the rest) and keep them, and their switches, as it changes.
    property var devices: []
    // Their IDs, in order: a string, so it changes only when a device comes
    // or goes. The model for lists of device cards.
    readonly property string deviceIds: devices.map(d => d.id).join(",")
    // Asks sent this run, by "<device>|<what>", so a device card says
    // "Sent. Finish on Pixel 9." until what was asked for arrives.
    property var asked: ({})
    // Bumped by anything that changes what the matrix says.
    readonly property int revision: AppController.capsRevision + (AppController.togglesRevision || 0)

    // Whether this PC's mouse can go over the edge of its screen to another device.
    readonly property bool sendsMouse: AppController.sendsMouse()

    // A device's role in a pair, from its kind, or its OS when the kind is unknown.
    function roleOf(kind, os) {
        if (kind === "phone") return "phone"
        if (kind === "tablet") return "tablet"
        if (kind === "desktop" || kind === "laptop" || kind === "server") return "pc"
        if (os === "android" || os === "ios") return "phone"
        if (os === "windows" || os === "macos" || os === "linux") return "pc"
        return "phone"
    }

    function permissionName(id) {
        switch (id) {
        case "notification_access": return qsTr("Notification access")
        case "dnd_access": return qsTr("Do Not Disturb access")
        case "write_settings": return qsTr("Modify system settings")
        case "sms": return qsTr("SMS")
        case "phone": return qsTr("Phone")
        case "contacts": return qsTr("Contacts")
        case "photos": return qsTr("Photos and videos")
        case "storage": return qsTr("Storage")
        case "camera": return qsTr("Camera")
        case "microphone": return qsTr("Microphone")
        }
        return id
    }

    function powerName(level) {
        switch (level) {
        case "elevated": return qsTr("Elevated")
        case "assist": return qsTr("Assist")
        case "basic": return qsTr("Standard")
        }
        return ""
    }

    // What the other device's own switch for this PC is called there.
    function allowName(toggle) {
        switch (toggle) {
        case "storage": return qsTr("Browse this phone's storage")
        case "remote_input": return qsTr("Let it control this device")
        case "mic": return qsTr("Use this phone as a microphone")
        case "unlock": return qsTr("Unlock this PC with your fingerprint")
        case "clipboard": return qsTr("Share my clipboard with it")
        case "clipboard_receive": return qsTr("Accept its clipboard")
        case "links": return qsTr("Open its links here")
        }
        return ""
    }
    // The other device's switches Permissions lists, in this order.
    readonly property var allowKeys: ["storage", "mic", "unlock", "clipboard", "clipboard_receive", "links"]

    function askLabel(role) {
        return role === "tablet" ? qsTr("Ask on tablet") : role === "pc" ? qsTr("Ask on PC") : qsTr("Ask on phone")
    }

    // The device's own switches for this PC and what it lets this PC do.
    function permissionsOf(deviceId) {
        void logic.revision
        try { return JSON.parse(AppController.peerPermissions(deviceId) || "{}") } catch (e) { return ({}) }
    }

    // What stands in the way of `feature` with a device, or null when
    // nothing does (or only this PC's own switches, which are right there):
    // { kind, text, ask, blocked }. kind: "permission" or "allow" (the device
    // has to allow it), "power", "update", "path", "partial" (works with a
    // limit; not blocked), "unsupported" (can't work on this pair).
    // `ask` is what asking the device sends, or "", and `askText` the button's words. `feature` is a feature ID,
    // or a list of them: the first that's blocked wins, then the first limit.
    // With `any`, the list is alternatives instead: nothing stands in the
    // way while one of them works, a limit only when none works fully, and
    // when all are blocked, the one the device can fix by asking first,
    // then one held back by power, an update or a path, then a pair that
    // can't do it.
    function blocker(deviceId, deviceName, feature, any) {
        void logic.revision
        if (!feature)
            return null
        // A list arrives as a JS array or, through a model, as a list
        // Array.isArray doesn't recognise.
        if (typeof feature !== "string") {
            let limit = null
            let best = null
            const rank = (b) => b.ask.length > 0 ? 0 : b.kind !== "unsupported" ? 1 : 2
            for (let i = 0; i < feature.length; i++) {
                const b = blocker(deviceId, deviceName, feature[i])
                if (any) {
                    if (!b)
                        return null
                    if (!b.blocked) {
                        if (!limit) limit = b
                    } else if (!best || rank(b) < rank(best)) {
                        best = b
                    }
                    continue
                }
                if (b && b.blocked)
                    return b
                if (b && !limit)
                    limit = b
            }
            return limit || best
        }
        const f = AppController.featureState(deviceId, feature) || {}
        if (f.state === "unsupported")
            return { kind: "unsupported", text: Iphone.out(f) ? Iphone.words(f, feature) : unsupportedText(f.reason, deviceName),
                     ask: "", blocked: true, iphone: Iphone.out(f) }
        if (f.state === "partial")
            return { kind: "partial", text: limitText(f.limit, deviceName, Boolean(f.action)), ask: "", blocked: false }
        if (f.state !== "locked")
            return null
        switch (f.action) {
        case "grantPermission":
            return { kind: "permission", text: qsTr("Needs %1 on %2").arg(permissionName(f.target)).arg(deviceName),
                     askText: qsTr("Allow %1 on %2").arg(permissionName(f.target)).arg(deviceName),
                     ask: "permission:" + f.target, blocked: true }
        case "allowOnPhone":
            return { kind: "allow", text: qsTr("Waiting for %1 to allow this").arg(deviceName),
                     askText: qsTr("Allow this on %1").arg(deviceName),
                     ask: "allow:" + f.target, blocked: true }
        case "raisePower":
            return { kind: "power", text: qsTr("Needs %1 on %2").arg(powerName(f.target)).arg(deviceName),
                     askText: qsTr("Turn on %1 on %2").arg(powerName(f.target)).arg(deviceName),
                     ask: "power", blocked: true }
        case "updateApp":
            return f.target === "desktop"
                ? { kind: "unsupported", text: qsTr("Not on this PC yet."), ask: "", blocked: true }
                : { kind: "update", text: qsTr("Needs a newer NectarLink on %1").arg(deviceName), ask: "", blocked: true }
        case "setUpBluetooth":
            return { kind: "bluetooth", text: qsTr("Comes from %1 over Bluetooth, which isn't set up or needs a step.").arg(deviceName),
                     askText: qsTr("Set up %1 over Bluetooth").arg(deviceName), ask: "bluetooth", blocked: true }
        case "enablePath":
            return { kind: "path", text: qsTr("Needs Connect over mobile data, in Connection"), ask: "", blocked: true }
        }
        // This PC's own switches and the virtual camera add-on are on this
        // screen already.
        return null
    }

    function unsupportedText(reason, deviceName) {
        const r = String(reason || "")
        if (r.indexOf("android:") === 0)
            return qsTr("Not on %1: needs Android %2").arg(deviceName).arg(r.slice(8))
        if (r.indexOf("windows:") === 0)
            return qsTr("Not on this PC: needs a newer Windows")
        // HarmonyOS 5 and later won't let Android apps control the screen (#541).
        if (r === "harmonyos")
            return qsTr("Not on %1: HarmonyOS doesn't allow it").arg(deviceName)
        // A server without a screen (#731) does only what it offers.
        if (r === "headless")
            return qsTr("Not on %1: it's a server without a screen").arg(deviceName)
        return qsTr("Not on %1").arg(deviceName)
    }

    // `more`: something on the phone would lift the limit. An iPhone has no
    // Elevated to offer.
    function limitText(limit, deviceName, more) {
        switch (limit) {
        case "clipboard.limit.manual":
            if (!more)
                return qsTr("Copies on %1 come over when you share them.").arg(deviceName)
            return qsTr("Copies on %1 come over when you share them. Automatic needs Elevated.").arg(deviceName)
        case "mirroring.limit.audio_some_apps":
            if (!more)
                return qsTr("Sound from some apps only.")
            return qsTr("Sound from some apps only. All of it needs Elevated on %1.").arg(deviceName)
        case "toggles.limit.silent":
            return qsTr("Silent mode needs Do Not Disturb access on %1.").arg(deviceName)
        // What an iPhone gives over Bluetooth has these limits for good.
        case "notifications.limit.bluetooth":
            return qsTr("Over Bluetooth: no replies and no pictures.")
        case "calls.limit.bluetooth":
            return qsTr("Over Bluetooth: answer, decline and end. The sound stays on %1.").arg(deviceName)
        case "messages.limit.bluetooth":
            return qsTr("Over Bluetooth: recent texts only, one person at a time and no pictures.")
        case "calls.limit.hands_free":
            return qsTr("Through this PC's speakers and microphone, while the iPhone is in Bluetooth range.")
        case "calls.limit.recent_bluetooth":
            return qsTr("Over Bluetooth: the latest calls, without how long they were.")
        case "media.limit.bluetooth":
            return qsTr("Over Bluetooth: no covers, and the volume goes in steps.")
        }
        return ""
    }

    // Whether a row applies to a device of this role.
    function applies(row, role) {
        return row.kinds !== undefined && row.kinds.indexOf(role) >= 0
            && (row.platforms === undefined || row.platforms.indexOf(Qt.platform.os) >= 0)
    }

    // A row can name another feature for an iPhone (`iphoneFeature`): one the
    // others need none for, or the part of the switch an iPhone has.
    function featureFor(row, role, deviceId) {
        if (row.iphoneFeature !== undefined && Iphone.is(deviceId))
            return row.iphoneFeature
        return role === "pc" ? (row.pcFeature || "") : (row.feature || "")
    }

    // What stands in the way of a row on a device: blocker() for the row's
    // features. A row with `anyFeature` works on a device when any one of
    // its features does (Talk through this PC: call sound, or an app's voice
    // chat); every other row needs all of them.
    function rowBlocker(row, deviceId, deviceName, role) {
        return blocker(deviceId, deviceName, featureFor(row, role, deviceId), Boolean(row.anyFeature))
    }

    // The devices for the Rust side, as JSON [{ id, role }].
    readonly property string devicesJson: JSON.stringify(devices.map((d) => ({ id: d.id, role: d.role })))

    // What a section's chip reads of its rows, for the Rust side: each row
    // with a switch that applies on this OS, with its switch, the kinds of
    // device it's for, the features that can stand in its way on a phone
    // or tablet and on a PC, each as a list, and whether those are
    // alternatives (`anyFeature`) rather than all needed.
    function chipRows(rows) {
        const list = (f) => {
            if (!f) return []
            if (typeof f === "string") return [f]
            const out = []
            for (let i = 0; i < f.length; i++) out.push(String(f[i]))
            return out
        }
        const out = []
        for (let i = 0; i < (rows ? rows.length : 0); i++) {
            const row = rows[i]
            if (!row.toggle || (row.platforms !== undefined && row.platforms.indexOf(Qt.platform.os) < 0))
                continue
            out.push({ toggle: row.toggle, kinds: list(row.kinds), feature: list(row.feature), pcFeature: list(row.pcFeature),
                      anyFeature: Boolean(row.anyFeature) })
        }
        return out
    }

    function statusOf(kind) {
        if (kind === "need") return ({ kind: "need", text: qsTr("Needs permission") })
        if (kind === "limited") return ({ kind: "limited", text: qsTr("Limited") })
        return ({ kind: "", text: "" })
    }

    // Each section's problem for its header (#293), by section, from
    // `sections`, the JSON of { section: chipRows(rows) }: "need" when
    // something switched on can't work on some device yet (a permission or
    // a switch that device has to allow), "limited" when something switched
    // on works with a limit. Opt-in rows that are off, and rows held back
    // only by the power level, show none. Worked out in Rust in one call
    // (section_status.rs), the way blocker() reads the matrix.
    function sectionStatuses(sections) {
        void logic.revision
        const kinds = AppController.sectionStatuses(devicesJson, sections) || {}
        const out = {}
        for (const id in kinds)
            out[id] = statusOf(kinds[id])
        return out
    }

    // One section's problem, from its rows.
    function sectionStatus(rows) {
        return sectionStatuses(JSON.stringify({ section: chipRows(rows) })).section || statusOf("")
    }

    // The Android permissions the paired devices haven't allowed, for the
    // Permissions header ("2 to allow").
    function missingPermissions() {
        void logic.revision
        return AppController.missingPermissions(devicesJson)
    }

    function ask(deviceId, what) {
        // Done here, not on the phone.
        if (what === "bluetooth") {
            Iphone.openBluetooth(deviceId)
            return
        }
        AppController.askPeer(deviceId, what)
        const next = Object.assign({}, asked)
        next[deviceId + "|" + what] = Date.now()
        asked = next
        askedAgain.restart()
    }

    function wasAsked(deviceId, what) {
        return asked[deviceId + "|" + what] !== undefined
    }

    // A minute later it can be asked again: the phone may have been missed,
    // or never got it.
    property int askAgainMs: 60000
    readonly property Timer askedAgain: Timer {
        interval: Math.max(1, logic.askAgainMs)
        onTriggered: {
            const recent = {}
            for (const key in logic.asked) {
                if (Date.now() - logic.asked[key] < logic.askAgainMs)
                    recent[key] = logic.asked[key]
            }
            logic.asked = recent
            if (Object.keys(recent).length > 0)
                restart()
        }
    }

    // Where a link's section and row ("settings:<section>[:<row>]") live
    // now, as { section, row }: sections and rows from before #813 open
    // where those settings moved.
    function resolveTarget(section, row) {
        const sectionHomes = {
            camera_audio: "camera", files_sync: "files", support: "help", report: "help",
            surfaces: "shortcuts", automation: "shortcuts"
        }
        const rowHomes = {
            island: "general", "sync-clipboard": "clipboard", passwords: "clipboard",
            "toolbar-layout": "screen", "toolbar-beside": "screen", "frame-rate": "screen",
            "mark-read-on-phone": "messages", "media-time": "sound", speaker: "sound", "ring-sound": "sound",
            "play-one-at-a-time": "sound", "media-solid-colour": "sound", "media-player-order": "sound",
            "own-name": "devices", battery: "notifications", "unlock-pc": "lock_wake", wol: "lock_wake",
            "beside-this-pc": "control", webcam: "camera", calls: "calls", "photo-backup": "photos",
            folder_sync: "files", recordings: "files", "received-folder": "files", report: "help",
            palette: "shortcuts", shelf: "shortcuts"
        }
        let r = row || ""
        if (section === "report" && r.length === 0)
            r = "report"
        const home = r.length > 0 && rowHomes[r] ? rowHomes[r] : (sectionHomes[section] || section)
        return { section: home, row: r }
    }

    // A paired device by ID, as in `devices`, or null. Bindings that call
    // it follow its changes.
    // How "Bluetooth only" stands for a phone: { on, there, possible }.
    readonly property var bluetoothOnlyPhones: {
        try { return JSON.parse(Diagnostics.bluetoothOnlyPhones || "{}") } catch (e) { return {} }
    }
    function bluetoothOnly(id) { return bluetoothOnlyPhones[id] || ({}) }
    // The names of the phones that are only reached over Bluetooth.
    readonly property var onlyOverBluetooth: devices.filter(d => bluetoothOnly(d.id).on).map(d => d.name)

    function device(id) {
        const all = devices
        for (let i = 0; i < all.length; i++)
            if (all[i].id === id) return all[i]
        return null
    }

    function rebuild() {
        const list = []
        for (let i = 0; i < seen.count; i++) {
            const o = seen.objectAt(i)
            if (o)
                list.push({ id: o.deviceId, name: o.name, role: roleOf(o.kind, o.os), kind: o.kind, os: o.os, online: o.online, asleep: o.asleep,
                            proximity: o.proximity, awayControl: o.awayControl })
        }
        // Unchanged, the cards and chips that read the list aren't redone.
        if (JSON.stringify(list) !== JSON.stringify(devices))
            devices = list
    }
    // The list is there for the page's first frame; the rebuilds the
    // device list asks for as it fills in then change nothing.
    Component.onCompleted: rebuild()

    Instantiator {
        id: seen
        model: DeviceList
        delegate: QtObject {
            required property string deviceId
            required property string name
            required property string kind
            required property string os
            required property bool online
            required property string proximity
            required property bool awayControl
            readonly property bool asleep: Iphone.asleep(deviceId)
            onNameChanged: Qt.callLater(logic.rebuild)
            onOnlineChanged: Qt.callLater(logic.rebuild)
            onKindChanged: Qt.callLater(logic.rebuild)
            onAsleepChanged: Qt.callLater(logic.rebuild)
            onProximityChanged: Qt.callLater(logic.rebuild)
            onAwayControlChanged: Qt.callLater(logic.rebuild)
        }
        onObjectAdded: Qt.callLater(logic.rebuild)
        onObjectRemoved: Qt.callLater(logic.rebuild)
    }
}
