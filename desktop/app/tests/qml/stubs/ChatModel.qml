// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust ChatModel in QML tests.
ListModel {
    property string device: ""
    property string deviceName: ""
    property bool online: true
    property bool supported: true
    property bool hasNotes: false
    property bool hasWaitingNotes: false
    property bool hasMore: false
    property bool sending: false
    property bool loading: false
    property int revision: 0
    property string pasted: ""
    // What's copied for `offerPaste`: `pasted` as an object, or null for text.
    property var copied: null

    // Backing rows so `remove(noteId)` doesn't rely on ListModel.remove(index).
    property var _rows: []
    // What the page asked, as [name, arg1, arg2] arrays.
    property var asked: []
    function ask(name, a, b) {
        asked = asked.concat([[name, a === undefined ? "" : a, b === undefined ? "" : b]])
    }
    function addRow(row) {
        // What a note, or a file that's through, has for these.
        const whole = Object.assign({ noteState: "", queueId: "", queueState: "", progress: 0,
                                      reason: "", files: "[]", fileCount: 0 }, row)
        _rows.push(whole)
        append(whole)
        hasNotes = _rows.some((r) => r.kind === "note")
        hasWaitingNotes = _rows.some((r) => r.noteState === "waiting")
    }
    function reset() {
        _rows = []
        clear()
        device = ""
        deviceName = ""
        online = true
        supported = true
        hasNotes = false
        hasWaitingNotes = false
        hasMore = false
        sending = false
        loading = false
        pasted = ""
        copied = null
        asked = []
    }

    signal sendFailed(string device, string text)

    function send(text) { ask("send", text) }
    function edit(noteId, text) { ask("edit", noteId, text) }
    function retryNote(noteId) { ask("retryNote", noteId) }
    function cancelQueuedFile(queueId, index, name) { ask("cancelQueuedFile", queueId, index + ":" + name) }
    function remove(noteId) {
        ask("remove", noteId)
        _rows = _rows.filter((r) => r.noteId !== noteId)
        clear()
        for (let i = 0; i < _rows.length; i++)
            append(_rows[i])
        hasNotes = _rows.some((r) => r.kind === "note")
    }
    function clearNotes() {
        ask("clearNotes")
        _rows = _rows.filter((r) => r.kind !== "note")
        clear()
        for (let i = 0; i < _rows.length; i++)
            append(_rows[i])
        hasNotes = false
        return true
    }
    function offerPaste() {
        if (copied === null)
            return false
        pasted = JSON.stringify(Object.assign({ picture: false, names: [], more: 0, summary: "", preview: "",
                                                problem: "", ready: true }, copied))
        return true
    }
    function sendPasted() {
        ask("sendPasted", device)
        pasted = ""
    }
    function dropPasted() {
        ask("dropPasted")
        pasted = ""
    }
    function loadMore() { ask("loadMore") }
    function openAttachment(entryId) { ask("openAttachment", entryId) }
    function showAttachmentInFolder(entryId) { ask("showAttachmentInFolder", entryId) }
    function pictures() { return "[]" }
    function copyAttachment(entryId) { ask("copyAttachment", entryId) }
    function saveAttachmentAs(entryId, url) { ask("saveAttachmentAs", entryId, url) }
    function removeAttachment(entryId) { ask("removeAttachment", entryId) }
    function setInFront(on) {}
    function latest(device) { return "" }
    function recent(device, count) { return "[]" }
}
