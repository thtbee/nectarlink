// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Stands in for the Rust MessageThreads in QML tests. Tests set conversations
// with setThreads(), each as the legacy JSON had it: { id, title, addresses,
// snippet, date, unread, fresh, group, photo, isChat, app, appName, appIcon,
// canReply, lastSender, active, markedUnread, archived }. Updates diff in place
// so delegates keep their identity and scroll position.
ListModel {
    property int revision: 0
    property bool hasUnread: false
    property bool hasFreshOrMarked: false

    function toRow(t) {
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

    function toItem(r) {
        return {
            id: r.threadId, title: r.title, addresses: r.addresses, snippet: r.snippet,
            date: r.date, unread: r.unread, fresh: r.fresh, group: r.group, photo: r.photo,
            isChat: r.isChat, app: r.app, appName: r.appName, appIcon: r.appIcon,
            canReply: r.canReply, lastSender: r.lastSender, active: r.active,
            markedUnread: r.markedUnread, archived: r.archived
        }
    }

    function setThreads(threads) {
        const wanted = {}
        const list = []
        for (let i = 0; i < threads.length; i++) {
            const row = toRow(threads[i])
            if (wanted[row.threadId] === true)
                continue
            wanted[row.threadId] = true
            list.push(row)
        }
        let changed = false
        for (let i = count - 1; i >= 0; i--) {
            if (wanted[get(i).threadId] !== true) {
                remove(i)
                changed = true
            }
        }
        for (let i = 0; i < list.length; i++) {
            const next = list[i]
            if (i < count && get(i).threadId === next.threadId) {
                const cur = get(i)
                for (const k in next) {
                    if (cur[k] !== next[k]) {
                        setProperty(i, k, next[k])
                        changed = true
                    }
                }
                continue
            }
            let from = -1
            for (let j = i + 1; j < count; j++) {
                if (get(j).threadId === next.threadId) {
                    from = j
                    break
                }
            }
            if (from >= 0) {
                move(from, i, 1)
                changed = true
                const cur = get(i)
                for (const k in next) {
                    if (cur[k] !== next[k]) {
                        setProperty(i, k, next[k])
                    }
                }
            } else {
                insert(i, next)
                changed = true
            }
        }
        let anyUnread = false
        let anyFreshOrMarked = false
        for (let i = 0; i < count; i++) {
            const r = get(i)
            if (r.unread > 0)
                anyUnread = true
            if (r.fresh > 0 || r.markedUnread)
                anyFreshOrMarked = true
        }
        hasUnread = anyUnread
        hasFreshOrMarked = anyFreshOrMarked
        if (changed)
            revision++
    }

    function items() {
        const out = []
        for (let i = 0; i < count; i++)
            out.push(toItem(get(i)))
        return out
    }

    function ids() {
        const out = []
        for (let i = 0; i < count; i++)
            out.push(get(i).threadId)
        return out
    }

    function getById(id) {
        for (let i = 0; i < count; i++) {
            const r = get(i)
            if (r.threadId === id)
                return toItem(r)
        }
        return null
    }
}
