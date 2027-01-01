// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Dialogs
import QtQuick.Window
import app.nectarlink

// Messages: the phone's SMS and mirrored MessagingStyle chat conversations on
// the left, the open one on the right, and a box to text, attach an MMS image,
// or reply inline from the PC (sent through the phone).
Item {
    id: page
    property bool active: true
    // The switch to this page is over, and it's off the screen altogether
    // (PageHost).
    property bool settled: active
    property bool gone: !active
    // The phone shown (the one on Home).
    property string deviceId
    property string deviceName
    // Writing to someone new (no conversation open).
    property bool composing: false
    // Recipients chosen for a new text ({ name, number }); `toField` holds the
    // recipient currently being typed.
    property var composeRecipients: []
    // A text goes to one person, or to up to 20 as one group text when the
    // phone can send those (sms::MAX_RECIPIENTS in the protocol).
    readonly property int groupLimit: 20
    readonly property int recipientLimit: Messages.canGroup ? groupLimit : 1
    readonly property bool canAddRecipient: composeRecipients.length < recipientLimit

    function hasRecipient(number) {
        const clean = (number || "").trim()
        return clean.length > 0 && composeRecipients.some(r => r.number === clean)
    }

    function addRecipient(number, name) {
        const raw = (number || "").split(/[,;]/)
        let added = false
        let next = composeRecipients.slice()
        const single = raw.filter(p => p.trim().length > 0).length === 1
        const label = single ? (name || "").trim() : ""
        for (let i = 0; i < raw.length; i++) {
            const n = raw[i].trim()
            if (n.length === 0 || next.some(r => r.number === n))
                continue
            if (next.length >= recipientLimit)
                break
            next.push({ name: label, number: n })
            added = true
        }
        if (added)
            composeRecipients = next
        return added
    }

    function removeRecipient(index) {
        if (index < 0 || index >= composeRecipients.length)
            return
        const next = composeRecipients.slice()
        next.splice(index, 1)
        composeRecipients = next
    }

    function commitRecipientInput() {
        const q = chatHeader.toField.text.trim()
        if (q.length === 0)
            return false
        const match = !/\d/.test(q) && recipientMatches.length > 0 ? recipientMatches[0] : null
        const added = match ? addRecipient(match.number, match.name) : addRecipient(q, "")
        // Clear it once it is a chip; when the list is full, keep what was typed.
        if (added || hasRecipient(match ? match.number : q))
            chatHeader.toField.text = ""
        return added
    }

    function allComposeNumbers() {
        const out = []
        for (let i = 0; i < composeRecipients.length; i++) {
            const n = composeRecipients[i].number
            if (n.length > 0 && out.indexOf(n) < 0)
                out.push(n)
        }
        const q = chatHeader.toField.text.trim()
        if (q.length > 0) {
            if (!/\d/.test(q) && recipientMatches.length > 0) {
                const n = recipientMatches[0].number
                if (n.length > 0 && out.indexOf(n) < 0)
                    out.push(n)
            } else {
                const parts = q.split(/[,;]/)
                for (let i = 0; i < parts.length; i++) {
                    const p = parts[i].trim()
                    if (p.length > 0 && out.indexOf(p) < 0)
                        out.push(p)
                }
            }
        }
        return out
    }

    readonly property var threads: { try { return JSON.parse(Messages.threads) } catch (e) { return [] } }
    readonly property var messages: { try { return JSON.parse(Messages.messages) } catch (e) { return [] } }
    readonly property var contacts: { try { return JSON.parse(PhoneCall.contacts) } catch (e) { return [] } }
    readonly property var availableApps: { try { return JSON.parse(Messages.availableApps) } catch (e) { return [] } }
    // Something Mark as read would change in `t`: a badge, a mark of unread here, or, when read
    // state is synced, texts the phone calls unread (otherwise those stay bold).
    function readChanges(t) {
        return (t.fresh === undefined ? t.unread : t.fresh) > 0
            || t.markedUnread === true || (Preferences.markReadOnPhone && t.unread > 0)
    }
    // Mark all as read covers the archived conversations too: they count in the badges.
    readonly property bool hasUnreadThreads: threads.some(readChanges) || archivedThreads.some(readChanges)
    readonly property string activeAppLabel: {
        if (Messages.appFilter === "sms") return qsTr("SMS")
        for (let i = 0; i < availableApps.length; i++) {
            if (availableApps[i].key === Messages.appFilter)
                return availableApps[i].label
        }
        return ""
    }
    // Archived here: listed apart, above the others, folded until opened.
    readonly property var archivedThreads: { try { return JSON.parse(Messages.archivedThreads) } catch (e) { return [] } }
    readonly property var archivedIds: {
        const out = {}
        for (let i = 0; i < archivedThreads.length; i++)
            out[archivedThreads[i].id] = true
        return out
    }
    property bool archivedExpanded: false
    readonly property var openThread: threads.find(t => t.id === Messages.thread) || archivedThreads.find(t => t.id === Messages.thread) || openAside
    // The open one when the list doesn't have it: found by a search, or too far down.
    readonly property var openAside: {
        try {
            const t = JSON.parse(Messages.aside)
            return t && t.id === Messages.thread ? t : null
        } catch (e) { return null }
    }
    readonly property bool ready: Messages.status === "ready"
    // The lists follow the phone's by changing only what differs, so a list
    // keeps its place (and the pictures its bubbles loaded) when one is read again.
    SyncModel { id: threadModel }
    SyncModel { id: archivedModel }
    SyncModel { id: messageModel }
    // What is selected: conversations in the list, or messages in the open one.
    Selection { id: threadSel }
    Selection { id: msgSel }
    // The page's objects the list delegates below need, under names they don't
    // shadow: a delegate is a component of its own, so `page: page` inside one
    // would find its own required `page` property before the page's id.
    QtObject {
        id: delegateRefs
        readonly property Item pageItem: page
        readonly property Selection threadSelection: threadSel
        readonly property Selection messageSelection: msgSel
        readonly property Sheet imagePreviewSheet: msgImagePreviewSheet
    }
    // The conversations that can be seen, in the order they show: the archived ones first, while
    // their section is open. Select all, Shift + click and the selection follow it.
    readonly property var threadOrder: (archivedExpanded ? shownArchivedThreads.map(t => t.id) : [])
        .concat(shownThreads.map(t => t.id))
    readonly property var selectedThreads: threadSel.inOrder(threadOrder)
    // How many of those are archived: the selection bar offers Archive or Unarchive by it.
    readonly property int selectedArchived: selectedThreads.filter(id => archivedIds[id] === true).length
    readonly property var selectedMessages: msgSel.inOrder(messageOrder)
    // Oldest first, as the messages are read.
    readonly property var messageOrder: messages.map(m => m.id)
    // The open conversation, newest first: the list runs from the bottom up, so it
    // opens at the newest and keeps its place when older messages come in above.
    // Each row knows the message before it, for its day and sender, and whether
    // the next one goes with it: those sit together, with one time under the last.
    readonly property var messageRows: {
        const out = []
        for (let i = messages.length - 1; i >= 0; i--) {
            const before = i > 0 ? messages[i - 1] : null
            const after = i < messages.length - 1 ? messages[i + 1] : null
            out.push(Object.assign({}, messages[i], {
                hasPrev: before !== null,
                prevDate: before ? before.date : 0,
                prevSender: before ? (before.sender || "") : "",
                joinsNext: after !== null && together(messages[i], after)
            }))
        }
        return out
    }
    // Two messages in a row from one person, no more than five minutes apart
    // and on one day.
    function together(a, b) {
        return a.outgoing === b.outgoing && (a.sender || "") === (b.sender || "")
            && Math.abs(b.date - a.date) <= 5 * 60 * 1000
            && new Date(a.date).toDateString() === new Date(b.date).toDateString()
    }
    onShownThreadsChanged: followThreads(threadModel, shownThreads, threadGlides)
    onShownArchivedThreadsChanged: followThreads(archivedModel, shownArchivedThreads, archivedGlides)
    // Rows that go, come and move are seen doing it, unless they are other ones
    // altogether: the first read, another phone, a search, another app.
    function followThreads(model, rows, glides) {
        // Plain objects: Qt's Map and Set look through all they hold each time.
        const wanted = {}
        for (const t of rows)
            wanted[t.id] = true
        // Those that stay, with their place among them.
        const was = {}
        let stay = 0
        for (const id of model.keys()) {
            if (wanted[id] === true)
                was[id] = stay++
        }
        if (stay === 0)
            glides.refill()
        const up = []
        let place = 0
        for (const t of rows) {
            if (was[t.id] !== undefined && was[t.id] - place++ > 1)
                up.push(t.id)
        }
        model.sync(rows)
        // A new text brings its conversation to the top: past several others it
        // would fly through their names, so it comes in up there.
        if (up.length === 0 || glides.fresh || !glides.view.visible)
            return
        glides.view.forceLayout()
        for (const id of up) {
            const item = glides.view.itemAtIndex(model.indexOfId(id))
            if (item)
                item.glide.come(0, Theme.rowTravel)
        }
    }
    function refillThreads() {
        threadGlides.refill()
        archivedGlides.refill()
    }
    onQueryChanged: {
        refillThreads()
        // Cleared, what was found goes at once; else once typing pauses.
        if (query.length < 2)
            searchTexts()
        else
            searchTimer.restart()
        Qt.callLater(threadList.loadMoreIfNeeded)
    }
    // What can no longer be seen (gone, filtered out, folded away) is no longer selected.
    onThreadOrderChanged: threadSel.prune(threadOrder)
    onMessageRowsChanged: {
        followMessages()
        msgSel.prune(messageOrder)
    }
    // A text sent from here is a row at once, and gets the phone's own ID when
    // that has it: the same row still, or it would go and come again. By
    // message ID, for the open conversation.
    property var rowIds: ({})
    // The rows that came in since it was opened: they're seen coming.
    property var arrived: ({})
    function followMessages() {
        const before = []
        for (let i = 0; i < messageModel.count; i++)
            before.push(JSON.parse(messageModel.get(i).json))
        const now = {}
        for (const m of messageRows)
            now[m.id] = true
        const known = {}
        for (const m of before)
            known[m.id] = true
        const ours = m => /^(local:|-)/.test(m.id)
        const sent = (text, m) => m.outgoing && text.body.trim() === m.body.trim() && Math.abs(text.date - m.date) <= 10 * 60 * 1000
        // Only within one conversation: another has the same words too. One
        // where all there was is what was just sent has nothing else to tell.
        const gone = before.some(m => now[m.id])
                || (before.length > 0 && before.every(m => ours(m) && messageRows.some(r => sent(m, r))))
            ? before.filter(m => ours(m) && !now[m.id]) : []
        const ids = {}
        const rows = messageRows.map(m => {
            let row = rowIds[m.id]
            if (row === undefined && m.outgoing && !known[m.id]) {
                const at = gone.findIndex(g => sent(g, m))
                if (at >= 0)
                    row = messageModel.keyOf(gone.splice(at, 1)[0])
            }
            if (row === undefined)
                return m
            ids[m.id] = row
            return Object.assign({ rowId: row }, m)
        })
        // Newest first: what's above the first one that was here came in now.
        const here = {}
        for (const id of messageModel.keys())
            here[id] = true
        const first = rows.findIndex(m => here[messageModel.keyOf(m)] === true)
        const other = first < 0
        const older = !other && here[messageModel.keyOf(rows[rows.length - 1])] !== true
        if (other || older)
            messageGlides.refill()
        if (other)
            arrived = {}
        else
            for (let i = 0; i < first; i++)
                arrived[messageModel.keyOf(rows[i])] = true
        rowIds = ids
        messageModel.sync(rows)
        if (other && rows.length > 0)
            bringChatIn()
    }
    // The open conversation comes from the way you went in the list, as a
    // section of Settings does; the one before is gone at once.
    property int chatWay: 1
    property string lastThread: ""
    function bringChatIn() {
        chatTurn.come(0, chatWay * Theme.pageTravel)
    }
    // Conversations matching the search box. Names (the title and the last
    // sender) also match their pinyin (search.rs); the rest only as typed.
    readonly property string query: search.text.trim()
    // Older conversations and texts are the phone's: a filter on one app's chats has neither.
    readonly property bool searchesTexts: Messages.appFilter === "" || Messages.appFilter === "sms"
    // The phone looks through all its messages, not only the latest ones listed here.
    Timer {
        id: searchTimer
        interval: 350
        onTriggered: page.searchTexts()
    }
    function searchTexts() {
        searchTimer.stop()
        if (deviceId.length > 0)
            Messages.search(deviceId, query)
    }
    readonly property var shownThreads: query.length === 0 ? threads
        : threads.filter(t => AppController.textMatches(query,
            t.title + " " + t.addresses + " " + (t.appName || "") + " " + (t.lastSender || "") + " " + t.snippet,
            t.title + " " + (t.lastSender || "")))
    readonly property var shownArchivedThreads: query.length === 0 ? archivedThreads
        : archivedThreads.filter(t => AppController.textMatches(query,
            t.title + " " + t.addresses + " " + (t.appName || "") + " " + (t.lastSender || "") + " " + t.snippet,
            t.title + " " + (t.lastSender || "")))

    // Contacts matching the "To" field when starting a new message.
    readonly property string recipientQuery: chatHeader.toField.text.trim()
    readonly property var recipientMatches: {
        if (!composing || recipientQuery.length === 0) return []
        const chosen = composeRecipients
        const out = []
        const queryDigits = recipientQuery.replace(/\D/g, "")
        for (let i = 0; i < contacts.length && out.length < 6; i++) {
            const c = contacts[i]
            const nums = c.numbers || []
            for (let j = 0; j < nums.length && out.length < 6; j++) {
                const num = nums[j].number || ""
                const label = nums[j].label || ""
                // Don't show a suggestion if its number is already selected.
                if (page.hasRecipient(num) || num === chatHeader.toField.text.trim()) continue
                // Digits typed as "06 12" or "+33 6 12" find "+33 6 12 34 56 78".
                const numDigits = num.replace(/\D/g, "")
                const digitsMatch = queryDigits.length >= 3
                    && (numDigits.indexOf(queryDigits) >= 0
                        || (queryDigits.charAt(0) === "0" && numDigits.indexOf(queryDigits.slice(1)) >= 0))
                if (digitsMatch || AppController.textMatches(recipientQuery, c.name + " " + num + " " + label, c.name)) {
                    out.push({
                        name: c.name,
                        number: num,
                        label: label,
                        photo: c.photo || ""
                    })
                }
            }
        }
        return out
    }

    FilePicker {
        id: imageFileDialog
        what: "attach_file"
        title: qsTr("Attach image or voice note")
        nameFilters: [
            qsTr("Media (*.png *.jpg *.jpeg *.webp *.gif *.bmp *.m4a *.mp3 *.aac *.ogg *.wav *.amr *.3gp)"),
            qsTr("Images (*.png *.jpg *.jpeg *.webp *.gif *.bmp)"),
            qsTr("Audio (*.m4a *.mp3 *.aac *.ogg *.wav *.amr *.3gp)")
        ]
        // The conversation it was opened in: a picture picked for one never goes to another.
        property string pickedFor: ""
        function pick() {
            pickedFor = page.draftKey
            open()
        }
        onAccepted: {
            if (selectedFile.toString().length > 0 && pickedFor === page.draftKey) {
                Messages.attachFile(selectedFile.toString())
                composer.focusText()
            }
        }
    }

    // Attach from this computer (the file dialog) or from the phone (its
    // photos and files, in a picker).
    property bool attachMenuOpen: false
    function chooseAttachment() {
        if (phonePicker.canPick)
            attachMenuOpen = true
        else
            imageFileDialog.pick()
    }

    PhonePickerSheet {
        id: phonePicker
        deviceId: page.deviceId
        deviceName: page.deviceName
        onAttached: composer.focusText()
    }

    // Where to save the picture being looked at.
    FilePicker {
        id: saveImageDialog
        what: "save_picture"
        title: qsTr("Save picture")
        fileMode: FileDialog.SaveFile
        nameFilters: [qsTr("Pictures (*.jpg *.jpeg *.png *.gif *.webp)"), qsTr("All files (*)")]
        onAccepted: {
            if (selectedFile.toString().length > 0)
                Messages.saveImage(msgImagePreviewSheet.imageUrl, selectedFile.toString())
        }
    }

    // Back to the list: nothing open.
    function closeChat() {
        setAside()
        Messages.closeThread()
        composing = false
        composeRecipients = []
        chatHeader.toField.text = ""
    }

    // ---- What can be done with conversations and messages ----
    function markThreadsUnread(ids) {
        Messages.markThreadsUnread(deviceId, JSON.stringify(ids))
        threadSel.clear()
    }
    function markThreadsRead(ids) {
        Messages.markThreadsRead(deviceId, JSON.stringify(ids))
        threadSel.clear()
    }
    function archiveThreads(ids) {
        Messages.archiveThreads(deviceId, JSON.stringify(ids))
        threadSel.clear()
    }
    function unarchiveThreads(ids) {
        Messages.unarchiveThreads(deviceId, JSON.stringify(ids))
        threadSel.clear()
    }
    // Marks the messages unread (all of the conversation, on this PC) and leaves it; on the
    // phone, when it can, each of them.
    function markMessagesUnread(ids) {
        msgSel.clear()
        Messages.markMessagesUnread(deviceId, Messages.thread, JSON.stringify(ids))
    }
    // The text of the selected messages, oldest first.
    function textOf(ids) {
        return messages.filter(m => ids.indexOf(m.id) >= 0 && m.body.length > 0).map(m => m.body).join("\n")
    }
    // Deleting asks first. What is asked about is kept with the phone (and the
    // conversation) it's on: IDs repeat from phone to phone.
    property var pendingDelete: ({ kind: "threads", ids: [], device: "", thread: "" })
    function askDelete(kind, ids) {
        pendingDelete = { kind: kind, ids: ids, device: deviceId, thread: Messages.thread }
        deleteSheet.open()
    }
    // `onPhone`: also delete on the phone, which the user chose for this once; never by default.
    function confirmDelete(onPhone) {
        deleteSheet.close()
        // Read before the question is cleared: it says whether the phone can delete these.
        const phone = onPhone === true && deleteSheet.phoneToo
        const pending = pendingDelete
        pendingDelete = { kind: "threads", ids: [], device: "", thread: "" }
        if (pending.device !== deviceId || pending.ids.length === 0)
            return
        const ids = JSON.stringify(pending.ids)
        if (pending.kind === "threads") {
            Messages.deleteThreads(pending.device, ids, phone)
            threadSel.clear()
        } else {
            Messages.deleteMessages(pending.device, pending.thread, ids, phone)
            msgSel.clear()
        }
    }
    // Another phone, or another conversation for what is about messages: the
    // menu and the question about deleting no longer apply.
    function dropPending(phoneChanged) {
        // A picture being picked was for the conversation before.
        phonePicker.close()
        attachMenuOpen = false
        if (menu.opened && (phoneChanged || menuKind !== "thread"))
            menu.close()
        if (deleteSheet.opened && (phoneChanged || pendingDelete.kind === "messages"))
            deleteSheet.close()
        if (phoneChanged || pendingDelete.kind === "messages")
            pendingDelete = { kind: "threads", ids: [], device: "", thread: "" }
    }

    // The menus: what applies to the item under the pointer, or to the whole
    // selection when it is part of it.
    property string menuKind: ""
    property var menuTargets: []
    function threadById(id) {
        for (let i = 0; i < threads.length; i++)
            if (threads[i].id === id) return threads[i]
        for (let i = 0; i < archivedThreads.length; i++)
            if (archivedThreads[i].id === id) return archivedThreads[i]
        return null
    }
    // `ids`' entries: Mark as read when that would change one of them (the open conversation is
    // read already), else Mark as unread; Archive when none is archived, Unarchive when all
    // are, and neither for a mix.
    function threadEntries(ids, selecting) {
        const n = ids.length
        let readable = false
        let archived = 0
        for (let i = 0; i < n; i++) {
            const t = threadById(ids[i])
            if (t && t.id !== Messages.thread && readChanges(t))
                readable = true
            if (archivedIds[ids[i]] === true)
                archived++
        }
        const out = []
        if (!selecting)
            out.push({ key: "select", label: qsTr("Select"), icon: Icons.checkSquare })
        if (readable)
            out.push({ key: "read", icon: Icons.check, label: n > 1 ? qsTr("Mark %n as read", "", n) : qsTr("Mark as read") })
        else
            out.push({ key: "unread", icon: Icons.mail, label: n > 1 ? qsTr("Mark %n as unread", "", n) : qsTr("Mark as unread") })
        if (archived === 0)
            out.push({ key: "archive", icon: Icons.archive, label: n > 1 ? qsTr("Archive %n conversations", "", n) : qsTr("Archive") })
        else if (archived === n)
            out.push({ key: "unarchive", icon: Icons.unarchive, label: n > 1 ? qsTr("Unarchive %n conversations", "", n) : qsTr("Unarchive") })
        out.push({
            key: "delete", icon: Icons.trash, danger: true,
            label: n > 1 ? qsTr("Delete %n conversations", "", n) : qsTr("Delete")
        })
        return out
    }
    function openThreadMenu(source, x, y, thread) {
        const inSelection = threadSel.has(thread.id)
        menuKind = "thread"
        menuTargets = inSelection ? threadSel.inOrder(threadOrder) : [thread.id]
        menu.openAt(source, x, y, threadEntries(menuTargets, inSelection))
    }
    function messageEntries(ids, selecting) {
        const n = ids.length
        const out = []
        if (!selecting)
            out.push({ key: "select", label: qsTr("Select"), icon: Icons.checkSquare })
        if (textOf(ids).length > 0)
            out.push({ key: "copy", label: n > 1 ? qsTr("Copy text of %n messages", "", n) : qsTr("Copy text"), icon: Icons.copy })
        out.push({ key: "unread", icon: Icons.mail, label: n > 1 ? qsTr("Mark %n messages as unread", "", n) : qsTr("Mark as unread") })
        out.push({
            key: "delete", icon: Icons.trash, danger: true,
            label: n > 1 ? qsTr("Delete %n messages", "", n) : qsTr("Delete message")
        })
        return out
    }
    function openMessageMenu(source, x, y, message) {
        const inSelection = msgSel.has(message.id)
        menuKind = "message"
        menuTargets = inSelection ? msgSel.inOrder(messageOrder) : [message.id]
        menu.openAt(source, x, y, messageEntries(menuTargets, inSelection))
    }
    // The open conversation's own menu (its "more" button).
    function openConversationMenu(source) {
        if (!page.openThread)
            return
        const archived = archivedIds[page.openThread.id] === true || page.openThread.archived === true
        menuKind = "conversation"
        menuTargets = [page.openThread.id]
        // Open, it's read: what the phone still calls unread (read state not synced) is no
        // reason to offer Mark as read.
        menu.openAt(source, 0, source.height + 4, [
            { key: "select", label: qsTr("Select messages"), icon: Icons.checkSquare },
            { key: "unread", label: qsTr("Mark as unread"), icon: Icons.mail },
            archived ? { key: "unarchive", label: qsTr("Unarchive"), icon: Icons.unarchive }
                     : { key: "archive", label: qsTr("Archive"), icon: Icons.archive },
            { key: "delete", label: qsTr("Delete"), icon: Icons.trash, danger: true }
        ])
    }
    function menuChosen(key) {
        const ids = menuTargets
        if (menuKind === "thread") {
            if (key === "select") threadSel.toggle(ids[0])
            else if (key === "read") markThreadsRead(ids)
            else if (key === "unread") markThreadsUnread(ids)
            else if (key === "archive") archiveThreads(ids)
            else if (key === "unarchive") unarchiveThreads(ids)
            else if (key === "delete") askDelete("threads", ids)
        } else if (menuKind === "message") {
            if (key === "select") msgSel.toggle(ids[0])
            else if (key === "copy") Messages.copy(textOf(ids))
            else if (key === "unread") markMessagesUnread(ids)
            else if (key === "delete") askDelete("messages", ids)
        } else if (menuKind === "conversation") {
            if (key === "select") msgSel.start()
            else if (key === "unread") markThreadsUnread(ids)
            else if (key === "archive") archiveThreads(ids)
            else if (key === "unarchive") unarchiveThreads(ids)
            else if (key === "delete") askDelete("threads", ids)
        }
    }

    // A stable color for a contact (in Bloom).
    function hueOf(name) {
        let h = 0
        for (let i = 0; i < name.length; i++)
            h = (h * 31 + name.charCodeAt(i)) % 360
        return h / 360
    }

    // Only web links open: a text is from anyone.
    function openWebLink(link) {
        if (/^https?:\/\//i.test(link))
            Qt.openUrlExternally(link)
    }

    visible: active

    // Starts the new message asked for from Calls, Contacts or a link, once: put in again
    // later, its number would take the place of whoever was picked since.
    function applyComposeTarget() {
        const asked = Messages.composeTo.length > 0 ? Messages.takeCompose(deviceId) : ""
        if (asked.length > 0) {
            const compose = JSON.parse(asked)
            // What was being written to others is theirs.
            setAside()
            composeTo(compose.to, compose.name)
            startedWith = recipientKey()
            Qt.callLater(() => composer.focusText())
        } else if (Messages.thread.length > 0) {
            setAside()
            composing = false
            composeRecipients = []
        }
        takeComposeBody()
    }
    // A new message to these numbers, with what's in its box.
    function composeTo(to, name) {
        switchDraft("")
        composing = true
        composeRecipients = []
        chatHeader.toField.text = ""
        const parts = to.split(/[,;]/).map(s => s.trim()).filter(s => s.length > 0)
        for (let i = 0; i < parts.length; i++)
            addRecipient(parts[i], parts.length === 1 ? name : "")
    }

    // ---- Nothing that comes late changes who a text goes to ----
    // Who the new message is to, as one string.
    function recipientKey() {
        return composeRecipients.map(r => r.number).concat([chatHeader.toField.text.trim()]).join(",")
    }
    // `recipientKey` as the new message started: from Calls, Contacts or a link it has someone
    // already, and until that's changed their own conversation may still open in its place.
    property string startedWith: ""
    // Something is being written: what's in the box or on its way there, or who was picked.
    readonly property bool writing: phonePicker.opened || attachMenuOpen
        || ((composing || Messages.thread.length > 0)
            && (composer.input.text.length > 0 || Messages.hasAttachment))
        || (composing && recipientKey() !== startedWith)
    // A conversation waited for is listed now: the one just texted for the first time, or a
    // clicked notification's or link's. It opens only if nothing is being written.
    function settleArrived() {
        const offered = Messages.arrived
        if (!active || offered === 0)
            return
        if (writing)
            Messages.dropArrived(offered)
        else
            Messages.openArrived(deviceId, offered)
    }
    // Keeps a new message that has a text and people as a draft to them, before the box is used
    // for anyone else.
    function setAside() {
        if (!composing || draftKey.length === 0 || draftKey.indexOf("|") !== draftKey.length - 1)
            return
        const to = allComposeNumbers()
        if (to.length === 0 || (composer.input.text.trim().length === 0 && !Messages.hasAttachment))
            return
        // The phone it was written on, which may no longer be the one shown.
        Messages.keepDraft(draftKey.slice(0, -1), to.join(", "), composeName(), composer.input.text)
        composer.input.text = ""
        Messages.saveDraft(draftKey, "")
    }
    // The name of the one person a new message is to, if it's known.
    function composeName() {
        return composeRecipients.length === 1 && chatHeader.toField.text.trim().length === 0
            ? composeRecipients[0].name : ""
    }
    // Texts to someone new that didn't go out or were left, listed above the conversations.
    readonly property var keptTexts: { try { return JSON.parse(Messages.kept) } catch (e) { return [] } }
    // The newest that was looked at: one that just failed comes back to the box by itself, once.
    property int seenKept: 0
    function settleKept() {
        if (!active || Messages.device !== deviceId)
            return
        const fresh = keptTexts.filter(k => k.id > seenKept)
        if (fresh.length === 0)
            return
        seenKept = fresh.reduce((most, k) => Math.max(most, k.id), seenKept)
        const failed = fresh.find(k => k.state === "failed")
        // Only while nothing else was started: else it waits in the list, as not sent.
        if (failed && !composing && Messages.thread.length === 0 && composer.input.text.length === 0
                && !Messages.hasAttachment)
            takeKept(failed.id)
    }
    // Goes on with a kept text: who it's to, its words and its picture, together.
    function resumeKept(id) {
        setAside()
        Messages.closeThread()
        switchDraft("")
        // Text typed with nobody picked yet isn't this person's either.
        if (composer.input.text.trim().length > 0)
            Messages.keepDraft(deviceId, "", "", composer.input.text)
        composer.input.text = ""
        takeKept(id)
    }
    // Puts it in the free box; it stays listed if a conversation opened meanwhile.
    function takeKept(id) {
        const taken = Messages.takeKept(deviceId, id)
        if (taken.length === 0)
            return
        const text = JSON.parse(taken)
        composeTo(text.to, text.name)
        startedWith = ""
        composer.input.text = text.body
        composer.input.cursorPosition = composer.input.length
        Qt.callLater(() => composer.focusText())
    }
    onKeptTextsChanged: {
        followKept()
        settleKept()
    }
    // The newest: more than a few would push the conversations off.
    function followKept() {
        keptModel.sync(keptTexts.slice(0, 3).map(k => Object.assign({ rowId: String(k.id) }, k)))
    }

    // Text a clicked link starts the message with (#1057), into the box of
    // the conversation it's for once that shows. What's typed there stays.
    function takeComposeBody() {
        if (!active || Messages.composeBody.length === 0 || Messages.device !== deviceId
                || draftKey !== deviceId + "|" + Messages.thread
                || (Messages.thread.length === 0 && !composing))
            return
        const body = Messages.takeComposeBody()
        // The link's people were changed meanwhile: its text isn't for these.
        if (composing && recipientKey() !== startedWith)
            return
        if (composer.input.text.trim().length === 0) {
            composer.input.text = body
            composer.input.cursorPosition = composer.input.length
        }
        Qt.callLater(() => composer.focusText())
    }

    // The message a clicked notification is about, ringed for a moment.
    property string focusId: ""
    Timer {
        id: focusTimer
        interval: 2600
        onTriggered: page.focusId = ""
    }

    Connections {
        target: Messages
        function onDeviceChanged() {
            page.refillThreads()
            // What was found was on the phone before.
            if (page.query.length >= 2)
                searchTimer.restart()
        }
        function onAppFilterChanged() { page.refillThreads() }
        function onComposeToChanged() { page.applyComposeTarget() }
        function onComposeBodyChanged() { page.takeComposeBody() }
        function onArrivedChanged() { page.settleArrived() }
        function onThreadChanged() {
            if (Messages.thread.length > 0)
                page.setAside()
            page.switchDraft()
            page.dropPending(false)
            msgSel.clear()
            const from = page.threadOrder.indexOf(page.lastThread), to = page.threadOrder.indexOf(Messages.thread)
            page.chatWay = from >= 0 && to >= 0 && to < from ? -1 : 1
            page.lastThread = Messages.thread
            // The bridge sends the new messages first. Keep those delegates.
            messageList.forceLayout()
            messageList.positionViewAtBeginning()
            if (Messages.thread.length > 0) {
                // Else once they're read.
                if (messageModel.count > 0)
                    page.bringChatIn()
                chatHeader.comeIn(page.chatWay)
                page.composing = false
                page.composeRecipients = []
                Qt.callLater(() => composer.focusText())
            }
            page.takeComposeBody()
        }
        function onFocusMessageChanged() { page.showFocus() }
    }

    // With this phone's conversations listed already, they're read again once
    // the switch to the page is over: a list that changes in its fade holds it
    // up.
    property bool readAgain: false
    function load() {
        readAgain = false
        if (active && deviceId.length > 0) {
            if (!settled && Messages.device === deviceId && threads.length > 0)
                readAgain = true
            else
                read()
            applyComposeTarget()
            settleArrived()
            settleKept()
        }
    }
    function read() {
        readAgain = false
        Messages.open(deviceId)
        PhoneCall.ensureContacts(deviceId)
    }
    onSettledChanged: if (settled && readAgain && active && deviceId.length > 0) read()
    onActiveChanged: if (active) load()
    // Leaving the page closes the open conversation, but not an unsent new one:
    // once it can't be seen, or it would close under your eyes.
    onGoneChanged: {
        if (gone) {
            // A new message with something in it stays open: looking up a
            // number in Calls and coming back mustn't lose who it's to.
            if (!composing || (composeRecipients.length === 0 && composer.input.text.trim().length === 0))
                closeChat()
            threadSel.clear()
        }
    }
    // Read only while it can be seen: not with the window closed to the tray or minimized.
    readonly property bool onScreen: active && Window.window !== null && Window.window.visible
        && Window.window.visibility !== Window.Minimized
    onOnScreenChanged: Messages.setOnScreen(onScreen)
    Component.onCompleted: {
        followKept()
        threadModel.sync(shownThreads)
        archivedModel.sync(shownArchivedThreads)
        followMessages()
        switchDraft()
        load()
        takeComposeBody()
        Messages.setOnScreen(onScreen)
    }
    // What's typed stays for when you come back, even from another page.
    Component.onDestruction: {
        Messages.setOnScreen(false)
        setAside()
        if (draftKey.length > 0)
            Messages.saveDraft(draftKey, composer.input.text)
        Messages.closeThread()
    }

    // Escape lets go of what a menu, a sheet or a selection has, then leaves the conversation.
    readonly property bool escapeFree: !menu.opened && !deleteSheet.opened && !msgImagePreviewSheet.opened
        && !phonePicker.opened && !page.attachMenuOpen && !threadSel.active && !msgSel.active
        && !ModalStack.top(page.Window.window)
    Shortcut {
        sequence: "Esc"
        enabled: page.active && page.escapeFree && (!!page.openThread || page.composing)
        onActivated: page.closeChat()
    }
    Shortcut {
        sequence: "Esc"
        enabled: page.active && !menu.opened && !deleteSheet.opened && !msgImagePreviewSheet.opened
            && !phonePicker.opened && !page.attachMenuOpen && !ModalStack.top(page.Window.window)
            && (threadSel.active || msgSel.active)
        onActivated: {
            if (msgSel.active)
                msgSel.clear()
            else
                threadSel.clear()
        }
    }
    Shortcut {
        sequences: [StandardKey.SelectAll]
        enabled: page.active && (threadSel.active || msgSel.active) && !composer.input.activeFocus
            && !search.activeFocus && !chatHeader.toField.activeFocus
        onActivated: {
            if (msgSel.active)
                msgSel.selectAll(page.messageOrder)
            else
                threadSel.selectAll(page.threadOrder)
        }
    }
    Shortcut {
        sequences: [StandardKey.Find]
        enabled: page.active && page.ready
        onActivated: search.forceActiveFocus()
    }
    Shortcut {
        sequences: [StandardKey.New]
        enabled: page.active && page.ready
        onActivated: page.startNew()
    }
    Shortcut {
        sequences: [StandardKey.Paste]
        enabled: page.active && (!!page.openThread || page.composing) && !composer.isChat && !page.noPictures && !composer.groupBlocked && !composer.input.activeFocus
        onActivated: {
            if (Messages.pasteClipboardImage()) {
                composer.focusText()
            }
        }
    }
    function startNew() {
        setAside()
        Messages.closeThread()
        switchDraft("")
        startedWith = ""
        composing = true
        composeRecipients = []
        chatHeader.toField.text = ""
        chatHeader.toField.forceActiveFocus()
    }
    // A conversation the user picked in the list.
    function openConversation(id) {
        setAside()
        composing = false
        composeRecipients = []
        Messages.openThread(id)
        switchDraft(id)
    }
    // A message a search found: its conversation, with it in view.
    function openFound(message) {
        setAside()
        composing = false
        composeRecipients = []
        const again = Messages.thread === message.thread && Messages.focusMessage === message.id
        Messages.openFound(deviceId, message.id)
        switchDraft(message.thread)
        if (again)
            showFocus()
    }
    function showFocus() {
        focusId = Messages.focusMessage
        if (focusId.length > 0) {
            focusTimer.restart()
            messageList.showFocused()
        }
    }
    onDeviceIdChanged: { setAside(); dropPending(true); composing = false; composeRecipients = []; threadSel.clear(); msgSel.clear(); switchDraft(); load() }

    // What was typed in each conversation, so text written for one is never
    // sent to another and comes back when you return to it. Kept by the app,
    // not this page, so changing pages doesn't lose it.
    property string draftKey: ""
    // `thread`: the one opened just now, if the page's list doesn't say so yet.
    function switchDraft(thread) {
        const key = deviceId + "|" + (thread === undefined ? Messages.thread : thread)
        if (key === draftKey)
            return
        if (draftKey.length > 0)
            Messages.saveDraft(draftKey, composer.input.text)
        draftKey = key
        composer.input.text = Messages.draft(key)
    }

    // An iPhone gives no app its texts. A PC gets them over Bluetooth, once
    // that's set up.
    readonly property var smsFeature: AppController.capsRevision >= 0 && page.deviceId.length > 0
        ? AppController.featureState(page.deviceId, "messages.sms") : ({})
    readonly property bool notHere: Iphone.out(smsFeature)
    readonly property bool needsBluetooth: Iphone.needsBluetooth(smsFeature)
    // Bluetooth carries no pictures to an iPhone's texts.
    readonly property bool noPictures: Iphone.is(page.deviceId)

    // ---- No phone, or messages not available ----
    EmptyState {
        objectName: "messagesEmpty"
        visible: !list.visible && (page.deviceId.length === 0 || page.notHere || page.needsBluetooth || Messages.status !== "loading")
        iconPath: Icons.messages
        title: page.deviceId.length === 0 ? qsTr("Text from your PC")
            : page.notHere ? Iphone.title(page.smsFeature)
            : page.needsBluetooth ? qsTr("Your iPhone's texts, here too")
            : Messages.status === "offline" ? qsTr("%1 isn't connected").arg(page.deviceName)
            : Messages.status === "off" ? qsTr("Messages are off for %1").arg(page.deviceName)
            : Messages.status === "unsupported" ? qsTr("Allow texting on %1").arg(page.deviceName)
            : qsTr("Couldn't load messages")
        body: page.deviceId.length === 0 ? qsTr("Pair your phone to read and send texts.")
            : page.notHere ? qsTr("NectarLink can't show an iPhone's texts on this PC yet.")
            : page.needsBluetooth ? qsTr("Recent texts come over Bluetooth, and you can answer them here. Set it up, then turn on texts there. This is a preview.")
            : Messages.status === "offline" ? ""
            : Messages.status === "off" ? qsTr("Turn on Messages in Settings.")
            : ""
        needs: page.deviceId.length > 0 && Messages.status === "unsupported" && AppController.capsRevision >= 0
            ? AppController.featureState(page.deviceId, "messages.sms") : ({})
        offline: page.deviceId.length > 0 && !page.notHere && !page.needsBluetooth && Messages.status === "offline"
        actionText: page.deviceId.length > 0 && !page.notHere && !page.needsBluetooth && Messages.status === "failed" ? qsTr("Try again") : ""
        onAction: page.load()

        LockChip {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: page.needsBluetooth
            maxWidth: 360
            feature: page.smsFeature
            deviceId: page.deviceId
        }
    }

    Spinner {
        anchors.centerIn: parent
        visible: Messages.status === "loading" && !page.notHere && !page.needsBluetooth && page.threads.length === 0 && page.archivedThreads.length === 0 && !Messages.hasChatThreads
    }

    // ---- Conversations ----
    Item {
        id: list
        anchors.left: parent.left
        visible: page.threads.length > 0 || page.archivedThreads.length > 0 || Messages.hasChatThreads || (page.ready && page.deviceId.length > 0)
        width: Math.min(340, Math.max(260, page.width * 0.34))
        height: parent.height

        Item {
            id: listHeader
            width: parent.width
            height: 56
            Item {
                id: plainHeader
                anchors.fill: parent
                visible: !threadSel.active
                Glide { comes: true }
                Txt {
                    anchors.left: parent.left
                    anchors.leftMargin: 20
                    anchors.right: selectThreadsButton.left
                    anchors.rightMargin: 6
                    anchors.verticalCenter: parent.verticalCenter
                    elide: Text.ElideRight
                    text: qsTr("Conversations")
                    role: "title"
                }
                IconButton {
                    id: newButton
                    anchors.right: parent.right
                    anchors.rightMargin: 10
                    anchors.verticalCenter: parent.verticalCenter
                    iconPath: Icons.plus
                    label: Format.withKeys(qsTr("New message (Ctrl+N)"))
                    tonal: page.composing
                    enabled: page.ready
                    onClicked: page.startNew()
                }
                IconButton {
                    id: refreshButton
                    anchors.right: newButton.left
                    anchors.verticalCenter: parent.verticalCenter
                    iconPath: Icons.refresh
                    label: qsTr("Refresh")
                    enabled: Messages.status !== "loading"
                    onClicked: Messages.refresh()
                }
                IconButton {
                    id: markAllReadButton
                    objectName: "markAllReadButton"
                    anchors.right: refreshButton.left
                    anchors.verticalCenter: parent.verticalCenter
                    iconPath: Icons.check
                    label: Messages.appFilter.length === 0 ? qsTr("Mark all as read")
                        : page.activeAppLabel.length > 0 ? qsTr("Mark all %1 conversations as read").arg(page.activeAppLabel)
                        : qsTr("Mark all as read")
                    enabled: page.hasUnreadThreads
                    onClicked: Messages.markAllRead(page.deviceId, Messages.appFilter)
                }
                IconButton {
                    id: selectThreadsButton
                    anchors.right: markAllReadButton.left
                    anchors.verticalCenter: parent.verticalCenter
                    objectName: "selectThreads"
                    iconPath: Icons.checkSquare
                    label: Format.withKeys(qsTr("Select conversations (or Ctrl+click)"))
                    enabled: page.threadOrder.length > 0
                    onClicked: threadSel.start()
                }
            }
            // Selecting: how many, and what to do with them.
            Row {
                id: selectionHeader
                Glide { item: selectionHeader; comes: true }
                Glides {}
                anchors.left: parent.left
                anchors.leftMargin: 10
                anchors.right: parent.right
                anchors.rightMargin: 10
                anchors.verticalCenter: parent.verticalCenter
                visible: threadSel.active
                spacing: 2
                IconButton {
                    anchors.verticalCenter: parent.verticalCenter
                    iconPath: Icons.close
                    label: qsTr("Cancel selection (Esc)")
                    onClicked: threadSel.clear()
                }
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    width: Math.max(40, parent.width - 4 * 36 - 6)
                    leftPadding: 6
                    elide: Text.ElideRight
                    role: "body"
                    weight: 500
                    text: qsTr("%n selected", "", threadSel.count)
                }
                IconButton {
                    anchors.verticalCenter: parent.verticalCenter
                    objectName: "unreadSelected"
                    enabled: threadSel.count > 0
                    iconPath: Icons.mail
                    label: qsTr("Mark as unread")
                    onClicked: page.markThreadsUnread(threadSel.inOrder(page.threadOrder))
                }
                // Archive when none of them is archived, Unarchive when all are; a mix has neither.
                IconButton {
                    anchors.verticalCenter: parent.verticalCenter
                    objectName: "archiveSelected"
                    visible: page.selectedArchived === 0
                    enabled: threadSel.count > 0
                    iconPath: Icons.archive
                    label: qsTr("Archive")
                    onClicked: page.archiveThreads(page.selectedThreads)
                }
                IconButton {
                    anchors.verticalCenter: parent.verticalCenter
                    objectName: "unarchiveSelected"
                    visible: page.selectedArchived > 0 && page.selectedArchived === page.selectedThreads.length
                    iconPath: Icons.unarchive
                    label: qsTr("Unarchive")
                    onClicked: page.unarchiveThreads(page.selectedThreads)
                }
                IconButton {
                    anchors.verticalCenter: parent.verticalCenter
                    objectName: "deleteSelected"
                    enabled: threadSel.count > 0
                    iconPath: Icons.trash
                    label: qsTr("Delete")
                    onClicked: page.askDelete("threads", threadSel.inOrder(page.threadOrder))
                }
            }
        }

        // Search: conversations by name, number, app or the latest text, and all of the
        // phone's messages.
        Rectangle {
            id: searchBox
            anchors.top: listHeader.bottom
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.leftMargin: 16
            anchors.rightMargin: 16
            height: 38
            radius: Theme.graphite ? Theme.radiusSm : height / 2
            color: Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.pageFill(Theme.surfaceContainerHighest))
            border.width: search.activeFocus ? 2 : (Theme.graphite || Theme.glass ? 1 : 0)
            border.color: search.activeFocus ? Theme.primary : (Theme.glass ? Theme.cardBorder : Theme.outlineVariant)
            Icon {
                id: searchIcon
                anchors.left: parent.left
                anchors.leftMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                size: 18
                name: Icons.search
                color: Theme.surfaceContentVariant
            }
            Field {
                id: search
                objectName: "threadSearch"
                anchors.left: searchIcon.right
                anchors.leftMargin: 8
                anchors.right: clearSearch.left
                anchors.verticalCenter: parent.verticalCenter
                Accessible.name: qsTr("Search conversations")
                Keys.onEscapePressed: (event) => {
                    event.accepted = text.length > 0
                    text = ""
                }
                hint: qsTr("Search")
            }
            IconButton {
                id: clearSearch
                anchors.right: parent.right
                anchors.rightMargin: 2
                anchors.verticalCenter: parent.verticalCenter
                width: 32; height: 32
                visible: search.text.length > 0
                iconPath: Icons.close
                label: qsTr("Clear search")
                onClicked: search.text = ""
            }
        }

        // Texts to someone new that wait here: not sent, or left unfinished.
        Column {
            id: keptList
            anchors.top: searchBox.bottom
            anchors.topMargin: page.keptTexts.length > 0 ? 8 : 0
            anchors.left: parent.left
            anchors.right: parent.right
            visible: page.keptTexts.length > 0
            height: visible ? implicitHeight : 0
            Glides { id: keptGlides }
            Repeater {
                model: SyncModel { id: keptModel }
                delegate: MessagesKeptRow {
                    id: keptRow
                    required property string json
                    width: keptList.width
                    kept: JSON.parse(json)
                    onResume: page.resumeKept(kept.id)
                    onDrop: {
                        const id = kept.id
                        keptGlides.leave(keptRow, () => Messages.dropKept(id))
                    }
                }
            }
        }

        // Calm app filter chips when MessagingStyle chat conversations are present.
        Flickable {
            id: appFilterBar
            Glide { item: appFilterBar; comes: true }
            anchors.top: keptList.bottom
            anchors.topMargin: visible ? 8 : 0
            anchors.left: parent.left
            anchors.right: parent.right
            height: visible ? 34 : 0
            visible: Messages.hasChatThreads && page.availableApps.length > 2
            // At least as wide as the bar: the chips start at its right end in
            // a right-to-left language, scrolled there (#1251).
            contentWidth: Math.max(width, filterRow.implicitWidth + 32)
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            readonly property bool rtl: LayoutMirroring.enabled
            function startAtEnd() {
                if (rtl)
                    contentX = Math.max(0, contentWidth - width)
            }
            onContentWidthChanged: startAtEnd()
            onWidthChanged: startAtEnd()
            onRtlChanged: contentX = rtl ? Math.max(0, contentWidth - width) : 0

            // A mouse wheel only turns up and down: let it move the chips
            // sideways, so the ones past the edge can be reached.
            WheelHandler {
                target: null
                acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
                onWheel: (event) => {
                    const delta = event.pixelDelta.x !== 0 ? -event.pixelDelta.x
                        : event.pixelDelta.y !== 0 ? -event.pixelDelta.y
                        : -(event.angleDelta.y !== 0 ? event.angleDelta.y : event.angleDelta.x) / 120 * 60
                    const max = Math.max(0, appFilterBar.contentWidth - appFilterBar.width)
                    appFilterBar.contentX = Math.max(0, Math.min(max, appFilterBar.contentX + delta))
                }
            }

            Item { id: chipPlates; x: filterRow.x; y: filterRow.y }
            Marker {
                readonly property Item chip: {
                    const at = page.availableApps.findIndex(a => a.key === Messages.appFilter)
                    return at >= 0 && at < appChips.count ? appChips.itemAt(at) : null
                }
                at: chip ? { key: chip.modelData.key, x: filterRow.x + chip.x, y: filterRow.y + chip.y,
                             width: chip.width, height: chip.height } : null
                radius: chip ? chip.radius : 0
                color: chip ? chip.selectedFill : "transparent"
                border.width: Theme.glass ? 0 : 1
                border.color: chip ? chip.selectedEdge : "transparent"
            }
            Row {
                id: filterRow
                anchors.left: parent.left
                anchors.leftMargin: 16
                anchors.verticalCenter: parent.verticalCenter
                spacing: 6
                Repeater {
                    id: appChips
                    model: page.availableApps
                    delegate: Chip {
                        required property var modelData
                        plates: chipPlates
                        text: modelData.label
                        raised: true
                        verbatim: true
                        selected: Messages.appFilter === modelData.key
                        interactive: true
                        onClicked: Messages.filterByApp(modelData.key)
                    }
                }
            }
        }

        // Archived conversations: a header that opens and folds them, above the others. Folded,
        // they can't be reached (by Tab, a screen reader, Select all or Shift + click).
        Item {
            id: archivedSection
            Glide { comes: true }
            readonly property bool shown: page.shownArchivedThreads.length > 0
            anchors.top: appFilterBar.bottom
            anchors.topMargin: shown ? 4 : 0
            anchors.left: parent.left
            anchors.right: parent.right
            height: shown ? archivedHeader.height + archivedFold.height : 0
            visible: shown

            Item {
                id: archivedHeader
                objectName: "archivedHeader"
                anchors.left: parent.left
                anchors.right: parent.right
                height: 44
                activeFocusOnTab: true
                Accessible.role: Accessible.Button
                Accessible.name: archivedLabel.text
                Accessible.expandable: true
                Accessible.expanded: page.archivedExpanded
                Accessible.onPressAction: toggle()
                function toggle() {
                    page.archivedExpanded = !page.archivedExpanded
                }
                Keys.onPressed: (event) => {
                    if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                        toggle()
                        event.accepted = true
                    }
                }

                Rectangle {
                    anchors.fill: parent
                    anchors.leftMargin: 8
                    anchors.rightMargin: 8
                    radius: Theme.radiusLg
                    color: archivedHeaderHover.hovered ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.06) : "transparent"
                    border.width: Theme.focusVisible(archivedHeader) ? 2 : 0
                    border.color: Theme.primary
                }

                Icon {
                    id: archivedIcon
                    anchors.left: parent.left
                    anchors.leftMargin: 20
                    anchors.verticalCenter: parent.verticalCenter
                    size: 18
                    name: Icons.archive
                    color: Theme.surfaceContentVariant
                }

                Txt {
                    id: archivedLabel
                    anchors.left: archivedIcon.right
                    anchors.leftMargin: 12
                    anchors.right: archivedChevron.left
                    anchors.rightMargin: 8
                    anchors.verticalCenter: parent.verticalCenter
                    elide: Text.ElideRight
                    text: qsTr("Archived (%1)").arg(page.shownArchivedThreads.length)
                    role: "body"
                    // Bold while one of them is unread, as a conversation is: they still count
                    // in the badges.
                    weight: page.shownArchivedThreads.some(t => t.unread > 0) ? 700 : 500
                }

                Icon {
                    id: archivedChevron
                    anchors.right: parent.right
                    anchors.rightMargin: 20
                    anchors.verticalCenter: parent.verticalCenter
                    size: 16
                    name: page.archivedExpanded ? Icons.chevronDown : Icons.chevronRight
                    color: Theme.surfaceContentVariant
                }

                HoverHandler { id: archivedHeaderHover; cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: archivedHeader.toggle() }
            }

            Grow {
                id: archivedFold
                anchors.top: archivedHeader.bottom
                width: parent.width
                open: page.archivedExpanded
                Item {
                    width: archivedFold.width
                    height: archivedList.height + 5
                    ListGlides { id: archivedGlides; view: archivedList }
                    ListView {
                        id: archivedList
                        objectName: "archivedList"
                        width: parent.width
                        height: Math.min(contentHeight, 72 * 4)
                        clip: true
                        boundsBehavior: Flickable.StopAtBounds
                        model: archivedModel
                        remove: RowLeaves { on: !archivedGlides.fresh }
                        delegate: ThreadRow {
                            page: delegateRefs.pageItem
                            threadSel: delegateRefs.threadSelection
                            required property string json
                            width: archivedList.width
                            thread: JSON.parse(json)
                            quiet: archivedGlides.fresh
                        }
                    }
                    ScrollRail { flick: archivedList }
                    Rectangle {
                        anchors.bottom: parent.bottom
                        anchors.left: parent.left
                        anchors.leftMargin: 20
                        anchors.right: parent.right
                        anchors.rightMargin: 20
                        height: 1
                        color: Theme.outlineVariant
                    }
                }
            }
        }

        ScrollRail { flick: threadList }
        ListGlides { id: threadGlides; objectName: "threadGlides"; view: threadList }
        ListView {
            id: threadList
            objectName: "threadList"
            anchors.top: archivedSection.bottom
            anchors.topMargin: archivedSection.shown ? 4 : 8
            anchors.bottom: parent.bottom
            width: parent.width
            // Not while its rows still are under what opens above them.
            clip: !(threadGlides.offset < 0 && atYBeginning)
            cacheBuffer: 480
            boundsBehavior: Flickable.StopAtBounds
            model: threadModel
            remove: RowLeaves { on: !threadGlides.fresh }
            delegate: ThreadRow {
                page: delegateRefs.pageItem
                threadSel: delegateRefs.threadSelection
                required property string json
                width: threadList.width
                thread: JSON.parse(json)
                quiet: threadGlides.fresh
            }
            // The phone's older conversations, a page before the end is reached, or when those
            // here don't fill the view. A search goes through all of them, for their names.
            function loadMoreIfNeeded() {
                if (!page.active || !page.searchesTexts)
                    return
                const nearEnd = contentY - originY + height > contentHeight - 480
                if (Messages.moreThreads && !Messages.loadingThreads && (nearEnd || page.query.length >= 2))
                    Messages.loadOlderThreads()
                else if (Messages.moreFound && nearEnd && page.query.length >= 2)
                    Messages.loadMoreFound()
            }
            onContentYChanged: loadMoreIfNeeded()
            onContentHeightChanged: Qt.callLater(loadMoreIfNeeded)
            onHeightChanged: Qt.callLater(loadMoreIfNeeded)
            Connections {
                target: Messages
                function onMoreThreadsChanged() { Qt.callLater(threadList.loadMoreIfNeeded) }
                function onLoadingThreadsChanged() { Qt.callLater(threadList.loadMoreIfNeeded) }
                function onMoreFoundChanged() { Qt.callLater(threadList.loadMoreIfNeeded) }
            }
            footer: MessagesFound {
                objectName: "found"
                width: threadList.width
                page: delegateRefs.pageItem
            }
            readonly property MessagesFound foundSection: footerItem as MessagesFound
            Txt {
                objectName: "emptyThreads"
                anchors.centerIn: parent
                visible: (page.ready || Messages.hasChatThreads) && page.shownThreads.length === 0 && page.shownArchivedThreads.length === 0
                    && !(threadList.foundSection && (threadList.foundSection.listed || threadList.foundSection.waits || threadList.foundSection.problem.length > 0))
                role: "body"
                muted: true
                text: page.query.length > 0 ? qsTr("No conversations match.") : qsTr("No conversations yet.")
            }
        }
        Divider { anchors.right: parent.right; width: 1; height: parent.height }
    }

    // ---- The open conversation, or a new one ----
    Item {
        id: chat
        anchors.left: list.right
        anchors.right: parent.right
        height: parent.height
        visible: list.visible

        // Drag-and-drop image onto an open SMS conversation or new SMS.
        DropArea {
            id: mmsDropArea
            anchors.fill: parent
            enabled: (!!page.openThread || page.composing) && !composer.isChat && !page.noPictures && !composer.groupBlocked
            onDropped: (drop) => {
                if (drop.hasUrls && drop.urls.length > 0) {
                    if (Messages.attachFile(drop.urls[0].toString())) {
                        drop.accept(Qt.CopyAction)
                        composer.focusText()
                    }
                }
            }
        }

        Rectangle {
            anchors.fill: parent
            anchors.margins: 16
            z: 10
            visible: opacity > 0
            opacity: mmsDropArea.containsDrag ? 1 : 0
            Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
            radius: Theme.radiusLg
            color: Qt.rgba(Theme.primaryContainer.r, Theme.primaryContainer.g, Theme.primaryContainer.b, 0.90)
            border.width: 2
            border.color: Theme.primary
            Column {
                anchors.centerIn: parent
                spacing: 8
                Icon {
                    anchors.horizontalCenter: parent.horizontalCenter
                    size: 32
                    name: Icons.photo
                    color: Theme.primaryContainerContent
                }
                Txt {
                    anchors.horizontalCenter: parent.horizontalCenter
                    role: "title"
                    color: Theme.primaryContainerContent
                    text: qsTr("Drop image to attach (MMS)")
                }
                Txt {
                    anchors.horizontalCenter: parent.horizontalCenter
                    role: "bodySmall"
                    color: Theme.primaryContainerContent
                    text: qsTr("PNG, JPEG, WebP, GIF, or BMP up to 900 KB")
                }
            }
        }

        EmptyState {
            visible: !page.openThread && !page.composing && list.visible
            iconPath: Icons.messages
            title: qsTr("Select a conversation")
            body: page.ready ? qsTr("Or start a new one.") : ""
            actionText: page.ready ? qsTr("New message") : ""
            actionIcon: Icons.plus
            onAction: page.startNew()
        }

        MessagesChatHeader {
            id: chatHeader
            page: page
            msgSel: msgSel
            composer: composer
        }

        // Contact suggestions when typing a name or number in "To".
        MessagesContactSuggestions {
            id: contactSuggestions
            page: page
            chatHeader: chatHeader
        }

        ScrollRail { flick: messageList; wheel: false }
        WheelScroll {
            flick: messageList
            onMoved: page.focusId = ""
        }
        // Its rows hang from the box: they go along when that grows, or a
        // picture to send comes between.
        ListGlides { id: messageGlides; objectName: "messageGlides"; view: messageList }
        ListView {
            id: messageList
            objectName: "messageList"
            anchors.top: chatHeader.bottom
            anchors.bottom: attachmentBar.visible ? attachmentBar.top : composer.top
            anchors.bottomMargin: 8
            width: parent.width
            visible: !!page.openThread
            clip: true
            // The bubbles bring their own gaps: smaller between those that go together.
            spacing: 0
            cacheBuffer: 960
            // Newest at the bottom, listed first: a short conversation sits by the box,
            // a new message shows when the newest is, and older ones loaded above don't
            // move what's in view. Nothing has to scroll to the end, or keep a place.
            verticalLayoutDirection: ListView.BottomToTop
            boundsBehavior: Flickable.StopAtBounds
            model: messageModel
            Glide { id: chatTurn; item: messageList }
            remove: RowLeaves { on: !messageGlides.fresh }
            function showFocused() {
                const index = page.messageRows.findIndex(m => m.id === page.focusId)
                if (index >= 0)
                    positionViewAtIndex(index, ListView.Contain)
            }
            function loadOlderIfNeeded() {
                if (Messages.more && !Messages.loadingOlder && count > 0 && contentY - originY <= 240)
                    Messages.loadOlder()
            }
            // The messages loaded don't fill the view, as some of them were deleted here.
            // Called a moment later, when the window may be closing: the list is still there then,
            // and its own functions aren't.
            function fill() {
                if (contentHeight < height && count > 0 && Messages?.more && !Messages.loadingOlder)
                    Messages.loadOlder()
            }
            // Near the top, by scrolling.
            onContentYChanged: loadOlderIfNeeded()
            onCountChanged: Qt.callLater(fill)
            onMovementStarted: page.focusId = ""
            header: Item { width: messageList.width; height: 8 }
            // At the top: older messages loading.
            footer: Item {
                width: messageList.width
                height: Messages.loadingOlder ? 56 : 16
                Spinner { anchors.centerIn: parent; visible: Messages.loadingOlder }
            }
            Connections {
                target: Messages
                function onLoadingOlderChanged() { Qt.callLater(messageList.fill) }
            }
            delegate: Bubble {
                page: delegateRefs.pageItem
                msgSel: delegateRefs.messageSelection
                msgImagePreviewSheet: delegateRefs.imagePreviewSheet
                id: row
                required property string json
                required property string rid
                width: messageList.width
                message: JSON.parse(json)
                quiet: messageGlides.fresh
                ListView.onAdd: if (!quiet && row.page.arrived[rid] === true) glide.come(0, Theme.rowTravel)
            }
            Txt {
                objectName: "noMessages"
                anchors.centerIn: parent
                width: Math.min(parent.width - 48, 420)
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                visible: page.openThread && page.messages.length === 0 && (page.ready || Messages.currentIsChat)
                role: "body"
                muted: true
                text: Messages.currentIsChat
                    ? qsTr("No mirrored messages yet")
                    : Messages.readFailed ? qsTr("Couldn't load messages")
                    : qsTr("No messages")
            }
        }

        // Around a message from long ago: back to where the conversation is now.
        Button {
            objectName: "showNewest"
            Glide { comes: true }
            z: 1
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.bottom: messageList.bottom
            anchors.bottomMargin: 8
            visible: messageList.visible && Messages.newerHidden
            size: "sm"
            variant: "tonal"
            iconPath: Icons.chevronDown
            text: qsTr("Newest messages")
            onClicked: Messages.showNewest()
        }

        // Staged MMS image attachment preview card.
        Rectangle {
            id: attachmentBar
            visible: (!!page.openThread || page.composing) && !composer.isChat && Messages.hasAttachment
            anchors.left: composer.left
            anchors.right: composer.right
            anchors.bottom: composer.top
            anchors.bottomMargin: 8
            height: 64
            radius: Theme.radiusMd
            color: Theme.pageFill(Theme.surfaceContainerHigh)
            border.width: 1
            border.color: Messages.attachmentError.length > 0 ? Theme.error : Theme.outlineVariant
            Glide { comes: true }

            RoundedImage {
                id: attThumb
                anchors.left: parent.left
                anchors.leftMargin: 8
                anchors.verticalCenter: parent.verticalCenter
                width: 48; height: 48
                radius: Theme.radiusSm
                visible: Messages.attachmentPreview.length > 0
                source: Messages.attachmentPreview
                sourceSize: Qt.size(96, 96)
                fillMode: Image.PreserveAspectCrop
            }
            Column {
                anchors.left: attThumb.visible ? attThumb.right : parent.left
                anchors.leftMargin: 12
                anchors.right: removeAttBtn.left
                anchors.rightMargin: 8
                anchors.verticalCenter: parent.verticalCenter
                spacing: 2
                Txt {
                    width: parent.width
                    role: "bodySmall"
                    weight: 600
                    elide: Text.ElideRight
                    text: Messages.attachmentName
                }
                Txt {
                    width: parent.width
                    role: "caption"
                    color: Messages.attachmentError.length > 0 ? Theme.error : Theme.surfaceContentVariant
                    elide: Text.ElideRight
                    text: Messages.attachmentError.length > 0
                        ? Messages.attachmentError
                        : Messages.attachmentSize.length === 0 ? "…" : qsTr("%1 · Sent as MMS").arg(Messages.attachmentSize)
                }
            }
            IconButton {
                id: removeAttBtn
                anchors.right: parent.right
                anchors.rightMargin: 6
                anchors.verticalCenter: parent.verticalCenter
                width: 32; height: 32
                iconPath: Icons.close
                label: qsTr("Remove attachment")
                onClicked: Messages.clearAttachment()
            }
        }

        // Writing a text or inline chat reply.
        MessagesComposer {
            id: composer
            anchors.left: parent.left
            anchors.right: parent.right
            page: page
            chatHeader: chatHeader
            messageList: messageList
            attachmentBar: attachmentBar
        }
    }

    // A conversation in the list.
    component ThreadRow: MessagesThreadRow {
    }

    // A message: right-aligned when sent from the phone.
    component Bubble: MessagesBubble {
    }

    // Inline lightbox preview for MMS image attachments.
    MessagesImagePreviewSheet {
        id: msgImagePreviewSheet
        saveImageDialog: saveImageDialog
    }

    // Where to attach from, above the attach button.
    MessagesAttachMenu {
        id: attachMenu
        page: page
        composer: composer
        imageFileDialog: imageFileDialog
        phonePicker: phonePicker
    }

    // Deleting asks first, and says what it does: on this PC only, or (asked each time, when the
    // phone can) on the phone too, which can't be undone.
    MessagesDeleteSheet {
        id: deleteSheet
        page: page
    }

    ContextMenu {
        id: menu
        objectName: "contextMenu"
        onChosen: (key) => page.menuChosen(key)
    }
}
