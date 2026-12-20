// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import app.nectarlink

// First-run setup walkthrough (7 steps): Welcome, Privacy, Install phone app,
// Pair, Choose what to share, Optional setup, and You are set.
FocusScope {
    id: walkthrough
    focus: true

    property bool active: true
    property string deviceId: ""
    property string deviceName: ""

    signal completed()
    signal openGuideRequested()

    readonly property int totalSteps: 7
    // Matches the APK name on the GitHub release (see .github/workflows/release.yml).
    readonly property string adbCommand: "adb install -r Nectarlink-" + AppController.version + "-android.apk"
    property int step: Math.max(0, Math.min(totalSteps - 1, Preferences.walkthroughStep))
    property alias currentStep: walkthrough.step

    // Primary paired device (if any) for Step 5 per-device toggles.
    property string activeDeviceId: ""
    property string activeDeviceName: ""
    readonly property bool hasPairedDevice: AppController.hasDevices || activeDeviceId !== ""

    property real pairJoinProgress: hasPairedDevice ? 1.0 : 0.35
    Behavior on pairJoinProgress {
        enabled: !Theme.reduceMotion
        NumberAnimation { duration: 420; easing.type: Easing.OutCubic }
    }

    onStepChanged: {
        if (Preferences.walkthroughStep !== step)
            Preferences.walkthroughStep = step
        if (bodyFlick)
            bodyFlick.contentY = 0
        if (honeycombStage.honeycombCanvas)
            honeycombStage.honeycombCanvas.requestPaint()
    }

    onHasPairedDeviceChanged: {
        if (honeycombStage.honeycombCanvas)
            honeycombStage.honeycombCanvas.requestPaint()
    }

    onPairJoinProgressChanged: {
        if (honeycombStage.honeycombCanvas)
            honeycombStage.honeycombCanvas.requestPaint()
    }

    Connections {
        target: Preferences
        function onWalkthroughStepChanged() {
            let clamped = Math.max(0, Math.min(walkthrough.totalSteps - 1, Preferences.walkthroughStep))
            if (walkthrough.step !== clamped)
                walkthrough.step = clamped
        }
        function onStartWithWindowsChanged() {
            if (honeycombStage.honeycombCanvas)
                honeycombStage.honeycombCanvas.requestPaint()
        }
    }

    property var deviceTogglesMap: ({
        notifications: true,
        clipboard: true,
        files: true,
        messages: true,
        calls: true,
        media: true,
        storage: false,
        remote_input: false,
        pc_mirror: false
    })

    readonly property var defaultOnLabels: [
        qsTr("Notifications"),
        qsTr("Clipboard"),
        qsTr("Send files"),
        qsTr("Now playing"),
        qsTr("Messages and Calls"),
        qsTr("Photos"),
        qsTr("Find my phone")
    ]

    readonly property var optInLabels: [
        qsTr("Screen mirroring"),
        qsTr("Remote input"),
        qsTr("Share PC folders")
    ]

    readonly property var stepTitles: [
        qsTr("Welcome to NectarLink"),
        qsTr("Your data stays on your devices"),
        qsTr("Install NectarLink on your phone"),
        qsTr("Pair your phone and PC"),
        qsTr("Choose what to share"),
        qsTr("Optional setup"),
        qsTr("You are set")
    ]

    readonly property var stepSubtitles: [
        qsTr("Your Android phone and your PC, working together on your local network."),
        qsTr("No accounts and no cloud servers. Only a daily count, which you can turn off."),
        qsTr("Get the Android app from GitHub Releases or install the APK over USB."),
        qsTr("Scan the QR code from the NectarLink Android app, or pick your phone from nearby devices."),
        qsTr("Safe features are on by default. Higher-trust access stays off until you turn it on."),
        qsTr("Three quick checks so notifications and discovery work reliably on your PC."),
        qsTr("Reopen it from Settings or the Command Palette.")
    ]

    function refreshDeviceToggles() {
        let _rev = AppController.togglesRevision
        let count = DeviceList.count
        if (count <= 0) {
            activeDeviceId = ""
            activeDeviceName = ""
            return
        }
        let id = DeviceList.deviceIdAt(0) || ""
        let name = DeviceList.deviceNameAt(0) || qsTr("Your phone")
        activeDeviceId = id
        activeDeviceName = name
        if (id === "")
            return
        let list = AppController.deviceToggles(id)
        let next = {
            notifications: true,
            clipboard: true,
            files: true,
            messages: true,
            calls: true,
            media: true,
            storage: false,
            remote_input: false,
            pc_mirror: false
        }
        for (let i = 0; i < list.length; i++) {
            let entry = list[i]
            if (entry && entry.name !== undefined)
                next[entry.name] = Boolean(entry.on)
        }
        deviceTogglesMap = next
        if (honeycombStage.honeycombCanvas)
            honeycombStage.honeycombCanvas.requestPaint()
    }

    function isDeviceToggleOn(name) {
        return Boolean(deviceTogglesMap[name])
    }

    function setDeviceToggleValue(name, on) {
        let next = Object.assign({}, deviceTogglesMap)
        next[name] = on
        deviceTogglesMap = next
        if (activeDeviceId !== "")
            AppController.setDeviceToggle(activeDeviceId, name, on)
        if (honeycombStage.honeycombCanvas)
            honeycombStage.honeycombCanvas.requestPaint()
    }

    readonly property var parsedDoctorChecks: {
        let raw = Diagnostics.doctorChecks
        if (!raw || raw === "")
            return []
        try {
            return JSON.parse(raw)
        } catch (e) {
            return []
        }
    }

    readonly property bool doctorAllPassed: {
        if (parsedDoctorChecks.length === 0)
            return false
        for (let i = 0; i < parsedDoctorChecks.length; i++) {
            if (parsedDoctorChecks[i].outcome !== "ok")
                return false
        }
        return true
    }

    readonly property string doctorSummaryLabel: {
        if (Diagnostics.doctorBusy)
            return Qt.platform.os === "osx"
                ? qsTr("Checking the local network...")
                : qsTr("Checking firewall and local network...")
        if (parsedDoctorChecks.length === 0)
            return Qt.platform.os === "windows"
                ? qsTr("Run a quick check to verify Windows Firewall and local discovery.")
                : Qt.platform.os === "osx"
                    ? qsTr("Run a quick check to verify the network and local discovery.")
                    : qsTr("Run a quick check to verify your firewall and local discovery.")
        let problems = 0
        for (let i = 0; i < parsedDoctorChecks.length; i++) {
            if (parsedDoctorChecks[i].outcome !== "ok")
                problems++
        }
        return problems === 0
            ? qsTr("All network and firewall checks passed.")
            : problems === 1 ? qsTr("1 item needs attention.") : qsTr("%n items need attention.", "", problems)
    }

    function goNext() {
        if (step < totalSteps - 1) {
            step = step + 1
        } else {
            finishWalkthrough()
        }
    }

    function goBack() {
        if (step > 0)
            step = step - 1
    }

    function skipWalkthrough() {
        Preferences.walkthroughCompleted = true
        walkthrough.completed()
    }

    function finishWalkthrough() {
        Preferences.walkthroughCompleted = true
        walkthrough.completed()
    }

    function finishAndOpenGuide() {
        Preferences.walkthroughCompleted = true
        walkthrough.openGuideRequested()
    }

    Component.onCompleted: {
        refreshDeviceToggles()
        Appearance.refreshToastsEnabled()
    }

    Connections {
        target: AppController
        function onHasDevicesChanged() { walkthrough.refreshDeviceToggles() }
        function onTogglesRevisionChanged() { walkthrough.refreshDeviceToggles() }
        // The switch goes back with the revision; this says why.
        function onDeviceToggleFailed(device, name, reason) { AppController.toast(reason) }
    }

    Connections {
        target: Diagnostics
        function onDoctorChecksChanged() {
            if (honeycombStage.honeycombCanvas)
                honeycombStage.honeycombCanvas.requestPaint()
        }
    }

    Connections {
        target: Appearance
        function onToastsEnabledChanged() {
            if (honeycombStage.honeycombCanvas)
                honeycombStage.honeycombCanvas.requestPaint()
        }
    }

    Connections {
        target: Theme
        function onDarkChanged() {
            if (honeycombStage.honeycombCanvas)
                honeycombStage.honeycombCanvas.requestPaint()
        }
    }

    Keys.onPressed: event => {
        if (event.key === Qt.Key_Escape) {
            skipWalkthrough()
            event.accepted = true
        } else if (event.key === Qt.Key_Right && (event.modifiers & Qt.AltModifier)) {
            goNext()
            event.accepted = true
        } else if (event.key === Qt.Key_Left && (event.modifiers & Qt.AltModifier)) {
            goBack()
            event.accepted = true
        }
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.leftMargin: 28
        anchors.rightMargin: 28
        anchors.topMargin: Theme.topBarHeight + 4
        anchors.bottomMargin: 20
        spacing: 16

        // Single top progress header: 7-segment progress bar + Skip setup action
        RowLayout {
            Layout.fillWidth: true
            spacing: 16

            RowLayout {
                id: progressTrack
                Layout.fillWidth: true
                spacing: 6
                Accessible.role: Accessible.ProgressBar
                Accessible.name: qsTr("Step %1 of %2").arg(walkthrough.currentStep + 1).arg(walkthrough.totalSteps)

                Repeater {
                    model: walkthrough.totalSteps
                    delegate: Rectangle {
                        required property int index
                        Layout.fillWidth: true
                        Layout.preferredHeight: 6
                        implicitWidth: 64
                        implicitHeight: 6
                        radius: 3
                        color: index < walkthrough.step
                            ? Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.55)
                            : (index === walkthrough.step ? Theme.primary : Theme.surfaceContainerHighest)

                        Behavior on color {
                            enabled: !Theme.reduceMotion
                            ColorAnimation { duration: Theme.fadeFast }
                        }

                        Accessible.role: Accessible.Button
                        Accessible.name: qsTr("Go to step %1: %2").arg(index + 1).arg(walkthrough.stepTitles[index])
                        Accessible.onPressAction: walkthrough.step = index
                        MouseArea {
                            anchors.fill: parent
                            anchors.topMargin: -6
                            anchors.bottomMargin: -6
                            cursorShape: Qt.PointingHandCursor
                            onClicked: walkthrough.step = parent.index
                        }
                    }
                }
            }

            Button {
                text: qsTr("Skip setup")
                variant: "tonal"
                size: "sm"
                visible: walkthrough.step < walkthrough.totalSteps - 1
                Accessible.name: qsTr("Skip setup walkthrough")
                onClicked: walkthrough.skipWalkthrough()
            }
        }

        // Scrollable, vertically centered step content area
        Flickable {
            id: bodyFlick
            Layout.fillWidth: true
            Layout.fillHeight: true
            contentWidth: width
            contentHeight: Math.max(height, contentColumn.implicitHeight + 16)
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            // On the view: a Layout would place a sibling as a row of its own.
            ScrollRail { flick: bodyFlick; parent: bodyFlick }

            ColumnLayout {
                id: contentColumn
                width: Math.min(bodyFlick.width, 640)
                x: Math.floor((bodyFlick.width - width) / 2)
                y: Math.max(4, Math.floor((bodyFlick.height - implicitHeight) / 2))
                spacing: 12

                // Unified Honeycomb Cell Stage (fixed height across all 7 steps)
                WalkthroughStage {
                    id: honeycombStage
                    walkthrough: walkthrough
                }

                // Consistent Step Title and Subtitle block
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 4

                    Txt {
                        Layout.fillWidth: true
                        text: walkthrough.stepTitles[walkthrough.step] || ""
                        role: "headline"
                        wrapMode: Text.WordWrap
                    }

                    Txt {
                        Layout.fillWidth: true
                        text: walkthrough.stepSubtitles[walkthrough.step] || ""
                        role: "body"
                        color: Theme.surfaceContentVariant
                        wrapMode: Text.WordWrap
                    }
                }

                // Single Unified Card per step
                Card {
                    Layout.fillWidth: true
                    padding: 18
                    implicitHeight: stepCardBody.implicitHeight + padding * 2

                    ColumnLayout {
                        id: stepCardBody
                        width: parent.width
                        height: implicitHeight
                        spacing: 14

                        // STEP 0: Welcome
                        WalkthroughWelcomeStep {
                            walkthrough: walkthrough
                        }

                        // STEP 1: Privacy promise
                        WalkthroughPrivacyStep {
                            walkthrough: walkthrough
                        }

                        // STEP 2: Install NectarLink on your phone
                        WalkthroughInstallStep {
                            walkthrough: walkthrough
                        }

                        // STEP 3: Pair your phone and PC
                        WalkthroughPairStep {
                            walkthrough: walkthrough
                        }

                        // STEP 4: Choose what to share
                        WalkthroughShareStep {
                            walkthrough: walkthrough
                        }

                        // STEP 5: Optional setup
                        WalkthroughOptionalStep {
                            walkthrough: walkthrough
                        }

                        // STEP 6: You are set (no duplicate action buttons inside card)
                        WalkthroughDoneStep {
                            walkthrough: walkthrough
                        }
                    }
                }
            }
        }

        // Bottom navigation footer: Back on left, Next or Open features guide + Done on right
        RowLayout {
            Layout.fillWidth: true
            spacing: 12

            Button {
                text: qsTr("Back")
                iconPath: Icons.back
                variant: "tonal"
                size: "md"
                visible: walkthrough.step > 0
                Accessible.name: qsTr("Back to previous step")
                onClicked: walkthrough.goBack()
            }

            Item { Layout.fillWidth: true }

            Button {
                text: qsTr("Open features guide")
                iconPath: Icons.book
                variant: "tonal"
                size: "md"
                visible: walkthrough.step === walkthrough.totalSteps - 1
                Accessible.name: qsTr("Finish setup and open Features guide")
                onClicked: walkthrough.finishAndOpenGuide()
            }

            Button {
                text: walkthrough.step === walkthrough.totalSteps - 1
                    ? qsTr("Done")
                    : (walkthrough.step === 0 ? qsTr("Get started") : qsTr("Next"))
                iconPath: walkthrough.step === walkthrough.totalSteps - 1 ? Icons.check : Icons.chevronRight
                variant: "fill"
                size: "md"
                Accessible.name: walkthrough.step === walkthrough.totalSteps - 1 ? qsTr("Finish walkthrough") : qsTr("Next step")
                onClicked: walkthrough.goNext()
            }
        }
    }
}
