// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Stands in for the Rust MessageThreads in QML tests. Tests set the active
// (unarchived) conversations with setThreads(), each shaped like the old
// Messages.threads JSON: { id, title, addresses, snippet, date, unread, fresh,
// group, photo, isChat, app, appName, appIcon, canReply, lastSender, active,
// markedUnread, archived }. Updates diff in place so ListView keeps delegates
// and scroll position, matching Rust's logic::rows::diff.
ListModel {
    id: model
    property int totalCount: 0
    property int revision: 0
    property bool hasFreshOrMarkedUnread: false
    property bool hasPhoneUnread: false
    property string search: ""
    property var allThreads: []

    onSearchChanged: {
        if (syncFiltered())
            revision++
    }

    function normalize(t) {
        const unread = Number(t.unread || 0)
        const fresh = t.fresh === undefined ? unread : Number(t.fresh)
        return {
            threadId: String(t.id || ""),
            title: String(t.title || ""),
            addresses: String(t.addresses || ""),
            snippet: String(t.snippet || ""),
            date: Number(t.date || 0),
            unread: unread,
            fresh: fresh,
            group: Boolean(t.group),
            photo: String(t.photo || ""),
            isChat: Boolean(t.isChat),
            app: String(t.app || ""),
            appName: String(t.appName || ""),
            appIcon: String(t.appIcon || ""),
            canReply: t.canReply === undefined ? true : Boolean(t.canReply),
            lastSender: String(t.lastSender || ""),
            active: t.active === undefined ? true : Boolean(t.active),
            markedUnread: Boolean(t.markedUnread),
            archived: Boolean(t.archived)
        }
    }

    function toObject(r) {
        return {
            id: r.threadId,
            title: r.title,
            addresses: r.addresses,
            snippet: r.snippet,
            date: r.date,
            unread: r.unread,
            fresh: r.fresh,
            group: r.group,
            photo: r.photo,
            isChat: r.isChat,
            app: r.app,
            appName: r.appName,
            appIcon: r.appIcon,
            canReply: r.canReply,
            lastSender: r.lastSender,
            active: r.active,
            markedUnread: r.markedUnread,
            archived: r.archived
        }
    }

    function matchesSearch(q, r) {
        if (q.length === 0)
            return true
        return AppController.textMatches(
            q,
            r.title + " " + r.addresses + " " + r.appName + " " + r.lastSender + " " + r.snippet,
            r.title + " " + r.lastSender
        )
    }

    function syncFiltered() {
        const q = search.trim()
        const next = q.length === 0
            ? allThreads
            : allThreads.filter(r => matchesSearch(q, r))
        const wanted = {}
        const list = []
        for (let i = 0; i < next.length; i++) {
            if (wanted[next[i].threadId] === true)
                continue
            wanted[next[i].threadId] = true
            list.push(next[i])
        }
        let changed = false
        for (let i = count - 1; i >= 0; i--) {
            if (wanted[get(i).threadId] !== true) {
                remove(i)
                changed = true
            }
        }
        const fields = [
            "title", "addresses", "snippet", "date", "unread", "fresh", "group",
            "photo", "isChat", "app", "appName", "appIcon", "canReply",
            "lastSender", "active", "markedUnread", "archived"
        ]
        for (let i = 0; i < list.length; i++) {
            const item = list[i]
            if (i < count && get(i).threadId === item.threadId) {
                const cur = get(i)
                for (let f = 0; f < fields.length; f++) {
                    const k = fields[f]
                    if (cur[k] !== item[k]) {
                        setProperty(i, k, item[k])
                        changed = true
                    }
                }
                continue
            }
            let from = -1
            for (let j = i + 1; j < count; j++) {
                if (get(j).threadId === item.threadId) {
                    from = j
                    break
                }
            }
            if (from >= 0) {
                remove(from)
            }
            insert(i, item)
            changed = true
        }
        return changed
    }

    function setThreads(list) {
        const rows = (list || []).map(normalize)
        allThreads = rows
        totalCount = rows.length
        hasFreshOrMarkedUnread = rows.some(r => r.fresh > 0 || r.markedUnread)
        hasPhoneUnread = rows.some(r => r.unread > 0)
        syncFiltered()
        revision++
    }

    function ids() {
        const out = []
        for (let i = 0; i < count; i++)
            out.push(get(i).threadId)
        return out
    }

    function thread(id) {
        if (!id || id.length === 0)
            return undefined
        for (let i = 0; i < allThreads.length; i++) {
            if (allThreads[i].threadId === id)
                return toObject(allThreads[i])
        }
        return undefined
    }
}
