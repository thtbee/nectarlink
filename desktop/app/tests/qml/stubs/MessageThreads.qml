// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Stands in for the Rust MessageThreads in QML tests. Tests update the list
// with setThreads(), each row shaped like the old threads JSON:
// { id, title, addresses, snippet, date, unread, fresh, group, photo, isChat,
//   app, appName, appIcon, canReply, lastSender, active, markedUnread, archived }.
// Edits are diffed in place so unchanged delegates keep their identity.
ListModel {
    property int revision: 0
    property int orderRevision: 0
    property bool hasFreshOrMarked: false
    property bool hasPhoneUnread: false

    function rowObject(t) {
        const unread = Number(t.unread || 0)
        return {
            threadId: String(t.id || ""),
            title: String(t.title || ""),
            addresses: String(t.addresses || ""),
            snippet: String(t.snippet || ""),
            date: Number(t.date || 0),
            unread: unread,
            fresh: t.fresh === undefined ? unread : Number(t.fresh),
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

    function itemOf(r) {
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

    function setThreads(threads) {
        const wanted = {}
        const list = []
        for (let i = 0; i < threads.length; i++) {
            const obj = rowObject(threads[i])
            if (wanted[obj.threadId] === true)
                continue
            wanted[obj.threadId] = true
            list.push(obj)
        }
        let changed = false
        let orderChanged = false
        for (let i = count - 1; i >= 0; i--) {
            if (wanted[get(i).threadId] !== true) {
                remove(i)
                changed = true
                orderChanged = true
            }
        }
        for (let i = 0; i < list.length; i++) {
            const next = list[i]
            if (i < count && get(i).threadId === next.threadId) {
                const cur = get(i)
                for (const key in next) {
                    if (cur[key] !== next[key]) {
                        setProperty(i, key, next[key])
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
                orderChanged = true
                changed = true
                const cur = get(i)
                for (const key in next) {
                    if (cur[key] !== next[key])
                        setProperty(i, key, next[key])
                }
            } else {
                insert(i, next)
                orderChanged = true
                changed = true
            }
        }
        hasFreshOrMarked = list.some(r => r.fresh > 0 || r.markedUnread)
        hasPhoneUnread = list.some(r => r.unread > 0)
        if (orderChanged)
            orderRevision++
        if (changed)
            revision++
    }

    function items() {
        const out = []
        for (let i = 0; i < count; i++)
            out.push(itemOf(get(i)))
        return out
    }

    function threadById(id) {
        for (let i = 0; i < count; i++) {
            const r = get(i)
            if (r.threadId === id)
                return itemOf(r)
        }
        return undefined
    }

    function ids() {
        const out = []
        for (let i = 0; i < count; i++)
            out.push(get(i).threadId)
        return out
    }
}
