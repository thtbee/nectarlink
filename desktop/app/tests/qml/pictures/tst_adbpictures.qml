// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtTest
import app.nectarlink

// Draws the adb page (#1733) for a person to look at, as tst_pictures.qml draws Home: each
// look is a PNG in the folder this runs in. "mirrored" is in Arabic when the runner is
// given that translation.
Item {
    id: root
    width: 1100
    height: 760

    FontLoader { source: "../../../../../assets/fonts/Figtree.ttf" }
    FontLoader { source: "../../../../../assets/fonts/SpaceMono-Regular.ttf" }
    FontLoader { source: "../../../../../assets/fonts/InstrumentSerif-Regular.ttf" }

    Rectangle {
        id: frame
        property bool mirrored: false
        height: root.height
        // What the main window has behind a page, so the cards stand out as they do there.
        color: Theme.bloomLight ? Theme.tonedSurface : Theme.graphite ? Theme.surfaceContainerLow : Theme.surface
        LayoutMirroring.enabled: mirrored
        LayoutMirroring.childrenInherit: true
    }

    Component {
        id: pageComponent
        AdbPage {
            anchors.fill: parent
            active: true
            deviceId: "phone-1"
            deviceName: "Pixel 9"
        }
    }

    TestCase {
        name: "AdbPictures"
        when: windowShown

        readonly property string model: "[ro.product.manufacturer]: [Google]\n[ro.product.model]: [Pixel 9]\n"
        function connected(how) {
            return { kind: "ready", action: "", text: how === "Wi-Fi"
                ? qsTranslate("AdbCommands", "%1 is connected to adb by Wi-Fi").arg("Pixel 9")
                : qsTranslate("AdbCommands", "%1 is connected to adb by USB").arg("Pixel 9") }
        }
        function logcat() {
            let lines = ""
            for (let i = 0; i < 400; i++)
                lines += "12-26 18:04:" + String(i % 60).padStart(2, "0") + ".512  1842  " + (2000 + i)
                    + (i % 9 === 0 ? " W ActivityManager: Slow operation: 153ms so far, now at startProcess: returned from zygote! (com.example.notes/u0a214)\n"
                                   : " D WifiService: scan result " + i + "\n")
            return lines
        }

        function cleanup() {
            AdbCommands.reset()
            frame.mirrored = false
            Preferences.theme = "bloom"
            Preferences.colorMode = "light"
        }

        function test_adb_data() {
            const done = { ended: { kind: "exit", code: 0 }, status: connected("USB") }
            const running = { running: true, started: true, status: connected("Wi-Fi") }
            const failed = { ended: { kind: "exit", code: 1 }, status: connected("USB") }
            return [
                { tag: "light", line: "shell getprop | grep ro.product", output: model, fields: done, saved: true },
                { tag: "dark", mode: "dark", line: "shell getprop | grep ro.product", output: model, fields: done, saved: true },
                { tag: "graphite", theme: "graphite", line: "shell getprop | grep ro.product", output: model, fields: done, saved: true },
                { tag: "700-wide", width: 700, line: "shell getprop | grep ro.product", output: model, fields: done, saved: true },
                { tag: "long-output", line: "logcat", output: logcat(), cut: true, fields: running, saved: true },
                { tag: "installing", line: "install \"C:\\Downloads\\Big game.apk\"", output: "", saved: true, ranFor: 134,
                  fields: Object.assign({ progress: { step: "toPhone", done: 2345052143, total: 4187593113, speed: 32505856 } }, running) },
                { tag: "installing-dark", mode: "dark", line: "install a.apk", output: "", saved: true, ranFor: 190,
                  fields: Object.assign({ progress: { step: "installing", done: 1, total: 1, speed: 0 } }, running) },
                { tag: "filter-and-save", width: 700, line: "logcat", output: logcat(), saved: false, ranFor: 3725, filter: "activitymanager",
                  fields: Object.assign({ saving: "C:\\Users\\me\\Downloads\\adb 2026-12-28 14-05.txt" }, running) },
                { tag: "no-debugging", line: "", output: "", saved: false, fields: { status: { kind: "todo", action: "",
                    text: qsTranslate("AdbCommands", "adb doesn't see %1. In its Developer options, turn on USB debugging and plug it in, or turn on Wireless debugging.").arg("Pixel 9") } } },
                { tag: "mirrored", mirrored: true, line: "shell rm /sdcard/a.txt",
                  output: "rm: /sdcard/a.txt: No such file or directory\n", fields: failed, saved: true }
            ]
        }
        function test_adb(data) {
            Preferences.theme = data.theme || "bloom"
            Preferences.colorMode = data.mode || "light"
            frame.width = data.width || root.width
            frame.mirrored = data.mirrored === true
            AdbCommands.enabled = true
            if (data.saved)
                AdbCommands.saved = JSON.stringify([
                    { id: "adb-1", name: "Phone model", command: "shell getprop | grep ro.product" },
                    { id: "adb-2", name: "Stay awake while charging", command: "shell svc power stayon true" },
                    { id: "adb-3", name: "logcat", command: "logcat" }
                ])
            AdbCommands.write(data.output)
            const page = createTemporaryObject(pageComponent, frame)
            verify(page)
            if (data.cut)
                AdbCommands.forget(data.output.indexOf("\n") + 1)
            AdbCommands.ranFor = data.ranFor || 0
            AdbCommands.show(data.fields)
            if (data.filter) {
                page.filter(true)
                findChild(page, "adbFilterText").text = data.filter
            }
            findChild(page, "adbCommand").text = data.line
            wait(700)
            let saved = false
            frame.grabToImage(result => { saved = result.saveToFile("adb-" + data.tag + ".png") })
            tryVerify(() => saved, 5000, "the picture is written")
        }
    }
}
