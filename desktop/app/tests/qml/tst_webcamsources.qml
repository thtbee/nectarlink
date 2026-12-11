// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtTest
import app.nectarlink

// Settings -> Camera -> Source (#1351):
// capability gating for Phone screen and platform gating for local PC sources,
// row visibility for each source, and Start button readiness.
Item {
    id: root
    width: 1100
    height: 800

    Component {
        id: pageComponent
        SettingsPage {
            width: root.width
            height: root.height
            active: true
        }
    }

    TestCase {
        name: "WebcamSources"
        when: windowShown

        function makeCameraPage() {
            const page = createTemporaryObject(pageComponent, root)
            verify(page, "SettingsPage loads")
            page.showSection("camera")
            waitForPolish(root.Window.window)
            return page
        }

        function init() {
            Webcam.reset()
            Webcam.phase = "idle"
            DeviceList.clear()
            DeviceList.revision += 1
            Preferences.settingsLayout = "sidebar"
        }

        function cleanup() {
            Webcam.reset()
            DeviceList.clear()
            DeviceList.revision += 1
        }

        function test_source_options_gate_on_capabilities() {
            Webcam.phoneScreenSupported = false
            Webcam.videoFileSupported = false
            Webcam.pcWindowSupported = false
            Webcam.pcScreenSupported = false

            const page = makeCameraPage()
            const seg = findChild(page, "webcamSourceSegmented")
            verify(seg !== null, "source selector exists")
            compare(seg.options.map((o) => o.value), ["camera"])

            // Phone supports camera.screen: Phone screen appears.
            Webcam.phoneScreenSupported = true
            compare(seg.options.map((o) => o.value), ["camera", "screen"])

            // Local PC sources appear when supported on this PC.
            Webcam.videoFileSupported = true
            Webcam.pcWindowSupported = true
            Webcam.pcScreenSupported = true
            compare(seg.options.map((o) => o.value), ["camera", "screen", "file", "pc_window", "pc_screen"])
        }

        function test_selecting_sources_toggles_source_specific_rows() {
            const page = makeCameraPage()
            const seg = findChild(page, "webcamSourceSegmented")
            const lensRow = findChild(page, "webcamCameraLensRow")
            const torchRow = findChild(page, "webcamTorchRow")
            const fileRow = findChild(page, "webcamVideoFileRow")
            const windowRow = findChild(page, "webcamPcWindowRow")
            verify(seg && lensRow && torchRow && fileRow && windowRow)

            // Default: phone camera.
            verify(lensRow.visible)
            verify(torchRow.visible)
            verify(!fileRow.visible)
            verify(!windowRow.visible)

            // Phone screen hides camera lens and torch.
            seg.picked("screen")
            compare(Webcam.source, "screen")
            compare(Webcam.sourceSelects[Webcam.sourceSelects.length - 1], "screen")
            verify(!lensRow.visible)
            verify(!torchRow.visible)
            verify(!fileRow.visible)
            verify(!windowRow.visible)

            // Video file shows file picker row.
            seg.picked("file")
            compare(Webcam.source, "file")
            verify(!lensRow.visible)
            verify(!torchRow.visible)
            verify(fileRow.visible)
            verify(!windowRow.visible)
            compare(fileRow.description, "No video chosen")

            Webcam.chooseVideoFile("C:/Videos/demo.mp4")
            compare(fileRow.description, "demo.mp4")
            const clearBtn = findChild(page, "webcamClearVideoBtn")
            verify(clearBtn && clearBtn.visible)
            clearBtn.clicked()
            compare(Webcam.clearVideoCalls, 1)
            compare(fileRow.description, "No video chosen")

            // PC window shows window list and refresh button.
            Webcam.pcWindows = JSON.stringify([
                { id: "win-1", title: "Browser" },
                { id: "win-2", title: "Editor" }
            ])
            seg.picked("pc_window")
            compare(Webcam.source, "pc_window")
            verify(!fileRow.visible)
            verify(windowRow.visible)

            const refreshBtn = findChild(page, "webcamRefreshWindowsBtn")
            verify(refreshBtn)
            refreshBtn.clicked()
            compare(Webcam.refreshWindowsCalls, 1)

            Webcam.selectPcWindow("win-2", "Editor")
            compare(windowRow.description, "Editor")

            // PC screen hides file and window pickers too.
            seg.picked("pc_screen")
            compare(Webcam.source, "pc_screen")
            verify(!lensRow.visible)
            verify(!torchRow.visible)
            verify(!fileRow.visible)
            verify(!windowRow.visible)
        }

        function test_start_button_tracks_readiness_and_stream_state() {
            Webcam.canStart = false
            const page = makeCameraPage()
            const startBtn = findChild(page, "webcamStartBtn")
            verify(startBtn !== null)
            verify(!startBtn.enabled)

            Webcam.canStart = true
            verify(startBtn.enabled)

            // Even if canStart flips false while streaming, Stop stays enabled.
            Webcam.canStart = false
            Webcam.phase = "streaming"
            verify(startBtn.enabled)
            compare(startBtn.text, "Stop webcam")
        }
    }
}
