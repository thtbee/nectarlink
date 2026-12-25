// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
pragma Singleton
import QtQuick

// Stands in for the Rust ClipboardHistory in QML tests. Tests set the clips
// with setClips(), each as the history JSON had it:
// { id, kind, text, imageDataUrl, deviceName, incoming, timestamp, pinned }.
ListModel {
    property int unpinnedCount: 0
    property int revision: 0

    function setClips(clips) {
        clear()
        for (const c of clips) {
            append({
                clipId: String(c.id || ""),
                kind: String(c.kind || "text"),
                text: String(c.text || ""),
                imageDataUrl: String(c.imageDataUrl || ""),
                deviceName: String(c.deviceName || ""),
                incoming: Boolean(c.incoming),
                timestamp: Number(c.timestamp || 0),
                pinned: Boolean(c.pinned)
            })
        }
        unpinnedCount = clips.filter(c => !c.pinned).length
        revision++
    }

    function items() {
        const out = []
        // Not `count`: a binding would follow it, and see the list half filled. The
        // real one changes only with `revision`.
        const rows = rowCount()
        for (let i = 0; i < rows; i++) {
            const r = get(i)
            out.push({
                id: r.clipId, kind: r.kind, text: r.text, imageDataUrl: r.imageDataUrl,
                deviceName: r.deviceName, incoming: r.incoming, timestamp: r.timestamp, pinned: r.pinned
            })
        }
        return out
    }
}
