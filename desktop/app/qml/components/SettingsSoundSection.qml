// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Settings, Sound and media: media controls, phone sound and the microphone.
SettingsSection {
    id: section
    required property Item page
    required property SettingsLogic settingsLogic
    required property OnDemand micOutputSheet
    required property OnDemand micSetupSheet
    required property Timer ringPreview
    required property OnDemand ringSoundPicker

    // The paired phones and tablets (`[{ id, name }]`): another PC has no microphone to lend.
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
    settingsSection: "sound"
    iconPath: page.category("sound").icon
    title: page.sectionTitle("sound")
    subtitle: page.category("sound").subtitle
    groupLabel: page.groupLabelFor("sound")
    onePage: page.onePage
    shown: page.sectionShown("sound")
    isNew: page.newSections.indexOf("sound") >= 0
    chipKind: page.statusOf("sound").kind
    chipText: page.statusOf("sound").text
    prefetch: page.buildRest
    onToggled: page.toggleSection("sound")

    SettingsBody {
        FeatureDeviceCards {
            width: parent.width
            logic: settingsLogic
            kinds: ["phone", "tablet"]
            rows: page.featureRows.sound
            uses: ["microphone"]
            onOpenPermissions: page.showSection("permissions")
        }

        Card {
            width: parent.width
            Column {
                width: parent.width
                Glides {}
                // The right-hand time on Home's Now playing card (#658).
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.play
                    title: qsTranslate("SettingsPage", "Now playing time")
                    newKey: "media-time"
                    description: qsTranslate("SettingsPage", "The time on the right of Now playing.")
                    Segmented {
                        options: [
                            { value: "remaining", label: qsTranslate("SettingsPage", "Remaining") },
                            { value: "total", label: qsTranslate("SettingsPage", "Total") },
                            { value: "both", label: qsTranslate("SettingsPage", "Both") }
                        ]
                        value: ["total", "both"].indexOf(Preferences.mediaTime) >= 0 ? Preferences.mediaTime : "remaining"
                        onPicked: (v) => Preferences.mediaTime = v
                    }
                }
                Divider { width: parent.width }
                // Play in NectarLink pauses the other players (#867).
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.pause
                    title: qsTranslate("SettingsPage", "Play one at a time")
                    newKey: "play-one-at-a-time"
                    description: qsTranslate("SettingsPage", "Play in NectarLink pauses everything else on this PC and your phones.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Play one at a time")
                        checked: Preferences.exclusivePlayback
                        onToggled: (on) => Preferences.exclusivePlayback = on
                    }
                }
                Divider { width: parent.width }
                // Now playing in the app's colours, not the artwork's (#909).
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.colorSwatch
                    title: qsTranslate("SettingsPage", "Plain Now playing")
                    newKey: "media-solid-colour"
                    description: qsTranslate("SettingsPage", "Uses the app's colors instead of the artwork's.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Plain Now playing")
                        checked: Preferences.mediaSolidColour
                        onToggled: (on) => Preferences.mediaSolidColour = on
                    }
                }
                Divider { width: parent.width; visible: !page.onMac }
                // The order of this PC's player buttons in Now playing (#910).
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.listBullets
                    readonly property bool platformExcluded: page.onMac
                    visible: !platformExcluded
                    title: qsTranslate("SettingsPage", "Player order")
                    newKey: "media-player-order"
                    description: qsTranslate("SettingsPage", "With Custom, drag them into order in Now playing.")
                    Segmented {
                        options: [
                            { value: "auto", label: qsTranslate("SettingsPage", "Automatic") },
                            { value: "alphabetical", label: qsTranslate("SettingsPage", "A to Z") },
                            { value: "custom", label: qsTranslate("SettingsPage", "Custom") }
                        ]
                        value: ["alphabetical", "custom"].indexOf(Preferences.mediaPlayerOrder) >= 0 ? Preferences.mediaPlayerOrder : "auto"
                        onPicked: (v) => Preferences.mediaPlayerOrder = v
                    }
                }
                Divider { width: parent.width }
                // Default controls shown in Now playing (#1106).
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.music
                    title: qsTranslate("SettingsPage", "Now playing layout")
                    description: qsTranslate("SettingsPage", "How many controls Now playing opens with.")
                    Segmented {
                        options: [
                            { value: "compact", label: qsTranslate("SettingsPage", "Compact") },
                            { value: "controls", label: qsTranslate("SettingsPage", "Controls") },
                            { value: "full", label: qsTranslate("SettingsPage", "Full") }
                        ]
                        value: ["controls", "full"].indexOf(Preferences.mediaLayout) >= 0 ? Preferences.mediaLayout : "compact"
                        onPicked: (v) => Preferences.mediaLayout = v
                    }
                }
                Divider { width: parent.width }
                // One length for every skip: the buttons in Now playing, and the
                // tray icons' clicks and wheel (#1830, #1854).
                ListRow {
                    id: skipByRow
                    objectName: "skip-by"
                    width: parent.width
                    iconPath: Icons.forward10
                    title: qsTranslate("SettingsPage", "Skip by")
                    description: page.onMac
                        ? qsTranslate("SettingsPage", "How far the skip buttons in Now playing go.")
                        : qsTranslate("SettingsPage", "How far the skip buttons in Now playing go, and skips from the tray icons.")
                    Segmented {
                        maxWidth: Math.max(180, skipByRow.width - 32)
                        options: [5, 10, 15, 30].map((n) => ({ value: n, label: qsTranslate("SettingsPage", "%1 s").arg(n) }))
                        value: String(Preferences.skipSeconds)
                        onPicked: (val) => Preferences.skipSeconds = Number(val)
                    }
                }
                Divider { width: parent.width }
                // Active player position in the all-players list (#1109).
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.listBullets
                    title: qsTranslate("SettingsPage", "Active player at bottom")
                    description: qsTranslate("SettingsPage", "In the list of all players.")
                    property string searchKeywords: qsTranslate("SettingsPage", "taskbar")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Active player at bottom")
                        checked: Preferences.mediaActiveAtBottom
                        onToggled: (on) => Preferences.mediaActiveAtBottom = on
                    }
                }
                Divider { width: parent.width }
                // Optional Open app button in Now playing's header (#1105).
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.openExternal
                    title: qsTranslate("SettingsPage", "Show Open app button")
                    description: qsTranslate("SettingsPage", "Clicking the cover or title opens the app either way.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Show Open app button")
                        checked: Preferences.mediaShowOpenApp
                        onToggled: (on) => Preferences.mediaShowOpenApp = on
                    }
                }
                // What's playing as the Discord status (#925), with its own divider.
                DiscordPresenceRow { width: parent.width }
                Divider { width: parent.width }
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.speaker
                    title: qsTranslate("SettingsPage", "Stream PC audio to phone")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Stream PC audio to phone")
                        checked: Preferences.streamPcAudioToPhone
                        onToggled: (on) => Preferences.streamPcAudioToPhone = on
                    }
                }
                Divider { width: parent.width }
                SettingsSpeakerBoostRow { width: parent.width }
                Divider { width: parent.width; visible: muteWhilePlayedRow.visible }
                // This PC goes quiet while a phone plays its sound (#1082). On
                // Linux only Play on phone and Sound on phone mute it; a Mac, nothing yet.
                ListRow {
                    id: muteWhilePlayedRow
                    width: parent.width
                    readonly property bool platformExcluded: page.onMac
                    visible: !platformExcluded
                    iconPath: StrokeIcons.soundOff
                    title: qsTranslate("SettingsPage", "Mute this PC while a phone plays its sound")
                    description: Qt.platform.os === "windows"
                        ? qsTranslate("SettingsPage", "The speakers come back when it stops.")
                        : qsTranslate("SettingsPage", "For Play on phone and Sound on phone.")
                    Toggle {
                        label: qsTranslate("SettingsPage", "Mute this PC while a phone plays its sound")
                        checked: Preferences.muteWhileWatched
                        onToggled: (on) => Preferences.muteWhileWatched = on
                    }
                }
                Divider { width: parent.width }
                // #321: more buffer survives a busy Wi-Fi, less is closer to live.
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.speaker
                    title: qsTranslate("SettingsPage", "Phone sound buffer")
                    description: qsTranslate("SettingsPage", "Raise it if the phone's sound skips. Adds a little delay.")
                    Segmented {
                        options: [
                            { value: 40, label: qsTranslate("SettingsPage", "Low") },
                            { value: 100, label: qsTranslate("SettingsPage", "Medium") },
                            { value: 200, label: qsTranslate("SettingsPage", "High") }
                        ]
                        value: Preferences.phoneSoundBufferMs
                        onPicked: (val) => Preferences.phoneSoundBufferMs = val
                    }
                }

                Divider { width: parent.width }

                // Phone as microphone: its sound plays into an output; a
                // virtual audio cable's other end is a microphone apps can pick.
                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.mic
                    title: qsTranslate("SettingsPage", "Phone as microphone")
                    // List the actual Windows input name in the row below.
                    description: PhoneMic.cableMissing
                        ? qsTranslate("SettingsPage", "VB-CABLE isn't available, so apps can't hear the phone.")
                        : Qt.platform.os === "windows" && PhoneMic.phase === "off" && !PhoneMic.cable
                        ? qsTranslate("SettingsPage", "Listen on %1 or set up a microphone for other apps.").arg(PhoneMic.outputName)
                        : PhoneMic.phase === "live"
                        ? (PhoneMic.cable
                            ? qsTranslate("SettingsPage", "Live from %1, playing into %2.").arg(PhoneMic.deviceName).arg(PhoneMic.outputName)
                            : qsTranslate("SettingsPage", "Live from %1, playing into %2. For other apps, install a virtual audio cable such as VB-CABLE.").arg(PhoneMic.deviceName).arg(PhoneMic.outputName))
                        : PhoneMic.phase === "asking"
                            ? qsTranslate("SettingsPage", "Tap Start on %1.").arg(PhoneMic.deviceName)
                            : PhoneMic.cable
                                ? qsTranslate("SettingsPage", "Plays into %1, so apps can pick its other end as a microphone.").arg(PhoneMic.outputName)
                                : qsTranslate("SettingsPage", "Plays into %1. For other apps, install a virtual audio cable such as VB-CABLE.").arg(PhoneMic.outputName)
                    Row {
                        spacing: 8
                        Button {
                            variant: "outline"
                            size: "sm"
                            enabled: !PhoneMic.setupBusy
                            text: qsTranslate("SettingsPage", "Output")
                            onClicked: {
                                PhoneMic.refresh()
                                micOutputSheet.open()
                            }
                        }
                        Button {
                            size: "sm"
                            variant: PhoneMic.phase === "off" ? "fill" : "tonal"
                            enabled: PhoneMic.phase !== "off" || (!PhoneMic.setupBusy && PhoneMic.device !== "" && !PhoneMic.cableMissing)
                            text: PhoneMic.phase === "off" ? qsTranslate("SettingsPage", "Start") : qsTranslate("SettingsPage", "Stop")
                            onClicked: PhoneMic.phase === "off" ? PhoneMic.start(PhoneMic.device) : PhoneMic.stop()
                        }
                    }
                }

                ListRow {
                    id: micPhoneRow
                    objectName: "micPhoneRow"
                    width: parent.width
                    visible: section.phones.length > 1
                    subRow: true
                    stackBelow: true
                    title: qsTranslate("SettingsPage", "Phone")
                    Flow {
                        width: micPhoneRow.trailingRoom
                        spacing: 8
                        Repeater {
                            objectName: "micPhoneRepeater"
                            model: section.phones
                            delegate: Chip {
                                required property var modelData
                                interactive: true
                                // The one it's on stays until it's stopped.
                                enabled: PhoneMic.phase === "off"
                                text: modelData.name
                                verbatim: true
                                selected: PhoneMic.device === modelData.id
                                onClicked: PhoneMic.choosePhone(modelData.id)
                            }
                        }
                    }
                }

                ListRow {
                    id: microphoneSetupRow
                    width: parent.width
                    readonly property bool platformExcluded: Qt.platform.os !== "windows"
                    visible: !platformExcluded
                    subRow: true
                    title: qsTranslate("SettingsPage", "Microphone for other apps")
                    readonly property bool ready: PhoneMic.micSetup === "named" || PhoneMic.micSetup === "stock" || PhoneMic.micSetup === "custom"
                    readonly property bool selected: ready && PhoneMic.micRender !== "" && PhoneMic.output === PhoneMic.micRender
                    // Set-up isn't offered here, or didn't work: VB-Audio's own page is the way.
                    readonly property bool byHand: PhoneMic.micByHand && PhoneMic.micSetup === "missing"
                    readonly property bool failed: ["download", "changed", "failed"].indexOf(PhoneMic.setupResult) >= 0
                    description: PhoneMic.setupBusy && PhoneMic.setupResult === "slow" ? qsTranslate("SettingsPage", "Still going. Windows may be waiting for your answer.")
                        : PhoneMic.setupResult === "removing" ? qsTranslate("SettingsPage", "Removing VB-CABLE…")
                        : PhoneMic.setupBusy ? qsTranslate("SettingsPage", "Setting up…")
                        : selected ? qsTranslate("SettingsPage", "Select %1 as the microphone in your app.").arg(PhoneMic.micInput)
                        : ready ? qsTranslate("SettingsPage", "Use %1").arg(PhoneMic.micInput)
                        : PhoneMic.micSetup === "blocked" ? qsTranslate("SettingsPage", "Check VB-CABLE in Windows sound settings.")
                        : PhoneMic.micSetup === "restart" ? qsTranslate("SettingsPage", "Restart Windows to finish setup.")
                        : byHand ? qsTranslate("SettingsPage", "Install VB-CABLE from VB-Audio's website, then restart Windows.")
                        : qsTranslate("SettingsPage", "One-time setup for Zoom, Teams and Meet. Windows asks you to approve it.")
                    reason: PhoneMic.setupResult === "removed"
                        ? qsTranslate("SettingsPage", "Restart Windows to finish removing VB-CABLE.")
                        : PhoneMic.setupResult === "remove_failed"
                        ? qsTranslate("SettingsPage", "Couldn't confirm removal. Check VB-CABLE in Windows' installed apps.")
                        : PhoneMic.setupResult === "failed"
                        ? qsTranslate("SettingsPage", "VB-CABLE's setup didn't work. Try again, or install it yourself from VB-Audio's website.")
                        : PhoneMic.setupResult === "download"
                        ? qsTranslate("SettingsPage", "Couldn't download VB-CABLE. Check your internet connection, or install it yourself from VB-Audio's website.")
                        : PhoneMic.setupResult === "changed"
                        ? qsTranslate("SettingsPage", "VB-Audio changed the VB-CABLE package, so NectarLink didn't install it. Install it yourself from VB-Audio's website.")
                        : PhoneMic.setupResult === "still"
                        ? qsTranslate("SettingsPage", "VB-CABLE's setup is still open. Answer Windows if it asks something, then restart it.")
                        : PhoneMic.setupResult === "unchanged"
                        ? qsTranslate("SettingsPage", "Windows kept the current name. You can change it in Sound settings.")
                        : PhoneMic.setupResult === "restart" && PhoneMic.micSetup !== "restart"
                        ? qsTranslate("SettingsPage", "Restart Windows to finish setup.")
                        : ""
                    Row {
                        spacing: 8
                        Spinner { visible: PhoneMic.setupBusy; anchors.verticalCenter: parent.verticalCenter }
                        Button {
                            objectName: "micWebsite"
                            visible: microphoneSetupRow.byHand || microphoneSetupRow.failed
                            size: "sm"
                            variant: microphoneSetupRow.byHand ? "tonal" : "text"
                            text: qsTranslate("SettingsPage", "VB-Audio's website")
                            iconPath: Icons.openExternal
                            onClicked: Links.open("vbCable")
                        }
                        Button {
                            objectName: "micSetupOpen"
                            visible: !microphoneSetupRow.byHand
                            size: "sm"
                            variant: microphoneSetupRow.selected ? "outline" : "tonal"
                            text: microphoneSetupRow.ready || PhoneMic.micSetup === "blocked" || PhoneMic.micSetup === "restart" ? qsTranslate("SettingsPage", "Manage") : qsTranslate("SettingsPage", "Set up")
                            enabled: !PhoneMic.setupBusy && PhoneMic.phase === "off" && PhoneMic.micSetup !== ""
                            onClicked: {
                                PhoneMic.refresh()
                                micSetupSheet.open()
                            }
                        }
                    }
                    onVisibleChanged: if (visible) PhoneMic.refresh()
                }
                ListRow {
                    id: phoneLevel
                    readonly property bool platformExcluded: Qt.platform.os !== "windows"
                    visible: !platformExcluded && PhoneMic.phase === "live"
                    width: parent.width
                    subRow: true
                    title: qsTranslate("SettingsPage", "Input level")
                    Rectangle {
                        width: Math.min(200, phoneLevel.fullRoom)
                        height: 6
                        radius: 3
                        color: Theme.outlineVariant
                        Rectangle {
                            id: meter
                            height: parent.height
                            radius: parent.radius
                            width: 0
                            color: Theme.primary
                            Timer {
                                interval: 80
                                repeat: true
                                running: phoneLevel.visible && phoneLevel.Window.window && phoneLevel.Window.window.visible
                                onTriggered: meter.width = meter.parent.width * Math.sqrt(PhoneMic.takePeak() / 32768)
                                onRunningChanged: if (!running) meter.width = 0
                            }
                        }
                    }
                }

                ListRow {
                    id: micAutoStartRow
                    objectName: "micAutoStartRow"
                    width: parent.width
                    visible: PhoneMic.autoStartSupported
                    newKey: "mic-auto-start"
                    iconPath: StrokeIcons.mic
                    title: qsTranslate("SettingsPage", "Start when an app opens the microphone")
                    description: qsTranslate("SettingsPage", "Stops when the last app closes it. The phone asks first, unless you let this PC start its microphone without asking.")
                    // Into speakers there's no microphone for an app to open.
                    readonly property bool intoSpeakers: PhoneMic.output.length > 0 && !PhoneMic.cable
                    reason: intoSpeakers
                        ? qsTranslate("SettingsPage", "Choose a virtual audio cable or microphone under Output first.")
                        : ""
                    Toggle {
                        objectName: "micAutoStartToggle"
                        label: qsTranslate("SettingsPage", "Start when an app opens the microphone")
                        enabled: checked || !micAutoStartRow.intoSpeakers
                        checked: PhoneMic.autoStart
                        onToggled: (on) => PhoneMic.setStartWithApps(on)
                    }
                }

                ListRow {
                    width: parent.width
                    iconPath: StrokeIcons.speaker
                    title: qsTranslate("SettingsPage", "Microphone volume")
                    description: qsTranslate("SettingsPage", "%1%").arg(PhoneMic.gain)
                    ValueSlider {
                        width: 200
                        from: PhoneMic.minGain
                        to: PhoneMic.maxGain
                        step: 10
                        value: PhoneMic.gain
                        label: qsTranslate("SettingsPage", "Microphone volume")
                        valueText: qsTranslate("SettingsPage", "%1%").arg(PhoneMic.gain)
                        onMoved: (v) => PhoneMic.setLoudness(v)
                    }
                }
                Divider { width: parent.width }
                // What plays when a phone rings this PC to find it.
                ListRow {
                    width: parent.width
                    stackBelow: true
                    iconPath: StrokeIcons.ring
                    title: qsTranslate("SettingsPage", "Ring sound")
                    newKey: "ring-sound"
                    description: Preferences.ringSoundName.length === 0
                        ? qsTranslate("SettingsPage", "Plays when a phone rings this PC.")
                        : Preferences.ringSoundMissing
                        ? qsTranslate("SettingsPage", "Can't find %1, so the default sound plays.").arg(Preferences.ringSoundName)
                        : qsTranslate("SettingsPage", "Plays %1 when a phone rings this PC.").arg(Preferences.ringSoundName)
                    Row {
                        spacing: 8
                        Button {
                            anchors.verticalCenter: parent.verticalCenter
                            variant: "text"
                            size: "sm"
                            iconPath: ringPreview.running ? Icons.stopSquare : Icons.play
                            text: ringPreview.running ? qsTranslate("SettingsPage", "Stop") : qsTranslate("SettingsPage", "Play")
                            Accessible.name: ringPreview.running ? qsTranslate("SettingsPage", "Stop the ring sound") : qsTranslate("SettingsPage", "Play the ring sound")
                            onClicked: {
                                if (ringPreview.running) {
                                    page.stopRingPreview()
                                } else {
                                    Preferences.previewRingSound()
                                    ringPreview.start()
                                }
                            }
                        }
                        Button {
                            anchors.verticalCenter: parent.verticalCenter
                            visible: Preferences.ringSoundName.length > 0
                            variant: "text"
                            size: "sm"
                            text: qsTranslate("SettingsPage", "Use default")
                            onClicked: {
                                page.stopRingPreview()
                                Preferences.resetRingSound()
                            }
                        }
                        Button {
                            anchors.verticalCenter: parent.verticalCenter
                            variant: "tonal"
                            size: "sm"
                            text: qsTranslate("SettingsPage", "Choose file")
                            onClicked: ringSoundPicker.open()
                        }
                    }
                }
            }
        }
    }
}
