// SPDX-License-Identifier: GPL-3.0-or-later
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

    readonly property var contacts: { try { return JSON.parse(PhoneCall.contacts) } catch (e) { return [] } }
    readonly property var availableApps: { try { return JSON.parse(Messages.availableApps) } catch (e) { return [] } }
    // Something Mark as read would change in `t`: a badge, a mark of unread here, or, when read
    // state is synced, texts the phone calls unread (otherwise those stay bold).
    function readChanges(t) {
        return (t.fresh === undefined ? t.unread : t.fresh) > 0
            || t.markedUnread === true || (Preferences.markReadOnPhone && t.unread > 0)
    }
    // Mark all as read covers the archived conversations too: they count in the badges.
    readonly property bool hasUnreadThreads: MessageThreads.hasFreshOrMarked
        || (Preferences.markReadOnPhone && MessageThreads.hasUnread)
        || archivedThreads.some(readChanges)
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
    readonly property var openThread: {
        MessageThreads.revision
        const id = Messages.thread
        if (id.length === 0)
            return null
        return MessageThreads.getById(id) || archivedThreads.find(t => t.id === id) || null
    }
    readonly property bool ready: Messages.status === "ready"
    // Archived threads still use SyncModel; the main list and open conversation
    // come straight from the MessageThreads and MessageItems list models.
    SyncModel { id: archivedModel }
    // Used only while the search box is non-empty, holding the same role names
    // as MessageThreads so threadList keeps a single delegate.
    ListModel { id: threadSearchModel }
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
    readonly property var threadOrder: {
        MessageThreads.revision
        const out = archivedExpanded ? shownArchivedThreads.map(t => t.id) : []
        const rest = query.length === 0 ? MessageThreads.ids() : shownThreads.map(t => t.id)
        for (let i = 0; i < rest.length; i++)
            out.push(rest[i])
        return out
    }
    readonly property var selectedThreads: threadSel.inOrder(threadOrder)
    // How many of those are archived: the selection bar offers Archive or Unarchive by it.
    readonly property int selectedArchived: selectedThreads.filter(id => archivedIds[id] === true).length
    readonly property var selectedMessages: msgSel.inOrder(messageOrder)
    // Oldest first, as the messages are read.
    readonly property var messageOrder: {
        MessageItems.revision
        const ids = MessageItems.order()
        const out = []
        for (let i = 0; i < ids.length; i++)
            out.push(ids[i])
        return out
    }
    function threadModelObject(t) {
        return {
            threadId: String(t.id || ""),
            title: String(t.title || ""),
            addresses: String(t.addresses || ""),
            snippet: String(t.snippet || ""),
            date: Number(t.date || 0),
            unread: Number(t.unread || 0),
            fresh: t.fresh === undefined ? Number(t.unread || 0) : Number(t.fresh),
            group: Boolean(t.group),
            photo: String(t.photo || ""),
            isChat: Boolean(t.isChat),
            app: String(t.app || ""),
            appName: String(t.appName || ""),
            appIcon: String(t.appIcon || ""),
            canReply: Boolean(t.canReply),
            lastSender: String(t.lastSender || ""),
            active: Boolean(t.active),
            markedUnread: Boolean(t.markedUnread),
            archived: Boolean(t.archived)
        }
    }
    function syncThreadSearch(rows) {
        const wanted = {}
        const list = []
        for (let i = 0; i < rows.length; i++) {
            const id = String(rows[i].id || "")
            if (wanted[id] === true)
                continue
            wanted[id] = true
            list.push(threadModelObject(rows[i]))
        }
        for (let i = threadSearchModel.count - 1; i >= 0; i--) {
            if (wanted[threadSearchModel.get(i).threadId] !== true)
                threadSearchModel.remove(i)
        }
        for (let i = 0; i < list.length; i++) {
            const next = list[i]
            if (i < threadSearchModel.count && threadSearchModel.get(i).threadId === next.threadId) {
                const cur = threadSearchModel.get(i)
                for (const k in next) {
                    if (cur[k] !== next[k])
                        threadSearchModel.setProperty(i, k, next[k])
                }
                continue
            }
            let from = -1
            for (let j = i + 1; j < threadSearchModel.count; j++) {
                if (threadSearchModel.get(j).threadId === next.threadId) {
                    from = j
                    break
                }
            }
            if (from >= 0) {
                threadSearchModel.move(from, i, 1)
                const cur = threadSearchModel.get(i)
                for (const k in next) {
                    if (cur[k] !== next[k])
                        threadSearchModel.setProperty(i, k, next[k])
                }
            } else {
                threadSearchModel.insert(i, next)
            }
        }
    }
    onShownArchivedThreadsChanged: archivedModel.sync(shownArchivedThreads)
    // What can no longer be seen (gone, filtered out, folded away) is no longer selected.
    onThreadOrderChanged: threadSel.prune(threadOrder)
    onMessageOrderChanged: msgSel.prune(messageOrder)
    onQueryChanged: {
        if (query.length > 0)
            syncThreadSearch(shownThreads)
        else
            threadSearchModel.clear()
    }
    Connections {
        target: MessageThreads
        function onRevisionChanged() {
            if (page.query.length > 0)
                page.syncThreadSearch(page.shownThreads)
        }
    }
    // Conversations matching the search box. Names (the title and the last
    // sender) also match their pinyin (search.rs); the rest only as typed.
    // Lazy: not evaluated while query is empty because threadList binds to
    // MessageThreads directly.
    readonly property string query: search.text.trim()
    readonly property var shownThreads: {
        MessageThreads.revision
        const all = MessageThreads.items()
        if (query.length === 0)
            return all
        return all.filter(t => AppController.textMatches(query,
            t.title + " " + t.addresses + " " + (t.appName || "") + " " + (t.lastSender || "") + " " + t.snippet,
            t.title + " " + (t.lastSender || "")))
    }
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

    FileDialog {
        id: imageFileDialog
        title: qsTr("Attach image or voice note")
        nameFilters: [
            qsTr("Media (*.png *.jpg *.jpeg *.webp *.gif *.bmp *.m4a *.mp3 *.aac *.ogg *.wav *.amr *.3gp)"),
            qsTr("Images (*.png *.jpg *.jpeg *.webp *.gif *.bmp)"),
            qsTr("Audio (*.m4a *.mp3 *.aac *.ogg *.wav *.amr *.3gp)")
        ]
        onAccepted: {
            if (selectedFile.toString().length > 0) {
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
            imageFileDialog.open()
    }

    PhonePickerSheet {
        id: phonePicker
        deviceId: page.deviceId
        deviceName: page.deviceName
        onAttached: composer.focusText()
    }

    // Where to save the picture being looked at.
    FileDialog {
        id: saveImageDialog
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
        return MessageItems.textOf(ids)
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
        return MessageThreads.getById(id) || archivedThreads.find(t => t.id === id) || null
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
            out.push({ key: "archive", icon: Icons.archive, label: n > 1 ? qsTr("Archive %n conversation(s)", "", n) : qsTr("Archive") })
        else if (archived === n)
            out.push({ key: "unarchive", icon: Icons.unarchive, label: n > 1 ? qsTr("Unarchive %n conversation(s)", "", n) : qsTr("Unarchive") })
        out.push({
            key: "delete", icon: Icons.trash, danger: true,
            label: n > 1 ? qsTr("Delete %n conversation(s)", "", n) : qsTr("Delete")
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
        const archived = archivedIds[page.openThread.id] === true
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

    // "Today", "Yesterday", or the date, for separators.
    function dayLabel(ms) {
        const date = new Date(ms)
        const today = new Date()
        const yesterday = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1)
        if (date.toDateString() === today.toDateString()) return qsTr("Today")
        if (date.toDateString() === yesterday.toDateString()) return qsTr("Yesterday")
        const locale = Qt.locale()
        if (date.getFullYear() !== today.getFullYear())
            return date.toLocaleDateString(locale, Locale.LongFormat)
        const pattern = locale.dateFormat(Locale.LongFormat)
            .replace(/\s*yyyy\s*(?:'年'|年)\s*|[,\s]+yyyy\b|\byyyy[,\s]+/g, "")
        return date.toLocaleDateString(locale, pattern)
    }

    // Text as HTML with its web links clickable. Quotes are escaped and end a
    // link, so a text can't add attributes to the link it makes.
    function linkified(text) {
        const escaped = text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
            .replace(/"/g, "&quot;").replace(/'/g, "&#39;").replace(/\n/g, "<br>")
        return escaped.replace(/\b(https?:\/\/(?:(?!&quot;|&#39;)[^\s<])+?)(?=[.,;:!?)\]]*(?:\s|<|&quot;|&#39;|$))/g, '<a href="$1">$1</a>')
    }

    // Only web links open: a text is from anyone.
    function openWebLink(link) {
        if (/^https?:\/\//i.test(link))
            Qt.openUrlExternally(link)
    }

    // How many texts a message takes (GSM letters: 160 in one, 153 each
    // when split; anything else: 70 and 67).
    function smsCount(text) {
        const gsm = /^[\x0A\x0D\x20-\x7E£¥èéùìòÇØøÅåΔ_ΦΓΛΩΠΨΣΘΞÆæßÉÄÖÑÜ§¿äöñüà€]*$/.test(text)
        const one = gsm ? 160 : 70
        const each = gsm ? 153 : 67
        return text.length <= one ? 1 : Math.ceil(text.length / each)
    }

    visible: active

    function applyComposeTarget() {
        if (Messages.composeTo.length > 0) {
            composing = true
            composeRecipients = []
            chatHeader.toField.text = ""
            const parts = Messages.composeTo.split(/[,;]/).map(s => s.trim()).filter(s => s.length > 0)
            if (parts.length === 1)
                addRecipient(parts[0], Messages.composeName)
            else {
                for (let i = 0; i < parts.length; i++)
                    addRecipient(parts[i], "")
            }
            // A first message that didn't go out comes back to the box.
            const unsentKey = deviceId + "|to:" + Messages.composeTo
            const unsent = Messages.draft(unsentKey)
            if (unsent.length > 0) {
                Messages.saveDraft(unsentKey, "")
                if (composer.input.text.length === 0)
                    composer.input.text = unsent
            }
            Qt.callLater(() => composer.focusText())
        } else if (Messages.thread.length > 0) {
            composing = false
            composeRecipients = []
        }
        takeComposeBody()
    }

    // Text a clicked link starts the message with (#1057), into the box of
    // the conversation it's for once that shows. What's typed there stays.
    function takeComposeBody() {
        if (!active || Messages.composeBody.length === 0 || Messages.device !== deviceId
                || draftKey !== deviceId + "|" + Messages.thread
                || (Messages.thread.length === 0 && !composing))
            return
        const body = Messages.takeComposeBody()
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
        function onComposeToChanged() { page.applyComposeTarget() }
        function onComposeBodyChanged() { page.takeComposeBody() }
        function onThreadChanged() {
            page.switchDraft()
            page.dropPending(false)
            msgSel.clear()
            // The bridge sends the new messages first. Keep those delegates.
            messageList.forceLayout()
            messageList.positionViewAtBeginning()
            if (Messages.thread.length > 0) {
                page.composing = false
                page.composeRecipients = []
                Qt.callLater(() => composer.focusText())
            }
            page.takeComposeBody()
        }
        function onFocusMessageChanged() {
            page.focusId = Messages.focusMessage
            if (page.focusId.length > 0) {
                focusTimer.restart()
                messageList.showFocused()
            }
        }
    }

    function load() {
        if (active && deviceId.length > 0) {
            Messages.open(deviceId)
            PhoneCall.ensureContacts(deviceId)
            applyComposeTarget()
        }
    }
    // Leaving the page closes the open conversation.
    onActiveChanged: {
        if (active) {
            load()
        } else {
            closeChat()
            threadSel.clear()
        }
    }
    // Read only while it can be seen: not with the window closed to the tray or minimized.
    readonly property bool onScreen: active && Window.window !== null && Window.window.visible
        && Window.window.visibility !== Window.Minimized
    onOnScreenChanged: Messages.setOnScreen(onScreen)
    Component.onCompleted: {
        archivedModel.sync(shownArchivedThreads)
        if (query.length > 0)
            syncThreadSearch(shownThreads)
        load()
        switchDraft()
        takeComposeBody()
        Messages.setOnScreen(onScreen)
    }
    // What's typed stays for when you come back, even from another page.
    Component.onDestruction: {
        Messages.setOnScreen(false)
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
        enabled: page.active && (!!page.openThread || page.composing) && !composer.isChat && !composer.groupBlocked && !composer.input.activeFocus
        onActivated: {
            if (Messages.pasteClipboardImage()) {
                composer.focusText()
            }
        }
    }
    function startNew() {
        Messages.closeThread()
        composing = true
        composeRecipients = []
        chatHeader.toField.text = ""
        chatHeader.toField.forceActiveFocus()
    }
    onDeviceIdChanged: { dropPending(true); composing = false; composeRecipients = []; threadSel.clear(); msgSel.clear(); switchDraft(); load() }

    // What was typed in each conversation, so text written for one is never
    // sent to another and comes back when you return to it. Kept by the app,
    // not this page, so changing pages doesn't lose it.
    property string draftKey: ""
    function switchDraft() {
        const key = deviceId + "|" + Messages.thread
        if (key === draftKey)
            return
        if (draftKey.length > 0)
            Messages.saveDraft(draftKey, composer.input.text)
        draftKey = key
        composer.input.text = Messages.draft(key)
    }

    // "14:05", "Yesterday", "Tue", or a date.
    function shortTime(ms) {
        const date = new Date(ms)
        const now = new Date()
        if (date.toDateString() === now.toDateString())
            return date.toLocaleTimeString(Qt.locale(), Locale.ShortFormat)
        const yesterday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1)
        if (date.toDateString() === yesterday.toDateString())
            return qsTr("Yesterday")
        if (now - date < 6 * 24 * 3600 * 1000)
            return date.toLocaleDateString(Qt.locale(), "ddd")
        return date.toLocaleDateString(Qt.locale(), Locale.ShortFormat)
    }

    // ---- No phone, or messages not available ----
    Column {
        anchors.centerIn: parent
        width: Math.min(parent.width - Theme.contentPadding * 2, 420)
        spacing: 12
        visible: !list.visible && (page.deviceId.length === 0 || Messages.status !== "loading")
        Icon {
            anchors.horizontalCenter: parent.horizontalCenter
            size: 40
            name: Icons.messages
            stroke: 1.5
            color: Theme.surfaceContentVariant
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            role: "title"
            text: page.deviceId.length === 0 ? qsTr("Text from your PC")
                : Messages.status === "offline" ? qsTr("%1 isn't connected").arg(page.deviceName)
                : Messages.status === "off" ? qsTr("Messages are off for %1").arg(page.deviceName)
                : Messages.status === "unsupported" ? qsTr("Allow texting on %1").arg(page.deviceName)
                : qsTr("Couldn't load messages")
        }
        Txt {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.WordWrap
            role: "body"
            muted: true
            text: page.deviceId.length === 0 ? qsTr("Pair your phone to read and send texts.")
                : Messages.status === "offline" ? qsTr("Connect %1 to view messages.").arg(page.deviceName)
                : Messages.status === "off" ? qsTr("Enable Messages in Settings.")
                : Messages.status === "unsupported" ? qsTr("Grant SMS permission on %1.").arg(page.deviceName)
                : qsTr("Unable to load messages.")
        }
        Button {
            anchors.horizontalCenter: parent.horizontalCenter
            visible: page.deviceId.length > 0 && Messages.status === "failed"
            variant: "tonal"
            text: qsTr("Try again")
            onClicked: page.load()
        }
    }

    Spinner {
        anchors.centerIn: parent
        visible: Messages.status === "loading" && MessageThreads.count === 0 && page.archivedThreads.length === 0 && !Messages.hasChatThreads
    }

    // ---- Conversations ----
    Item {
        id: list
        anchors.left: parent.left
        visible: MessageThreads.count > 0 || page.archivedThreads.length > 0 || Messages.hasChatThreads || (page.ready && page.deviceId.length > 0)
        width: Math.min(340, Math.max(260, page.width * 0.34))
        height: parent.height

        Item {
            id: listHeader
            width: parent.width
            height: 56
            Txt {
                anchors.left: parent.left
                anchors.leftMargin: 20
                anchors.right: selectThreadsButton.left
                anchors.rightMargin: 6
                anchors.verticalCenter: parent.verticalCenter
                visible: !threadSel.active
                elide: Text.ElideRight
                text: qsTr("Conversations")
                role: "title"
            }
            IconButton {
                id: newButton
                anchors.right: parent.right
                anchors.rightMargin: 10
                anchors.verticalCenter: parent.verticalCenter
                visible: !threadSel.active
                iconPath: Icons.plus
                label: qsTr("New message (Ctrl+N)")
                tonal: page.composing
                enabled: page.ready
                onClicked: page.startNew()
            }
            IconButton {
                id: refreshButton
                anchors.right: newButton.left
                anchors.verticalCenter: parent.verticalCenter
                visible: !threadSel.active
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
                visible: !threadSel.active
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
                visible: !threadSel.active
                objectName: "selectThreads"
                iconPath: Icons.checkSquare
                label: qsTr("Select conversations (or Ctrl+click)")
                enabled: page.threadOrder.length > 0
                onClicked: threadSel.start()
            }
            // Selecting: how many, and what to do with them.
            Row {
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

        // Search: by name, number, app, or the latest text.
        Rectangle {
            id: searchBox
            anchors.top: listHeader.bottom
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.leftMargin: 16
            anchors.rightMargin: 16
            height: 38
            radius: Theme.graphite ? Theme.radiusSm : height / 2
            color: Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.surfaceContainerHighest)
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
            TextInput {
                id: search
                objectName: "threadSearch"
                anchors.left: searchIcon.right
                anchors.leftMargin: 8
                anchors.right: clearSearch.left
                anchors.verticalCenter: parent.verticalCenter
                font.family: Theme.fontUi
                font.variableAxes: Theme.fieldAxes
                font.pixelSize: Theme.textPx(14)
                renderType: Theme.textRenderType
                color: Theme.surfaceContent
                selectionColor: Theme.primaryContainer
                selectedTextColor: Theme.primaryContainerContent
                clip: true
                Accessible.name: qsTr("Search conversations")
                Keys.onEscapePressed: (event) => {
                    event.accepted = text.length > 0
                    text = ""
                }
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    width: parent.width
                    visible: Theme.hintShown(search)
                    role: "body"
                    muted: true
                    text: qsTr("Search")
                }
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

        // Calm app filter chips when MessagingStyle chat conversations are present.
        Flickable {
            id: appFilterBar
            anchors.top: searchBox.bottom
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

            Row {
                id: filterRow
                anchors.left: parent.left
                anchors.leftMargin: 16
                anchors.verticalCenter: parent.verticalCenter
                spacing: 6
                Repeater {
                    model: page.availableApps
                    delegate: Chip {
                        required property var modelData
                        text: modelData.label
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
            readonly property bool shown: page.shownArchivedThreads.length > 0
            anchors.top: appFilterBar.bottom
            anchors.topMargin: shown ? 4 : 0
            anchors.left: parent.left
            anchors.right: parent.right
            height: shown ? archivedHeader.height + (page.archivedExpanded ? archivedList.height + archivedDivider.height + 4 : 0) : 0
            visible: shown
            clip: true
            Behavior on height {
                enabled: !Theme.reduceMotion
                NumberAnimation { id: archivedFold; duration: 180; easing.type: Easing.OutCubic }
            }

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

            ListView {
                id: archivedList
                objectName: "archivedList"
                anchors.top: archivedHeader.bottom
                anchors.left: parent.left
                anchors.right: parent.right
                height: Math.min(contentHeight, 72 * 4)
                // Folded away once the fold has played.
                visible: page.archivedExpanded || archivedFold.running
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                model: archivedModel
                delegate: ThreadRow {
                    page: delegateRefs.pageItem
                    threadSel: delegateRefs.threadSelection
                    required property string json
                    width: archivedList.width
                    thread: JSON.parse(json)
                }
            }
            ScrollRail { flick: archivedList }

            Rectangle {
                id: archivedDivider
                anchors.top: archivedList.bottom
                anchors.topMargin: 4
                anchors.left: parent.left
                anchors.leftMargin: 20
                anchors.right: parent.right
                anchors.rightMargin: 20
                height: 1
                color: Theme.outlineVariant
                opacity: page.archivedExpanded ? 1 : 0
                Behavior on opacity { enabled: !Theme.reduceMotion; NumberAnimation { duration: Theme.fadeFast } }
            }
        }

        ScrollRail { flick: threadList }
        ListView {
            id: threadList
            objectName: "threadList"
            anchors.top: archivedSection.bottom
            anchors.topMargin: archivedSection.shown ? 4 : 8
            anchors.bottom: parent.bottom
            width: parent.width
            clip: true
            cacheBuffer: 480
            boundsBehavior: Flickable.StopAtBounds
            model: page.query.length === 0 ? MessageThreads : threadSearchModel
            delegate: ThreadRow {
                page: delegateRefs.pageItem
                threadSel: delegateRefs.threadSelection
                required property string threadId
                required property string title
                required property string addresses
                required property string snippet
                required property real date
                required property int unread
                required property int fresh
                required property bool group
                required property string photo
                required property bool isChat
                required property string app
                required property string appName
                required property string appIcon
                required property bool canReply
                required property string lastSender
                required property bool active
                required property bool markedUnread
                required property bool archived
                width: threadList.width
                thread: ({
                    id: threadId, title: title, addresses: addresses, snippet: snippet,
                    date: date, unread: unread, fresh: fresh, group: group, photo: photo,
                    isChat: isChat, app: app, appName: appName, appIcon: appIcon,
                    canReply: canReply, lastSender: lastSender, active: active,
                    markedUnread: markedUnread, archived: archived
                })
            }
            Txt {
                objectName: "emptyThreads"
                anchors.centerIn: parent
                visible: (page.ready || Messages.hasChatThreads)
                    && (page.query.length === 0 ? MessageThreads.count === 0 : threadSearchModel.count === 0)
                    && page.shownArchivedThreads.length === 0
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
            enabled: (!!page.openThread || page.composing) && !composer.isChat && !composer.groupBlocked
            onDropped: (drop) => {
                if (drop.hasUrls && drop.urls.length > 0) {
                    if (Messages.attachFile(drop.urls[0].toString())) {
                        drop.acceptProposedAction()
                        composer.focusText()
                    }
                }
            }
        }

        Rectangle {
            anchors.fill: parent
            anchors.margins: 16
            z: 10
            visible: mmsDropArea.containsDrag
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

        Txt {
            anchors.centerIn: parent
            visible: !page.openThread && !page.composing && list.visible
            role: "body"
            muted: true
            text: qsTr("Select a conversation")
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
        ListView {
            id: messageList
            objectName: "messageList"
            anchors.top: chatHeader.bottom
            anchors.bottom: attachmentBar.visible ? attachmentBar.top : composer.top
            anchors.bottomMargin: 8
            width: parent.width
            visible: !!page.openThread
            clip: true
            spacing: 6
            cacheBuffer: 960
            // Newest at the bottom, listed first: a short conversation sits by the box,
            // a new message shows when the newest is, and older ones loaded above don't
            // move what's in view. Nothing has to scroll to the end, or keep a place.
            verticalLayoutDirection: ListView.BottomToTop
            boundsBehavior: Flickable.StopAtBounds
            model: MessageItems
            function showFocused() {
                const index = MessageItems.indexOfId(page.focusId)
                if (index >= 0)
                    positionViewAtIndex(index, ListView.Contain)
            }
            // Near the top, by scrolling or because the messages loaded don't fill the
            // view (some of them were deleted here).
            function loadOlderIfNeeded(short) {
                if (!Messages.more || Messages.loadingOlder || count === 0)
                    return
                if (!short && contentY - originY > 240)
                    return
                Messages.loadOlder()
            }
            function fill() {
                if (contentHeight < height)
                    loadOlderIfNeeded(true)
            }
            onContentYChanged: loadOlderIfNeeded(false)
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
                required property string messageId
                required property string body
                required property real date
                required property bool outgoing
                required property string status
                required property string images
                required property string audios
                required property int attachments
                required property string sender
                required property string code
                required property bool hasPrev
                required property real prevDate
                required property string prevSender
                width: messageList.width
                message: ({
                    id: messageId, body: body, date: date, outgoing: outgoing,
                    status: status,
                    images: images.length <= 2 ? [] : JSON.parse(images),
                    audios: audios.length <= 2 ? [] : JSON.parse(audios),
                    attachments: attachments,
                    sender: sender.length > 0 ? sender : null,
                    code: code.length > 0 ? code : null,
                    hasPrev: hasPrev, prevDate: prevDate, prevSender: prevSender
                })
            }
            Txt {
                anchors.centerIn: parent
                width: Math.min(parent.width - 48, 420)
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                visible: page.openThread && MessageItems.count === 0 && (page.ready || Messages.currentIsChat)
                role: "body"
                muted: true
                text: Messages.currentIsChat
                    ? qsTr("No mirrored messages yet")
                    : qsTr("No messages")
            }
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
            color: Theme.surfaceContainerHigh
            border.width: 1
            border.color: Messages.attachmentError.length > 0 ? Theme.error : Theme.outlineVariant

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

    Rectangle {
        anchors.fill: parent
        anchors.margins: 10
        radius: Theme.radiusLg
        color: "transparent"
        border.width: 2
        border.color: Theme.primary
        visible: opacity > 0
        opacity: AppController.highlightTarget === "messages:main" ? 1.0 : 0.0
        Behavior on opacity { NumberAnimation { duration: Theme.fadeFast } }
    }
}
