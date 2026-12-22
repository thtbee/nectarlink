// SPDX-License-Identifier: GPL-3.0-or-later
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
    property bool sending: false
    property string composeTo: ""
    property string composeName: ""
    property string composeBody: ""
    property string appFilter: ""
    property bool phoneCanDelete: false
    property bool unreadSyncs: false
    property string archivedThreads: "[]"
    property string availableApps: "[]"
    property bool hasChatThreads: false
    property bool currentIsChat: false
    property string currentAppName: "SMS"
    property bool currentCanReply: true
    property bool currentIsGroup: false
    property bool canGroup: true
    property bool hasAttachment: false
    property string attachmentPreview: ""
    property string attachmentName: ""
    property string attachmentSize: ""
    property string attachmentError: ""
    property string sims: "[]"
    property string sim: ""
    property string focusMessage: ""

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

    function open(device) {}
    function openThread(id) { ask("openThread", id); thread = id }
    function closeThread() { ask("closeThread"); thread = "" }
    function setOnScreen(on) {}
    function loadOlder() { ask("loadOlder") }
    function send(body) { ask("send", body) }
    function sendTo(to, body) { ask("sendTo", to) }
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
