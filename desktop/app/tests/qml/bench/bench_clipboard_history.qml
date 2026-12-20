// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest

// H5 measurement for S-MODELS-PILOT, the QML half; the bridge half is the
// clipboard_history_update_cost Rust test in bridge/clipboard_history.rs.
// Not named tst_*, so scripts/qml-tests.ps1 skips it. Run it alone:
//
//   qmltestrunner -platform offscreen -input desktop/app/tests/qml/bench/bench_clipboard_history.qml
//
// Each benchmark_ prints msecs per iteration. It needs nothing from the app,
// so the same file times the old and new ways on one Qt build.
//
// - parse: what one clipboard change cost QML before (JSON.parse of the
//   whole history, previews included, then the Shelf's pinned and recent
//   split) against the JS left now (the same split over the objects
//   items() hands over; turning the QVariantList into them is not timed
//   here, its Rust half is items_of in the Rust test).
// - delegates: Home's clipboard sheet while open. Before, every change gave
//   its Repeater a new array, so every row was made again; now one row of
//   the model changes and only its bindings run.
TestCase {
    id: bench
    name: "ClipboardHistoryBench"
    when: windowShown

    // 500 as asked for the H5 tape; the core keeps 50 unpinned clips, so
    // also run it with 50 (edit here).
    readonly property int clips: 500
    readonly property int previewKb: 32
    readonly property int imageEvery: 4

    property string payload: ""
    property var parsed: []
    property int tick: 0

    function clip(n) {
        const image = n % bench.imageEvery === 0
        return {
            id: "c" + n,
            kind: image ? "image" : "text",
            text: image ? "" : "clip " + n + ": some copied text, a link or a note",
            imageDataUrl: image ? "data:image/png;base64," + "A".repeat(bench.previewKb * 1024) : "",
            deviceName: "Pixel",
            incoming: true,
            timestamp: 1765000000 + n,
            pinned: false
        }
    }

    ListModel { id: rows }

    Item {
        id: host
        width: 560
        height: 800
        Column {
            Repeater {
                id: oldRepeater
                delegate: Row {
                    id: oldRow
                    required property var modelData
                    Text { text: oldRow.modelData.pinned ? "Pinned" : oldRow.modelData.deviceName }
                    Text { text: oldRow.modelData.text; width: 300; elide: Text.ElideRight }
                    Image { source: oldRow.modelData.imageDataUrl; asynchronous: true; width: 40; height: 40 }
                }
            }
            Repeater {
                id: newRepeater
                delegate: Row {
                    id: newRow
                    required property string text
                    required property string imageDataUrl
                    required property string deviceName
                    required property bool pinned
                    Text { text: newRow.pinned ? "Pinned" : newRow.deviceName }
                    Text { text: newRow.text; width: 300; elide: Text.ElideRight }
                    Image { source: newRow.imageDataUrl; asynchronous: true; width: 40; height: 40 }
                }
            }
        }
    }

    function initTestCase() {
        const list = []
        for (let n = 1; n <= bench.clips; n++)
            list.push(bench.clip(n))
        bench.payload = JSON.stringify(list)
        bench.parsed = JSON.parse(bench.payload)
        for (const c of list) {
            rows.append({
                clipId: c.id, kind: c.kind, text: c.text, imageDataUrl: c.imageDataUrl,
                deviceName: c.deviceName, incoming: c.incoming, timestamp: c.timestamp, pinned: c.pinned
            })
        }
        // Both lists start full, so each benchmark times an update, not the first fill.
        oldRepeater.model = bench.parsed
        newRepeater.model = rows
        console.log("[PERF] clipboard history bench:", bench.clips, "clips,",
                    bench.payload.length, "chars of JSON")
    }

    function benchmark_parse_old() {
        const history = JSON.parse(bench.payload)
        const pinned = history.filter(c => c.pinned)
        const recent = history.filter(c => !c.pinned)
        verify(pinned.length + recent.length === bench.clips)
    }

    function benchmark_parse_new() {
        const history = bench.parsed
        const pinned = history.filter(c => c.pinned)
        const recent = history.filter(c => !c.pinned)
        verify(pinned.length + recent.length === bench.clips)
    }

    function benchmark_delegates_old() {
        // A pin, as before: the whole history again, every row made again.
        const history = JSON.parse(bench.payload)
        const row = history[bench.tick % bench.clips]
        row.pinned = !row.pinned
        bench.tick++
        oldRepeater.model = history
        compare(oldRepeater.count, bench.clips)
    }

    function benchmark_delegates_new() {
        // A pin, now: one row changes. It flips that row's own value, so every
        // call is a real change (a set to the same value would run no bindings).
        const index = bench.tick % bench.clips
        rows.setProperty(index, "pinned", !rows.get(index).pinned)
        bench.tick++
        compare(newRepeater.count, bench.clips)
    }
}
