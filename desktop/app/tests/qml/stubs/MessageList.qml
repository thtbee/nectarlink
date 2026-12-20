// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Stands in for the Rust MessageList in QML tests. Tests pass oldest-first
// message objects shaped like the old messages JSON to setMessages(); the
// model stores them newest-first with hasPrev/prevDate/prevSender and diffs
// in place so unchanged bubble delegates keep their identity.
ListModel {
    property int orderRevision: 0

    function buildRows(messages) {
        const out = []
        const seen = {}
        for (let i = messages.length - 1; i >= 0; i--) {
            const m = messages[i]
            const id = String(m.id || "")
            if (seen[id] === true)
                continue
            seen[id] = true
            const before = i > 0 ? messages[i - 1] : null
            out.push({
                messageId: id,
                body: String(m.body || ""),
                date: Number(m.date || 0),
                outgoing: Boolean(m.outgoing),
                status: String(m.status || ""),
                images: JSON.stringify(m.images || []),
                audios: JSON.stringify(m.audios || []),
                attachments: Number(m.attachments || 0),
                sender: m.sender ? String(m.sender) : "",
                code: m.code ? String(m.code) : "",
                hasPrev: before !== null,
                prevDate: before ? Number(before.date || 0) : 0,
                prevSender: before && before.sender ? String(before.sender) : ""
            })
        }
        return out
    }

    function setMessages(messages) {
        const list = buildRows(messages)
        const wanted = {}
        for (let i = 0; i < list.length; i++)
            wanted[list[i].messageId] = true
        let orderChanged = false
        for (let i = count - 1; i >= 0; i--) {
            if (wanted[get(i).messageId] !== true) {
                remove(i)
                orderChanged = true
            }
        }
        for (let i = 0; i < list.length; i++) {
            const next = list[i]
            if (i < count && get(i).messageId === next.messageId) {
                const cur = get(i)
                for (const key in next) {
                    if (cur[key] !== next[key])
                        setProperty(i, key, next[key])
                }
                continue
            }
            let from = -1
            for (let j = i + 1; j < count; j++) {
                if (get(j).messageId === next.messageId) {
                    from = j
                    break
                }
            }
            if (from >= 0) {
                move(from, i, 1)
                orderChanged = true
                const cur = get(i)
                for (const key in next) {
                    if (cur[key] !== next[key])
                        setProperty(i, key, next[key])
                }
            } else {
                insert(i, next)
                orderChanged = true
            }
        }
        if (orderChanged)
            orderRevision++
    }

    function indexOfId(id) {
        for (let i = 0; i < count; i++) {
            if (get(i).messageId === id)
                return i
        }
        return -1
    }

    function order() {
        const out = []
        for (let i = count - 1; i >= 0; i--)
            out.push(get(i).messageId)
        return out
    }

    function textOf(ids) {
        const wanted = {}
        for (let i = 0; i < ids.length; i++)
            wanted[ids[i]] = true
        const out = []
        for (let i = count - 1; i >= 0; i--) {
            const r = get(i)
            if (wanted[r.messageId] === true && r.body.length > 0)
                out.push(r.body)
        }
        return out.join("\n")
    }
}
