// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Stands in for the Rust MessageItems in QML tests. Tests pass messages oldest
// first via setMessages(), as the legacy JSON had them; the model stores them
// newest first (matching ListView.BottomToTop) with hasPrev/prevDate/prevSender
// and diffs in place so existing bubbles keep their delegates and scroll place.
ListModel {
    property int revision: 0

    function toRow(m, before) {
        return {
            messageId: String(m.id || ""),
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
        }
    }

    function toItem(r) {
        return {
            id: r.messageId,
            body: r.body,
            date: r.date,
            outgoing: r.outgoing,
            status: r.status,
            images: r.images.length <= 2 ? [] : JSON.parse(r.images),
            audios: r.audios.length <= 2 ? [] : JSON.parse(r.audios),
            attachments: r.attachments,
            sender: r.sender.length > 0 ? r.sender : null,
            code: r.code.length > 0 ? r.code : null
        }
    }

    function setMessages(messagesOldestFirst) {
        const wanted = {}
        const list = []
        for (let i = messagesOldestFirst.length - 1; i >= 0; i--) {
            const before = i > 0 ? messagesOldestFirst[i - 1] : null
            const row = toRow(messagesOldestFirst[i], before)
            if (wanted[row.messageId] === true)
                continue
            wanted[row.messageId] = true
            list.push(row)
        }
        let changed = false
        for (let i = count - 1; i >= 0; i--) {
            if (wanted[get(i).messageId] !== true) {
                remove(i)
                changed = true
            }
        }
        for (let i = 0; i < list.length; i++) {
            const next = list[i]
            if (i < count && get(i).messageId === next.messageId) {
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
                if (get(j).messageId === next.messageId) {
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
        if (changed)
            revision++
    }

    function indexOfId(id) {
        for (let i = 0; i < count; i++) {
            if (get(i).messageId === id)
                return i
        }
        return -1
    }

    function idAt(row) {
        return row >= 0 && row < count ? get(row).messageId : ""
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

    function items() {
        const out = []
        for (let i = count - 1; i >= 0; i--)
            out.push(toItem(get(i)))
        return out
    }
}
