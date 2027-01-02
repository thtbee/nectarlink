// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
            compare(seg.options.map((o) => o.value), ["camera", "screen", "file", "pc_window"])

            // Video file is Windows only: off Linux and macOS it isn't offered.
            Webcam.videoFileSupported = false
            compare(seg.options.map((o) => o.value), ["camera", "screen", "pc_window"])
        }

        function test_the_auto_start_switch_is_off_and_only_for_the_phones_camera() {
            const page = makeCameraPage()
            const row = findChild(page, "webcamAutoStartRow")
            const toggle = findChild(page, "webcamAutoStartToggle")
            verify(row && toggle)
            verify(row.visible)
            verify(!toggle.checked)
            toggle.toggled(true)
            verify(Webcam.autoStart)
            verify(toggle.checked)

            // A video or a window starts by hand.
            Webcam.source = "file"
            verify(!row.visible)
            Webcam.source = "camera"
            verify(row.visible)

            // Linux and macOS can't tell yet that an app opened the camera.
            Webcam.autoStartSupported = false
            verify(!row.visible)
        }

        function test_the_cameras_controls_show_only_when_it_has_them() {
            const page = makeCameraPage()
            const focusRow = findChild(page, "webcamFocusRow")
            const distanceRow = findChild(page, "webcamFocusDistanceRow")
            const exposureRow = findChild(page, "webcamExposureRow")
            const lockRow = findChild(page, "webcamExposureLockRow")
            const balanceRow = findChild(page, "webcamBalanceRow")
            verify(focusRow && distanceRow && exposureRow && lockRow && balanceRow)
            verify(!focusRow.visible && !exposureRow.visible && !balanceRow.visible, "nothing streams")

            Webcam.controls = JSON.stringify({
                focus: { tap: true, modes: ["continuous", "locked", "manual"], mode: "continuous", distance: 500 },
                exposure: { min: -200, max: 200, step: 50, value: 50, canLock: true, locked: false },
                whiteBalance: { modes: ["auto", "daylight"], mode: "auto" }
            })
            verify(focusRow.visible)
            verify(!distanceRow.visible, "only for manual focus")
            verify(exposureRow.visible)
            verify(lockRow.visible)
            verify(balanceRow.visible)

            findChild(page, "webcamFocusSegmented").picked("locked")
            compare(Webcam.focusModes, ["locked"])
            findChild(page, "webcamExposureSlider").moved(100)
            compare(Webcam.exposures, [100])
            findChild(page, "webcamExposureLockToggle").toggled(true)
            compare(Webcam.exposureLocks, [true])
            findChild(page, "webcamBalanceSegmented").picked("daylight")
            compare(Webcam.whiteBalances, ["daylight"])

            // Manual focus has a distance; a camera with no lock has no lock row.
            Webcam.controls = JSON.stringify({
                focus: { tap: false, modes: ["continuous", "manual"], mode: "manual", distance: 300 },
                exposure: { min: 0, max: 0, step: 1, value: 0, canLock: false, locked: false },
                whiteBalance: null
            })
            verify(distanceRow.visible)
            findChild(page, "webcamFocusDistanceSlider").moved(400)
            compare(Webcam.focusDistances, [400])
            verify(!lockRow.visible)
            verify(!balanceRow.visible)

            // The stream ends, and the controls go.
            Webcam.controls = ""
            verify(!focusRow.visible && !exposureRow.visible && !balanceRow.visible)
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
            const before = Webcam.refreshWindowsCalls
            refreshBtn.clicked()
            compare(Webcam.refreshWindowsCalls, before + 1)

            Webcam.selectPcWindow("win-2", "Editor")
            compare(windowRow.description, "Editor")
        }

        // #1351: the list was read once (at startup, or when the source was
        // picked) and never again, so windows opened later never showed.
        function test_window_list_is_read_whenever_the_row_shows() {
            const page = makeCameraPage()
            const seg = findChild(page, "webcamSourceSegmented")
            const windowRow = findChild(page, "webcamPcWindowRow")
            const repeater = findChild(page, "webcamPcWindowRepeater")
            const timer = findChild(page, "webcamWindowListTimer")
            verify(seg && windowRow && repeater && timer)
            compare(Webcam.refreshWindowsCalls, 0, "not listed while another source shows")
            verify(!timer.running)

            seg.picked("pc_window")
            verify(windowRow.visible)
            compare(Webcam.refreshWindowsCalls, 1, "listed as the row shows")
            verify(timer.running)
            compare(repeater.count, 0)

            // The windows Rust sends, as webcam::pc_windows_json writes them.
            Webcam.pcWindows = '[{"id":"1a2b:3c:4d","title":"Browser"},{"id":"5e:6f:70","title":"Editor"}]'
            compare(repeater.count, 2)
            compare(repeater.itemAt(1).text, "Editor")

            // Still open: read again on its own.
            tryVerify(() => Webcam.refreshWindowsCalls >= 2, 4500, "read again while the row stays up")

            // Away and back: read again at once.
            seg.picked("camera")
            verify(!timer.running)
            const away = Webcam.refreshWindowsCalls
            seg.picked("pc_window")
            compare(Webcam.refreshWindowsCalls, away + 1)

            // Not JSON (before the first refresh): an empty list, not an error.
            Webcam.pcWindows = ""
            compare(repeater.count, 0)
        }

        // A paired PC has no camera to lend, so it isn't offered as the phone.
        function test_only_phones_can_be_the_webcams_phone() {
            DeviceList.append({ deviceId: "pc", name: "Desk", kind: "desktop", os: "windows", online: true, proximity: "", awayControl: false })
            DeviceList.append({ deviceId: "a", name: "Pixel", kind: "phone", os: "android", online: true, proximity: "", awayControl: false })
            DeviceList.revision += 1
            const page = makeCameraPage()
            const row = findChild(page, "webcamPhoneRow")
            verify(row)
            verify(!row.visible, "one phone is no choice")

            DeviceList.append({ deviceId: "b", name: "Tab", kind: "tablet", os: "android", online: true, proximity: "", awayControl: false })
            DeviceList.revision += 1
            tryVerify(() => row.visible)
            const chips = findChild(page, "webcamPhoneRepeater")
            compare(chips.count, 2)
            compare(chips.itemAt(0).text, "Pixel")
            compare(chips.itemAt(1).text, "Tab")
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
