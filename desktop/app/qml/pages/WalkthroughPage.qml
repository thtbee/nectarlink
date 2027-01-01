// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import QtQuick.Layouts
import app.nectarlink

// First-run setup walkthrough (7 steps): Welcome, Privacy, Install phone app,
// Pair, What's shared, Optional setup, and You are set.
FocusScope {
    id: walkthrough
    focus: true

    signal completed()
    signal openGuideRequested()

    readonly property int totalSteps: 7
    property int step: Math.max(0, Math.min(totalSteps - 1, Preferences.walkthroughStep))
    property alias currentStep: walkthrough.step

    // The phone being set up (if any), for step 5's switches: never another PC.
    property string activeDeviceId: ""
    property string activeDeviceName: ""
    readonly property bool hasPairedDevice: activeDeviceId !== ""

    // The step before this one, or -1 while the page is made.
    property int lastStep: -1
    // Another step takes its place, from the side it's on. The code of a phone
    // that asked by itself is there at once.
    Glide { id: turn; item: contentColumn }
    onStepChanged: {
        if (Preferences.walkthroughStep !== step)
            Preferences.walkthroughStep = step
        const way = Qt.application.layoutDirection === Qt.RightToLeft ? -1 : 1
        if (lastStep >= 0 && Pairing.state !== "comparing")
            turn.come((step > lastStep ? way : -way) * Theme.pageTravel, 0)
        if (lastStep >= 0)
            lastStep = step
        if (bodyFlick)
            bodyFlick.contentY = 0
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
    }

    property var deviceTogglesMap: ({
        notifications: true,
        clipboard: true,
        files: true,
        messages: true,
        calls: true,
        media: true,
        pc_folders: false,
        remote_input: false,
        pc_mirror: false
    })

    readonly property var stepTitles: [
        qsTr("Welcome to NectarLink"),
        qsTr("Your data stays on your devices"),
        qsTr("Install NectarLink on your phone"),
        qsTr("Pair your phone and PC"),
        qsTr("What's shared"),
        qsTr("Optional setup"),
        qsTr("You're set")
    ]

    readonly property var stepSubtitles: [
        qsTr("A few steps to connect your phone and this PC."),
        qsTr("No account and no cloud. NectarLink sends a daily count, which you can turn off."),
        qsTr("Download it on the phone, or install it from this PC with a cable."),
        qsTr("Scan the QR code from the NectarLink Android app, or pick your phone from nearby devices."),
        qsTr("Switch off anything you don't want. You can change it later in Settings."),
        qsTr("Check notifications, startup and the network."),
        qsTr("Open this again from Settings.")
    ]

    // The phone or tablet paired last, or -1. The list puts connected devices
    // first, whatever they are, so its first row can be another PC.
    function phoneRow() {
        let row = -1
        let pairedAt = 0
        for (let i = 0; i < DeviceList.count; i++) {
            const kind = DeviceList.roleAt(i, "kind")
            if (kind !== "phone" && kind !== "tablet"
                    && !(kind === "unknown" && DeviceList.roleAt(i, "os") === "android"))
                continue
            const at = Number(DeviceList.roleAt(i, "pairedAt")) || 0
            if (row < 0 || at > pairedAt) {
                row = i
                pairedAt = at
            }
        }
        return row
    }

    function refreshDeviceToggles() {
        let _rev = AppController.togglesRevision
        const row = phoneRow()
        if (row < 0) {
            activeDeviceId = ""
            activeDeviceName = ""
            return
        }
        let id = DeviceList.deviceIdAt(row) || ""
        let name = DeviceList.deviceNameAt(row) || qsTr("Your phone")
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
            pc_folders: false,
            remote_input: false,
            pc_mirror: false
        }
        for (let i = 0; i < list.length; i++) {
            let entry = list[i]
            if (entry && entry.name !== undefined)
                next[entry.name] = Boolean(entry.on)
        }
        deviceTogglesMap = next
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
            if (parsedDoctorChecks[i].outcome !== "ok" && parsedDoctorChecks[i].outcome !== "info")
                return false
        }
        return true
    }

    readonly property string doctorSummaryLabel: {
        if (Diagnostics.doctorBusy)
            return Qt.platform.os === "osx"
                ? qsTr("Checking the local network…")
                : qsTr("Checking the firewall and local network…")
        if (parsedDoctorChecks.length === 0)
            return Qt.platform.os === "windows"
                ? qsTr("Checks whether your phone can reach this PC.")
                : Qt.platform.os === "osx"
                    ? qsTr("Checks whether your phone can reach this Mac.")
                    : qsTr("Checks whether your phone can reach this PC.")
        let problems = 0
        for (let i = 0; i < parsedDoctorChecks.length; i++) {
            if (parsedDoctorChecks[i].outcome !== "ok" && parsedDoctorChecks[i].outcome !== "info")
                problems++
        }
        return problems === 0
            ? qsTr("No problems found.")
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
        lastStep = step
        refreshDeviceToggles()
        Appearance.refreshToastsEnabled()
        showPairingCode()
    }

    // A pairing can start at any step (a phone on a cable pairs by itself): the
    // code to compare is on the pairing step.
    function showPairingCode() {
        if (Pairing.state === "comparing")
            step = 3
    }
    Connections {
        target: Pairing
        function onStateChanged() { walkthrough.showPairingCode() }
    }

    Connections {
        target: DeviceList
        function onCountChanged() { walkthrough.refreshDeviceToggles() }
    }

    Connections {
        target: AppController
        function onHasDevicesChanged() { walkthrough.refreshDeviceToggles() }
        function onTogglesRevisionChanged() { walkthrough.refreshDeviceToggles() }
        // The switch goes back with the revision; this says why.
        function onDeviceToggleFailed(device, name, reason) { AppController.toast(reason) }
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

            Item {
                Layout.fillWidth: true
                implicitHeight: progressTrack.implicitHeight

                RowLayout {
                    id: progressTrack
                    anchors.fill: parent
                    spacing: 6
                    Accessible.role: Accessible.ProgressBar
                    Accessible.name: qsTr("Step %1 of %2").arg(walkthrough.currentStep + 1).arg(walkthrough.totalSteps)

                    Repeater {
                        id: stepBars
                        model: walkthrough.totalSteps
                        delegate: Rectangle {
                            required property int index
                            Layout.fillWidth: true
                            Layout.preferredHeight: 6
                            implicitWidth: 64
                            implicitHeight: 6
                            radius: 3
                            // The marker over it is the current one's.
                            color: index < walkthrough.step
                                ? Qt.rgba(Theme.primary.r, Theme.primary.g, Theme.primary.b, 0.55)
                                : Theme.surfaceContainerHighest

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

                Marker {
                    objectName: "walkthroughMarker"
                    readonly property Item bar: stepBars.count > walkthrough.step ? stepBars.itemAt(walkthrough.step) : null
                    at: bar ? { key: walkthrough.step, x: bar.x, y: bar.y, width: bar.width, height: bar.height } : null
                    radius: 3
                    color: Theme.primary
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

        // The step, from the same height every time; it scrolls when it's
        // taller than the window, with a line above the buttons while there's more.
        Flickable {
            id: bodyFlick
            Layout.fillWidth: true
            Layout.fillHeight: true
            contentWidth: width
            contentHeight: Math.max(height, contentColumn.implicitHeight + 36)
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            // On the view: a Layout would place a sibling as a row of its own.
            ScrollRail { flick: bodyFlick; parent: bodyFlick }
            // More of the step goes on under the buttons.
            Rectangle {
                parent: bodyFlick
                objectName: "walkthroughMore"
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                height: 1
                color: Theme.outlineVariant
                visible: !bodyFlick.atYEnd
            }

            ColumnLayout {
                id: contentColumn
                width: Math.min(bodyFlick.width, 640)
                x: Math.floor((bodyFlick.width - width) / 2)
                y: 12
                spacing: 16

                // The title and one line, at the same height on every step.
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 4

                    Txt {
                        Layout.fillWidth: true
                        text: walkthrough.stepTitles[walkthrough.step] || ""
                        role: "headline"
                        wrapMode: Text.WordWrap
                        Accessible.role: Accessible.Heading
                    }

                    Txt {
                        Layout.fillWidth: true
                        text: walkthrough.stepSubtitles[walkthrough.step] || ""
                        role: "body"
                        color: Theme.surfaceContentVariant
                        wrapMode: Text.WordWrap
                    }
                }

                WalkthroughStage {
                    id: honeycombStage
                    walkthrough: walkthrough
                }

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

                // STEP 4: What's shared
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
                Accessible.name: text
                onClicked: walkthrough.goNext()
            }
        }
    }
}
