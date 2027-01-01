// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
.pragma library

// What the widget works out from nectarlink-agent's answers, with nothing of
// Plasma in it, so tests/tst_widget.qml can check it.

// The longest command Plasma may have to hand to a shell as one argument
// (Linux takes 128 KiB), with room to spare.
var LONGEST = 100000

// `text` as one word of a shell command, whatever is in it.
function quote(text) {
    return "'" + String(text).replace(/\0/g, "").replace(/'/g, "'\\''") + "'"
}

function command(words) {
    return words.map(quote).join(" ")
}

// The path a dropped file's address stands for, or "" when it isn't a file on
// this PC or its name isn't text.
function pathOf(url) {
    const parts = /^file:\/\/([^\/]*)(\/[^]*)$/.exec(String(url))
    if (!parts || (parts[1] !== "" && parts[1] !== "localhost"))
        return ""
    try {
        return decodeURIComponent(parts[2])
    } catch (e) {
        return ""
    }
}

// What a run of nectarlink-agent answered. One too old for what it was asked
// prints nothing and ends with 2.
function answer(stdout, exitCode) {
    try {
        const reply = JSON.parse(stdout)
        if (reply && typeof reply === "object")
            return reply
    } catch (e) {
    }
    return { ok: false, error: exitCode === 2 ? "too_old" : "failed" }
}

// A name as one line: it's someone else's, and may hold a line break.
function oneLine(name) {
    return String(name).replace(/\s+/g, " ").trim()
}

function isPhone(device) {
    return ["windows", "linux", "macos"].indexOf(device.platform) < 0
}

// The device the panel is about: the chosen one while it's paired, or else a
// connected phone, any connected device, a phone, the first one.
function shownDevice(devices, chosen) {
    const first = test => devices.find(test) || null
    return first(d => chosen !== "" && d.id === chosen)
        || first(d => d.online && isPhone(d))
        || first(d => d.online)
        || first(isPhone)
        || first(() => true)
}

// The device with this ID, or null when it isn't paired (any more).
function withId(devices, id) {
    return devices.find(d => d.id === id) || null
}

// Where files pasted into the open widget go: to the device whose button the
// keyboard is on, the one under the pointer, the only one, or the one chosen in
// the settings. Or else null: nothing says which of several is meant.
function pasteTarget(devices, keyboard, pointed, chosen) {
    return withId(devices, keyboard) || withId(devices, pointed)
        || (devices.length === 1 ? devices[0] : withId(devices, chosen))
}

// A device's charge in percent, or -1 when it isn't known now.
function level(device) {
    if (!device || !device.online || !device.battery || typeof device.battery.level !== "number")
        return -1
    return Math.max(0, Math.min(100, Math.round(device.battery.level)))
}

function charging(device) {
    return level(device) >= 0 && device.battery.charging === true
}

// The app's own limit, on Home.
function low(device) {
    return level(device) >= 0 && level(device) <= 20 && !charging(device)
}

// Whether the phone has notifications to clear. NectarLink before 0.1.9 doesn't say.
function clearable(device) {
    return !!device && device.online === true && device.clearable === true
}

// The answer has its notifications: a list, or null when NectarLink's settings
// keep them from the API. NectarLink before 0.1.9 has none to ask for.
function hasNotifications(status) {
    return !!status && status.api >= 4
}

// What a phone's row lists of the notifications in an answer.
function notificationsOf(notifications, device) {
    return Array.isArray(notifications) ? notifications.filter(n => n.deviceId === device.id) : []
}

// Brings `model` (a ListModel) to `entries`, moving rows rather than making
// them again: the keyboard can be on a button of one.
function sync(model, entries) {
    const wanted = entries.map(entry => ({ key: entry.key, entry: JSON.stringify(entry) }))
    for (let i = model.count - 1; i >= 0; i--) {
        if (!wanted.some(entry => entry.key === model.get(i).key))
            model.remove(i)
    }
    wanted.forEach((entry, i) => {
        let at = i
        while (at < model.count && model.get(at).key !== entry.key)
            at++
        if (at === model.count) {
            model.insert(i, entry)
            return
        }
        if (at !== i)
            model.move(at, i, 1)
        if (model.get(i).entry !== entry.entry)
            model.set(i, entry)
    })
}

function sameDay(a, b) {
    return a.toDateString() === b.toDateString()
}
