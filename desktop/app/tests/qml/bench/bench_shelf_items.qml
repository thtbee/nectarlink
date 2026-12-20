// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest

// H5 measurement for S-MODELS-HOT shelfItems, the QML half; the bridge half
// is the shelf_items_update_cost Rust test in bridge/clipboard_overlays.rs.
// Not named tst_*, so scripts/qml-tests.ps1 skips it. Run it alone:
//
//   qmltestrunner -platform offscreen -input desktop/app/tests/qml/bench/bench_shelf_items.qml
//
// Each benchmark_ prints msecs per iteration. It needs nothing from the app.
//
// - parse_old: what one Shelf change costs QML: JSON.parse of the whole
//   object (the current clip's preview included), then what ShelfWindow
//   works out from it again (devices sorted online first, the ones that take
//   clips, the drop zones, the files matching the search).
// - files_old: the Recent received files card while open. Every change gives
//   its Repeater a new array, so its rows are made again, also when only a
//   device or the clip changed.
//
// With ShelfItems each part is its own property, so a change runs only the
// bindings over that part, and the files are a model:
// - parse_new: a device went offline, now: only what ShelfWindow derives
//   from the devices runs again, over the list Rust hands over (turning the
//   QVariantList into it is not timed here; its Rust half is
//   shelf_items_update_cost). The files' Repeater does nothing.
// - files_received_old / files_received_new: a file received, before (a new
//   array, all 5 rows made again) and now (one row inserted, the oldest
//   removed, the other 4 delegates kept).
TestCase {
    id: bench
    name: "ShelfItemsBench"
    when: windowShown

    readonly property int devices: 3
    readonly property int previewKb: 32

    property string payload: ""
    property var devicesNow: []
    property int tick: 0

    function shelf(n) {
        const devices = []
        for (let i = 0; i < bench.devices; i++)
            devices.push({ id: "d" + i, name: "Device " + i, isPc: i % 2 === 1, online: (i + n) % 2 === 0, canClip: true })
        const files = []
        for (let i = 0; i < 5; i++) {
            files.push({
                name: "received " + (n + i) + ".jpg",
                path: "C:\\Users\\someone\\Downloads\\NectarLink\\received " + (n + i) + ".jpg",
                size: 1234567 + i,
                deviceName: "Pixel 9"
            })
        }
        const media = (shot) => ({
            id: String(1000 + n),
            name: shot ? "Screenshot_" + n + ".png" : "PXL_" + n + ".jpg",
            date: 1765000000000 + n,
            thumbUrl: "file:///C:/Users/someone/AppData/Local/NectarLink/thumbs/" + n + ".jpg",
            localPath: ""
        })
        return {
            hasDevice: true,
            deviceId: "d0",
            deviceName: "Device 0",
            deviceIsPc: false,
            online: true,
            devices: devices,
            latestPhoto: media(false),
            latestScreenshot: media(true),
            currentClip: {
                id: "clip-" + n, kind: "image", text: "",
                imageDataUrl: "data:image/png;base64," + "A".repeat(bench.previewKb * 1024),
                deviceName: "Pixel 9", localPath: ""
            },
            recentFiles: files
        }
    }

    // ShelfWindow's bindings over shelfData, as they read it.
    function derive(data, query) {
        const sorted = (data.devices || []).slice()
        sorted.sort((a, b) => (b.online ? 1 : 0) - (a.online ? 1 : 0))
        const clipSend = sorted.filter(d => d.canClip !== false)
        const zones = clipSend.map(d => ({ key: d.id, name: d.name, isPc: Boolean(d.isPc), online: Boolean(d.online), all: false }))
        const files = (data.recentFiles || []).filter(f => f.name.toLowerCase().indexOf(query) >= 0)
        return sorted.length + clipSend.length + zones.length + files.length
            + (data.latestPhoto ? 1 : 0) + (data.latestScreenshot ? 1 : 0) + (data.currentClip ? 1 : 0)
    }

    ListModel { id: files }

    Item {
        id: host
        width: 360
        height: 400
        Column {
            Repeater {
                id: oldFiles
                delegate: Row {
                    id: oldRow
                    required property var modelData
                    Text { text: oldRow.modelData.name; width: 240; elide: Text.ElideRight }
                    Text { text: String(oldRow.modelData.size) }
                }
            }
            Repeater {
                id: newFiles
                model: files
                delegate: Row {
                    id: newRow
                    required property string name
                    required property real size
                    Text { text: newRow.name; width: 240; elide: Text.ElideRight }
                    Text { text: String(newRow.size) }
                }
            }
        }
    }

    function initTestCase() {
        bench.payload = JSON.stringify(bench.shelf(0))
        const start = JSON.parse(bench.payload)
        oldFiles.model = start.recentFiles
        bench.devicesNow = start.devices
        for (const f of start.recentFiles)
            files.append({ name: f.name, path: f.path, size: f.size, deviceName: f.deviceName })
        console.log("[PERF] shelf items bench:", bench.devices, "devices,", bench.payload.length, "chars of JSON")
    }

    function benchmark_parse_old() {
        const data = JSON.parse(bench.payload)
        verify(bench.derive(data, "") > 0)
    }

    function benchmark_parse_new() {
        // The devices part alone, as ShelfWindow derives from it.
        const devices = bench.devicesNow.slice()
        devices[bench.tick % bench.devices] = Object.assign({}, devices[bench.tick % bench.devices],
                                                            { online: (bench.tick % 2) === 0 })
        bench.tick++
        const sorted = devices.slice()
        sorted.sort((a, b) => (b.online ? 1 : 0) - (a.online ? 1 : 0))
        const clipSend = sorted.filter(d => d.canClip !== false)
        const zones = clipSend.map(d => ({ key: d.id, name: d.name, isPc: Boolean(d.isPc), online: Boolean(d.online), all: false }))
        verify(sorted.length + zones.length > 0)
    }

    function benchmark_files_received_old() {
        const data = JSON.parse(bench.payload)
        data.recentFiles.unshift({ name: "new " + bench.tick + ".jpg", path: "C:\\new " + bench.tick, size: bench.tick, deviceName: "Pixel 9" })
        data.recentFiles.length = 5
        bench.tick++
        oldFiles.model = data.recentFiles
        compare(oldFiles.count, 5)
    }

    function benchmark_files_received_new() {
        files.insert(0, { name: "new " + bench.tick + ".jpg", path: "C:\\new " + bench.tick, size: bench.tick, deviceName: "Pixel 9" })
        files.remove(5)
        bench.tick++
        compare(newFiles.count, 5)
    }

    function benchmark_files_old() {
        // A device went offline: the whole object again, the files' rows made again.
        const data = JSON.parse(bench.payload)
        data.devices[bench.tick % bench.devices].online = (bench.tick % 2) === 0
        bench.tick++
        oldFiles.model = data.recentFiles
        compare(oldFiles.count, 5)
    }
}
