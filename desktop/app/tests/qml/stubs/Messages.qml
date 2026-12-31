// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust Messages in QML tests: what a test sets is what the
// Messages page shows, and what the page asks is kept in `asked`.
QtObject {
    property string device: ""
    property string status: "ready"
    property string threads: "[]"
    property string thread: ""
    property string messages: "[]"
    property bool more: false
    property bool loadingOlder: false
    property bool readFailed: false
    property bool sending: false
    property string composeTo: ""
    property string composeName: ""
    property int arrived: 0
    property string kept: "[]"
    property string composeBody: ""
    property string appFilter: ""
    property bool phoneCanDelete: false
    property string archivedThreads: "[]"
    property string availableApps: "[]"
    property bool hasChatThreads: false
    property bool currentIsChat: false
    property string currentAppName: "SMS"
    property bool currentCanReply: true
    property bool canGroup: true
    property bool hasAttachment: false
    property string attachmentPreview: ""
    property string attachmentName: ""
    property string attachmentSize: ""
    property string attachmentError: ""
    property string sims: "[]"
    property string sim: ""
    property string focusMessage: ""
    property bool moreThreads: false
    property bool loadingThreads: false
    property string aside: ""
    property string found: "[]"
    property string searchState: ""
    property bool moreFound: false
    property bool newerHidden: false

    // What the page asked, as [name, argument] pairs.
    property var asked: []
    function ask(name, arg) { asked = asked.concat([[name, arg === undefined ? "" : arg]]) }
    function lastAsk(name) {
        for (let i = asked.length - 1; i >= 0; i--) {
            if (asked[i][0] === name)
                return asked[i][1]
        }
        return undefined
    }

    function open(device) { ask("open", device) }
    function openThread(id) { ask("openThread", id); thread = id }
    function loadOlderThreads() { ask("loadOlderThreads") }
    function search(device, text) { ask("search", text) }
    function loadMoreFound() { ask("loadMoreFound") }
    function openFound(device, message) {
        ask("openFound", message)
        const m = JSON.parse(found).find(f => f.id === message)
        thread = m.thread
        focusMessage = message
    }
    function showNewest() { ask("showNewest"); newerHidden = false }
    function closeThread() { ask("closeThread"); thread = "" }
    function setOnScreen(on) {}
    function loadOlder() { ask("loadOlder") }
    // Whether a text is taken to be sent.
    property bool sends: true
    // Where the last text went: [phone, conversation or numbers, text].
    property var sent: []
    function send(device, thread, body) {
        ask("send", body)
        if (sends) sent = [device, thread, body]
        return sends
    }
    function sendTo(device, to, name, body) {
        ask("sendTo", to)
        if (sends) sent = [device, to, body]
        return sends
    }
    function takeCompose(device) {
        if (composeTo.length === 0 || (Messages.device.length > 0 && Messages.device !== device))
            return ""
        const compose = JSON.stringify({ to: composeTo, name: composeName })
        composeTo = ""
        return compose
    }
    function openArrived(device, id) { ask("openArrived", id); arrived = 0 }
    function dropArrived(id) { ask("dropArrived", id); arrived = 0 }
    property int lastKept: 100
    function keepDraft(device, to, name, body) {
        ask("keepDraft", to + ": " + body)
        kept = JSON.stringify([{ id: ++lastKept, to: to, name: name, body: body, attachment: false, state: "draft" }]
            .concat(JSON.parse(kept)))
    }
    function takeKept(device, id) {
        const all = JSON.parse(kept)
        const text = all.find(k => k.id === id)
        if (!text || thread.length > 0) return ""
        kept = JSON.stringify(all.filter(k => k.id !== id))
        return JSON.stringify({ to: text.to, name: text.name, body: text.body })
    }
    function dropKept(id) { ask("dropKept", id); kept = JSON.stringify(JSON.parse(kept).filter(k => k.id !== id)) }
    function refresh() { ask("refresh") }
    function copy(text) { ask("copy", text) }
    function filterByApp(app) { appFilter = app }
    // The phone (and conversation) the last of these was for.
    property string askedDevice: ""
    property string askedThread: ""
    function markThreadsUnread(device, ids) { askedDevice = device; ask("markThreadsUnread", ids) }
    function markThreadsRead(device, ids) { askedDevice = device; ask("markThreadsRead", ids) }
    function archiveThreads(device, ids) { askedDevice = device; ask("archiveThreads", ids) }
    function unarchiveThreads(device, ids) { askedDevice = device; ask("unarchiveThreads", ids) }
    function markAllRead(device, appFilter) { askedDevice = device; ask("markAllRead", appFilter) }
    function deleteThreads(device, ids, onPhone) { askedDevice = device; ask("deleteThreads", ids); ask("deleteThreadsOnPhone", onPhone) }
    function deleteMessages(device, thread, ids, onPhone) { askedDevice = device; askedThread = thread; ask("deleteMessages", ids); ask("deleteMessagesOnPhone", onPhone) }
    function markMessagesUnread(device, thread, ids) { askedDevice = device; askedThread = thread; ask("markMessagesUnread", ids) }
    function attachFile(path) { return false }
    function pasteClipboardImage() { return false }
    function clearAttachment() {}
    // Chat's drafts are kept, for tst_chatpage; conversations' aren't, so
    // each test starts with an empty box.
    property var chatDrafts: ({})
    function saveDraft(key, text) { if (key.indexOf("chat|") === 0) chatDrafts[key] = text }
    function draft(key) { return chatDrafts[key] || "" }
    function takeComposeBody() { const body = composeBody; composeBody = ""; return body }
    function chooseSim(sim) {}
    function startChat(device, number, name) {}
    function copyImage(url) { ask("copyImage", url) }
    function saveImage(url, to) { ask("saveImage", to) }
    function imageSaveSuggestion(url) { return "file:///tmp/Picture.jpg" }
    function shareImage(url) { ask("shareImage", url) }
}
