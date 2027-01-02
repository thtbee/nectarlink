// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Camera: webcam, photos and scans.
SettingsSection {
    id: section
    required property Item page
    required property SettingsLogic settingsLogic
    required property OnDemand webcamVideoPicker
    required property Flickable contentFlickable

    // The paired phones and tablets (`[{ id, name }]`): another PC has no camera to lend.
    // What the streaming phone's camera can do about focus, exposure and
    // white balance, and where those are (docs/protocol/webcam.md §5); null
    // while there is nothing to show.
    readonly property var cameraControls: Webcam.controls.length > 0 ? JSON.parse(Webcam.controls) : null
    readonly property var cameraFocus: cameraControls !== null ? cameraControls.focus : null
    readonly property var cameraExposure: cameraControls !== null ? cameraControls.exposure : null
    readonly property var cameraBalance: cameraControls !== null ? cameraControls.whiteBalance : null
    readonly property var focusLabels: ({
        continuous: qsTranslate("SettingsPage", "Auto"),
        locked: qsTranslate("SettingsPage", "Locked"),
        manual: qsTranslate("SettingsPage", "Manual")
    })
    readonly property var balanceLabels: ({
        auto: qsTranslate("SettingsPage", "Auto"),
        locked: qsTranslate("SettingsPage", "Locked"),
        incandescent: qsTranslate("SettingsPage", "Incandescent"),
        fluorescent: qsTranslate("SettingsPage", "Fluorescent"),
        daylight: qsTranslate("SettingsPage", "Daylight"),
        cloudy: qsTranslate("SettingsPage", "Cloudy")
    })
    // Hundredths of a stop as "+0.3 EV".
    function exposureText(hundredths) {
        const stops = (hundredths / 100).toFixed(1)
        return qsTranslate("SettingsPage", "%1 EV").arg(hundredths > 0 ? "+" + stops : stops)
    }

    readonly property var phones: {
        const out = []
        if (DeviceList.revision < 0)
            return out
        for (let i = 0; i < DeviceList.count; i++) {
            if (settingsLogic.roleOf(DeviceList.roleAt(i, "kind"), DeviceList.roleAt(i, "os")) !== "pc")
                out.push({ id: DeviceList.deviceIdAt(i), name: DeviceList.deviceNameAt(i) })
        }
        return out
    }
    settingsSection: "camera"
    iconPath: page.category("camera").icon
    title: page.sectionTitle("camera")
    subtitle: page.category("camera").subtitle
    groupLabel: page.groupLabelFor("camera")
    onePage: page.onePage
    shown: page.sectionShown("camera")
    isNew: page.newSections.indexOf("camera") >= 0
    chipKind: page.statusOf("camera").kind
    chipText: page.statusOf("camera").text
    prefetch: page.buildRest
    onToggled: page.toggleSection("camera")

    SettingsBody {
        // The one section-wide blocker: apps see the webcam only through the add-on.
        Rectangle {
            visible: Qt.platform.os === "windows" && !Webcam.addonRegistered && DeviceList.count > 0
            width: parent.width
            height: bandRow.implicitHeight + 24
            radius: Theme.graphite ? Theme.radiusSm : Theme.radiusLg
            color: "transparent"
            border.width: 1
            border.color: Theme.warning
            Row {
                id: bandRow
                anchors.left: parent.left
                anchors.leftMargin: 14
                anchors.verticalCenter: parent.verticalCenter
                width: parent.width - 28
                spacing: 10
                StrokeIcon {
                    anchors.verticalCenter: parent.verticalCenter
                    width: 18; height: 18
                    path: StrokeIcons.settingsWarning
                    color: Theme.warning
                }
                Txt {
                    anchors.verticalCenter: parent.verticalCenter
                    width: parent.width - 28 - bandButton.width - 20
                    role: "bodySmall"
                    wrapMode: Text.WordWrap
                    text: qsTranslate("SettingsPage", "Set up the virtual camera add-on so apps can see the webcam.")
                }
                Button {
                    id: bandButton
                    anchors.verticalCenter: parent.verticalCenter
                    variant: "tonal"
                    size: "sm"
                    enabled: !Webcam.addonBusy && !Webcam.addonNeedsProgramFiles
                    text: qsTranslate("SettingsPage", "Set up")
                    onClicked: Webcam.setupAddon()
                }
            }
        }

        FeatureDeviceCards {
            width: parent.width
            logic: settingsLogic
            kinds: ["phone", "tablet"]
            rows: page.featureRows.camera
            uses: ["camera"]
            onOpenPermissions: page.showSection("permissions")
        }

        Card {
            width: parent.width
            Column {
                width: parent.width
                Glides {}
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.video
                    title: qsTranslate("SettingsPage", "Virtual camera add-on")
                    description: Webcam.addonStatus !== ""
                        ? Webcam.addonStatus
                        : Webcam.addonRegistered
                        ? qsTranslate("SettingsPage", "Registered for Zoom, Teams and Meet.")
                        : Webcam.addonNeedsProgramFiles && Updater.onlyMe
                        ? qsTranslate("SettingsPage", "Needs NectarLink installed for everyone on this PC. Your settings and pairings stay.")
                        : Webcam.addonNeedsProgramFiles
                        ? qsTranslate("SettingsPage", "Needs NectarLink in Program Files, its default folder. Reinstall it there; your settings and pairings stay.")
                        : Webcam.addonNeedsSignedApp
                        ? qsTranslate("SettingsPage", "Not in this preview yet. macOS only adds a camera from a signed app.")
                        : Qt.platform.os === "osx"
                        ? qsTranslate("SettingsPage", "One-time setup for Zoom, Teams and Meet. macOS asks you to approve it.")
                        : qsTranslate("SettingsPage", "One-time setup (admin required) for Zoom, Teams and Meet.")
                    Row {
                        spacing: 12
                        Spinner {
                            anchors.verticalCenter: parent.verticalCenter
                            visible: Webcam.addonBusy
                        }
                        Row {
                            anchors.verticalCenter: parent.verticalCenter
                            visible: Webcam.addonRegistered
                            spacing: 6
                            StatusDot {
                                anchors.verticalCenter: parent.verticalCenter
                                online: true
                            }
                            Txt {
                                anchors.verticalCenter: parent.verticalCenter
                                role: "bodySmall"
                                muted: true
                                text: qsTranslate("SettingsPage", "Ready")
                            }
                        }
                        Button {
                            anchors.verticalCenter: parent.verticalCenter
                            visible: Webcam.addonNeedsApproval
                            variant: "tonal"
                            size: "sm"
                            text: qsTranslate("SettingsPage", "Open System Settings")
                            onClicked: Webcam.openApprovalSettings()
                        }
                        Button {
                            objectName: "cameraForEveryone"
                            anchors.verticalCenter: parent.verticalCenter
                            visible: Updater.onlyMe && !Webcam.addonRegistered
                            variant: "tonal"
                            size: "sm"
                            enabled: !Updater.updateBusy
                            text: qsTranslate("SettingsPage", "Install for everyone…")
                            onClicked: Updater.installForEveryone()
                        }
                        Button {
                            anchors.verticalCenter: parent.verticalCenter
                            // A copy for one account never has it, and can't remove everyone's.
                            visible: !Updater.onlyMe
                            variant: Webcam.addonRegistered ? "outline" : "tonal"
                            size: "sm"
                            enabled: !Webcam.addonBusy && (Webcam.addonRegistered
                                || (!Webcam.addonNeedsProgramFiles && !Webcam.addonNeedsSignedApp))
                            text: Webcam.addonRegistered ? qsTranslate("SettingsPage", "Remove") : qsTranslate("SettingsPage", "Set up")
                            onClicked: Webcam.addonRegistered ? Webcam.removeAddon() : Webcam.setupAddon()
                        }
                    }
                }

                Divider { width: parent.width }
                ListRow {
                    objectName: "webcamSourceRow"
                    width: parent.width
                    stackBelow: true
                    iconPath: StrokeIcons.video
                    title: qsTranslate("SettingsPage", "Source")
                    Segmented {
                        objectName: "webcamSourceSegmented"
                        options: [
                            { value: "camera", label: qsTranslate("SettingsPage", "Camera") }
                        ].concat(Webcam.phoneScreenSupported ? [{ value: "screen", label: qsTranslate("SettingsPage", "Phone screen") }] : [])
                         .concat(Webcam.videoFileSupported ? [{ value: "file", label: qsTranslate("SettingsPage", "Video file") }] : [])
                         .concat(Webcam.pcWindowSupported ? [{ value: "pc_window", label: qsTranslate("SettingsPage", "PC window") }] : [])
                        value: Webcam.source
                        onPicked: (value) => Webcam.selectSource(value)
                    }
                }

                Divider {
                    width: parent.width
                    visible: (Webcam.source === "camera" || Webcam.source === "screen") && section.phones.length > 1
                }
                ListRow {
                    id: phoneRow
                    objectName: "webcamPhoneRow"
                    width: parent.width
                    visible: (Webcam.source === "camera" || Webcam.source === "screen") && section.phones.length > 1
                    iconPath: StrokeIcons.phone
                    stackBelow: true
                    title: qsTranslate("SettingsPage", "Phone")
                    Flow {
                        width: phoneRow.trailingRoom
                        spacing: 8
                        Repeater {
                            objectName: "webcamPhoneRepeater"
                            model: section.phones
                            delegate: Chip {
                                required property var modelData
                                interactive: true
                                text: modelData.name
                                verbatim: true
                                selected: Webcam.selectedPhone === modelData.id
                                onClicked: Webcam.selectPhone(modelData.id)
                            }
                        }
                    }
                }

                Divider { width: parent.width; visible: Webcam.source === "camera" }
                ListRow {
                    objectName: "webcamCameraLensRow"
                    width: parent.width
                    visible: Webcam.source === "camera"
                    iconPath: StrokeIcons.camera
                    title: qsTranslate("SettingsPage", "Camera")
                    Segmented {
                        options: [
                            { value: "back", label: qsTranslate("SettingsPage", "Back") },
                            { value: "front", label: qsTranslate("SettingsPage", "Front") }
                        ]
                        value: Webcam.camera
                        onPicked: (value) => Webcam.setCamera(value)
                    }
                }

                Divider { width: parent.width; visible: webcamFocusRow.visible }
                ListRow {
                    id: webcamFocusRow
                    objectName: "webcamFocusRow"
                    width: parent.width
                    visible: Webcam.source === "camera" && section.cameraFocus !== null && section.cameraFocus.modes.length > 0
                    iconPath: StrokeIcons.camera
                    title: qsTranslate("SettingsPage", "Focus")
                    description: section.cameraFocus !== null && section.cameraFocus.tap
                        ? qsTranslate("SettingsPage", "Tap the picture in the camera window to focus there. Press and hold to keep the focus.")
                        : ""
                    Segmented {
                        objectName: "webcamFocusSegmented"
                        options: section.cameraFocus === null ? [] : section.cameraFocus.modes.map(
                            (mode) => ({ value: mode, label: section.focusLabels[mode] }))
                        value: section.cameraFocus === null ? "" : section.cameraFocus.mode
                        onPicked: (value) => Webcam.setFocusMode(value)
                    }
                }
                ListRow {
                    objectName: "webcamFocusDistanceRow"
                    width: parent.width
                    visible: webcamFocusRow.visible && section.cameraFocus.mode === "manual"
                    title: qsTranslate("SettingsPage", "Focus distance")
                    description: qsTranslate("SettingsPage", "From the nearest the camera focuses to far away.")
                    ValueSlider {
                        objectName: "webcamFocusDistanceSlider"
                        width: 220
                        from: 0
                        to: 1000
                        step: 20
                        value: section.cameraFocus === null ? 0 : section.cameraFocus.distance
                        label: qsTranslate("SettingsPage", "Focus distance")
                        valueText: qsTranslate("SettingsPage", "%1%").arg(Math.round(value / 10))
                        onMoved: (next) => Webcam.setFocusDistance(next)
                    }
                }

                Divider { width: parent.width; visible: webcamExposureRow.visible }
                ListRow {
                    id: webcamExposureRow
                    objectName: "webcamExposureRow"
                    width: parent.width
                    visible: Webcam.source === "camera" && section.cameraExposure !== null
                    iconPath: StrokeIcons.flashlight
                    title: qsTranslate("SettingsPage", "Exposure")
                    description: qsTranslate("SettingsPage", "Brighter or darker than the camera's own.")
                    ValueSlider {
                        objectName: "webcamExposureSlider"
                        width: 220
                        from: section.cameraExposure === null ? 0 : section.cameraExposure.min
                        to: section.cameraExposure === null ? 0 : section.cameraExposure.max
                        step: section.cameraExposure === null ? 1 : section.cameraExposure.step
                        value: section.cameraExposure === null ? 0 : section.cameraExposure.value
                        label: qsTranslate("SettingsPage", "Exposure")
                        valueText: section.exposureText(value)
                        onMoved: (next) => Webcam.setExposure(next)
                    }
                }
                ListRow {
                    objectName: "webcamExposureLockRow"
                    width: parent.width
                    visible: webcamExposureRow.visible && section.cameraExposure.canLock
                    title: qsTranslate("SettingsPage", "Hold the exposure")
                    Toggle {
                        objectName: "webcamExposureLockToggle"
                        label: qsTranslate("SettingsPage", "Hold the exposure")
                        checked: section.cameraExposure !== null && section.cameraExposure.locked
                        onToggled: (on) => Webcam.setExposureLock(on)
                    }
                }

                Divider { width: parent.width; visible: webcamBalanceRow.visible }
                ListRow {
                    id: webcamBalanceRow
                    objectName: "webcamBalanceRow"
                    width: parent.width
                    visible: Webcam.source === "camera" && section.cameraBalance !== null && section.cameraBalance.modes.length > 0
                    iconPath: StrokeIcons.palette
                    title: qsTranslate("SettingsPage", "White balance")
                    Segmented {
                        objectName: "webcamBalanceSegmented"
                        options: section.cameraBalance === null ? [] : section.cameraBalance.modes.map(
                            (mode) => ({ value: mode, label: section.balanceLabels[mode] }))
                        value: section.cameraBalance === null ? "" : section.cameraBalance.mode
                        onPicked: (value) => Webcam.setWhiteBalance(value)
                    }
                }

                Divider { width: parent.width; visible: Webcam.source === "file" }
                ListRow {
                    objectName: "webcamVideoFileRow"
                    width: parent.width
                    visible: Webcam.source === "file"
                    iconPath: StrokeIcons.play
                    title: qsTranslate("SettingsPage", "Video file")
                    description: Webcam.videoFileName.length > 0
                        ? Webcam.videoFileName
                        : qsTranslate("SettingsPage", "No video chosen")
                    Row {
                        spacing: 8
                        Button {
                            objectName: "webcamClearVideoBtn"
                            anchors.verticalCenter: parent.verticalCenter
                            visible: Webcam.videoFileName.length > 0
                            variant: "text"
                            size: "sm"
                            text: qsTranslate("SettingsPage", "Clear")
                            onClicked: Webcam.clearVideoFile()
                        }
                        Button {
                            objectName: "webcamChooseVideoBtn"
                            anchors.verticalCenter: parent.verticalCenter
                            variant: "tonal"
                            size: "sm"
                            iconPath: Icons.folder
                            text: Webcam.videoFileName.length > 0 ? qsTranslate("SettingsPage", "Change") : qsTranslate("SettingsPage", "Choose video")
                            onClicked: webcamVideoPicker.open()
                        }
                    }
                }

                Divider { width: parent.width; visible: Webcam.source === "pc_window" }
                ListRow {
                    id: webcamPcWindowRow
                    objectName: "webcamPcWindowRow"
                    width: parent.width
                    visible: Webcam.source === "pc_window"
                    stackBelow: true
                    iconPath: StrokeIcons.window
                    title: qsTranslate("SettingsPage", "Window")
                    description: Webcam.pcWindowTitle.length > 0
                        ? Webcam.pcWindowTitle
                        : ""
                    // Listed each time this row shows, and again every
                    // few seconds while it stays up, so windows opened
                    // after NectarLink started or after the source was
                    // picked show up without Refresh (#1351).
                    readonly property bool listWanted: visible && page.active && page.sectionShown("camera")
                        && page.Window.window !== null && page.Window.window.visible
                    onListWantedChanged: if (listWanted) Webcam.refreshPcWindows()
                    Component.onCompleted: if (listWanted) Webcam.refreshPcWindows()
                    readonly property var windowEntries: {
                        try {
                            const parsed = JSON.parse(Webcam.pcWindows)
                            return Array.isArray(parsed) ? parsed : []
                        } catch (e) {
                            return []
                        }
                    }
                    Column {
                        width: webcamPcWindowRow.fullRoom
                        spacing: 8
                        Timer {
                            objectName: "webcamWindowListTimer"
                            interval: 3000
                            repeat: true
                            running: webcamPcWindowRow.listWanted
                            onTriggered: Webcam.refreshPcWindows()
                        }
                        Flow {
                            width: parent.width
                            spacing: 8
                            Button {
                                objectName: "webcamRefreshWindowsBtn"
                                variant: "outline"
                                size: "sm"
                                iconPath: Icons.refresh
                                text: qsTranslate("SettingsPage", "Refresh")
                                onClicked: Webcam.refreshPcWindows()
                            }
                            Repeater {
                                objectName: "webcamPcWindowRepeater"
                                model: webcamPcWindowRow.windowEntries
                                delegate: Chip {
                                    required property var modelData
                                    // A long title elides instead of running past the row.
                                    width: Math.min(implicitWidth, webcamPcWindowRow.fullRoom)
                                    interactive: true
                                    text: modelData.title
                                    verbatim: true
                                    selected: Webcam.pcWindowId === modelData.id
                                    onClicked: Webcam.selectPcWindow(modelData.id, modelData.title)
                                }
                            }
                        }
                        Txt {
                            visible: webcamPcWindowRow.windowEntries.length === 0
                            width: parent.width
                            role: "bodySmall"
                            muted: true
                            text: qsTranslate("SettingsPage", "No open windows found")
                        }
                    }
                }

                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.mirror
                    title: qsTranslate("SettingsPage", "Mirror image")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Mirror image")
                        checked: Webcam.mirror
                        onToggled: (on) => Webcam.setMirrorImage(on)
                    }
                }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.camera
                    title: qsTranslate("SettingsPage", "Resolution")
                    Segmented {
                        // 4K only when the phone's camera in use can stream it, or for non-camera sources.
                        options: [
                            { value: "720", label: "720p" },
                            { value: "1080", label: "1080p" }
                        ].concat(Webcam.uhd || Webcam.source !== "camera" ? [{ value: "2160", label: "4K" }] : [])
                        value: String(Webcam.height)
                        onPicked: (value) => Webcam.setResolution(Number(value))
                    }
                }

                Divider { width: parent.width; visible: Webcam.source === "camera" }
                ListRow {
                    objectName: "webcamTorchRow"
                    width: parent.width
                    visible: Webcam.source === "camera"
                    iconPath: StrokeIcons.flashlight
                    title: qsTranslate("SettingsPage", "Flashlight on with the back camera")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Flashlight on with the back camera")
                        checked: Webcam.torch
                        onToggled: (on) => Webcam.setTorchOnStart(on)
                    }
                }

                Divider { width: parent.width; visible: autoStartRow.visible }
                ListRow {
                    id: autoStartRow
                    objectName: "webcamAutoStartRow"
                    width: parent.width
                    visible: Webcam.autoStartSupported && Webcam.source === "camera"
                    newKey: "webcam-auto-start"
                    iconPath: StrokeIcons.video
                    title: qsTranslate("SettingsPage", "Start when an app opens the camera")
                    description: qsTranslate("SettingsPage", "Stops when the last app closes it. The phone asks first, unless you let this PC start its camera without asking.")
                    Toggle {
                        objectName: "webcamAutoStartToggle"
                        label: qsTranslate("SettingsPage", "Start when an app opens the camera")
                        checked: Webcam.autoStart
                        onToggled: (on) => Webcam.setStartWithApps(on)
                    }
                }

                Divider { width: parent.width }
                Column {
                    width: parent.width
                    spacing: 10
                    topPadding: 8
                    Item {
                        width: parent.width
                        height: Math.max(webcamStatusLabel.height, webcamStartBtn.height)
                        Txt {
                            id: webcamStatusLabel
                            anchors.left: parent.left
                            anchors.right: webcamStartBtn.left
                            anchors.rightMargin: 12
                            anchors.verticalCenter: parent.verticalCenter
                            role: "bodySmall"
                            muted: Webcam.phase !== "streaming"
                            elide: Text.ElideRight
                            text: Webcam.statusText.length > 0
                                ? Webcam.statusText
                                : Webcam.source === "file"
                                ? (Webcam.videoFileName.length > 0
                                   ? qsTranslate("SettingsPage", "Preview · %1").arg(Webcam.videoFileName)
                                   : qsTranslate("SettingsPage", "Choose a video file to stream as a webcam"))
                                : Webcam.source === "pc_window"
                                ? (Webcam.pcWindowTitle.length > 0
                                   ? qsTranslate("SettingsPage", "Preview · %1").arg(Webcam.pcWindowTitle)
                                   : qsTranslate("SettingsPage", "Choose a window to stream as a webcam"))
                                : (Webcam.selectedPhoneName.length > 0
                                   ? qsTranslate("SettingsPage", "Preview · %1").arg(Webcam.selectedPhoneName)
                                   : qsTranslate("SettingsPage", "Pair a phone to use its camera as a webcam"))
                        }
                        Button {
                            id: webcamStartBtn
                            objectName: "webcamStartBtn"
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            enabled: Webcam.phase === "streaming" || Webcam.phase === "asking" || Webcam.canStart
                            variant: Webcam.phase === "streaming" || Webcam.phase === "asking" ? "outline" : "tonal"
                            size: "sm"
                            iconPath: Webcam.phase === "streaming" || Webcam.phase === "asking" ? Icons.close : Icons.video
                            text: Webcam.phase === "streaming" || Webcam.phase === "asking"
                                ? qsTranslate("SettingsPage", "Stop webcam")
                                : qsTranslate("SettingsPage", "Start webcam")
                            onClicked: {
                                if (Webcam.phase === "streaming" || Webcam.phase === "asking")
                                    Webcam.stop()
                                else
                                    Webcam.start("")
                            }
                        }
                    }
                    Rectangle {
                        id: settingsWebcamPreview
                        objectName: "settingsWebcamPreview"
                        width: parent.width
                        height: Math.round(width * 9 / 16)
                        radius: Theme.radiusMd
                        color: "#121318"
                        border.width: 1
                        border.color: Theme.outlineVariant
                        clip: true
                        // Scrolled out of sight, it asks for no pictures. Measured
                        // again as the page scrolls or its layout changes.
                        readonly property bool inView: {
                            if (!visible || height <= 0 || contentFlickable.contentHeight <= 0)
                                return false
                            // Where it is, not where it's drawn on its way there.
                            let top = -contentFlickable.contentY
                            for (let p = settingsWebcamPreview; p && p !== contentFlickable.contentItem; p = p.parent)
                                top += p.y
                            return top + height > 0 && top < contentFlickable.height
                        }
                        onInViewChanged: page.syncWebcamPreview()
                        Component.onCompleted: {
                            page.webcamPreview = settingsWebcamPreview
                            page.syncWebcamPreview()
                        }
                        Component.onDestruction: {
                            if (page.webcamPreview === settingsWebcamPreview)
                                page.webcamPreview = null
                        }
                        VideoView {
                            anchors.fill: parent
                            stream: "webcam"
                        }
                    }
                }
            }
        }

        RelatedLink {
            text: qsTranslate("SettingsPage", "Take photo and Scan document shortcuts are in")
            linkText: page.sectionTitle("shortcuts")
            onActivated: page.showSection("shortcuts")
        }
    }
}
