// SPDX-License-Identifier: GPL-3.0-or-later
pragma Singleton
import QtQuick

// Stands in for the Rust MessageItems in QML tests. Tests pass messages oldest
// first via setMessages(), shaped like the old Messages.messages JSON:
// { id, body, date, outgoing, status, images, audios, attachments, sender, code }.
// The model stores them newest first with hasPrev/prevDate/prevSender and diffs
// in place so ListView keeps delegates and scroll position, matching Rust.
ListModel {
    id: model
    property int revision: 0

    function encodeJsonArray(value) {
        if (!value || value.length === 0)
            return ""
        return JSON.stringify(value)
    }

    function setMessages(oldestFirst) {
        const src = oldestFirst || []
        const list = []
        const wanted = {}
        for (let i = src.length - 1; i >= 0; i--) {
            const m = src[i]
            const id = String(m.id || "")
            if (wanted[id] === true)
                continue
            wanted[id] = true
            const before = i > 0 ? src[i - 1] : null
            list.push({
                messageId: id,
                body: String(m.body || ""),
                date: Number(m.date || 0),
                outgoing: Boolean(m.outgoing),
                status: String(m.status || ""),
                images: encodeJsonArray(m.images),
                audios: encodeJsonArray(m.audios),
                attachments: Number(m.attachments || 0),
                sender: String(m.sender || ""),
                code: String(m.code || ""),
                hasPrev: before !== null,
                prevDate: before ? Number(before.date || 0) : 0,
                prevSender: before ? String(before.sender || "") : ""
            })
        }

        let changed = false
        for (let i = count - 1; i >= 0; i--) {
            if (wanted[get(i).messageId] !== true) {
                remove(i)
                changed = true
            }
        }
        const fields = [
            "body", "date", "outgoing", "status", "images", "audios",
            "attachments", "sender", "code", "hasPrev", "prevDate", "prevSender"
        ]
        for (let i = 0; i < list.length; i++) {
            const item = list[i]
            if (i < count && get(i).messageId === item.messageId) {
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
                if (get(j).messageId === item.messageId) {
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
        if (changed)
            revision++
    }

    // Oldest first, as MessagesPage.messageOrder expects.
    function ids() {
        const out = []
        for (let i = count - 1; i >= 0; i--)
            out.push(get(i).messageId)
        return out
    }

    function indexOfId(id) {
        if (!id || id.length === 0)
            return -1
        for (let i = 0; i < count; i++) {
            if (get(i).messageId === id)
                return i
        }
        return -1
    }

    // Non-empty bodies of `wanted`, oldest first, joined by newlines.
    function textOf(wanted) {
        if (!wanted || wanted.length === 0)
            return ""
        const out = []
        for (let i = count - 1; i >= 0; i--) {
            const r = get(i)
            if (wanted.indexOf(r.messageId) >= 0 && r.body.length > 0)
                out.push(r.body)
        }
        return out.join("\n")
    }
}
