// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust AdbCommands in QML tests. `write` is what a command prints;
// `refusal` is what `run` and `save` answer.
QtObject {
    property bool enabled: false
    property bool busy: false
    property string state: "{}"
    property string saved: "[]"
    property string history: "[]"
    property string refusal: ""
    // The phones that are Android phones.
    property var phones: ["phone-1", "phone-2"]
    property string watched: ""
    property int left: 0
    // Each command run, as [phone, line], and the phones stopped or copied from.
    property var ran: []
    property var stopped: []
    property var copied: []
    property string text: ""
    property int dropped: 0
    property bool cut: false
    property string added: ""
    property int runs: 0
    // What `seconds` answers.
    property int ranFor: 0
    property string filterText: ""
    // Each file asked for, as [phone, url], and how often saving was stopped.
    property var savedTo: []
    property int savesStopped: 0
    // Each time adb was to connect or pair, as [phone, address] or [phone, code, address],
    // which way was picked, and how often a copy went on whatever its names.
    property var connects: []
    property var pairs: []
    property var ways: []
    property int anyways: 0

    function reset() {
        runs = 0; ranFor = 0; filterText = ""; savedTo = []; savesStopped = 0; busy = false
        enabled = false; state = "{}"; saved = "[]"; history = "[]"; refusal = ""
        watched = ""; left = 0; ran = []; stopped = []; copied = []
        text = ""; dropped = 0; added = ""; cut = false
        connects = []; pairs = []; ways = []; anyways = 0
    }
    // Changes some of what the page shows of the phone it's open for.
    function show(fields) {
        state = JSON.stringify(Object.assign({
            phone: watched, status: { kind: "ready", text: "Pixel is connected to adb by USB", action: "" },
            run: runs, running: false, started: false, printed: text.length > 0, cut: false,
            reach: { linked: true, wireless: false, both: false, connecting: false, problem: "" }, at: 0, of: 0,
            saving: "", progress: { step: "" }, ended: { kind: "" }
        }, fields))
    }
    // Not `print`: QML has a function of that name, and takes no other.
    function write(more) { text += more; added += more }
    // Older output goes to make room.
    function forget(count) {
        text = text.slice(count)
        dropped += count
        cut = true
    }

    function turn(on) { enabled = on }
    function setKeys(id, keys) {
        saved = JSON.stringify(JSON.parse(saved).map((s) => s.id === id ? Object.assign({}, s, { keys: keys }) : s))
    }
    function watch(phone) {
        watched = phone
        if (phones.indexOf(phone) >= 0)
            show({})
        else
            state = "{}"
    }
    function leave() { watched = ""; left += 1 }
    function run(phone, line) {
        if (refusal.length > 0)
            return refusal
        ran = ran.concat([[phone, line]])
        history = JSON.stringify(JSON.parse(history).filter(l => l !== line).concat([line]))
        begin()
        show({ running: true, started: true })
        return ""
    }
    function runSaved(phone, id) {
        if (refusal.length > 0)
            return refusal
        const list = JSON.parse(saved).find(c => c.id === id)
        ran = ran.concat([[phone, list.commands]])
        begin()
        show({ running: true, started: true, at: 1, of: list.commands.length })
        return ""
    }
    function runAnyway(phone) {
        anyways += 1
        begin()
        show({ running: true, started: true })
        return ""
    }
    function connectPhone(phone, address) {
        if (refusal.length > 0)
            return refusal
        connects = connects.concat([[phone, address]])
        return ""
    }
    function pairPhone(phone, code, address) {
        if (refusal.length > 0)
            return refusal
        pairs = pairs.concat([[phone, code, address]])
        return ""
    }
    function useWireless(phone, wireless) { ways = ways.concat([[phone, wireless]]) }
    function begin() {
        runs += 1
        dropped += text.length - added.length
        text = ""
        added = ""
    }
    // A command that starts, prints `printed` and ends before the page hears of any of it.
    function runAtOnce(printed, ended) {
        begin()
        write(printed)
        show({ ended: ended })
    }
    function stop(phone) {
        stopped = stopped.concat([phone])
        show({ ended: { kind: "stopped" } })
    }
    function clearOutput(phone) {
        dropped += text.length - added.length
        text = ""
        added = ""
        show({})
    }
    function copyOutput(phone) { copied = copied.concat([phone]) }
    function save(name, line) {
        if (refusal.length > 0)
            return refusal
        const list = JSON.parse(saved)
        saved = JSON.stringify(list.concat([{ id: "adb-" + (list.length + 1), name: name || line, command: line }]))
        return ""
    }
    function saveList(id, name, lines) {
        if (refusal.length > 0)
            return refusal
        const list = JSON.parse(saved)
        const commands = lines.split("\n").filter(l => l.trim().length > 0)
        const made = { id: id || "adb-" + (list.length + 1), name: name || commands[0],
            command: commands.length === 1 ? commands[0] : "" }
        if (commands.length > 1)
            made.commands = commands
        saved = JSON.stringify(id ? list.map(c => c.id === id ? made : c) : list.concat([made]))
        return ""
    }
    function remove(id) { saved = JSON.stringify(JSON.parse(saved).filter(c => c.id !== id)) }
    function wholeOutput(phone) {
        dropped = 0
        added = ""
        return filterText.length === 0 ? text
            : text.split("\n").filter(l => l.toLowerCase().includes(filterText.toLowerCase())).join("\n")
    }
    function setFilter(phone, needle) { filterText = needle }
    function saveOutput(phone, url) { savedTo = savedTo.concat([[phone, url]]) }
    function stopSaving(phone) { savesStopped += 1 }
    function seconds(phone) { return ranFor }
    function setInFront(on) {}
    function outputUpdate(phone) {
        if (dropped === 0 && added.length === 0)
            return ""
        const update = JSON.stringify({ drop: dropped, add: added, cut: cut })
        dropped = 0
        added = ""
        return update
    }
    function folder() { return "C:/Users/me/Downloads" }
}
